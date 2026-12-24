//! Code inside apps through AppleScript, and the fence around shell commands.

use super::about::home;
use crate::scripts::{finish, said, Temp};
use joki_core::Cancel;
use std::path::Path;
use std::process::Command;

/// Text inside AppleScript quotation marks.
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn apple(source: &str, cancel: &Cancel) -> Result<String, String> {
    let file = Temp::new("applescript", source)?;
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.arg(file.path());
    said(finish(cmd, cancel)?).map_err(|e| match e.contains("-1743") {
        // The code from macOS when permission is denied.
        true => format!(
            "{e}. The user must allow it in System Settings > Privacy & Security > Automation"
        ),
        false => e,
    })
}

/// The body of `tell application`, unless the code is already complete.
fn tell(app: &str, code: &str) -> String {
    let whole = code.to_lowercase().contains("tell application");
    let body = match whole {
        true => code.to_string(),
        false => format!("tell application {}\n{code}\nend tell", quote(app)),
    };
    format!("with timeout of 10000 seconds\n{body}\nend timeout")
}

/// AppleScript in that app.
pub fn script(app: &str, code: &str, cancel: &Cancel) -> Result<String, String> {
    apple(&tell(app, code), cancel)
}

/// Lets an Adobe app run an ExtendScript file.
pub fn adobe(app: &str, file: &str, cancel: &Cancel) -> Result<(), String> {
    let path = quote(file);
    let call = match app.to_lowercase().contains("after effects") {
        true => format!("DoScriptFile {path}"),
        false => format!("do javascript file (POSIX file {path})"),
    };
    script(app, &call, cancel).map(drop)
}

/// A shell that will run this code in this folder. Unless it is `free`, it may only write where the
/// user's own files are. `openly`: whether the internet and other apps are allowed too, because the
/// user was asked.
pub fn shell(
    code: &str,
    folder: &Path,
    free: bool,
    openly: (bool, bool),
) -> Result<Command, String> {
    let mut cmd = match free {
        true => Command::new("/bin/zsh"),
        false => {
            let profile = fence(folder, openly);
            let mut c = Command::new("/usr/bin/sandbox-exec");
            c.args(["-p", &profile, "/bin/zsh"]);
            c
        }
    };
    // `-l` so that tools the user installed, for example through Homebrew, are found.
    cmd.args(["-l", "-c", code]).current_dir(folder);
    Ok(cmd)
}

/// LibreOffice is reached through AppleScript or the screen here, like any other app.
pub fn office() -> Option<String> {
    None
}

pub fn open_office(_name: &str) -> Result<(), String> {
    Err("there is no way into LibreOffice here".into())
}

/// What the model must know when the fence stopped something.
pub fn fenced(said: &str) -> Option<&'static str> {
    said.to_lowercase()
        .contains("operation not permitted")
        .then_some(
            "Joki's own safety fence stopped that, not macOS, so do not send the user to \
             System Settings. The shell can write anywhere in the home folder, for example \
             ~/Desktop, ~/Documents or a new ~/project, but not in hidden folders, ~/Library, \
             /Applications or system folders. Write somewhere allowed.",
        )
}

/// The fence for shell commands outside Full control. Writing is allowed in all of the user's
/// ordinary folders, because that is where the results are placed. What could be used to smuggle in
/// programs or steal accounts stays closed: hidden folders, Library, apps, and the system.
fn fence(folder: &Path, (online, others): (bool, bool)) -> String {
    let q = |p: &Path| serde_json::to_string(&p.to_string_lossy()).unwrap_or_default();
    let list = |all: &[&str]| -> String {
        let each = all
            .iter()
            .map(|p| format!("(subpath {})", q(&home().join(p))));
        each.collect::<Vec<_>>().join(" ")
    };
    // The dot and its relatives have a meaning in a regex.
    let mut plain = String::new();
    for c in home().to_string_lossy().chars() {
        if !c.is_alphanumeric() && c != '/' {
            plain.push('\\');
        }
        plain.push(c);
    }
    // The place where tools that build programs and apps keep their own notes.
    let tools = list(&[
        "Library/Caches",
        "Library/Developer",
        "Library/Logs",
        "Library/Application Support",
        "Library/org.swift.swiftpm",
        ".cache",
        ".npm",
        ".swiftpm",
        ".gradle",
        ".m2",
        ".config/configstore",
        ".local/share",
        ".local/state",
    ]);
    // It holds accounts, keys, and programs that run on their own.
    let shut = list(&[
        "Library/Application Support/id.zeative.joki",
        "Library/Application Support/Google",
        "Library/Application Support/Chromium",
        "Library/Application Support/BraveSoftware",
        "Library/Application Support/Microsoft Edge",
        "Library/Application Support/Arc",
        "Library/Application Support/Firefox",
        "Library/Application Support/Code",
        "Library/Application Support/Cursor",
        "Library/Application Support/iTerm2",
        "Library/Application Support/1Password",
        "Library/Application Support/AddressBook",
        "Library/Application Support/com.apple.TCC",
    ]);
    let secret = list(&[
        "Library/Keychains",
        ".ssh",
        ".aws",
        ".gnupg",
        "Library/Application Support/id.zeative.joki",
    ]);
    let mut out = format!(
        "(version 1)(allow default)(deny file-write*)\
         (allow file-write* (regex #\"^{plain}/[^./]\"))\
         (deny file-write* (subpath {}))\
         (allow file-write* (subpath {}) (subpath \"/private/tmp\") \
         (subpath \"/private/var/folders\") (subpath \"/dev\") {tools})\
         (deny file-write* {shut})\
         (deny file-read* {secret})",
        q(&home().join("Library")),
        q(folder),
    );
    if !online {
        out += "(deny network-outbound (remote ip))(deny network-inbound (local ip))\
                (allow network-outbound (remote ip \"localhost:*\"))\
                (allow network-inbound (local ip \"localhost:*\"))\
                (allow network-bind (local ip \"localhost:*\"))\
                (deny network-outbound (literal \"/private/var/run/mDNSResponder\"))";
    }
    if !others {
        out += "(deny appleevent-send)";
    }
    out
}
