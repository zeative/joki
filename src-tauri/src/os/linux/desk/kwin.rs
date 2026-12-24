//! KWin, through a script that it runs for as long as Joki runs.

use super::super::about;
use super::super::x::x;
use super::{Host, Look, Win};
use crate::os::photo::Photo;
use crate::os::{Point, Rect};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::os::fd::AsFd;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use zbus::blocking::{connection::Builder, Connection};
use zbus::zvariant::{DynamicType, OwnedValue, Value};

const KWIN: &str = "org.kde.KWin";
const PATH: &str = "/id/zeative/Joki";
const FOLLOW: &str = include_str!("kwin.js");

#[derive(Deserialize)]
struct Told {
    front: String,
    windows: Vec<One>,
}

#[derive(Deserialize)]
struct One {
    id: String,
    pid: i32,
    class: (String, String),
    title: String,
    regular: bool,
    over: String,
    body: [f64; 4],
    outer: [f64; 4],
    in_x: u32,
}

/// KWin has long names for its windows, and Joki needs a number.
fn number(id: &str) -> i64 {
    let hash = id.bytes().fold(0xcbf2_9ce4_8422_2325, |h: u64, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    (hash >> 12) as i64
}

#[derive(Default)]
struct Known {
    look: Mutex<Option<Look>>,
    names: Mutex<HashMap<i64, String>>,
    new: Condvar,
    mouse: Mutex<Option<Point>>,
    pressed: Mutex<Option<fn(&str)>>,
}

impl Known {
    fn hear(&self, text: &str) {
        let Ok(told) = serde_json::from_str::<Told>(text) else {
            return;
        };
        let rect = |[x, y, w, h]: [f64; 4]| Rect::new(x, y, w, h);
        let names = told.windows.iter().map(|w| (number(&w.id), w.id.clone()));
        *self.names.lock().unwrap_or_else(|e| e.into_inner()) = names.collect();
        let some = |id: &str| (!id.is_empty()).then(|| number(id));
        // Plasma 6 does not say any more which of them still use X11.
        let known = told.windows.iter().any(|w| w.in_x != 0);
        let in_x = x().filter(|_| !known).map(|x| {
            let all = x.windows().into_iter();
            all.filter_map(|n| Some((n, x.pid(n)?, x.title(n))))
                .collect::<Vec<_>>()
        });
        let in_x = in_x.unwrap_or_default();
        let number_in_x = |w: &One| {
            let mut own = in_x
                .iter()
                .filter(|(_, pid, title)| *pid == w.pid && w.title.starts_with(title.as_str()));
            Some(w.in_x)
                .filter(|n| *n != 0)
                .or(own.next().map(|(n, ..)| *n))
        };
        let look = Look {
            front: some(&told.front),
            mouse: None,
            windows: told
                .windows
                .into_iter()
                .map(|w| Win {
                    in_x: number_in_x(&w),
                    id: number(&w.id),
                    pid: w.pid,
                    class: w.class,
                    title: w.title,
                    regular: w.regular,
                    over: some(&w.over),
                    body: rect(w.body),
                    outer: rect(w.outer),
                })
                .collect(),
        };
        *self.look.lock().unwrap_or_else(|e| e.into_inner()) = Some(look);
        self.new.notify_all();
    }
}

/// What the script talks to.
struct Listener {
    key: String,
    known: Arc<Known>,
}

#[zbus::interface(name = "id.zeative.Joki.Listener")]
impl Listener {
    fn told(&self, key: &str, windows: &str) {
        if key == self.key {
            self.known.hear(windows);
        }
    }

    fn mouse(&self, key: &str, at: &str) {
        let mut both = at.split(' ').filter_map(|n| n.parse::<f64>().ok());
        let at = both.next().zip(both.next());
        if let Some((x, y)) = at.filter(|_| key == self.key) {
            let mut mouse = self.known.mouse.lock().unwrap_or_else(|e| e.into_inner());
            *mouse = Some(Point::new(x, y));
        }
    }

    fn pressed(&self, key: &str, name: &str) {
        let tell = *self.known.pressed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tell) = tell.filter(|_| key == self.key) {
            let name = name.to_string();
            // KWin waits for the answer to this.
            std::thread::spawn(move || tell(&name));
        }
    }
}

pub struct Kwin {
    conn: Connection,
    known: Arc<Known>,
    key: String,
}

/// KWin would go on with the script after Joki has ended. By then this process can hardly do anything
/// itself any more.
extern "C" fn leave() {
    let to = ["--session", "--dest=org.kde.KWin", "/Scripting"];
    let done = super::super::apps::outside("dbus-send")
        .args(to)
        .args(["org.kde.kwin.Scripting.unloadScript", "string:joki"])
        .status();
    drop(done);
}

/// What KWin calls the keys of a shortcut like `Control+Alt+Space`.
fn sequence(keys: &str) -> String {
    let name = |k: &str| match k {
        "Control" | "CommandOrControl" | "CmdOrCtrl" => "Ctrl".to_string(),
        "Super" | "Command" | "Cmd" => "Meta".into(),
        "Option" => "Alt".into(),
        "Enter" => "Return".into(),
        "PageUp" => "PgUp".into(),
        "PageDown" => "PgDown".into(),
        "Backquote" => "`".into(),
        "Minus" => "-".into(),
        "Equal" => "=".into(),
        "Comma" => ",".into(),
        "Period" => ".".into(),
        "Slash" => "/".into(),
        "Backslash" => "\\".into(),
        "Semicolon" => ";".into(),
        "Quote" => "'".into(),
        "BracketLeft" => "[".into(),
        "BracketRight" => "]".into(),
        k => ["Key", "Digit", "Arrow"]
            .iter()
            .find_map(|p| k.strip_prefix(p))
            .unwrap_or(k)
            .into(),
    };
    let all: Vec<String> = keys.split('+').map(name).collect();
    all.join("+")
}

impl Kwin {
    pub fn new() -> Option<Self> {
        let known = Arc::new(Known::default());
        let key = super::new_key();
        let listener = Listener {
            key: key.clone(),
            known: known.clone(),
        };
        let conn = Builder::session().ok()?.serve_at(PATH, listener).ok()?;
        let conn = conn.method_timeout(Duration::from_secs(3)).build().ok()?;
        let this = Self { conn, known, key };
        let began = this.follow(&[]);
        if let Err(e) = &began {
            crate::log::write(&format!("KWin did not take the script: {e}"));
        }
        began.ok()?;
        extern "C" {
            fn atexit(last: extern "C" fn()) -> i32;
        }
        // SAFETY: only registers a function that is always there.
        unsafe { atexit(leave) };
        Some(this)
    }

    fn call<B>(&self, path: &str, face: &str, what: &str, body: &B) -> Result<zbus::Message, String>
    where
        B: Serialize + DynamicType,
    {
        self.conn
            .call_method(Some(KWIN), path, Some(face), what, body)
            .map_err(|e| e.to_string())
    }

    fn follow(&self, keys: &[String]) -> Result<(), String> {
        let own = self.conn.unique_name();
        let own = own.map(|n| n.to_string()).unwrap_or_default();
        let keys: Vec<(&String, String)> = keys.iter().map(|k| (k, sequence(k))).collect();
        let keys = serde_json::to_string(&keys).map_err(|e| e.to_string())?;
        let script = FOLLOW
            .replace("%NAME%", &own)
            .replace("%KEY%", &self.key)
            .replace("%KEYS%", &keys);
        self.run("joki", &script)
    }

    /// Gives KWin a script, in place of the one with the same name.
    fn run(&self, name: &str, script: &str) -> Result<(), String> {
        const ALL: (&str, &str) = ("/Scripting", "org.kde.kwin.Scripting");
        let fail = |e: std::io::Error| e.to_string();
        let folder = about::data();
        std::fs::create_dir_all(&folder).map_err(fail)?;
        let path = folder.join(format!("{name}.kwin.js"));
        let _ = std::fs::remove_file(&path);
        std::io::Write::write_all(
            &mut about::private_file(&path).map_err(fail)?,
            script.as_bytes(),
        )
        .map_err(fail)?;
        let _ = self.call(ALL.0, ALL.1, "unloadScript", &(name,));
        let file = path.to_string_lossy();
        let id = self.call(ALL.0, ALL.1, "loadScript", &(&*file, name))?;
        let id = id.body().deserialize::<i32>().map_err(|e| e.to_string())?;
        // Plasma 6 has them in a folder of their own.
        let places = [format!("/Scripting/Script{id}"), format!("/{id}")];
        let run = |p: &String| self.call(p, "org.kde.kwin.Script", "run", &()).is_ok();
        let done = places.iter().any(run);
        // It is read when it is run.
        std::thread::sleep(Duration::from_millis(30));
        let _ = std::fs::remove_file(&path);
        done.then_some(())
            .ok_or_else(|| "it cannot be run".to_string())
    }

    fn name(&self, id: i64) -> Option<String> {
        let names = self.known.names.lock().unwrap_or_else(|e| e.into_inner());
        names.get(&id).cloned()
    }
}

impl Host for Kwin {
    fn look(&self) -> Option<Look> {
        let look = self.known.look.lock().unwrap_or_else(|e| e.into_inner());
        // The first time, it is just about to come.
        let most = Duration::from_millis(1500);
        let wait = self
            .known
            .new
            .wait_timeout_while(look, most, |l| l.is_none());
        let look = wait.unwrap_or_else(|e| e.into_inner()).0.clone()?;
        let mouse = self.known.mouse.lock().unwrap_or_else(|e| e.into_inner());
        Some(Look {
            mouse: *mouse,
            ..look
        })
    }

    fn keys(&self, all: &[String], pressed: fn(&str)) -> Result<bool, String> {
        *self.known.pressed.lock().unwrap_or_else(|e| e.into_inner()) = Some(pressed);
        self.follow(all).map(|()| true)
    }

    fn show(&self, id: i64) {
        let Some(name) = self.name(id) else { return };
        let script = format!(
            "const all = workspace.windowList ? workspace.windowList() : workspace.clientList();\n\
             const own = all.find(w => `${{w.internalId}}` === '{name}');\n\
             if (own) {{\n    own.minimized = false;\n    if (workspace.windowList)\n        \
             workspace.activeWindow = own;\n    else\n        workspace.activeClient = own;\n}}\n"
        );
        if let Err(e) = self.run("joki-show", &script) {
            crate::log::write(&format!("KWin did not show the window: {e}"));
        }
    }

    /// KWin only gives pictures to a program whose desktop entry says that it needs them.
    fn picture(&self, id: i64, part: Rect) -> Option<Photo> {
        let name = self.name(id)?;
        let (mut from, to) = std::io::pipe().ok()?;
        let mut options: HashMap<&str, Value> = HashMap::new();
        options.insert("include-decoration", false.into());
        options.insert("include-shadow", false.into());
        options.insert("native-resolution", true.into());
        let said = {
            let to = zbus::zvariant::Fd::from(to.as_fd());
            let body = (name.as_str(), options, to);
            let face = "org.kde.KWin.ScreenShot2";
            self.call("/org/kde/KWin/ScreenShot2", face, "CaptureWindow", &body)
        };
        drop(to);
        type Notes = HashMap<String, OwnedValue>;
        let notes: Notes = said.ok()?.body().deserialize().ok()?;
        let number = |k: &str| u32::try_from(notes.get(k)?.try_clone().ok()?).ok();
        let (w, h, row) = (number("width")?, number("height")?, number("stride")?);
        let mut px = vec![];
        from.read_to_end(&mut px).ok()?;
        let whole = Photo::new(w as usize, h as usize, row as usize, &px)?;
        // It has no shadow, so the part is counted from the corner without it.
        let win = super::find(id)?;
        let k = f64::from(w) / win.body.w.max(1.0);
        let (left, top) = (win.body.x - win.outer.x, win.body.y - win.outer.y);
        whole.part([
            (part.x - left) * k,
            (part.y - top) * k,
            part.w * k,
            part.h * k,
        ])
    }

    fn install(&self) -> Result<(), String> {
        Ok(())
    }

    fn has_pictures(&self) -> bool {
        // Only known once there is a window to try it with.
        static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if let Some(known) = KNOWN.get() {
            return *known;
        }
        let some = self.look().and_then(|l| l.windows.into_iter().next());
        some.is_some_and(|w| {
            let part = Rect::new(w.body.x - w.outer.x, w.body.y - w.outer.y, 8.0, 8.0);
            *KNOWN.get_or_init(|| self.picture(w.id, part).is_some())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_have_other_names_there() {
        assert_eq!(sequence("Control+Alt+Space"), "Ctrl+Alt+Space");
        assert_eq!(sequence("Super+Shift+KeyJ"), "Meta+Shift+J");
        assert_eq!(sequence("Alt+Digit1"), "Alt+1");
        assert_eq!(sequence("Control+ArrowUp"), "Ctrl+Up");
    }

    #[test]
    fn windows_are_heard_and_can_be_named() {
        let known = Known::default();
        known.hear(
            r#"{"front":"{a}","windows":[{"id":"{a}","pid":7,"class":["x","org.x"],"title":"T",
            "regular":true,"over":"","body":[1,2,3,4],"outer":[0,0,5,6],"in_x":0}]}"#,
        );
        let look = known.look.lock().unwrap().clone().unwrap();
        assert_eq!(look.front, Some(look.windows[0].id));
        assert!(look.windows[0].id > 0 && look.windows[0].in_x.is_none());
        assert_eq!(known.names.lock().unwrap()[&number("{a}")], "{a}");
    }
}
