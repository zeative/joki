//! Pengaturan di disk, API key di Keychain.

use crate::log;
use joki_core::{Engine, Settings, Wire, PROVIDERS};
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

pub fn load(app: &AppHandle) -> Settings {
    path(app)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(app: &AppHandle, s: &Settings) -> Result<(), String> {
    s.validate()?;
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

fn store(keys: &Keys) -> Result<(), String> {
    let json = serde_json::to_vec(keys).map_err(|e| e.to_string())?;
    set_generic_password(SERVICE, VAULT, &json).map_err(|e| format!("Keychain nolak: {e}"))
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
