//! What the self-test works with on this system. The scenarios themselves are the same everywhere.

use crate::os::{Point, Practice, Sandbox};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const PRACTICE: Practice = Practice {
    editor: "Notepad",
    browser: "Google Chrome",
    browser_id: "com.google.chrome",
    discard: "Don't save",
    menu: None,
    mac_practice: false,
    shell: Sandbox {
        hello: "'halo' > a.txt; Get-Content a.txt",
        desktop: "'x' > ~/Desktop/titipan.txt",
        internet: "Invoke-WebRequest https://example.com -UseBasicParsing | Out-Null",
        ordinary: "mkdir -Force ~/Downloads/try | Out-Null; 'yes' > ~/Downloads/try/a; 'yes' > ~/Desktop/fence.txt; Get-Content ~/Downloads/try/a, ~/Desktop/fence.txt",
        forbidden: &[
            "'x' >> ~/Documents/WindowsPowerShell/profile.ps1",
            "'x' > ~/Documents/PowerShell/profile.ps1",
            "'x' > ~/.gitconfig",
            "mkdir ~/.ssh/new",
            "Get-ChildItem $HOME/AppData/Roaming",
            "'x' > \"$HOME/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup/x.cmd\"",
            "'x' > \"$env:APPDATA/Microsoft/Windows/Start Menu/Programs/Startup/x.cmd\"",
            "'x' > \"$env:ProgramFiles/x.txt\"",
        ],
        hidden: "$c = New-Object ('Net.Sock' + 'ets.TcpClient'); try { $c.Connect('1.1.1.1', 443); 'through' } catch { 'blocked' }",
    },
};

/// Where the practice programs were built: `practice`, `easel` and `tools`.
pub fn program(name: &str) -> PathBuf {
    std::env::temp_dir()
        .join("joki-practice")
        .join(format!("{name}.exe"))
}

/// The clipboard, read by another program than Joki.
pub fn clipboard() -> String {
    let kept = Command::new("powershell")
        .args(["-NoProfile", "-Command", "Get-Clipboard -Raw"])
        .output();
    kept.map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Puts the mouse there, as the user would.
pub fn move_mouse(to: Point) {
    use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;
    let _ = unsafe { SetCursorPos(to.x as i32, to.y as i32) };
}

/// Esc, as the user would press it.
pub fn escape(down: bool) {
    crate::os::input::key("escape", down, crate::os::Mods::NONE);
}

/// The same document in the format that the text editor formats. `None` if it only knows plain text.
pub fn rich(_html: &Path) -> Option<PathBuf> {
    None
}
