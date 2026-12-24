//! The pictures and the sound inside media files, through ffmpeg, which knows every format. Photos and
//! documents go through what the desktop has for them.

use super::apps::outside;
use crate::os::{Still, Video};
use crate::os::photo::Photo;
use gtk::gdk_pixbuf::prelude::PixbufLoaderExt;
use gtk::gdk_pixbuf::{Pixbuf, PixbufLoader};
use joki_core::{t, Cancel};
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// These open here without ffmpeg.
const PHOTOS: &[&str] = &[
    "png", "jpg", "jpeg", "heic", "tif", "tiff", "gif", "bmp", "webp", "avif", "svg", "ico", "jxl",
];
const PAPERS: &[&str] = &[
    "pdf", "doc", "docx", "odt", "rtf", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp",
];

fn ending(path: &Path) -> String {
    let ext = path.extension().unwrap_or_default();
    ext.to_string_lossy().to_lowercase()
}

fn no_ffmpeg() -> String {
    t(
        "Buat nonton atau dengerin file, pasang ffmpeg dulu di komputer ini.",
        "To watch or listen to files, install ffmpeg on this computer first.",
    )
    .into()
}

/// ffmpeg from that second on. Seeking before the file is opened is quick, also in a long one.
fn ffmpeg(path: &Path, from: f64, long: Option<f64>) -> Command {
    let mut c = outside("ffmpeg");
    c.args(["-v", "error", "-nostdin"]);
    if from > 0.0 {
        c.args(["-ss", &format!("{from:.3}")]);
    }
    if let Some(t) = long {
        c.args(["-t", &format!("{t:.3}")]);
    }
    c.arg("-i").arg(path);
    c.stdin(Stdio::null()).stderr(Stdio::null());
    c
}

/// It ends when nobody reads from it any more.
struct Pipe(Child);

impl Pipe {
    fn open(mut c: Command) -> Option<Self> {
        c.stdout(Stdio::piped()).spawn().ok().map(Self)
    }
    /// Exactly that much, or nothing at the end.
    fn fill(&mut self, to: &mut [u8]) -> bool {
        let out = self.0.stdout.as_mut();
        out.is_some_and(|o| o.read_exact(to).is_ok())
    }
    fn all(&mut self) -> Vec<u8> {
        let mut all = vec![];
        if let Some(o) = self.0.stdout.as_mut() {
            let _ = o.read_to_end(&mut all);
        }
        all
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A video or a song.
pub struct Film {
    path: PathBuf,
    /// Its length in seconds.
    pub long: f64,
    pub video: Option<Video>,
    pub sound: bool,
}

/// `30000/1001` as a number.
fn ratio(v: &Value) -> f64 {
    let s = v.as_str().unwrap_or_default();
    let (a, b) = s.split_once('/').unwrap_or((s, "1"));
    let (a, b): (f64, f64) = (a.parse().unwrap_or(0.0), b.parse().unwrap_or(1.0));
    if b > 0.0 {
        a / b
    } else {
        0.0
    }
}

/// What ffprobe says about a file: its length, its moving picture, and whether it has sound.
fn about(said: &Value) -> Option<(f64, Option<Video>, bool)> {
    let long: f64 = said["format"]["duration"].as_str()?.parse().ok()?;
    let streams = said["streams"].as_array()?;
    let kind = |s: &&Value, k: &str| s["codec_type"] == k;
    // The cover of a song is a picture too, but it does not move.
    let moves = |s: &&Value| kind(s, "video") && s["disposition"]["attached_pic"] != 1;
    let video = streams.iter().find(moves).map(|s| {
        let size = |k: &str| s[k].as_f64().unwrap_or(0.0);
        let turned = s["side_data_list"].as_array().into_iter().flatten();
        let turned = turned.filter_map(|d| d["rotation"].as_f64()).next();
        // Phone videos are often recorded sideways. ffmpeg turns them by itself.
        let (w, h) = match turned.is_some_and(|r| r.rem_euclid(180.0) > 45.0) {
            true => (size("height"), size("width")),
            false => (size("width"), size("height")),
        };
        let rate = [&s["avg_frame_rate"], &s["r_frame_rate"]].map(ratio);
        let rate = rate.into_iter().find(|r| *r > 0.0).unwrap_or(25.0);
        Video {
            w,
            h,
            rate: rate.clamp(1.0, 120.0) as f32,
            turned: false,
        }
    });
    let sound = streams.iter().any(|s| kind(&s, "audio"));
    (long > 0.0 && (video.is_some() || sound)).then_some((long, video, sound))
}

impl Film {
    /// `None` if it is not something that plays, for example a picture or a document.
    pub fn open(path: &Path) -> Result<Option<Self>, String> {
        let ext = ending(path);
        let still = PHOTOS.contains(&ext.as_str()) && ext != "gif" && ext != "webp";
        if still || PAPERS.contains(&ext.as_str()) {
            return Ok(None);
        }
        let mut c = outside("ffprobe");
        c.args([
            "-v",
            "error",
            "-of",
            "json",
            "-show_format",
            "-show_streams",
        ]);
        let said = c
            .arg(path)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        let said = said.map_err(|_| no_ffmpeg())?;
        let said: Value = serde_json::from_slice(&said.stdout).unwrap_or_default();
        Ok(about(&said).map(|(long, video, sound)| Self {
            path: path.into(),
            long,
            video,
            sound,
        }))
    }

    /// Reads the pictures one after the other, made about `w` by `h`. `keep` gets the second, the
    /// pixels (four bytes, blue first), their size and the bytes per row. `false` if the format cannot
    /// be read this way.
    pub fn in_order(
        &self,
        (from, to): (f64, f64),
        (w, h): (usize, usize),
        cancel: &Cancel,
        mut keep: impl FnMut(f64, &[u8], (usize, usize), usize),
    ) -> bool {
        let Some(v) = &self.video else { return false };
        let mut c = ffmpeg(&self.path, from, Some(to - from));
        // With the same time between all pictures, their number says when each was.
        let how = format!("fps={},scale={w}:{h}:flags=area", v.rate);
        c.args(["-map", "0:v:0", "-vf", &how]);
        c.args(["-pix_fmt", "bgra", "-f", "rawvideo", "-"]);
        let Some(mut pipe) = Pipe::open(c) else {
            return false;
        };
        let mut px = vec![0; w * h * 4];
        let mut n = 0;
        while !cancel.is_cancelled() && pipe.fill(&mut px) {
            keep(from + f64::from(n) / f64::from(v.rate), &px, (w, h), w * 4);
            n += 1;
        }
        n > 0
    }

    /// Opens single pictures. `slack`: how many seconds beside the asked time is still fine, because a
    /// nearby one opens much faster.
    pub fn stills(&self, _side: f64, slack: f64) -> Stills {
        Stills {
            path: self.path.clone(),
            near: slack > 2.0,
        }
    }
}

pub struct Stills {
    path: PathBuf,
    near: bool,
}

impl Stills {
    /// The picture at that second, three bytes per pixel and made exactly that size.
    pub fn at(&self, s: f64, w: usize, h: usize) -> Option<Vec<u8>> {
        let mut c = ffmpeg(&self.path, s, None);
        if self.near {
            c = outside("ffmpeg");
            c.args(["-v", "error", "-nostdin", "-noaccurate_seek", "-ss"]);
            c.arg(format!("{s:.3}")).arg("-i").arg(&self.path);
            c.stdin(Stdio::null()).stderr(Stdio::null());
        }
        still(c, w, h)
    }
}

/// One picture from a command that has its file already.
fn still(mut c: Command, w: usize, h: usize) -> Option<Vec<u8>> {
    let size = format!("scale={w}:{h}:flags=area");
    c.args(["-map", "0:v:0", "-frames:v", "1", "-vf", &size]);
    c.args(["-pix_fmt", "rgb24", "-f", "rawvideo", "-"]);
    let mut px = vec![0; w * h * 3];
    Pipe::open(c)?.fill(&mut px).then_some(px)
}

/// The sound, one channel, 16 thousand samples per second.
pub fn sound(path: &Path, from: f64, to: f64) -> Option<Vec<f32>> {
    let mut c = ffmpeg(path, from, Some(to - from));
    c.args([
        "-map", "0:a:0", "-ac", "1", "-ar", "16000", "-f", "f32le", "-",
    ]);
    let all = Pipe::open(c)?.all();
    let all = all.as_chunks::<4>().0.iter();
    Some(all.map(|b| f32::from_le_bytes(*b)).collect())
}

/// A folder that disappears again.
struct Aside(PathBuf);

impl Aside {
    fn new() -> Option<Self> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("joki-look-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        super::about::make_private(&dir, true);
        Some(Self(dir))
    }
    fn first(&self, ext: &str) -> Option<PathBuf> {
        let all = std::fs::read_dir(&self.0).ok()?.flatten();
        all.map(|f| f.path()).find(|p| ending(p) == ext)
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn quietly(mut c: Command) -> bool {
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c.status().is_ok_and(|s| s.success())
}

/// The first page of a document, as a picture in that folder.
fn page(path: &Path, aside: &Aside, most: f64) -> Option<PathBuf> {
    let mut paper = path.to_path_buf();
    if ending(path) != "pdf" {
        let mut c = outside("soffice");
        // With settings of its own it also works while the user has LibreOffice open.
        c.arg(format!(
            "-env:UserInstallation=file://{}/own",
            aside.0.display()
        ));
        c.args(["--headless", "--convert-to", "pdf", "--outdir"]);
        c.arg(&aside.0).arg(path);
        quietly(c);
        paper = aside.first("pdf")?;
    }
    let mut c = outside("pdftoppm");
    c.args(["-f", "1", "-l", "1", "-singlefile", "-png", "-scale-to"]);
    c.arg(format!("{most:.0}"))
        .arg(&paper)
        .arg(aside.0.join("page"));
    quietly(c);
    aside.first("png")
}

/// A photo, or the first page of a document, with its longest side at most `most` pixels.
pub fn picture(path: &Path, most: f64) -> Result<Option<Still>, String> {
    let ext = ending(path);
    if PAPERS.contains(&ext.as_str()) {
        let aside = Aside::new().ok_or("there is no room for the preview")?;
        let made = page(path, &aside, most).ok_or(t(
            "Buat ngintip dokumen, pasang poppler-utils dulu (plus LibreOffice buat dokumen Office).",
            "To preview documents, install poppler-utils first (and LibreOffice for Office files).",
        ))?;
        return Ok(open(&made, most).map(|s| Still { photo: false, ..s }));
    }
    if let Some(s) = open(path, most) {
        return Ok(Some(s));
    }
    // Newer formats that the desktop has no reader for.
    let mut c = outside("ffprobe");
    c.args(["-v", "error", "-of", "json", "-show_streams"])
        .arg(path);
    let said = c.stdin(Stdio::null()).stderr(Stdio::null()).output();
    let said = said.map_err(|_| no_ffmpeg())?;
    let said: Value = serde_json::from_slice(&said.stdout).unwrap_or_default();
    let size = |k: &str| said["streams"][0][k].as_f64().filter(|v| *v > 0.0);
    let Some((w, h)) = size("width").zip(size("height")) else {
        return Ok(None);
    };
    let (sw, sh) = fit(w, h, most);
    let made = still(ffmpeg(path, 0.0, None), sw, sh);
    Ok(made.map(|rgb| Still {
        rgb,
        w: sw,
        h: sh,
        real: (w as usize, h as usize),
        photo: true,
    }))
}

fn fit(w: f64, h: f64, most: f64) -> (usize, usize) {
    let k = (most / w.max(h)).min(1.0);
    let one = |v: f64| ((v * k).round() as usize).max(1);
    (one(w), one(h))
}

/// A picture that came as a PNG.
pub(super) fn unpack(png: &[u8]) -> Option<Photo> {
    let loader = PixbufLoader::new();
    let read = loader.write(png);
    loader.close().ok()?;
    let p = read.ok().and_then(|_| loader.pixbuf())?;
    let (w, h) = (p.width() as usize, p.height() as usize);
    let (row, step) = (p.rowstride() as usize, p.n_channels() as usize);
    let data = p.read_pixel_bytes();
    let mut px = Vec::with_capacity(w * h * 4);
    for line in data.chunks(row).take(h) {
        for c in line.chunks(step).take(w) {
            px.extend([c[2], c[1], c[0], 255]);
        }
    }
    Photo::new(w, h, w * 4, &px)
}

/// Through the library that the whole desktop uses for its pictures.
fn open(path: &Path, most: f64) -> Option<Still> {
    let (_, w, h) = Pixbuf::file_info(path)?;
    let (sw, sh) = fit(w.into(), h.into(), most);
    let p = Pixbuf::from_file_at_size(path, sw as i32, sh as i32).ok()?;
    // A camera writes down how it was held.
    let turned = p.apply_embedded_orientation();
    let sideways = turned.as_ref().is_some_and(|t| t.width() != p.width());
    let p = turned.unwrap_or(p);
    let (sw, sh) = (p.width() as usize, p.height() as usize);
    let (row, step) = (p.rowstride() as usize, p.n_channels() as usize);
    let data = p.read_pixel_bytes();
    let mut rgb = Vec::with_capacity(sw * sh * 3);
    for line in data.chunks(row).take(sh) {
        for px in line.chunks(step).take(sw) {
            // What can be seen through lies on white, as in every viewer.
            let a = px.get(3).map_or(255, |a| u32::from(*a));
            let over = |c: u8| ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8;
            rgb.extend([over(px[0]), over(px[1]), over(px[2])]);
        }
    }
    let real = match sideways {
        true => (h as usize, w as usize),
        false => (w as usize, h as usize),
    };
    (rgb.len() == sw * sh * 3).then_some(Still {
        rgb,
        w: sw,
        h: sh,
        real,
        photo: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_file_is_known_by_what_ffprobe_says() {
        let phone = json!({"format": {"duration": "12.5"}, "streams": [
            {"codec_type": "audio"},
            {"codec_type": "video", "width": 1920, "height": 1080, "avg_frame_rate": "30000/1001",
             "disposition": {"attached_pic": 0}, "side_data_list": [{"rotation": -90}]}]});
        let (long, video, sound) = about(&phone).unwrap();
        let video = video.unwrap();
        assert_eq!((long, sound), (12.5, true));
        assert_eq!((video.w, video.h), (1080.0, 1920.0));
        assert!((video.rate - 29.97).abs() < 0.01);
        let song = json!({"format": {"duration": "200"}, "streams": [{"codec_type": "audio"},
            {"codec_type": "video", "disposition": {"attached_pic": 1}}]});
        assert!(about(&song).unwrap().1.is_none());
        let picture = json!({"format": {}, "streams": [{"codec_type": "video"}]});
        assert!(about(&picture).is_none());
    }
}
