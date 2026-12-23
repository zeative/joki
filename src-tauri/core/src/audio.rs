//! Recording for online speech providers: knows when the user has finished speaking, then becomes a
//! 16-bit WAV.

use crate::echo::Sound;
use crate::voice::STILL;

const SILENCE_MS: f64 = 800.0;
const MAX_MS: f64 = 60_000.0;
/// Shorter than this is treated as a tap, not speech.
const MIN_SPEECH_MS: f64 = 220.0;
/// A little sound before the speech is also kept so the first word is complete.
const LEAD_MS: f64 = 700.0;

/// Lower the sample rate to near 16 kHz, the rate used by all speech recognizers. What is above it
/// is filtered first, otherwise sibilant sounds turn into noise in the other sounds.
pub struct Shrink {
    every: usize,
    taps: Vec<f32>,
    held: Vec<f32>,
}

impl Shrink {
    pub fn new(rate: f64) -> Self {
        let every = ((rate / 16_000.0) as usize).max(1);
        let len = if every == 1 { 1 } else { every * 24 + 1 };
        let mid = (len / 2) as f32;
        let cut = 0.46 / every as f32;
        let mut taps: Vec<f32> = (0..len)
            .map(|i| {
                let x = i as f32 - mid;
                let sinc = match x == 0.0 {
                    true => 2.0 * cut,
                    false => (std::f32::consts::TAU * cut * x).sin() / (std::f32::consts::PI * x),
                };
                let turn = std::f32::consts::TAU * i as f32 / (len - 1).max(1) as f32;
                sinc * (0.54 - 0.46 * turn.cos())
            })
            .collect();
        let sum: f32 = taps.iter().sum();
        taps.iter_mut().for_each(|t| *t /= sum);
        Self {
            every,
            held: vec![0.0; len - 1],
            taps,
        }
    }

    pub fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        self.held.extend(samples);
        let len = self.taps.len();
        let mut out = vec![];
        let mut at = 0;
        while at + len <= self.held.len() {
            let part = &self.held[at..at + len];
            out.push(part.iter().zip(&self.taps).map(|(s, t)| s * t).sum());
            at += self.every;
        }
        self.held.drain(..at.min(self.held.len()));
        out
    }
}

pub struct Recorder {
    rate: f64,
    group: usize,
    small: Shrink,
    out: Vec<i16>,
    speech_ms: f64,
    quiet_ms: f64,
    total_ms: f64,
}

impl Recorder {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            group: ((rate / 16_000.0) as usize).max(1),
            small: Shrink::new(rate),
            out: vec![],
            speech_ms: 0.0,
            quiet_ms: 0.0,
            total_ms: 0.0,
        }
    }

    pub fn push(&mut self, sound: &Sound) {
        let samples = &sound.samples;
        if samples.is_empty() {
            return;
        }
        let ms = samples.len() as f64 / self.rate * 1000.0;
        self.total_ms += ms;
        let least = if self.speech_ms > 0.0 { STILL } else { 0.55 };
        if sound.voice > least {
            self.speech_ms += ms;
            self.quiet_ms = 0.0;
        } else {
            // While the speaker is playing, the echo canceller sometimes eats the user's voice too.
            // If it still sounds like someone is speaking, the pause is counted more slowly so the
            // sentence is not cut off.
            let eaten = self.heard() && sound.ringing && sound.maybe > STILL;
            self.quiet_ms += if eaten { ms * 0.3 } else { ms };
        }
        // That tap was not speech, forget it.
        if !self.heard() && self.quiet_ms > 600.0 {
            self.speech_ms = 0.0;
        }
        if self.speech_ms == 0.0 {
            self.total_ms = 0.0;
            let lead = (LEAD_MS / 1000.0 * self.rate / self.group as f64) as usize;
            let extra = self.out.len().saturating_sub(lead);
            self.out.drain(..extra);
        }
        let small = self.small.push(samples);
        let pcm = small.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16);
        self.out.extend(pcm);
    }

    pub fn heard(&self) -> bool {
        self.speech_ms >= MIN_SPEECH_MS
    }

    /// As long as nobody has spoken, the wait has no limit.
    pub fn finished(&self) -> bool {
        self.heard() && self.quiet_ms >= SILENCE_MS || self.total_ms >= MAX_MS
    }

    pub fn wav(&self) -> Vec<u8> {
        let rate = (self.rate / self.group as f64) as u32;
        let len = self.out.len() as u32 * 2;
        let mut w = Vec::with_capacity(44 + len as usize);
        w.extend(b"RIFF");
        w.extend((36 + len).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes()); // PCM
        w.extend(1u16.to_le_bytes()); // mono
        w.extend(rate.to_le_bytes());
        w.extend((rate * 2).to_le_bytes());
        w.extend(2u16.to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data");
        w.extend(len.to_le_bytes());
        w.extend(self.out.iter().flat_map(|s| s.to_le_bytes()));
        w
    }
}

pub fn loudness(rms: f32) -> f32 {
    ((20.0 * rms.max(1e-6).log10() + 52.0) / 40.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(r: &mut Recorder, talking: bool, ms: usize) {
        for _ in 0..ms / 20 {
            let mut s = Sound::raw((0..960).map(|i| 0.1 * (i as f32 * 0.03).sin()).collect());
            s.voice = if talking { 0.9 } else { 0.05 };
            r.push(&s);
        }
    }

    /// The user interrupts, and in the middle of the sentence Joki's voice covers it briefly.
    #[test]
    fn a_sentence_over_the_speaker_is_not_cut_in_half() {
        let play = |ringing: bool, maybe: f32| {
            let mut r = Recorder::new(48_000.0);
            feed(&mut r, true, 800);
            for _ in 0..70 {
                let mut s = Sound::raw(vec![0.1; 960]);
                (s.voice, s.maybe, s.ringing) = (0.1, maybe, ringing);
                r.push(&s);
            }
            r.finished()
        };
        assert!(!play(true, 0.8), "kepotong waktu suaranya ketutup");
        assert!(play(true, 0.1), "a quiet one is not waited for");
        assert!(play(false, 0.8), "the speaker is quiet, so it is normal");
    }

    #[test]
    fn shrinking_keeps_speech_and_drops_hiss() {
        let tone = |hz: f32| -> Vec<f32> {
            (0..48_000)
                .map(|i| (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin())
                .collect()
        };
        let loud = |hz: f32| {
            let mut s = Shrink::new(48_000.0);
            // In pieces, like from a microphone.
            let out: Vec<f32> = tone(hz).chunks(511).flat_map(|c| s.push(c)).collect();
            assert!((out.len() as i32 - 16_000).abs() < 40, "{}", out.len());
            (out[500..15_000].iter().map(|x| x * x).sum::<f32>() / 14_500.0).sqrt()
        };
        assert!((loud(300.0) - 0.707).abs() < 0.01);
        assert!((loud(5_000.0) - 0.707).abs() < 0.03);
        // Above 8 kHz it would fold back into the human voice range if not filtered.
        assert!(loud(10_000.0) < 0.01 && loud(15_000.0) < 0.01);
    }

    #[test]
    fn stops_after_the_user_goes_quiet() {
        let mut r = Recorder::new(48_000.0);
        feed(&mut r, false, 500);
        feed(&mut r, true, 5000);
        feed(&mut r, false, 600);
        assert!(r.heard() && !r.finished(), "a short pause is not the end");
        feed(&mut r, true, 6000);
        assert!(!r.finished());
        feed(&mut r, false, 1400);
        assert!(r.finished());
    }

    #[test]
    fn a_knock_is_not_speech() {
        let mut r = Recorder::new(48_000.0);
        feed(&mut r, false, 200);
        feed(&mut r, true, 100);
        feed(&mut r, false, 3000);
        assert!(!r.heard() && !r.finished());
        feed(&mut r, false, 90_000);
        assert!(!r.finished() && !r.heard());
    }

    #[test]
    fn wav_header_matches_the_data() {
        let mut r = Recorder::new(48_000.0);
        feed(&mut r, true, 1000);
        let w = r.wav();
        let u32_at = |i: usize| u32::from_le_bytes(w[i..i + 4].try_into().unwrap());
        assert_eq!((u32_at(24), u32_at(40)), (16_000, 32_000));
        assert_eq!(w.len(), 44 + 32_000);
    }

    #[test]
    fn long_silence_before_speech_is_dropped() {
        let mut r = Recorder::new(48_000.0);
        feed(&mut r, false, 6000);
        feed(&mut r, true, 1000);
        let seconds = (r.wav().len() - 44) as f64 / 32_000.0;
        assert!((1.6..1.8).contains(&seconds), "{seconds}");
    }
}
