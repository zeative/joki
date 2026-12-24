//! Settings on disk, API keys in the safest place the system has.

use crate::log;
use crate::os::{about, vault};
use joki_core::{find_language, Engine, Settings, PROVIDERS};
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Manager};

/// All keys are in a single item. macOS may ask for a password per item each time the app is
/// updated, so the fewer items, the better.
const VAULT: &str = "api-keys";

/// server address -> key
type Keys = BTreeMap<String, String>;
/// Read from the vault only once each time the app is opened.
static KEYS: Mutex<Option<Keys>> = Mutex::new(None);

fn path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

/// The languages used on this computer, with the main one first.
pub fn spoken() -> &'static [String] {
    static ALL: OnceLock<Vec<String>> = OnceLock::new();
    ALL.get_or_init(ask_computer)
}

fn ask_computer() -> Vec<String> {
    let (mut all, zone) = about::languages();
    // Many people have an English system but speak Indonesian.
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
}

pub fn load(app: &AppHandle) -> Settings {
    let saved = path(app).ok().and_then(|p| std::fs::read(p).ok());
    let mut s = match &saved {
        Some(b) => serde_json::from_slice(b).unwrap_or_default(),
        None => Settings::new(spoken()),
    };
    if s.repair(spoken()) {
        log::write(&format!("listening language: {}", s.locale));
        let _ = save(app, &s);
    }
    tell(&s);
    s
}

/// Lets the texts and the words know which languages matter.
fn tell(s: &Settings) {
    joki_core::speak(&s.language);
    let heard = match s.locale.as_str() {
        "auto" => spoken(),
        l => &[l.to_string()],
    };
    let heard = heard.iter().filter_map(|l| find_language(l));
    let all = heard.map(|l| l.code.as_str()).chain([s.language.as_str()]);
    joki_core::words::use_languages(all);
}

pub fn save(app: &AppHandle, s: &Settings) -> Result<(), String> {
    s.validate()?;
    tell(s);
    let p = path(app)?;
    let json = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
    crate::store::write(&p, &json)
}

/// An old version stored each key in its own item. They are merged once, and then the old ones are
/// deleted. That version only existed on the Mac.
fn gather() -> Keys {
    if crate::os::HERE != joki_core::System::Mac {
        return Keys::new();
    }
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
        if let Some(k) = vault::read(&id).and_then(|b| String::from_utf8(b).ok()) {
            keys.insert(id, k);
        }
    }
    if !keys.is_empty() && store(&keys).is_ok() {
        for id in keys.keys() {
            vault::delete(id);
        }
    }
    keys
}

/// A handoff for the next version, where `vault::HAND_OVER` says it is needed. The file exists for
/// only a few seconds, and only the user can read it.
fn handoff(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("titipan"))
}

pub fn hand_over(app: &AppHandle) -> Result<(), String> {
    use std::io::Write;
    if !vault::HAND_OVER {
        return Ok(());
    }
    let path = handoff(app)?;
    let json = with_keys(|k| serde_json::to_vec(k)).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&path);
    let file = about::private_file(&path);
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
    vault::delete(VAULT);
    match store(&keys) {
        Ok(()) => log::write("stashed API key received"),
        Err(e) => log::write(&e),
    }
    *KEYS.lock().unwrap_or_else(|e| e.into_inner()) = Some(keys);
}

fn store(keys: &Keys) -> Result<(), String> {
    let json = serde_json::to_vec(keys).map_err(|e| e.to_string())?;
    vault::write(VAULT, &json)
}

/// It can take a long time if the system is asking for a password. Do not call it from the main thread.
fn with_keys<T>(f: impl FnOnce(&mut Keys) -> T) -> T {
    let mut cached = KEYS.lock().unwrap_or_else(|e| e.into_inner());
    let keys = cached.get_or_insert_with(|| {
        let begun = std::time::Instant::now();
        let known = vault::read(VAULT).and_then(|b| serde_json::from_slice(&b).ok());
        let keys = known.unwrap_or_else(gather);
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
