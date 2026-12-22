//! Rekaman buat provider suara online: tahu kapan user selesai ngomong, lalu jadi WAV 16-bit.

const SILENCE_MS: f64 = 1300.0;
const NO_SPEECH_MS: f64 = 8000.0;
const MAX_MS: f64 = 60_000.0;
/// Lebih pendek dari ini dianggap ketukan, bukan omongan.
const MIN_SPEECH_MS: f64 = 220.0;
/// Sedikit suara sebelum omongan ikut disimpan supaya kata pertamanya utuh.
const LEAD_MS: f64 = 400.0;

pub struct Recorder {
    rate: f64,
    /// Beberapa sampel dirata-rata jadi satu supaya filenya kecil.
    group: usize,
    pending: Vec<f32>,
    out: Vec<i16>,
    noise: f32,
    speech_ms: f64,
    quiet_ms: f64,
    total_ms: f64,
}

impl Recorder {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            group: ((rate / 16_000.0) as usize).max(1),
            pending: vec![],
            out: vec![],
            noise: 0.01,
            speech_ms: 0.0,
            quiet_ms: 0.0,
            total_ms: 0.0,
        }
    }

    /// Mengembalikan keras suaranya, 0 sampai 1.
    pub fn push(&mut self, samples: &[f32]) -> f32 {
        if samples.is_empty() {
            return 0.0;
        }
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        let ms = samples.len() as f64 / self.rate * 1000.0;
        self.total_ms += ms;
        if rms > (self.noise * 3.0).max(0.012) {
            self.speech_ms += ms;
            self.quiet_ms = 0.0;
        } else {
            self.quiet_ms += ms;
        }
        // Turun cepat, naik pelan, supaya omongan panjang nggak dianggap bising.
        self.noise = if rms < self.noise {
            rms
        } else {
            self.noise + (rms - self.noise) * 0.0005
        };
        // Ketukan tadi bukan omongan, lupakan.
        if !self.heard() && self.quiet_ms > 600.0 {
            self.speech_ms = 0.0;
        }
        if self.speech_ms == 0.0 {
            let lead = (LEAD_MS / 1000.0 * self.rate / self.group as f64) as usize;
            let extra = self.out.len().saturating_sub(lead);
            self.out.drain(..extra);
        }
        for s in samples {
            self.pending.push(*s);
            if self.pending.len() == self.group {
                let avg = self.pending.iter().sum::<f32>() / self.group as f32;
                self.out.push((avg.clamp(-1.0, 1.0) * 32767.0) as i16);
                self.pending.clear();
            }
        }
        loudness(rms)
    }

    /// Ada suara yang mungkin omongan.
    pub fn talking(&self) -> bool {
        self.heard() && self.quiet_ms < 400.0
    }

    pub fn heard(&self) -> bool {
        self.speech_ms >= MIN_SPEECH_MS
    }

    pub fn finished(&self) -> bool {
        let quiet = if self.heard() {
            SILENCE_MS
        } else {
            NO_SPEECH_MS
        };
        self.quiet_ms >= quiet || self.total_ms >= MAX_MS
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

/// Nunggu sampai ada yang mulai ngomong. Selama hening, suaranya nggak dikirim ke mana-mana.
pub struct Gate {
    noise: f32,
    loud_ms: f64,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            noise: 0.006,
            loud_ms: 0.0,
        }
    }
}

impl Gate {
    /// `true` begitu suaranya cukup lama buat dianggap omongan.
    pub fn push(&mut self, rms: f32, ms: f64) -> bool {
        if rms > (self.noise * 2.5).max(0.005) {
            self.loud_ms += ms;
        } else {
            self.loud_ms = (self.loud_ms - ms * 0.5).max(0.0);
        }
        self.noise = if rms < self.noise {
            rms
        } else {
            self.noise + (rms - self.noise) * 0.002
        };
        self.loud_ms >= 90.0
    }
}

pub fn loudness(rms: f32) -> f32 {
    ((20.0 * rms.max(1e-6).log10() + 52.0) / 40.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(r: &mut Recorder, amp: f32, ms: usize) {
        for _ in 0..ms / 20 {
            let tone: Vec<f32> = (0..960).map(|i| amp * (i as f32 * 0.03).sin()).collect();
            r.push(&tone);
        }
    }

    #[test]
    fn stops_after_the_user_goes_quiet() {
        let mut r = Recorder::new(48_000.0);
        feed(&mut r, 0.002, 500);
        feed(&mut r, 0.2, 5000);
        feed(&mut r, 0.002, 800);
        assert!(r.heard() && !r.finished(), "jeda pendek bukan akhir");
        feed(&mut r, 0.2, 6000);
        assert!(!r.finished());
        feed(&mut r, 0.002, 1400);
        assert!(r.finished());
    }

    #[test]
    fn gate_opens_for_speech_only() {
        let mut g = Gate::default();
        assert!((0..500).all(|_| !g.push(0.003, 20.0)), "hening");
        let knock = |i: usize| if i.is_multiple_of(40) { 0.2 } else { 0.003 };
        assert!((0..500).all(|i| !g.push(knock(i), 20.0)), "ketukan");
        assert!((0..8).any(|_| g.push(0.02, 20.0)), "omongan pelan");
    }

    #[test]
    fn a_knock_is_not_speech() {
        let mut r = Recorder::new(48_000.0);
        feed(&mut r, 0.002, 200);
        feed(&mut r, 0.5, 100);
        feed(&mut r, 0.002, 3000);
        assert!(!r.heard() && !r.finished());
        feed(&mut r, 0.002, 6000);
        assert!(r.finished() && !r.heard());
    }

    #[test]
    fn wav_header_matches_the_data() {
        let mut r = Recorder::new(48_000.0);
        feed(&mut r, 0.2, 1000);
        let w = r.wav();
        let u32_at = |i: usize| u32::from_le_bytes(w[i..i + 4].try_into().unwrap());
        assert_eq!((u32_at(24), u32_at(40)), (16_000, 32_000));
        assert_eq!(w.len(), 44 + 32_000);
    }

    #[test]
    fn long_silence_before_speech_is_dropped() {
        let mut r = Recorder::new(48_000.0);
        feed(&mut r, 0.001, 6000);
        feed(&mut r, 0.2, 1000);
        let seconds = (r.wav().len() - 44) as f64 / 32_000.0;
        assert!((1.3..1.5).contains(&seconds), "{seconds}");
    }
}
