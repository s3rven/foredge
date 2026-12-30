//! Live wallpapers: awww shows a clip's first frame, and one mpvpaper per output plays it above that.
//!
//! `foredge live run` is the wallpaper-live user unit, so playback outlives whatever started it. It
//! pauses a clip nobody can see. mpvpaper's own options cannot: Hyprland keeps sending frame
//! callbacks for a covered background, and the window states mpvpaper watches carry no workspace.
//! This listens to Hyprland's event socket and looks again only when windows or workspaces change.
//!
//! The other commands edit state files and signal the unit, so the picker, a keybind and a restore
//! agree. `idle` and `active` are for an idle daemon: Hyprland says nothing when a screen dims or
//! locks. That mark lives in the runtime folder and never outlives the session.

use crate::awww::{blackout, is_dark};
use crate::sys::{self, Fail, Res, env, env_or, has, output, runtime_dir, state_dir, within};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const UNIT: &str = "wallpaper-live.service";
const USAGE: &str = "foredge live [toggle | pause | resume | status | idle | active | policy never|covered|windows]";

pub fn command(args: &[OsString]) -> Res<()> {
    let args: Vec<&str> = args.iter().map(|arg| arg.to_str().unwrap_or("")).collect();
    match args[..] {
        [] | ["toggle"] => set_paused(!paused_file().exists()),
        ["pause"] => set_paused(true),
        ["resume"] => set_paused(false),
        ["idle"] => {
            // The compositor can be gone before its idle daemon says so; then there is nothing to mark.
            if hypr_dir().is_none() {
                fs::create_dir_all(runtime_dir())?;
                File::create(idle_file())?;
            } else {
                let _ = File::create(idle_file());
            }
            tell_player();
            Ok(())
        }
        ["active"] => {
            let _ = fs::remove_file(idle_file());
            tell_player();
            Ok(())
        }
        ["policy", policy @ ("never" | "covered" | "windows")] => {
            sys::write(&policy_file(), format!("{policy}\n").as_bytes())?;
            tell_player();
            Ok(())
        }
        ["status"] => {
            let (running, paused) = (running(), paused_file().exists());
            sys::print(format!("{{\"running\": {running}, \"paused\": {paused}, \"policy\": \"{}\"}}\n", policy()).as_bytes());
            Ok(())
        }
        _ => Err(Fail::new(2, USAGE)),
    }
}

fn paused_file() -> PathBuf {
    state_dir().join("live-paused")
}

fn policy_file() -> PathBuf {
    state_dir().join("live-pause-when")
}

fn policy() -> String {
    let text = fs::read_to_string(policy_file()).unwrap_or_default();
    Some(text.trim()).filter(|policy| matches!(*policy, "never" | "windows")).unwrap_or("covered").into()
}

/// This Hyprland's folder. An idle mark kept there cannot hold up the next session.
fn hypr_dir() -> Option<PathBuf> {
    let name = env("HYPRLAND_INSTANCE_SIGNATURE")?.into_string().ok()?;
    (!name.contains('/') && name != "." && name != "..")
        .then(|| Some(Path::new(&env("XDG_RUNTIME_DIR")?).join("hypr").join(name)))?
}

fn idle_file() -> PathBuf {
    hypr_dir().unwrap_or(runtime_dir()).join("live-idle")
}

fn set_paused(paused: bool) -> Res<()> {
    if paused {
        fs::create_dir_all(state_dir())?;
        File::create(paused_file())?;
    } else {
        let _ = fs::remove_file(paused_file());
    }
    tell_player();
    Ok(())
}

/// Settings persist without a player, or without systemd at all.
fn tell_player() {
    let _ = output(within("3s", "systemctl").args(["--user", "kill", "--signal=HUP", "--kill-whom=main", UNIT]));
}

pub fn running() -> bool {
    output(within("3s", "systemctl").args(["--user", "is-active", "--quiet", UNIT])).is_ok()
}

// --- starting and stopping ---

pub fn require_tools() -> Res<()> {
    if let Some(tool) = ["mpvpaper", "ffmpeg", "systemctl", "systemd-run"].into_iter().find(|tool| !has(tool)) {
        return Err(Fail::new(127, format!("Live wallpapers require {tool}. Install it or choose a still image.")));
    }
    output(within("3s", "systemctl").args(["--user", "show-environment"])).map(drop).map_err(|_| {
        Fail::new(1, "Live wallpapers require a running systemd user session. Choose a still image in this session.")
    })
}

/// Says which start is the latest, and that there is a player at all.
fn token_file() -> PathBuf {
    runtime_dir().join("live-token")
}

/// Held while a player is started or stopped, so a delayed start cannot slip in behind a stop and
/// play over every later still.
fn lock() -> Option<File> {
    sys::lock(&runtime_dir().join("live.lock"), 6.0).ok()
}

pub fn stop() {
    // Between two stills there is no player to stop; that saves asking systemd.
    let current = sys::first_line(&sys::state_file("WALLPAPER_STATE_FILE", "current"));
    if !token_file().exists() && !current.is_some_and(|path| crate::images::is_live(&path)) {
        return;
    }
    let _lock = lock();
    let _ = fs::remove_file(token_file());
    // Stills work without systemd too, so an answer is not waited for forever.
    let _ = output(within("3s", "systemctl").args(["--user", "stop", UNIT]));
}

/// Plays a clip once awww's transition to its still is over, unless something else is set meanwhile.
pub fn start(clip: &Path, outputs: &str, wait: f64) -> Res<()> {
    let token = sys::token();
    sys::write(&token_file(), token.as_bytes())?;
    // A restore runs in a oneshot unit, which ends what its script leaves behind: no wait, no fork.
    if wait == 0.0 {
        return start_unit(clip, outputs);
    }
    let mut later = Command::new(sys::ourselves());
    later.args(["live-later", &wait.to_string(), &token]).arg(clip).arg(outputs);
    Ok(sys::detach(&mut later)?)
}

pub fn start_later(wait: &str, token: &str, clip: &Path, outputs: &str) -> Res<()> {
    std::thread::sleep(Duration::from_secs_f64(wait.parse().unwrap_or(0.0)));
    let _lock = lock();
    if fs::read_to_string(token_file()).is_ok_and(|latest| latest == token) { start_unit(clip, outputs) } else { Ok(()) }
}

fn start_unit(clip: &Path, outputs: &str) -> Res<()> {
    let mut command = within("5s", "systemd-run");
    command.args(["--user", "--quiet", "--collect", "--service-type=exec", "--unit=wallpaper-live"]);
    let mut pass = |name: &str, value: Option<OsString>| {
        // Only what is set: an empty list of EGL vendors leaves no driver at all.
        if let Some(value) = value {
            let mut pair = OsString::from(format!("{name}="));
            pair.push(value);
            command.arg("-E").arg(pair);
        }
    };
    for name in [
        "WAYLAND_DISPLAY",
        "HYPRLAND_INSTANCE_SIGNATURE",
        "XDG_RUNTIME_DIR",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_STATE_HOME",
        "WALLPAPER_LIVE_MPV_OPTIONS",
        "AWWW_BLACKOUT_MATCH",
        "FOREDGE_NAME",
    ] {
        pass(name, env(name));
    }
    // On a laptop with two GPUs, Mesa's vendor file here lets the NVIDIA one sleep.
    pass("__EGL_VENDOR_LIBRARY_FILENAMES", env("WALLPAPER_LIVE_EGL_VENDOR"));
    output(command.arg(sys::ourselves()).args(["live", "run"]).arg(clip).arg(outputs)).map(drop)
}

// --- the player ---

/// Hyprland events that can change what is visible on an output.
const EVENTS: [&str; 18] = [
    "workspace",
    "workspacev2",
    "focusedmon",
    "focusedmonv2",
    "openwindow",
    "closewindow",
    "movewindow",
    "movewindowv2",
    "fullscreen",
    "changefloatingmode",
    "activespecial",
    "activespecialv2",
    "moveworkspace",
    "moveworkspacev2",
    "monitoradded",
    "monitoraddedv2",
    "monitorremoved",
    "monitorremovedv2",
];

struct Player {
    process: Child,
    socket: PathBuf,
    paused: bool,
}

/// Runs until told to stop (Ok) or nothing is left to play (the last player's status).
pub fn run(clip: &Path, outputs: &str) -> Res<()> {
    fs::create_dir_all(runtime_dir())?;
    let mut signals = signal_file()?;
    let mut events = hypr_dir().and_then(|folder| UnixStream::connect(folder.join(".socket2.sock")).ok());
    let mut outputs: Vec<String> = outputs.split(',').filter(|name| !name.is_empty()).map(Into::into).collect();
    let mut players = BTreeMap::new();
    let done = play(clip, &mut outputs, &mut players, &mut signals, &mut events);
    for player in players.values() {
        unsafe { libc::kill(player.process.id() as i32, libc::SIGTERM) };
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    for player in players.values_mut() {
        while matches!(player.process.try_wait(), Ok(None)) {
            if Instant::now() >= deadline {
                let _ = player.process.kill();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = fs::remove_file(&player.socket);
    }
    done
}

fn play(
    clip: &Path,
    outputs: &mut Vec<String>,
    players: &mut BTreeMap<String, Player>,
    signals: &mut File,
    events: &mut Option<UnixStream>,
) -> Res<()> {
    let hidden = hidden_outputs(outputs, events.is_some());
    for name in outputs.iter() {
        players.insert(name.clone(), start_player(clip, name, hidden.contains(name))?);
    }
    let mut unread = Vec::new();
    let mut retry: Option<Instant> = None;
    loop {
        let wait = retry.map_or(-1, |at| at.saturating_duration_since(Instant::now()).as_millis() as i32 + 1);
        let watch = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // poll skips a negative descriptor.
        let mut ready = [watch(signals.as_raw_fd()), watch(events.as_ref().map_or(-1, |events| events.as_raw_fd()))];
        unsafe { libc::poll(ready.as_mut_ptr(), 2, wait) };
        let mut look = retry.is_some_and(|at| Instant::now() >= at);
        if ready[0].revents != 0 {
            let mut signal = [0u8; size_of::<libc::signalfd_siginfo>()];
            while signals.read_exact(&mut signal).is_ok() {
                let number = i32::from_ne_bytes([signal[0], signal[1], signal[2], signal[3]]);
                if number == libc::SIGTERM || number == libc::SIGINT {
                    return Ok(());
                }
            }
            look = true; // SIGHUP: the state files changed. SIGCHLD: a player ended.
            // It takes only its own output with it; the unit ends, as failed, with the last one.
            let mut status = 1;
            players.retain(|_, player| match player.process.try_wait() {
                Ok(Some(ended)) => {
                    status = ended.code().filter(|code| *code != 0).unwrap_or(1);
                    let _ = fs::remove_file(&player.socket);
                    false
                }
                _ => true,
            });
            if players.is_empty() {
                return Err(Fail::new(status, "Every player has ended."));
            }
        }
        if ready[1].revents != 0
            && let Some(stream) = events
        {
            let mut chunk = [0; 65536];
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return Ok(()), // the compositor is gone
                Ok(n) => unread.extend_from_slice(&chunk[..n]),
            }
            let whole = unread.iter().rposition(|&b| b == b'\n').map_or(0, |at| at + 1);
            let lines = String::from_utf8_lossy(&unread.drain(..whole).collect::<Vec<u8>>()).into_owned();
            let seen: HashSet<&str> = lines.lines().filter_map(|line| Some(line.split_once(">>")?.0)).collect();
            look |= EVENTS.iter().any(|event| seen.contains(event));
            if seen.contains("monitoradded") || seen.contains("monitoraddedv2") {
                for name in newcomers(outputs, players) {
                    if !outputs.contains(&name) {
                        outputs.push(name.clone());
                    }
                    let paused = hidden_outputs(outputs, true).contains(&name);
                    players.insert(name.clone(), start_player(clip, &name, paused)?);
                }
            }
        }
        if !look {
            continue;
        }
        retry = None;
        let hidden = hidden_outputs(outputs, events.is_some());
        for (name, player) in players.iter_mut() {
            let paused = hidden.contains(name);
            if player.paused != paused {
                if set_pause(&player.socket, paused).is_ok() {
                    player.paused = paused;
                } else {
                    retry = Some(Instant::now() + Duration::from_millis(250)); // mpv is still starting
                }
            }
        }
    }
}

/// SIGHUP, SIGCHLD and the wish to stop, as something poll can wait for.
fn signal_file() -> Res<File> {
    let set = sys::signals(&[libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGCHLD]);
    let fd = unsafe {
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        libc::signalfd(-1, &set, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK)
    };
    if fd < 0 { Err(std::io::Error::last_os_error().into()) } else { Ok(unsafe { File::from_raw_fd(fd) }) }
}

fn start_player(clip: &Path, output: &str, paused: bool) -> Res<Player> {
    // Output names come from outside; never use one as a path.
    let socket = runtime_dir().join(format!("mpv-{}.sock", &crate::images::key(Path::new(output))[..12]));
    let options = env_or("WALLPAPER_LIVE_MPV_OPTIONS", "no-audio loop hwdec=auto-safe panscan=1.0");
    let quoted = Value::from(socket.to_string_lossy());
    // Started paused when hidden, so a covered wallpaper never decodes a frame.
    let options = format!("{options} really-quiet input-ipc-server={quoted}{}", if paused { " pause" } else { "" });
    let mut command = Command::new("mpvpaper");
    command.args(["-o", &options, output]).arg(clip);
    // It would inherit the signals `signal_file` blocks, and never hear that it should stop.
    let none = sys::signals(&[]);
    unsafe {
        command.pre_exec(move || match libc::sigprocmask(libc::SIG_SETMASK, &none, std::ptr::null_mut()) {
            0 => Ok(()),
            _ => Err(std::io::Error::last_os_error()),
        })
    };
    let process = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| Fail::new(127, format!("mpvpaper: {error}")))?;
    Ok(Player { process, socket, paused })
}

fn set_pause(socket: &Path, paused: bool) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_write_timeout(Some(Duration::from_millis(500)))?;
    stream.write_all(format!("{{\"command\": [\"set_property\", \"pause\", {paused}]}}\n").as_bytes())
}

fn ask_hyprland(what: &str) -> Option<Value> {
    let mut stream = UnixStream::connect(hypr_dir()?.join(".socket.sock")).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    stream.write_all(format!("j/{what}").as_bytes()).ok()?;
    let mut text = Vec::new();
    stream.read_to_end(&mut text).ok()?;
    serde_json::from_slice(&text).ok()
}

/// The outputs whose clip should stand still now.
fn hidden_outputs(outputs: &[String], hyprland: bool) -> HashSet<String> {
    if paused_file().exists() || idle_file().exists() {
        return outputs.iter().cloned().collect();
    }
    let Some(monitors) = Some("monitors").filter(|_| hyprland).and_then(ask_hyprland) else { return HashSet::new() };
    let present: HashSet<&str> = list(&monitors).filter_map(|monitor| monitor["name"].as_str()).collect();
    // mpvpaper outlives its output: unplugged, it went on drawing 4K frames for nobody (4 W). Held,
    // not ended, so it can go on when the output returns.
    let mut hidden: HashSet<String> =
        outputs.iter().filter(|name| *name != "ALL" && !present.contains(&***name)).cloned().collect();
    let policy = policy();
    if policy != "never"
        && let Some(workspaces) = ask_hyprland("workspaces")
    {
        hidden.extend(covered(&policy, &monitors, &workspaces));
    }
    hidden
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Outputs whose visible workspace hides the wallpaper.
fn covered(policy: &str, monitors: &Value, workspaces: &Value) -> HashSet<String> {
    // Hyprland 0.57 gives named and special workspaces an address and no number.
    fn key(workspace: &Value) -> Option<&Value> {
        let address = workspace.get("address").filter(|address| address.as_str() != Some(""));
        address.or(workspace.get("id").filter(|id| id.as_i64() != Some(0)))
    }
    let hides = |shown: &Value| {
        let Some(wanted) = key(shown) else { return false };
        list(workspaces).find(|workspace| key(workspace) == Some(wanted)).is_some_and(|workspace| {
            // True for a maximized window too.
            workspace["hasfullscreen"] == true || (policy == "windows" && workspace["windows"].as_i64() > Some(0))
        })
    };
    // An open scratchpad lies above the regular workspace.
    let hidden = |monitor: &&Value| hides(&monitor["activeWorkspace"]) || hides(&monitor["specialWorkspace"]);
    list(monitors).filter(hidden).filter_map(|monitor| monitor["name"].as_str().map(Into::into)).collect()
}

/// Outputs plugged in since: they get the clip too, unless they are kept dark.
fn newcomers(outputs: &[String], players: &BTreeMap<String, Player>) -> Vec<String> {
    let (Some(monitors), Ok(rule)) = (ask_hyprland("monitors"), blackout()) else { return vec![] };
    if outputs == ["ALL"] {
        return vec![];
    }
    let wanted = list(&monitors).filter(|monitor| !is_dark(&rule, monitor));
    wanted.filter_map(|monitor| monitor["name"].as_str()).filter(|name| !players.contains_key(*name)).map(Into::into).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn monitor(name: &str, workspace: i64, special: i64) -> Value {
        json!({ "name": name, "activeWorkspace": { "id": workspace }, "specialWorkspace": { "id": special } })
    }

    fn hidden(policy: &str, monitors: Value) -> Vec<String> {
        let workspaces = json!([
            { "id": 1, "windows": 2, "hasfullscreen": false }, { "id": 2, "windows": 1, "hasfullscreen": true },
            { "id": 3, "windows": 0, "hasfullscreen": false }, { "id": -98, "windows": 1, "hasfullscreen": false },
        ]);
        covered(policy, &monitors, &workspaces).into_iter().collect()
    }

    #[test]
    fn covered_pauses_only_behind_fullscreen_or_maximized() {
        assert_eq!(hidden("covered", json!([monitor("A", 1, 0), monitor("B", 2, 0)])), ["B"]);
    }

    #[test]
    fn windows_pauses_any_occupied_visible_workspace() {
        assert_eq!(hidden("windows", json!([monitor("A", 1, 0), monitor("B", 3, 0)])), ["A"]);
        assert_eq!(hidden("windows", json!([monitor("A", 3, -98)])), ["A"], "an open scratchpad counts");
        assert!(hidden("windows", json!([monitor("A", 42, 0)])).is_empty(), "an unknown workspace does not");
    }

    #[test]
    fn workspaces_with_only_an_address_never_collide() {
        let empty = json!({ "address": "1", "id": 1, "windows": 0, "hasfullscreen": false });
        let scratch = json!({ "address": "special:scratchpad", "windows": 1, "hasfullscreen": false });
        let named = json!({ "address": "name:game", "windows": 1, "hasfullscreen": true });
        let idle = json!({ "address": "special:magic", "windows": 0, "hasfullscreen": false });
        let on = |active: &Value, special: Value| json!([{ "name": "A", "activeWorkspace": { "address": active["address"] }, "specialWorkspace": { "address": special } }]);
        for order in [json!([empty, scratch, named, idle]), json!([idle, named, scratch, empty])] {
            assert_eq!(covered("windows", &on(&empty, scratch["address"].clone()), &order).len(), 1);
            assert_eq!(covered("covered", &on(&named, idle["address"].clone()), &order).len(), 1);
            assert_eq!(covered("windows", &on(&empty, "".into()), &order).len(), 0);
        }
    }
}
