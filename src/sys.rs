//! Folders, files, locks and other programs.

use std::ffi::{CStr, OsStr, OsString};
use std::fs::{self, File, TryLockError};
use std::io::{self, IsTerminal, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// What went wrong, in words, and the exit status that goes with it.
#[derive(Debug)]
pub struct Fail {
    pub code: i32,
    pub text: String,
    pub notify: bool,
}

pub type Res<T> = Result<T, Fail>;

impl Fail {
    pub fn new(code: i32, text: impl Into<String>) -> Fail {
        Fail { code, text: text.into(), notify: false }
    }
    /// Also said as a desktop notification.
    pub fn loud(self) -> Fail {
        Fail { notify: true, ..self }
    }
}

impl From<io::Error> for Fail {
    fn from(error: io::Error) -> Fail {
        Fail::new(1, error.to_string())
    }
}

// --- settings and folders: the `foredge` script has read the settings file into the environment ---

/// A variable that is set and not empty.
pub fn env(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

pub fn env_or(name: &str, default: &str) -> String {
    env(name).map_or(default.into(), |value| value.to_string_lossy().into_owned())
}

pub fn is_on(name: &str) -> bool {
    env(name).is_some_and(|value| value == "1")
}

/// A word no other run of this program has.
pub fn token() -> String {
    let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
    format!("{}.{}", std::process::id(), now.as_nanos())
}

pub fn folder(name: &str, in_home: &str) -> PathBuf {
    env(name).map_or_else(|| Path::new(&env("HOME").unwrap_or_default()).join(in_home), PathBuf::from)
}

fn name() -> OsString {
    env("FOREDGE_NAME").unwrap_or("foredge".into())
}

pub fn state_dir() -> PathBuf {
    folder("XDG_STATE_HOME", ".local/state").join(name())
}

pub fn cache_dir() -> PathBuf {
    folder("XDG_CACHE_HOME", ".cache").join(name())
}

/// The live wallpaper's sockets and token, gone after the session where there is a runtime folder.
pub fn runtime_dir() -> PathBuf {
    env("XDG_RUNTIME_DIR").map_or_else(cache_dir, |folder| Path::new(&folder).join(name())).join("runtime")
}

/// A file of the picker's state, unless `variable` names another.
pub fn state_file(variable: &str, file: &str) -> PathBuf {
    env(variable).map_or_else(|| state_dir().join(file), PathBuf::from)
}

// --- files ---

/// The first line as a path. File names are bytes, not always UTF-8.
pub fn first_line(file: &Path) -> Option<PathBuf> {
    let text = fs::read(file).ok()?;
    let line = text.split(|&b| b == b'\n').next()?;
    (!line.is_empty()).then(|| OsStr::from_bytes(line).into())
}

pub fn readable(file: &Path) -> bool {
    file.is_file() && File::open(file).is_ok()
}

/// A name beside `target` that nothing else is writing to.
pub fn beside(target: &Path, ending: &str) -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let mut name = target.as_os_str().to_owned();
    name.push(format!(".{}-{}.tmp{ending}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    name.into()
}

/// Replaces a file whole, so nobody ever reads half of one.
pub fn write(target: &Path, text: &[u8]) -> io::Result<()> {
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let tmp = beside(target, "");
    fs::write(&tmp, text).and_then(|()| fs::rename(&tmp, target)).inspect_err(|_| drop(fs::remove_file(&tmp)))
}

pub fn link(target: &Path, at: &Path) -> io::Result<()> {
    if let Some(folder) = at.parent() {
        fs::create_dir_all(folder)?;
    }
    let tmp = beside(at, "");
    std::os::unix::fs::symlink(target, &tmp)?;
    fs::rename(&tmp, at).inspect_err(|_| drop(fs::remove_file(&tmp)))
}

/// A flock(2), as shell scripts beside us use on the same files. Released when the file is dropped.
pub fn lock(path: &Path, seconds: f32) -> io::Result<File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let file = File::options().write(true).create(true).truncate(false).open(path)?;
    let deadline = Instant::now() + Duration::from_secs_f32(seconds);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            Err(error) => return Err(error.into()),
        }
    }
}

// --- other programs ---

pub fn has(tool: &str) -> bool {
    std::env::split_paths(&env("PATH").unwrap_or_default())
        .any(|folder| fs::metadata(folder.join(tool)).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// A program that is stopped when it takes longer.
pub fn within(limit: &str, program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new("timeout");
    command.args(["--kill-after=1s", limit]).arg(program);
    command
}

/// What a program printed. A failure carries its status and what it said about it.
pub fn output(command: &mut Command) -> Res<Vec<u8>> {
    let name = command_name(command);
    let done = command.output().map_err(|error| Fail::new(127, format!("{name}: {error}")))?;
    if done.status.success() {
        return Ok(done.stdout);
    }
    let said = String::from_utf8_lossy(&done.stderr).trim().to_owned();
    Err(Fail::new(done.status.code().unwrap_or(1), if said.is_empty() { format!("{name} failed.") } else { said }))
}

fn command_name(command: &Command) -> String {
    let program = if command.get_program() == "timeout" { command.get_args().nth(2) } else { None };
    program.unwrap_or(command.get_program()).to_string_lossy().into_owned()
}

/// Starts a program that outlives this one and is not waited for.
pub fn detach(command: &mut Command) -> io::Result<()> {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop)
}

pub fn ourselves() -> PathBuf {
    std::env::current_exe().unwrap_or("foredge".into())
}

pub fn notify(title: &str, body: &str) {
    let mut command = Command::new("notify-send");
    command.args(["--app-name=Foredge", title]);
    if !body.is_empty() {
        command.arg(body);
    }
    let _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// To stderr. Not eprintln!, which ends the program when nobody is left to read it.
pub fn complain(text: &str) {
    let _ = writeln!(io::stderr(), "{text}");
}

pub fn print(text: &[u8]) {
    let _ = io::stdout().lock().write_all(text);
}

/// From here on, output goes to a file, unless a person is reading it in a terminal.
pub fn log_to(path: &Path) -> bool {
    if io::stderr().is_terminal() {
        return false;
    }
    let Ok(file) = File::create(path) else { return false };
    unsafe { libc::dup2(file.as_raw_fd(), 1) >= 0 && libc::dup2(file.as_raw_fd(), 2) >= 0 }
}

// --- signals ---

pub fn signals(which: &[i32]) -> libc::sigset_t {
    unsafe {
        let mut set = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for &signal in which {
            libc::sigaddset(&mut set, signal);
        }
        set
    }
}

/// The signal that came in while `hold_signals` was in force.
static STOP: AtomicI32 = AtomicI32::new(0);

extern "C" fn note(signal: libc::c_int) {
    STOP.store(signal, Ordering::Relaxed);
}

const STOPPING: [libc::c_int; 2] = [libc::SIGINT, libc::SIGTERM];
pub type Handlers = [libc::sighandler_t; 2];

/// Being told to stop waits until `resume_signals`, so a change is made whole or taken back whole.
/// A handler and not a mask: programs we start would inherit a mask, and never hear a stop.
pub fn hold_signals() -> Handlers {
    STOPPING.map(|signal| unsafe { libc::signal(signal, note as extern "C" fn(libc::c_int) as libc::sighandler_t) })
}

pub fn resume_signals(before: Handlers) {
    for (signal, handler) in STOPPING.into_iter().zip(before) {
        unsafe { libc::signal(signal, handler) };
    }
    if told_to_stop() {
        unsafe { libc::raise(STOP.swap(0, Ordering::Relaxed)) };
    }
}

pub fn told_to_stop() -> bool {
    STOP.load(Ordering::Relaxed) != 0
}

/// Local time as the history has always had it: 2026-12-30T14:37:05+0200.
pub fn timestamp() -> String {
    let mut text = [0u8; 64];
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local = std::mem::zeroed();
        libc::localtime_r(&now, &mut local);
        libc::strftime(text.as_mut_ptr().cast(), text.len(), c"%FT%T%z".as_ptr(), &local);
    }
    CStr::from_bytes_until_nul(&text).unwrap_or_default().to_string_lossy().into_owned()
}

pub fn path_from(bytes: &[u8]) -> PathBuf {
    OsString::from_vec(bytes.to_vec()).into()
}
