//! The standard macOS Colors panel, which most native apps use for every color. Its hex field is
//! filled in through Accessibility, so the panel can stay open beside the work and the app's own
//! window keeps the focus.

use super::tree::{El, Root};
use std::time::Duration;

/// The hex field of the panel, remembered while a drawing is going on.
#[derive(Default)]
pub struct Panel {
    field: Option<Fields>,
    now: String,
}

struct Fields {
    window: El,
    hex: El,
}

fn is_hex(s: &str) -> bool {
    s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// All text fields below this element.
fn text_fields(root: &El) -> Vec<El> {
    let mut out = vec![];
    let mut todo = vec![root.clone()];
    let mut seen = 0;
    while let Some(el) = todo.pop() {
        seen += 1;
        if seen > 400 {
            break;
        }
        if el.role() == "AXTextField" {
            out.push(el);
            continue;
        }
        todo.extend(el.children());
    }
    out
}

impl Fields {
    fn find(pid: i32) -> Option<Self> {
        Root::of(pid).windows().into_iter().find_map(|window| {
            let hex = text_fields(&window)
                .into_iter()
                .find(|f| is_hex(f.value().trim_start_matches('#')))?;
            Some(Self { window, hex })
        })
    }

    /// The panel shows red, green and blue as numbers next to the hex value, so they tell whether
    /// the new color was really taken over.
    fn shows(&self, hex: &str) -> bool {
        let want: Vec<String> = (0..3)
            .filter_map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok())
            .map(|n| n.to_string())
            .collect();
        let all: Vec<String> = text_fields(&self.window)
            .iter()
            .map(El::value)
            .collect();
        want.iter().all(|w| all.contains(w))
    }

    fn write(&self, hex: &str) {
        self.hex.set_text(hex);
        self.hex.ask("AXConfirm");
    }
}

impl Panel {
    /// Make this the current color. Six hex digits.
    pub fn set(&mut self, pid: i32, hex: &str) -> Result<(), String> {
        if self.now == hex {
            return Ok(());
        }
        if self.field.is_none() {
            self.field = Fields::find(pid);
        }
        let Some(f) = &self.field else {
            return Err(
                "the macOS Colors panel is not open with its RGB sliders. Open it from the app's \
                 color square, choose Color Sliders, then RGB Sliders, leave it open, and go back \
                 to the picture. If this app has no such panel, use `tap` instead of `color`"
                    .into(),
            );
        };
        for wait in [40, 90, 200] {
            f.write(hex);
            std::thread::sleep(Duration::from_millis(wait));
            if f.shows(hex) {
                self.now = hex.into();
                return Ok(());
            }
        }
        Err(format!(
            "the Colors panel did not take #{hex}. Set the color by hand"
        ))
    }
}
