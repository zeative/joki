//! Hands a file to any app in two ways that are the same for all apps: the system's own Open and Save
//! windows, or dropping the file onto the app, exactly as if dragged from the file manager.

use super::*;
use crate::os::{dialog, drag, Carried};
use std::sync::mpsc::channel;

fn expand(p: &str) -> PathBuf {
    let p = p.trim().trim_matches(['"', '\'']);
    let p = p.strip_prefix("file://").unwrap_or(p);
    let home = about::home();
    match p.strip_prefix("~/").or(p.strip_prefix("~\\")) {
        Some(rest) => home.join(rest),
        None if p == "~" => home,
        None if !Path::new(p).is_absolute() => home.join(p),
        None => p.into(),
    }
}

/// Similar names in the same folder, for slightly misspelled names.
fn missing(p: &Path) -> String {
    let near = p.parent().and_then(|d| std::fs::read_dir(d).ok());
    let names: Vec<String> = near
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
        .filter(|n| !n.starts_with('.'))
        .take(12)
        .collect();
    match names.is_empty() {
        true => format!("there is no file {}", p.display()),
        false => format!(
            "there is no file {}. In that folder: {}",
            p.display(),
            names.join(", ")
        ),
    }
}

impl Machine {
    pub(super) fn give_files(
        &self,
        paths: &[String],
        at: Option<Point>,
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        let paths: Vec<PathBuf> = paths.iter().map(|p| expand(p)).collect();
        let first = paths.first().ok_or("no file was given")?;
        self.still_front()?;
        // The window often appears only a moment after the button is pressed.
        let wait = if at.is_some() { 0 } else { 900 };
        let panel = until(wait, cancel, || dialog::find(self.front()));
        if let Some(p) = panel.as_ref().filter(|p| p.save) {
            return p.save(self, first, cancel);
        }
        if let Some(gone) = paths.iter().find(|p| !p.exists()) {
            return Err(missing(gone));
        }
        if let Some(p) = panel {
            return p.open(self, &paths, cancel);
        }
        let at = at
            .or_else(|| self.at(500.0, 500.0))
            .ok_or("no active window")?;
        self.drop_these(&paths, at, cancel)
    }

    fn drop_these(
        &self,
        paths: &[PathBuf],
        to: Point,
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        self.yield_mouse(cancel);
        let area = screen::display_at(to).spot;
        let from = Point {
            x: (to.x - 90.0).max(area.x + 30.0),
            y: (to.y - 60.0).max(area.y + 50.0),
        };
        let (tx, rx) = channel();
        let list: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into()).collect();
        drag::carry(list, from, tx);
        match rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Carried::Ready) => {}
            _ => return Err("the files could not be picked up".into()),
        }
        mouse(Stroke::Move, from, false, 0);
        pause(40, cancel);
        mouse(Stroke::Down, from, false, 1);
        let began = rx.recv_timeout(Duration::from_millis(1500));
        if !matches!(began, Ok(Carried::Lifted)) {
            mouse(Stroke::Up, from, false, 1);
            drag::put_down();
            return Err("the drag did not start".into());
        }
        // It proceeds in steps, so the app has time to show where the file will land.
        for i in 1..=14 {
            let t = f64::from(i) / 14.0;
            let p = Point {
                x: from.x + (to.x - from.x) * t,
                y: from.y + (to.y - from.y) * t,
            };
            mouse(Stroke::Drag, p, false, 1);
            std::thread::sleep(Duration::from_millis(12));
        }
        for i in 0..12 {
            let p = Point::new(to.x + f64::from(i % 3) - 1.0, to.y);
            mouse(Stroke::Drag, p, false, 1);
            std::thread::sleep(Duration::from_millis(30));
        }
        mouse(Stroke::Up, to, false, 1);
        let end = rx.recv_timeout(Duration::from_secs(5));
        drag::put_down();
        self.show(Show::Click { x: to.x, y: to.y });
        match end {
            Ok(Carried::Dropped(0)) => {
                Err("the app did not take the files at that spot. Drop them \
                 on its media, upload or timeline area, or use its import button"
                    .into())
            }
            Ok(Carried::Dropped(_)) => {
                pause(400, cancel);
                Ok(Effect::sure(format!("the app took {} files", paths.len())))
            }
            _ => Ok(Effect::unsure("the files were dropped, check on screen")),
        }
    }
}
