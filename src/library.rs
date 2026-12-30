//! The pictures: listing them, keeping their previews, drawing one at random, the trash.

use crate::images::{self, fresh, is_live, key, stills, thumbs};
use crate::sys::{self, Fail, Res, env, state_file};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

pub fn folder() -> PathBuf {
    sys::folder("WALLPAPER_DIR", "Pictures/wallpaper")
}

pub struct Row {
    pub path: PathBuf,
    pub current: bool,
    folder: String,
    /// When the file arrived or changed here. Unpacked and downloaded pictures keep an old
    /// modification time, and the picker's New row would miss them.
    since: i64,
}

/// The name the library lists a picture under. The library folder itself is resolved, links inside
/// it are kept: a linked picture is that page, not the file it points to.
pub fn path(given: &OsStr) -> Option<PathBuf> {
    let plain = |path: &Path| {
        std::path::absolute(path).ok().map(|path| {
            path.components().fold(PathBuf::new(), |mut out, part| {
                if part == Component::ParentDir {
                    out.pop();
                } else {
                    out.push(part);
                }
                out
            })
        })
    };
    let path = plain(Path::new(given)).filter(|path| path.exists())?;
    let typed = plain(&folder())?;
    let real = typed.canonicalize().unwrap_or(typed.clone());
    match path.strip_prefix(&typed) {
        Ok(inside) => Some(real.join(inside)),
        Err(_) if path.starts_with(&real) => Some(path),
        Err(_) => Path::new(given).canonicalize().ok(),
    }
}

/// Lists are lines with tabs between the fields.
fn fits_a_line(path: &Path) -> bool {
    !path.as_os_str().as_bytes().iter().any(|b| matches!(b, b'\n' | b'\t'))
}

pub fn scan(folder: &Path) -> Res<Vec<Row>> {
    if !folder.is_dir() {
        return Err(Fail::new(1, format!("Wallpaper folder not found: {}", folder.display())));
    }
    if fs::read_dir(folder).is_err() {
        return Err(Fail::new(1, format!("Wallpaper folder is not readable: {}", folder.display())));
    }
    // One spelling for relative, linked and slash-ended paths: the cache is keyed by it.
    let folder = folder.canonicalize()?;
    if !fits_a_line(&folder) {
        return Err(Fail::new(1, "The library folder cannot contain tabs or newlines."));
    }
    let depth = env("WALLPAPER_SCAN_DEPTH").and_then(|d| d.to_str()?.parse().ok()).filter(|d| (1..=5).contains(d)).unwrap_or(3);
    let mut found = Vec::new();
    walk(&folder, depth, &mut Vec::new(), &mut found);
    found.sort();

    // Settings files end in a newline; anything else in there is not one path.
    let current = fs::read(state_file("WALLPAPER_STATE_FILE", "current")).unwrap_or_default();
    let current = sys::path_from(current.trim_ascii_end());
    let current = (fits_a_line(&current) && current.is_file()).then_some(current);
    let mut rows: Vec<Row> = found
        .into_iter()
        .map(|(path, since)| {
            let name = path.strip_prefix(&folder).ok().and_then(Path::parent).unwrap_or(Path::new(""));
            let name = if name.as_os_str().is_empty() { "Root".into() } else { name.to_string_lossy().into_owned() };
            Row { current: current.as_ref() == Some(&path), path, folder: name, since }
        })
        .collect();
    // The wallpaper of now is a page too, wherever it lies, and the first one.
    if env("WALLPAPER_INCLUDE_CURRENT").is_none_or(|v| v != "0")
        && let Some(path) = current
    {
        let row = match rows.iter().position(|row| row.current) {
            Some(at) => rows.remove(at),
            None => Row { since: fs::metadata(&path)?.ctime(), path, current: true, folder: "Current".into() },
        };
        rows.insert(0, row);
    }
    Ok(rows)
}

/// Links count as what they point to. Hidden names are left out: a trash on the same drive,
/// half-made imports, the ._ files a Mac leaves behind.
fn walk(folder: &Path, depth: u8, above: &mut Vec<(u64, u64)>, found: &mut Vec<(PathBuf, i64)>) {
    const PICTURES: [&str; 10] = ["jpg", "jpeg", "png", "webp", "gif", "avif", "jxl", "mp4", "webm", "mkv"];
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().as_bytes().starts_with(b".") || !fits_a_line(&path) {
            continue;
        }
        let Ok(about) = fs::metadata(&path) else { continue };
        if about.is_file() && images::has_ending(&path, &PICTURES) {
            found.push((path, about.ctime()));
        } else if about.is_dir() && depth > 1 && !above.contains(&(about.dev(), about.ino())) {
            above.push((about.dev(), about.ino())); // a link back up would list everything again
            walk(&path, depth - 1, above, found);
            above.pop();
        }
    }
}

/// Prints a line per wallpaper for the picker, then has missing previews made in the background:
/// path, name, preview, current, colour, folder, time, brightness
pub fn list(folder: &Path) -> Res<()> {
    let rows = scan(folder)?;
    let (thumbs, stills) = (thumbs(), stills());
    let mut text = Vec::new();
    let mut missing = false;
    for row in &rows {
        let key = key(&row.path);
        let mut shown = thumbs.join(format!("{key}.jpg"));
        if !fresh(&row.path, &shown) {
            missing = true;
            // Never decode a clip before reporting the library; the picker knows one by its ending.
            let still = stills.join(format!("{key}.png"));
            shown = if is_live(&row.path) && fresh(&row.path, &still) { still } else { row.path.clone() };
        }
        let hint = images::read_hint(&row.path, &thumbs.join(format!("{key}.color")));
        missing |= hint.is_none();
        let (colour, light) = hint.unwrap_or_default();
        let name = row.path.file_name().unwrap_or_default();
        let (current, since) = (if row.current { "1" } else { "0" }, row.since.to_string());
        let fields = [
            row.path.as_os_str().as_bytes(),
            name.as_bytes(),
            shown.as_os_str().as_bytes(),
            current.as_bytes(),
            colour.as_bytes(),
            row.folder.as_bytes(),
            since.as_bytes(),
            light.as_bytes(),
        ];
        text.extend(fields.join(&b'\t'));
        text.push(b'\n');
    }
    sys::print(&text);
    if !sys::is_on("WALLPAPER_PICKER_CACHE_ONLY") && (missing || sys::is_on("WALLPAPER_PICKER_PRUNE_CACHE")) {
        // Its own process group, so it goes on when the picker or the terminal does not.
        sys::detach(Command::new(sys::ourselves()).arg("fill").arg(folder).process_group(0))?;
    }
    Ok(())
}

/// Makes the previews and colours that are missing. One at a time: a second one waits, then finds
/// most of the work done.
pub fn fill(folder: &Path) -> Res<()> {
    let _lock = sys::lock(&thumbs().join(".refresh.lock"), 20.0)?;
    let rows = scan(folder)?;
    // Previews of other folders are worth keeping, so old ones only go when asked for, and never on
    // the word of a scan that found nothing.
    if sys::is_on("WALLPAPER_PICKER_PRUNE_CACHE") && rows.iter().any(|row| row.folder != "Current") {
        prune(&rows);
    }
    // Clips last: a batch of damaged ones must not keep every worker from the pictures.
    let (clips, pictures): (Vec<_>, Vec<_>) = rows.into_iter().map(|row| row.path).partition(|path| is_live(path));
    let queue = Mutex::new(pictures.into_iter().chain(clips));
    let next = || queue.lock().ok()?.next();
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(path) = next() {
                    complete(&path);
                }
            });
        }
    });
    Ok(())
}

fn complete(path: &Path) -> Option<()> {
    let (thumb, hint) = (thumbs().join(key(path) + ".jpg"), thumbs().join(key(path) + ".color"));
    images::make_thumb(path, &thumb)?;
    if images::read_hint(path, &hint).is_none() { images::make_hint(path, &thumb, &hint) } else { Some(()) }
}

fn prune(rows: &[Row]) {
    let mut keep = HashSet::new();
    for row in rows {
        let key = key(&row.path);
        keep.extend(["jpg", "color", "schemes-v1"].map(|kind| thumbs().join(format!("{key}.{kind}"))));
        keep.insert(stills().join(format!("{key}.{}", if is_live(&row.path) { "png" } else { "jpg" })));
    }
    // Only finished files: what another run is writing right now ends in .tmp or has no such name.
    let ours = |path: &Path| images::has_ending(path, &["jpg", "color", "schemes-v1", "palette-v1"]);
    let still = |path: &Path| {
        images::has_ending(path, &["jpg", "png"])
            && path.file_stem().is_some_and(|stem| stem.len() == 40 && stem.as_bytes().iter().all(u8::is_ascii_hexdigit))
    };
    let files = |folder: PathBuf| fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let made_by_us = files(thumbs()).filter(|path| ours(path)).chain(files(stills()).filter(|path| still(path)));
    for path in made_by_us {
        if !keep.contains(&path) {
            let _ = fs::remove_file(path);
        }
    }
}

// --- a random one ---

pub fn random(rows: &[Row]) -> Option<PathBuf> {
    let history = fs::read(state_file("WALLPAPER_PICKER_HISTORY", "history")).unwrap_or_default();
    // A new hasher is keyed by the system's randomness; that is all this needs.
    choose(rows, &used(&history), |n| std::hash::RandomState::new().build_hasher().finish() as usize % n)
}

/// The paths of the history, "TIME<TAB>PATH" per change, newest first.
pub fn used(history: &[u8]) -> Vec<PathBuf> {
    let after_tab = |line: &[u8]| line.iter().position(|&b| b == b'\t').map(|at| sys::path_from(&line[at + 1..]));
    history.split(|&b| b == b'\n').rev().filter_map(after_tab).collect()
}

/// A picture is drawn first and then one of its variants, so 36 recolours of one image do not make
/// it 36 times as likely. The ones used last rest until half of the library has had a turn. Clips
/// stay a choice made by hand: a shuffle should not start a video decoder on battery.
fn choose(rows: &[Row], used: &[PathBuf], pick: impl Fn(usize) -> usize) -> Option<PathBuf> {
    let by_stem: HashMap<PathBuf, &PathBuf> = rows.iter().map(|row| (row.path.with_extension(""), &row.path)).collect();
    // "lake-red.png" beside "lake.png" is a variant of it, as in ui/library.js.
    let root = |path: &Path| {
        let stem = path.with_extension("");
        let name = stem.file_name().unwrap_or_default().as_bytes();
        let dashes = name.iter().enumerate().skip(1).filter(|(_, b)| **b == b'-');
        let mut shorter = dashes.map(|(at, _)| stem.with_file_name(OsStr::from_bytes(&name[..at])));
        shorter.find_map(|stem| by_stem.get(&stem).copied()).cloned().unwrap_or(path.into())
    };
    let mut stacks: BTreeMap<PathBuf, Vec<&PathBuf>> = BTreeMap::new();
    for row in rows {
        let top = row.folder.split('/').next().unwrap_or("").to_lowercase();
        // A GIF moves too.
        if !row.current && top != "archive" && top != "old" && !is_live(&row.path) && !images::has_ending(&row.path, &["gif"]) {
            stacks.entry(root(&row.path)).or_default().push(&row.path);
        }
    }
    let mut resting = stacks.len() / 2;
    for path in used {
        if resting > 0 && stacks.remove(&root(path)).is_some() {
            resting -= 1;
        }
    }
    let stack = (!stacks.is_empty()).then(|| pick(stacks.len())).and_then(|at| stacks.into_values().nth(at))?;
    Some(stack[pick(stack.len())].clone())
}

// --- the trash ---

/// Puts a file back where it was thrown away. `gio trash --restore` needs a running gvfs; the trash
/// is only two folders, `files` and `info`, in the home data folder or at the top of another drive.
pub fn untrash(path: &Path) -> Res<()> {
    let path = std::path::absolute(path)?;
    let user = unsafe { libc::getuid() }.to_string();
    let mut trashes = vec![(sys::folder("XDG_DATA_HOME", ".local/share").join("Trash"), PathBuf::from("/"))];
    for top in path.ancestors().skip(1) {
        trashes.push((top.join(format!(".Trash-{user}")), top.into()));
        trashes.push((top.join(".Trash").join(&user), top.into()));
    }
    let mut found = Vec::new();
    for (trash, top) in trashes {
        for entry in fs::read_dir(trash.join("info")).into_iter().flatten().flatten() {
            let info = entry.path();
            let Some(name) = info.file_name().and_then(|name| name.as_bytes().strip_suffix(b".trashinfo")) else { continue };
            let kept = trash.join("files").join(OsStr::from_bytes(name));
            let text = fs::read(&info).unwrap_or_default();
            let Some(was) = text.split(|&b| b == b'\n').find_map(|line| line.strip_prefix(b"Path=")) else { continue };
            if top.join(unquoted(was)) == path && kept.symlink_metadata().is_ok() {
                found.push((entry.metadata()?.modified()?, info, kept));
            }
        }
    }
    let (_, info, kept) = found.into_iter().max().ok_or(Fail::new(1, "It is not in the trash."))?;
    if path.symlink_metadata().is_ok() {
        return Err(Fail::new(1, "Another file has taken its place."));
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // The home trash can be on another drive than the picture was.
    if fs::rename(&kept, &path).is_err() {
        fs::copy(&kept, &path).inspect_err(|_| drop(fs::remove_file(&path)))?;
        fs::remove_file(&kept)?;
    }
    fs::remove_file(info)?;
    Ok(())
}

/// "50%25%20bl%C3%A5" as the bytes it stands for.
fn unquoted(text: &[u8]) -> PathBuf {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let code = text.get(at + 1..at + 3).and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        match code.filter(|_| text[at] == b'%') {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(text[at]);
                at += 1;
            }
        }
    }
    sys::path_from(&out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn row(path: &str, current: bool) -> Row {
        let folder = path.rsplit_once('/').unwrap().0.into();
        Row { path: Path::new("/w").join(path), current, folder, since: 1 }
    }

    /// The first choice, and how many there were each time.
    fn draw(rows: &[Row], history: &str) -> (Option<String>, Vec<usize>) {
        let offered = RefCell::new(vec![]);
        let first = choose(rows, &used(history.as_bytes()), |n| {
            offered.borrow_mut().push(n);
            0
        });
        (first.map(|path| path.display().to_string()), offered.into_inner())
    }

    #[test]
    fn a_stack_counts_once_and_clips_archive_and_current_never() {
        let mut rows: Vec<Row> = [
            "Sea/a.png",
            "Sea/a-red.png",
            "Sea/a-red-v2.png",
            "Sea/b.png",
            "Live/rain.MP4",
            "Archive/x.png",
            "Archive/dark/y.png",
        ]
        .map(|path| row(path, false))
        .into();
        rows.push(row("Sea/now.png", true));
        assert_eq!(draw(&rows, ""), (Some("/w/Sea/a.png".into()), vec![2, 3]));
    }

    #[test]
    fn nothing_else_to_show() {
        assert_eq!(draw(&[row("Sea/now.png", true)], "").0, None);
        assert_eq!(draw(&["archive/x.png", "Old/y.png", "Live/anim.gif"].map(|path| row(path, false)), "").0, None);
    }

    #[test]
    fn pictures_used_lately_rest_until_half_the_library_had_a_turn() {
        let rows = ["Sea/a.png", "Sea/b.png", "Sea/b-red.png", "Sea/c.png", "Sea/d.png"].map(|path| row(path, false));
        let past: String =
            ["c", "a", "gone", "b-red", "a"].map(|name| format!("2026-01-01T00:00:00+0200\t/w/Sea/{name}.png\n")).concat();
        assert_eq!(draw(&rows, &past), (Some("/w/Sea/c.png".into()), vec![2, 1]));
        assert_eq!(draw(&rows[..1], &past).0, Some("/w/Sea/a.png".into()));
    }
}
