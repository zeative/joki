//! Riwayat tugas, disimpan di laptop saja.

use joki_core::Run;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

const MAX_RUNS: usize = 200;
static LOCK: Mutex<()> = Mutex::new(());

/// Tulis lewat file sementara supaya isi lama nggak rusak kalau app mati di tengah jalan.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let go = || {
        std::fs::create_dir_all(path.parent().unwrap_or(path))?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(tmp, path)
    };
    go().map_err(|e: std::io::Error| format!("Gagal nyimpen: {e}"))
}

fn path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("history.json"))
}

/// Yang terbaru di depan.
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
