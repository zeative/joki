//! Tahu ada orang yang ngomong, juga di ruangan berisik. Yang dilihat bentuk suaranya, bukan
//! kerasnya: AC dan hujan bisa lebih keras dari orang ngomong.

use crate::audio::Shrink;

const RATE: f64 = 16_000.0;
const FRAME: usize = 256;
/// Di atas ini cukup yakin buat mulai dengerin.
const SURE: f32 = 0.55;
/// Di tengah kalimat syaratnya lebih longgar, supaya suku kata yang pelan nggak dikira jeda.
pub const STILL: f32 = 0.4;

/// Pendengar suara manusia. Nilainya 0 sampai 1.
pub struct Hark {
    model: Box<earshot::Detector>,
    small: Shrink,
    /// Jarak antar sampel di suara yang sudah dikecilkan, dan posisi berikutnya.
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

    /// Nilai tertinggi dari potongan ini, atau nilai terakhir kalau potongannya kependekan.
    pub fn hear(&mut self, samples: &[f32]) -> f32 {
        let small = self.small.push(samples);
        let mut best: Option<f32> = None;
        for s in small {
            // Rate yang bukan kelipatan 16 kHz diisi di antara dua sampel.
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

/// Nunggu sampai ada yang mulai ngomong. Selama nggak ada, suaranya nggak dikirim ke mana-mana.
#[derive(Default)]
pub struct Gate {
    voiced_ms: f64,
}

impl Gate {
    /// `true` begitu suaranya cukup lama buat dianggap omongan.
    pub fn push(&mut self, voice: f32, ms: f64, need: f64) -> bool {
        match voice > SURE {
            true => self.voiced_ms += ms,
            false => self.voiced_ms = (self.voiced_ms - ms).max(0.0),
        }
        self.voiced_ms >= need
    }

    /// Berapa lama suaranya kedengeran sejauh ini.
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

    /// Derau rata, kayak AC atau vacuum.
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
                // Sepersekian detik pertama belum tahu bedanya.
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
