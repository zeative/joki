//! The task history, stored only on the Mac.

use joki_core::lessons::{Lesson, Shelf};
use joki_core::recall::Past;
use joki_core::{plain, tr, Book, Recipe, Run, Unfinished};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

const MAX_RUNS: usize = 200;
static LOCK: Mutex<()> = Mutex::new(());

/// Writes through a temporary file so the old contents are not corrupted if the app dies midway.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let go = || {
        std::fs::create_dir_all(path.parent().unwrap_or(path))?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(tmp, path)
    };
    go().map_err(|e: std::io::Error| tr!("Gagal nyimpen: {e}", "Could not save: {e}"))
}

fn path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("history.json"))
}

/// The newest first.
pub fn runs(app: &AppHandle) -> Vec<Run> {
    path(app)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn edit(app: &AppHandle, change: impl FnOnce(&mut Vec<Run>)) -> Result<(), String> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = runs(app);
    change(&mut all);
    all.truncate(MAX_RUNS);
    let json = serde_json::to_vec(&all).map_err(|e| e.to_string())?;
    write(&path(app)?, &json)
}

/// Tasks that once succeeded, to be repeated without asking the model.
pub struct Recipes<'a>(pub &'a AppHandle);

const MAX_RECIPES: usize = 150;

fn recipes_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(path(app)?.with_file_name("recipes.json"))
}

fn recipes(app: &AppHandle) -> Vec<Recipe> {
    recipes_path(app)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn edit_recipes(app: &AppHandle, change: impl FnOnce(&mut Vec<Recipe>)) {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = recipes(app);
    change(&mut all);
    all.truncate(MAX_RECIPES);
    let done = serde_json::to_vec(&all)
        .map_err(|e| e.to_string())
        .and_then(|j| write(&recipes_path(app)?, &j));
    if let Err(e) = done {
        crate::log::write(&e);
    }
}

impl Book for Recipes<'_> {
    fn find(&self, goal: &str) -> Option<Recipe> {
        let goal = plain(goal);
        let found = recipes(self.0).into_iter().find(|r| r.goal == goal)?;
        crate::log::write("this task succeeded before, replayed without asking the model");
        Some(found)
    }

    fn save(&self, r: Recipe) {
        if crate::settings::load(self.0).keep_history {
            edit_recipes(self.0, |all| {
                all.retain(|o| o.goal != r.goal);
                all.insert(0, r);
            });
        }
    }

    fn learned(&self, place: &str, goal: &str) -> Vec<Lesson> {
        if !crate::settings::load(self.0).learn {
            return vec![];
        }
        let all = lessons(self.0);
        all.pick(place, goal).into_iter().cloned().collect()
    }

    fn about(&self, goal: &str) -> Vec<String> {
        let all = lessons(self.0);
        all.about(goal)
            .into_iter()
            .map(|l| l.text.clone())
            .collect()
    }

    fn teach(&self, place: &str, lesson: &str) {
        let new = Lesson {
            id: now(),
            place: place.into(),
            text: lesson.trim().chars().take(400).collect(),
            taught: true,
            ..Lesson::default()
        };
        edit_lessons(self.0, |all| all.add(new, 0));
    }

    fn failed(&self, goal: &str) {
        let goal = plain(goal);
        crate::log::write("the recipe went off, the model continues from there");
        edit_recipes(self.0, |all| {
            for r in all.iter_mut().filter(|r| r.goal == goal) {
                r.losses += 1;
            }
            all.retain(|r| r.losses < 2);
        });
    }
}

/// This task can be repeated directly, so the model does not need to think first.
pub fn knows(app: &AppHandle, goal: &str) -> bool {
    let goal = plain(goal);
    recipes(app).iter().any(|r| r.goal == goal)
}

/// The task memory while Joki runs, newest first. Loaded from the file only once.
static PASTS: Mutex<Option<Vec<Past>>> = Mutex::new(None);

fn pasts_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(path(app)?.with_file_name("memory.json"))
}

fn with_pasts<T>(app: &AppHandle, go: impl FnOnce(&mut Vec<Past>) -> T) -> T {
    let mut all = PASTS.lock().unwrap_or_else(|e| e.into_inner());
    let list = all.get_or_insert_with(|| {
        let read = pasts_path(app).ok().and_then(|p| std::fs::read(p).ok());
        read.and_then(|b| serde_json::from_slice(&b).ok())
            // The first time: filled from the existing history, so it remembers immediately.
            .unwrap_or_else(|| runs(app).iter().map(Past::from_run).collect())
    });
    go(list)
}

/// What needs to be remembered for this command.
pub fn recall(app: &AppHandle, goal: &str) -> Vec<String> {
    with_pasts(app, |all| joki_core::recall::recall(all, goal, now()))
}

/// Adds, changes, or deletes memory. If history is turned off, it is only remembered until the app
/// is closed.
pub fn edit_pasts(app: &AppHandle, change: impl FnOnce(&mut Vec<Past>)) {
    let json = with_pasts(app, |all| {
        change(all);
        all.truncate(joki_core::recall::KEEP);
        serde_json::to_vec(all)
    });
    let Ok(path) = pasts_path(app) else { return };
    match json {
        Ok(j) if crate::settings::load(app).keep_history => {
            if let Err(e) = write(&path, &j) {
                crate::log::write(&e);
            }
        }
        _ => drop(std::fs::remove_file(path)),
    }
}

fn lessons_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(path(app)?.with_file_name("lessons.json"))
}

/// What Joki has learned from previous tasks.
pub fn lessons(app: &AppHandle) -> Shelf {
    lessons_path(app)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn edit_lessons<T>(app: &AppHandle, change: impl FnOnce(&mut Shelf) -> T) -> T {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = lessons(app);
    let out = change(&mut all);
    let done = serde_json::to_vec(&all)
        .map_err(|e| e.to_string())
        .and_then(|j| write(&lessons_path(app)?, &j));
    if let Err(e) = done {
        crate::log::write(&e);
    }
    let _ = app.emit("lessons", &all);
    out
}

pub fn now() -> u64 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    t.map_or(0, |d| d.as_millis() as u64)
}

fn unfinished_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(path(app)?.with_file_name("unfinished.json"))
}

/// The last unfinished task, also from before the app was closed.
pub fn unfinished(app: &AppHandle) -> Option<Unfinished> {
    let bytes = std::fs::read(unfinished_path(app).ok()?).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn keep_unfinished(app: &AppHandle, task: Option<&Unfinished>) {
    let keep = task.filter(|_| crate::settings::load(app).keep_history);
    let Ok(path) = unfinished_path(app) else {
        return;
    };
    match keep.and_then(|t| serde_json::to_vec(t).ok()) {
        Some(json) => {
            let _ = write(&path, &json);
        }
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}
