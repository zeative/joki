//! Catatan pemakaian AI di laptop ini: cuma angka, nggak pernah ada omongan atau isi layar.

use joki_core::cost::{report, List, Record, Report, Used};
use joki_core::{Engine, Part};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

static APP: OnceLock<AppHandle> = OnceLock::new();
static LIST: Mutex<Option<List>> = Mutex::new(None);
static TASK: Mutex<Option<u64>> = Mutex::new(None);
static FILE: Mutex<()> = Mutex::new(());

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> u64 {
    let t = SystemTime::now().duration_since(UNIX_EPOCH);
    t.map_or(0, |d| d.as_millis() as u64)
}

fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

/// Bulan ke berapa sejak tahun 0. Satu file per bulan, jadi yang lama nggak ikut dibaca terus.
fn month(at: u64) -> i64 {
    // Rumus tanggal dari jumlah hari, tanpa perlu pustaka kalender.
    let z = at as i64 / 86_400_000 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let m = (5 * doy + 2) / 153;
    let m = if m < 10 { m + 3 } else { m - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    y * 12 + m - 1
}

fn file(app: &AppHandle, month: i64) -> Result<PathBuf, String> {
    let name = format!(
        "usage-{}-{:02}.jsonl",
        month.div_euclid(12),
        month.rem_euclid(12) + 1
    );
    Ok(folder(app)?.join(name))
}

/// Muat harga yang tersimpan, dan perbarui dari daftar publik kalau sudah lama. Yang diminta cuma
/// daftarnya, tanpa mengirim apa pun soal user.
pub fn start(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let Ok(path) = folder(app).map(|f| f.join("prices.json")) else {
        return;
    };
    let old = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<List>(&b).ok());
    *lock(&LIST) = old;
    let age = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok());
    if age.is_some_and(|a| a < Duration::from_secs(2 * 86_400)) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let Some(new) = crate::net::public_prices().await else {
            return;
        };
        let list = List::parse(&new);
        // Daftar yang tiba-tiba kosong berarti formatnya berubah. Yang lama tetap dipakai.
        if list.0.len() < 20 {
            return;
        }
        if let Ok(b) = serde_json::to_vec(&list) {
            let _ = crate::store::write(&path, &b);
        }
        *lock(&LIST) = Some(list);
    });
}

/// Tugas yang lagi jalan, supaya biayanya bisa dihitung per tugas.
pub fn task(id: Option<u64>) {
    *lock(&TASK) = id;
}

/// Catat satu permintaan.
pub fn note(part: Part, engine: &Engine, used: Used, took: Duration, failed: bool) {
    if engine.id == "system" {
        return;
    }
    let Some(app) = APP.get() else { return };
    let list = lock(&LIST).clone().unwrap_or_default();
    let mut r = Record::new(now(), part, engine.id, &engine.model, used, &list);
    r.took = took.as_millis() as u64;
    r.failed = failed;
    r.task = *lock(&TASK);
    let app = app.clone();
    std::thread::spawn(move || {
        let _guard = lock(&FILE);
        let write = || -> Result<(), String> {
            let path = file(&app, month(r.at))?;
            std::fs::create_dir_all(folder(&app)?).map_err(|e| e.to_string())?;
            let mut line = serde_json::to_vec(&r).map_err(|e| e.to_string())?;
            line.push(b'\n');
            let f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path);
            f.and_then(|mut f| f.write_all(&line))
                .map_err(|e| e.to_string())
        };
        if let Err(e) = write() {
            crate::log::write(&format!("catatan pemakaian: {e}"));
        }
        let _ = app.emit("usage", ());
    });
}

fn records(app: &AppHandle, days: i64) -> Vec<Record> {
    let to = month(now());
    let back = (days * 2).max(1) as u64 * 86_400_000;
    let from = month(now().saturating_sub(back));
    let _guard = lock(&FILE);
    let mut all = vec![];
    for m in from..=to {
        let text = file(app, m)
            .ok()
            .and_then(|p| std::fs::read_to_string(p).ok());
        for line in text.unwrap_or_default().lines() {
            // Baris yang rusak karena laptopnya mati di tengah nulis cukup dilewati.
            all.extend(serde_json::from_str::<Record>(line));
        }
    }
    all
}

/// `shift`: beda jam user dari UTC, dalam menit.
pub fn read(app: &AppHandle, days: i64, shift: i64) -> Report {
    let days = days.clamp(1, 400);
    report(&records(app, days), now(), days, shift)
}

pub fn clear(app: &AppHandle) -> Result<(), String> {
    let _guard = lock(&FILE);
    for f in std::fs::read_dir(folder(app)?)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.starts_with("usage-") && name.ends_with(".jsonl") {
            std::fs::remove_file(f.path()).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn months_are_right() {
        let name = |at: u64| {
            let m = super::month(at);
            (m.div_euclid(12), m.rem_euclid(12) + 1)
        };
        assert_eq!(name(0), (1970, 1));
        assert_eq!(name(1_798_000_000_000), (2026, 12));
        assert_eq!(name(1_709_164_800_000), (2024, 2));
        assert_eq!(name(1_709_251_200_000), (2024, 3));
    }
}
