//! Pengaturan di disk, API key di Keychain.

use joki_core::{Engine, Settings};
use tauri::{AppHandle, Manager};

const SERVICE: &str = "id.zeative.joki";
/// errSecItemNotFound
const NOT_FOUND: i32 = -25300;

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
    crate::store::write(
        &p,
        &serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?,
    )
}

pub fn key(e: &Engine) -> Option<String> {
    security_framework::passwords::get_generic_password(SERVICE, &e.key_id())
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
}

pub fn set_key(e: &Engine, key: Option<&str>) -> Result<(), String> {
    use security_framework::passwords::{delete_generic_password, set_generic_password};
    let r = match key {
        Some(k) => set_generic_password(SERVICE, &e.key_id(), k.as_bytes()),
        None => delete_generic_password(SERVICE, &e.key_id()),
    };
    match r {
        Err(e) if e.code() != NOT_FOUND => Err(format!("Keychain nolak: {e}")),
        _ => Ok(()),
    }
}
