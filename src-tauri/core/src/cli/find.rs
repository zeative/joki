//! Finds these apps, and runs them with the surroundings they have in the user's own terminal.

use super::Cli;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::{Arc, RwLock};
use std::time::Duration;

type Vars = Vec<(OsString, OsString)>;

static VARS: RwLock<Option<Arc<Vars>>> = RwLock::new(None);

/// What the user's own terminal gives to a program. Asked once, and again by `refresh`.
fn vars() -> Arc<Vars> {
    let known = VARS.read().unwrap_or_else(|e| e.into_inner()).clone();
    known.unwrap_or_else(refresh)
}

/// An app opened from the Dock or a menu does not get what the user set up for the terminal: where
/// their tools are, and which account folder they use. So the login shell is asked. It is handed
/// on as it is, and never written down anywhere.
pub fn refresh() -> Arc<Vars> {
    let mut all: Vars = crate::for_others(std::env::vars_os().collect());
    for (k, v) in shell_vars().unwrap_or_default() {
        match all.iter_mut().find(|(old, _)| *old == k) {
            Some(old) => old.1 = v,
            None => all.push((k, v)),
        }
    }
    // An app that was started from inside one of these would think it is nested in it.
    let inside = [
        "CLAUDECODE",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_SSE_PORT",
    ];
    all.retain(|(k, _)| !inside.iter().any(|i| k == i));
    if let Ok(path) = std::env::join_paths(folders(&all)) {
        all.retain(|(k, _)| !k.eq_ignore_ascii_case("PATH"));
        all.push(("PATH".into(), path));
    }
    let all = Arc::new(all);
    *VARS.write().unwrap_or_else(|e| e.into_inner()) = Some(all.clone());
    all
}

#[cfg(windows)]
fn shell_vars() -> Option<Vars> {
    // Every app gets the same ones there.
    None
}

#[cfg(unix)]
fn shell_vars() -> Option<Vars> {
    const MARK: &str = "__joki__";
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
    // Their startup files may print something of their own, so the list is marked. An older `env`
    // does not know -0.
    let ask = format!("echo {MARK}; /usr/bin/env -0 2>/dev/null || /usr/bin/env; echo {MARK}");
    let mut c = Command::new(shell);
    c.args(["-i", "-l", "-c", &ask]);
    c.env_clear()
        .envs(crate::for_others(std::env::vars_os().collect()));
    let out = short(c, Duration::from_secs(8))?.said;
    let list = out.split(MARK).nth(1)?.trim_start_matches('\n');
    let vars = parse_vars(list);
    vars.iter().any(|(k, _)| k == "PATH").then_some(vars)
}

#[cfg(any(unix, test))]
fn parse_vars(list: &str) -> Vars {
    let named = |l: &str| {
        let (k, v) = l.split_once('=')?;
        let good = |c: char| c.is_ascii_alphanumeric() || c == '_';
        (!k.is_empty() && k.chars().all(good)).then(|| (OsString::from(k), OsString::from(v)))
    };
    if list.contains('\0') {
        return list.split('\0').filter_map(named).collect();
    }
    let mut all: Vars = vec![];
    for line in list.lines() {
        match named(line) {
            Some(v) => all.push(v),
            // The rest of a value of several lines.
            None => {
                if let Some(last) = all.last_mut() {
                    last.1.push("\n");
                    last.1.push(line);
                }
            }
        }
    }
    all
}

/// Where the terminal looks, and then where the installers of these apps put them.
fn folders(vars: &Vars) -> Vec<PathBuf> {
    let var = |name: &str| vars.iter().find(|(k, _)| k.eq_ignore_ascii_case(name));
    let mut all: Vec<PathBuf> = var("PATH")
        .map(|(_, v)| std::env::split_paths(v).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::home_dir() {
        let mine = [
            ".local/bin",
            ".claude/local",
            ".opencode/bin",
            ".bun/bin",
            ".volta/bin",
            ".npm-global/bin",
            ".local/share/pnpm",
            "Library/pnpm",
            ".local/share/mise/shims",
            ".asdf/shims",
            ".cargo/bin",
            "AppData/Roaming/npm",
            "AppData/Local/pnpm",
            "AppData/Local/Volta/bin",
            "AppData/Local/Microsoft/WinGet/Links",
            "scoop/shims",
        ];
        all.extend(mine.iter().map(|d| home.join(d)));
        let nvm = std::fs::read_dir(home.join(".nvm/versions/node"));
        let mut nvm: Vec<PathBuf> = nvm
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("bin"))
            .collect();
        nvm.sort();
        all.extend(nvm.into_iter().rev());
    }
    if cfg!(unix) {
        let shared = [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/home/linuxbrew/.linuxbrew/bin",
            "/usr/bin",
            "/bin",
            "/Applications/Codex.app/Contents/Resources",
        ];
        all.extend(shared.iter().map(PathBuf::from));
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|d| !d.as_os_str().is_empty() && seen.insert(d.clone()));
    all
}

/// The app itself. `own`: the path the user filled in, which always wins.
pub fn find(cli: Cli, own: &str) -> Option<PathBuf> {
    let own = own.trim();
    if !own.is_empty() {
        let path = match (own.strip_prefix("~/"), std::env::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(own),
        };
        return runs(&path).then_some(path);
    }
    let vars = vars();
    let path = vars.iter().find(|(k, _)| k == "PATH")?;
    let names: Vec<String> = match cfg!(windows) {
        true => ["exe", "cmd"]
            .iter()
            .map(|e| format!("{}.{e}", cli.command()))
            .collect(),
        false => vec![cli.command().into()],
    };
    std::env::split_paths(&path.1)
        .flat_map(|d| names.iter().map(move |n| d.join(n)).collect::<Vec<_>>())
        .find(|p| runs(p))
}

fn runs(path: &Path) -> bool {
    let Ok(m) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    m.is_file()
}

/// The app with the user's own surroundings, in an empty folder, without a window of its own.
pub fn command(path: &Path) -> Result<Command, String> {
    let mut c = Command::new(path);
    c.env_clear()
        .envs(vars().iter().map(|(k, v)| (k, v)))
        .current_dir(super::nowhere()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(c)
}

pub struct Said {
    pub said: String,
    pub good: bool,
}

/// A command that answers and exits. `None` if it could not start or took too long.
pub fn short(mut c: Command, limit: Duration) -> Option<Said> {
    let mut child = c
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut all = vec![];
        let _ = out.read_to_end(&mut all);
        let _ = tx.send(all);
    });
    let said = rx.recv_timeout(limit).ok();
    if said.is_none() {
        let _ = child.kill();
    }
    let good = child.wait().is_ok_and(|s| s.success());
    Some(Said {
        said: String::from_utf8_lossy(&said?).into(),
        good,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_shell_has() {
        let has = |all: &Vars, k: &str| {
            let v = all.iter().find(|v| v.0 == k);
            v.map(|v| v.1.to_string_lossy().to_string())
        };
        let zero = parse_vars("PATH=/a:/b\0NOTE=one\ntwo=2\0BASH_FUNC_x%%=() {\0");
        assert_eq!(zero.len(), 2);
        assert_eq!(has(&zero, "NOTE").as_deref(), Some("one\ntwo=2"));
        let lines = parse_vars("PATH=/a:/b\nNOTE=one\n more\nHOME=/h\n");
        assert_eq!(has(&lines, "NOTE").as_deref(), Some("one\n more"));
        assert_eq!(has(&lines, "HOME").as_deref(), Some("/h"));
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_that_hangs_does_not_hold_joki_up() {
        let begun = std::time::Instant::now();
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "echo first; exec sleep 20"]);
        assert!(short(c, Duration::from_millis(200)).is_none());
        assert!(begun.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_path_of_ones_own_wins_and_a_wrong_one_is_not_used() {
        assert_eq!(find(Cli::Codex, "/nowhere/codex"), None);
        #[cfg(unix)]
        assert_eq!(find(Cli::Codex, " /bin/sh "), Some("/bin/sh".into()));
    }
}
