//! Settings on disk, API keys in the Keychain.

use crate::log;
use joki_core::tr;
use joki_core::{Engine, Settings, PROVIDERS};
use objc2_foundation::{NSLocale, NSTimeZone};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use std::collections::BTreeMap;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

const SERVICE: &str = "id.zeative.joki";
/// All keys are in a single item. macOS may ask for a password per item each time the app is
/// updated, so the fewer items, the better.
const VAULT: &str = "api-keys";

/// server address -> key
type Keys = BTreeMap<String, String>;
/// Read from the Keychain only once each time the app is opened.
static KEYS: Mutex<Option<Keys>> = Mutex::new(None);

fn path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

/// The languages used on this Mac, with the main one first.
fn spoken() -> Vec<String> {
    objc2::rc::autoreleasepool(|_| {
        let mut all: Vec<String> = NSLocale::preferredLanguages()
            .iter()
            .map(|l| l.to_string())
            .collect();
        all.push(NSLocale::currentLocale().localeIdentifier().to_string());
        // Many people have an English Mac but speak Indonesian.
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
        log::write(&format!("listening language: {}", s.locale));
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

/// The old version stored each key in its own item. They are merged once, and then the old ones are
/// deleted.
fn gather() -> Keys {
    let s = Settings::default();
    let mut keys = Keys::new();
    for p in PROVIDERS.iter().filter(|p| !p.wire.keyless()) {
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

/// A handoff for the next version. macOS treats an updated app as a different app, so the new
/// version has to ask for a password to read items created by the old version. With this handoff,
/// the new version creates its own item. The file exists for only a few seconds, and only the user
/// can read it.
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

/// Cancels the handoff if the update fails.
pub fn take_back(app: &AppHandle) {
    if let Ok(p) = handoff(app) {
        let _ = std::fs::remove_file(p);
    }
}

/// Called once when the app is opened, before anything reads the keys.
pub fn receive(app: &AppHandle) {
    let Ok(path) = handoff(app) else { return };
    let Ok(bytes) = std::fs::read(&path) else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    let Ok(keys) = serde_json::from_slice::<Keys>(&bytes) else {
        return;
    };
    // The old item is deleted first, so that the new one belongs to this version.
    let _ = delete_generic_password(SERVICE, VAULT);
    match store(&keys) {
        Ok(()) => log::write("stashed API key received"),
        Err(e) => log::write(&e),
    }
    *KEYS.lock().unwrap_or_else(|e| e.into_inner()) = Some(keys);
}

fn store(keys: &Keys) -> Result<(), String> {
    let json = serde_json::to_vec(keys).map_err(|e| e.to_string())?;
    set_generic_password(SERVICE, VAULT, &json)
        .map_err(|e| tr!("Keychain nolak: {e}", "Keychain refused: {e}"))
}

/// It can take a long time if macOS is asking for a password. Do not call it from the main thread.
fn with_keys<T>(f: impl FnOnce(&mut Keys) -> T) -> T {
    let mut cached = KEYS.lock().unwrap_or_else(|e| e.into_inner());
    let keys = cached.get_or_insert_with(|| {
        let begun = std::time::Instant::now();
        let vault = read(VAULT).and_then(|b| serde_json::from_slice(&b).ok());
        let keys = vault.unwrap_or_else(gather);
        log::write(&format!(
            "{} API keys read in {} ms",
            keys.len(),
            begun.elapsed().as_millis()
        ));
        keys
    });
    f(keys)
}

pub fn key(e: &Engine) -> Option<String> {
    if e.wire.keyless() {
        return None;
    }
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
