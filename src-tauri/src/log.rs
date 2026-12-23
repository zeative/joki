//! Technical log on the user's Mac, to be checked when there is a problem. The content of commands,
//! typed text and API keys are never written here.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::Instant;

static FILE: OnceLock<PathBuf> = OnceLock::new();
static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static LOCK: Mutex<()> = Mutex::new(());
const MAX_BYTES: u64 = 256 * 1024;

pub fn open(path: PathBuf) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::remove_file(&path);
    }
    let _ = FILE.set(path);
    std::panic::set_hook(Box::new(|p| write(&format!("PANIC {p}"))));
}

pub fn write(line: &str) {
    let at = START.elapsed().as_secs_f32();
    eprintln!("{at:8.2} {line}");
    let Some(path) = FILE.get() else { return };
    let _guard = LOCK.lock();
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path);
    if let Ok(mut f) = file {
        let _ = writeln!(f, "{at:8.2} {}", line.replace('\n', " "));
    }
}

pub fn tail() -> String {
    let all = FILE.get().and_then(|p| std::fs::read_to_string(p).ok());
    let all = all.unwrap_or_default();
    let lines: Vec<&str> = all.lines().collect();
    lines[lines.len().saturating_sub(250)..].join("\n")
}
