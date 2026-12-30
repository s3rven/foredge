//! Everything behind the `foredge` command: the library scan, thumbnails and palettes, setting a
//! wallpaper, live wallpapers. The picker itself is QML, in ui/.

mod apply;
mod awww;
mod images;
mod import;
mod library;
mod live;
mod picker;
mod sys;

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::ExitCode;
use sys::{Fail, Res};

const USAGE: &str = "\
foredge                 open the picker; again closes it
foredge set FILE        set a picture or a clip
foredge random          set another still at random, not one you just had
foredge previous        go back to the last wallpaper; again swaps back
foredge live [ACTION]   toggle, pause, resume or status of a live wallpaper
foredge import FILE...  add clips, converted to play cheaply
foredge restore         put the wallpaper back; run it at login";

fn main() -> ExitCode {
    // The picker's own lock must not live on in what it starts; and state is nobody else's business.
    unsafe {
        libc::close_range(3, libc::c_uint::MAX, 0);
        libc::umask(0o077);
    }
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match command(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(fail) => {
            if !fail.text.is_empty() {
                sys::complain(&fail.text);
            }
            // Mostly run from a keybind, where nobody sees stderr.
            if fail.notify {
                sys::notify(&fail.text, "");
            }
            ExitCode::from(fail.code as u8)
        }
    }
}

fn command(args: &[OsString]) -> Res<()> {
    let (name, rest) = args.split_first().map_or(("open", args), |(name, rest)| (name.to_str().unwrap_or(""), rest));
    match (name, rest) {
        ("open", _) => picker::open(),
        ("set", [file]) => {
            if !sys::readable(Path::new(file)) {
                return Err(Fail::new(66, format!("Not a readable file: {}", file.display())).loud());
            }
            set(file)
        }
        ("random", _) => {
            let rows = library::scan(&library::folder())?;
            let chosen = library::random(&rows).ok_or(Fail::new(1, "No other still wallpapers in the library.").loud())?;
            set(chosen.as_os_str())
        }
        ("previous", _) => {
            let path = sys::first_line(&sys::state_file("WALLPAPER_PICKER_PREVIOUS", "previous"));
            let path = path.ok_or(Fail::new(1, "No previous wallpaper.").loud())?;
            if !path.is_file() {
                return Err(Fail::new(1, "The previous wallpaper is no longer on disk.").loud());
            }
            set(path.as_os_str())
        }
        ("live", [run, clip, outputs]) if run == "run" => live::run(Path::new(clip), &outputs.to_string_lossy()),
        ("live", _) => live::command(rest),
        ("import", _) => import::import(rest),
        ("restore", []) => apply::restore(false),
        ("help" | "-h" | "--help", _) => {
            sys::print(format!("{USAGE}\n").as_bytes());
            Ok(())
        }

        // What the picker and theme hooks ask for.
        ("restore", [only]) if only == "if-lost" => apply::restore(true),
        ("apply", [file, how]) => apply::apply(file, &how.to_string_lossy(), sys::is_on("WALLPAPER_PICKER_LOG")),
        ("scan", []) => library::list(&library::folder()),
        ("scan", [folder]) => library::list(Path::new(folder)),
        ("fill", [folder]) => library::fill(Path::new(folder)),
        ("colours", [file]) => images::palettes(file).map(|text| sys::print(text.as_bytes())),
        ("thumb", [file, target]) => images::make_thumb(Path::new(file), Path::new(target)).ok_or(Fail::new(1, "")),
        ("size", [file]) => {
            let size = images::size(Path::new(file)).ok_or(Fail::new(1, ""))?;
            sys::print(size.as_bytes());
            Ok(())
        }
        ("seed", [file]) => {
            if let Some(seed) = images::grey_seed(Path::new(file)) {
                sys::print(format!("{seed}\n").as_bytes());
            }
            Ok(())
        }
        ("untrash", [file]) => library::untrash(Path::new(file)),
        ("live-later", [wait, token, clip, outputs]) => {
            live::start_later(&wait.to_string_lossy(), &token.to_string_lossy(), Path::new(clip), &outputs.to_string_lossy())
        }
        _ => Err(Fail::new(2, USAGE)),
    }
}

fn set(file: &OsStr) -> Res<()> {
    apply::apply(file, &sys::env_or("WALLPAPER_TRANSITION", "soft-fade"), true)
}
