//! Kode yang jalannya lama, misalnya render dan build. Joki nggak nungguin sambil bengong: yang
//! lama jalan sendiri di belakang, dan hasilnya nyusul begitu selesai.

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
    /// Masih jalan di belakang.
    Later,
}

/// Kerjakan, dan tunggu paling lama `most`. `enough` boleh mempersingkat nunggunya.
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

/// Yang sudah selesai sejak terakhir ditanya: apa, berapa detik, dan hasilnya.
pub fn finished() -> Vec<(String, u64, Answer)> {
    let mut out = vec![];
    jobs().retain(|j| match j.answer.try_recv() {
        Ok(a) => {
            out.push((j.what.clone(), j.begun.elapsed().as_secs(), a));
            false
        }
        Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        // Tugasnya sudah dihentikan user, jadi hasilnya nggak ditunggu siapa-siapa.
        Err(_) => !j.stop.is_cancelled(),
    });
    out
}

/// Yang masih jalan, dengan umurnya.
pub fn running() -> Vec<(String, u64)> {
    let all = jobs();
    let each = all.iter().filter(|j| !j.stop.is_cancelled());
    each.map(|j| (j.what.clone(), j.begun.elapsed().as_secs()))
        .collect()
}

/// Ada yang barusan selesai, jadi nggak usah nunggu lebih lama.
pub fn any_ready() -> bool {
    // Penerimanya nggak bisa diintip, jadi hasilnya diambil lalu ditaruh balik.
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

/// Tugasnya selesai atau dibuang, jadi sisanya dimatikan.
pub fn stop_all() {
    for j in jobs().drain(..) {
        j.stop.cancel();
    }
}
