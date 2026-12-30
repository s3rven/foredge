//! Setting a wallpaper, and putting it back at login.

use crate::awww::{self, Fit, Motion};
use crate::images::{self, fresh, is_live, key, thumbs};
use crate::library;
use crate::live;
use crate::sys::{self, Fail, Res, env, env_or, first_line, state_dir, state_file, within};
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// The files that say what is on the desktop. Lock screens, bars and theme scripts read them.
struct State {
    current: PathBuf,
    link: PathBuf,
    fit: PathBuf,
    previous: PathBuf,
    accent: PathBuf,
    source_index: PathBuf,
}

impl State {
    fn here() -> State {
        State {
            current: state_file("WALLPAPER_STATE_FILE", "current"),
            link: state_file("WALLPAPER_LINK_FILE", "current-image"),
            fit: state_file("WALLPAPER_PICKER_FIT_STATE", "fit"),
            previous: state_file("WALLPAPER_PICKER_PREVIOUS", "previous"),
            accent: state_file("WALLPAPER_PICKER_CUSTOM_ACCENT", "custom-accent"),
            source_index: state_file("WALLPAPER_PICKER_SOURCE_INDEX", "source-index"),
        }
    }
}

/// The theme colour asked for with this wallpaper. An image palette (matugen's source colour 0 to 3)
/// belongs to its image, so choosing one also lets go of a pinned accent.
enum Colour {
    AsBefore,
    Palette(u8),
    Accent(String),
}

fn colour() -> Res<Colour> {
    // Set but empty means automatic; not set means leave it alone.
    let accent = std::env::var_os("WALLPAPER_PICKER_ACCENT").map(|value| value.to_string_lossy().to_lowercase());
    let palette = env("WALLPAPER_PICKER_PALETTE");
    match (palette, accent) {
        (_, Some(accent)) if !accent.is_empty() && !is_accent(&accent) => {
            Err(Fail::new(2, "Accent must be #RRGGBB, or empty for automatic image colours."))
        }
        (Some(_), Some(accent)) if !accent.is_empty() => Err(Fail::new(2, "Choose an accent or a palette, not both.")),
        (Some(palette), _) => match palette.as_bytes() {
            [index @ b'0'..=b'3'] => Ok(Colour::Palette(index - b'0')),
            _ => Err(Fail::new(2, "Palette must be 0-3.")),
        },
        (None, Some(accent)) if accent.is_empty() => Ok(Colour::Palette(0)),
        (None, Some(accent)) => Ok(Colour::Accent(accent)),
        (None, None) => Ok(Colour::AsBefore),
    }
}

fn is_accent(text: &str) -> bool {
    text.len() == 7 && images::is_colour(text)
}

/// The picker's names for awww's transitions, with their time and direction. Sweeps ease out over
/// about 0.55 s: at 0.32 s they were 90% done in 120 ms, too fast to read as motion.
fn motion(name: &str) -> Motion {
    const SWEEP: &str = ".33,1,.68,1";
    let (kind, seconds, angle, curve) = match name {
        "spotlight-wave" | "spotlight" | "custom" => ("grow", "0.6", "90", SWEEP),
        "iris-close" => ("outer", "0.6", "90", SWEEP),
        "wave-sweep" => ("wave", "0.6", "90", SWEEP),
        "diagonal-wipe" => ("wipe", "0.55", "35", SWEEP),
        "none" | "simple" | "grow" | "outer" | "wave" | "wipe" | "left" | "right" | "top" | "bottom" | "center" | "any"
        | "random" => (name, "0.55", "90", SWEEP),
        _ => ("fade", "0.36", "90", ".4,0,.6,1"),
    };
    let seconds = env_or("WALLPAPER_TRANSITION_DURATION", seconds);
    let is_number = seconds.bytes().all(|b| b.is_ascii_digit() || b == b'.') && seconds.parse::<f64>().is_ok();
    Motion {
        kind: kind.into(),
        seconds: if is_number { seconds } else { "0.36".into() },
        angle: env_or("WALLPAPER_TRANSITION_ANGLE", angle),
        curve: env_or("WALLPAPER_TRANSITION_BEZIER", curve),
    }
}

pub fn apply(given: &OsStr, transition: &str, log: bool) -> Res<()> {
    let unreadable = || Fail::new(1, "Wallpaper is not a readable file.");
    let wallpaper = library::path(given).filter(|path| sys::readable(path)).ok_or_else(unreadable)?;
    if wallpaper.as_os_str().as_bytes().iter().any(|b| matches!(b, b'\t' | b'\n')) {
        return Err(Fail::new(2, "Wallpaper filenames cannot contain tabs or newlines."));
    }
    let colour = colour()?;
    let state = State::here();

    // Of a quick row of choices only the newest is applied, not the whole queue.
    let request = state_dir().join("latest-request");
    let token = sys::token();
    sys::write(&request, token.as_bytes())?;
    let newest = || fs::read(&request).is_ok_and(|now| now == token.as_bytes());
    let _lock = sys::lock(&state_file("WALLPAPER_PICKER_LOCK", "apply.lock"), 20.0)
        .map_err(|_| Fail::new(1, "Another wallpaper apply is still running. Try again."))?;
    if !newest() {
        return Ok(());
    }
    if log {
        sys::log_to(&state_dir().join("last-apply.log"));
    }

    let files = [&state.current, &state.fit, &state.previous, &state.accent, &state.source_index];
    let before = files.map(|file| fs::read(file).ok());
    let old_link = fs::read_link(&state.link).ok();
    let old = first_line(&state.current);
    let old_fit = Fit::saved(&state.fit);
    let mut stage = WAITING;
    let held = sys::hold_signals();
    let changed = change(&wallpaper, old.as_deref(), transition, &colour, &state, &mut stage);
    if let Err(fail) = changed {
        for (file, text) in files.into_iter().zip(before) {
            match text {
                Some(text) if fs::read(file).ok().as_ref() != Some(&text) => drop(sys::write(file, &text)),
                None => drop(fs::remove_file(file)),
                _ => {}
            }
        }
        match old_link {
            Some(target) => drop(sys::link(&target, &state.link)),
            None => drop(fs::remove_file(&state.link)),
        }
        if stage != WAITING
            && let Some(old) = old.filter(|old| old.is_file())
        {
            let _ = awww::show(&old, &old_fit, None);
        }
        // What was said first is the reason; the stage is only where it happened.
        sys::complain(&fail.text);
        sys::complain(&format!("Wallpaper apply failed while {stage} (exit {}).", fail.code));
        sys::notify("The wallpaper was not changed", fail.text.lines().next().unwrap_or(stage));
        return Err(Fail::new(fail.code, ""));
    }
    sys::resume_signals(held);

    // Only memories for later: losing one must not fail this.
    if let Colour::Palette(index) = colour {
        let _ = remember_palette(index, &wallpaper);
    }
    if old.as_ref() != Some(&wallpaper) {
        let _ = log_change(&wallpaper);
    }
    if let Some(hook) = env("WALLPAPER_PICKER_POST_APPLY")
        && newest()
    {
        run_hook(&hook, &wallpaper, &state, !matches!(colour, Colour::AsBefore));
    }
    Ok(())
}

const WAITING: &str = "waiting for the wallpaper daemon";

/// The change itself. Everything it does is undone by its caller when it fails.
fn change(new: &Path, old: Option<&Path>, transition: &str, colour: &Colour, state: &State, stage: &mut &str) -> Res<()> {
    // A missing video dependency must not interrupt the current wallpaper.
    if is_live(new) {
        live::require_tools()?;
    }
    awww::ready()?;
    *stage = "setting the wallpaper";
    let is_other = old != Some(new);
    // A pause belongs to the clip it was made on; choosing another one means playing it.
    if is_live(new) && is_other {
        let _ = fs::remove_file(state_dir().join("live-paused"));
    }
    let mut fit = Fit::new(
        &env_or("WALLPAPER_RESIZE_MODE", ""),
        &env_or("WALLPAPER_SCALING_FILTER", ""),
        &env_or("WALLPAPER_CROP_GRAVITY", ""),
    );
    // A generated flat colour fills the screen even when pictures do not.
    if new.parent() == Some(&state_dir().join("colours"))
        && new.file_name().is_some_and(|name| name.as_bytes().starts_with(b"colour-"))
    {
        fit.resize = "stretch".into();
    }
    let motion = motion(transition);
    let image = awww::show(new, &fit, Some(&motion)).or_else(|_| {
        std::thread::sleep(Duration::from_millis(150));
        awww::show(new, &fit, Some(&motion))
    })?;

    *stage = "saving the wallpaper";
    sys::link(&image, &state.link)?;
    sys::write(&state.fit, format!("{}\n{}\n{}\n", fit.resize, fit.filter, fit.gravity).as_bytes())?;
    if let Some(old) = old.filter(|_| is_other) {
        sys::write(&state.previous, &line(old))?;
    }
    match colour {
        Colour::Accent(accent) => {
            sys::write(&state.accent, format!("{accent}\n").as_bytes())?;
            let _ = fs::remove_file(&state.source_index);
        }
        Colour::Palette(index) => {
            let _ = fs::remove_file(&state.accent);
            sys::write(&state.source_index, format!("{index}\n").as_bytes())?;
        }
        // Colour 3 of the last image is an arbitrary one of this image, or none at all.
        Colour::AsBefore if is_other && state.source_index.is_file() => {
            sys::write(&state.source_index, format!("{}\n", remembered_palette(new)).as_bytes())?;
        }
        Colour::AsBefore => {}
    }
    sys::write(&state.current, &line(new))?;
    Ok(())
}

fn line(path: &Path) -> Vec<u8> {
    [path.as_os_str().as_bytes(), b"\n"].concat()
}

/// "INDEX<TAB>PATH" per wallpaper whose chosen palette is not the first, newest first. It comes back
/// with its image, whatever way that is set.
fn palettes() -> (PathBuf, Vec<Vec<u8>>) {
    let file = state_file("WALLPAPER_PICKER_PALETTES", "palettes");
    let text = fs::read(&file).unwrap_or_default();
    (file, text.split(|&b| b == b'\n').filter(|line| !line.is_empty()).map(Vec::from).collect())
}

fn remembered_palette(path: &Path) -> char {
    palettes()
        .1
        .iter()
        .find_map(|line| match &line[..] {
            [index @ b'0'..=b'3', b'\t', rest @ ..] if rest == path.as_os_str().as_bytes() => Some(*index as char),
            _ => None,
        })
        .unwrap_or('0')
}

fn remember_palette(index: u8, path: &Path) -> std::io::Result<()> {
    let (file, lines) = palettes();
    if index == 0 && lines.is_empty() {
        return Ok(());
    }
    let own = path.as_os_str().as_bytes();
    let first = (index != 0).then(|| [format!("{index}\t").as_bytes(), own].concat());
    let others = lines.into_iter().filter(|line| line.get(2..) != Some(own)).take(499);
    let text: Vec<u8> = first.into_iter().chain(others).flat_map(|line| [&line[..], b"\n"].concat()).collect();
    sys::write(&file, &text)
}

/// "TIME<TAB>PATH" per change: Recent, New and random go by it.
fn log_change(path: &Path) -> std::io::Result<()> {
    let file = state_file("WALLPAPER_PICKER_HISTORY", "history");
    let entry = [sys::timestamp().as_bytes(), b"\t", &line(path)].concat();
    fs::File::options().append(true).create(true).open(file)?.write_all(&entry)
}

/// The user's own script. It cannot undo a wallpaper that is already up.
fn run_hook(hook: &OsStr, wallpaper: &Path, state: &State, chosen: bool) {
    let saved = |file: &Path| fs::read_to_string(file).unwrap_or_default().trim().to_owned();
    // The colour in effect, a pinned one included; CHANGED says whether it was picked just now.
    let accent = Some(saved(&state.accent)).filter(|text| is_accent(text)).unwrap_or_default();
    let index = Some(saved(&state.source_index)).filter(|text| matches!(&**text, "0" | "1" | "2" | "3")).unwrap_or("0".into());
    let mut command = within("10s", hook);
    command
        .arg(wallpaper)
        .env("WALLPAPER_PICKER_CURRENT_IMAGE", fs::read_link(&state.link).unwrap_or(wallpaper.into()))
        .env("WALLPAPER_PICKER_ACCENT", accent)
        .env("WALLPAPER_PICKER_ACCENT_CHANGED", if chosen { "1" } else { "0" })
        .env("WALLPAPER_PICKER_PALETTE_INDEX", index)
        .stdin(Stdio::null());
    // Palettes are previewed from this one; matugen finds other colours in the full image.
    let thumb = thumbs().join(key(wallpaper) + ".jpg");
    if fresh(wallpaper, &thumb) {
        command.env("WALLPAPER_PICKER_THUMBNAIL", thumb);
    }
    if !command.status().is_ok_and(|status| status.success()) {
        sys::complain("Wallpaper set, but the post-apply hook failed or timed out.");
        let log = state_dir().join("last-apply.log");
        sys::notify("Wallpaper set", &format!("The optional post-apply hook failed; see {}.", log.display()));
    }
}

/// Puts the last wallpaper back, for a login or a monitor that came back. `if_lost`: leave a clip
/// that is still playing alone.
pub fn restore(if_lost: bool) -> Res<()> {
    let state = State::here();
    // After an apply that is under way: what it saves is what counts.
    let _lock = sys::lock(&state_file("WALLPAPER_PICKER_LOCK", "apply.lock"), 20.0)?;
    let fit = Fit::saved(&state.fit);
    awww::ready()?;
    let saved = first_line(&state.current);
    if if_lost && saved.as_ref().is_some_and(|path| is_live(path) && path.is_file()) && live::running() {
        return Ok(());
    }
    // Moved, renamed, or on a drive that is not there yet: show the last one that still is. The
    // saved choice stays, so it comes back with its drive.
    let wallpaper = saved.and_then(|path| {
        let history = fs::read(state_file("WALLPAPER_PICKER_HISTORY", "history")).unwrap_or_default();
        let earlier = first_line(&state.previous).into_iter().chain(library::used(&history));
        std::iter::once(path).chain(earlier).find(|path| path.is_file())
    });
    let mut failed = None;
    if let Some(wallpaper) = wallpaper {
        // Hyprland can announce a monitor before awww knows it. A few quick tries, then it is up to
        // whoever called us.
        let deadline = Instant::now() + Duration::from_secs(3);
        for _ in 0..20 {
            match awww::show(&wallpaper, &fit, None) {
                Ok(image) => return Ok(sys::link(&image, &state.link)?),
                Err(fail) => failed = Some(fail),
            }
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Some(fail) = &failed {
            sys::complain(&format!("Could not restore the saved wallpaper (exit {}); trying the awww cache.", fail.code));
        }
    }
    // awww's own memory keeps the desktop usable, but a failure is still one, so it is tried again.
    for step in [sys::output(std::process::Command::new("awww").arg("restore")).map(drop), awww::darken_outputs()] {
        failed = step.err().or(failed);
    }
    failed.map_or(Ok(()), Err)
}
