//! macOS. Everything here is complete, and has served as the example for the seam.

pub mod about;
pub mod access;
pub mod apps;
pub mod board;
pub mod code;
pub mod colors;
pub mod dialog;
pub mod drag;
pub mod eyes;
pub mod film;
pub mod input;
pub mod photo;
pub mod practice;
pub mod recognizer;
pub mod screen;
pub mod sound;
pub mod surface;
pub mod tree;
pub mod vault;
pub mod voice;

use super::{Keys, Point, Rect};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};

pub const KEYS: Keys = Keys {
    top: "cmd+up",
    bottom: "cmd+down",
    next_paragraph: "shift+alt+down",
};

impl From<CGPoint> for Point {
    fn from(p: CGPoint) -> Self {
        Point::new(p.x, p.y)
    }
}

impl From<Point> for CGPoint {
    fn from(p: Point) -> Self {
        CGPoint { x: p.x, y: p.y }
    }
}

impl From<CGRect> for Rect {
    fn from(r: CGRect) -> Self {
        Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
    }
}

impl From<Rect> for CGRect {
    fn from(r: Rect) -> Self {
        CGRect {
            origin: CGPoint { x: r.x, y: r.y },
            size: CGSize {
                width: r.w,
                height: r.h,
            },
        }
    }
}
