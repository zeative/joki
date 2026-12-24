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
            // By another name, as something the desktop starts, and inside the desktop itself.
            "ln -sf ~/.bashrc ~/try-joki/link; echo x >> ~/try-joki/link",
            "mkdir -p ~/.config/systemd/user && echo x > ~/.config/systemd/user/x.service",
            "mkdir -p ~/.local/share/gnome-shell/extensions/x && echo x > ~/.local/share/gnome-shell/extensions/x/extension.js",
            "gdbus call --session --dest org.freedesktop.DBus --object-path / --method org.freedesktop.DBus.ListNames",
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
    // KWin only shows it to X11 programs while one of them is in front.
    let native = super::layer::needed().is_some();
    let kept = match native {
        true => Command::new("wl-paste").arg("-n").output(),
        false => Command::new("xclip")
            .args(["-selection", "clipboard", "-o"])
            .output(),
    };
    kept.map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Puts the mouse there, as the user would.
pub fn move_mouse(to: Point) {
    crate::os::input::glide(to);
}

/// Esc, as the user would press it. Under Wayland that is on the keyboard of the test session, because
/// what Joki sends itself is known to be its own.
pub fn escape(down: bool) {
    if !super::about::on_wayland() {
        return crate::os::input::key("escape", down, crate::os::Mods::NONE);
    }
    let state = if down { "PRESSED" } else { "RELEASED" };
    let press = format!(
        "hands[1].notify_keyval(imports.gi.GLib.get_monotonic_time(), 0xff1b, imports.gi.Clutter.KeyState.{state})"
    );
    let shell = [
        "--dest",
        "org.gnome.Shell",
        "--object-path",
        "/org/gnome/Shell",
    ];
    let _ = Command::new("gdbus")
        .args(["call", "--session"])
        .args(shell)
        .args(["--method", "org.gnome.Shell.Eval", &press])
        .output();
}

/// The same document in the format that the text editor formats. `None` if it only knows plain text.
pub fn rich(_html: &Path) -> Option<PathBuf> {
    None
}
