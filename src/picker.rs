//! Opening the picker window.

use crate::sys::{self, Fail, Res, cache_dir, env, env_or, has, output, state_dir};
use crate::{awww, library};
use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn open() -> Res<()> {
    let shell = env_or("FOREDGE_QUICKSHELL", "quickshell");
    if !has(&shell) && !Path::new(&shell).is_file() {
        return Err(Fail::new(127, "Install Quickshell to open the wallpaper picker.").loud());
    }
    let runtime = env("XDG_RUNTIME_DIR").map(PathBuf::from).ok_or(Fail::new(1, "XDG_RUNTIME_DIR is not set.").loud())?;
    let root = PathBuf::from(env("FOREDGE_ROOT").ok_or(Fail::new(1, "Start the picker with the foredge script."))?);
    let ui = root.join("ui");
    fs::create_dir_all(state_dir())?;
    fs::create_dir_all(cache_dir())?;

    let path = runtime.join("foredge.lock");
    let lock = match sys::lock(&path, 0.0) {
        Ok(lock) => lock,
        // Open: close it. Already on its way out: this is a wish for a new one, so wait for it.
        Err(_) => {
            let answer = output(Command::new(&shell).arg("-p").arg(&ui).args(["ipc", "call", "picker", "close"]));
            if answer.is_ok_and(|text| String::from_utf8_lossy(&text).contains("closing")) {
                return Ok(());
            }
            let Ok(lock) = sys::lock(&path, 1.5) else { return Ok(()) };
            lock
        }
    };
    let log = runtime.join("foredge.log");
    let file = File::create(&log)?;
    let mut command = Command::new(&shell);
    command.arg("-p").arg(&ui).arg("--no-color").stdout(file.try_clone()?).stderr(file);
    command.env("FOREDGE_COMMAND", root.join("foredge")).env("FOREDGE_STATE", state_dir()).env("FOREDGE_CACHE", cache_dir());
    command.env("WALLPAPER_DIR", library::folder());
    command.env("QT_QPA_PLATFORM", "wayland").env("QT_QPA_PLATFORMTHEME", "").env("QT_QUICK_CONTROLS_STYLE", "");
    // Clips decode through VA-API. Qt also tries every encoder before it plays anything, and
    // NVIDIA's would wake a sleeping card.
    for name in ["QT_FFMPEG_DECODING_HW_DEVICE_TYPES", "QT_FFMPEG_ENCODING_HW_DEVICE_TYPES"] {
        command.env(name, env_or(name, "vaapi"));
    }
    // Big movement off in Hyprland is off here too.
    if env("HYPRLAND_INSTANCE_SIGNATURE").is_some()
        && let Ok(answer) = output(Command::new("hyprctl").args(["getoption", "animations:enabled", "-j"]))
        && !awww::moving(&serde_json::from_slice(&answer).unwrap_or_default())
    {
        command.env("FOREDGE_STILL", "1");
    }
    // The window holds the lock too, so it stays held if this process is ended before it.
    let held = lock.as_raw_fd();
    unsafe {
        command
            .pre_exec(move || if libc::fcntl(held, libc::F_SETFD, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) })
    };
    let status = command.status()?;
    // Closing is 0 and being told to stop is a signal; the rest is a window that could not load.
    if status.success() || status.signal().is_some() || matches!(status.code(), Some(130 | 137 | 143)) {
        return Ok(());
    }
    Err(Fail::new(status.code().unwrap_or(1), format!("The picker could not open. {} says why.", log.display())).loud())
}
