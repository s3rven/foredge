//! Previews, stills, colours and palettes, cached under the sha1 of the picture's path.
//!
//! A cache file carries its source's time. "Newer than" would keep the old preview when an older
//! file takes a picture's place.

use crate::library;
use crate::sys::{self, Fail, Res, beside, cache_dir, has, output, within};
use fast_image_resize::{PixelType, ResizeOptions, Resizer, images::Image, images::ImageRef};
use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage};
use serde_json::Value;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::BufWriter;
use std::os::unix::ffi::OsStrExt;
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};

pub fn thumbs() -> PathBuf {
    cache_dir().join("thumbs")
}

pub fn stills() -> PathBuf {
    cache_dir().join("live")
}

pub fn key(path: &Path) -> String {
    sha1_smol::Sha1::from(path.as_os_str().as_bytes()).digest().to_string()
}

pub fn has_ending(path: &Path, endings: &[&str]) -> bool {
    path.extension().is_some_and(|ending| endings.iter().any(|known| ending.eq_ignore_ascii_case(known)))
}

/// A clip is a wallpaper like any other and keeps its own path everywhere. What needs pixels gets
/// a full-size still of its first frame, which is exactly the frame playback starts on.
pub fn is_live(path: &Path) -> bool {
    has_ending(path, &["mp4", "webm", "mkv"])
}

pub fn fresh(source: &Path, made: &Path) -> bool {
    let (Ok(source), Ok(made)) = (fs::metadata(source), fs::metadata(made)) else { return false };
    made.len() > 0 && made.modified().ok() == source.modified().ok()
}

/// Has a cache file made under another name and puts it in its place whole, with its source's time.
/// A failure leaves what was there.
fn put(source: &Path, target: &Path, make: impl FnOnce(&Path) -> Option<()>) -> Option<()> {
    fs::create_dir_all(target.parent()?).ok()?;
    // ffmpeg goes by the ending.
    let tmp = beside(target, if has_ending(target, &["png"]) { ".png" } else { "" });
    let since = fs::metadata(source).ok()?.modified().ok()?;
    let made = make(&tmp).and_then(|()| {
        File::options().write(true).open(&tmp).ok()?.set_modified(since).ok()?;
        fs::rename(&tmp, target).ok()
    });
    if made.is_none() {
        let _ = fs::remove_file(&tmp);
    }
    made
}

// --- reading and writing pictures ---

/// Opens a picture as far as its size and the way a phone held it.
fn open(file: &Path) -> Option<(impl ImageDecoder, Orientation)> {
    let mut decoder = ImageReader::open(file).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Some((decoder, turned))
}

/// A picture, or the first frame of a moving one, upright. None when it is damaged or in a format
/// only ImageMagick reads here (AVIF, JPEG XL).
fn read(file: &Path) -> Option<RgbImage> {
    // A decoder that gives up on a strange file must cost one preview, not all that follow.
    catch_unwind(|| {
        let (decoder, turned) = open(file)?;
        let mut image = DynamicImage::from_decoder(decoder).ok()?;
        image.apply_orientation(turned);
        if !image.color().has_alpha() {
            return Some(image.into_rgb8());
        }
        // Transparent parts are white, as in ImageMagick's previews.
        let image = image.into_rgba8();
        let over_white = |colour: u8, alpha: u8| ((colour as u32 * alpha as u32 + 255 * (255 - alpha as u32)) / 255) as u8;
        Some(RgbImage::from_fn(image.width(), image.height(), |x, y| {
            let [r, g, b, a] = image.get_pixel(x, y).0;
            Rgb([r, g, b].map(|colour| over_white(colour, a)))
        }))
    })
    .ok()?
}

/// The middle of a picture at 800x500.
fn shrink(image: &RgbImage) -> Option<RgbImage> {
    let source = ImageRef::new(image.width(), image.height(), image.as_raw(), PixelType::U8x3).ok()?;
    let mut small = Image::new(800, 500, PixelType::U8x3);
    Resizer::new().resize(&source, &mut small, &ResizeOptions::new().fit_into_destination(None)).ok()?;
    RgbImage::from_raw(800, 500, small.into_vec())
}

fn write_jpeg(image: &RgbImage, quality: u8, file: &Path) -> Option<()> {
    let mut out = BufWriter::new(File::create(file).ok()?);
    JpegEncoder::new_with_quality(&mut out, quality).encode_image(image).ok()?;
    out.into_inner().ok().map(drop)
}

/// "WIDTHxHEIGHT" as it is seen.
pub fn size(file: &Path) -> Option<String> {
    if is_live(file) {
        let mut probe = within("5s", "ffprobe");
        probe.args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0:s=x"]);
        return Some(String::from_utf8_lossy(&output(probe.arg(file)).ok()?).trim().into());
    }
    if let Some((decoder, turned)) = open(file) {
        let (w, h) = decoder.dimensions();
        let on_its_side = matches!(
            turned,
            Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
        );
        return Some(if on_its_side { format!("{h}x{w}") } else { format!("{w}x{h}") });
    }
    let mut identify = within("5s", "identify");
    let found = output(identify.args(["-ping", "-format", "%wx%h", "-[0]"]).stdin(File::open(file).ok()?));
    Some(String::from_utf8_lossy(&found.ok()?).into())
}

/// The cached first frame of a clip.
pub fn poster(clip: &Path) -> Option<PathBuf> {
    let target = stills().join(key(clip) + ".png");
    if !fresh(clip, &target) {
        put(clip, &target, |tmp| {
            let mut frame = within("10s", "ffmpeg");
            frame.args(["-nostdin", "-loglevel", "error", "-threads", "1", "-y", "-i"]).arg(clip);
            output(frame.args(["-frames:v", "1"]).arg(tmp)).ok().map(drop)
        })?;
    }
    Some(target)
}

/// The image for awww and the lock screen. Neither reads the rotation a phone stores beside the
/// pixels, so a turned photo gets an upright copy. Only for the one being set.
pub fn for_desktop(wallpaper: &Path) -> Res<PathBuf> {
    if is_live(wallpaper) {
        return poster(wallpaper).ok_or(Fail::new(1, "Could not read the first frame of this clip."));
    }
    let turned = || open(wallpaper).is_some_and(|(_, turned)| turned != Orientation::NoTransforms);
    if has_ending(wallpaper, &["jpg", "jpeg"]) && turned() {
        let target = stills().join(key(wallpaper) + ".jpg");
        let make = |tmp: &Path| write_jpeg(&read(wallpaper)?, 95, tmp);
        if fresh(wallpaper, &target) || put(wallpaper, &target, make).is_some() {
            return Ok(target);
        }
    }
    Ok(wallpaper.into())
}

/// The preview of a picture or clip, 800x500. None when it cannot be made; an older one stays.
pub fn make_thumb(source: &Path, target: &Path) -> Option<()> {
    if fresh(source, target) {
        return Some(());
    }
    let image = if is_live(source) { poster(source)? } else { source.into() };
    put(source, target, |tmp| match read(&image).and_then(|pixels| shrink(&pixels)) {
        Some(small) => write_jpeg(&small, 82, tmp),
        None => magick_thumb(&image, tmp),
    })
}

fn magick_thumb(image: &Path, target: &Path) -> Option<()> {
    let tool = ["magick", "convert"].into_iter().find(|tool| has(tool))?;
    let mut out = OsString::from("jpg:");
    out.push(target);
    // On stdin: ImageMagick expands glob characters in file names by itself. One frame ([0]): an
    // animation would be written as numbered files instead.
    let mut draw = within("10s", tool);
    draw.env("MAGICK_THREAD_LIMIT", "1").stdin(File::open(image).ok()?);
    draw.args(["-[0]", "-auto-orient", "-strip", "-thumbnail", "800x500^", "-gravity", "center", "-extent", "800x500"]);
    output(draw.args(["-quality", "82"]).arg(out)).ok().map(drop)
}

// --- the colour a picture is sorted by ---

/// Raised when the rule below changes, so a library is never sorted half by one and half by another.
const RULE: &str = "v4 ";

/// "#rrggbb" and the brightness, 0 to 100, of a colour file written by the current rule.
pub fn read_hint(source: &Path, file: &Path) -> Option<(String, String)> {
    if !fresh(source, file) {
        return None;
    }
    parse_hint(&fs::read_to_string(file).ok()?)
}

fn parse_hint(text: &str) -> Option<(String, String)> {
    let (colour, light) = text.lines().next()?.strip_prefix(RULE)?.split_once(' ')?;
    let light: u8 = light.parse().ok()?;
    (is_colour(colour) && colour.len() == 7 && light <= 100).then(|| (colour.into(), light.to_string()))
}

/// "#rrggbb" or "#rrggbbaa".
pub fn is_colour(text: &str) -> bool {
    matches!(text.len(), 7 | 9) && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn make_hint(source: &Path, thumb: &Path, target: &Path) -> Option<()> {
    let small = image::imageops::thumbnail(&read(thumb)?, 64, 64);
    let ([r, g, b], light) = characteristic(small.pixels().map(|pixel| pixel.0).collect())?;
    put(source, target, |tmp| fs::write(tmp, format!("{RULE}#{r:02x}{g:02x}{b:02x} {light}\n")).ok())
}

/// The colour a person would name the picture by, and how light it is.
///
/// The mean pixel of a photo is mud, and the most frequent colour of a dark one is its background.
/// Area times chroma finds the largest coloured part; a grey picture has none and keeps its most
/// common shade.
fn characteristic(pixels: Vec<[u8; 3]>) -> Option<([u8; 3], u32)> {
    let parts = parts(pixels, 12);
    let vivid = |colour: &[u8; 3]| (colour.iter().max().unwrap_or(&0) - colour.iter().min().unwrap_or(&0)) as usize;
    let best = parts.iter().max_by_key(|(colour, area)| area * vivid(colour))?;
    let most = parts.iter().max_by_key(|(_, area)| *area)?;
    let linear = |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    // Perceived lightness: the cube root of linear luminance.
    let lightness = |colour: &[u8; 3]| {
        let [r, g, b] = colour.map(|c| linear(c as f64 / 255.0));
        (0.2126 * r + 0.7152 * g + 0.0722 * b).cbrt()
    };
    let total: usize = parts.iter().map(|(_, area)| area).sum();
    let light: f64 = parts.iter().map(|(colour, area)| *area as f64 * lightness(colour)).sum();
    let named = if vivid(&best.0) > 0 { best.0 } else { most.0 };
    Some((named, (light / total as f64 * 100.0).round() as u32))
}

/// The picture in at most `count` colours, with how many pixels each stands for.
fn parts(pixels: Vec<[u8; 3]>, count: usize) -> Vec<([u8; 3], usize)> {
    let mean = |part: &[[u8; 3]], c: usize| (part.iter().map(|pixel| pixel[c] as usize).sum::<usize>() / part.len()) as u8;
    // How far a part spreads, and along which channel.
    let spread = |part: &[[u8; 3]]| {
        let along = |c: usize| {
            let (low, high) = part.iter().fold((255, 0), |(low, high), pixel| (pixel[c].min(low), pixel[c].max(high)));
            ((high - low) as usize, c)
        };
        [0, 1, 2].map(along).into_iter().max().unwrap_or((0, 0))
    };
    if pixels.is_empty() {
        return vec![];
    }
    let mut parts = vec![pixels];
    while parts.len() < count {
        let widest = (0..parts.len()).max_by_key(|&at| spread(&parts[at]).0.pow(2) * parts[at].len()).unwrap_or(0);
        let (width, c) = spread(&parts[widest]);
        if width == 0 {
            break;
        }
        // At the mean, not the median: a small vivid part stays apart from a large dull one.
        let middle = mean(&parts[widest], c);
        let (low, high) = parts.swap_remove(widest).into_iter().partition(|pixel| pixel[c] <= middle);
        parts.extend([low, high]);
    }
    parts.iter().map(|part| ([0, 1, 2].map(|c| mean(part, c)), part.len())).collect()
}

// --- theme palettes ---

/// "INDEX PRIMARY TERTIARY SURFACE" per source colour matugen finds, dark scheme, from the same
/// preview and seed a theme hook uses, so the picker shows what the desktop will get.
pub fn palettes(wallpaper: &OsStr) -> Res<String> {
    let wallpaper = library::path(wallpaper).filter(|path| sys::readable(path)).ok_or(Fail::new(1, ""))?;
    let cache = thumbs().join(key(&wallpaper) + ".schemes-v1");
    if let Ok(text) = fs::read_to_string(&cache)
        && fresh(&wallpaper, &cache)
        && matches!(text.lines().count(), 1..=4)
        && text.lines().all(is_palette)
    {
        return Ok(text);
    }
    if !has("matugen") {
        return Err(Fail::new(127, "Install matugen to preview image palettes."));
    }
    let thumb = thumbs().join(key(&wallpaper) + ".jpg");
    let input = if make_thumb(&wallpaper, &thumb).is_some() { &thumb } else { &wallpaper };
    let text = match grey_seed(input) {
        // A grey picture has one honest palette: the one its mean colour seeds.
        Some(seed) => palette(0, &["color", "hex", &seed, "--type", "scheme-fidelity"].map(OsStr::new)).unwrap_or_default(),
        // Up to four source colours; matugen refuses an index the picture does not have.
        None => std::thread::scope(|scope| {
            let found = ["0", "1", "2", "3"].map(|index| {
                scope.spawn(move || {
                    let options = ["--source-color-index", index, "--resize-filter", "nearest"].map(OsStr::new);
                    let args = [&[OsStr::new("image"), input.as_os_str()][..], &options].concat();
                    palette(index.parse().unwrap_or(0), &args)
                })
            });
            found.into_iter().filter_map(|thread| thread.join().ok().flatten()).collect()
        }),
    };
    if text.is_empty() {
        return Err(Fail::new(1, "Could not extract a palette from this image."));
    }
    // Only a cache: the answer is good without it.
    let _ = put(&wallpaper, &cache, |tmp| fs::write(tmp, &text).ok());
    Ok(text)
}

fn palette(index: u8, args: &[&OsStr]) -> Option<String> {
    let json = output(within("12s", "matugen").args(args).args(["--dry-run", "--mode", "dark", "--json", "hex"])).ok()?;
    let json: Value = serde_json::from_slice(&json).ok()?;
    let [primary, tertiary, surface] =
        ["primary", "tertiary", "surface"].map(|role| json["colors"][role]["dark"]["color"].as_str().unwrap_or(""));
    let line = format!("{index} {primary} {tertiary} {surface}");
    is_palette(&line).then(|| line + "\n")
}

fn is_palette(line: &str) -> bool {
    let mut words = line.split(' ');
    words.next().is_some_and(|index| matches!(index, "0" | "1" | "2" | "3")) && words.clone().count() == 3 && words.all(is_colour)
}

/// A seed for a picture without a colour of its own. matugen answers those with #4285f4, which is
/// Google's blue and not the picture; the mean pixel keeps grey grey. Theme hooks ask for it too.
pub fn grey_seed(image: &Path) -> Option<String> {
    let options = ["--show-source-colors", "--resize-filter", "nearest"];
    let found = output(within("12s", "matugen").arg("image").arg(image).args(options)).ok()?;
    if found.trim_ascii() != b"#4285f4" {
        return None;
    }
    let pixels = read(image)?;
    let mean = |c: usize| {
        let sum: u64 = pixels.pixels().map(|pixel| pixel.0[c] as u64).sum();
        sum.div_ceil(pixels.len() as u64 / 3)
    };
    Some(format!("#{:02x}{:02x}{:02x}", mean(0), mean(1), mean(2)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_hint_of_the_current_rule_counts() {
        assert_eq!(parse_hint("v4 #3366cc 42\n"), Some(("#3366cc".into(), "42".into())));
        for bad in ["", "v4 #zzzzzz 42", "v4 #3366cc 999", "v4 #3366cc 101", "v4 #3366cc", "v3 #3366cc 40", "v4 #3366ccff 4"] {
            assert_eq!(parse_hint(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_largest_coloured_part_names_the_picture() {
        let picture = |parts: &[([u8; 3], usize)]| parts.iter().flat_map(|(colour, n)| vec![*colour; *n]).collect::<Vec<_>>();
        let dark = picture(&[([5, 5, 6], 3000), ([20, 140, 150], 900), ([200, 20, 20], 20)]);
        assert_eq!(characteristic(dark).unwrap().0, [20, 140, 150]);
        let grey = picture(&[([0, 0, 0], 10), ([128, 128, 128], 30)]);
        assert_eq!(characteristic(grey), Some(([128, 128, 128], 45)));
        assert_eq!(characteristic(vec![]), None);
    }
}
