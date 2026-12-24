//! The Open and Save windows of macOS, which are the same in every app.

use super::input;
use super::tree::{El, Root};
use crate::desktop::{is_field, pause, press, seek, still, until, Machine, Show};
use crate::os::{Mods, Point, Selection, Stroke};
use joki_core::{Cancel, Effect};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The Open or Save dialog that is currently open.
pub struct Panel {
    root: El,
    pub save: bool,
}

fn named(id: &'static str) -> impl Fn(&El) -> bool {
    move |e| e.text("AXIdentifier") == id
}

/// The dialog of that app, if there is one.
pub fn find(pid: i32) -> Option<Panel> {
    let ax = Root::of(pid);
    let mut roots = vec![];
    roots.extend(ax.window());
    roots.extend(ax.main_window());
    roots.extend(ax.windows());
    let mut sheets = vec![];
    for r in &roots {
        let own = r.children().into_iter();
        sheets.extend(own.filter(|c| c.role() == "AXSheet"));
    }
    let kind = |e: &El| match e.text("AXIdentifier").as_str() {
        "open-panel" => Some(false),
        "save-panel" => Some(true),
        _ => None,
    };
    // Apps that do not give their window's name: recognised by the default macOS buttons and
    // fields.
    let looks = |e: &El| {
        let dialog = ["AXSheet", "AXWindow"].contains(&e.role().as_str());
        if !dialog || seek(e, 300, named("OKButton")).is_none() {
            return None;
        }
        if seek(e, 300, named("saveAsNameTextField")).is_some() {
            return Some(true);
        }
        let list = |e: &El| ["AXBrowser", "AXOutline", "AXTable"].contains(&e.role().as_str());
        seek(e, 300, list).map(|_| false)
    };
    let all = sheets.into_iter().chain(roots);
    let mut all: Vec<_> = all.collect();
    let found = all.iter().position(|e| kind(e).is_some());
    let found = found.or_else(|| all.iter().position(|e| looks(e).is_some()));
    let root = all.swap_remove(found?);
    let save = kind(&root).or_else(|| looks(&root)).unwrap_or(false);
    Some(Panel { root, save })
}

impl Panel {
    /// Jumps to that folder or file through "Go to Folder", which exists in every Open and Save
    /// dialog.
    fn go_to_path(&self, m: &Machine, path: &Path, cancel: &Cancel) -> Result<(), String> {
        let field = || {
            let focus = Root::of(m.front()).focus();
            let focus = focus.filter(|f| {
                let id = f.text("AXIdentifier");
                let own = ["saveAsNameTextField", "search-field"].contains(&id.as_str());
                let role = f.role();
                is_field(&role) && role != "AXSearchField" && !own
            });
            focus.or_else(|| {
                let sheet = seek(&self.root, 200, named("GoToWindow"))?;
                seek(&sheet, 60, |e| is_field(&e.role()))
            })
        };
        press("cmd+shift+g")?;
        let mut there = until(1500, cancel, field);
        if there.is_none() {
            // Another way that is also always available: the slash opens the same field.
            input::write("/");
            there = until(1500, cancel, field);
        }
        let there = there.ok_or("the Go to Folder field did not open")?;
        let text = path.to_string_lossy().into_owned();
        let reads = || there.value();
        for round in 0..3 {
            let all = reads().encode_utf16().count() as isize;
            there.select(Selection { from: 0, len: all });
            input::write(&text);
            if until(700, cancel, || (reads() == text).then_some(())).is_some() {
                break;
            }
            if round == 1 {
                there.set_text(&text);
            }
        }
        if reads() != text {
            press("escape")?;
            return Err(format!("the path field shows {:?} instead", reads()));
        }
        // The suggestion list is given a moment, because Enter picks the highlighted one.
        pause(250, cancel);
        press("return")?;
        let gone = || (there.frame().is_none() || field().is_none()).then_some(());
        if until(1500, cancel, gone).is_none() {
            press("return")?;
            until(1500, cancel, gone).ok_or("the Go to Folder field did not accept the path")?;
        }
        pause(250, cancel);
        Ok(())
    }

    /// Chooses these files and confirms.
    pub fn open(
        &self,
        m: &Machine,
        paths: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        let first = &paths[0];
        self.go_to_path(m, first, cancel)?;
        let folder = first.parent();
        let (near, far): (Vec<_>, Vec<_>) = paths[1..].iter().partition(|p| p.parent() == folder);
        let mut lost: Vec<String> = far.iter().map(|p| p.display().to_string()).collect();
        for p in near {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            let stem = p.file_stem().unwrap_or_default().to_string_lossy();
            let row = |e: &El| {
                let own = ["AXValue", "AXTitle", "AXDescription", "AXFilename"];
                own.iter().any(|a| {
                    let t = e.text(a);
                    t == name || t == stem
                })
            };
            // The list often shifts once the preview appears, so each selection is verified first.
            let mut chosen = false;
            for _ in 0..3 {
                let Some(row) = seek(&self.root, 3000, row) else {
                    break;
                };
                still(&row, cancel);
                let at = m.point_at(&row, cancel)?;
                add_to_choice(at);
                let is_in = || picked(&row).filter(|on| *on).map(|_| ());
                chosen = until(500, cancel, is_in).is_some() || picked(&row).is_none();
                if chosen {
                    break;
                }
            }
            if !chosen {
                lost.push(name.into_owned());
            }
        }
        self.accept(m, cancel)?;
        let n = paths.len() - lost.len();
        Ok(match lost.is_empty() {
            true => Effect::sure(format!("the Open window took {n} files and closed")),
            false => Effect::unsure(format!(
                "only {n} of {} went in. Do it again for: {}",
                paths.len(),
                lost.join(", ")
            )),
        })
    }

    /// Saves under this full path and confirms.
    pub fn save(&self, m: &Machine, path: &Path, cancel: &Cancel) -> Result<Effect, String> {
        let name = path
            .file_name()
            .ok_or("give the full path with a file name")?;
        let name = name.to_string_lossy().into_owned();
        let folder = path.parent().ok_or("give the full path with a folder")?;
        if !folder.is_dir() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        self.go_to_path(m, folder, cancel)?;
        let field = seek(&self.root, 400, named("saveAsNameTextField"))
            .or_else(|| seek(&self.root, 400, |e| e.role() == "AXTextField"))
            .ok_or("the name field was not found")?;
        field.take_focus();
        pause(80, cancel);
        let all = field.value().encode_utf16().count() as isize;
        field.select(Selection { from: 0, len: all });
        input::write(&name);
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let right = || {
            let v = field.value();
            (v == name || v == stem).then_some(())
        };
        if until(900, cancel, right).is_none() {
            return Err(format!(
                "the name field shows {:?} instead of {name:?}",
                field.value()
            ));
        }
        self.accept(m, cancel)?;
        Ok(Effect::sure(format!("saved as {}", path.display())))
    }

    /// Presses the main button, and makes sure the dialog actually closes.
    fn accept(&self, m: &Machine, cancel: &Cancel) -> Result<(), String> {
        let button = || {
            seek(&self.root, 400, named("OKButton"))
                .or_else(|| self.root.element("AXDefaultButton"))
        };
        let on = || {
            let b = button()?;
            b.is_enabled()?.then_some(b)
        };
        let Some(b) = until(1200, cancel, on) else {
            return Err(
                "the confirm button is off, so this app does not take that file here".into(),
            );
        };
        let name = b.label();
        if let Some(p) = b.frame().map(|f| f.centre()) {
            m.show(Show::Click { x: p.x, y: p.y });
        }
        let _ = b.press();
        let closed = || find(m.front()).is_none().then_some(());
        if until(1500, cancel, closed).is_some() {
            return Ok(());
        }
        // Some apps do not accept a press through Accessibility.
        m.still_front()?;
        press("return")?;
        match until(2500, cancel, closed) {
            Some(()) => Ok(()),
            None => Err(format!(
                "{name:?} was pressed but the window is still open. Maybe it asks something, for \
                 example to replace an old file. Look at it"
            )),
        }
    }
}

/// That row is currently selected. `None` if the app does not say.
fn picked(el: &El) -> Option<bool> {
    let mut up = Some(el.clone());
    let mut known = None;
    for _ in 0..6 {
        let Some(x) = up else { break };
        if let Some(on) = x.is_selected() {
            if on {
                return Some(true);
            }
            known = Some(false);
        }
        let parent = x.parent();
        let list = parent.as_ref().and_then(|p| {
            p.elements("AXSelectedChildren")
                .or_else(|| p.elements("AXSelectedRows"))
        });
        if let Some(list) = list {
            if list.contains(&x) {
                return Some(true);
            }
            known = Some(false);
        }
        up = parent;
    }
    known
}

/// A click with Command held, which adds to what is already chosen.
fn add_to_choice(p: Point) {
    for stroke in [Stroke::Move, Stroke::Down, Stroke::Up] {
        input::mouse(stroke, p, false, 1, Mods::CMD);
        std::thread::sleep(Duration::from_millis(8));
    }
}
