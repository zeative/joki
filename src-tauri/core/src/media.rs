//! Dengerin dan nonton file: ketukan musik, bagian yang hening, potongan gambar, dan bagian yang
//! gelap. Semuanya dihitung di laptop, jadi modelnya ngedit dari fakta, bukan dari nebak.

/// Yang kedengeran di satu file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    /// Panjangnya, dalam detik.
    pub long: f64,
    /// Keras rata-rata tiap sepersepuluh detik, dalam desibel. 0 itu paling keras.
    pub loud: Vec<f32>,
    pub peak: f32,
    /// Bagian yang hening: dari dan sampai detik ke berapa.
    pub quiet: Vec<(f64, f64)>,
    /// Ketukan per menit, kalau musiknya memang berketuk.
    pub bpm: Option<f64>,
    pub beats: Vec<f64>,
}

/// Panjang satu irisan waktu nyari ketukan, dalam detik.
const HOP: f64 = 0.01;

fn decibel(x: f32) -> f32 {
    20.0 * x.max(1e-5).log10()
}

/// Kapan ada bunyi baru yang mulai, per irisan. Dihitung di tiga rentang nada, supaya kick yang
/// ketutup vokal tetap ketahuan.
fn onsets(pcm: &[f32], rate: f64) -> Vec<f32> {
    let size = (rate * HOP).round().max(1.0) as usize;
    // Penyaring satu kutub di dua batas nada.
    let coef = |hz: f64| (1.0 - (-std::f64::consts::TAU * hz / rate).exp()) as f32;
    let (a, b) = (coef(160.0), coef(1800.0));
    let (mut low, mut mid) = (0.0f32, 0.0f32);
    let mut last = [0.0f32; 3];
    let mut out = vec![];
    for part in pcm.chunks(size) {
        let mut sum = [0.0f32; 3];
        for x in part {
            low += a * (x - low);
            mid += b * (x - mid);
            for (s, v) in sum.iter_mut().zip([low, mid - low, x - mid]) {
                *s += v * v;
            }
        }
        let now = sum.map(|s| (1.0 + 4000.0 * (s / part.len() as f32).sqrt()).ln());
        let rise: f32 = now.iter().zip(last).map(|(n, l)| (n - l).max(0.0)).sum();
        last = now;
        out.push(rise);
    }
    if let Some(first) = out.first_mut() {
        *first = 0.0;
    }
    // Yang dihitung lonjakannya di atas keadaan sekitarnya.
    let near = 20;
    let flat: Vec<f32> = (0..out.len())
        .map(|i| {
            let w = &out[i.saturating_sub(near)..(i + near).min(out.len())];
            (out[i] - w.iter().sum::<f32>() / w.len() as f32).max(0.0)
        })
        .collect();
    let most = flat.iter().copied().fold(0.0f32, f32::max).max(1e-6);
    flat.into_iter().map(|v| v / most).collect()
}

/// Jarak ketukannya dalam irisan, kalau memang berulang.
fn period(on: &[f32]) -> Option<f64> {
    let score = |lag: usize| -> f64 {
        let pairs = on.iter().zip(&on[lag..]);
        pairs.map(|(a, b)| f64::from(a * b)).sum::<f64>() / (on.len() - lag) as f64
    };
    let (least, most) = (30, 100.min(on.len() / 3));
    if most <= least {
        return None;
    }
    let raw: Vec<f64> = (0..=most * 2)
        .map(|l| if l < 15 { 0.0 } else { score(l) })
        .collect();
    let mean = raw[15..].iter().sum::<f64>() / (raw.len() - 15) as f64;
    let near = |l: usize| {
        raw[l - 1..=(l + 1).min(raw.len() - 1)]
            .iter()
            .copied()
            .fold(0.0, f64::max)
    };
    let best = (least..=most).max_by(|x, y| {
        let worth = |l: usize| {
            // Tempo yang enak didengar sekitar 120. Yang jauh dari situ harus lebih jelas.
            let far = (l as f64 / 50.0).log2();
            (near(l) + 0.5 * near(2 * l)) * (-0.5 * (far / 0.9).powi(2)).exp()
        };
        worth(*x).total_cmp(&worth(*y))
    })?;
    if near(best) < mean * 2.2 {
        return None;
    }
    // Dihaluskan ke pecahan irisan pakai kelipatannya, supaya nggak geser di lagu panjang.
    let mut fine = best as f64;
    for times in [2usize, 4, 8, 16] {
        let around = fine * times as f64;
        let (from, to) = (around - 2.0, around + 2.0);
        if to >= on.len() as f64 / 1.5 {
            break;
        }
        let top = (from.round() as usize..=to.round() as usize)
            .max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
        fine = top as f64 / times as f64;
    }
    Some(fine)
}

/// Letak tiap ketukan: yang paling banyak kena bunyi baru, dengan jarak yang tetap rata.
fn beats(on: &[f32], period: f64) -> Vec<f64> {
    let n = on.len();
    let mut best = vec![0.0f64; n];
    let mut from = vec![usize::MAX; n];
    let (near, far) = ((period * 0.5) as usize, (period * 2.0).ceil() as usize);
    for i in 0..n {
        let own = f64::from(on[i]);
        let mut top = (0.0, usize::MAX);
        for back in near.max(1)..=far.min(i) {
            let j = i - back;
            let off = (back as f64 / period).ln();
            let s = best[j] - 90.0 * off * off * 0.12;
            if s > top.0 {
                top = (s, j);
            }
        }
        best[i] = own + top.0;
        from[i] = top.1;
    }
    let tail = n.saturating_sub(period.ceil() as usize);
    let Some(mut at) = (tail..n).max_by(|a, b| best[*a].total_cmp(&best[*b])) else {
        return vec![];
    };
    let mut out = vec![];
    loop {
        out.push(at as f64 * HOP);
        match from[at] {
            usize::MAX => break,
            j => at = j,
        }
    }
    out.reverse();
    out
}

/// Dengerin satu file, satu saluran.
pub fn hear(pcm: &[f32], rate: u32) -> Heard {
    let rate = f64::from(rate.max(1));
    let long = pcm.len() as f64 / rate;
    let tenth = (rate / 10.0) as usize;
    let loud: Vec<f32> = pcm
        .chunks(tenth.max(1))
        .map(|c| decibel((c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()))
        .collect();
    let peak = decibel(pcm.iter().fold(0.0f32, |m, x| m.max(x.abs())));
    // Hening itu relatif: rekaman di kamar yang berisik tetap punya jeda.
    let mut sorted = loud.clone();
    sorted.sort_by(f32::total_cmp);
    let usual = sorted.get(sorted.len() * 7 / 10).copied().unwrap_or(-90.0);
    let hush = (usual - 22.0).clamp(-58.0, -30.0);
    let mut quiet = vec![];
    let mut begun = None;
    for (i, l) in loud.iter().chain([&0.0]).enumerate() {
        match (begun, *l < hush) {
            (None, true) => begun = Some(i),
            (Some(b), false) => {
                if i - b >= 4 {
                    quiet.push((b as f64 / 10.0, (i as f64 / 10.0).min(long)));
                }
                begun = None;
            }
            _ => {}
        }
    }
    let on = onsets(pcm, rate);
    let gap = period(&on);
    Heard {
        long,
        loud,
        peak,
        quiet,
        bpm: gap.map(|p| (600.0 / (p * HOP)).round() / 10.0),
        beats: gap.map(|p| beats(&on, p)).unwrap_or_default(),
    }
}

/// Satu gambar kecil dari videonya, tiga byte per piksel.
#[derive(Clone, Debug, Default)]
pub struct Still {
    pub at: f64,
    pub px: Vec<u8>,
}

impl Still {
    fn bright(&self) -> f64 {
        let sum: u64 = self.px.iter().map(|b| u64::from(*b)).sum();
        sum as f64 / self.px.len().max(1) as f64
    }

    fn from(&self, other: &Still) -> f64 {
        let pairs = self.px.iter().zip(&other.px);
        let sum: u64 = pairs.map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        sum as f64 / self.px.len().max(1) as f64
    }
}

/// Yang kelihatan di videonya.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// Detik di mana gambarnya ganti adegan.
    pub cuts: Vec<f64>,
    /// Bagian yang hitam total.
    pub black: Vec<(f64, f64)>,
    /// Bagian yang gambarnya nggak bergerak sama sekali.
    pub still: Vec<(f64, f64)>,
    /// Seberapa rame geraknya di tiap detik, 0 sampai 9.
    pub motion: Vec<u8>,
}

pub fn see(all: &[Still]) -> Seen {
    let Some(last) = all.last() else {
        return Seen::default();
    };
    let step: Vec<f64> = all.windows(2).map(|w| w[1].from(&w[0])).collect();
    let mut out = Seen::default();
    for i in 0..step.len() {
        let around = &step[i.saturating_sub(4)..(i + 5).min(step.len())];
        let mut rest: Vec<f64> = around.to_vec();
        rest.sort_by(f64::total_cmp);
        let usual = rest[rest.len() / 2];
        if step[i] > 12.0 && step[i] > usual * 3.0 + 4.0 {
            out.cuts.push((all[i].at + all[i + 1].at) / 2.0);
        }
    }
    let spans = |is: &dyn Fn(usize) -> bool, least: f64| {
        let mut found = vec![];
        let mut begun: Option<f64> = None;
        for i in 0..=all.len() {
            let on = i < all.len() && is(i);
            let at = all.get(i).unwrap_or(last).at;
            match (begun, on) {
                (None, true) => begun = Some(at),
                (Some(b), false) => {
                    if at - b >= least {
                        found.push((b, at));
                    }
                    begun = None;
                }
                _ => {}
            }
        }
        found
    };
    out.black = spans(&|i| all[i].bright() < 6.0, 0.05);
    out.still = spans(&|i| step.get(i).is_some_and(|s| *s < 0.05), 1.5);
    for s in 0..=(last.at.floor() as usize) {
        let own = all.iter().zip(&step).filter(|(a, _)| a.at as usize == s);
        let own: Vec<f64> = own.map(|(_, d)| *d).collect();
        let mean = own.iter().sum::<f64>() / own.len().max(1) as f64;
        out.motion.push((mean / 1.6).min(9.0) as u8);
    }
    out
}

fn stamp(s: f64) -> String {
    match s >= 60.0 {
        true => format!("{}:{:04.1}", (s / 60.0) as u64, s % 60.0),
        false => format!("{s:.2}"),
    }
}

fn spans(all: &[(f64, f64)]) -> String {
    let each = all
        .iter()
        .take(40)
        .map(|(a, b)| format!("{}-{}", stamp(*a), stamp(*b)));
    let mut out = each.collect::<Vec<_>>().join(", ");
    if all.len() > 40 {
        out += &format!(" and {} more", all.len() - 40);
    }
    out
}

/// Laporan suaranya buat model.
pub fn hear_report(h: &Heard) -> String {
    let mut out = vec![];
    if h.loud.iter().all(|l| *l < -58.0) {
        return "Sound: silent.".into();
    }
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
    let clipped = match h.peak > -0.3 {
        true => ", too loud: it clips",
        false => "",
    };
    out.push(format!(
        "Sound: {:.1} s, average {:.0} dB, peak {:.1} dB{clipped}.",
        h.long,
        mean(&h.loud),
        h.peak
    ));
    let slices = h.loud.len().div_ceil(40).max(1);
    let line: Vec<String> = h
        .loud
        .chunks(slices)
        .map(|c| format!("{:.0}", mean(c)))
        .collect();
    out.push(format!(
        "Loudness in dB, one value per {:.1} s: {}",
        slices as f64 / 10.0,
        line.join(" ")
    ));
    match h.quiet.is_empty() {
        true => out.push("No silent parts.".into()),
        false => out.push(format!("Silent parts: {}", spans(&h.quiet))),
    }
    if let Some(bpm) = h.bpm {
        let first: Vec<String> = h.beats.iter().take(64).map(|b| format!("{b:.2}")).collect();
        out.push(format!(
            "Music: {bpm} beats per minute, one beat every {:.3} s. Beats at: {}{}",
            60.0 / bpm,
            first.join(" "),
            match h.beats.len() > 64 {
                true => " and so on at the same pace",
                false => "",
            }
        ));
    }
    out.join("\n")
}

/// Laporan gambarnya buat model.
pub fn see_report(s: &Seen) -> String {
    let mut out = vec![];
    match s.cuts.is_empty() {
        true => out.push("Cuts: none, it is one continuous shot.".into()),
        false => {
            let each: Vec<String> = s.cuts.iter().take(80).map(|c| stamp(*c)).collect();
            out.push(format!("Cuts at: {}", each.join(", ")));
        }
    }
    if !s.black.is_empty() {
        out.push(format!("Black picture: {}", spans(&s.black)));
    }
    if !s.still.is_empty() {
        out.push(format!("Frozen picture: {}", spans(&s.still)));
    }
    let slices = s.motion.len().div_ceil(60).max(1);
    let line: Vec<String> = s
        .motion
        .chunks(slices)
        .map(|c| c.iter().max().copied().unwrap_or(0).to_string())
        .collect();
    out.push(format!(
        "Movement from 0 calm to 9 wild, one value per {slices} s: {}",
        line.join(" ")
    ));
    out.join("\n")
}

/// Gambar-gambarnya ditaruh berjejer di satu lembar. Tiap gambar sama besar, tiga byte per piksel.
/// Yang keluar: piksel empat byte, lebar, dan tinggi. Nomor kotaknya mulai dari 1.
pub fn sheet(frames: &[Vec<u8>], w: usize, h: usize, across: usize) -> (Vec<u8>, usize, usize) {
    const GAP: usize = 4;
    let across = across.min(frames.len()).max(1);
    let down = frames.len().div_ceil(across);
    let (wide, tall) = (across * (w + GAP) - GAP, down * (h + GAP) - GAP);
    let mut out = vec![0u8; wide * tall * 4];
    out.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    for (i, f) in frames.iter().enumerate() {
        let (x0, y0) = ((i % across) * (w + GAP), (i / across) * (h + GAP));
        for y in 0..h {
            for x in 0..w {
                let from = (y * w + x) * 3;
                let to = ((y0 + y) * wide + x0 + x) * 4;
                if let Some(p) = f.get(from..from + 3) {
                    out[to..to + 3].copy_from_slice(p);
                }
            }
        }

        let corner = [x0 as i32 / 2, y0 as i32 / 2 + 7, 0, 0];
        crate::picture::tag(&mut out, wide * 4, 4, 0, 2, corner, i + 1);
    }
    (out, wide, tall)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rand(u64);
    impl Rand {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
        }
    }

    /// Lagu buatan: kick tiap ketukan, hihat di tengahnya, sama nada panjang yang terus bunyi.
    fn song(bpm: f64, first: f64, long: f64, noise: f32) -> (Vec<f32>, Vec<f64>) {
        let rate = 16000.0;
        let mut r = Rand(7);
        let mut out: Vec<f32> = (0..(long * rate) as usize)
            .map(|i| {
                let t = i as f64 / rate;
                (0.12 * (t * 220.0 * std::f64::consts::TAU).sin()) as f32 + noise * r.next()
            })
            .collect();
        let gap = 60.0 / bpm;
        let mut at = first;
        let mut true_beats = vec![];
        while at < long {
            true_beats.push(at);
            for (when, hz, vol, len) in
                [(at, 70.0, 0.7, 0.12), (at + gap / 2.0, 5000.0, 0.15, 0.03)]
            {
                for k in 0..(len * rate) as usize {
                    let t = k as f64 / rate;
                    if let Some(s) = out.get_mut((when * rate) as usize + k) {
                        let v =
                            (t * hz * std::f64::consts::TAU).sin() * vol * (-t / (len / 4.0)).exp();
                        *s += v as f32;
                    }
                }
            }
            at += gap;
        }
        (out, true_beats)
    }

    #[test]
    fn beats_are_found_where_they_really_are() {
        for (bpm, first, noise) in [
            (120.0, 0.3, 0.02),
            (92.0, 0.11, 0.05),
            (128.0, 0.47, 0.08),
            (140.0, 0.2, 0.03),
            (75.0, 0.6, 0.04),
        ] {
            let (pcm, real) = song(bpm, first, 40.0, noise);
            let h = hear(&pcm, 16000);
            let got = h.bpm.unwrap_or_default();
            assert!((got - bpm).abs() < 0.6, "{bpm} kebaca {got}");
            let near = real
                .iter()
                .filter(|r| h.beats.iter().any(|b| (b - *r).abs() < 0.04));
            let hit = near.count() as f64 / real.len() as f64;
            assert!(hit > 0.93, "{bpm}: cuma {hit} yang kena");
            assert!(h.beats.len() <= real.len() + 3);
        }
    }

    #[test]
    fn speech_has_no_beat_but_has_pauses() {
        // Orang ngomong: suku kata acak, dengan jeda dua detik di detik ke-5.
        let mut r = Rand(3);
        let rate = 16000;
        let mut pcm = vec![0.0f32; rate * 12];
        let mut at = 0.2;
        while at < 11.5 {
            let len = 0.09 + 0.12 * f64::from(r.next().abs());
            if !(4.8..7.0).contains(&at) {
                for k in 0..(len * rate as f64) as usize {
                    let t = k as f64 / rate as f64;
                    let shape = (t / len * std::f64::consts::PI).sin();
                    pcm[(at * rate as f64) as usize + k] = (0.3 * shape * (t * 900.0).sin()) as f32;
                }
            }
            at += len + 0.03 + 0.25 * f64::from(r.next().abs());
        }
        let h = hear(&pcm, rate as u32);
        assert_eq!(h.bpm, None);
        let pause = h
            .quiet
            .iter()
            .find(|q| q.1 - q.0 > 1.5)
            .expect("jedanya ketemu");
        assert!(
            (4.5..5.6).contains(&pause.0) && (6.4..7.6).contains(&pause.1),
            "{pause:?}"
        );
        assert!(hear_report(&h).contains("Silent parts"));
        assert!(hear_report(&hear(&vec![0.0; 16000], 16000)).contains("silent"));
    }

    #[test]
    fn cuts_black_and_frozen_parts_are_seen() {
        let mut r = Rand(11);
        let mut all = vec![];
        for i in 0..120 {
            let at = f64::from(i) * 0.1;
            let shot = [(40, 90, 200), (210, 140, 40), (0, 0, 0), (60, 160, 80)][i as usize / 30];
            let px = (0..144)
                .flat_map(|k| {
                    let moving = shot != (0, 0, 0) && i < 90;
                    let wave = if moving && (k + i) % 16 < 4 { 40 } else { 0 };
                    let n = if moving { (r.next() * 3.0) as i32 } else { 0 };
                    [shot.0, shot.1, shot.2].map(|c: i32| (c + wave + n).clamp(0, 255) as u8)
                })
                .collect();
            all.push(Still { at, px });
        }
        let s = see(&all);
        assert_eq!(s.cuts.len(), 3, "{:?}", s.cuts);
        assert!((s.cuts[0] - 2.95).abs() < 0.06 && (s.cuts[1] - 5.95).abs() < 0.06);
        assert_eq!(s.black.len(), 1);
        assert!((s.black[0].0 - 6.0).abs() < 0.11 && (s.black[0].1 - 9.0).abs() < 0.11);
        assert!(s.still.iter().any(|f| f.0 >= 8.9), "{:?}", s.still);
        assert!(s.motion[1] > s.motion[10]);
        assert!(see_report(&s).starts_with("Cuts at: 2.95, 5.95"));
    }

    #[test]
    fn frames_are_laid_out_in_reading_order() {
        let frame = |c: u8| vec![c; 40 * 24 * 3];
        let (px, w, h) = sheet(&[frame(10), frame(120), frame(240)], 40, 24, 2);
        assert_eq!((w, h, px.len()), (84, 52, 84 * 52 * 4));
        let at = |x: usize, y: usize| px[(y * w + x) * 4];
        assert_eq!((at(39, 23), at(83, 23), at(39, 51)), (10, 120, 240));
    }
}
