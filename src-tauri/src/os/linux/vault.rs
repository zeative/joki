//! Secrets in the Secret Service, which is GNOME Keyring, KWallet or KeePassXC. Without one they go
//! into a file that only the user may open, and the user is told so.

use crate::os::about;
use joki_core::t;
use secret_service::blocking::{Collection, SecretService};
use secret_service::EncryptionType;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

const SERVICE: &str = "id.zeative.joki";
static IN_FILE: AtomicBool = AtomicBool::new(false);

/// An updated app is the same app here, so it can read its own secrets.
pub const HAND_OVER: bool = false;

/// Where the user finds it.
pub fn place() -> &'static str {
    match IN_FILE.load(Ordering::Relaxed) {
        true => t(
            "file yang cuma bisa dibuka kamu",
            "a file that only you can open",
        ),
        false => "Secret Service",
    }
}

fn keys(name: &str) -> HashMap<&str, &str> {
    HashMap::from([("service", SERVICE), ("account", name)])
}

type Problem = secret_service::Error;

/// Runs that on the user's own collection, after asking to unlock it if needed.
fn within<T>(work: impl FnOnce(&Collection) -> Result<T, Problem>) -> Result<T, Problem> {
    let service = SecretService::connect(EncryptionType::Dh)?;
    let own = service.get_default_collection()?;
    if own.is_locked()? {
        own.unlock()?;
    }
    work(&own)
}

fn file(name: &str) -> PathBuf {
    about::data().join(format!("{name}.secret"))
}

/// It can take a long time if the system is asking for a password.
pub fn read(name: &str) -> Option<Vec<u8>> {
    let kept = within(|c| match c.search_items(keys(name))?.first() {
        Some(item) => item.get_secret().map(Some),
        None => Ok(None),
    });
    if let Err(e) = &kept {
        crate::log::write(&format!("no Secret Service: {e}"));
    }
    IN_FILE.store(kept.is_err(), Ordering::Relaxed);
    kept.ok()
        .flatten()
        .or_else(|| std::fs::read(file(name)).ok())
}

pub fn write(name: &str, secret: &[u8]) -> Result<(), String> {
    let kept = within(|c| {
        let label = format!("Joki ({name})");
        c.create_item(&label, keys(name), secret, true, "text/plain")
            .map(drop)
    });
    IN_FILE.store(kept.is_err(), Ordering::Relaxed);
    let old = file(name);
    let _ = std::fs::remove_file(&old);
    if kept.is_ok() {
        return Ok(());
    }
    let write = || {
        std::fs::create_dir_all(about::data())?;
        about::make_private(&about::data(), true);
        about::private_file(&old)?.write_all(secret)
    };
    write().map_err(|e| e.to_string())
}

pub fn delete(name: &str) {
    let _ = within(|c| {
        for item in c.search_items(keys(name))? {
            item.delete()?;
        }
        Ok(())
    });
    let _ = std::fs::remove_file(file(name));
}
