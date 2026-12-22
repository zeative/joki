//! Ngawasin mouse dan Esc user, plus nyatet app terakhir yang dipakai.

use crate::desktop::{frontmost, mouse_position};
use joki_core::Cancel;
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID};
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static OWN_EVENT_AT: AtomicU64 = AtomicU64::new(0);
/// Lebih dari nol selama user memang diharapkan pakai mouse (ngomong, jawab konfirmasi).
static PAUSED: AtomicU32 = AtomicU32::new(0);
/// App terakhir yang aktif selain Joki.
pub static LAST_TARGET: AtomicI32 = AtomicI32::new(0);

const ESC: u16 = 53;
const OWN_EVENT_GRACE_MS: u64 = 250;
const MOVE_THRESHOLD: f64 = 40.0;

fn now_ms() -> u64 {
    START.elapsed().as_millis() as u64 + OWN_EVENT_GRACE_MS + 1
}

/// Dipanggil tiap kali Joki mengirim event, supaya nggak dikira gerakan user.
pub fn mark_own_event() {
    OWN_EVENT_AT.store(now_ms(), Ordering::SeqCst);
}

/// Jeda singkat supaya sisa gerakan tangan user nggak langsung dianggap takeover.
pub fn grace() {
    OWN_EVENT_AT.store(now_ms() + 750, Ordering::SeqCst);
}

pub struct MousePause;

pub fn allow_mouse() -> MousePause {
    PAUSED.fetch_add(1, Ordering::SeqCst);
    MousePause
}

impl Drop for MousePause {
    fn drop(&mut self) {
        grace();
        PAUSED.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn watch(running: &'static Mutex<Option<Cancel>>) {
    std::thread::spawn(move || {
        let own_pid = std::process::id() as i32;
        let mut anchor = mouse_position();
        let mut anchor_at = Instant::now();
        let mut esc_down = false;
        let mut last_esc: Option<Instant> = None;
        loop {
            let cancel = running.lock().unwrap().clone();
            let Some(cancel) = cancel else {
                if let Some((pid, ..)) = frontmost() {
                    if pid != own_pid {
                        LAST_TARGET.store(pid, Ordering::SeqCst);
                    }
                }
                anchor = mouse_position();
                (esc_down, last_esc) = (false, None);
                std::thread::sleep(Duration::from_millis(200));
                continue;
            };
            let own =
                now_ms().saturating_sub(OWN_EVENT_AT.load(Ordering::SeqCst)) < OWN_EVENT_GRACE_MS;
            let pos = mouse_position();
            let mouse_ok = PAUSED.load(Ordering::SeqCst) > 0;
            if own || mouse_ok || anchor_at.elapsed() > Duration::from_millis(500) {
                (anchor, anchor_at) = (pos, Instant::now());
            } else if (pos.x - anchor.x).hypot(pos.y - anchor.y) > MOVE_THRESHOLD {
                cancel.cancel();
            }
            let down = CGEventSource::key_state(CGEventSourceStateID::HIDSystemState, ESC);
            if down && !esc_down && !own {
                if last_esc.is_some_and(|t| t.elapsed() < Duration::from_millis(600)) {
                    cancel.cancel();
                }
                last_esc = Some(Instant::now());
            }
            esc_down = down;
            std::thread::sleep(Duration::from_millis(30));
        }
    });
}
