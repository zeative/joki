//! The Open and Save windows. Every toolkit brings its own, also when the portal of the desktop opens
//! it for an app in a sandbox. What they share: a field that takes a whole path, and one main button.

use super::bus::{bus, ACCESSIBLE, SELECTION, TABLE};
use super::roles::{role, state};
use super::tree::{El, Root};
use super::{input, seat};
use crate::desktop::{pause, press, until, Machine, Show};
use crate::os::{Mods, Point, Selection, Stroke, Unit};
use joki_core::{Cancel, Effect};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The Open or Save window that is currently open.
pub struct Panel {
    root: El,
    /// It asks where to save, and not what to open.
    pub save: bool,
}

/// Only for windows that do not say what they are: the word on their main button or in their title.
const SAVE: &[&str] = &[
    "save",
    "simpan",
    "speicher",
    "enregistrer",
    "guardar",
    "salva",
    "opslaan",
    "spara",
    "gem",
    "lagre",
    "tallenna",
    "zapisz",
    "uložit",
    "mentés",
    "kaydet",
    "αποθήκευση",
    "сохран",
    "зберег",
    "запази",
    "保存",
    "儲存",
    "저장",
    "บันทึก",
    "lưu",
    "حفظ",
    "שמור",
    "সংরক্ষণ",
    "सहेज",
];

/// The window of that app that asks for a file, if there is one.
pub fn find(pid: i32) -> Option<Panel> {
    let front = Root::hurried(pid, 0.3).window()?;
    let root = recognise(front.clone()).or_else(|| {
        let others = seat::frames(pid).into_iter();
        let others = others.filter_map(|f| Root::hurried(pid, 0.3).element(Some(f)));
        others.filter(|w| *w != front).find_map(recognise)
    })?;
    let save = is_save(&root);
    Some(Panel { root, save })
}

fn recognise(window: El) -> Option<El> {
    let (kind, _) = window.kind()?;
    match kind {
        role::FILE_CHOOSER => return Some(window),
        role::DIALOG | role::FRAME | role::WINDOW => {}
        _ => return None,
    }
    // Its files are in a list, beside another one with the places to look.
    let lists = window.gather(300, |kind, _| {
        matches!(
            kind,
            role::TREE | role::TABLE | role::TREE_TABLE | role::LIST | role::LIST_BOX
        )
    });
    let real = lists
        .iter()
        .filter(|l| l.frame().is_some_and(|f| f.w > 60.0 && f.h > 60.0));
    let main = main_button(&window).is_some();
    // Dialogs ask, ordinary windows only do that when the portal opens them.
    let asks = kind == role::DIALOG || window.is_portal();
    (asks && main && real.count() >= 2).then_some(window)
}

/// The field with the name or the path. A field with a hint is the one where a path can be typed, and
/// that is only open sometimes.
fn field(root: &El) -> Option<El> {
    let all = root.gather(300, |kind, now| {
        let field = matches!(kind, role::TEXT | role::ENTRY | role::COMBO_BOX);
        field && now & state::EDITABLE != 0 && now & state::MULTI_LINE == 0
    });
    all.into_iter()
        .find(|e| e.frame().is_some_and(|f| f.w > 40.0))
}

fn is_save(root: &El) -> bool {
    let said = |s: &str| {
        let s = s.to_lowercase();
        SAVE.iter().any(|w| s.contains(w))
    };
    if root.is_qt() {
        return main_button(root).is_some_and(|b| said(&b.title())) || said(&root.title());
    }
    field(root).is_some_and(|f| f.hint().is_empty())
}

/// The button that Enter presses, or else the last one with a word on it.
fn main_button(root: &El) -> Option<El> {
    let all = root.gather(400, |kind, now| {
        kind == role::PUSH_BUTTON && now & state::HAS_POPUP == 0
    });
    let named: Vec<El> = all.into_iter().filter(|b| !b.title().is_empty()).collect();
    let first = |b: &&El| b.kind().is_some_and(|k| k.1 & state::IS_DEFAULT != 0);
    if let Some(b) = named.iter().find(first) {
        return Some(b.clone());
    }
    // The others are pictures.
    let word = |b: &&El| {
        let inside = b.children();
        let is = |e: &El| e.kind().is_some_and(|k| k.0 == role::LABEL);
        inside.iter().any(is)
    };
    named.iter().rev().find(word).cloned()
}

impl Panel {
    /// The field where a whole path can be written, opened if it is not there.
    fn field(&self, cancel: &Cancel) -> Result<El, String> {
        if let Some(f) = field(&self.root) {
            return Ok(f);
        }
        press("cmd+l")?;
        let there = until(1500, cancel, || field(&self.root));
        there.ok_or("the field for the path did not open".into())
    }

    fn fill(&self, field: &El, text: &str, cancel: &Cancel) -> Result<(), String> {
        field.take_focus();
        for round in 0..3 {
            let reads = || (field.value() == text).then_some(());
            if round == 0 {
                field.set_text(text);
            } else {
                let all = field.value().encode_utf16().count() as isize;
                field.select(Selection { from: 0, len: all });
                input::write(text);
            }
            if until(700, cancel, reads).is_some() {
                return Ok(());
            }
        }
        let now = field.value();
        press("escape")?;
        Err(format!("the path field shows {now:?} instead"))
    }

    /// Chooses these files and confirms.
    pub fn open(&self, m: &Machine, paths: &[PathBuf], cancel: &Cancel) -> Result<Effect, String> {
        let first = paths.first().ok_or("no file was given")?;
        let mut lost: Vec<String> = vec![];
        let name = |p: &Path| p.to_string_lossy().into_owned();
        if paths.len() == 1 || self.root.is_qt() {
            let field = self.field(cancel)?;
            let text = match paths.len() {
                1 => name(first),
                _ => {
                    let each = paths.iter().map(|p| format!("\"{}\"", name(p)));
                    each.collect::<Vec<_>>().join(" ")
                }
            };
            self.fill(&field, &text, cancel)?;
            pause(120, cancel);
        } else {
            // The field takes one path only, so the folder is opened and the files are picked in it.
            let folder = first.parent().ok_or("give the full path")?;
            let (near, far): (Vec<_>, Vec<_>) =
                paths.iter().partition(|p| p.parent() == Some(folder));
            lost.extend(far.iter().map(|p| name(p)));
            let field = self.field(cancel)?;
            self.fill(&field, &format!("{}/", name(folder)), cancel)?;
            pause(150, cancel);
            field.take_focus();
            press("return")?;
            let near: Vec<String> = near
                .iter()
                .filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned()))
                .collect();
            lost.extend(self.pick(m, &near, cancel)?);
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

    /// Selects these names in the list of files. Returns those that are not there.
    fn pick(&self, m: &Machine, names: &[String], cancel: &Cancel) -> Result<Vec<String>, String> {
        // The folder needs a moment to be read.
        let table = || {
            let table = self.root.gather(300, |kind, _| kind == role::TABLE);
            let table = table
                .into_iter()
                .find(|t| t.frame().is_some_and(|f| f.w > 150.0))?;
            let rows = rows(&table);
            let all = names.iter().all(|n| rows.contains(n));
            all.then_some((table, rows))
        };
        if let Some((table, rows)) = until(1500, cancel, table) {
            table.call(SELECTION, "ClearSelection");
            let mut lost = vec![];
            for name in names {
                let row = rows.iter().position(|r| r == name);
                let row = row.and_then(|r| i32::try_from(r).ok());
                let done = row.is_some_and(|r| {
                    let _: Option<bool> = table.read(TABLE, "AddRowSelection", &r);
                    table.read::<bool, _>(TABLE, "IsRowSelected", &r) == Some(true)
                });
                if !done {
                    lost.push(name.clone());
                }
            }
            return Ok(lost);
        }
        // A list that only has the rows that can be seen, so those are clicked.
        let mut lost = vec![];
        let mut first = true;
        for name in names {
            let seen = || {
                let all = self.root.gather(1500, |kind, _| {
                    matches!(kind, role::TABLE_CELL | role::LIST_ITEM | role::TREE_ITEM)
                });
                all.into_iter().find(|e| e.title() == *name)
            };
            let mut found = until(1200, cancel, seen);
            for down in [6, 6, 6, 6, 6, 6, -60, 6] {
                if found.is_some() || cancel.is_cancelled() {
                    break;
                }
                if let Some(middle) = self.root.frame().map(|f| f.centre()) {
                    input::glide(middle);
                    input::wheel(Unit::Line, down, 0);
                    pause(200, cancel);
                }
                found = seen();
            }
            let Some(cell) = found else {
                lost.push(name.clone());
                continue;
            };
            let at = m.point_at(&cell, cancel)?;
            click(at, if first { Mods::NONE } else { Mods::CMD });
            first = false;
            pause(60, cancel);
        }
        Ok(lost)
    }

    /// Saves under this full path and confirms.
    pub fn save(&self, m: &Machine, path: &Path, cancel: &Cancel) -> Result<Effect, String> {
        path.file_name()
            .ok_or("give the full path with a file name")?;
        let folder = path.parent().ok_or("give the full path with a folder")?;
        if !folder.is_dir() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        let field = self.field(cancel)?;
        self.fill(&field, &path.to_string_lossy(), cancel)?;
        pause(120, cancel);
        self.accept(m, cancel)?;
        Ok(Effect::sure(format!("saved as {}", path.display())))
    }

    /// Presses the main button, and makes sure the window actually closes.
    fn accept(&self, m: &Machine, cancel: &Cancel) -> Result<(), String> {
        let on = || main_button(&self.root).filter(|b| b.is_enabled() == Some(true));
        let Some(b) = until(1200, cancel, on) else {
            return Err(
                "the confirm button is off, so this app does not take that file here".into(),
            );
        };
        let name = b.title();
        if let Some(p) = b.frame().map(|f| f.centre()) {
            m.show(Show::Click { x: p.x, y: p.y });
        }
        let _ = b.press();
        let closed = || find(m.front()).is_none().then_some(());
        if until(1500, cancel, closed).is_some() {
            return Ok(());
        }
        // Only a folder was opened, or the press was not taken.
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

/// The first column of a table, from top to bottom, also what is out of sight.
fn rows(table: &El) -> Vec<String> {
    const MOST: i32 = 3000;
    let Some(bus) = bus() else { return vec![] };
    let count = table.property(&bus, TABLE, "NRows");
    let count = count.property::<i32>(&table.app.patience).unwrap_or(0);
    let cells: Vec<_> = (0..count.min(MOST))
        .map(|r| table.ask(&bus, TABLE, "GetAccessibleAt", &(r, 0i32)))
        .collect();
    let cells: Vec<Option<El>> = cells.iter().map(|c| table.reached(c)).collect();
    let names: Vec<_> = cells
        .iter()
        .map(|c| Some(c.as_ref()?.property(&bus, ACCESSIBLE, "Name")))
        .collect();
    let names = names.into_iter().zip(&cells);
    names
        .map(|(n, c)| match (n, c) {
            (Some(n), Some(c)) => n.text(&c.app.patience),
            _ => String::new(),
        })
        .collect()
}

/// With Ctrl held, this adds to what is already chosen.
fn click(p: Point, held: Mods) {
    for stroke in [Stroke::Move, Stroke::Down, Stroke::Up] {
        input::mouse(stroke, p, false, 1, held);
        std::thread::sleep(Duration::from_millis(8));
    }
}
