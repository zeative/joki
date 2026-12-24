//! Fast eye: the live picture of a part of the screen, up to 60 per second. The images only pass
//! through memory, and Joki's own window is not included.

use crate::os::eyes::Stream;
use crate::os::Rect;
use joki_core::reflex::Frame;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Width of the captured image. Enough to find objects, and cheap to compute.
const WIDE: f64 = 720.0;

pub struct Shot {
    pub id: u64,
    w: usize,
    h: usize,
    row: usize,
    px: Vec<u8>,
    at: Instant,
}

impl Shot {
    pub fn frame(&self) -> Frame<'_> {
        Frame {
            w: self.w,
            h: self.h,
            row: self.row,
            px: &self.px,
        }
    }

    /// The age of the image since it appeared on screen, in milliseconds.
    pub fn age(&self) -> f64 {
        self.at.elapsed().as_secs_f64() * 1000.0
    }
}

/// Where the system leaves its pictures. Only the newest one is kept.
#[derive(Default)]
pub struct Feed {
    last: Mutex<Option<Arc<Shot>>>,
    new: Condvar,
}

impl Feed {
    /// A new picture: its size, the bytes per row, the pixels (four bytes, blue first), and when it
    /// appeared on the screen.
    pub fn show(&self, w: usize, h: usize, row: usize, px: Vec<u8>, at: Instant) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let id = last.as_ref().map_or(1, |l| l.id + 1);
        *last = Some(Arc::new(Shot {
            id,
            w,
            h,
            row,
            px,
            at,
        }));
        self.new.notify_all();
    }

    fn next(&self, seen: u64, most: Duration) -> Option<Arc<Shot>> {
        let last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let old = |l: &mut Option<Arc<Shot>>| l.as_ref().is_none_or(|s| s.id <= seen);
        let (last, _) = self
            .new
            .wait_timeout_while(last, most, old)
            .unwrap_or_else(|e| e.into_inner());
        last.clone().filter(|s| s.id > seen)
    }
}

/// An eye that is currently open. It closes itself when released.
pub struct Eye {
    _stream: Stream,
    feed: Arc<Feed>,
}

impl Eye {
    /// Watches this part of the screen.
    pub fn open(area: Rect) -> Result<Self, String> {
        let feed = Arc::<Feed>::default();
        Ok(Self {
            _stream: Stream::open(area, WIDE, feed.clone())?,
            feed,
        })
    }

    /// An image newer than `seen`, or `None` if the screen did not change for that long.
    pub fn next(&self, seen: u64, most: Duration) -> Option<Arc<Shot>> {
        self.feed.next(seen, most)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_picture_is_given() {
        let feed = Feed::default();
        let nothing = Duration::ZERO;
        assert!(feed.next(0, nothing).is_none());
        feed.show(1, 1, 4, vec![0; 4], Instant::now());
        feed.show(1, 1, 4, vec![9; 4], Instant::now());
        let shot = feed.next(0, nothing).unwrap();
        assert_eq!((shot.id, shot.frame().px[0]), (2, 9));
        assert!(feed.next(2, nothing).is_none());
    }
}
