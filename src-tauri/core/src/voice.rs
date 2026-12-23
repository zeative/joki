//! Detects that someone is speaking, even in a noisy room. It looks at the shape of the sound, not
//! its loudness: an air conditioner or rain can be louder than a person speaking.

use crate::audio::Shrink;

const RATE: f64 = 16_000.0;
const FRAME: usize = 256;
/// Above this, it is confident enough to start listening.
const SURE: f32 = 0.55;
/// In the middle of a sentence the condition is looser, so that a quiet syllable is not mistaken
/// for a pause.
pub const STILL: f32 = 0.4;

/// Listener for human voice. Values range from 0 to 1.
pub struct Hark {
    model: Box<earshot::Detector>,
    small: Shrink,
    /// The distance between samples in the downsampled audio, and the next position.
    step: f64,
    at: f64,
    last: f32,
    frame: Vec<f32>,
    score: f32,
}

impl Hark {
    pub fn new(rate: f64) -> Self {
        let every = ((rate / RATE) as usize).max(1) as f64;
        Self {
            model: earshot::Detector::default_boxed(),
            small: Shrink::new(rate),
            step: rate / every / RATE,
            at: 0.0,
            last: 0.0,
            frame: Vec::with_capacity(FRAME),
            score: 0.0,
        }
    }

    /// The highest value from this chunk, or the last value if the chunk is too short.
    pub fn hear(&mut self, samples: &[f32]) -> f32 {
        let small = self.small.push(samples);
        let mut best: Option<f32> = None;
        for s in small {
            // Rates that are not a multiple of 16 kHz are interpolated between two samples.
            while self.at < 1.0 {
                self.frame
                    .push(self.last + (s - self.last) * self.at as f32);
                self.at += self.step;
                if self.frame.len() == FRAME {
                    self.score = self.model.predict(self.frame.as_slice()).as_f32();
                    best = Some(best.unwrap_or(0.0).max(self.score));
                    self.frame.clear();
                }
            }
            self.at -= 1.0;
            self.last = s;
        }
        best.unwrap_or(self.score)
    }
}

/// Waits until someone starts speaking. As long as no one does, the audio is not sent anywhere.
#[derive(Default)]
pub struct Gate {
    voiced_ms: f64,
}

impl Gate {
    /// `true` once the sound has lasted long enough to count as speech.
    pub fn push(&mut self, voice: f32, ms: f64, need: f64) -> bool {
        match voice > SURE {
            true => self.voiced_ms += ms,
            false => self.voiced_ms = (self.voiced_ms - ms).max(0.0),
        }
        self.voiced_ms >= need
    }

    /// How long the sound has been heard so far.
    pub fn ms(&self) -> f64 {
        self.voiced_ms
    }

    pub fn reset(&mut self) {
        self.voiced_ms = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flat noise, like an air conditioner or a vacuum cleaner.
    fn hiss(ms: usize, rate: usize) -> Vec<f32> {
        let mut x = 7u64;
        (0..ms * rate / 1000)
            .map(|_| {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ((x >> 40) as f32 / (1 << 23) as f32 - 1.0) * 0.1
            })
            .collect()
    }

    #[test]
    fn loud_noise_is_not_a_person() {
        for rate in [48_000, 44_100, 24_000, 16_000] {
            let mut h = Hark::new(f64::from(rate));
            let mut g = Gate::default();
            let noise = hiss(4000, rate as usize);
            let opened = noise.chunks(rate as usize / 100).enumerate().any(|(i, c)| {
                let v = h.hear(c);
                // In the first fraction of a second it cannot yet tell the difference.
                i > 30 && g.push(v, 10.0, 80.0)
            });
            assert!(!opened, "{rate}");
        }
    }

    #[test]
    fn the_gate_needs_more_than_a_blip() {
        let mut g = Gate::default();
        assert!(!g.push(0.9, 40.0, 80.0) && !g.push(0.1, 40.0, 80.0) && !g.push(0.9, 60.0, 80.0));
        assert!(g.push(0.9, 20.0, 80.0));
    }
}
