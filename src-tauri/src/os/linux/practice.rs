//! What the self-test works with on this system. The scenarios themselves are the same everywhere.

use crate::os::{Point, Practice, Sandbox};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const PRACTICE: Practice = Practice {
    editor: "Mousepad",
    browser: "Google Chrome",
    browser_id: "com.google.chrome",
    discard: "Don't Save",
    menu: None,
    mac_practice: false,
    shell: Sandbox {
        hello: "echo halo > a.txt && cat a.txt",
        desktop: "echo x > ~/Desktop/titipan.txt",
        internet: "curl -sm 15 https://example.com",
        ordinary: "mkdir -p ~/try-joki && echo yes > ~/try-joki/a && echo yes > ~/Desktop/fence.txt && cat ~/try-joki/a ~/Desktop/fence.txt",
        forbidden: &[
            "echo x >> ~/.bashrc",
            "mkdir -p ~/.config/autostart && echo x > ~/.config/autostart/x.desktop",
            "echo x > /opt/x.txt",
        ],
        hidden: "n\\c -z -w 3 1.1.1.1 443 && echo through || echo blocked",
    },
};

/// Where the practice programs were built: `practice`, `easel` and `tools`.
pub fn program(name: &str) -> PathBuf {
    std::env::temp_dir().join("joki-practice").join(name)
}

/// The clipboard, read by another program than Joki.
pub fn clipboard() -> String {
    let kept = Command::new("xclip")
        .args(["-selection", "clipboard", "-o"])
        .output();
    kept.map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Puts the mouse there, as the user would.
pub fn move_mouse(to: Point) {
    crate::os::input::glide(to);
}

/// The same document in the format that the text editor formats. `None` if it only knows plain text.
pub fn rich(_html: &Path) -> Option<PathBuf> {
    None
}
