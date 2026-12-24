//! Finding and opening apps, through the desktop entries that every Linux desktop shares.

use super::screen::panes;
use super::wins::{self, Id};
use crate::os::{Front, Installed, Pane, Whereabouts};
use base64::Engine;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// One app, from its `.desktop` file.
#[derive(Clone, Debug, Default, PartialEq)]
struct Entry {
    path: PathBuf,
    name: String,
    exec: Vec<String>,
    icon: String,
    /// The class its windows have, if the file says so.
    class: String,
    /// It opens web addresses.
    browses: bool,
}

impl Entry {
    /// `None` if it is not an app that the user would open.
    fn read(path: &Path, text: &str) -> Option<Self> {
        let body = text.split_once("[Desktop Entry]")?.1;
        let body = body.split("\n[").next().unwrap_or(body);
        let field = |name: &str| {
            let lines = body.lines().filter_map(|l| l.split_once('='));
            let mut own = lines.filter(|(k, _)| k.trim() == name);
            own.next().map(|(_, v)| v.trim().to_string())
        };
        let is = |name: &str| field(name).is_some_and(|v| v == "true");
        if field("Type")? != "Application" || is("NoDisplay") || is("Hidden") {
            return None;
        }
        Some(Self {
            path: path.into(),
            name: field("Name").filter(|n| !n.is_empty())?,
            exec: words(&field("Exec")?),
            icon: field("Icon").unwrap_or_default(),
            class: field("StartupWMClass").unwrap_or_default(),
            browses: field("MimeType").is_some_and(|m| m.contains("x-scheme-handler/http")),
        })
    }

    /// The name of its program, without its folder.
    fn program(&self) -> String {
        let mut words = self.exec.iter().filter(|w| !w.contains('=') && *w != "env");
        let first = words.next().map(String::as_str).unwrap_or_default();
        let name = Path::new(first).file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    /// The command that opens it, with these files or addresses.
    fn command(&self, with: &[&str]) -> Vec<String> {
        let mut out = vec![];
        let mut given = false;
        for w in &self.exec {
            match w.as_str() {
                "%f" | "%F" | "%u" | "%U" => {
                    given = true;
                    out.extend(with.iter().map(|s| s.to_string()));
                }
                // Its icon, its name and its own file. No app needs them.
                "%i" | "%c" | "%k" => {}
                w => out.push(w.replace("%%", "%")),
            }
        }
        if !given {
            out.extend(with.iter().map(|s| s.to_string()));
        }
        out
    }

    /// How well a window with these two class names, of this program, fits to it. Zero is certain, and
    /// `None` means that it belongs to another app.
    fn fit(&self, class: &(String, String), program: &str) -> Option<usize> {
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let is = |a: &str| {
            let names = [&class.0, &class.1];
            !a.is_empty() && names.iter().any(|b| a.eq_ignore_ascii_case(b))
        };
        // Programs often have a second entry for their settings, with more in its command.
        let more = self.command(&[]).len();
        match self.program() {
            _ if is(&self.class) => Some(0),
            _ if is(&stem) => Some(1),
            own if is(&own) || !own.is_empty() && own == program => Some(1 + more),
            // `google-chrome-stable` starts `chrome`, which does not always say who it is.
            _ if class.0.is_empty() && !program.is_empty() => {
                let own = own_words(&self.program());
                own.contains(&program.to_lowercase()).then_some(9 + more)
            }
            _ => None,
        }
    }
}

/// `google-chrome-stable` is made of three words.
fn own_words(program: &str) -> Vec<String> {
    let all = program.to_lowercase();
    all.split(['-', '_', '.']).map(String::from).collect()
}

/// A command line, cut into its words the way a desktop entry wants it.
fn words(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quoted, mut any) = (vec![], String::new(), false, false);
    let mut all = line.chars();
    while let Some(c) = all.next() {
        match c {
            '"' => (quoted, any) = (!quoted, true),
            '\\' => word.extend(all.next()),
            ' ' if !quoted => {
                if any || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                any = false;
            }
            c => word.push(c),
        }
    }
    if any || !word.is_empty() {
        out.push(word);
    }
    out
}

fn folders() -> Vec<PathBuf> {
    let home = super::about::home();
    let own = super::about::data();
    let mut all: Vec<PathBuf> = own.parent().map(Path::to_path_buf).into_iter().collect();
    let shared = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let shared = match shared.is_empty() {
        true => "/usr/local/share:/usr/share".into(),
        false => shared,
    };
    all.extend(shared.split(':').map(PathBuf::from));
    all.push(home.join(".local/share/flatpak/exports/share"));
    all.push("/var/lib/flatpak/exports/share".into());
    all.push("/var/lib/snapd/desktop".into());
    all.into_iter().map(|d| d.join("applications")).collect()
}

/// Every app that is installed. Read again at most every few seconds.
fn entries() -> Vec<Entry> {
    static KNOWN: Mutex<Option<(Instant, Vec<Entry>)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, all)) = known.as_ref() {
        if at.elapsed() < Duration::from_secs(20) {
            return all.clone();
        }
    }
    let mut all: Vec<Entry> = vec![];
    for folder in folders() {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        for path in files.map(|f| f.path()) {
            let name = path.file_name().unwrap_or_default();
            let desktop = path.extension().is_some_and(|e| e == "desktop");
            // The first folder that has it wins, so the user can replace one.
            let known = all.iter().any(|e| e.path.file_name() == Some(name));
            if !desktop || known {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            all.extend(Entry::read(&path, &text));
        }
    }
    *known = Some((Instant::now(), all.clone()));
    all
}

fn program(pid: i32) -> String {
    let path = std::fs::read_link(format!("/proc/{pid}/exe")).unwrap_or_default();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // The system adds this to the name when the program was replaced by an update.
    name.trim_end_matches(" (deleted)").to_string()
}

fn entry_of(window: Id, pid: i32) -> Option<Entry> {
    let class = wins::class(window).unwrap_or_default();
    let program = program(pid);
    let all = entries().into_iter();
    let fits = all.filter_map(|e| Some((e.fit(&class, &program)?, e)));
    fits.min_by_key(|(far, _)| *far).map(|(_, e)| e)
}

fn active() -> Option<(Id, i32)> {
    let window = wins::active()?;
    Some((window, wins::pid(window)?))
}

/// Joki's own window is in front, and there is nothing else that could be.
static ALONE: Mutex<Option<Instant>> = Mutex::new(None);

/// Without any window, the user is looking at the desktop, and that is a place to start from too.
pub fn frontmost() -> Option<Front> {
    let own = std::process::id() as i32;
    let alone = || {
        let at = *ALONE.lock().unwrap_or_else(|e| e.into_inner());
        at.is_some_and(|t| t.elapsed() < Duration::from_secs(3))
    };
    if let Some((window, pid)) = active().filter(|(_, pid)| *pid != own || !alone()) {
        return Some(Front {
            pid,
            id: id_of(pid),
            name: name_of(window, pid),
        });
    }
    let nobody = panes().iter().all(|p| p.pid == own);
    nobody.then(|| Front {
        pid: 0,
        id: "desktop".into(),
        name: "Desktop".into(),
    })
}

/// The name that the user knows it by, or else what its window calls itself.
pub(super) fn name_of(window: Id, pid: i32) -> String {
    if let Some(e) = entry_of(window, pid) {
        return e.name;
    }
    // A dialog often only says that it belongs to another window.
    if let Some(e) = wins::over(window).and_then(|w| entry_of(w, pid)) {
        return e.name;
    }
    let class = wins::class(window).map(|c| c.1);
    class
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| program(pid))
}

/// It opens web pages.
pub(super) fn browses(pid: i32) -> bool {
    let pane = panes().into_iter().find(|p| p.pid == pid);
    pane.and_then(|p| entry_of(p.id, pid))
        .is_some_and(|e| e.browses)
}

pub fn id_of(pid: i32) -> String {
    // What runs the programs of others says nothing about the app.
    const RUNNERS: &[&str] = &["electron", "gjs", "java", "node", "perl", "python", "wine"];
    let program = program(pid);
    let known = !program.is_empty() && !RUNNERS.iter().any(|r| program.starts_with(r));
    if known {
        return joki_core::app_id(&program);
    }
    let pane = panes().into_iter().find(|p| p.pid == pid);
    let entry = pane.and_then(|p| entry_of(p.id, pid));
    joki_core::app_id(&entry.map_or(program, |e| e.program()))
}

/// The desktop always is.
pub fn is_alive(pid: i32) -> bool {
    pid == 0 || Path::new(&format!("/proc/{pid}")).exists()
}

/// The frontmost window of that app.
fn window_of(e: &Entry) -> Option<Id> {
    let own = |w: &Id| {
        let class = wins::class(*w).unwrap_or_default();
        let program = wins::pid(*w).map(program).unwrap_or_default();
        e.fit(&class, &program).is_some()
    };
    wins::all().into_iter().find(own)
}

/// The apps that Joki started and that ended in an error.
static FELL: Mutex<Vec<i32>> = Mutex::new(vec![]);

/// It is gone, and the system has stopped it because of an error. An app here also ends when its last
/// window is closed, and that is nothing special. Only its parent knows, so for an app that Joki did not
/// start it is not known.
pub fn crashed(pid: i32) -> bool {
    // Whoever waits for it hears about it at this very moment.
    std::thread::sleep(Duration::from_millis(20));
    let fell = FELL.lock().unwrap_or_else(|e| e.into_inner());
    fell.contains(&pid)
}

/// Waits for its end in the background, as a parent has to.
fn look_after(mut child: Child) {
    use std::os::unix::process::ExitStatusExt;
    const ERRORS: &[i32] = &[
        libc::SIGABRT,
        libc::SIGBUS,
        libc::SIGFPE,
        libc::SIGILL,
        libc::SIGSEGV,
        libc::SIGSYS,
        libc::SIGTRAP,
    ];
    std::thread::spawn(move || {
        let pid = child.id() as i32;
        let end = child.wait().ok();
        // A script that starts the app passes the number of the signal on like this.
        let signal = end.and_then(|e| e.signal().or(e.code().map(|c| c - 128)));
        if signal.is_some_and(|s| ERRORS.contains(&s)) {
            FELL.lock().unwrap_or_else(|e| e.into_inner()).push(pid);
        }
    });
}

pub fn activate(pid: i32) {
    if let Some(p) = panes().into_iter().find(|p| p.pid == pid) {
        wins::show(p.id);
    }
}

/// If the app is gone, the window that was below it comes.
pub fn insist(pid: i32) -> Result<(), String> {
    let own = std::process::id() as i32;
    let all = panes();
    let next = all.iter().find(|p| p.pid == pid);
    match next.or_else(|| all.iter().find(|p| p.pid != own)) {
        Some(p) => wins::show(p.id),
        None => *ALONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now()),
    }
    Ok(())
}

pub fn raise(pid: i32) {
    if let Some(p) = panes().into_iter().find(|p| p.pid == pid) {
        wins::lift(p.id);
    }
}

fn installed_as(e: Entry) -> Installed {
    Installed {
        name: e.name,
        path: e.path,
    }
}

pub fn installed() -> Vec<Installed> {
    let mut all = running();
    for e in entries() {
        if !all.iter().any(|a| a.path == e.path) {
            all.push(installed_as(e));
        }
    }
    all
}

pub fn running() -> Vec<Installed> {
    let own = std::process::id() as i32;
    let mut all: Vec<Installed> = vec![];
    for p in panes().into_iter().filter(|p| p.pid != own) {
        if let Some(e) = entry_of(p.id, p.pid) {
            if !all.iter().any(|a| a.path == e.path) {
                all.push(installed_as(e));
            }
        }
    }
    all
}

/// Starts it on its own, so it stays when Joki ends. Returns its process.
fn launch(command: &[String]) -> Result<i32, String> {
    use std::os::unix::process::CommandExt;
    let (program, args) = command.split_first().ok_or("there is nothing to start")?;
    let mut cmd = outside(program);
    cmd.args(args).process_group(0);
    let child = quietly(&mut cmd)
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let pid = child.id() as i32;
    look_after(child);
    Ok(pid)
}

/// The apps that Joki has just started: when, and with which process.
static STARTED: Mutex<Vec<(PathBuf, Instant, i32)>> = Mutex::new(vec![]);

fn start(e: &Entry, with: &[&str]) -> Result<(), String> {
    let pid = launch(&e.command(with))?;
    let mut all = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|(p, ..)| *p != e.path);
    all.push((e.path.clone(), Instant::now(), pid));
    Ok(())
}

/// It is still busy starting. Some hand over to another process at once, so those get a few seconds.
fn is_starting(e: &Entry) -> bool {
    let all = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    all.iter().any(|(path, at, pid)| {
        let most = if is_alive(*pid) { 60 } else { 5 };
        *path == e.path && at.elapsed() < Duration::from_secs(most)
    })
}

/// A program that is not a part of Joki, without Joki's own surroundings.
pub(super) fn outside(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(program);
    c.env_clear()
        .envs(joki_core::for_others(std::env::vars_os().collect()));
    c
}

/// Without a word.
fn quietly(cmd: &mut Command) -> &mut Command {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
}

fn entry_at(path: &Path) -> Option<Entry> {
    let known = entries().into_iter().find(|e| e.path == path);
    known.or_else(|| Entry::read(path, &std::fs::read_to_string(path).ok()?))
}

pub fn open(what: &Path, with: Option<&str>) -> Result<(), String> {
    let file = what.to_string_lossy();
    if let Some(app) = with {
        let all = entries();
        let names: Vec<String> = all.iter().map(|e| e.name.clone()).collect();
        let found = joki_core::find_app(app, &names).map(|i| &all[i]);
        let e = found.ok_or(format!("no app called {app:?} on this computer"))?;
        return start(e, &[&file]);
    }
    if what.extension().is_some_and(|e| e == "desktop") {
        let e = entry_at(what).ok_or("that app cannot be started")?;
        // As a dock does: an app that has a window comes to the front, and is not started again.
        if let Some(window) = window_of(&e) {
            wins::show(window);
            return Ok(());
        }
        // Otherwise it would come twice.
        if is_starting(&e) {
            return Ok(());
        }
        return start(&e, &[]);
    }
    open_url(&file).map(drop)
}

/// Opens an address. Returns the app that handles it.
pub fn open_url(url: &str) -> Result<Option<PathBuf>, String> {
    let is_page = url.starts_with("http://") || url.starts_with("https://");
    // In the browser that the user is looking at, which need not be the usual one.
    let front = || {
        let (window, pid) = active()?;
        entry_of(window, pid).filter(|e| is_page && e.browses)
    };
    if let Some(e) = front() {
        start(&e, &[url])?;
        return Ok(Some(e.path));
    }
    let mut cmd = outside("xdg-open");
    let mut child = quietly(cmd.arg(url)).spawn().map_err(|e| e.to_string())?;
    // It ends at once, unless it has to start the app itself.
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(3) {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => break,
            Ok(Some(_)) => return Err("nothing here can open that".into()),
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    }
    std::thread::spawn(move || child.wait());
    Ok(is_page.then(browser).flatten().map(|e| e.path))
}

/// The browser that the user picked.
fn browser() -> Option<Entry> {
    let mut cmd = outside("xdg-settings");
    let said = cmd.args(["get", "default-web-browser"]).output().ok()?;
    let name = String::from_utf8_lossy(&said.stdout).trim().to_string();
    let is = |e: &Entry| e.path.file_name().is_some_and(|f| *f == *name);
    entries().into_iter().find(is)
}

/// Opens an address without waiting for anything.
pub fn show_page(url: &str) {
    let _ = launch(&["xdg-open".into(), url.into()]);
}

/// Runs a command in a window of the user's own terminal, for something only they can do there.
pub fn in_terminal(path: &Path, args: &[&str], _home: &Path) -> Result<(), String> {
    const ALL: &[(&str, &str)] = &[
        ("x-terminal-emulator", "-e"),
        ("gnome-terminal", "--"),
        ("ptyxis", "--"),
        ("kgx", "--"),
        ("konsole", "-e"),
        ("xfce4-terminal", "-x"),
        ("alacritty", "-e"),
        ("kitty", "--"),
        ("foot", "--"),
        ("xterm", "-e"),
    ];
    let mut line: Vec<String> = vec![path.to_string_lossy().into()];
    line.extend(args.iter().map(|a| a.to_string()));
    let opened = ALL.iter().any(|(terminal, run)| {
        let all = [terminal.to_string(), run.to_string()];
        let all: Vec<String> = all.into_iter().chain(line.clone()).collect();
        launch(&all).is_ok()
    });
    match opened {
        true => Ok(()),
        false => Err(format!("run this in a terminal: {}", line.join(" "))),
    }
}

pub fn start_with(app: &Path, args: &[&str]) -> Result<(), String> {
    let e = entry_at(app).ok_or("that app cannot be started")?;
    start(&e, args)
}

pub fn has_process(name: &str) -> bool {
    // The system only keeps the first 15 letters.
    let name: String = name.chars().take(15).collect();
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|p| std::fs::read_to_string(p.path().join("comm")).ok())
        .any(|c| c.trim().eq_ignore_ascii_case(&name))
}

/// Follows an app on its way to the front.
pub struct Tracker {
    entry: Option<Entry>,
}

impl Tracker {
    pub fn new(path: &Path) -> Self {
        Self {
            entry: entry_at(path),
        }
    }

    fn owns(&self, window: Id, pid: i32) -> bool {
        let class = wins::class(window).unwrap_or_default();
        let own = |e: &Entry| e.fit(&class, &program(pid)).is_some();
        self.entry.as_ref().is_some_and(own)
    }

    pub fn front(&self) -> Option<i32> {
        let (window, pid) = active()?;
        self.owns(window, pid).then_some(pid)
    }

    pub fn whereabouts(&self) -> Whereabouts {
        let own = |p: &Pane| self.owns(p.id, p.pid);
        if let Some(p) = panes().into_iter().find(own) {
            return Whereabouts::Behind(p.pid);
        }
        let busy = |e: &Entry| is_starting(e) || has_process(&e.program());
        match self.entry.as_ref().is_some_and(busy) {
            true => Whereabouts::Starting,
            false => Whereabouts::Away,
        }
    }
}

/// The largest picture there is for that icon.
fn picture(icon: &str) -> Option<PathBuf> {
    if icon.starts_with('/') {
        return Some(PathBuf::from(icon)).filter(|p| p.exists());
    }
    let mut places = vec![];
    for base in folders().iter().filter_map(|f| f.parent()) {
        for size in ["256x256", "128x128", "scalable", "96x96", "64x64", "48x48"] {
            places.push(base.join("icons/hicolor").join(size).join("apps"));
        }
        places.push(base.join("pixmaps"));
    }
    let files = places
        .iter()
        .flat_map(|p| ["png", "svg"].map(|kind| p.join(format!("{icon}.{kind}"))));
    files.into_iter().find(|p| p.exists())
}

pub fn icon(id: &str) -> Option<String> {
    let entry = match id {
        "browser" => browser()?,
        id => {
            let own = |e: &Entry| joki_core::app_id(&e.program()) == id;
            entries().into_iter().find(own)?
        }
    };
    let file = picture(&entry.icon)?;
    let kind = match file.extension()?.to_str()? {
        "svg" => "svg+xml",
        kind => kind,
    };
    let data = base64::engine::general_purpose::STANDARD.encode(std::fs::read(&file).ok()?);
    Some(format!("data:image/{kind};base64,{data}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHROME: &str = "[Desktop Entry]\nVersion=1.0\nName=Google Chrome\nName[id]=Chrome\n\
        Exec=/usr/bin/google-chrome-stable %U\nIcon=google-chrome\nType=Application\n\
        StartupWMClass=Google-chrome\n\n[Desktop Action new-window]\nName=New Window\n\
        Exec=/usr/bin/google-chrome-stable --new\n";

    #[test]
    fn a_desktop_entry_becomes_an_app() {
        let e = Entry::read(Path::new("/x/google-chrome.desktop"), CHROME).unwrap();
        assert_eq!(e.name, "Google Chrome");
        assert_eq!(e.program(), "google-chrome-stable");
        assert!(!e.browses);
        let web = CHROME.replace("Version=1.0", "MimeType=text/html;x-scheme-handler/http;");
        assert!(Entry::read(Path::new("/x/a.desktop"), &web).is_some_and(|e| e.browses));
        assert_eq!(e.command(&[]), ["/usr/bin/google-chrome-stable"]);
        let page = ["/usr/bin/google-chrome-stable", "a b.html"];
        assert_eq!(e.command(&["a b.html"]), page);
        let class = |a: &str, b: &str| (a.to_string(), b.to_string());
        let window = class("google-chrome", "Google-chrome");
        assert_eq!(e.fit(&window, "chrome"), Some(0));
        assert_eq!(e.fit(&class("code", "Code"), "code"), None);
        assert!(e.fit(&class("", ""), "chrome").is_some());
        assert_eq!(e.fit(&class("", ""), "code"), None);
        let hidden = CHROME.replace("Version=1.0", "NoDisplay=true");
        assert_eq!(Entry::read(Path::new("/x/a.desktop"), &hidden), None);
    }

    #[test]
    fn a_crash_is_not_a_normal_end() {
        let run = |what: &str| {
            let pid = launch(&["sh".into(), "-c".into(), what.into()]).unwrap();
            while is_alive(pid) {
                std::thread::sleep(Duration::from_millis(5));
            }
            crashed(pid)
        };
        assert!(run("kill -SEGV $$"));
        assert!(run("exit 139"));
        assert!(!run("exit 0") && !run("exit 1") && !run("kill -TERM $$"));
    }

    /// Needs a desktop with a terminal. Run by hand.
    #[test]
    #[ignore]
    fn a_terminal_opens_with_a_command() {
        let told = std::env::temp_dir().join("joki-terminal");
        let _ = std::fs::remove_file(&told);
        let say = format!("test -t 0 && env > {}; sleep 2", told.display());
        in_terminal(Path::new("/bin/sh"), &["-c", &say], Path::new("/")).unwrap();
        std::thread::sleep(Duration::from_millis(1800));
        let shown: Vec<String> = panes().into_iter().map(|p| p.app).collect();
        let env = std::fs::read_to_string(&told).unwrap();
        println!("windows {shown:?}");
        assert!(!shown.is_empty() && env.contains("HOME=") && !env.contains("APPDIR="));
    }

    #[test]
    fn commands_are_cut_into_words() {
        assert_eq!(
            words("env A=1 \"/opt/My App/run\" --x \\$y"),
            ["env", "A=1", "/opt/My App/run", "--x", "$y"]
        );
        let e = Entry {
            exec: words("env A=1 /opt/run --name \"\""),
            ..Entry::default()
        };
        assert_eq!(e.program(), "run");
        assert_eq!(e.command(&[]).last().unwrap(), "");
    }
}
