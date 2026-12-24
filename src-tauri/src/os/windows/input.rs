//! Where the mouse is, and whether Esc is down. The hands themselves are not there yet.

use crate::os::Point;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

pub use crate::os::absent::input::{glide, hide_cursor, key, knows, mouse, ready, wheel, write};

pub fn mouse_position() -> Point {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    Point::new(p.x.into(), p.y.into())
}

pub fn escape_is_down() -> bool {
    // The highest bit says that it is down right now.
    unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) < 0 }
}
