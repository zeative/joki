//! KWin, through a script that it runs for as long as Joki runs.

use super::super::about;
use super::{Host, Look, Win};
use crate::os::photo::Photo;
use crate::os::Rect;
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
        let look = Look {
            front: some(&told.front),
            mouse: None,
            windows: told
                .windows
                .into_iter()
                .map(|w| Win {
                    id: number(&w.id),
                    pid: w.pid,
                    class: w.class,
                    title: w.title,
                    regular: w.regular,
                    over: some(&w.over),
                    body: rect(w.body),
                    outer: rect(w.outer),
                    in_x: Some(w.in_x).filter(|x| *x != 0),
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
}

pub struct Kwin {
    conn: Connection,
    known: Arc<Known>,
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
        let name = conn.unique_name()?.to_string();
        let this = Self { conn, known };
        let script = FOLLOW.replace("%NAME%", &name).replace("%KEY%", &key);
        let began = this.run("joki", &script);
        if let Err(e) = &began {
            crate::log::write(&format!("KWin did not take the script: {e}"));
        }
        began.ok()?;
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
        wait.unwrap_or_else(|e| e.into_inner()).0.clone()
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
        options.insert("include-decoration", true.into());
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
        // It has the frame and not the shadow, so the part is counted from there.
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
        static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *KNOWN.get_or_init(|| {
            let some = self.look().and_then(|l| l.windows.into_iter().next());
            some.is_some_and(|w| self.picture(w.id, w.body).is_some())
        })
    }
}
