//! `foredge import`: downloaded videos as live wallpapers.
//!
//! Downloads are usually 4K at up to 60 fps, which costs decoding and a full-screen repaint per
//! frame for pixels the panel cannot show. Each is encoded once to fill the largest output, at a
//! capped frame rate, without audio. Smaller ones are only cropped to the output's shape: mpv
//! scales up for free. Short clips are repeated inside the file, because mpv drops a frame each
//! time it seeks back to the start: a 5 s clip hitches every 5 s, a 30 s file twice a minute.

use crate::awww::{blackout, is_dark};
use crate::library;
use crate::sys::{self, Fail, Res, env, env_or, has, output, within};
use regex_lite::Regex;
use serde_json::Value;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Target {
    folder: PathBuf,
    size: (u64, u64),
    fps: u64,
    shortest: f64,
}

pub fn import(files: &[OsString]) -> Res<()> {
    if files.is_empty() {
        return Err(Fail::new(2, "Usage: foredge import VIDEO..."));
    }
    if let Some(tool) = ["ffmpeg", "ffprobe"].into_iter().find(|tool| !has(tool)) {
        return Err(Fail::new(127, format!("Video preparation requires {tool}.")));
    }
    let wrong = |what: &str, value: &str| Fail::new(2, format!("Invalid {what}: {value}"));
    let (fps, shortest) = (env_or("WALLPAPER_LIVE_FPS", "30"), env_or("WALLPAPER_LIVE_MIN_LOOP", "30"));
    let target = Target {
        folder: env("WALLPAPER_LIVE_DIR").map_or_else(|| library::folder().join("Live"), PathBuf::from),
        size: match env("WALLPAPER_LIVE_SIZE") {
            Some(size) => parse_size(&size.to_string_lossy()).ok_or_else(|| wrong("size", &size.to_string_lossy()))?,
            None => largest_output().unwrap_or((1920, 1080)),
        },
        fps: fps.parse().ok().filter(|fps| *fps > 0).ok_or_else(|| wrong("frame rate", &fps))?,
        shortest: shortest
            .parse()
            .ok()
            .filter(|s: &f64| s.is_finite() && *s >= 0.0)
            .ok_or_else(|| wrong("minimum duration", &shortest))?,
    };
    fs::create_dir_all(&target.folder)?;
    let mut skipped = false;
    for file in files {
        let file = Path::new(file);
        let name = file.file_name().unwrap_or_default().display();
        // Ctrl+C reaches ffmpeg by itself; we stay to clear up what it leaves.
        let held = sys::hold_signals();
        match one(file, &target) {
            Ok(done) => sys::print(format!("{name} -> {done}\n").as_bytes()),
            Err(fail) => {
                sys::complain(&format!("skip {name}: {}", fail.text));
                skipped = true;
            }
        }
        sys::resume_signals(held);
    }
    if skipped { Err(Fail::new(1, "")) } else { Ok(()) }
}

fn parse_size(text: &str) -> Option<(u64, u64)> {
    let (w, h) = text.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?)).filter(|(w, h)| *w > 0 && *h > 0)
}

/// In real pixels.
fn largest_output() -> Option<(u64, u64)> {
    let area = |size: &(u64, u64)| size.0 * size.1;
    let hyprland = || {
        env("HYPRLAND_INSTANCE_SIGNATURE")?;
        let monitors: Value = serde_json::from_slice(&output(Command::new("hyprctl").args(["monitors", "-j"])).ok()?).ok()?;
        let rule = blackout().ok()?;
        let lit = monitors.as_array()?.iter().filter(|monitor| !is_dark(&rule, monitor));
        lit.filter_map(|monitor| {
            let (w, h) = (monitor["width"].as_u64()?, monitor["height"].as_u64()?);
            // A turned output shows its mode sideways.
            Some(if monitor["transform"].as_u64().unwrap_or(0) % 2 == 1 { (h, w) } else { (w, h) })
        })
        .max_by_key(area)
    };
    // Elsewhere awww knows the outputs, in logical pixels.
    let awww = || {
        let groups: Value = serde_json::from_slice(&output(within("2s", "awww").args(["query", "--json"])).ok()?).ok()?;
        let outputs = groups.as_object()?.values().filter_map(Value::as_array).flatten();
        outputs
            .filter_map(|output| {
                let real = |side: &str| Some((output[side].as_f64()? * output["scale"].as_f64()?).round() as u64);
                Some((real("width")?, real("height")?))
            })
            .max_by_key(area)
    };
    hyprland().or_else(awww)
}

fn one(file: &Path, target: &Target) -> Res<String> {
    let fail = |text: &str| Fail::new(1, text);
    let source = file.canonicalize().ok().filter(|path| path.is_file()).ok_or(fail("not found"))?;
    // Download sites append themselves: "-live-wallpaper-wallsflow-com", "-moewalls-com".
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let base = Regex::new("(-live-wallpaper)?-[a-z0-9]+-com$").map_or(stem.clone(), |site| site.replace(&stem, ""));
    let name = format!("{}.mp4", if base.is_empty() { stem } else { base });
    let finished = target.folder.join(&name);
    if finished.symlink_metadata().is_ok() {
        return Err(fail(&format!("{} already exists", finished.display())));
    }
    let (fps, w, h) = geometry(&source, target).ok_or(fail("could not read video geometry"))?;
    // Hidden: a picker opened meanwhile must not list it.
    let tmp = target.folder.join(format!(".{name}.{}.tmp.mp4", std::process::id()));
    let longer = tmp.with_extension("loop.mp4");
    let made = (|| {
        let ffmpeg = || {
            let mut command = Command::new("ffmpeg");
            command.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"]);
            command
        };
        let filter = format!("fps={fps},scale={w}:{h}:force_original_aspect_ratio=increase:flags=lanczos,crop={w}:{h}");
        let mut encode = ffmpeg();
        encode.arg("-i").arg(&source).args(["-an", "-vf", &filter, "-c:v", "libx264", "-preset", "slow", "-crf", "20"]);
        encode.args(["-profile:v", "high", "-pix_fmt", "yuv420p", "-g", &(fps * 2).to_string(), "-movflags", "+faststart"]);
        step(encode.arg(&tmp), "video encoding failed")?;

        let seconds =
            output(Command::new("ffprobe").args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(&tmp));
        let seconds = seconds.ok().and_then(|text| String::from_utf8_lossy(&text).trim().parse::<f64>().ok());
        let seconds = seconds.filter(|seconds| *seconds > 0.0).ok_or(fail("could not read clip duration"))?;
        let times = (target.shortest / seconds).ceil().max(1.0) as u64;
        if times > 1 {
            let mut repeat = ffmpeg();
            repeat.args(["-stream_loop", &(times - 1).to_string(), "-i"]).arg(&tmp).args([
                "-c",
                "copy",
                "-movflags",
                "+faststart",
            ]);
            step(repeat.arg(&longer), "extending the video loop failed")?;
            fs::rename(&longer, &tmp)?;
        }
        // Another import may have made the same file meanwhile; mv knows how not to replace it.
        let _ = output(Command::new("mv").args(["-nT", "--"]).arg(&tmp).arg(&finished));
        if tmp.exists() {
            return Err(fail("destination already exists or could not be saved"));
        }
        Ok(format!("{} ({w}x{h}, {fps} fps, {times}x loop)", finished.display()))
    })();
    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(&longer);
    made
}

fn step(command: &mut Command, failed: &str) -> Res<()> {
    let done = output(command);
    if sys::told_to_stop() {
        return Err(Fail::new(1, "stopped"));
    }
    done.map(drop).map_err(|fail| Fail::new(1, format!("{failed}\n{}", fail.text)))
}

/// Frame rate and size to encode: cropped to the target's shape, shrunk only when larger.
fn geometry(source: &Path, target: &Target) -> Option<(u64, u64, u64)> {
    let about = output(
        Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=avg_frame_rate,width,height", "-of", "json"])
            .arg(source),
    );
    let about: Value = serde_json::from_slice(&about.ok()?).ok()?;
    let stream = &about["streams"][0];
    let (n, d) = stream["avg_frame_rate"].as_str()?.split_once('/')?;
    let rate = (n.parse::<f64>().ok()? / d.parse::<f64>().ok()?).round();
    let fps = if rate >= 1.0 { target.fps.min(rate as u64) } else { target.fps };
    let (w, h) = (target.size.0 as f64, target.size.1 as f64);
    let (from_w, from_h) = (stream["width"].as_f64()?, stream["height"].as_f64()?);
    let (crop_w, crop_h) = if from_w / from_h > w / h { (from_h * w / h, from_h) } else { (from_w, from_w * h / w) };
    let shrink = (w / crop_w).min(1.0);
    let even = |side: f64| ((side * shrink) as u64 / 2 * 2).max(2);
    Some((fps, even(crop_w), even(crop_h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_two_whole_numbers() {
        assert_eq!(parse_size("2560x1440"), Some((2560, 1440)));
        for bad in ["", "2560", "0x10", "x", "2560x-1", "axb"] {
            assert_eq!(parse_size(bad), None, "{bad}");
        }
    }
}
