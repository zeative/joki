//! Pengaturan di disk, API key di Keychain.

use crate::log;
use joki_core::tr;
use joki_core::{Engine, Settings, Wire, PROVIDERS};
use objc2_foundation::{NSLocale, NSTimeZone};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use std::collections::BTreeMap;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

const SERVICE: &str = "id.zeative.joki";
/// Semua key ada di satu item. macOS bisa minta password per item tiap app-nya di-update,
/// jadi makin sedikit makin baik.
const VAULT: &str = "api-keys";

/// alamat server -> key
type Keys = BTreeMap<String, String>;
/// Dibaca dari Keychain sekali saja per app dibuka.
static KEYS: Mutex<Option<Keys>> = Mutex::new(None);

fn path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

/// Bahasa yang dipakai di Mac ini, yang utama di depan.
fn spoken() -> Vec<String> {
    objc2::rc::autoreleasepool(|_| {
        let mut all: Vec<String> = NSLocale::preferredLanguages()
            .iter()
            .map(|l| l.to_string())
            .collect();
        all.push(NSLocale::currentLocale().localeIdentifier().to_string());
        // Banyak yang Mac-nya bahasa Inggris tapi ngomongnya Indonesia.
        let zone = NSTimeZone::localTimeZone().name().to_string();
        let here = [
            "Asia/Jakarta",
            "Asia/Pontianak",
            "Asia/Makassar",
            "Asia/Jayapura",
        ];
        if here.contains(&zone.as_str()) {
            all.push("id".into());
        }
        all
    })
}

pub fn load(app: &AppHandle) -> Settings {
    let mut s: Settings = path(app)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if s.repair(&spoken()) {
        log::write(&format!("bahasa yang didengerin: {}", s.locale));
        let _ = save(app, &s);
    }
    joki_core::speak(&s.language);
    s
}

pub fn save(app: &AppHandle, s: &Settings) -> Result<(), String> {
    s.validate()?;
    joki_core::speak(&s.language);
    let p = path(app)?;
    let json = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
    crate::store::write(&p, &json)
}

fn read(account: &str) -> Option<Vec<u8>> {
    get_generic_password(SERVICE, account).ok()
}

/// Versi lama nyimpen tiap key di item sendiri. Digabung sekali, lalu yang lama dihapus.
fn gather() -> Keys {
    let s = Settings::default();
    let mut keys = Keys::new();
    for p in PROVIDERS.iter().filter(|p| p.wire != Wire::System) {
        let Ok(e) = s.engine(p.part, p.id) else {
            continue;
        };
        let id = e.key_id();
        if keys.contains_key(&id) {
            continue;
        }
        if let Some(k) = read(&id).and_then(|b| String::from_utf8(b).ok()) {
            keys.insert(id, k);
        }
    }
    if !keys.is_empty() && store(&keys).is_ok() {
        for id in keys.keys() {
            let _ = delete_generic_password(SERVICE, id);
        }
    }
    keys
}

/// Titipan buat versi berikutnya. macOS nganggap app yang di-update sebagai app lain, jadi
/// versi baru harus minta password buat baca item buatan versi lama. Dengan titipan ini,
/// versi baru bikin item-nya sendiri. File-nya cuma ada beberapa detik, dan cuma bisa dibaca user.
fn handoff(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("titipan"))
}

pub fn hand_over(app: &AppHandle) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let path = handoff(app)?;
    let json = with_keys(|k| serde_json::to_vec(k)).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&path);
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path);
    file.and_then(|mut f| f.write_all(&json))
        .map_err(|e| e.to_string())
}

/// Batalkan titipan kalau update-nya gagal.
pub fn take_back(app: &AppHandle) {
    if let Ok(p) = handoff(app) {
        let _ = std::fs::remove_file(p);
    }
}

/// Dipanggil sekali waktu app dibuka, sebelum ada yang baca key.
pub fn receive(app: &AppHandle) {
    let Ok(path) = handoff(app) else { return };
    let Ok(bytes) = std::fs::read(&path) else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    let Ok(keys) = serde_json::from_slice::<Keys>(&bytes) else {
        return;
    };
    // Item lama dihapus dulu, supaya yang baru jadi milik versi ini.
    let _ = delete_generic_password(SERVICE, VAULT);
    match store(&keys) {
        Ok(()) => log::write("titipan API key diterima"),
        Err(e) => log::write(&e),
    }
    *KEYS.lock().unwrap_or_else(|e| e.into_inner()) = Some(keys);
}

fn store(keys: &Keys) -> Result<(), String> {
    let json = serde_json::to_vec(keys).map_err(|e| e.to_string())?;
    set_generic_password(SERVICE, VAULT, &json)
        .map_err(|e| tr!("Keychain nolak: {e}", "Keychain refused: {e}"))
}

/// Bisa lama kalau macOS lagi nanya password. Jangan dipanggil dari main thread.
fn with_keys<T>(f: impl FnOnce(&mut Keys) -> T) -> T {
    let mut cached = KEYS.lock().unwrap_or_else(|e| e.into_inner());
    let keys = cached.get_or_insert_with(|| {
        let begun = std::time::Instant::now();
        let vault = read(VAULT).and_then(|b| serde_json::from_slice(&b).ok());
        let keys = vault.unwrap_or_else(gather);
        log::write(&format!(
            "{} API key dibaca dalam {} ms",
            keys.len(),
            begun.elapsed().as_millis()
        ));
        keys
    });
    f(keys)
}

pub fn key(e: &Engine) -> Option<String> {
    with_keys(|k| k.get(&e.key_id()).cloned())
}

pub fn set_key(e: &Engine, key: Option<&str>) -> Result<(), String> {
    with_keys(|keys| {
        let mut new = keys.clone();
        match key {
            Some(k) => new.insert(e.key_id(), k.into()),
            None => new.remove(&e.key_id()),
        };
        store(&new)?;
        *keys = new;
        Ok(())
    })
}
