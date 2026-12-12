// SPDX-License-Identifier: GPL-3.0-only
//! How fast transfers are, measured: `transfer_bench <scenario>`, one scenario for each run so that its peak memory
//! is its own. Without a scenario it lists them. The app, its queue and the servers are the real ones; the servers
//! run in this process, so both ends share its processor and its memory is counted too. Results and what they
//! mean: `docs/transfer/benchmarks.md`.
// A measuring program ends by panicking when something it measures fails.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::access::SystemClock;
use shellglow_core::engine::{Core, Parts};
use shellglow_core::fs::{FileSystem, join};
use shellglow_core::model::{Host, Options, Protocol};
use shellglow_core::secret::Secret;
use shellglow_core::secrets::MemoryKeychain;
use shellglow_core::servers::{self, ServerConfig, ServerGuard, ServerHandle, ServerKind};
use shellglow_core::session::{Answer, Question, net::Tcp};
use shellglow_core::store::Store;
use shellglow_core::tools::Cancel;
use shellglow_core::transfer::diff::{CompareOptions, Criteria, compare_tree};
use shellglow_core::transfer::ops::search::{SearchQuery, search};
use shellglow_core::transfer::policy::TransferPolicy;
use shellglow_core::transfer::queue::{ConflictPolicy, JobOptions, JobState, TransferRequest};
use shellglow_core::transfer::verify::VerifyPolicy;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MIB: usize = 1024 * 1024;
const PASSWORD: &str = "bench";

const SCENARIOS: &[&str] = &[
    "plain-copy",
    "plain-small",
    "local",
    "local-verified",
    "sftp-up",
    "sftp-up-verified",
    "sftp-down",
    "ftp-up",
    "ftp-down",
    "sftp-to-sftp",
    "small-local",
    "small-sftp-up",
    "small-sftp-down",
    "small-ftp-up",
    "parallel-1",
    "parallel-4",
    "parallel-16",
    "far-up",
    "far-down",
    "far-small-up",
    "recovery",
    "compare-local",
    "compare-local-contents",
    "compare-sftp",
    "search-local",
    "search-sftp",
];

#[tokio::main]
async fn main() {
    let Some(name) = std::env::args().nth(1) else {
        println!("{}", SCENARIOS.join("\n"));
        return;
    };
    assert!(SCENARIOS.contains(&name.as_str()), "no such scenario");
    let bench = Bench::new();
    bench.run(&name).await;
    if let Some(peak) = peak_memory() {
        println!("{name}: peak memory {peak:.0} MiB");
    }
}

struct Bench {
    root: PathBuf,
    core: Arc<Core>,
}

/// Gigabytes are not left behind, also when a scenario fails.
impl Drop for Bench {
    fn drop(&mut self) {
        self.core.transfers.close();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Bench {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("shellglow-bench-{}", shellglow_core::model::new_id()));
        std::fs::create_dir_all(root.join("profile")).unwrap();
        let core = app(&root);
        Self { root, core }
    }

    async fn run(&self, name: &str) {
        match name {
            "plain-copy" => {
                // What the disk and the system can do: the measure for the rest.
                let (from, to) = (self.big(1024), self.root.join("copy"));
                let start = Instant::now();
                std::io::copy(
                    &mut std::fs::File::open(&from).unwrap(),
                    &mut std::fs::File::create(&to).unwrap(),
                )
                .unwrap();
                rate(name, 1024, start.elapsed());
            }
            "plain-small" => {
                let (from, to) = (self.small(5_000), self.root.join("copies"));
                let start = Instant::now();
                for n in 0..5_000 {
                    let folder = format!("{:03}", n / 100);
                    std::fs::create_dir_all(to.join(&folder)).unwrap();
                    let name = format!("{folder}/{n}.bin");
                    std::fs::copy(from.join(&name), to.join(format!("{name}.part"))).unwrap();
                    std::fs::rename(to.join(format!("{name}.part")), to.join(&name)).unwrap();
                }
                each(name, 5_000, "files of 4 KiB", start.elapsed());
            }
            "local" | "local-verified" => {
                let local = self.core.local_files();
                let from = self.big(1024);
                let to = slashes(&self.root.join("copy"));
                let took =
                    self.copy(local.clone(), &slashes(&from), local, &to, name.contains("verified")).await;
                rate(name, 1024, took);
            }
            "sftp-up" | "sftp-up-verified" | "ftp-up" => {
                let far = self.place(kind(name), "one", None).await;
                let from = self.big(512);
                let to = join(&far.files.home().await.unwrap(), "big");
                let local = self.core.local_files();
                let took = self
                    .copy(local, &slashes(&from), far.files.clone(), &to, name.contains("verified"))
                    .await;
                rate(name, 512, took);
            }
            "sftp-down" | "ftp-down" => {
                let far = self.place(kind(name), "one", None).await;
                fill(&far.root.join("big"), 512 * MIB);
                let from = join(&far.files.home().await.unwrap(), "big");
                let to = slashes(&self.root.join("copy"));
                let took = self.copy(far.files.clone(), &from, self.core.local_files(), &to, false).await;
                rate(name, 512, took);
            }
            "sftp-to-sftp" => {
                let (a, b) = (
                    self.place(ServerKind::Ssh, "one", None).await,
                    self.place(ServerKind::Ssh, "two", None).await,
                );
                fill(&a.root.join("big"), 512 * MIB);
                let from = join(&a.files.home().await.unwrap(), "big");
                let to = join(&b.files.home().await.unwrap(), "big");
                let took = self.copy(a.files.clone(), &from, b.files.clone(), &to, false).await;
                rate(name, 512, took);
            }
            "small-local" => {
                let from = self.small(5_000);
                let local = self.core.local_files();
                let to = slashes(&self.root.join("copies"));
                let took = self.copy(local.clone(), &slashes(&from), local, &to, false).await;
                each(name, 5_000, "files of 4 KiB", took);
            }
            "small-sftp-up" | "small-ftp-up" => {
                let far = self.place(kind(name), "one", None).await;
                let from = self.small(5_000);
                let to = join(&far.files.home().await.unwrap(), "many");
                let local = self.core.local_files();
                let took = self.copy(local, &slashes(&from), far.files.clone(), &to, false).await;
                each(name, 5_000, "files of 4 KiB", took);
            }
            "small-sftp-down" => {
                let far = self.place(ServerKind::Ssh, "one", None).await;
                tree(&far.root.join("many"), 5_000);
                let from = join(&far.files.home().await.unwrap(), "many");
                let to = slashes(&self.root.join("copies"));
                let took = self.copy(far.files.clone(), &from, self.core.local_files(), &to, false).await;
                each(name, 5_000, "files of 4 KiB", took);
            }
            "parallel-1" | "parallel-4" | "parallel-16" => {
                let count: usize = name.rsplit('-').next().unwrap().parse().unwrap();
                self.core.transfers.set_parallel(count);
                // Policy has the last word, and its usual one is 4.
                let policy = TransferPolicy { max_parallel: count, ..self.core.transfers.policy() };
                self.core.transfers.set_policy(policy);
                assert_eq!(self.core.transfers.concurrency().total, count, "it must run as many as it says");
                let far = self.place(ServerKind::Ssh, "one", None).await;
                for n in 0..16 {
                    fill(&far.root.join(format!("many/{n}")), 32 * MIB);
                }
                let from = join(&far.files.home().await.unwrap(), "many");
                let to = slashes(&self.root.join("copies"));
                let took = self.copy(far.files.clone(), &from, self.core.local_files(), &to, false).await;
                rate(name, 512, took);
            }
            "far-up" | "far-down" => {
                let far = self.place(ServerKind::Ssh, "one", Some(Duration::from_millis(50))).await;
                let there = join(&far.files.home().await.unwrap(), "big");
                let local = self.core.local_files();
                let took = if name == "far-up" {
                    let from = self.big(64);
                    self.copy(local, &slashes(&from), far.files.clone(), &there, false).await
                } else {
                    fill(&far.root.join("big"), 64 * MIB);
                    let to = slashes(&self.root.join("copy"));
                    self.copy(far.files.clone(), &there, local, &to, false).await
                };
                rate(name, 64, took);
            }
            "far-small-up" => {
                let far = self.place(ServerKind::Ssh, "one", Some(Duration::from_millis(50))).await;
                let from = self.small(200);
                let to = join(&far.files.home().await.unwrap(), "many");
                let local = self.core.local_files();
                let took = self.copy(local, &slashes(&from), far.files.clone(), &to, false).await;
                each(name, 200, "files of 4 KiB", took);
            }
            "recovery" => self.recovery(name),
            "compare-local" | "compare-local-contents" | "compare-sftp" => {
                tree(&self.root.join("left"), 20_000);
                let left = self.core.local_files();
                let (right, right_path, _far) = if name == "compare-sftp" {
                    let far = self.place(ServerKind::Ssh, "one", None).await;
                    tree(&far.root.join("many"), 20_000);
                    (far.files.clone(), join(&far.files.home().await.unwrap(), "many"), Some(far))
                } else {
                    tree(&self.root.join("right"), 20_000);
                    (left.clone(), slashes(&self.root.join("right")), None)
                };
                let options = CompareOptions {
                    criteria: Criteria {
                        timestamp: false,
                        content: name.ends_with("contents"),
                        ..Criteria::default()
                    },
                    ..CompareOptions::default()
                };
                let left_path = slashes(&self.root.join("left"));
                let mut seen = 0;
                let start = Instant::now();
                compare_tree(
                    left.as_ref(),
                    &left_path,
                    right.as_ref(),
                    &right_path,
                    &options,
                    &Cancel::new(),
                    &mut |_| seen += 1,
                )
                .await
                .unwrap();
                let took = start.elapsed();
                assert!(seen >= 20_000, "{seen}");
                each(name, 20_000, "files on each side", took);
            }
            "search-local" | "search-sftp" => {
                let (fs, at, _far) = if name == "search-local" {
                    tree(&self.root.join("left"), 20_000);
                    (self.core.local_files(), slashes(&self.root.join("left")), None)
                } else {
                    let far = self.place(ServerKind::Ssh, "one", None).await;
                    tree(&far.root.join("many"), 20_000);
                    (far.files.clone(), join(&far.files.home().await.unwrap(), "many"), Some(far))
                };
                let query = SearchQuery { extensions: vec!["bin".into()], ..SearchQuery::default() };
                let mut seen = 0;
                let start = Instant::now();
                let mut sink = |_| {
                    seen += 1;
                    true
                };
                search(fs.as_ref(), &at, &query, &Cancel::new(), &mut sink).await.unwrap();
                let took = start.elapsed();
                assert_eq!(seen, 20_000);
                each(name, 20_000, "files looked at", took);
            }
            _ => panic!("no such scenario"),
        }
    }

    /// Ten thousand jobs kept, then the app started again.
    fn recovery(&self, name: &str) {
        let local = self.core.local_files();
        self.core.transfers.pause_all();
        let from = slashes(&self.root.join("from"));
        let start = Instant::now();
        for n in 0..10_000 {
            self.core.transfers.add(TransferRequest {
                from: local.clone(),
                from_path: format!("{from}/{n}"),
                to: local.clone(),
                to_path: slashes(&self.root.join(format!("to/{n}"))),
                policy: ConflictPolicy::Ask,
                preserve_dates: true,
            });
        }
        each(&format!("{name}, adding"), 10_000, "jobs", start.elapsed());
        let start = Instant::now();
        self.core.transfers.close();
        println!("{name}: written out {:.0} ms after the last was added", ms(start.elapsed()));
        let start = Instant::now();
        let again = app(&self.root);
        let took = start.elapsed();
        assert_eq!(again.transfers.jobs().len(), 10_000);
        each(&format!("{name}, starting again"), 10_000, "jobs", took);
        again.transfers.close();
    }

    /// Copies through the queue and says how long it took, from being asked to being done.
    async fn copy(
        &self,
        from: Arc<dyn FileSystem>,
        from_path: &str,
        to: Arc<dyn FileSystem>,
        to_path: &str,
        verified: bool,
    ) -> Duration {
        let queue = &self.core.transfers;
        let verify = if verified { VerifyPolicy::Always } else { VerifyPolicy::Never };
        let request = TransferRequest {
            from,
            from_path: from_path.into(),
            to,
            to_path: to_path.into(),
            policy: ConflictPolicy::Overwrite,
            preserve_dates: true,
        };
        let mut events = queue.subscribe();
        let start = Instant::now();
        let id = queue.add_with(request, JobOptions { verify, ..JobOptions::default() });
        loop {
            let status = queue.status(id).unwrap();
            if status.state.is_over() {
                assert_eq!(status.state, JobState::Completed, "{:?}", status.error);
                return start.elapsed();
            }
            let _ = tokio::time::timeout(Duration::from_millis(5), events.recv()).await;
        }
    }

    /// A server of ours with a folder of its own, reached as a saved host; `delay` is added to every answer.
    async fn place(&self, kind: ServerKind, name: &str, delay: Option<Duration>) -> Place {
        let root = self.root.join(name);
        std::fs::create_dir_all(&root).unwrap();
        let mut cfg = ServerConfig::new(kind, &root);
        cfg.user = Some("ana".into());
        cfg.password = Some(Secret::new(PASSWORD));
        cfg.read_only = false;
        let server = servers::start(cfg, ServerGuard::loopback_only()).await.unwrap();
        let port = match delay {
            Some(delay) => far_away(server.addr().port(), delay).await,
            None => server.addr().port(),
        };
        let host = self
            .core
            .save_host(Host {
                label: name.into(),
                address: "127.0.0.1".into(),
                protocol: if kind == ServerKind::Ftp { Protocol::Ftp } else { Protocol::Sftp },
                options: Options {
                    port: Some(port),
                    username: Some("ana".into()),
                    agent_auth: Some(false),
                    ..Options::default()
                },
                // Inside this computer, and Shellglow's own FTP server has no TLS.
                extra: [("security".to_string(), "plain".to_string())].into(),
                ..Host::default()
            })
            .unwrap();
        let files = self.core.files(&host).await.unwrap();
        Place { root, files, _server: server }
    }

    fn big(&self, mib: usize) -> PathBuf {
        let path = self.root.join("big");
        fill(&path, mib * MIB);
        path
    }

    fn small(&self, count: usize) -> PathBuf {
        let path = self.root.join("small");
        tree(&path, count);
        path
    }
}

struct Place {
    root: PathBuf,
    files: Arc<dyn FileSystem>,
    _server: ServerHandle,
}

fn kind(name: &str) -> ServerKind {
    if name.contains("sftp") { ServerKind::Ssh } else { ServerKind::Ftp }
}

/// The app on this profile, answering its own questions.
fn app(root: &Path) -> Arc<Core> {
    let core = Core::new(Parts {
        store: Store::open(&root.join("profile/shellglow.db")).unwrap(),
        policy: Default::default(),
        keychain: Arc::new(MemoryKeychain::new()),
        vault: shellglow_core::secrets::VaultPlace::pretend(root.join("vault")),
        runner: Arc::new(shellglow_core::secrets::NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: root.join("profile"),
        claims: Some(root.join("claims")),
        tell: Arc::new(|_| {}),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap();
    core.keep_transfers();
    let c = Arc::downgrade(&core);
    tokio::spawn(async move {
        while let Some(core) = c.upgrade() {
            for q in core.questions() {
                let text = |v: &str| Secret::new(v);
                match q.question {
                    Question::HostKey { .. } => core.answer(q.id, Answer::Trust),
                    Question::SignIn { .. } => {
                        core.answer(q.id, Answer::Text(vec![text("ana"), text(PASSWORD)]));
                    }
                    Question::Password { .. } => core.answer(q.id, Answer::Text(vec![text(PASSWORD)])),
                    _ => {}
                }
            }
            drop(core);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    core
}

/// A way to the server that is `round_trip` long and as wide as it is without it. Returns its port.
async fn far_away(port: u16, round_trip: Duration) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((near, _)) = listener.accept().await {
            let Ok(far) = TcpStream::connect(("127.0.0.1", port)).await else { continue };
            let _ = (near.set_nodelay(true), far.set_nodelay(true));
            let ((nr, nw), (fr, fw)) = (near.into_split(), far.into_split());
            tokio::spawn(late(nr, fw, round_trip / 2));
            tokio::spawn(late(fr, nw, round_trip / 2));
        }
    });
    at
}

/// Passes bytes on, each this much later than it came, however many are on their way.
async fn late(
    mut from: tokio::net::tcp::OwnedReadHalf,
    mut to: tokio::net::tcp::OwnedWriteHalf,
    by: Duration,
) {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<(tokio::time::Instant, Vec<u8>)>(4096);
    tokio::spawn(async move {
        while let Some((when, data)) = rx.recv().await {
            tokio::time::sleep_until(when).await;
            if to.write_all(&data).await.is_err() {
                return;
            }
        }
    });
    let mut buf = vec![0; 64 * 1024];
    while let Ok(n @ 1..) = from.read(&mut buf).await {
        if tx.send((tokio::time::Instant::now() + by, buf[..n].to_vec())).await.is_err() {
            return;
        }
    }
}

/// A file that no step can make smaller.
fn fill(path: &Path, size: usize) {
    use std::io::Write;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut file = std::io::BufWriter::with_capacity(MIB, std::fs::File::create(path).unwrap());
    let mut x = 0x9e37_79b9_7f4a_7c15_u64;
    for _ in 0..size / 8 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        file.write_all(&x.to_le_bytes()).unwrap();
    }
    file.into_inner().unwrap().sync_all().unwrap();
}

/// Files of 4 KiB, a hundred in each folder.
fn tree(root: &Path, count: usize) {
    for n in 0..count {
        let folder = root.join(format!("{:03}", n / 100));
        if n % 100 == 0 {
            std::fs::create_dir_all(&folder).unwrap();
        }
        std::fs::write(folder.join(format!("{n}.bin")), [(n % 251) as u8; 4096]).unwrap();
    }
}

fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn ms(took: Duration) -> f64 {
    took.as_secs_f64() * 1000.0
}

fn rate(name: &str, mib: usize, took: Duration) {
    println!("{name}: {mib} MiB in {:.0} ms, {:.0} MiB/s", ms(took), mib as f64 / took.as_secs_f64());
}

fn each(name: &str, count: usize, what: &str, took: Duration) {
    println!(
        "{name}: {count} {what} in {:.0} ms, {:.0} a second",
        ms(took),
        count as f64 / took.as_secs_f64()
    );
}

/// The most memory this process has held, where the system says so to the process itself (Linux).
fn peak_memory() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    Some(line.trim().trim_end_matches("kB").trim().parse::<f64>().ok()? / 1024.0)
}
