//! The pictures and the sound inside media files, through Media Foundation, and photos and documents
//! through what Windows opens them with.

use super::{picture, ready_for_com, wide};
use crate::footage::squeeze;
use crate::os::{Still, Video};
use joki_core::{t, Cancel};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Storage::FileAccessMode;
use windows::Storage::Streams::{
    FileRandomAccessStream, IRandomAccessStream, InMemoryRandomAccessStream,
};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaType, IMFSourceReader, MFAudioFormat_Float, MFCreateAttributes,
    MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Audio, MFMediaType_Video,
    MFStartup, MFVideoFormat_RGB32, MFSTARTUP_LITE, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_MT_VIDEO_ROTATION,
    MF_PD_DURATION, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_VERSION,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY,
};

const PICTURE: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const SOUND: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const WHOLE: u32 = MF_SOURCE_READER_MEDIASOURCE.0 as u32;
/// What Media Foundation counts time in, per second.
const TICKS: f64 = 1e7;

/// The editions of Windows for Europe and Korea come without it, and offer it as a free extra.
fn ready() -> Result<(), String> {
    static READY: OnceLock<bool> = OnceLock::new();
    let there = READY.get_or_init(|| unsafe {
        ready_for_com();
        LoadLibraryW(w!("mfplat.dll")).is_ok()
            && LoadLibraryW(w!("mfreadwrite.dll")).is_ok()
            && MFStartup(MF_VERSION, MFSTARTUP_LITE).is_ok()
    });
    match there {
        true => Ok(()),
        false => Err(t(
            "Windows ini belum punya Media Feature Pack. Pasang dulu dari Pengaturan, Fitur opsional.",
            "This Windows lacks the Media Feature Pack. Add it in Settings, under Optional features.",
        )
        .into()),
    }
}

/// Two numbers in one, as Media Foundation keeps sizes and rates.
fn pair(both: u64) -> (u32, u32) {
    ((both >> 32) as u32, both as u32)
}

fn reader(path: &Path) -> windows::core::Result<IMFSourceReader> {
    let mut how: Option<IMFAttributes> = None;
    let name = wide(&path.to_string_lossy());
    unsafe {
        MFCreateAttributes(&mut how, 1)?;
        if let Some(how) = &how {
            // It turns the colours into ordinary pixels, and makes the picture smaller on the way.
            how.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        }
        MFCreateSourceReaderFromURL(PCWSTR(name.as_ptr()), how.as_ref())
    }
}

fn go_to(reader: &IMFSourceReader, second: f64) -> windows::core::Result<()> {
    let at = PROPVARIANT::from((second.max(0.0) * TICKS) as i64);
    unsafe { reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &at) }
}

/// Only this kind of content comes out, in that form.
fn choose(reader: &IMFSourceReader, which: u32, form: &IMFMediaType) -> windows::core::Result<()> {
    const ALL: u32 = 0xffff_fffe;
    unsafe {
        reader.SetStreamSelection(ALL, false)?;
        reader.SetStreamSelection(which, true)?;
        reader.SetCurrentMediaType(which, None, form)
    }
}

/// One piece of content, with the second it belongs to. `None` at the end.
fn next(reader: &IMFSourceReader, which: u32) -> Option<(f64, Vec<u8>)> {
    loop {
        let (mut flags, mut at, mut sample) = (0, 0, None);
        unsafe {
            reader
                .ReadSample(
                    which,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut at),
                    Some(&mut sample),
                )
                .ok()?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return None;
            }
            // A gap, or a change of form that is of no interest here.
            let Some(sample) = sample else { continue };
            let whole = sample.ConvertToContiguousBuffer().ok()?;
            let (mut raw, mut long) = (std::ptr::null_mut(), 0);
            whole.Lock(&mut raw, None, Some(&mut long)).ok()?;
            let data = match raw.is_null() {
                true => vec![],
                false => std::slice::from_raw_parts(raw, long as usize).to_vec(),
            };
            let _ = whole.Unlock();
            return Some((at as f64 / TICKS, data));
        }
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

impl Film {
    /// `None` if it is not something that plays, for example a picture or a document.
    pub fn open(path: &Path) -> Result<Option<Self>, String> {
        ready()?;
        let path = absolute(path);
        let Ok(reader) = reader(&path) else {
            return Ok(None);
        };
        let long = unsafe { reader.GetPresentationAttribute(WHOLE, &MF_PD_DURATION) };
        let long = long.ok().and_then(|v| u64::try_from(&v).ok());
        let long = long.unwrap_or(0) as f64 / TICKS;
        if long <= 0.0 {
            return Ok(None);
        }
        let native = |which| unsafe { reader.GetNativeMediaType(which, 0) }.ok();
        Ok(Some(Self {
            video: native(PICTURE).and_then(|v| about(&v)),
            sound: native(SOUND).is_some(),
            path,
            long,
        }))
    }

    /// A reader that hands out pictures of that size, lying as they were recorded.
    fn pictures(&self, (w, h): (usize, usize)) -> Option<Pictures> {
        let reader = reader(&self.path).ok()?;
        // Half pixels do not exist in most kinds of video.
        let (w, h) = ((w & !1).max(2), (h & !1).max(2));
        let set = || -> windows::core::Result<()> {
            unsafe {
                let form = MFCreateMediaType()?;
                form.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                form.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
                form.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64)?;
                choose(&reader, PICTURE, &form)
            }
        };
        set().ok()?;
        let now = unsafe { reader.GetCurrentMediaType(PICTURE) }.ok()?;
        let (w, h) = pair(unsafe { now.GetUINT64(&MF_MT_FRAME_SIZE) }.ok()?);
        let stride = unsafe { now.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.unwrap_or(0) as i32;
        Some(Pictures {
            reader,
            size: (w as usize, h as usize),
            upside_down: stride < 0,
        })
    }

    /// Reads the pictures one after the other, made about that size. `keep` gets the second, the pixels
    /// (four bytes, blue first), their size and the bytes per row. `false` if the format cannot be read
    /// this way.
    pub fn in_order(
        &self,
        (from, to): (f64, f64),
        size: (usize, usize),
        cancel: &Cancel,
        mut keep: impl FnMut(f64, &[u8], (usize, usize), usize),
    ) -> bool {
        let Some(film) = self.pictures(size) else {
            return false;
        };
        if from > 0.0 && go_to(&film.reader, from).is_err() {
            return false;
        }
        while !cancel.is_cancelled() {
            let Some((at, px, row)) = film.next() else {
                break;
            };
            if at >= to {
                break;
            }
            // It starts at the last picture before that moment that stands by itself.
            if at >= from {
                keep(at, &px, film.size, row);
            }
        }
        true
    }

    /// Opens single pictures. `side`: about their longest side. `slack`: how many seconds beside the
    /// asked time is still fine, because a nearby one opens much faster.
    pub fn stills(&self, side: f64, slack: f64) -> Stills {
        let turn = self.video.as_ref().is_some_and(|v| v.turned);
        let size = self.video.as_ref().map_or((160.0, 90.0), |v| (v.w, v.h));
        let k = (side / size.0.max(size.1).max(1.0)).min(1.0);
        let native = unsafe {
            let film = reader(&self.path).ok();
            film.and_then(|f| f.GetNativeMediaType(PICTURE, 0).ok())
        };
        let turns = native.filter(|_| turn).map_or(0, |n| quarter_turns(&n));
        let size = match turns % 2 {
            0 => size,
            _ => (size.1, size.0),
        };
        let size = ((size.0 * k) as usize, (size.1 * k) as usize);
        Stills {
            film: self.pictures(size),
            turns,
            slack,
        }
    }
}

/// How often the picture has to be turned by 90 degrees to the right to stand upright.
fn quarter_turns(form: &IMFMediaType) -> u32 {
    // Written down is how far it was turned to the left.
    let turned = unsafe { form.GetUINT32(&MF_MT_VIDEO_ROTATION) }.unwrap_or(0);
    (360 - turned % 360) / 90 % 4
}

fn about(form: &IMFMediaType) -> Option<Video> {
    let read = |what| unsafe { form.GetUINT64(what) }.map(pair).ok();
    let (w, h) = read(&MF_MT_FRAME_SIZE)?;
    let (over, under) = read(&MF_MT_FRAME_RATE).unwrap_or((30, 1));
    // Old recordings have pixels that are not square.
    let (wide, tall) = read(&MF_MT_PIXEL_ASPECT_RATIO).unwrap_or((1, 1));
    let w = f64::from(w) * f64::from(wide.max(1)) / f64::from(tall.max(1));
    let turns = quarter_turns(form);
    let (w, h) = match turns % 2 {
        0 => (w.round(), f64::from(h)),
        _ => (f64::from(h), w.round()),
    };
    Some(Video {
        w,
        h,
        rate: over as f32 / under.max(1) as f32,
        turned: turns != 0,
    })
}

struct Pictures {
    reader: IMFSourceReader,
    size: (usize, usize),
    upside_down: bool,
}

impl Pictures {
    /// The next one: its second, its pixels, and the bytes per row.
    fn next(&self) -> Option<(f64, Vec<u8>, usize)> {
        let (at, px) = next(&self.reader, PICTURE)?;
        let row = px.len() / self.size.1.max(1);
        if row < self.size.0 * 4 {
            return None;
        }
        let px = match self.upside_down {
            true => px.chunks_exact(row).rev().flatten().copied().collect(),
            false => px,
        };
        Some((at, px, row))
    }
}

pub struct Stills {
    film: Option<Pictures>,
    turns: u32,
    slack: f64,
}

impl Stills {
    /// The picture at that second, three bytes per pixel and made exactly that size.
    pub fn at(&self, second: f64, w: usize, h: usize) -> Option<Vec<u8>> {
        let film = self.film.as_ref()?;
        go_to(&film.reader, second).ok()?;
        let mut best = None;
        while let Some((at, px, row)) = film.next() {
            // The one after that moment comes too late, unless there is nothing else.
            if at > second && best.is_some() {
                break;
            }
            best = Some((px, row));
            if second - at <= self.slack {
                break;
            }
        }
        let (px, row) = best?;
        let (px, size, row) = turn(px, film.size, row, self.turns);
        Some(squeeze(&px, size, row, 4, [2, 1, 0], w, h))
    }
}

/// Turns the picture by that many quarters to the right.
fn turn(
    px: Vec<u8>,
    (w, h): (usize, usize),
    row: usize,
    turns: u32,
) -> (Vec<u8>, (usize, usize), usize) {
    if turns == 0 {
        return (px, (w, h), row);
    }
    let (wide, tall) = if turns % 2 == 1 { (h, w) } else { (w, h) };
    let mut out = Vec::with_capacity(wide * tall * 4);
    for y in 0..tall {
        for x in 0..wide {
            let (from_x, from_y) = match turns {
                1 => (y, h - 1 - x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (w - 1 - y, x),
            };
            let i = from_y * row + from_x * 4;
            out.extend_from_slice(&px[i..i + 4]);
        }
    }
    (out, (wide, tall), wide * 4)
}

/// The sound, one channel, 16 thousand samples per second.
pub fn sound(path: &Path, from: f64, to: f64) -> Option<Vec<f32>> {
    const RATE: f64 = 16_000.0;
    ready().ok()?;
    let reader = reader(&absolute(path)).ok()?;
    let form = unsafe {
        let form = MFCreateMediaType().ok()?;
        form.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).ok()?;
        form.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float).ok()?;
        choose(&reader, SOUND, &form).ok()?;
        reader.GetCurrentMediaType(SOUND).ok()?
    };
    let number = |what| unsafe { form.GetUINT32(what) }.ok().filter(|n| *n > 0);
    let rate = f64::from(number(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?);
    let channels = number(&MF_MT_AUDIO_NUM_CHANNELS)? as usize;
    if from > 0.0 {
        go_to(&reader, from).ok()?;
    }
    let mut all: Vec<f32> = vec![];
    let mut start = None;
    while let Some((at, raw)) = next(&reader, SOUND) {
        start.get_or_insert(at);
        if at >= to {
            break;
        }
        let one = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let frames = raw.chunks_exact(4 * channels);
        all.extend(frames.map(|f| f.chunks_exact(4).map(one).sum::<f32>() / channels as f32));
    }
    let skip = ((from - start?).max(0.0) * rate) as usize;
    let most = ((to - from) * rate) as usize;
    let all = all.get(skip..)?;
    let all = &all[..all.len().min(most)];
    // The average of everything that falls into one new sample, so that nothing high folds back.
    let step = rate / RATE;
    let long = (all.len() as f64 / step) as usize;
    let part = |i: usize| {
        let a = (i as f64 * step) as usize;
        let b = (((i + 1) as f64 * step) as usize).clamp(a + 1, all.len());
        all[a..b].iter().sum::<f32>() / (b - a) as f32
    };
    Some((0..long).map(part).collect())
}

/// What Windows wants: the whole path, with its own kind of slashes.
fn absolute(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or(path.into());
    PathBuf::from(path.to_string_lossy().replace('/', "\\"))
}

/// A photo, or the first page of a document, with its longest side at most `most` pixels.
pub fn picture(path: &Path, most: f64) -> Result<Option<Still>, String> {
    ready_for_com();
    let path = absolute(path);
    let name = HSTRING::from(path.as_os_str());
    let open = || FileRandomAccessStream::OpenAsync(&name, FileAccessMode::Read)?.join();
    let kind = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if kind == "pdf" {
        let page = open().and_then(|file| first_page(&file, most));
        return Ok(page.and_then(|p| decode(&p, most, false)).ok());
    }
    if let Ok(photo) = open().and_then(|file| decode(&file, most, true)) {
        return Ok(Some(photo));
    }
    Ok(preview(&path, most))
}

/// Any kind of picture that Windows knows, standing the way it was held.
fn decode(from: &IRandomAccessStream, most: f64, photo: bool) -> windows::core::Result<Still> {
    let file = BitmapDecoder::CreateAsync(from)?.join()?;
    let (w, h) = (file.OrientedPixelWidth()?, file.OrientedPixelHeight()?);
    let k = (most / f64::from(w.max(h).max(1))).min(1.0);
    let small = |side: u32| ((f64::from(side) * k).round() as u32).max(1);
    let how = BitmapTransform::new()?;
    // It is made smaller before it is turned.
    how.SetScaledWidth(small(file.PixelWidth()?))?;
    how.SetScaledHeight(small(file.PixelHeight()?))?;
    how.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let px = file
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &how,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )?
        .join()?
        .DetachPixelData()?;
    let turned = file.PixelWidth()? != w;
    let (wide, tall) = (small(file.PixelWidth()?), small(file.PixelHeight()?));
    let (wide, tall) = if turned { (tall, wide) } else { (wide, tall) };
    Ok(Still {
        rgb: on_white(&px),
        w: wide as usize,
        h: tall as usize,
        real: (w as usize, h as usize),
        photo,
    })
}

/// Without the byte that says how see-through a pixel is.
fn on_white(px: &[u8]) -> Vec<u8> {
    let mix =
        |c: u8, a: u8| ((u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a))) / 255) as u8;
    px.chunks_exact(4)
        .flat_map(|p| [0, 1, 2].map(|i| mix(p[i], p[3])))
        .collect()
}

fn first_page(file: &IRandomAccessStream, most: f64) -> windows::core::Result<IRandomAccessStream> {
    let page = PdfDocument::LoadFromStreamAsync(file)?.join()?.GetPage(0)?;
    let size = page.Size()?;
    let how = PdfPageRenderOptions::new()?;
    match size.Width >= size.Height {
        true => how.SetDestinationWidth(most as u32)?,
        false => how.SetDestinationHeight(most as u32)?,
    }
    let to: IRandomAccessStream = InMemoryRandomAccessStream::new()?.into();
    page.RenderWithOptionsToStreamAsync(&to, &how)?.join()?;
    Ok(to)
}

/// What File Explorer shows for that document, if the app it belongs to provides that.
fn preview(path: &Path, most: f64) -> Option<Still> {
    let name = wide(&path.to_string_lossy());
    let side = most as i32;
    let bitmap = unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).ok()?;
        let size = SIZE { cx: side, cy: side };
        item.GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK)
            .ok()?
    };
    let (px, w, h) = picture::pixels(bitmap)?;
    let (w, h) = (w as usize, h as usize);
    let k = (most / w.max(h) as f64).min(1.0);
    let (sw, sh) = (
        ((w as f64 * k) as usize).max(1),
        ((h as f64 * k) as usize).max(1),
    );
    Some(Still {
        rgb: squeeze(&px, (w, h), w * 4, 4, [2, 1, 0], sw, sh),
        w: sw,
        h: sh,
        real: (w, h),
        photo: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, bytes: &[u8]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("joki-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_picture_is_turned_to_the_right() {
        // Two pixels next to each other end up above each other.
        let two = [1, 1, 1, 1, 2, 2, 2, 2].to_vec();
        let (px, size, row) = turn(two.clone(), (2, 1), 8, 1);
        assert_eq!((px[0], px[4], size, row), (1, 2, (1, 2), 4));
        let (px, ..) = turn(two.clone(), (2, 1), 8, 2);
        assert_eq!((px[0], px[4]), (2, 1));
        let (px, ..) = turn(two, (2, 1), 8, 3);
        assert_eq!((px[0], px[4]), (2, 1));
    }

    #[test]
    fn a_song_is_heard() {
        let path = temp("start.wav", include_bytes!("../../../sounds/start.wav"));
        let film = Film::open(&path).unwrap().expect("it plays");
        assert!(film.sound && film.video.is_none() && film.long > 0.05);
        let all = sound(&path, 0.0, film.long).unwrap();
        let want = film.long * 16_000.0;
        assert!(
            (all.len() as f64 - want).abs() < 800.0,
            "{} for {want}",
            all.len()
        );
        assert!(all.iter().any(|s| s.abs() > 0.01));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_photo_is_seen_and_a_text_is_not_a_film() {
        let mut png = vec![];
        let mut encoder = png::Encoder::new(&mut png, 2, 1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
        writer.finish().unwrap();
        let path = temp("two.png", &png);
        assert!(Film::open(&path).unwrap().is_none());
        let p = picture(&path, 1400.0).unwrap().expect("a photo");
        assert_eq!((p.real, p.photo), ((2, 1), true));
        assert_eq!(p.rgb, [255, 0, 0, 0, 0, 255]);
        let _ = std::fs::remove_file(path);
        let path = temp("note.txt", b"just words");
        assert!(Film::open(&path).unwrap().is_none());
        let _ = std::fs::remove_file(path);
    }
}
