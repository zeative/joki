//! PowerShell inside the fence of `fence`, and scripts for Adobe apps.

use super::{fence, quiet};
use crate::scripts::{finish, said, Temp};
use joki_core::Cancel;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Command;

/// Text inside the single quotes of PowerShell.
pub(super) fn quote(s: &str) -> String {
    format!(
        "'{}'",
        s.replace('\'', "''")
            .replace('\u{2019}', "\u{2019}\u{2019}")
    )
}

/// Windows has no scripting language that every app understands.
pub fn script(app: &str, _code: &str, _: &Cancel) -> Result<String, String> {
    Err(format!(
        "{app} cannot be scripted by its name here. Office apps can be driven from `shell`, with \
         PowerShell and their COM objects. Others only through the screen"
    ))
}

/// Lets an Adobe app run an ExtendScript file.
pub fn adobe(app: &str, file: &str, cancel: &Cancel) -> Result<(), String> {
    let name = app.to_lowercase();
    let file = quote(file);
    // Each of them has its own way, and none of them has to be told where the app is.
    let call = if name.contains("after effects") {
        format!(
            "$app = Get-Process AfterFX -ErrorAction SilentlyContinue | Select-Object -First 1; \
             if (-not $app) {{ throw 'Open After Effects first' }}; \
             & $app.Path -r {file}"
        )
    } else {
        let kind = match name.contains("illustrator") {
            true => "Illustrator",
            false => "Photoshop",
        };
        format!("(New-Object -ComObject {kind}.Application).DoJavaScriptFile({file}) | Out-Null")
    };
    let call = Temp::new(
        "ps1",
        &format!("\u{feff}$ErrorActionPreference = 'Stop'; {call}"),
    )?;
    let mut c = quiet(fence::powershell());
    c.args(["-NoLogo", "-NoProfile", "-NonInteractive"]);
    c.args(["-ExecutionPolicy", "Bypass", "-File", &call.path()]);
    said(finish(c, cancel)?).map(drop)
}

/// Without the `\\?\` that Windows itself puts in front, which many programs do not understand.
fn plain(path: &Path) -> PathBuf {
    match path.components().next() {
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_)) => {
            let text = path.to_string_lossy();
            text.trim_start_matches(r"\\?\").into()
        }
        _ => path.into(),
    }
}

/// PowerShell that will run this code in this folder. Unless it is `free`, it only reaches the user's
/// ordinary folders. `openly`: whether the internet and other apps are allowed too, because the user
/// was asked. Nothing inside the fence can reach another app, so code that openly does runs without it.
pub fn shell(
    code: &str,
    folder: &Path,
    free: bool,
    openly: (bool, bool),
) -> Result<Command, String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let folder = plain(folder);
    let way = match (free || openly.1, openly.0) {
        (true, _) => fence::FREE,
        (_, true) => fence::ONLINE,
        _ => fence::INSIDE,
    };
    if way != fence::FREE {
        fence::is_ordinary(&folder)?;
    }
    // Too long for a command line. Whoever reads it removes it.
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let file = format!("joki-shell-{}-{n}.ps1", std::process::id());
    let file = std::env::temp_dir().join(file);
    std::fs::write(&file, code).map_err(|e| e.to_string())?;
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = quiet(own);
    c.args([fence::MARK, way]).arg(file).current_dir(folder);
    Ok(c)
}

/// What the model must know when the fence stopped something.
pub fn fenced(said: &str) -> Option<&'static str> {
    // The names are English in every language of Windows.
    let signs = [
        "PermissionDenied",
        "UnauthorizedAccess",
        "SecurityException",
        "is denied",
        "forbidden by its access permissions",
        "Unable to connect to the remote server",
        "remote name could not be resolved",
        // Where programs inside the fence keep their own things.
        r"Packages\id.zeative.joki.shell",
    ];
    signs.iter().any(|s| said.contains(s)).then_some(
        "Joki's own safety fence stopped that, not Windows, so do not send the user to the settings. \
         The shell can read and write in the user's ordinary folders, for example ~/Desktop or \
         ~/Documents, and in `folder`, which may be a new ~/project. Not directly in the home folder, \
         and not in hidden folders, AppData, Program Files or Windows. Work somewhere allowed.",
    )
}

/// LibreOffice is reached through the screen here, like any other app.
pub fn office() -> Option<String> {
    None
}

pub fn open_office(_name: &str) -> Result<(), String> {
    Err("there is no way into LibreOffice here".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_written_the_way_programs_know_them() {
        assert_eq!(
            plain(Path::new(r"\\?\C:\Users\a")),
            Path::new(r"C:\Users\a")
        );
        assert_eq!(plain(Path::new(r"D:\b")), Path::new(r"D:\b"));
        assert_eq!(plain(Path::new(r"\\server\c")), Path::new(r"\\server\c"));
        assert_eq!(quote("it's"), "'it''s'");
    }
}
