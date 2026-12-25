//! What Windows and Linux share, because it needs nothing from the system: pictures in memory, and
//! playing sound.

/// A picture in memory. Four bytes per pixel, blue first, without gaps between the rows.
pub mod photo {
    use crate::os::Layout;
    use base64::Engine;
    use jpeg_encoder::{ColorType, Encoder};

    const QUALITY: u8 = 82;

    pub struct Photo {
        w: usize,
        h: usize,
        px: Vec<u8>,
    }

    impl Photo {
        /// `row`: bytes per row, which may be more than the picture needs.
        pub fn new(w: usize, h: usize, row: usize, px: &[u8]) -> Option<Self> {
            let wide = w * 4;
            if w == 0 || h == 0 || row < wide || px.len() < row * (h - 1) + wide {
                return None;
            }
            // Whole rows at a time. A window has millions of bytes, and it is looked at many times per step.
            let mut own = Vec::with_capacity(wide * h);
            let rows = px.chunks(row).take(h);
            rows.for_each(|r| own.extend_from_slice(&r[..wide]));
            Some(Self { w, h, px: own })
        }

        pub fn w(&self) -> usize {
            self.w
        }

        pub fn h(&self) -> usize {
            self.h
        }

        fn layout(&self) -> Layout {
            Layout {
                w: self.w,
                h: self.h,
                row: self.w * 4,
                step: 4,
                first: 0,
            }
        }

        pub fn pixels(&self) -> Option<(Layout, &[u8])> {
            Some((self.layout(), &self.px))
        }

        pub fn pixels_mut(&mut self) -> Option<(Layout, &mut [u8])> {
            Some((self.layout(), &mut self.px))
        }

        /// Recognises the text. Positions run from 0 to 1, counted from the top left.
        pub fn words(&self) -> Result<Vec<(String, [f64; 4])>, String> {
            crate::os::ocr::words(self)
        }

        /// The same picture with its longest side made at most that many pixels. 0 means as it is.
        pub fn within(self, most: f64) -> Self {
            let k = most / self.w.max(self.h) as f64;
            if most <= 0.0 || k >= 1.0 {
                return self;
            }
            let size = |s: usize| ((s as f64 * k).round() as usize).max(1);
            let (w, h) = (size(self.w), size(self.h));
            self.sized(w, h)
        }

        /// Enlarged in whole steps, up to about that many pixels.
        pub fn larger(self, most: f64) -> Self {
            let k = ((most / self.w.max(self.h) as f64).floor() as usize).clamp(1, 4);
            if k == 1 {
                return self;
            }
            let mut px = Vec::with_capacity(self.px.len() * k * k);
            for row in self.px.chunks(self.w * 4) {
                let wide: Vec<u8> = row.chunks(4).flat_map(|p| p.repeat(k)).collect();
                (0..k).for_each(|_| px.extend_from_slice(&wide));
            }
            let (w, h) = (self.w * k, self.h * k);
            Self { w, h, px }
        }

        /// The same picture in exactly that size, at most as large as it is.
        fn sized(self, w: usize, h: usize) -> Self {
            let (w, h) = (w.clamp(1, self.w), h.clamp(1, self.h));
            // The average of everything that falls into one pixel, so that small text stays readable.
            let part = |i: usize, of: usize, from: usize| {
                let a = i * from / of;
                a..((i + 1) * from).div_ceil(of).clamp(a + 1, from)
            };
            let mut px = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    let mut sum = [0u32; 4];
                    let mut n = 0;
                    for yy in part(y, h, self.h) {
                        for xx in part(x, w, self.w) {
                            let i = (yy * self.w + xx) * 4;
                            for (s, c) in sum.iter_mut().zip(&self.px[i..i + 4]) {
                                *s += u32::from(*c);
                            }
                            n += 1;
                        }
                    }
                    px.extend(sum.map(|s| (s / n) as u8));
                }
            }
            Self { w, h, px }
        }

        /// Only that part of it: left, top, width and height.
        #[cfg(target_os = "linux")]
        pub fn part(&self, spot: [f64; 4]) -> Option<Self> {
            let [x, y, w, h] = spot.map(|v| v.round().max(0.0) as usize);
            let (w, h) = (w.min(self.w.checked_sub(x)?), h.min(self.h.checked_sub(y)?));
            Self::new(w, h, self.w * 4, self.px.get((y * self.w + x) * 4..)?)
        }

        /// An empty desktop of that size.
        pub fn empty(w: usize, h: usize) -> Self {
            let (w, h) = (w.max(1), h.max(1));
            let px = [96, 96, 96, 255].repeat(w * h);
            Self { w, h, px }
        }

        /// Lays another picture over this one, made to fit that place.
        pub fn lay(&mut self, other: Self, [x, y, w, h]: [usize; 4]) {
            let other = other.sized(w, h);
            let wide = other.w.min(self.w.saturating_sub(x)) * 4;
            for (row, line) in other.px.chunks(other.w * 4).enumerate() {
                if wide == 0 || y + row >= self.h {
                    break;
                }
                let from = ((y + row) * self.w + x) * 4;
                self.px[from..from + wide].copy_from_slice(&line[..wide]);
            }
        }

        /// As a JPEG in base64.
        pub fn jpeg(&self) -> Option<String> {
            encode(&self.px, self.w, self.h, ColorType::Bgra)
        }

        /// The same, with its longest side made at most that many pixels.
        pub fn jpeg_within(self, most: f64) -> Result<String, String> {
            let small = self.within(most);
            Ok(small.jpeg().ok_or("the picture could not be encoded")?)
        }
    }

    fn encode(px: &[u8], w: usize, h: usize, kind: ColorType) -> Option<String> {
        let mut out = vec![];
        let (w, h) = (u16::try_from(w).ok()?, u16::try_from(h).ok()?);
        Encoder::new(&mut out, QUALITY)
            .encode(px, w, h, kind)
            .ok()?;
        Some(base64::engine::general_purpose::STANDARD.encode(out))
    }

    /// Loose pixels, four bytes each with red first, as a JPEG in base64.
    pub fn jpeg(px: Vec<u8>, w: usize, h: usize) -> Option<String> {
        encode(&px, w, h, ColorType::Rgba)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_picture_keeps_its_colours_when_it_shrinks() {
            // Two halves, blue and red, with four bytes of rubbish after each row.
            let row = |_| [vec![255, 0, 0, 255], vec![0, 0, 255, 255], vec![7; 4]].concat();
            let raw: Vec<u8> = (0..4).flat_map(row).collect();
            let p = Photo::new(2, 4, 12, &raw).unwrap();
            assert_eq!(p.pixels().unwrap().1.len(), 2 * 4 * 4);
            let small = p.within(2.0);
            assert_eq!((small.w(), small.h()), (1, 2));
            assert_eq!(small.pixels().unwrap().1[..4], [127, 0, 127, 255]);
            assert!(small.jpeg().is_some_and(|j| j.starts_with("/9j/")));
            assert!(Photo::new(4, 4, 12, &raw).is_none());
        }

        #[test]
        fn windows_are_laid_over_each_other() {
            let one = |c: u8| Photo::new(4, 4, 16, &[c; 64]).unwrap();
            let mut desk = Photo::empty(4, 4);
            desk.lay(one(10), [0, 0, 2, 2]);
            // Half of this one hangs over the edge.
            desk.lay(one(20), [3, 1, 2, 4]);
            let blue: Vec<u8> = desk.px.chunks(4).map(|p| p[0]).collect();
            assert_eq!(
                blue,
                [10, 10, 96, 96, 10, 10, 96, 20, 96, 96, 96, 20, 96, 96, 96, 20]
            );
        }
    }
}

/// Pictures of the screen for a system that can give the content of one window, whatever lies over it.
/// Such a system only brings `ready`, `around` and `part_of`.
pub mod eyes {
    use crate::eyes::Feed;
    use crate::os::absent::missing;
    use crate::os::eyes::{part_of, ready};
    use crate::os::photo::Photo;
    use crate::os::{about, apps, screen, Pane, Rect};
    use joki_core::t;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    pub fn blind() -> String {
        missing("motret layar", "take pictures of the screen")
    }

    fn pane(is: impl Fn(&Pane) -> bool, none: &str) -> Result<Pane, String> {
        ready(false)?;
        let all = screen::panes();
        all.into_iter().find(is).ok_or(none.into())
    }

    /// A small part of the screen enlarged to about that many pixels.
    pub fn closer(area: Rect, pid: i32, most: f64) -> Result<Photo, String> {
        let photo = crate::os::eyes::snap(area, pid, 0.0)?;
        Ok(photo.larger(most).within(most.max(1568.0)))
    }

    /// One window by its number, also when it is behind another one.
    pub fn window(id: i64) -> Result<Photo, String> {
        let pane = pane(|p| p.id == id, "that window is not on screen any more")?;
        part_of(&pane, pane.spot).ok_or_else(blind)
    }

    pub fn window_jpeg(id: i64) -> Result<String, String> {
        window(id)?.jpeg_within(1280.0)
    }

    pub fn window_at(pid: i32, area: &Rect) -> Result<String, String> {
        let none = t("Jendela aktif nggak ketemu.", "No active window found.");
        let here = |p: &Pane| p.pid == pid && p.spot.starts_at(area, 6.0);
        window_jpeg(pane(here, none)?.id)
    }

    /// Every display, put together from its windows. So nothing can be in there that was not laid into
    /// it: neither Joki's layers nor a window that has to stay out.
    pub fn screens(
        hide: &[i64],
        private: &dyn Fn(&str, &str) -> bool,
        most: f64,
    ) -> Result<Vec<(usize, Photo)>, String> {
        ready(false)?;
        let mut all = screen::panes();
        all.retain(|p| !hide.contains(&p.id) && !private(&p.app, &apps::id_of(p.pid)));
        let each = screen::displays().into_iter().enumerate().map(|(i, d)| {
            let d = d.spot;
            let k = (most / d.w.max(d.h)).min(1.0);
            let size = |v: f64| (v * k).round().max(0.0) as usize;
            let mut desk = Photo::empty(size(d.w), size(d.h));
            for p in all.iter().rev() {
                let Some(part) = p.spot.meet(&d) else {
                    continue;
                };
                if let Some(photo) = part_of(p, part) {
                    let [x, y, w, h] = [part.x - d.x, part.y - d.y, part.w, part.h].map(size);
                    desk.lay(photo, [x, y, w, h]);
                }
            }
            (i + 1, desk)
        });
        Ok(each.collect())
    }

    /// The live picture of a part of the screen, by looking 60 times per second. It stops when dropped.
    pub struct Stream(Arc<AtomicBool>);

    impl Drop for Stream {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    impl Stream {
        /// Joki's own layers are left out by looking at the window below them.
        pub fn open(area: Rect, wide: f64, feed: Arc<Feed>) -> Result<Self, String> {
            const EVERY: Duration = Duration::from_micros(16_667);
            let own = std::process::id() as i32;
            let under = |p: &Pane| p.pid != own && p.spot.holds(area.centre());
            let pane = pane(under, "there is no window there")?;
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = stop.clone();
            std::thread::spawn(move || {
                let _alert = about::Alert::new();
                let mut last = vec![];
                let mut next = Instant::now();
                while !stopped.load(Ordering::Relaxed) {
                    let at = Instant::now();
                    let Some(photo) = part_of(&pane, area) else {
                        break;
                    };
                    let photo = photo.within(wide);
                    if let Some((l, px)) = photo.pixels() {
                        if px != last {
                            last = px.to_vec();
                            feed.show(l.w, l.h, l.row, last.clone(), at);
                        }
                    }
                    next = (next + EVERY).max(Instant::now());
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
            });
            Ok(Self(stop))
        }
    }
}

/// There is no color panel that apps share, as the Mac has.
pub mod colors {
    #[derive(Default)]
    pub struct Panel {}

    impl Panel {
        pub fn set(&mut self, _pid: i32, _hex: &str) -> Result<(), String> {
            Err("apps have no shared color panel here. Use `tap` on the app's own colors instead of \
                 `color`"
                .into())
        }
    }
}

/// Playing sound through the default speaker.
pub mod player {
    use joki_core::{t, Cancel};
    use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Source};
    use std::io::Cursor;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// A sound that is playing. It stops when dropped.
    pub struct Player {
        player: Arc<rodio::Player>,
        long: f64,
        /// Which fade is the latest, so an older one gives up.
        fades: Arc<AtomicU32>,
        _out: MixerDeviceSink,
    }

    impl Player {
        /// WAV or MP3. `None` if it could not start. Unlike on the Mac, another speed also changes the
        /// pitch.
        pub fn start(bytes: &[u8], speed: f32) -> Option<Self> {
            let mut out = DeviceSinkBuilder::open_default_sink().ok()?;
            out.log_on_drop(false);
            let source = Decoder::new(Cursor::new(bytes.to_vec())).ok()?;
            let speed = speed.clamp(0.5, 2.0);
            // Without a known length it is trusted to end by itself.
            let long = source.total_duration();
            let long = long.map_or(600.0, |d| d.as_secs_f64());
            let player = rodio::Player::connect_new(out.mixer());
            player.set_speed(speed);
            player.append(source);
            Some(Self {
                player: Arc::new(player),
                long: long / f64::from(speed),
                fades: Arc::default(),
                _out: out,
            })
        }

        /// How long it takes at this speed, in seconds.
        pub fn seconds(&self) -> f64 {
            self.long
        }

        pub fn is_playing(&self) -> bool {
            !self.player.empty()
        }

        /// Goes to that volume, 0 to 1, within so many seconds. Returns at once.
        pub fn fade(&self, volume: f32, seconds: f64) {
            let (player, fades) = (self.player.clone(), self.fades.clone());
            let mine = fades.fetch_add(1, Ordering::SeqCst) + 1;
            let (from, begun) = (player.volume(), Instant::now());
            std::thread::spawn(move || {
                while fades.load(Ordering::SeqCst) == mine {
                    let part = (begun.elapsed().as_secs_f64() / seconds.max(0.001)).min(1.0);
                    player.set_volume(from + (volume - from) * part as f32);
                    if part >= 1.0 {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            self.player.stop();
        }
    }

    /// The same for short sounds, until it ends, is cancelled, or takes too long.
    pub fn aloud(bytes: &[u8], speed: f32, most: Duration, cancel: &Cancel) -> Result<(), String> {
        let player = Player::start(bytes, speed).ok_or(t(
            "Suaranya nggak bisa diputar.",
            "Could not play the audio.",
        ))?;
        let begun = Instant::now();
        while player.is_playing() && !cancel.is_cancelled() && begun.elapsed() < most {
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
}
