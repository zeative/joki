//! Runs code inside the app that is currently open, or in a shell. The policy has already assessed
//! the contents.

use crate::os::{about, apps, code};
use joki_core::{t, tongue, Cancel, Tongue};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A script older than this is considered stuck.
const MOST: Duration = Duration::from_secs(3 * 3600);

/// A temporary file that deletes itself.
pub(crate) struct Temp(PathBuf);

impl Temp {
    pub(crate) fn new(kind: &str, text: &str) -> Result<Self, String> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("joki-kode-{}-{n}.{kind}", std::process::id()));
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        Ok(Self(path))
    }
    pub(crate) fn path(&self) -> String {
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
pub(crate) fn finish(mut cmd: Command, cancel: &Cancel) -> Result<(bool, String, String), String> {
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
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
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

pub(crate) fn said((ok, out, err): (bool, String, String)) -> Result<String, String> {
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
    code::adobe(app, &file.path(), cancel)?;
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
        serde_json::from_slice(&std::fs::read(about::data().join("blender.json")).ok()?).ok()?;
    let port = u16::try_from(v["port"].as_u64()?).ok()?;
    TcpStream::connect(("127.0.0.1", port)).ok()?;
    Some((port, v["token"].as_str()?.into()))
}

pub fn blender_is_open() -> bool {
    apps::has_process("Blender")
}

/// Opens Blender together with its bridge, so that code can go straight in.
pub fn start_blender(app: &Path) -> Result<(), String> {
    let script = about::data().join("blender_bridge.py");
    std::fs::create_dir_all(about::data()).map_err(|e| e.to_string())?;
    std::fs::write(&script, include_str!("blender.py")).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(about::data().join("blender.json"));
    // What is waited for is the bridge, not this.
    apps::start_with(app, &["--python", &script.to_string_lossy()])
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

/// Python with UNO in the LibreOffice that is open. What reaches in runs inside the fence, and only says
/// what LibreOffice itself should do.
fn office(job: &str, with: &str, cancel: &Cancel) -> Result<String, String> {
    let python = code::office().ok_or(t(
        "Python buat LibreOffice nggak ketemu. Pasang python3-uno dulu.",
        "The Python that LibreOffice needs was not found. Install python3-uno first.",
    ))?;
    let name = format!("joki-{}", std::process::id());
    let ask = format!("{name}\n{job}\n{with}");
    let (tool, file) = (
        Temp::new("py", include_str!("office.py"))?,
        Temp::new("txt", &ask)?,
    );
    let line = format!("'{python}' '{}' '{}'", tool.path(), file.path());
    let folder = std::env::temp_dir();
    let begun = Instant::now();
    loop {
        // One that is open already hears this too, and starts to listen.
        code::open_office(&name)?;
        let cmd = code::shell(&line, &folder, false, (false, false))?;
        let end = finish(cmd, cancel)?;
        let closed = end.2.contains("NoConnectException");
        if !closed || begun.elapsed() > Duration::from_secs(40) || cancel.is_cancelled() {
            return said(end);
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

/// The cells of the open spreadsheet, and the address of the first one.
pub fn read_office(
    range: &str,
    cancel: &Cancel,
) -> Result<(Vec<Vec<String>>, (usize, usize)), String> {
    let got: Value = serde_json::from_str(&office("read", range, cancel)?)
        .map_err(|e| format!("the cells could not be read: {e}"))?;
    let at = |i: usize| got["start"][i].as_u64().unwrap_or(1) as usize;
    Ok((rows(&got), (at(0), at(1))))
}

/// Fills cells, and gives back what they show afterwards.
pub fn write_office(
    start: &str,
    rows_to: &[Vec<String>],
    cancel: &Cancel,
) -> Result<Vec<Vec<String>>, String> {
    let ask = json!({"start": start, "rows": rows_to}).to_string();
    let got: Value = serde_json::from_str(&office("write", &ask, cancel)?)
        .map_err(|e| format!("the cells could not be read back: {e}"))?;
    Ok(rows(&got))
}

fn rows(v: &Value) -> Vec<Vec<String>> {
    let text = |c: &Value| c.as_str().unwrap_or_default().to_string();
    let row = |r: &Value| r.as_array().into_iter().flatten().map(text).collect();
    v["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(row)
        .collect()
}

/// A shell command. Except in Full control, it may only write in its working folder and has no
/// internet.
fn shell(code: &str, folder: &str, free: bool, cancel: &Cancel) -> Result<String, String> {
    let folder = match folder.trim() {
        "" => about::home().join("Documents/Joki"),
        "~" => return shell(code, "", free, cancel),
        f => match f.strip_prefix("~/") {
            Some(rest) => about::home().join(rest),
            None => PathBuf::from(f),
        },
    };
    if !folder.is_absolute() || folder == about::home() || folder == Path::new("/") {
        return Err("pick a project folder, not the whole home folder or disk".into());
    }
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let folder = folder.canonicalize().map_err(|e| e.to_string())?;
    let cmd = code::shell(code, &folder, free, joki_core::openly(code))?;
    let hint = |s: String| match code::fenced(&s).filter(|_| !free) {
        Some(why) => format!("{s}\n({why})"),
        None => s,
    };
    said(finish(cmd, cancel)?).map(hint).map_err(hint)
}

fn nowhere(app: &str) -> String {
    let said = format!("no app called {app:?} on this Mac");
    joki_core::system().words(&said).into_owned()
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
    let find = || app.clone().ok_or_else(|| nowhere(named));
    match tongue(named) {
        Tongue::Shell => shell(code, folder, free, cancel),
        Tongue::Python => blender(&find()?.1, code, cancel),
        Tongue::Office => office("run", code, cancel),
        Tongue::ExtendScript => adobe(&find()?.0, code, cancel),
        Tongue::AppleScript => code::script(&find()?.0, code, cancel),
    }
}
