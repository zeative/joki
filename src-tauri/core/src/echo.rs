//! Remove the Mac's own sound from the microphone: music, video, and Joki's voice. What comes out
//! of the speaker is already known, so it only has to be subtracted from what is heard.

use sonora::config::EchoCanceller;
use sonora::{AudioProcessing, Config, StreamConfig};
use sonora_aec3::config::EchoCanceller3Config;
use std::collections::VecDeque;

/// A speaker that has sent nothing for this long is silent, not late.
const LATE: f64 = 0.06;
/// A clock difference this small is only jitter, and is followed slowly.
const JITTER: f64 = 0.005;
const FRAME: f64 = 0.01;
/// The threshold for the residual sound after filtering, compared with the original. Measured from
/// real Mac recordings: echo is usually far below this, and the user's speech above it.
const STRICT_USER: f32 = 0.35;
const GENTLE_USER: f32 = 0.7;
const GENTLE_MAYBE: f32 = 0.8;
/// The gap between words that still counts as speech, in 10 ms chunks.
const HOLD: u32 = 25;

/// The echo is still audible for this long after the speaker goes quiet. A Bluetooth speaker can be
/// very late.
const TAIL: u32 = 60;
/// A chunk of sound that has been cleaned.
#[derive(Default)]
pub struct Sound {
    pub samples: Vec<f32>,
    /// The loudness of the user's voice. Zero when only the Mac is playing.
    pub level: f32,
    /// How confident it is that someone is speaking into the microphone, 0 to 1. Filled in by
    /// `Hark`.
    pub voice: f32,
    /// The same, but before it is confirmed not to be the Mac's own sound.
    pub maybe: f32,
    /// The sound to be judged: the original, or the one with the echo fully removed while the
    /// speaker is playing.
    pub probe: Vec<f32>,
    /// The Mac's speaker is playing, or has just played.
    pub ringing: bool,
}

impl Sound {
    /// Sound that does not need to be cleaned.
    pub fn raw(samples: Vec<f32>) -> Self {
        let level = power(&samples).sqrt();
        Self {
            samples,
            level,
            ..Default::default()
        }
    }
}

fn power(s: &[f32]) -> f32 {
    s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32
}

/// One audio stream with the same clock for all devices, in seconds.
struct Track {
    rate: f64,
    /// The time of the first sample.
    start: f64,
    samples: VecDeque<f32>,
}

impl Track {
    fn new(rate: f64) -> Self {
        Self {
            rate,
            start: f64::NEG_INFINITY,
            samples: VecDeque::new(),
        }
    }

    fn end(&self) -> f64 {
        self.start + self.samples.len() as f64 / self.rate
    }

    fn push(&mut self, at: f64, new: &[f32]) {
        let off = at - self.end();
        if !(-1.0..1.0).contains(&off) {
            self.samples.clear();
            self.start = at;
        } else if off > JITTER {
            // Nothing plays in between.
            let gap = (off * self.rate) as usize;
            self.samples.extend(std::iter::repeat_n(0.0, gap));
        } else if off < -JITTER {
            self.start += off;
        } else {
            self.start += off * 0.02;
        }
        self.samples.extend(new);
        let extra = self.samples.len().saturating_sub(self.rate as usize * 20);
        self.samples.drain(..extra);
        self.start += extra as f64 / self.rate;
    }

    /// The sound that plays starting at `at`. Missing parts are filled with silence.
    fn take(&mut self, at: f64, len: usize) -> Vec<f32> {
        let off = (at - self.start) * self.rate;
        let mut pad = 0;
        if off.is_finite() && off.abs() > JITTER * self.rate {
            let skip = (off.max(0.0) as usize).min(self.samples.len());
            self.drop_front(skip);
            pad = ((-off).max(0.0) as usize).min(len);
        } else if off > 1.0 {
            // Two devices are never exactly the same speed. Shifted by one sample each time.
            self.drop_front(1);
        } else if off < -1.0 {
            if let Some(s) = self.samples.front().copied() {
                self.samples.push_front(s);
                self.start -= 1.0 / self.rate;
            }
        }
        let mut out = vec![0.0; pad];
        let have = (len - pad).min(self.samples.len());
        out.extend(self.samples.range(..have));
        self.drop_front(have);
        out.resize(len, 0.0);
        out
    }

    fn drop_front(&mut self, n: usize) {
        let n = n.min(self.samples.len());
        self.samples.drain(..n);
        self.start += n as f64 / self.rate;
    }
}

pub struct Echo {
    /// Gentle: only reduces the echo, so the user's speech stays intact. This is the one that is
    /// sent.
    gentle: AudioProcessing,
    /// Strict: the echo is gone, but the user's speech is cut as well. Used to tell who is making
    /// the sound.
    strict: AudioProcessing,
    mic: Track,
    speaker: Track,
    /// Running averages: the original, the gentle result, and the strict result.
    heard: [f32; 2],
    gently: f32,
    strictly: f32,
    /// The speaker has just played. The echo is still audible for a short while after it stops.
    ringing: u32,
    /// The remaining time the user is still considered to be speaking, in 10 ms chunks.
    user: u32,
}

/// Samples per 10 ms, if it divides evenly.
fn frame(rate: f64) -> Option<usize> {
    (rate >= 8000.0 && rate % 100.0 == 0.0).then_some((rate / 100.0) as usize)
}

fn canceller(mic: f64, speaker: f64, config: EchoCanceller3Config) -> AudioProcessing {
    AudioProcessing::builder()
        .config(Config {
            echo_canceller: Some(EchoCanceller::default()),
            ..Default::default()
        })
        .echo_canceller3_config(config)
        .capture_config(StreamConfig::new(mic as u32, 1))
        .render_config(StreamConfig::new(speaker as u32, 1))
        .build()
}

/// Without extra suppression. The suppression tends to silence the user mid-sentence.
fn no_damping() -> EchoCanceller3Config {
    let mut c = EchoCanceller3Config::default();
    let s = &mut c.suppressor;
    for t in [&mut s.normal_tuning, &mut s.nearend_tuning] {
        for m in [&mut t.mask_lf, &mut t.mask_hf] {
            m.enr_transparent = 1e6;
            m.enr_suppress = 2e6;
            m.emr_transparent = 1e6;
        }
    }
    c
}

/// The echo is gone. On Windows this one goes by how loud the echo should be, without the filter that
/// models it: most answers of Joki are over before that filter has learned the room, and with it Joki took
/// itself for the user in 35 of 180 recorded answers. Without it that never happened, and a user who speaks
/// over Joki was noticed just as often.
fn full_damping() -> EchoCanceller3Config {
    let mut c = EchoCanceller3Config::default();
    c.filter.use_linear_filter = crate::system() != crate::System::Windows;
    c
}

impl Echo {
    /// `None` if the sample rate is not supported.
    pub fn new(mic: f64, speaker: f64) -> Option<Self> {
        frame(mic).and(frame(speaker))?;
        Some(Self {
            gentle: canceller(mic, speaker, no_damping()),
            strict: canceller(mic, speaker, full_damping()),
            mic: Track::new(mic),
            speaker: Track::new(speaker),
            heard: [0.0; 2],
            gently: 0.0,
            strictly: 0.0,
            ringing: 0,
            user: 0,
        })
    }

    /// What is currently coming out of the speaker, starting at second `at`.
    pub fn speaker(&mut self, at: f64, samples: &[f32]) {
        self.speaker.push(at, samples);
    }

    /// Microphone sound without the Mac's own sound. Held back slightly if the speaker's record has
    /// not arrived yet.
    pub fn clean(&mut self, at: f64, samples: &[f32]) -> Sound {
        self.mic.push(at, samples);
        let len = (self.mic.rate * FRAME) as usize;
        let ref_len = (self.speaker.rate * FRAME) as usize;
        let mut out = Sound::default();
        while self.mic.samples.len() >= len {
            let now = self.mic.start;
            let playing = self.mic.end() - self.speaker.end() < LATE;
            if playing && self.speaker.end() < now + FRAME {
                break;
            }
            let played = self.speaker.take(now, ref_len);
            let heard = self.mic.take(now, len);
            let mut unused = vec![0.0; ref_len];
            let mut run = |apm: &mut AudioProcessing| {
                let mut clean = vec![0.0; len];
                let ok = apm
                    .process_render_f32(&[&played], &mut [&mut unused])
                    .and_then(|_| apm.process_capture_f32(&[&heard], &mut [&mut clean]));
                match ok {
                    Ok(_) => clean,
                    Err(_) => heard.clone(),
                }
            };
            let (gentle, strict) = (run(&mut self.gentle), run(&mut self.strict));
            let (level, maybe) = self.judge(&played, &heard, &gentle, &strict);
            // While the user is speaking, the gentle one is used so the speech stays intact.
            // Otherwise the strict one is used, so that the video's sound is not carried along.
            self.user = match maybe {
                true => HOLD,
                false => self.user.saturating_sub(1),
            };
            out.probe.extend(match self.ringing > 0 {
                true => &strict,
                false => &heard,
            });
            out.ringing |= self.ringing > 0;
            out.level = out.level.max(level);
            out.samples
                .extend(if self.user > 0 { gentle } else { strict });
        }
        out
    }

    /// The latest state, to be logged during tests: mic, gentle, strict, and whether the speaker is
    /// playing.
    pub fn state(&self) -> (f32, f32, f32, bool) {
        let root = |p: f32| p.sqrt();
        (
            root(self.heard[1]),
            root(self.gently),
            root(self.strictly),
            self.ringing > 0,
        )
    }

    /// The loudness of the user's voice, and whether they may be speaking.
    fn judge(
        &mut self,
        played: &[f32],
        heard: &[f32],
        gentle: &[f32],
        strict: &[f32],
    ) -> (f32, bool) {
        let follow = |v: &mut f32, to: f32, speed: f32| *v += (to - *v) * speed;
        let now = power(strict);
        follow(&mut self.heard[0], power(heard), 0.25);
        follow(&mut self.heard[1], power(heard), 0.1);
        follow(&mut self.strictly, now, 0.25);
        follow(&mut self.gently, power(gentle), 0.1);
        self.ringing = match power(played) > 1e-6 {
            true => TAIL,
            false => self.ringing.saturating_sub(1),
        };
        if self.ringing == 0 {
            return (power(heard).sqrt(), true);
        }
        let strict = self.strictly > self.heard[0] * STRICT_USER * STRICT_USER;
        let gentle = |least: f32| self.gently > self.heard[1] * least * least;
        let sure = strict && gentle(GENTLE_USER);
        let level = if sure { now.sqrt() } else { 0.0 };
        (level, strict || gentle(GENTLE_MAYBE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    /// Random sound where no two parts resemble each other, with gaps like words.
    fn speech(seed: u64, seconds: usize) -> Vec<f32> {
        let mut x = seed;
        let mut low = 0.0;
        (0..seconds * RATE as usize)
            .map(|i| {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                low += ((x >> 40) as f32 / (1 << 23) as f32 - 1.0 - low) * 0.2;
                let word = !(i / 9600 + seed as usize).is_multiple_of(4);
                if word {
                    low * 0.5
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// The speaker is heard 30 ms later, more quietly. The result is the user's loudness per 10 ms.
    fn listen(played: &[f32], user: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let mut echo = Echo::new(RATE, RATE).unwrap();
        let (mut levels, mut out) = (vec![], vec![]);
        for i in 0..played.len() / 480 {
            let at = i as f64 / 100.0;
            echo.speaker(at, &played[i * 480..][..480]);
            let mic: Vec<f32> = (i * 480..(i + 1) * 480)
                .map(|n| n.checked_sub(1440).map_or(0.0, |n| played[n] * 0.4) + user[n])
                .collect();
            let s = echo.clean(at, &mic);
            if !s.samples.is_empty() {
                levels.push(s.level);
                out.extend(s.samples);
            }
        }
        (levels, out)
    }

    #[test]
    fn the_laptop_is_not_the_user() {
        let played = speech(1, 8);
        let (levels, out) = listen(&played, &vec![0.0; played.len()]);
        let settled = &levels[400..];
        let loud = settled.iter().filter(|l| **l > 0.005).count();
        assert!(loud < settled.len() / 50, "{loud} of {}", settled.len());
        assert!(power(&out[RATE as usize * 4..]).sqrt() < 0.01);
    }

    #[test]
    fn the_user_is_heard_over_the_laptop() {
        let played = speech(1, 10);
        let mut user = speech(7, 10);
        user[..RATE as usize * 6].fill(0.0);
        let (levels, _) = listen(&played, &user);
        let first = levels[600..].iter().position(|l| *l > 0.02);
        assert!(first.is_some_and(|f| f < 40), "{first:?}");
    }

    #[test]
    fn nothing_changes_when_the_laptop_is_quiet() {
        let user = speech(7, 3);
        let mut echo = Echo::new(RATE, RATE).unwrap();
        let mut out = vec![];
        // The speaker never sent anything.
        for (i, c) in user.chunks(480).enumerate() {
            out.extend(echo.clean(i as f64 / 100.0, c).samples);
        }
        assert_eq!(out.len(), user.len());
        let (a, b) = (power(&user[RATE as usize..]), power(&out[RATE as usize..]));
        assert!((0.7..1.1).contains(&(b / a)), "{}", b / a);
    }

    #[test]
    fn gaps_and_late_packets_keep_time() {
        let mut t = Track::new(1000.0);
        t.push(5.0, &[1.0; 10]);
        t.push(5.05, &[2.0; 10]);
        assert_eq!(t.take(5.0, 10), [1.0; 10]);
        assert_eq!(t.take(5.03, 10), [0.0; 10]);
        assert_eq!(t.take(5.05, 10), [2.0; 10]);
        assert_eq!(t.take(5.06, 5), [0.0; 5], "not arrived yet");
    }
}
