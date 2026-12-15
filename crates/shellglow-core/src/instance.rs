// SPDX-License-Identifier: GPL-3.0-only
//! One running Shellglow for each account (ADR 0057). The first one holds a lock file in a folder of the account
//! for as long as it runs; the system lets go of it however the program ends. A second start finds it held, hands
//! what it was asked for to the first one, over a pipe or socket only this account reaches, and ends.

use crate::cli::{Action, Cli};
use crate::{Result, words};
use serde::{Deserialize, Serialize};
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

/// The longest request that is read. Windows' own limit for a command line is 64 KiB.
const MAX_ASK: usize = 256 * 1024;
/// How long the running one waits for a request, and for its answer to be read.
const ASK_TIME: Duration = Duration::from_secs(2);
/// How long a second start waits for one that is still starting or closing.
pub const PATIENCE: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(100);

/// What a second start is asked to do, as it is sent. Files and folders are already whole paths: the running one
/// works in another folder.
#[derive(Serialize, Deserialize)]
struct Ask {
    /// The second one's version: after an update it may be newer than the one still open.
    version: String,
    /// The data folder it was told to use, when it was told one.
    profile: Option<PathBuf>,
    hidden: bool,
    what: What,
}

#[derive(Serialize, Deserialize)]
enum What {
    Open,
    Script(PathBuf),
    /// Options as on the command line, read by the same parser there.
    Options(Vec<String>),
    /// A connection as typed, with the folder its key files are looked for in.
    Connect(Vec<String>, PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Answer {
    Taken,
    OtherProfile,
    NotUnderstood,
}

/// What another start handed over.
#[derive(Clone, Debug, PartialEq)]
pub struct Handed {
    pub action: Action,
    /// It was asked not to show the window.
    pub hidden: bool,
    /// It was another version than this one: Shellglow was updated and this one still runs the old program.
    pub updated: bool,
}

/// Why a second start ends without its request being taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    OtherProfile,
    OtherSession,
    Elevated,
    NotUnderstood,
    Silent,
}

impl Refused {
    /// In the person's language.
    #[must_use]
    pub fn say(self) -> String {
        match self {
            Self::OtherProfile => {
                words::say("Shellglow is already open with another data folder. Close it first.")
            }
            Self::OtherSession => words::say(
                "Shellglow is already open in another sign-in session of this account. Close it there first.",
            ),
            Self::Elevated => {
                words::say("Shellglow is already open as administrator. Use that window, or close it first.")
            }
            Self::NotUnderstood => words::say(
                "Shellglow is already open in another version, which doesn't know this request. Close it first.",
            ),
            Self::Silent => {
                words::say("Shellglow is already open but doesn't answer. Wait a moment and try again.")
            }
        }
    }
}

/// How a start goes on.
pub enum Start {
    /// This is the one. Let go when dropped.
    Only(Only),
    /// Locks can't be made here at all (a damaged or read-only home folder): it runs without one, as a person
    /// must still get at their servers.
    Unguarded,
    /// The running one took the request: nothing is left to do.
    HandedOver,
    Refused(Refused),
}

/// Where the lock and the way to the running one are.
#[derive(Clone, Debug)]
pub struct Place {
    folder: PathBuf,
    name: String,
}

impl Place {
    /// This account's, whichever profile or copy of Shellglow is started.
    ///
    /// # Errors
    /// When the system can't say where this account's folder is.
    pub fn of_account() -> io::Result<Self> {
        // A build made for trying things out doesn't get in the way of the Shellglow its developer works with.
        let kind = if cfg!(debug_assertions) { "instance-debug" } else { "instance" };
        Ok(Self { folder: shellglow_osbind::claims_folder()?, name: format!("{kind}{}", computer()) })
    }

    /// Another place, for tests.
    #[must_use]
    pub fn at(folder: &Path, name: &str) -> Self {
        Self { folder: folder.into(), name: name.into() }
    }

    fn lock(&self) -> PathBuf {
        self.folder.join(format!("{}.lock", self.name))
    }

    /// Windows: the file that names the pipe. Elsewhere: the socket itself.
    fn door(&self) -> PathBuf {
        self.folder.join(format!("{}.{}", self.name, if cfg!(windows) { "pipe" } else { "sock" }))
    }
}

/// Part of the name where several computers may share one home folder, each with a Shellglow of its own.
fn computer() -> String {
    if cfg!(windows) {
        return String::new();
    }
    use sha2::{Digest, Sha256};
    let id = ["/etc/machine-id", "/proc/sys/kernel/hostname"]
        .iter()
        .find_map(|f| std::fs::read_to_string(f).ok().filter(|t| !t.trim().is_empty()))
        .unwrap_or_default();
    let hash = Sha256::digest(id.trim().as_bytes());
    hash.iter().take(6).fold(String::from("-"), |text, b| text + &format!("{b:02x}"))
}

/// The lock. Held as long as this lives.
pub struct Only {
    _lock: File,
    place: Place,
}

enum Lock {
    Mine(File),
    Taken,
    Unusable,
}

fn take(place: &Place) -> Lock {
    if !crate::transfer::queue::prepared_for_locks(&place.folder) {
        return Lock::Unusable;
    }
    // Never removed, so the name always stands for the same file.
    let Ok(file) = crate::transfer::queue::open_lock(&place.lock()) else { return Lock::Unusable };
    match file.try_lock() {
        Ok(()) => Lock::Mine(file),
        Err(TryLockError::WouldBlock) => Lock::Taken,
        Err(TryLockError::Error(_)) => Lock::Unusable,
    }
}

/// Become the one running Shellglow, or hand over to it. `args` are what `cli` was read from. Waits up to `patience`
/// for one that is still starting or closing. Not to be called from inside a Tokio runtime.
///
/// # Errors
/// When what was asked for can't be put into a request, such as a folder that isn't there any more.
pub fn start(place: &Place, cli: &Cli, args: &[String], patience: Duration) -> Result<Start> {
    let until = Instant::now() + patience;
    let mut request = None;
    loop {
        match take(place) {
            Lock::Mine(file) => return Ok(Start::Only(Only { _lock: file, place: place.clone() })),
            Lock::Unusable => return Ok(Start::Unguarded),
            Lock::Taken => {}
        }
        let (runtime, line) = match &request {
            Some(r) => r,
            None => {
                let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
                request.insert((runtime, ask(cli, args)?))
            }
        };
        match runtime.block_on(hand(place, line)) {
            Handing::Answered(Answer::Taken) => return Ok(Start::HandedOver),
            Handing::Answered(Answer::OtherProfile) => return Ok(Start::Refused(Refused::OtherProfile)),
            Handing::Answered(Answer::NotUnderstood) => return Ok(Start::Refused(Refused::NotUnderstood)),
            Handing::Refused(why) => return Ok(Start::Refused(why)),
            // Still starting, or closing: then the lock comes free.
            Handing::NobodyThere if Instant::now() < until => std::thread::sleep(PAUSE),
            Handing::NobodyThere => return Ok(Start::Refused(Refused::Silent)),
        }
    }
}

fn ask(cli: &Cli, args: &[String]) -> Result<Zeroizing<Vec<u8>>> {
    let whole = |p: &Path| std::path::absolute(p);
    let option = |name: &str, paths: &[&PathBuf]| -> Result<What> {
        let mut words = vec![name.to_string()];
        for p in paths {
            let p = whole(p)?;
            words
                .push(p.to_str().ok_or_else(|| io::Error::from(io::ErrorKind::InvalidFilename))?.to_string());
        }
        Ok(What::Options(words))
    };
    let typed = |name: &str, value: &str| What::Options(vec![format!("{name}={value}")]);
    let what = match &cli.action {
        Action::Open | Action::Help | Action::Version => What::Open,
        Action::RunScript(p) => What::Script(whole(p)?),
        Action::Exec(c) => typed("--exec", c),
        Action::NewTab(c) => typed("--new-tab", c),
        Action::OpenHost(l) => typed("--open", l),
        Action::RunMacro(n) => typed("--run-macro", n),
        Action::OpenFolder(p) => option("--open-folder", &[p])?,
        Action::Edit(p) => option("--edit", &[p])?,
        Action::View(p) => option("--view", &[p])?,
        Action::CompareFiles(a, b) => option("--compare-files", &[a, b])?,
        Action::CompareFolders(a, b) => option("--compare-folders", &[a, b])?,
        Action::Import(p) => option("--import", &[p])?,
        Action::Export(p) => option("--export", &[p])?,
        Action::Connect(_) => What::Connect(args.to_vec(), std::env::current_dir()?),
    };
    let told = cli.profile.clone().or_else(|| std::env::var_os("SHELLGLOW_PROFILE").map(PathBuf::from));
    let ask = Ask {
        version: env!("CARGO_PKG_VERSION").into(),
        profile: told.map(|p| whole(&p)).transpose()?,
        hidden: cli.hidden,
        what,
    };
    // May hold a command typed with a secret in it: wiped when it is let go.
    let mut line = Zeroizing::new(serde_json::to_vec(&ask).map_err(io::Error::from)?);
    line.push(b'\n');
    if line.len() > MAX_ASK {
        return Err(io::Error::from(io::ErrorKind::ArgumentListTooLong).into());
    }
    Ok(line)
}

impl Ask {
    /// What to do, read by the parser that reads the command line, so nothing gets past its checks.
    fn read(self) -> Option<Handed> {
        let action = match self.what {
            What::Open => Action::Open,
            What::Script(p) => Action::RunScript(p),
            What::Options(args) => match Cli::parse(args).ok()?.action {
                // Options never mean these; they are asked for by their own names above.
                Action::RunScript(_) | Action::Connect(_) | Action::Help | Action::Version => return None,
                action => action,
            },
            What::Connect(args, folder) => {
                // A file here that happens to be called like the address isn't what was meant.
                let Action::Connect(mut q) = Cli::parse(args).ok()?.action else { return None };
                for key in &mut q.keys {
                    if let Some(path) = key.path.as_mut().filter(|p| !p.is_empty() && !p.starts_with('~')) {
                        *path = folder.join(&*path).to_string_lossy().into_owned();
                    }
                }
                Action::Connect(q)
            }
        };
        let updated = self.version != env!("CARGO_PKG_VERSION");
        Some(Handed { action, hidden: self.hidden, updated })
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().or_else(|_| std::path::absolute(p)).unwrap_or_else(|_| p.into());
    real(a) == real(b)
}

enum Handing {
    Answered(Answer),
    Refused(Refused),
    NobodyThere,
}

async fn hand(place: &Place, line: &[u8]) -> Handing {
    let mut stream = match reach(place).await {
        Ok(s) => s,
        Err(Some(why)) => return Handing::Refused(why),
        Err(None) => return Handing::NobodyThere,
    };
    // Once something was sent it isn't sent again: a command must never run twice.
    let talk = async {
        stream.write_all(line).await.ok()?;
        stream.flush().await.ok()?;
        let answer = read_line(&mut stream, 64).await.ok()?;
        serde_json::from_slice(&answer).ok()
    };
    match tokio::time::timeout(ASK_TIME * 2, talk).await {
        Ok(Some(answer)) => Handing::Answered(answer),
        _ => Handing::Refused(Refused::Silent),
    }
}

#[cfg(windows)]
async fn reach(
    place: &Place,
) -> std::result::Result<tokio::net::windows::named_pipe::NamedPipeClient, Option<Refused>> {
    let name = std::fs::read_to_string(place.door()).map_err(|_| None)?;
    // Only a pipe of this computer, whatever the file says.
    if !name.starts_with(PIPES) || name.len() > 128 {
        return Err(None);
    }
    let pipe = match tokio::net::windows::named_pipe::ClientOptions::new().open(&name) {
        Ok(p) => p,
        // The same account, so only a higher level of rights keeps this one out.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(Some(Refused::Elevated)),
        Err(_) => return Err(None),
    };
    if !shellglow_osbind::pipe_server_is_mine(&pipe).unwrap_or(false) {
        return Err(None);
    }
    if !shellglow_osbind::pipe_server_shares_my_session(&pipe).unwrap_or(true) {
        return Err(Some(Refused::OtherSession));
    }
    // Not allowed to, when something else has the front: the window then only blinks in the taskbar.
    let _ = shellglow_osbind::let_pipe_server_come_forward(&pipe);
    Ok(pipe)
}

#[cfg(not(windows))]
async fn reach(place: &Place) -> std::result::Result<tokio::net::UnixStream, Option<Refused>> {
    let stream = tokio::net::UnixStream::connect(place.door()).await.map_err(|_| None)?;
    if stream.peer_cred().is_ok_and(|c| c.uid() == shellglow_osbind::effective_uid()) {
        Ok(stream)
    } else {
        Err(None)
    }
}

/// One line, at most `most` bytes, without its end.
async fn read_line<R: AsyncRead + Unpin>(from: &mut R, most: usize) -> io::Result<Zeroizing<Vec<u8>>> {
    let mut line = Zeroizing::new(Vec::new());
    // Zeroed and read into whole, so nothing that is read stays behind when `line` grows.
    let mut part = Zeroizing::new([0u8; 4096]);
    loop {
        let n = from.read(&mut *part).await?;
        let got = part.get(..n).filter(|g| !g.is_empty()).ok_or(io::ErrorKind::UnexpectedEof)?;
        let end = got.iter().position(|b| *b == b'\n');
        let piece = got.get(..end.unwrap_or(n)).unwrap_or_default();
        if line.len() + piece.len() > most {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if line.capacity() < line.len() + piece.len() {
            let mut bigger = Zeroizing::new(Vec::with_capacity((line.len() + piece.len()) * 2));
            bigger.extend_from_slice(&line);
            line = bigger;
        }
        line.extend_from_slice(piece);
        if end.is_some() {
            return Ok(line);
        }
    }
}

/// Takes what other starts hand over, until it is dropped.
pub struct Listening {
    task: JoinHandle<()>,
    door: PathBuf,
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.task.abort();
        let _ = std::fs::remove_file(&self.door);
    }
}

type Tell = Arc<dyn Fn(Handed) + Send + Sync>;

impl Only {
    /// Answer other starts from now on. `profile` is the data folder this one uses; `tell` gets what they ask for.
    /// Call it from inside a Tokio runtime, and drop what it gives before this.
    ///
    /// # Errors
    /// When the pipe or socket can't be made.
    pub fn listen(&self, profile: &Path, tell: Tell) -> io::Result<Listening> {
        let door = self.place.door();
        let listener = Listener::new(&door)?;
        let task = tokio::spawn(answer_all(listener, profile.to_path_buf(), tell));
        Ok(Listening { task, door })
    }
}

async fn answer<S: AsyncRead + AsyncWrite + Unpin>(mut stream: S, profile: &Path, tell: &Tell) {
    let Ok(Ok(line)) = tokio::time::timeout(ASK_TIME, read_line(&mut stream, MAX_ASK)).await else { return };
    let ask = serde_json::from_slice::<Ask>(&line).ok();
    let (said, handed) = match ask {
        Some(a) if a.profile.as_deref().is_some_and(|p| !same_folder(p, profile)) => {
            (Answer::OtherProfile, None)
        }
        Some(a) => match a.read() {
            Some(h) => (Answer::Taken, Some(h)),
            None => (Answer::NotUnderstood, None),
        },
        None => (Answer::NotUnderstood, None),
    };
    let Ok(mut reply) = serde_json::to_vec(&said) else { return };
    reply.push(b'\n');
    let sent = tokio::time::timeout(ASK_TIME, async {
        stream.write_all(&reply).await?;
        stream.flush().await
    });
    // Not told, the other one says it wasn't taken; then it isn't.
    if !matches!(sent.await, Ok(Ok(()))) {
        return;
    }
    if let Some(h) = handed {
        tell(h);
    }
    // Windows drops what wasn't read yet with the pipe: the other one closes it when it has the answer.
    let _ = tokio::time::timeout(ASK_TIME, stream.read_u8()).await;
}

async fn answer_all(mut listener: Listener, profile: PathBuf, tell: Tell) {
    loop {
        match listener.next().await {
            // One after the other, each with its time: they all come from this account.
            Ok(stream) => answer(stream, &profile, &tell).await,
            Err(_) => tokio::time::sleep(PAUSE).await,
        }
    }
}

#[cfg(windows)]
const PIPES: &str = r"\\.\pipe\shellglow-instance-";

#[cfg(windows)]
struct Listener {
    waiting: tokio::net::windows::named_pipe::NamedPipeServer,
    only: shellglow_osbind::PipeAccess,
    name: String,
}

#[cfg(windows)]
impl Listener {
    fn new(door: &Path) -> io::Result<Self> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|_| io::Error::other("no random numbers available"))?;
        // New each time: nobody can take the name first.
        let name = random.iter().fold(String::from(PIPES), |text, b| text + &format!("{b:02x}"));
        // Not for this account's programs with fewer rights: an ordinary one could otherwise have a Shellglow that
        // runs as administrator start a command for it.
        let only = shellglow_osbind::PipeAccess::for_my_level()?;
        let waiting = Self::pipe(&only, &name, true)?;
        std::fs::write(door, &name)?;
        Ok(Self { waiting, only, name })
    }

    fn pipe(
        only: &shellglow_osbind::PipeAccess,
        name: &str,
        first: bool,
    ) -> io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
        let mut options = tokio::net::windows::named_pipe::ServerOptions::new();
        options.first_pipe_instance(first).reject_remote_clients(true);
        only.create(&options, name)
    }

    async fn next(&mut self) -> io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
        let connected = self.waiting.connect().await;
        // Made before the other is let go, so the name is never free.
        let next = Self::pipe(&self.only, &self.name, false)?;
        let stream = std::mem::replace(&mut self.waiting, next);
        connected.map(|()| stream)
    }
}

#[cfg(not(windows))]
struct Listener(tokio::net::UnixListener);

#[cfg(not(windows))]
impl Listener {
    fn new(door: &Path) -> io::Result<Self> {
        // The lock is ours, so nobody uses the one that is there.
        match std::fs::remove_file(door) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        // Its folder lets only this account in.
        Ok(Self(tokio::net::UnixListener::bind(door)?))
    }

    async fn next(&mut self) -> io::Result<tokio::net::UnixStream> {
        let (stream, _) = self.0.accept().await?;
        if stream.peer_cred()?.uid() != shellglow_osbind::effective_uid() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Running {
        place: Place,
        profile: PathBuf,
        got: Arc<Mutex<Vec<Handed>>>,
        listening: Option<Listening>,
        only: Option<Only>,
        _runtime: tokio::runtime::Runtime,
        _dir: crate::transfer::testing::TempDir,
    }

    fn running() -> Running {
        let dir = crate::transfer::testing::TempDir::new();
        let place = Place::at(&PathBuf::from(dir.path()).join("claims"), "one");
        let profile = PathBuf::from(dir.path()).join("profile");
        std::fs::create_dir_all(&profile).unwrap();
        let Start::Only(only) = second(&place, &[]) else { panic!("the first one isn't the only one") };
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let got = Arc::new(Mutex::new(Vec::new()));
        let into = got.clone();
        let inside = runtime.enter();
        let tell: Tell = Arc::new(move |h| into.lock().unwrap().push(h));
        let listening = only.listen(&profile, tell).unwrap();
        drop(inside);
        Running {
            place,
            profile,
            got,
            listening: Some(listening),
            only: Some(only),
            _runtime: runtime,
            _dir: dir,
        }
    }

    fn second(place: &Place, args: &[&str]) -> Start {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        start(place, &Cli::parse(args.clone()).unwrap(), &args, Duration::from_millis(400)).unwrap()
    }

    impl Running {
        /// What the running one was handed by a start with these arguments.
        fn handed(&self, args: &[&str]) -> Handed {
            assert!(matches!(second(&self.place, args), Start::HandedOver), "{args:?}");
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(h) = self.got.lock().unwrap().pop() {
                    return h;
                }
                assert!(Instant::now() < until, "nothing came for {args:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    #[test]
    fn a_second_start_hands_over_and_never_runs_beside_the_first() {
        let r = running();
        assert_eq!(r.handed(&[]), Handed { action: Action::Open, hidden: false, updated: false });
        assert!(r.handed(&["--hidden"]).hidden);
        // Words that look like options stay what they are.
        assert_eq!(r.handed(&["--exec", "ls --help"]).action, Action::Exec("ls --help".into()));
        assert_eq!(r.handed(&["--open=--hidden"]).action, Action::OpenHost("--hidden".into()));
        assert_eq!(r.handed(&["--run-macro", "Ação"]).action, Action::RunMacro("Ação".into()));
    }

    #[test]
    fn files_are_looked_for_where_the_second_one_was_started() {
        let r = running();
        let here = std::env::current_dir().unwrap();
        assert_eq!(r.handed(&["--edit", "a b.txt"]).action, Action::Edit(here.join("a b.txt")));
        assert_eq!(r.handed(&["deploy.sh"]).action, Action::RunScript(here.join("deploy.sh")));
        assert_eq!(r.handed(&["web.shellglow"]).action, Action::Import(here.join("web.shellglow")));
        assert_eq!(
            r.handed(&["--compare-files", "a", "b"]).action,
            Action::CompareFiles(here.join("a"), here.join("b"))
        );
        assert_eq!(
            r.handed(&["--compare-folders", "a b", "三"]).action,
            Action::CompareFolders(here.join("a b"), here.join("三"))
        );
        let Action::Connect(q) = r.handed(&["ssh", "-i", "key", "ana@web", "-p", "2222"]).action else {
            panic!("no connection")
        };
        assert_eq!(q.host.address, "web");
        let path = q.keys.first().unwrap().path.clone().unwrap();
        assert_eq!(PathBuf::from(path), here.join("key"));
    }

    #[test]
    fn another_data_folder_is_refused_and_the_same_one_is_not() {
        let r = running();
        let other = r.profile.with_file_name("other");
        let said = second(&r.place, &["--profile", other.to_str().unwrap(), "--exec", "ls"]);
        assert!(matches!(said, Start::Refused(Refused::OtherProfile)));
        assert!(r.got.lock().unwrap().is_empty());
        let same = r.profile.join("..").join("profile");
        assert_eq!(r.handed(&["--profile", same.to_str().unwrap()]).action, Action::Open);
    }

    #[test]
    fn one_that_does_not_answer_is_never_run_beside() {
        let mut r = running();
        r.listening.take();
        assert!(matches!(second(&r.place, &[]), Start::Refused(Refused::Silent)));
        // Closing: the next start waits for it and takes its place.
        let only = r.only.take();
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(only);
        });
        let cli = Cli::default();
        assert!(matches!(start(&r.place, &cli, &[], Duration::from_secs(10)).unwrap(), Start::Only(_)));
        closing.join().unwrap();
    }

    #[test]
    fn a_folder_that_holds_no_locks_does_not_keep_anyone_out() {
        let dir = crate::transfer::testing::TempDir::new();
        let file = PathBuf::from(dir.path()).join("file");
        std::fs::write(&file, "").unwrap();
        assert!(matches!(second(&Place::at(&file, "one"), &[]), Start::Unguarded));
    }

    /// What the running one answers to these bytes, and what it was handed.
    fn answered(sent: &[u8]) -> (Option<Answer>, Vec<Handed>) {
        let got = Arc::new(Mutex::new(Vec::new()));
        let into = got.clone();
        let tell: Tell = Arc::new(move |h| into.lock().unwrap().push(h));
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let said = runtime.block_on(async {
            let (mut mine, theirs) = tokio::io::duplex(1024);
            let there = tokio::spawn(async move { answer(theirs, Path::new("/profile"), &tell).await });
            let _ = mine.write_all(sent).await;
            let said = read_line(&mut mine, 64).await.ok();
            drop(mine);
            there.await.unwrap();
            said.and_then(|s| serde_json::from_slice(&s).ok())
        });
        (said, got.lock().unwrap().clone())
    }

    #[test]
    fn what_is_not_a_request_does_nothing() {
        let request =
            |what: &str| format!(r#"{{"version":"9","profile":null,"hidden":false,"what":{what}}}"#);
        let line = |text: String| (text + "\n").into_bytes();
        for bad in [
            b"hello\n".to_vec(),
            b"\xff\xfe\n".to_vec(),
            line(request(r#""Dance""#)),
            // Options can't smuggle in a script, a connection or a mistake.
            line(request(r#"{"Options":["/tmp/x.sh"]}"#)),
            line(request(r#"{"Options":["ssh","host"]}"#)),
            line(request(r#"{"Options":["--nope"]}"#)),
            line(request(r#"{"Connect":["/tmp/x.sh","/"]}"#)),
            line(request(r#"{"Connect":[["/tmp/x.sh"],"/"]}"#)),
        ] {
            assert_eq!(answered(&bad), (Some(Answer::NotUnderstood), vec![]), "{bad:?}");
        }
        // Too long: let go of without an answer.
        assert_eq!(answered(&vec![b'a'; MAX_ASK + 5000]), (None, vec![]));
        // Another version than this one says so.
        let (said, got) = answered(&line(request(r#""Open""#)));
        assert_eq!(said, Some(Answer::Taken));
        assert!(got.first().unwrap().updated);
    }
}
