//! Code that runs for a long time, for example renders and builds. Joki does not sit and wait: long
//! ones run on their own in the background, and the result follows as soon as it is done.

use joki_core::Cancel;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

type Answer = Result<String, String>;

struct Job {
    what: String,
    begun: Instant,
    answer: Receiver<Answer>,
    stop: Cancel,
}

static JOBS: Mutex<Vec<Job>> = Mutex::new(vec![]);

fn jobs() -> std::sync::MutexGuard<'static, Vec<Job>> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

pub enum Now {
    Finished(Answer),
    /// Still running in the background.
    Later,
}

/// Runs it, and waits at most `most`. `enough` may shorten the wait.
pub fn start(
    what: &str,
    most: Duration,
    cancel: &Cancel,
    enough: impl Fn(Duration) -> bool,
    work: impl FnOnce(&Cancel) -> Answer + Send + 'static,
) -> Now {
    let (tx, answer) = channel();
    let stop = cancel.child();
    let theirs = stop.clone();
    std::thread::spawn(move || drop(tx.send(work(&theirs))));
    let begun = Instant::now();
    loop {
        match answer.recv_timeout(Duration::from_millis(100)) {
            Ok(a) => return Now::Finished(a),
            Err(RecvTimeoutError::Disconnected) => {
                return Now::Finished(Err("it stopped without an answer".into()))
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if begun.elapsed() > most || enough(begun.elapsed()) {
            jobs().push(Job {
                what: what.into(),
                begun,
                answer,
                stop,
            });
            return Now::Later;
        }
    }
}

/// Those that finished since the last time it was asked: what, how many seconds, and the result.
pub fn finished() -> Vec<(String, u64, Answer)> {
    let mut out = vec![];
    jobs().retain(|j| match j.answer.try_recv() {
        Ok(a) => {
            out.push((j.what.clone(), j.begun.elapsed().as_secs(), a));
            false
        }
        Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        // The task was stopped by the user, so nobody is waiting for its result.
        Err(_) => !j.stop.is_cancelled(),
    });
    out
}

/// Those still running, with their age.
pub fn running() -> Vec<(String, u64)> {
    let all = jobs();
    let each = all.iter().filter(|j| !j.stop.is_cancelled());
    each.map(|j| (j.what.clone(), j.begun.elapsed().as_secs()))
        .collect()
}

/// Something just finished, so there is no need to wait any longer.
pub fn any_ready() -> bool {
    // The receiver cannot be peeked at, so the result is taken out and put back.
    let mut all = jobs();
    let mut ready = false;
    for j in all.iter_mut() {
        if let Ok(a) = j.answer.try_recv() {
            let (tx, rx) = channel();
            let _ = tx.send(a);
            j.answer = rx;
            ready = true;
        }
    }
    ready
}

/// The tasks are done or discarded, so the rest are killed.
pub fn stop_all() {
    for j in jobs().drain(..) {
        j.stop.cancel();
    }
}
