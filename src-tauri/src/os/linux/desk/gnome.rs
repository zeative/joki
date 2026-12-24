//! GNOME Shell, through a small extension. GNOME only finds a new one when the user logs in.

use super::super::{about, apps, film};
use super::{Host, Look, Win};
use crate::os::photo::Photo;
use crate::os::{Point, Rect};
use joki_core::t;
use serde::Serialize;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use zbus::blocking::{connection::Builder, Connection, MessageIterator};
use zbus::zvariant::DynamicType;
use zbus::MatchRule;

const NAME: &str = "joki@zeative.id";
const SHELL: &str = "org.gnome.Shell";
const PATH: &str = "/id/zeative/Joki";
const FACE: &str = "id.zeative.Joki.Desk";
const BODY: &str = include_str!("gnome.js");

type Four = (i32, i32, i32, i32);
type Told = (i64, i32, String, String, String, bool, i64, Four, Four, u32);

/// The way in, which changed with GNOME 45.
fn whole(version: u32, key: &str) -> String {
    let (head, tail) = match version {
        ..45 => (
            "const {Clutter, Gio, GLib, Meta, Shell} = imports.gi;\nconst Main = imports.ui.main;\n",
            "\nclass Joki {\n    enable() {\n        this.desk = new Desk();\n    }\n\n    disable() {\n        \
             this.desk.close();\n        this.desk = null;\n    }\n}\n\nfunction init() {\n    return new Joki();\n}\n",
        ),
        _ => (
            "import Clutter from 'gi://Clutter';\nimport Gio from 'gi://Gio';\nimport GLib from 'gi://GLib';\n\
             import Meta from 'gi://Meta';\nimport Shell from 'gi://Shell';\n\
             import * as Main from 'resource:///org/gnome/shell/ui/main.js';\n\
             import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';\n",
            "\nexport default class Joki extends Extension {\n    enable() {\n        this.desk = new Desk();\n    \
             }\n\n    disable() {\n        this.desk.close();\n        this.desk = null;\n    }\n}\n",
        ),
    };
    let body = BODY.replace("%KEY%", key);
    format!("{head}{body}{tail}")
}

fn folder() -> PathBuf {
    let shared = about::data();
    let shared = shared.parent().map(PathBuf::from).unwrap_or_default();
    shared.join("gnome-shell/extensions").join(NAME)
}

/// The key in the copy that is installed.
fn key() -> Option<String> {
    let text = std::fs::read_to_string(folder().join("extension.js")).ok()?;
    let key = text.split_once("const KEY = '")?.1.split_once('\'')?.0;
    Some(key.into())
}

/// The names in a list as `gsettings` prints it.
fn names(list: &str) -> Vec<String> {
    let parts = list.split('\'');
    parts.skip(1).step_by(2).map(String::from).collect()
}

/// What GTK calls the keys of a shortcut like `Control+Alt+Space`.
fn accelerator(keys: &str) -> Option<String> {
    let mut out = String::new();
    for part in keys.split('+') {
        let name = match part {
            "Control" | "Ctrl" | "CommandOrControl" | "CmdOrCtrl" => "<Control>",
            "Alt" | "Option" => "<Alt>",
            "Shift" => "<Shift>",
            "Super" | "Command" | "Cmd" => "<Super>",
            "ArrowUp" => "Up",
            "ArrowDown" => "Down",
            "ArrowLeft" => "Left",
            "ArrowRight" => "Right",
            "Enter" => "Return",
            "Backquote" => "grave",
            "Minus" => "minus",
            "Equal" => "equal",
            "Comma" => "comma",
            "Period" => "period",
            "Slash" => "slash",
            "Backslash" => "backslash",
            "Semicolon" => "semicolon",
            "Quote" => "apostrophe",
            "BracketLeft" => "bracketleft",
            "BracketRight" => "bracketright",
            "Space" => "space",
            "Backspace" => "BackSpace",
            "PageUp" => "Page_Up",
            "PageDown" => "Page_Down",
            k => match k.strip_prefix("Key").or(k.strip_prefix("Digit")) {
                Some(one) if one.len() == 1 => {
                    out += &one.to_lowercase();
                    continue;
                }
                Some(_) => return None,
                None => k,
            },
        };
        out += name;
    }
    Some(out)
}

pub struct Shell {
    conn: Connection,
    version: u32,
}

/// The shortcuts as GNOME and as Joki calls them, and who wants to know.
type Keys = (Vec<(String, String)>, fn(&str));

fn keys() -> MutexGuard<'static, Option<Keys>> {
    static KNOWN: Mutex<Option<Keys>> = Mutex::new(None);
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hears about every key that was pressed.
fn listen(conn: &Connection) -> zbus::Result<()> {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(PATH)?
        .interface(FACE)?
        .member("Pressed")?
        .build();
    let heard = MessageIterator::for_match_rule(rule, conn, Some(16))?;
    std::thread::spawn(move || {
        for m in heard.flatten() {
            let Ok(name) = m.body().deserialize::<String>() else {
                continue;
            };
            if name == "Escape" {
                super::ESCAPED.store(true, Ordering::Relaxed);
                continue;
            }
            let known = keys().as_ref().and_then(|(all, pressed)| {
                let own = all.iter().find(|(a, _)| *a == name)?;
                Some((own.1.clone(), *pressed))
            });
            if let Some((name, pressed)) = known {
                pressed(&name);
            }
        }
    });
    Ok(())
}

impl Shell {
    pub fn new() -> Option<Self> {
        let conn = Builder::session().ok()?;
        let conn = conn.method_timeout(Duration::from_secs(3)).build().ok()?;
        let body = (SHELL, "ShellVersion");
        let ask = conn.call_method(
            Some(SHELL),
            "/org/gnome/Shell",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &body,
        );
        let said = ask.ok()?.body().deserialize::<zbus::zvariant::OwnedValue>();
        let version = String::try_from(said.ok()?).ok()?;
        let version = version.split('.').next()?.parse().ok()?;
        listen(&conn).ok()?;
        Some(Self { conn, version })
    }

    fn call<B>(&self, what: &str, body: &B) -> Result<zbus::Message, String>
    where
        B: Serialize + DynamicType,
    {
        self.conn
            .call_method(Some(SHELL), PATH, Some(FACE), what, body)
            .map_err(|e| e.to_string())
    }
}

/// It was there before the user logged in, so it is loaded unless the user has switched it off.
fn kept_key() -> Option<&'static str> {
    static KEY: OnceLock<String> = OnceLock::new();
    if KEY.get().is_none() {
        let _ = KEY.set(key()?);
    }
    KEY.get().map(String::as_str)
}

impl Host for Shell {
    fn look(&self) -> Option<Look> {
        let said = self.call("Look", &(kept_key()?,)).ok()?;
        type All = (i64, (i32, i32), Vec<Told>);
        let (front, (x, y), all) = said.body().deserialize::<All>().ok()?;
        let rect = |(x, y, w, h): Four| Rect::new(x.into(), y.into(), w.into(), h.into());
        let win = |t: Told| Win {
            id: t.0,
            pid: t.1,
            class: (t.2, t.3),
            title: t.4,
            regular: t.5,
            over: Some(t.6).filter(|o| *o != 0),
            body: rect(t.7),
            outer: rect(t.8),
            in_x: Some(t.9).filter(|x| *x != 0),
        };
        Some(Look {
            front: Some(front).filter(|f| *f != 0),
            mouse: Some(Point::new(x.into(), y.into())),
            windows: all.into_iter().map(win).collect(),
        })
    }

    fn show(&self, id: i64) {
        if let Some(key) = kept_key() {
            let _ = self.call("Show", &(key, id));
        }
    }

    fn picture(&self, id: i64, part: Rect) -> Option<Photo> {
        let [x, y, w, h] = part.spot().map(|v| v.round() as i32);
        let said = self.call("Picture", &(kept_key()?, id, (x, y, w, h)));
        let said = said.ok()?;
        let png: Vec<u8> = said.body().deserialize().ok()?;
        film::unpack(&png)
    }

    fn keys(&self, all: &[String], pressed: fn(&str)) -> Result<bool, String> {
        let Some(key) = kept_key().filter(|_| super::is_here()) else {
            return Ok(false);
        };
        let named = all
            .iter()
            .filter_map(|k| Some((accelerator(k)?, k.clone())));
        let named: Vec<(String, String)> = named.collect();
        let wanted: Vec<String> = named.iter().map(|(a, _)| a.clone()).collect();
        *keys() = Some((named, pressed));
        self.call("Keys", &(key, wanted)).map(|_| true)
    }

    fn escape(&self, watched: bool) {
        if let Some(key) = kept_key() {
            let _ = self.call("Escape", &(key, watched));
        }
    }

    fn let_through(&self, window: u32, through: bool) {
        if let Some(key) = kept_key() {
            let _ = self.call("Through", &(key, window, through));
        }
    }

    fn show_mouse(&self, shown: bool) {
        if let Some(key) = kept_key() {
            let _ = self.call("Mouse", &(key, shown));
        }
    }

    fn install(&self) -> Result<(), String> {
        let fail = |e: std::io::Error| e.to_string();
        let own = key().unwrap_or_else(super::new_key);
        let about = serde_json::json!({
            "uuid": NAME,
            "name": "Joki",
            "description": t(
                "Bikin Joki bisa lihat jendela app lain di Wayland.",
                "Lets Joki see the windows of other apps on Wayland.",
            ),
            "url": "https://joki.kejaa.id",
            "shell-version": (42..=60).map(|v| v.to_string()).collect::<Vec<_>>(),
            "version": 1,
        });
        let folder = folder();
        std::fs::create_dir_all(&folder).map_err(fail)?;
        let files = [
            ("metadata.json", about.to_string()),
            ("extension.js", whole(self.version, &own)),
        ];
        for (name, text) in files {
            let path = folder.join(name);
            if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
                continue;
            }
            // Written beside it first, so it is never half there.
            let new = folder.join(format!("{name}.new"));
            let _ = std::fs::remove_file(&new);
            let mut f = about::private_file(&new).map_err(fail)?;
            f.write_all(text.as_bytes()).map_err(fail)?;
            std::fs::rename(&new, &path).map_err(fail)?;
        }
        let run = |args: &[&str]| {
            let out = apps::outside("gsettings").args(args).output();
            let out = out.map_err(|e| format!("gsettings: {e}"))?;
            match out.status.success() {
                true => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
                false => Err(String::from_utf8_lossy(&out.stderr).into_owned()),
            }
        };
        let mut on = names(&run(&["get", SHELL_SETTINGS, "enabled-extensions"])?);
        if !on.iter().any(|n| n == NAME) {
            on.push(NAME.into());
            let list: Vec<String> = on.iter().map(|n| format!("'{n}'")).collect();
            let list = format!("[{}]", list.join(", "));
            run(&["set", SHELL_SETTINGS, "enabled-extensions", &list])?;
        }
        Ok(())
    }

    fn has_pictures(&self) -> bool {
        true
    }
}

const SHELL_SETTINGS: &str = "org.gnome.shell";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_have_other_names_there() {
        let is = |keys: &str, there: &str| assert_eq!(accelerator(keys).as_deref(), Some(there));
        is("Control+Alt+Space", "<Control><Alt>space");
        is("Super+Shift+KeyJ", "<Super><Shift>j");
        is("Alt+Digit1", "<Alt>1");
        is("F9", "F9");
    }

    #[test]
    fn a_list_of_extensions_is_read() {
        assert_eq!(names("['a@b', 'c@d']\n"), ["a@b", "c@d"]);
        assert!(names("@as []\n").is_empty());
    }

    #[test]
    fn both_kinds_of_extension_have_everything() {
        for (version, way) in [(43, "function init()"), (46, "export default class")] {
            let all = whole(version, "secret");
            assert!(all.contains(way) && all.contains("const KEY = 'secret'"));
            assert!(!all.contains('%'));
        }
    }
}
