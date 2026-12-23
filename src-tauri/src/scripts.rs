//! Runs code inside the app that is currently open, or in a shell. The policy has already assessed
//! the contents.

use joki_core::{tongue, Cancel, Tongue};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A script older than this is considered stuck.
const MOST: Duration = Duration::from_secs(3 * 3600);

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

fn support() -> PathBuf {
    home().join("Library/Application Support/id.zeative.joki")
}

/// A temporary file that deletes itself. The macOS temp folder is private to each user.
struct Temp(PathBuf);

impl Temp {
    fn new(kind: &str, text: &str) -> Result<Self, String> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("joki-kode-{}-{n}.{kind}", std::process::id()));
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        Ok(Self(path))
    }
    fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Waits for the program while it can still be stopped. The output is read from a file so that long
/// output does not cause a hang.
fn finish(mut cmd: Command, cancel: &Cancel) -> Result<(bool, String, String), String> {
    let (out, err) = (Temp::new("out", "")?, Temp::new("err", "")?);
    let file = |t: &Temp| std::fs::File::create(&t.0).map_err(|e| e.to_string());
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(file(&out)?)
        .stderr(file(&err)?)
        .spawn()
        .map_err(|e| e.to_string())?;
    let begun = Instant::now();
    let mut told = (Instant::now(), 0);
    let ok = loop {
        // The user sees the output as it runs, instead of only waiting.
        if told.0.elapsed() > Duration::from_millis(220) {
            told.0 = Instant::now();
            let size = |t: &Temp| std::fs::metadata(&t.0).map_or(0, |m| m.len());
            let now = size(&out) + size(&err);
            if now != told.1 {
                told.1 = now;
                crate::app::says(&(tail(&out.0) + &tail(&err.0)));
            }
        }
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) if cancel.is_cancelled() || begun.elapsed() > MOST => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(match cancel.is_cancelled() {
                    true => "stopped by the user".into(),
                    // The app may still be working inside.
                    false => "no answer after 3 hours. It may still be running: check the app \
                              before trying again"
                        .into(),
                });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let read = |t: &Temp| {
        let bytes = std::fs::read(&t.0).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let extra = text.chars().count().saturating_sub(20_000);
        text.chars().skip(extra).collect::<String>()
    };
    Ok((ok, read(&out), read(&err)))
}

/// Only the end of the file, so that long output is not read again and again.
fn tail(path: &Path) -> String {
    use std::io::{Seek, SeekFrom};
    let read = || -> std::io::Result<Vec<u8>> {
        let mut f = std::fs::File::open(path)?;
        let from = f.metadata()?.len().saturating_sub(1600);
        f.seek(SeekFrom::Start(from))?;
        let mut all = vec![];
        f.read_to_end(&mut all)?;
        Ok(all)
    };
    String::from_utf8_lossy(&read().unwrap_or_default()).into_owned()
}

fn said((ok, out, err): (bool, String, String)) -> Result<String, String> {
    let (out, err) = (out.trim(), err.trim());
    match ok {
        true if err.is_empty() => Ok(out.into()),
        true => Ok(format!("{out}\n{err}").trim().into()),
        false => Err(match err.is_empty() {
            true => out.into(),
            false => err.into(),
        }),
    }
}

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

/// ExtendScript in an Adobe app. The result and the errors go through files, because each app
/// returns them in its own way.
fn adobe(app: &str, code: &str, cancel: &Cancel) -> Result<String, String> {
    let answer = Temp::new("txt", "")?;
    let wrapped = format!(
        "(function () {{\n  var out = new File({answer});\n  out.encoding = 'UTF-8';\n  var text;\n  \
         try {{\n    var r = (function () {{\n{code}\n    }})();\n    \
         text = 'ok\\n' + (r === undefined ? '' : (r && r.toSource && typeof r === 'object' ? r.toSource() : String(r)));\n  \
         }} catch (e) {{\n    text = 'error\\n' + e + ' (line ' + (e.line ? e.line - 7 : '?') + ')';\n  }}\n  \
         out.open('w'); out.write(text); out.close();\n}})();",
        answer = serde_json::to_string(&answer.path()).unwrap_or_default(),
    );
    let file = Temp::new("jsx", &wrapped)?;
    let path = quote(&file.path());
    let call = match app.to_lowercase().contains("after effects") {
        true => format!("DoScriptFile {path}"),
        false => format!("do javascript file (POSIX file {path})"),
    };
    apple(&tell(app, &call), cancel)?;
    let text = std::fs::read_to_string(&answer.0).unwrap_or_default();
    match text.split_once('\n') {
        Some(("ok", r)) => Ok(r.trim().into()),
        Some(("error", e)) => Err(e.trim().into()),
        _ => Err(
            "the app ran the script but gave no answer. File writing may be off in its settings"
                .into(),
        ),
    }
}

/// Sends to the socket and reads until the zero byte.
fn over(port: u16, ask: &Value) -> Result<Value, String> {
    let fail = |e: std::io::Error| e.to_string();
    let mut s = TcpStream::connect(("127.0.0.1", port)).map_err(fail)?;
    s.set_read_timeout(Some(MOST)).map_err(fail)?;
    s.write_all(ask.to_string().as_bytes()).map_err(fail)?;
    s.write_all(b"\0").map_err(fail)?;
    let mut all = vec![];
    let mut part = [0u8; 65536];
    while !all.ends_with(b"\0") {
        match s.read(&mut part).map_err(fail)? {
            0 => break,
            n => all.extend_from_slice(&part[..n]),
        }
    }
    all.pop();
    serde_json::from_slice(&all).map_err(|e| e.to_string())
}

/// The bridge that Joki installs when it opens Blender itself.
fn bridge() -> Option<(u16, String)> {
    let v: Value =
        serde_json::from_slice(&std::fs::read(support().join("blender.json")).ok()?).ok()?;
    let port = u16::try_from(v["port"].as_u64()?).ok()?;
    TcpStream::connect(("127.0.0.1", port)).ok()?;
    Some((port, v["token"].as_str()?.into()))
}

pub fn blender_is_open() -> bool {
    let found = Command::new("/usr/bin/pgrep")
        .args(["-x", "Blender"])
        .output();
    found.is_ok_and(|o| !o.stdout.is_empty())
}

/// Opens Blender together with its bridge, so that code can go straight in.
pub fn start_blender(app: &Path) -> Result<(), String> {
    let script = support().join("blender_bridge.py");
    std::fs::create_dir_all(support()).map_err(|e| e.to_string())?;
    std::fs::write(&script, include_str!("blender.py")).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(support().join("blender.json"));
    let mut open = Command::new("/usr/bin/open")
        .arg("-a")
        .arg(app)
        .args(["--args", "--python"])
        .arg(&script)
        .spawn()
        .map_err(|e| e.to_string())?;
    // If the app hangs, this command never returns. What is waited for is the bridge, not this.
    std::thread::spawn(move || open.wait());
    Ok(())
}

fn blender(app: &Path, code: &str, cancel: &Cancel) -> Result<String, String> {
    const OFFICIAL: u16 = 9876;
    let read = |v: Value| match v["ok"].as_bool() {
        Some(true) => {
            let (r, out) = (v["result"].as_str(), v["out"].as_str());
            let r = r.filter(|r| *r != "None").unwrap_or_default();
            Ok(format!("{}\n{r}", out.unwrap_or_default()).trim().into())
        }
        Some(false) => Err(v["error"].as_str().unwrap_or("it failed").into()),
        // The official Blender add-on.
        None if v["status"] == "error" => Err(v["message"].to_string()),
        None => Ok(v["result"].to_string()),
    };
    if let Some((port, token)) = bridge() {
        return read(over(port, &json!({"token": token, "code": code}))?);
    }
    if TcpStream::connect(("127.0.0.1", OFFICIAL)).is_ok() {
        let ask = json!({"type": "execute", "code": code, "strict_json": false});
        return read(over(OFFICIAL, &ask)?);
    }
    if blender_is_open() {
        return Err(
            "Blender is open but Joki cannot reach inside it. Save the work and quit \
                    Blender, then call this again: Joki opens it with the bridge. Or work in it \
                    through the screen"
                .into(),
        );
    }
    start_blender(app)?;
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(60) && !cancel.is_cancelled() {
        std::thread::sleep(Duration::from_millis(200));
        if let Some((port, token)) = bridge() {
            return read(over(port, &json!({"token": token, "code": code}))?);
        }
    }
    Err("Blender opened but did not answer".into())
}

/// A shell command. Except in Full control, it may only write in its working folder and has no
/// internet.
fn shell(code: &str, folder: &str, free: bool, cancel: &Cancel) -> Result<String, String> {
    let folder = match folder.trim() {
        "" => home().join("Documents/Joki"),
        "~" => return shell(code, "", free, cancel),
        f => match f.strip_prefix("~/") {
            Some(rest) => home().join(rest),
            None => PathBuf::from(f),
        },
    };
    if !folder.is_absolute() || folder == home() || folder == Path::new("/") {
        return Err("pick a project folder, not the whole home folder or disk".into());
    }
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let folder = folder.canonicalize().map_err(|e| e.to_string())?;
    let mut cmd = match free {
        true => Command::new("/bin/zsh"),
        false => {
            let profile = fence(&folder, joki_core::openly(code));
            let mut c = Command::new("/usr/bin/sandbox-exec");
            c.args(["-p", &profile, "/bin/zsh"]);
            c
        }
    };
    // `-l` so that tools the user installed, for example through Homebrew, are found.
    cmd.args(["-l", "-c", code]).current_dir(&folder);
    let hint = |s: String| match !free && s.to_lowercase().contains("operation not permitted") {
        true => format!(
            "{s}\n(Joki's own safety fence stopped that, not macOS, so do not send the user to \
             System Settings. The shell can write anywhere in the home folder, for example \
             ~/Desktop, ~/Documents or a new ~/project, but not in hidden folders, ~/Library, \
             /Applications or system folders. Write somewhere allowed.)"
        ),
        false => s,
    };
    said(finish(cmd, cancel)?).map(hint).map_err(hint)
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

/// `free`: Full control mode. `app`: the name and location of the app, if found.
pub fn run(
    named: &str,
    app: Option<(String, PathBuf)>,
    code: &str,
    folder: &str,
    free: bool,
    cancel: &Cancel,
) -> Result<String, String> {
    let find = || {
        app.clone()
            .ok_or(format!("no app called {named:?} on this Mac"))
    };
    match tongue(named) {
        Tongue::Shell => shell(code, folder, free, cancel),
        Tongue::Python => blender(&find()?.1, code, cancel),
        Tongue::ExtendScript => adobe(&find()?.0, code, cancel),
        Tongue::AppleScript => apple(&tell(&find()?.0, code), cancel),
    }
}
