//! A shell inside a fence. The languages that apps have inside are missing here, except for those that
//! `scripts` brings itself.

use super::fence;
use joki_core::t;
use std::path::Path;
use std::process::Command;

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
            let mut c = Command::new("/bin/bash");
            c.args(["-l", "-c", code]).env_clear();
            c.envs(joki_core::for_others(std::env::vars_os().collect()));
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
