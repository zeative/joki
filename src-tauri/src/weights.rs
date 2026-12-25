//! The files of the speech models that run on this computer: which ones the user can choose, getting them,
//! and throwing them away. Nothing is fetched unless the user asks for it. The Mac needs none, because it has
//! its own recogniser.

use crate::{log, settings};
use joki_core::hearing::{self, model, models_for, Model, Pace};
use joki_core::{t, tr, Part, Settings};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager};

static APP: OnceLock<AppHandle> = OnceLock::new();
/// The model that is on its way, and how much of it is here.
static COMING: Mutex<Option<&'static Model>> = Mutex::new(None);
static HAVE: AtomicU64 = AtomicU64::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static PROBLEM: Mutex<String> = Mutex::new(String::new());

/// One model that hears the user's language.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Offer {
    id: &'static str,
    name: &'static str,
    bytes: u64,
    /// How many of 100 words it gets right.
    right: u8,
    pace: Pace,
    ready: bool,
}

/// What the window shows about them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Standing {
    /// The smallest first. Empty: none of them hears this language.
    offers: Vec<Offer>,
    /// The one that listens. Empty: none has been downloaded yet.
    used: &'static str,
    /// The one that is on its way, and how many bytes have arrived.
    coming: Option<(&'static str, u64)>,
    problem: String,
}

pub fn settle_in(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

/// Not in the folder that follows a user from one PC to the next.
fn place(model: &Model) -> Option<PathBuf> {
    let dir = APP.get()?.path().app_local_data_dir().ok()?;
    Some(dir.join("models").join(model.file))
}

/// The file, once all of it is here and it is proven to be the right one.
pub fn path(model: &Model) -> Option<PathBuf> {
    let path = place(model)?;
    let whole = std::fs::metadata(&path).is_ok_and(|m| m.len() == model.bytes);
    whole.then_some(path)
}

/// The language that Joki listens for, as a locale.
fn locale(s: &Settings) -> String {
    joki_core::built_in_locale(&s.locale, settings::spoken(), &hearing::locales())
}

/// The model that listens in that language: the one the user has chosen, or else the best one that is here.
pub fn pick(locale: &str) -> Option<&'static Model> {
    let s = settings::load(APP.get()?);
    let chosen = s.ear.options.get("system").map(|o| o.model.clone());
    let here = |m: &&'static Model| m.right(locale).is_some() && path(m).is_some();
    let chosen = chosen.and_then(|id| model(&id)).filter(here);
    chosen.or_else(|| {
        models_for(locale)
            .filter(here)
            .max_by_key(|m| (m.right(locale), std::cmp::Reverse(m.bytes)))
    })
}

/// `None` where the system has its own recogniser.
pub fn standing(app: &AppHandle) -> Option<Standing> {
    if joki_core::system().hears() {
        return None;
    }
    let locale = locale(&settings::load(app));
    let offers = models_for(&locale).map(|m| Offer {
        id: m.id,
        name: m.name,
        bytes: m.bytes,
        right: m.right(&locale).unwrap_or_default(),
        pace: m.pace,
        ready: path(m).is_some(),
    });
    Some(Standing {
        offers: offers.collect(),
        used: pick(&locale).map_or("", |m| m.id),
        coming: lock(&COMING).map(|m| (m.id, HAVE.load(Ordering::Relaxed))),
        problem: lock(&PROBLEM).clone(),
    })
}

/// Joki should listen offline, and cannot yet.
pub fn lacking(app: &AppHandle) -> bool {
    let chosen = settings::load(app).ear.provider == "system";
    chosen && standing(app).is_some_and(|s| s.used.is_empty())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn tell(app: &AppHandle) {
    let _ = app.emit("hearing", standing(app));
}

/// When Joki opens. Somebody who listens through a provider without a key gets the way that needs none.
pub fn choose(app: &AppHandle) {
    let mut s = settings::load(app);
    let stuck = s
        .current(Part::Ear)
        .is_ok_and(|e| e.needs_key && settings::key(&e).is_none());
    if joki_core::system().hears() || !stuck || models_for(&locale(&s)).next().is_none() {
        return;
    }
    s.ear.provider = "system".into();
    match settings::save(app, &s) {
        Ok(()) => log::write("no API key to listen with, so Joki listens offline"),
        Err(e) => log::write(&e),
    }
    let _ = app.emit("settings", &s);
    let _ = app.emit("logins", ());
}

/// Fetches the model that the user has picked. Goes on where it stopped the last time.
#[tauri::command]
pub async fn fetch_hearing(app: AppHandle, id: String) -> Result<(), String> {
    let model = model(&id).ok_or("no such model")?;
    // What went wrong is a part of the standing.
    if fetch(&app, model).await.is_ok() && path(model).is_some() {
        use_hearing(app, id)?;
    }
    Ok(())
}

/// Listens with that one from now on.
#[tauri::command]
pub fn use_hearing(app: AppHandle, id: String) -> Result<(), String> {
    let mut s = settings::load(&app);
    s.ear.provider = "system".into();
    s.ear.options.entry("system".into()).or_default().model = id;
    settings::save(&app, &s)?;
    let _ = app.emit("settings", &s);
    let _ = app.emit("logins", ());
    tell(&app);
    Ok(())
}

pub async fn fetch(app: &AppHandle, model: &'static Model) -> Result<(), String> {
    {
        let mut coming = lock(&COMING);
        if coming.is_some() || path(model).is_some() {
            return Ok(());
        }
        *coming = Some(model);
    }
    STOP.store(false, Ordering::SeqCst);
    lock(&PROBLEM).clear();
    HAVE.store(0, Ordering::Relaxed);
    tell(app);
    let begun = std::time::Instant::now();
    let mut got = Err(String::new());
    // A connection that drops is picked up again.
    for wait in [0, 2, 5, 15] {
        tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        got = bring(app, model).await;
        if got.is_ok() || STOP.load(Ordering::SeqCst) {
            break;
        }
    }
    *lock(&COMING) = None;
    match &got {
        Ok(()) => log::write(&format!(
            "{} is here after {} s",
            model.name,
            begun.elapsed().as_secs()
        )),
        Err(e) if !STOP.load(Ordering::SeqCst) => {
            log::write(&format!("{}: {e}", model.name));
            lock(&PROBLEM).clone_from(e);
        }
        Err(_) => {}
    }
    tell(app);
    // Being stopped by the user is not a problem.
    match STOP.load(Ordering::SeqCst) {
        true => Ok(()),
        false => got,
    }
}

/// After the language has changed, another model may be needed.
pub fn changed(app: &AppHandle) {
    tell(app);
}

async fn bring(app: &AppHandle, model: &'static Model) -> Result<(), String> {
    use std::io::Write;
    let fail = |e: reqwest::Error| tr!("Gagal download: {e}", "The download failed: {e}");
    let disk = |e: std::io::Error| tr!("Gagal nyimpen: {e}", "Could not save it: {e}");
    let to = place(model).ok_or("no place for it")?;
    let part = to.with_extension("part");
    std::fs::create_dir_all(to.parent().ok_or("no place for it")?).map_err(disk)?;
    let mut have = std::fs::metadata(&part).map_or(0, |m| m.len());
    if have > model.bytes {
        let _ = std::fs::remove_file(&part);
        have = 0;
    }
    if have < model.bytes {
        // Unlike the connection to the providers, this one follows where it is sent: the files lie on
        // other servers. There is no key that could go along.
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(15))
            .read_timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(fail)?;
        let ask = http
            .get(model.url())
            .header("range", format!("bytes={have}-"));
        let mut res = ask.send().await.map_err(fail)?;
        res = res.error_for_status().map_err(fail)?;
        // A server that does not know how to continue begins again.
        let go_on = res.status().as_u16() == 206;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(go_on)
            .write(true)
            .truncate(!go_on)
            .open(&part)
            .map_err(disk)?;
        if !go_on {
            have = 0;
        }
        let mut told = std::time::Instant::now();
        while let Some(piece) = res.chunk().await.map_err(fail)? {
            file.write_all(&piece).map_err(disk)?;
            have += piece.len() as u64;
            HAVE.store(have, Ordering::Relaxed);
            if STOP.load(Ordering::SeqCst) {
                return Err("stopped".into());
            }
            if told.elapsed().as_millis() > 250 {
                told = std::time::Instant::now();
                tell(app);
            }
        }
        file.sync_all().map_err(disk)?;
    }
    if have != model.bytes {
        return Err(t(
            "Download-nya keputus di tengah jalan.",
            "The download stopped halfway.",
        )
        .into());
    }
    let checked = part.clone();
    let sum = tauri::async_runtime::spawn_blocking(move || sum(&checked));
    let sum = sum.await.map_err(|e| e.to_string())?.map_err(disk)?;
    if sum != model.sum {
        let _ = std::fs::remove_file(&part);
        return Err(t(
            "File-nya rusak di jalan. Coba download lagi.",
            "The file arrived damaged. Download it again.",
        )
        .into());
    }
    std::fs::rename(&part, &to).map_err(disk)
}

/// SHA-256 of a file.
fn sum(path: &std::path::Path) -> std::io::Result<String> {
    #[cfg(not(target_os = "macos"))]
    {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
        Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }
    #[cfg(target_os = "macos")]
    {
        let _ = path;
        Err(std::io::Error::other("the Mac fetches no models"))
    }
}

/// What has arrived so far is kept, so it can go on later.
#[tauri::command]
pub fn stop_fetching() {
    STOP.store(true, Ordering::SeqCst);
}

/// Deletes that model from this computer.
#[tauri::command(async)]
pub fn drop_hearing(app: AppHandle, id: String) -> Result<(), String> {
    let model = model(&id).ok_or("no such model")?;
    #[cfg(not(target_os = "macos"))]
    crate::os::hearing::release(model);
    let whole = place(model).ok_or("no place for it")?;
    for path in [whole.with_extension("part"), whole] {
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
    }
    tell(&app);
    Ok(())
}
