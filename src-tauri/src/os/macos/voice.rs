//! The built-in voice of the Mac, and playing sound.

use joki_core::{t, Cancel};
use objc2::rc::{autoreleasepool, Retained};
use objc2::AnyThread;
use objc2_avf_audio::AVAudioPlayer;
use objc2_foundation::NSData;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// Waits until it finishes, is cancelled, or takes too long. `true` if the process succeeded.
fn run(mut cmd: Command, most: Duration, cancel: &Cancel) -> bool {
    let begun = Instant::now();
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    loop {
        // A stuck audio device must not make Joki stuck too.
        if cancel.is_cancelled() || begun.elapsed() > most {
            let _ = child.kill();
            let _ = child.wait();
            return true;
        }
        match child.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return false,
        }
    }
}

/// The macOS temp folder is private to each user. The file is deleted after use.
fn temp_audio(kind: &str) -> std::path::PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("joki-{}-{n}.{kind}", std::process::id()))
}

/// Text to sound, in a form that `Player` plays. Empty if it was cancelled. `voice` may be empty for
/// the one the user picked in the system.
pub fn render(text: &str, voice: &str, speed: f32, cancel: &Cancel) -> Result<Vec<u8>, String> {
    let path = temp_audio("aiff");
    // The voice may not have been downloaded yet; repeat with the system's default voice.
    for voice in [Some(voice), None] {
        let mut cmd = Command::new("/usr/bin/say");
        if let Some(v) = voice.filter(|v| !v.is_empty()) {
            cmd.args(["-v", v]);
        }
        cmd.args(["-r", &format!("{:.0}", 180.0 * speed), "-o"]);
        cmd.arg(&path).arg("--").arg(text);
        if run(cmd, Duration::from_secs(20), cancel) {
            break;
        }
    }
    let audio = std::fs::read(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    Ok(audio)
}

/// (name, language) from `say -v ?`, only Indonesian and English.
pub fn voices() -> Vec<(String, String)> {
    let Ok(out) = Command::new("/usr/bin/say").args(["-v", "?"]).output() else {
        return vec![];
    };
    // Example line: `Bad News            en_US    # Hello! My name is Bad News.`
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let head = l.split('#').next()?.trim_end();
            let (name, lang) = head.rsplit_once(char::is_whitespace)?;
            (lang.starts_with("id") || lang.starts_with("en"))
                .then(|| (name.trim().to_string(), lang.replace('_', "-")))
        })
        .collect()
}

/// A sound that is playing. It stops when dropped.
pub struct Player(Retained<AVAudioPlayer>, f32);

impl Player {
    /// WAV, AIFF or MP3. `None` if it could not start.
    pub fn start(bytes: &[u8], speed: f32) -> Option<Self> {
        autoreleasepool(|_| {
            let data = NSData::with_bytes(bytes);
            let player =
                unsafe { AVAudioPlayer::initWithData_error(AVAudioPlayer::alloc(), &data) };
            let player = player.ok()?;
            unsafe {
                if (speed - 1.0).abs() > 0.01 {
                    player.setEnableRate(true);
                    player.setRate(speed.clamp(0.5, 2.0));
                }
                (player.prepareToPlay() && player.play()).then_some(Self(player, speed))
            }
        })
    }

    /// How long it takes at this speed, in seconds.
    pub fn seconds(&self) -> f64 {
        unsafe { self.0.duration() / f64::from(self.1.clamp(0.5, 2.0)) }
    }

    pub fn is_playing(&self) -> bool {
        unsafe { self.0.isPlaying() }
    }

    /// Goes to that volume, 0 to 1, within so many seconds.
    pub fn fade(&self, volume: f32, seconds: f64) {
        unsafe { self.0.setVolume_fadeDuration(volume, seconds) };
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe { self.0.stop() };
    }
}

/// Plays through another process, for short sounds and for when `Player` will not start.
pub fn aloud(bytes: &[u8], speed: f32, most: Duration, cancel: &Cancel) -> Result<(), String> {
    let path = temp_audio("audio");
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let mut cmd = Command::new("/usr/bin/afplay");
    cmd.args(["-r", &speed.to_string()]).arg(&path);
    let ok = run(cmd, most, cancel);
    let _ = std::fs::remove_file(&path);
    ok.then_some(())
        .ok_or(t("Suaranya nggak bisa diputar.", "Could not play the audio.").into())
}
