//! Versi baru diambil dari GitHub Releases dan dicek tanda tangannya oleh plugin updater.
//! Dipasang sendiri waktu Joki lagi nganggur, lalu keadaannya dibalikin seperti sebelumnya.

use crate::{app, log, settings};
use joki_core::{t, tr};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);
const EVERY: Duration = Duration::from_secs(3 * 60);
const LOOK: Duration = Duration::from_secs(5);

pub fn available() -> Option<String> {
    AVAILABLE.lock().unwrap().clone()
}

async fn check(app: &AppHandle) -> Result<Option<Update>, String> {
    let fail = |e: tauri_plugin_updater::Error| tr!("Gagal update: {e}", "Update failed: {e}");
    app.updater().map_err(fail)?.check().await.map_err(fail)
}

pub fn watch(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        // Sudah diunduh, tinggal dipasang.
        let mut ready: Option<(Update, Vec<u8>)> = None;
        let mut failed: Option<String> = None;
        loop {
            // Gagal ngecek biasanya cuma karena offline, jadi dicoba lagi nanti.
            if let Ok(Some(u)) = check(&app).await {
                let known = ready.as_ref().is_some_and(|(r, _)| r.version == u.version);
                if available().as_ref() != Some(&u.version) {
                    *AVAILABLE.lock().unwrap() = Some(u.version.clone());
                    let _ = app.emit("update", &u.version);
                }
                let broken = failed.as_ref() == Some(&u.version);
                if !known && !broken && settings::load(&app).auto_update {
                    ready = match u.download(|_, _| {}, || {}).await {
                        Ok(bytes) => Some((u, bytes)),
                        Err(e) => {
                            log::write(&format!("unduh update: {e}"));
                            None
                        }
                    };
                }
            }
            for _ in 0..EVERY.as_secs() / LOOK.as_secs() {
                tokio::time::sleep(LOOK).await;
                let calm = ready.is_some() && app::is_idle(&app);
                if !calm || !settings::load(&app).auto_update {
                    continue;
                }
                let Some((u, bytes)) = ready.take() else {
                    break;
                };
                if let Err(e) = swap(&app, &u, bytes).await {
                    log::write(&e);
                    // Jangan diulang terus. Tombol Update masih bisa dipencet.
                    failed = Some(u.version.clone());
                }
            }
        }
    });
}

/// Ganti app-nya di tempat, lalu buka lagi. Nggak balik kalau berhasil.
async fn swap(app: &AppHandle, u: &Update, bytes: Vec<u8>) -> Result<(), String> {
    log::write(&format!("pasang versi {}", u.version));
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

/// Dipencet user, jadi nggak nunggu nganggur.
pub async fn install(app: AppHandle) -> Result<(), String> {
    let Some(u) = check(&app).await? else {
        return Err(t("Udah versi paling baru.", "Already up to date.").into());
    };
    let bytes = u.download(|_, _| {}, || {}).await;
    let bytes = bytes.map_err(|e| tr!("Gagal update: {e}", "Update failed: {e}"))?;
    swap(&app, &u, bytes).await
}
