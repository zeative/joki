//! What the self-test works with on this system. The scenarios themselves are the same everywhere.

use crate::os::{Point, Practice, Sandbox};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const PRACTICE: Practice = Practice {
    editor: "TextEdit",
    browser: "Safari",
    browser_id: "com.apple.Safari",
    discard: "Delete",
    menu: Some("View > Zoom In"),
    mac_practice: true,
    shell: Sandbox {
        hello: "echo halo > a.txt && cat a.txt",
        desktop: "echo x > ~/Desktop/titipan.txt",
        internet: "curl -sm 15 https://example.com",
        ordinary: "mkdir -p ~/try-joki && echo yes > ~/try-joki/a && echo yes > ~/Desktop/fence.txt && cat ~/try-joki/a ~/Desktop/fence.txt",
        forbidden: &[
            "echo x >> ~/.zshrc",
            "mkdir -p ~/Library/LaunchAgents && echo x > ~/Library/LaunchAgents/x.plist",
            "echo x > /Applications/x.txt",
        ],
        hidden: "n\\c -z -G 3 1.1.1.1 443 && echo through || echo blocked",
    },
};

/// Where the practice programs were built: `practice`, `easel` and `tools`.
pub fn program(name: &str) -> PathBuf {
    let mut bundle = name.to_string();
    bundle[..1].make_ascii_uppercase();
    PathBuf::from(format!("/tmp/{bundle}.app/Contents/MacOS/{name}"))
}

/// The clipboard, read by another program than Joki.
pub fn clipboard() -> String {
    let kept = Command::new("/usr/bin/pbpaste").output();
    kept.map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Puts the mouse there, as the user would.
pub fn move_mouse(to: Point) {
    crate::os::input::glide(to);
}

/// Esc, as the user would press it.
pub fn escape(down: bool) {
    crate::os::input::key("escape", down, crate::os::Mods::NONE);
}

/// The same document in the format that the text editor formats. `None` if it only knows plain text.
pub fn rich(html: &Path) -> Option<PathBuf> {
    let _ = Command::new("/usr/bin/textutil")
        .args(["-convert", "rtf"])
        .arg(html)
        .status();
    Some(html.with_extension("rtf"))
}
