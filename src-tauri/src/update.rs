//! Versi baru diambil dari GitHub Releases dan dicek tanda tangannya oleh plugin updater.

use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);
const EVERY: Duration = Duration::from_secs(20 * 60);

pub fn available() -> Option<String> {
    AVAILABLE.lock().unwrap().clone()
}

pub fn watch(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        loop {
            // Gagal ngecek biasanya cuma karena offline, jadi dicoba lagi nanti.
            if let Ok(updater) = app.updater() {
                if let Ok(Some(u)) = updater.check().await {
                    *AVAILABLE.lock().unwrap() = Some(u.version.clone());
                    let _ = app.emit("update", u.version);
                }
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

pub async fn install(app: AppHandle) -> Result<(), String> {
    let fail = |e: tauri_plugin_updater::Error| format!("Gagal update: {e}");
    let update = app.updater().map_err(fail)?.check().await.map_err(fail)?;
    let Some(update) = update else {
        return Err("Udah versi paling baru.".into());
    };
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(fail)?;
    app.restart()
}
