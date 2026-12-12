// SPDX-License-Identifier: GPL-3.0-only
//! Shutting the worker's process in (ADR 0056). It has its standard input and output, memory and a clock. On
//! Windows the app starts it that way. On Linux the app sets a part, and the worker does the rest itself before
//! it reads anything. There is no way to run it otherwise.

/// Memory for the process beside what the script may take: the program itself and messages on their way.
const BESIDE: usize = 1 << 30;

pub(crate) use os::{shut_in, start};

#[cfg(windows)]
mod os {
    use crate::worker::WorkerCommand;
    use shellglow_osbind::{ContainedPipes, ContainedProgram};

    pub(crate) type Input = tokio::fs::File;
    pub(crate) type Output = tokio::fs::File;

    /// A running worker. It ends when this is dropped.
    pub(crate) struct Process(ContainedProgram);

    impl Process {
        pub(crate) fn stop(&self) {
            self.0.stop();
        }
        pub(crate) fn ended(&self) -> bool {
            self.0.ended()
        }
    }

    pub(crate) async fn start(
        cmd: &WorkerCommand,
        memory: usize,
    ) -> std::io::Result<(Process, Input, Output)> {
        let cmd = cmd.clone();
        // Starting a program takes a while the first time, when it is looked at for viruses.
        let memory = memory.saturating_add(super::BESIDE);
        let started =
            tokio::task::spawn_blocking(move || ContainedProgram::start(&cmd.program, &cmd.args, memory));
        let (program, ContainedPipes { stdin, stdout }) =
            started.await.map_err(std::io::Error::other)?.map_err(|e| match e.kind() {
                std::io::ErrorKind::PermissionDenied => std::io::Error::other(format!(
                    "{e} Shellglow's setup has to let restricted app packages (S-1-15-2-2) run it."
                )),
                _ => e,
            })?;
        Ok((Process(program), stdin.into(), stdout.into()))
    }

    /// Nothing is left to do: the app started it shut in.
    pub(crate) fn shut_in() -> Result<(), String> {
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod os {
    use crate::worker::WorkerCommand;
    use landlock::{
        ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, Ruleset, RulesetAttr, RulesetCreatedAttr,
        Scope,
    };
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
        SeccompRule, TargetArch,
    };
    use std::io::{Error, Result};
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::time::Duration;
    use tokio::sync::oneshot;

    pub(crate) type Input = tokio::process::ChildStdin;
    pub(crate) type Output = tokio::process::ChildStdout;

    /// A running worker. It ends when this is dropped.
    pub(crate) struct Process {
        stop: mpsc::Sender<()>,
        ended: Arc<AtomicBool>,
    }

    impl Process {
        pub(crate) fn stop(&self) {
            let _ = self.stop.send(());
        }
        pub(crate) fn ended(&self) -> bool {
            self.ended.load(Ordering::Relaxed)
        }
    }

    pub(crate) async fn start(cmd: &WorkerCommand, memory: usize) -> Result<(Process, Input, Output)> {
        let mut c = Command::new(&cmd.program);
        // Nothing of the app's environment is passed on.
        c.args(&cmd.args).env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let memory = u64::try_from(memory.saturating_add(super::BESIDE)).unwrap_or(u64::MAX);
        shellglow_osbind::contained_start(&mut c, memory);
        let (tell, told) = oneshot::channel();
        // Linux ends the worker with the thread that started it, so that thread stays until the worker is gone.
        // The runtime's own threads may end before.
        std::thread::Builder::new().name("shellglow-worker".into()).spawn(move || keep(c, tell))?;
        let (process, stdin, stdout) = told.await.map_err(Error::other)??;
        Ok((process, Input::from_std(stdin)?, Output::from_std(stdout)?))
    }

    type Started = (Process, std::process::ChildStdin, std::process::ChildStdout);

    fn keep(mut c: Command, tell: oneshot::Sender<Result<Started>>) {
        let (stop, stopped) = mpsc::channel();
        let ended = Arc::new(AtomicBool::new(false));
        let process = Process { stop, ended: ended.clone() };
        let mut child: Child = match c.spawn() {
            Ok(child) => child,
            Err(e) => {
                let _ = tell.send(Err(e));
                return;
            }
        };
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else { return };
        // Nobody there any more: `process` is dropped, and the worker stopped below.
        let _ = tell.send(Ok((process, stdin, stdout)));
        while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(Duration::from_millis(200)) {
            if !matches!(child.try_wait(), Ok(None)) {
                break;
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        ended.store(true, Ordering::Relaxed);
    }

    /// Gives up everything the worker doesn't need, for good.
    pub(crate) fn shut_in() -> std::result::Result<(), String> {
        files().map_err(|e| format!("Landlock isn't available (it needs Linux 5.13 or later): {e}"))?;
        let filter = calls().map_err(|e| format!("no system call filter can be made: {e}"))?;
        seccompiler::apply_filter_all_threads(&filter)
            .map_err(|e| format!("system calls can't be filtered: {e}"))
    }

    /// No file can be opened from now on. Newer kernels also refuse the network and signals here.
    fn files() -> std::result::Result<(), landlock::RulesetError> {
        Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(AccessFs::from_all(ABI::V1))?
            .set_compatibility(CompatLevel::BestEffort)
            .handle_access(AccessFs::from_all(ABI::V6))?
            .handle_access(AccessNet::from_all(ABI::V6))?
            .scope(Scope::from_all(ABI::V6))?
            .create()?
            .set_compatibility(CompatLevel::HardRequirement)
            .no_new_privs(true)
            .restrict_self()?;
        Ok(())
    }

    /// The system calls a worker makes. Every other one fails as if this Linux didn't have it, which is how
    /// programs expect one to be missing.
    fn calls() -> std::result::Result<BpfProgram, seccompiler::BackendError> {
        let always = [
            // Its messages. No file can be opened, so these are the only files there are.
            libc::SYS_read,
            libc::SYS_write,
            libc::SYS_readv,
            libc::SYS_writev,
            libc::SYS_close,
            libc::SYS_mmap,
            libc::SYS_mremap,
            libc::SYS_munmap,
            libc::SYS_mprotect,
            libc::SYS_madvise,
            libc::SYS_brk,
            // Threads, and waiting.
            libc::SYS_futex,
            libc::SYS_set_robust_list,
            libc::SYS_rseq,
            libc::SYS_sched_yield,
            libc::SYS_sched_getaffinity,
            libc::SYS_gettid,
            libc::SYS_getpid,
            libc::SYS_nanosleep,
            libc::SYS_clock_nanosleep,
            libc::SYS_clock_gettime,
            libc::SYS_clock_getres,
            libc::SYS_gettimeofday,
            libc::SYS_restart_syscall,
            libc::SYS_exit,
            libc::SYS_exit_group,
            // Handling its own signals, not sending any.
            libc::SYS_rt_sigaction,
            libc::SYS_rt_sigprocmask,
            libc::SYS_rt_sigreturn,
            libc::SYS_sigaltstack,
            libc::SYS_getrandom,
        ];
        let mut rules: std::collections::BTreeMap<_, _> =
            always.into_iter().map(|call| (call, Vec::new())).collect();
        // A thread, never a process. The newer `clone3` can't be looked into, so it is refused, and the C library
        // uses this one.
        let thread = u64::try_from(libc::CLONE_THREAD).unwrap_or(0);
        let is_thread =
            SeccompCondition::new(0, SeccompCmpArgLen::Qword, SeccompCmpOp::MaskedEq(thread), thread)?;
        rules.insert(libc::SYS_clone, vec![SeccompRule::new(vec![is_thread])?]);
        let missing = SeccompAction::Errno(u32::try_from(libc::ENOSYS).unwrap_or(38));
        let arch = TargetArch::try_from(std::env::consts::ARCH)?;
        SeccompFilter::new(rules, missing, SeccompAction::Allow, arch)?.try_into()
    }

    #[cfg(test)]
    mod tests {
        /// The filter alone would hide it if Landlock did nothing.
        #[test]
        fn landlock_keeps_files_closed_by_itself() {
            let open = || std::fs::File::open("/etc/passwd").map(drop).map_err(|e| e.kind());
            // Only the thread that asks for it, and what it starts, is shut in.
            let shut = std::thread::spawn(move || {
                super::files().unwrap();
                open()
            });
            assert_eq!(shut.join().unwrap(), Err(std::io::ErrorKind::PermissionDenied));
            assert_eq!(open(), Ok(()));
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    use crate::worker::WorkerCommand;

    pub(crate) type Input = tokio::process::ChildStdin;
    pub(crate) type Output = tokio::process::ChildStdout;

    pub(crate) enum Process {}

    impl Process {
        pub(crate) fn stop(&self) {
            match *self {}
        }
        pub(crate) fn ended(&self) -> bool {
            match *self {}
        }
    }

    const NO: &str = "Shellglow can't contain a script's process on this system";

    pub(crate) async fn start(_: &WorkerCommand, _: usize) -> std::io::Result<(Process, Input, Output)> {
        Err(std::io::Error::other(NO))
    }

    pub(crate) fn shut_in() -> Result<(), String> {
        Err(NO.into())
    }
}
