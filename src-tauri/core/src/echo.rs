//! Buang suara laptop sendiri dari mikrofon: musik, video, dan suara Joki.
//! Yang keluar dari speaker sudah diketahui, jadi tinggal dikurangi dari yang kedengeran.

use sonora::config::EchoCanceller;
use sonora::{AudioProcessing, Config, StreamConfig};
use sonora_aec3::config::EchoCanceller3Config;
use std::collections::VecDeque;

/// Speaker yang nggak ngirim apa-apa selama ini berarti lagi diam, bukan telat.
const LATE: f64 = 0.06;
/// Beda jam sekecil ini cuma getaran, diikuti pelan-pelan.
const JITTER: f64 = 0.005;
const FRAME: f64 = 0.01;
/// Ambang sisa suara setelah disaring, dibanding aslinya. Diukur dari rekaman laptop beneran:
/// gema biasanya jauh di bawah ini, dan omongan user di atasnya.
const STRICT_USER: f32 = 0.35;
const GENTLE_USER: f32 = 0.7;
const GENTLE_MAYBE: f32 = 0.8;
/// Jeda antar kata yang masih dihitung omongan, dalam potongan 10 ms.
const HOLD: u32 = 25;

/// Gema masih kedengeran selama ini setelah speaker-nya diam. Speaker Bluetooth bisa telat jauh.
const TAIL: u32 = 60;
/// Selama ini speaker-nya harus beneran nggak kedengeran sampai penyaringnya dipercaya. Dari
/// rekaman 14 laptop, yang lolos syarat ini nggak pernah ngira suaranya sendiri itu user.
const PROOF_MS: u32 = 2500;
const LEAK_COST_MS: u32 = 120;

/// Potongan suara yang sudah bersih.
#[derive(Default)]
pub struct Sound {
    pub samples: Vec<f32>,
    /// Keras suara user. Nol kalau yang bunyi cuma laptopnya.
    pub level: f32,
    /// Speaker laptop lagi bunyi, atau baru saja.
    pub ringing: bool,
}

impl Sound {
    /// Suara yang nggak perlu dibersihkan.
    pub fn raw(samples: Vec<f32>) -> Self {
        let level = power(&samples).sqrt();
        Self {
            samples,
            level,
            ringing: false,
        }
    }
}

fn power(s: &[f32]) -> f32 {
    s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32
}

/// Satu aliran suara dengan jam yang sama buat semua perangkat, dalam detik.
struct Track {
    rate: f64,
    /// Waktu sampel paling depan.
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
            // Nggak ada yang bunyi di antaranya.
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

    /// Suara yang bunyi mulai `at`. Bagian yang nggak ada diisi hening.
    fn take(&mut self, at: f64, len: usize) -> Vec<f32> {
        let off = (at - self.start) * self.rate;
        let mut pad = 0;
        if off.is_finite() && off.abs() > JITTER * self.rate {
            let skip = (off.max(0.0) as usize).min(self.samples.len());
            self.drop_front(skip);
            pad = ((-off).max(0.0) as usize).min(len);
        } else if off > 1.0 {
            // Dua perangkat nggak pernah persis sama cepatnya. Digeser satu sampel tiap kali.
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
    /// Lembut: cuma mengurangi gemanya, jadi omongan user tetap utuh. Ini yang dikirim.
    gentle: AudioProcessing,
    /// Ketat: gemanya habis, tapi omongan user ikut kepotong. Dipakai buat tahu siapa yang bunyi.
    strict: AudioProcessing,
    mic: Track,
    speaker: Track,
    /// Rata-rata berjalan: aslinya, hasil lembut, dan hasil ketat.
    heard: [f32; 2],
    gently: f32,
    strictly: f32,
    /// Speaker baru saja bunyi. Gemanya masih kedengeran sebentar setelah berhenti.
    ringing: u32,
    /// Sisa waktu user masih dianggap ngomong, dalam potongan 10 ms.
    user: u32,
    /// Sudah berapa lama speaker-nya bunyi tanpa kedengeran, dan berapa yang dibutuhkan.
    clean_ms: u32,
    needed_ms: u32,
}

/// Sampel per 10 ms, kalau pas.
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

/// Tanpa peredam tambahan. Peredamnya suka ikut membisukan user di tengah kalimat.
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

impl Echo {
    /// `None` kalau kecepatan sampelnya nggak didukung.
    pub fn new(mic: f64, speaker: f64) -> Option<Self> {
        frame(mic).and(frame(speaker))?;
        Some(Self {
            gentle: canceller(mic, speaker, no_damping()),
            strict: canceller(mic, speaker, EchoCanceller3Config::default()),
            mic: Track::new(mic),
            speaker: Track::new(speaker),
            heard: [0.0; 2],
            gently: 0.0,
            strictly: 0.0,
            ringing: 0,
            user: 0,
            clean_ms: 0,
            needed_ms: PROOF_MS,
        })
    }

    /// Sudah terbukti suara laptopnya hilang dari mikrofon, jadi aman dengerin sambil ngomong.
    pub fn proven(&self) -> bool {
        self.clean_ms >= self.needed_ms
    }

    /// Ternyata suara sendiri masih kedengeran. Pembuktiannya diulang, dan lebih lama.
    pub fn doubt(&mut self) {
        self.clean_ms = 0;
        self.needed_ms = (self.needed_ms * 2).min(20_000);
    }

    /// Yang lagi keluar dari speaker, mulai detik `at`.
    pub fn speaker(&mut self, at: f64, samples: &[f32]) {
        self.speaker.push(at, samples);
    }

    /// Suara mikrofon tanpa suara laptopnya. Sedikit ditahan kalau catatan speaker-nya belum sampai.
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
            // Selama user ngomong pakai yang lembut supaya utuh. Sisanya pakai yang ketat,
            // supaya suara videonya nggak ikut kebawa.
            self.user = match maybe {
                true => HOLD,
                false => self.user.saturating_sub(1),
            };
            if power(&played) > 1e-5 && !self.proven() {
                self.clean_ms = match level < 0.006 {
                    true => self.clean_ms + 10,
                    false => self.clean_ms.saturating_sub(LEAK_COST_MS),
                };
            }
            out.ringing |= self.ringing > 0;
            out.level = out.level.max(level);
            out.samples
                .extend(if self.user > 0 { gentle } else { strict });
        }
        out
    }

    /// Keadaan terakhir, buat dicatat waktu ngetes: mic, lembut, ketat, dan apakah speaker bunyi.
    pub fn state(&self) -> (f32, f32, f32, bool) {
        let root = |p: f32| p.sqrt();
        (
            root(self.heard[1]),
            root(self.gently),
            root(self.strictly),
            self.ringing > 0,
        )
    }

    /// Keras suara user, dan apakah dia mungkin lagi ngomong.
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

    /// Bunyi acak yang nggak mirip satu sama lain, dengan jeda kayak kata.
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

    /// Speaker kedengeran 30 ms kemudian, lebih pelan. Hasilnya keras suara user per 10 ms.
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
        assert!(loud < settled.len() / 50, "{loud} dari {}", settled.len());
        assert!(power(&out[RATE as usize * 4..]).sqrt() < 0.01);
    }

    #[test]
    fn trust_has_to_be_earned() {
        let played = speech(1, 12);
        let mut echo = Echo::new(RATE, RATE).unwrap();
        let mut proven_at = None;
        for i in 0..played.len() / 480 {
            let at = i as f64 / 100.0;
            echo.speaker(at, &played[i * 480..][..480]);
            let mic: Vec<f32> = (i * 480..(i + 1) * 480)
                .map(|n| n.checked_sub(1440).map_or(0.0, |n| played[n] * 0.4))
                .collect();
            echo.clean(at, &mic);
            if echo.proven() && proven_at.is_none() {
                proven_at = Some(i);
            }
        }
        assert!(proven_at.is_some_and(|i| i > 250), "{proven_at:?}");
        echo.doubt();
        assert!(!echo.proven());
        // Speaker yang nggak pernah kebaca nggak pernah dipercaya.
        let mut deaf = Echo::new(RATE, RATE).unwrap();
        for (i, c) in played.chunks_exact(480).enumerate() {
            deaf.clean(i as f64 / 100.0, c);
        }
        assert!(!deaf.proven());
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
        // Speaker-nya nggak pernah ngirim apa-apa.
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
        assert_eq!(t.take(5.06, 5), [0.0; 5], "belum datang");
    }
}
