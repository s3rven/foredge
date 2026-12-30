//! Showing an image on the right screens with awww.
//!
//! Outputs whose name or description matches AWWW_BLACKOUT_MATCH (a regular expression without
//! case, such as a portrait side panel) get a flat colour instead. awww has no memory per output:
//! `awww img` without `-o` repaints all of them, so everything that sets a wallpaper goes through
//! here. Match the description, not the connector: a USB-C monitor can return under another name.

use crate::sys::{self, Fail, Res, env, env_or, has, output, within};
use crate::{images, live};
use regex_lite::{Regex, RegexBuilder};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Waits for awww to answer, starting it if need be. A running process is not yet an open socket.
pub fn ready() -> Res<()> {
    if !has("awww") {
        return Err(Fail::new(127, "Install awww to set wallpapers."));
    }
    let answers = || output(within("1s", "awww").arg("query")).is_ok();
    if answers() {
        return Ok(());
    }
    match unit_state().as_str() {
        // Never a second daemon behind systemd's back. Not waited for: we may be what it waits for.
        "loaded" => {
            output(within("3s", "systemctl").args(["--user", "--no-block", "start", "awww-daemon.service"]))?;
        }
        "masked" => return Err(Fail::new(1, "awww-daemon.service is masked; unmask it before applying a wallpaper.")),
        _ => sys::detach(&mut Command::new("awww-daemon")).map_err(|error| Fail::new(127, format!("awww-daemon: {error}")))?,
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        if answers() {
            return Ok(());
        }
    }
    Err(Fail::new(1, "awww did not become ready; check awww-daemon.service."))
}

/// What systemd knows of the daemon's unit, if this is the session it looks after. A nested
/// compositor shares the user manager but needs a daemon of its own.
fn unit_state() -> String {
    let ask = |args: &[&str]| output(within("2s", "systemctl").arg("--user").args(args)).unwrap_or_default();
    let Some(display) = env("WAYLAND_DISPLAY") else { return String::new() };
    let line = format!("WAYLAND_DISPLAY={}", display.display());
    if !String::from_utf8_lossy(&ask(&["show-environment"])).lines().any(|known| known == line) {
        return String::new();
    }
    let state = ask(&["show", "awww-daemon.service", "--property=LoadState", "--value"]);
    String::from_utf8_lossy(&state).trim().into()
}

/// The outputs to keep dark. An empty setting matches nothing, a broken one is an error.
pub fn blackout() -> Result<Option<Regex>, regex_lite::Error> {
    env("AWWW_BLACKOUT_MATCH").map(|rule| RegexBuilder::new(&rule.to_string_lossy()).case_insensitive(true).build()).transpose()
}

pub fn is_dark(rule: &Option<Regex>, monitor: &Value) -> bool {
    let part = |name: &str| monitor[name].as_str().unwrap_or("");
    rule.as_ref().is_some_and(|rule| rule.is_match(&format!("{} {}", part("name"), part("description"))))
}

struct Routes {
    wallpaper: String,
    dark: String,
    fps: u64,
    motion: bool,
}

/// Which outputs get what, their pace and whether animations are on, in one question to Hyprland.
fn routes() -> Routes {
    let ask = || {
        env("HYPRLAND_INSTANCE_SIGNATURE")?;
        let text = output(Command::new("hyprctl").args(["-j", "--batch", "monitors; getoption animations:enabled"])).ok()?;
        let mut answers = serde_json::Deserializer::from_slice(&text).into_iter::<Value>();
        let monitors = answers.next()?.ok()?;
        let rule = blackout().ok()?;
        let (dark, lit): (Vec<_>, Vec<_>) =
            monitors.as_array()?.iter().filter(|m| m["name"].is_string()).partition(|m| is_dark(&rule, m));
        let names = |list: &[&Value]| list.iter().filter_map(|m| m["name"].as_str()).collect::<Vec<_>>().join(",");
        let rate = lit.iter().filter_map(|m| m["refreshRate"].as_f64()).fold(60.0, f64::max);
        Some(Routes {
            wallpaper: names(&lit),
            dark: names(&dark),
            fps: rate.round().min(240.0) as u64,
            // An option Hyprland does not know is answered in plain text, even with -j.
            motion: moving(&answers.next().and_then(Result::ok).unwrap_or_default()),
        })
    };
    ask().unwrap_or(Routes { wallpaper: String::new(), dark: String::new(), fps: 60, motion: true })
}

/// The answer to `getoption animations:enabled`: a bool, or a number in older versions.
pub fn moving(option: &Value) -> bool {
    option["bool"].as_bool().unwrap_or(option["int"].as_i64() != Some(0))
}

/// How an image fills a screen; awww's own words, and only those.
pub struct Fit {
    pub resize: String,
    pub filter: String,
    pub gravity: String,
}

impl Fit {
    pub fn new(resize: &str, filter: &str, gravity: &str) -> Fit {
        let known = |value: &str, all: &[&str], default: &str| if all.contains(&value) { value } else { default }.to_owned();
        const GRAVITIES: [&str; 9] =
            ["top-left", "top", "top-right", "left", "center", "right", "bottom-left", "bottom", "bottom-right"];
        Fit {
            resize: known(resize, &["crop", "fit", "stretch", "no"], "crop"),
            filter: known(filter, &["Nearest", "Bilinear", "CatmullRom", "Mitchell", "Lanczos3"], "CatmullRom"),
            gravity: known(gravity, &GRAVITIES, "center"),
        }
    }

    /// As the last apply left it, for a restore at login. People edit that file.
    pub fn saved(file: &Path) -> Fit {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let mut lines = text.lines();
        let mut next = || lines.next().unwrap_or("");
        Fit::new(next(), next(), next())
    }
}

/// How one wallpaper becomes the next.
pub struct Motion {
    pub kind: String,
    pub seconds: String,
    pub angle: String,
    pub curve: String,
}

/// Puts a wallpaper on the desktop and gives the image that is there now. No motion: at once.
pub fn show(wallpaper: &Path, fit: &Fit, motion: Option<&Motion>) -> Res<PathBuf> {
    // What is missing is found out before the current wallpaper is touched.
    if images::is_live(wallpaper) {
        live::require_tools()?;
    }
    let image = images::for_desktop(wallpaper)?;
    // Any change ends the running clip; a new one shows its still here first.
    live::stop();
    let routes = routes();
    let motion = motion.filter(|motion| routes.motion && motion.kind != "none");
    let everywhere = routes.dark.is_empty();
    let mut result = Ok(());
    if everywhere || !routes.wallpaper.is_empty() {
        let mut command = Command::new("awww");
        command.arg("img").arg(&image);
        if !everywhere {
            command.args(["-o", &routes.wallpaper]);
        }
        command.args(["--resize", &fit.resize, "--filter", &fit.filter, "--crop-gravity", &fit.gravity]);
        command.args(["--transition-type", motion.map_or("none", |motion| &motion.kind)]);
        if let Some(motion) = motion {
            command.args(["--transition-duration", &motion.seconds, "--transition-angle", &motion.angle]);
            command.args(["--transition-bezier", &motion.curve]);
            command.args(["--transition-pos", &env_or("WALLPAPER_TRANSITION_POS", "center")]);
            command.args(["--transition-wave", &env_or("WALLPAPER_TRANSITION_WAVE", "24,18")]);
        }
        command.args(["--transition-fps", &env_or("WALLPAPER_TRANSITION_FPS", &routes.fps.to_string())]);
        result = output(&mut command).map(drop);
    }
    // Each is tried, and either one failing is a failure.
    result = result.and(darken(&routes.dark));
    if result.is_ok() && images::is_live(wallpaper) && (everywhere || !routes.wallpaper.is_empty()) {
        // Without a word from the compositor awww painted every output: mpvpaper calls that ALL.
        let outputs = if routes.wallpaper.is_empty() { "ALL" } else { &routes.wallpaper };
        let wait = motion.and_then(|motion| motion.seconds.parse().ok()).unwrap_or(0.0);
        result = live::start(wallpaper, outputs, wait);
    }
    result.map(|()| image)
}

fn darken(outputs: &str) -> Res<()> {
    if outputs.is_empty() {
        return Ok(());
    }
    let colour = env_or("AWWW_BLACKOUT_COLOR", "0x000000");
    output(Command::new("awww").args(["img", &colour, "-o", outputs, "--transition-type", "none"])).map(drop)
}

pub fn darken_outputs() -> Res<()> {
    darken(&routes().dark)
}
