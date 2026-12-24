//! Watches the user's mouse and Esc, and records the last app used. A mouse moved by the user makes
//! Joki wait. Pressing Esc twice stops the task.

use crate::os::{apps, input};
use joki_core::Cancel;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static OWN_EVENT_AT: AtomicU64 = AtomicU64::new(0);
/// Greater than zero while the user is expected to use the mouse (speaking, answering a
/// confirmation).
static PAUSED: AtomicU32 = AtomicU32::new(0);
/// The last active app other than Joki.
pub static LAST_TARGET: AtomicI32 = AtomicI32::new(0);

/// The last time the user moved the mouse themselves.
static USER_AT: AtomicU64 = AtomicU64::new(0);
const USER_REST_MS: u64 = 450;

const OWN_EVENT_GRACE_MS: u64 = 250;
const MOVE_THRESHOLD: f64 = 30.0;

fn now_ms() -> u64 {
    START.elapsed().as_millis() as u64 + OWN_EVENT_GRACE_MS + 1
}

/// Called every time Joki sends an event, so it is not mistaken for a user movement.
pub fn mark_own_event() {
    OWN_EVENT_AT.store(now_ms(), Ordering::SeqCst);
}

/// The last event counts as the user's after all. Only for tests, which play the user.
pub fn not_mine() {
    OWN_EVENT_AT.store(0, Ordering::SeqCst);
}

/// A short pause so the remainder of the user's hand movement is not immediately counted as a
/// takeover.
pub fn grace() {
    OWN_EVENT_AT.store(now_ms() + 750, Ordering::SeqCst);
}

/// The user is holding the mouse. Joki must not compete for it.
pub fn user_is_moving() -> bool {
    now_ms().saturating_sub(USER_AT.load(Ordering::SeqCst)) < USER_REST_MS
}

pub fn mark_user() {
    USER_AT.store(now_ms(), Ordering::SeqCst);
}

/// The user is expected to be using their own mouse.
pub fn mouse_is_theirs() -> bool {
    PAUSED.load(Ordering::SeqCst) > 0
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

/// `task`: the task currently running.
pub fn watch(task: fn() -> Option<Cancel>) {
    std::thread::spawn(move || {
        let own_pid = std::process::id() as i32;
        let mut anchor = input::mouse_position();
        let mut anchor_at = Instant::now();
        let mut esc_down = false;
        let mut last_esc: Option<Instant> = None;
        let mut idle_ticks = 0u32;
        loop {
            let task = task();
            let own =
                now_ms().saturating_sub(OWN_EVENT_AT.load(Ordering::SeqCst)) < OWN_EVENT_GRACE_MS;
            let down = input::escape_is_down();
            if down && !esc_down && !own {
                if last_esc.is_some_and(|t| t.elapsed() < Duration::from_millis(600)) {
                    if let Some(t) = &task {
                        t.cancel();
                    }
                }
                last_esc = Some(Instant::now());
            }
            esc_down = down;

            let pos = input::mouse_position();
            if task.is_some() {
                let far = pos.far_from(anchor) > MOVE_THRESHOLD;
                if far && !own && !mouse_is_theirs() {
                    mark_user();
                }
                if far || own || anchor_at.elapsed() > Duration::from_millis(400) {
                    (anchor, anchor_at) = (pos, Instant::now());
                }
            } else {
                (anchor, anchor_at) = (pos, Instant::now());
                idle_ticks += 1;
                if idle_ticks.is_multiple_of(7) {
                    if let Some(f) = apps::frontmost().filter(|f| f.pid != own_pid) {
                        LAST_TARGET.store(f.pid, Ordering::SeqCst);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    });
}
