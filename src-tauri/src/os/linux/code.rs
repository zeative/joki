//! A shell inside a fence, and the way into LibreOffice.

use super::apps::outside;
use super::fence;
use joki_core::t;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

pub use crate::os::absent::code::{adobe, script};

/// A shell that will run this code in this folder. Unless it is `free`, it may only write where the
/// user's own files are. `openly`: whether the internet and other apps are allowed too, because the
/// user was asked.
pub fn shell(
    code: &str,
    folder: &Path,
    free: bool,
    openly: (bool, bool),
) -> Result<Command, String> {
    if !free && fence::landlock() == 0 {
        return Err(t(
            "Kernel di komputer ini belum bisa jaga perintah shell (butuh Linux 5.13 dengan Landlock). \
             Nyalain Full control kalau tetap mau.",
            "The kernel on this computer cannot guard shell commands (that needs Linux 5.13 with Landlock). \
             Turn on Full control to run them anyway.",
        )
        .into());
    }
    let mut cmd = match free {
        true => {
            // `-l` so that tools the user installed are found.
            let mut c = super::apps::outside("/bin/bash");
            c.args(["-l", "-c", code]);
            c
        }
        false => {
            let own = std::env::current_exe().map_err(|e| e.to_string())?;
            let how = [(openly.0, "online"), (openly.1, "others")];
            let how: Vec<&str> = how.iter().filter(|h| h.0).map(|h| h.1).collect();
            let mut c = Command::new(own);
            c.args([fence::FLAG, &format!("-{}", how.join("-")), code]);
            c
        }
    };
    cmd.current_dir(folder);
    Ok(cmd)
}

/// The program that starts LibreOffice.
fn soffice() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let all = std::env::split_paths(&path).flat_map(|d| [d.join("soffice"), d.join("libreoffice")]);
    // The packages of its makers put it here, and add nothing to the path.
    let own = std::fs::read_dir("/opt").into_iter().flatten().flatten();
    let own = own.map(|e| e.path().join("program/soffice"));
    all.chain(own).find(|p| p.is_file())
}

/// The Python that can talk to LibreOffice: the one of the system, or the one it brings along.
pub fn office() -> Option<String> {
    static KNOWN: OnceLock<Option<String>> = OnceLock::new();
    let find = || {
        let own = soffice().and_then(|p| p.canonicalize().ok());
        let own = own.and_then(|p| Some(p.parent()?.join("python").to_string_lossy().into_owned()));
        let all = [Some("/usr/bin/python3".to_string()), own];
        all.into_iter().flatten().find(|p| {
            let mut c = outside(p);
            c.args(["-c", "import uno"]).stdin(Stdio::null());
            c.stdout(Stdio::null()).stderr(Stdio::null());
            c.status().is_ok_and(|s| s.success())
        })
    };
    // Only what was found is remembered, because the user can install it any time.
    if let Some(Some(p)) = KNOWN.get() {
        return Some(p.clone());
    }
    let found = find();
    if found.is_some() {
        let _ = KNOWN.set(found.clone());
    }
    found
}

/// Makes LibreOffice listen under that name, also one that is open already. Only programs of the same
/// user can reach it there.
pub fn open_office(name: &str) -> Result<(), String> {
    let program = soffice().ok_or(t(
        "LibreOffice nggak ketemu di komputer ini.",
        "LibreOffice was not found on this computer.",
    ))?;
    let mut c = outside(program);
    c.arg(format!("--accept=pipe,name={name};urp;"));
    c.args(["--norestore", "--nologo", "--nodefault"]);
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    // It ends at once if it only had to pass that on.
    std::thread::spawn(move || child.wait());
    std::thread::sleep(std::time::Duration::from_millis(60));
    Ok(())
}

/// What the model must know when the fence stopped something.
pub fn fenced(said: &str) -> Option<&'static str> {
    let said = said.to_lowercase();
    let words = [
        "operation not permitted",
        "permission denied",
        "disk quota exceeded",
    ];
    words.iter().any(|w| said.contains(w)).then_some(
        "Joki's own safety fence stopped that, not Linux, so do not ask for other rights. The shell can \
         write anywhere in the home folder, for example ~/Desktop, ~/Documents or a new ~/project, but \
         not in hidden folders or system folders. Write somewhere allowed.",
    )
}
