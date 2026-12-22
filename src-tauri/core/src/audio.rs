//! Rekaman buat provider suara online: tahu kapan user selesai ngomong, lalu jadi WAV 16-bit.

use crate::echo::Sound;

const SILENCE_MS: f64 = 800.0;
const MAX_MS: f64 = 60_000.0;
/// Lebih pendek dari ini dianggap ketukan, bukan omongan.
const MIN_SPEECH_MS: f64 = 220.0;
/// Sedikit suara sebelum omongan ikut disimpan supaya kata pertamanya utuh.
const LEAD_MS: f64 = 700.0;

/// Turunkan rate suara sampai mendekati 16 kHz, rate yang dipakai semua pengenal suara.
/// Yang di atasnya disaring dulu, kalau nggak huruf desis berubah jadi derau di suara yang lain.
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
            small: Shrink::new(rate),
            out: vec![],
            noise: 0.01,
            speech_ms: 0.0,
            quiet_ms: 0.0,
            total_ms: 0.0,
        }
    }

    pub fn push(&mut self, sound: &Sound) {
        let (samples, rms) = (&sound.samples, sound.level);
        if samples.is_empty() {
            return;
        }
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
            self.noise + (rms - self.noise) * 0.000025 * ms as f32
        };
        // Ketukan tadi bukan omongan, lupakan.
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

    /// Selama belum ada yang ngomong, nunggunya nggak ada batasnya.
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
    /// `true` begitu suaranya cukup lama buat dianggap omongan. `rms` nol kalau cuma speaker laptop.
    pub fn push(&mut self, rms: f32, ms: f64, need: f64) -> bool {
        if rms > (self.noise * 2.5).max(0.005) {
            self.loud_ms += ms;
        } else {
            self.loud_ms = (self.loud_ms - ms * 0.5).max(0.0);
        }
        self.noise = if rms < self.noise {
            rms
        } else {
            self.noise + (rms - self.noise) * 0.0001 * ms as f32
        };
        self.loud_ms >= need
    }

    /// Keras suara ruangannya waktu nggak ada yang ngomong.
    pub fn noise(&self) -> f32 {
        self.noise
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
            r.push(&Sound::raw(tone));
        }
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
            // Sepotong-sepotong, seperti dari mikrofon.
            let out: Vec<f32> = tone(hz).chunks(511).flat_map(|c| s.push(c)).collect();
            assert!((out.len() as i32 - 16_000).abs() < 40, "{}", out.len());
            (out[500..15_000].iter().map(|x| x * x).sum::<f32>() / 14_500.0).sqrt()
        };
        assert!((loud(300.0) - 0.707).abs() < 0.01);
        assert!((loud(5_000.0) - 0.707).abs() < 0.03);
        // Di atas 8 kHz bakal kelipat balik ke suara manusia kalau nggak disaring.
        assert!(loud(10_000.0) < 0.01 && loud(15_000.0) < 0.01);
    }

    #[test]
    fn stops_after_the_user_goes_quiet() {
        let mut r = Recorder::new(48_000.0);
        feed(&mut r, 0.002, 500);
        feed(&mut r, 0.2, 5000);
        feed(&mut r, 0.002, 600);
        assert!(r.heard() && !r.finished(), "jeda pendek bukan akhir");
        feed(&mut r, 0.2, 6000);
        assert!(!r.finished());
        feed(&mut r, 0.002, 1400);
        assert!(r.finished());
    }

    #[test]
    fn gate_opens_for_speech_only() {
        let mut g = Gate::default();
        assert!((0..500).all(|_| !g.push(0.003, 20.0, 90.0)), "hening");
        let knock = |i: usize| if i.is_multiple_of(40) { 0.2 } else { 0.003 };
        assert!((0..500).all(|i| !g.push(knock(i), 20.0, 90.0)), "ketukan");
        assert!((0..8).any(|_| g.push(0.02, 20.0, 90.0)), "omongan pelan");
    }

    #[test]
    fn a_knock_is_not_speech() {
        let mut r = Recorder::new(48_000.0);
        feed(&mut r, 0.002, 200);
        feed(&mut r, 0.5, 100);
        feed(&mut r, 0.002, 3000);
        assert!(!r.heard() && !r.finished());
        feed(&mut r, 0.002, 90_000);
        assert!(!r.finished() && !r.heard());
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
        assert!((1.6..1.8).contains(&seconds), "{seconds}");
    }
}
