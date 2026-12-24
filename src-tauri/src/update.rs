//! The new version is fetched from GitHub Releases and its signature is checked by the updater
//! plugin. It is installed automatically while Joki is idle, and then the state is restored as it
//! was before.

use crate::os::about;
use crate::{app, log, settings};
use joki_core::{t, tr};
use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);
const EVERY: Duration = Duration::from_secs(3 * 60);
const LOOK: Duration = Duration::from_secs(5);

pub fn available() -> Option<String> {
    AVAILABLE.lock().unwrap().clone()
}

async fn check(app: &AppHandle) -> Result<Option<Update>, String> {
    let fail = |e: Error| tr!("Gagal update: {e}", "Update failed: {e}");
    let own = app.clone();
    // Windows cannot replace a program that is running. The installer closes Joki in the middle of
    // `install` and opens the new version, so everything has to be left behind before that.
    let updater = app.updater_builder().on_before_exit(move || {
        app::leave_note(&own);
        own.cleanup_before_exit();
    });
    match updater.build().map_err(fail)?.check().await {
        Ok(new) => Ok(new),
        // The newest version is not out for this system yet, because each one is released as soon as
        // its own tests have passed. It will come.
        Err(Error::TargetNotFound(_) | Error::TargetsNotFound(_)) => Ok(None),
        Err(e) => Err(fail(e)),
    }
}

/// New versions may be installed without anybody asking for it.
fn by_itself(app: &AppHandle) -> bool {
    settings::load(app).auto_update && !about::update_needs_password()
}

/// Checks right now, triggered by the user.
pub async fn look(app: &AppHandle) -> Result<Option<String>, String> {
    let new = check(app).await?.map(|u| u.version);
    AVAILABLE.lock().unwrap().clone_from(&new);
    if let Some(v) = &new {
        let _ = app.emit("update", v);
    }
    Ok(new)
}

#[derive(Clone, Default, Serialize)]
pub struct Release {
    version: String,
    date: String,
    /// What changed, in two languages.
    id: Vec<String>,
    en: Vec<String>,
}

/// The contents of the release notes: an Indonesian list, then the same list after the line
/// "English:".
fn notes(body: &str) -> (Vec<String>, Vec<String>) {
    let (id, en) = body.split_once("English:").unwrap_or((body, ""));
    let list = |s: &str| -> Vec<String> {
        let lines = s.lines().filter_map(|l| l.trim().strip_prefix("- "));
        lines.map(|l| l.trim().to_string()).collect()
    };
    (list(id), list(en))
}

/// The latest versions, newest first.
pub async fn releases() -> Result<Vec<Release>, String> {
    let fail = |e: reqwest::Error| {
        tr!(
            "GitHub nggak bisa dihubungi: {e}",
            "Can't reach GitHub: {e}"
        )
    };
    let list: serde_json::Value = reqwest::Client::builder()
        .user_agent("joki")
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(fail)?
        .get("https://api.github.com/repos/zeative/joki/releases?per_page=12")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(fail)?
        .json()
        .await
        .map_err(fail)?;
    let text = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let all = list.as_array().map(Vec::as_slice).unwrap_or_default();
    Ok(all
        .iter()
        .map(|r| {
            let (id, en) = notes(&text(r, "body"));
            Release {
                version: text(r, "tag_name").trim_start_matches('v').into(),
                date: text(r, "published_at"),
                id,
                en,
            }
        })
        .collect())
}

pub fn watch(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        // Already downloaded, only needs to be installed.
        let mut ready: Option<(Update, Vec<u8>)> = None;
        let mut failed: Option<String> = None;
        loop {
            // A failed check is usually just because of being offline, so it is retried later.
            if let Ok(Some(u)) = check(&app).await {
                let known = ready.as_ref().is_some_and(|(r, _)| r.version == u.version);
                if available().as_ref() != Some(&u.version) {
                    *AVAILABLE.lock().unwrap() = Some(u.version.clone());
                    let _ = app.emit("update", &u.version);
                }
                let broken = failed.as_ref() == Some(&u.version);
                if !known && !broken && by_itself(&app) {
                    ready = match u.download(|_, _| {}, || {}).await {
                        Ok(bytes) => Some((u, bytes)),
                        Err(e) => {
                            log::write(&format!("download update: {e}"));
                            None
                        }
                    };
                }
            }
            for _ in 0..EVERY.as_secs() / LOOK.as_secs() {
                tokio::time::sleep(LOOK).await;
                let calm = ready.is_some() && app::is_idle(&app);
                if !calm || !by_itself(&app) {
                    continue;
                }
                let Some((u, bytes)) = ready.take() else {
                    break;
                };
                if let Err(e) = swap(&app, &u, bytes).await {
                    log::write(&e);
                    // Do not repeat it over and over. The Update button can still be pressed.
                    failed = Some(u.version.clone());
                }
            }
        }
    });
}

/// Replaces the app in place, then opens it again. It does not return if it succeeds.
async fn swap(app: &AppHandle, u: &Update, bytes: Vec<u8>) -> Result<(), String> {
    log::write(&format!("installing version {}", u.version));
    let (old, new) = (app.clone(), u.clone());
    let done = app::blocking(move || {
        let _ = settings::hand_over(&old);
        new.install(bytes)
            .map_err(|e| tr!("Gagal update: {e}", "Update failed: {e}"))
    });
    if let Err(e) = done.await {
        settings::take_back(app);
        return Err(e);
    }
    app::leave_note(app);
    app.restart()
}

/// Triggered by the user, so it does not wait for idle.
pub async fn install(app: AppHandle) -> Result<(), String> {
    let Some(u) = check(&app).await? else {
        return Err(t("Udah versi paling baru.", "Already up to date.").into());
    };
    let bytes = u.download(|_, _| {}, || {}).await;
    let bytes = bytes.map_err(|e| tr!("Gagal update: {e}", "Update failed: {e}"))?;
    swap(&app, &u, bytes).await
}
