//! Listening to and watching a file: the beats of the music, the silent parts, the image cuts, and
//! the dark parts. All of it is computed on the Mac, so the model edits from facts, not from
//! guesses.

/// What is heard in one file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    /// The length, in seconds.
    pub long: f64,
    /// The average loudness for every tenth of a second, in decibels. 0 is the loudest.
    pub loud: Vec<f32>,
    pub peak: f32,
    /// The silent parts: from which second to which second.
    pub quiet: Vec<(f64, f64)>,
    /// Beats per minute, if the music really has a beat.
    pub bpm: Option<f64>,
    pub beats: Vec<f64>,
}

/// The length of one time slice when looking for beats, in seconds.
const HOP: f64 = 0.01;

fn decibel(x: f32) -> f32 {
    20.0 * x.max(1e-5).log10()
}

/// When a new sound starts, per slice. Computed in three pitch ranges, so that a kick covered by
/// vocals is still detected.
fn onsets(pcm: &[f32], rate: f64) -> Vec<f32> {
    let size = (rate * HOP).round().max(1.0) as usize;
    // A one-pole filter at two pitch boundaries.
    let coef = |hz: f64| (1.0 - (-std::f64::consts::TAU * hz / rate).exp()) as f32;
    let (a, b) = (coef(160.0), coef(1800.0));
    let (mut low, mut mid) = (0.0f32, 0.0f32);
    let mut power = vec![];
    for part in pcm.chunks(size) {
        let mut sum = [0.0f32; 3];
        for x in part {
            low += a * (x - low);
            mid += b * (x - mid);
            for (s, v) in sum.iter_mut().zip([low, mid - low, x - mid]) {
                *s += v * v;
            }
        }
        power.push(sum.map(|s| s / part.len() as f32));
    }
    // Two tones played together beat against each other, and the beating is easily mistaken for a
    // beat. Averaged over five slices, a beating that fast disappears.
    const SOFT: [f32; 5] = [1.0, 2.0, 3.0, 2.0, 1.0];
    let mut last = [0.0f32; 3];
    let mut out: Vec<f32> = (0..power.len())
        .map(|i| {
            let mut now = [0.0f32; 3];
            for (k, w) in SOFT.iter().enumerate() {
                let j = (i + k).saturating_sub(2).min(power.len() - 1);
                for (n, p) in now.iter_mut().zip(power[j]) {
                    *n += w * p / 9.0;
                }
            }
            let now = now.map(|e| (1.0 + 4000.0 * e.sqrt()).ln());
            let rise = now.iter().zip(last).map(|(n, l)| (n - l).max(0.0)).sum();
            last = now;
            rise
        })
        .collect();
    if let Some(first) = out.first_mut() {
        *first = 0.0;
    }
    // Counts the spike above its surroundings.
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

/// The distance between beats in slices, if it really repeats.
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
            // A comfortable tempo is around 120. Anything far from that has to be clearer.
            let far = (l as f64 / 50.0).log2();
            (near(l) + 0.5 * near(2 * l)) * (-0.5 * (far / 0.9).powi(2)).exp()
        };
        worth(*x).total_cmp(&worth(*y))
    })?;
    if near(best) < mean * 2.2 {
        return None;
    }
    // Refined to a fraction of a slice using its multiples, so it does not drift in long songs.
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

/// The position of each beat: the one that hits the most new sounds, with an even spacing.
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

/// Listen to one file, one channel.
pub fn hear(pcm: &[f32], rate: u32) -> Heard {
    let rate = f64::from(rate.max(1));
    let long = pcm.len() as f64 / rate;
    let tenth = (rate / 10.0) as usize;
    let loud: Vec<f32> = pcm
        .chunks(tenth.max(1))
        .map(|c| decibel((c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()))
        .collect();
    let peak = decibel(pcm.iter().fold(0.0f32, |m, x| m.max(x.abs())));
    // Silence is relative: a recording in a noisy room still has pauses.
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

/// One small frame from the video, three bytes per pixel.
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

    /// How widely the light and dark are spread.
    fn contrast(&self) -> f64 {
        let light: Vec<f64> = self
            .px
            .chunks(3)
            .map(|p| p.iter().map(|v| f64::from(*v)).sum::<f64>() / p.len() as f64)
            .collect();
        let n = light.len().max(1) as f64;
        let mean = light.iter().sum::<f64>() / n;
        (light.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt()
    }

    fn from(&self, other: &Still) -> f64 {
        let pairs = self.px.iter().zip(&other.px);
        let sum: u64 = pairs.map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        sum as f64 / self.px.len().max(1) as f64
    }
}

/// What is visible in the video.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// The seconds where the picture changes scene.
    pub cuts: Vec<f64>,
    /// Slow changes: dissolve, slide, or other transitions. Detected when each frame is read.
    pub fades: Vec<(f64, f64)>,
    /// The completely black parts.
    pub black: Vec<(f64, f64)>,
    /// The parts where the picture does not move at all.
    pub still: Vec<(f64, f64)>,
    /// How busy the movement is in each second, 0 to 9.
    pub motion: Vec<u8>,
}

/// A transition is several consecutive frames that change a lot, between two calm parts. The jumps
/// inside it are not separate cuts.
fn soft(all: &[Still], step: &[f64], out: &mut Seen) {
    let mid = |v: &[f64]| {
        let mut v = v.to_vec();
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    };
    let mut i = 0;
    while i < step.len() {
        if step[i] < 4.0 {
            i += 1;
            continue;
        }
        // A single identical frame in the middle does not break it.
        let mut end = i;
        while end < step.len() && (step[end] >= 4.0 || step.get(end + 1).is_some_and(|s| *s >= 4.0))
        {
            end += 1;
        }
        let run = &step[i..end];
        let (before, after) = (
            &step[i.saturating_sub(8)..i],
            &step[end..(end + 8).min(step.len())],
        );
        let whole = run.iter().sum::<f64>();
        let sharp = run.iter().copied().fold(0.0, f64::max);
        let quiet = mid(before).max(mid(after)) * 2.0 < mid(run);
        let (from, to) = (all[i].at, all[end.min(all.len() - 1)].at);
        // A real cut is much sharper than the frames around it.
        let even = sharp < (mid(run) * 2.6).min(40.0);
        if run.len() >= 4 && to - from < 1.6 && whole > 36.0 && even && quiet {
            out.cuts.retain(|c| *c < from - 0.02 || *c > to + 0.02);
            out.fades.push((from, to));
        }
        i = end + 1;
    }
    // Several close jumps in the same direction are one choppy change, for example a fading image.
    // A flash is different: it does not resemble the content before or after.
    let place = |t: f64| all.partition_point(|s| s.at < t - 1e-6).min(all.len() - 1);
    let mut cuts: Vec<(f64, f64)> = vec![];
    for c in std::mem::take(&mut out.cuts) {
        if let Some((from, to)) = cuts.last_mut().filter(|l| c - l.1 < 0.3) {
            let (a, b, z) = (place(*from).saturating_sub(1), place(*to), place(c));
            let through = all[b].from(&all[a]) + all[z].from(&all[(b + z) / 2]);
            if through < all[z].from(&all[a]) * 1.3 {
                (*from, *to) = (*from, c);
                continue;
            }
        }
        cuts.push((c, c));
    }
    for (a, b) in cuts {
        match a == b {
            true => out.cuts.push(a),
            false => out.fades.push((a, b)),
        }
    }
    out.fades.sort_by(|a, b| a.0.total_cmp(&b.0));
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
            // If each frame is read, the cut is exactly at the first frame of the new scene.
            let (a, b) = (all[i].at, all[i + 1].at);
            out.cuts.push(if b - a < 0.06 { b } else { (a + b) / 2.0 });
        }
    }
    if all[all.len().min(12) - 1].at - all[0].at < 0.6 && all.len() > 24 {
        soft(all, &step, &mut out);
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

/// The height of the black bars at the top and bottom, and the width at the left and right, 0 to 1.
/// `w` = the width of the frame.
fn bars(all: &[&Still], w: usize) -> (f64, f64) {
    let h = all.first().map_or(0, |s| s.px.len() / 3 / w.max(1));
    if h == 0 {
        return (0.0, 0.0);
    }
    let dark = |x: usize, y: usize| {
        let i = (y * w + x) * 3;
        all.iter()
            .all(|s| s.px.get(i..i + 3).is_none_or(|p| p.iter().all(|v| *v < 14)))
    };
    let row = |y: usize| (0..w).all(|x| dark(x, y));
    let col = |x: usize| (0..h).all(|y| dark(x, y));
    let top = (0..h).take_while(|y| row(*y)).count();
    let low = (0..h).rev().take_while(|y| row(*y)).count();
    let left = (0..w).take_while(|x| col(*x)).count();
    let right = (0..w).rev().take_while(|x| col(*x)).count();
    // Everything being dark means the scene is simply dark, not bars.
    match top == h {
        true => (0.0, 0.0),
        false => (
            top.min(low) as f64 * 2.0 / h as f64,
            left.min(right) as f64 * 2.0 / w as f64,
        ),
    }
}

/// Black bars across the whole recording, plus how much it must be enlarged to fill the screen.
pub fn letterbox(all: &[Still], w: usize) -> Option<String> {
    let (up, side) = bars(&all.iter().collect::<Vec<_>>(), w);
    let part = up.max(side);
    let which = if up >= side { "height" } else { "width" };
    (part > 0.12).then(|| {
        format!(
            "Black bars cover {:.0}% of its {which} from start to end. To fill the frame, enlarge \
             it to about {:.0}%.",
            part * 100.0,
            100.0 / (1.0 - part)
        )
    })
}

/// The opening sentence of the list of things that still have to be fixed.
pub const FIX: &str = "If this is your own edit, fix these before you call it finished:";

/// What usually makes an edit look amateur, measured from the result: flashes, cuts that miss the
/// beat, frames that stay still too long, and frames that keep changing. `w` = the width of the
/// small frame.
pub fn flaws(all: &[Still], w: usize, seen: &Seen, heard: Option<&Heard>) -> Vec<String> {
    let (Some(first), Some(last)) = (all.first(), all.last()) else {
        return vec![];
    };
    let mut turns = seen.cuts.clone();
    turns.extend(seen.fades.iter().map(|(a, b)| (a + b) / 2.0));
    turns.sort_by(f64::total_cmp);
    // Raw footage is not judged.
    if turns.len() < 3 {
        return vec![];
    }
    let mut out = vec![];
    let mut edge = vec![first.at];
    edge.extend(&turns);
    edge.push(last.at);
    let shots: Vec<(f64, f64)> = edge.windows(2).map(|w| (w[0], w[1])).collect();
    let inside = |(a, b): (f64, f64)| -> Vec<&Still> {
        all.iter().filter(|s| s.at >= a && s.at < b).collect()
    };
    let flash: Vec<_> = shots.iter().filter(|(a, b)| b - a < 0.3).copied().collect();
    if !flash.is_empty() {
        out.push(format!(
            "flashes, leftovers of a cut that are only a few frames long: {}",
            spans(&flash)
        ));
    }
    if let Some(beats) = heard.map(|h| &h.beats).filter(|b| b.len() > 8) {
        let off = seen.cuts.iter().filter_map(|c| {
            let near = beats
                .iter()
                .min_by(|a, b| (*a - c).abs().total_cmp(&(*b - c).abs()))?;
            ((near - c).abs() > 0.07).then(|| format!("{} (beat {})", stamp(*c), stamp(*near)))
        });
        let off: Vec<String> = off.take(12).collect();
        if !off.is_empty() {
            out.push(format!("cuts that miss the beat: {}", off.join(", ")));
        }
    }
    let calm = shots.iter().filter(|(a, b)| {
        let own = inside((*a, *b));
        // Compared every third of a second, so that even slow movement counts.
        let every = (own.len() as f64 / (b - a) / 3.0).round().max(1.0) as usize;
        let own: Vec<_> = own.into_iter().step_by(every).collect();
        let mut moves: Vec<f64> = own.windows(2).map(|w| w[1].from(w[0])).collect();
        moves.sort_by(f64::total_cmp);
        b - a > 1.7 && moves.get(moves.len() / 2).is_some_and(|m| *m < CALM)
    });
    let calm: Vec<_> = calm.copied().collect();
    if !calm.is_empty() {
        out.push(format!(
            "long shots where almost nothing moves: {}",
            spans(&calm)
        ));
    }
    // One that is much longer than the others drags the tempo down, even if the picture moves.
    let mut lengths: Vec<f64> = shots
        .iter()
        .map(|(a, b)| b - a)
        .filter(|l| *l >= 0.3)
        .collect();
    lengths.sort_by(f64::total_cmp);
    let usual = lengths.get(lengths.len() / 2).copied().unwrap_or(0.0);
    let slow: Vec<_> = shots
        .iter()
        .filter(|(a, b)| lengths.len() > 5 && b - a > (usual * 2.4).max(2.6) && *b < last.at - 0.1)
        .copied()
        .collect();
    if !slow.is_empty() {
        out.push(format!(
            "shots much longer than the rest ({usual:.1} s is usual here), they stall the pace: {}",
            spans(&slow)
        ));
    }
    let murky = shots.iter().filter(|s| {
        s.1 - s.0 >= 0.3 && {
            let own = inside(**s);
            let half = |mut v: Vec<f64>| {
                v.sort_by(f64::total_cmp);
                v.get(v.len() / 2).copied().unwrap_or(99.0)
            };
            half(own.iter().map(|f| f.contrast()).collect()) < 13.0
                || half(own.iter().map(|f| f.bright()).collect()) < 30.0
        }
    });
    let murky: Vec<_> = murky.copied().collect();
    if !murky.is_empty() {
        out.push(format!(
            "pictures too flat or dark to read at a glance, pick a clearer moment: {}",
            spans(&murky)
        ));
    }
    if let Some(h) = heard.filter(|h| h.peak > -0.3) {
        out.push(format!(
            "the sound clips at {:.1} dB, turn it down until the peak is about -1 dB",
            h.peak
        ));
    }
    let frame: Vec<(f64, f64)> = shots.iter().map(|s| bars(&inside(*s), w)).collect();
    let barred = |b: &(f64, f64)| b.0 > 0.12 || b.1 > 0.12;
    let with: Vec<_> = shots
        .iter()
        .zip(&frame)
        .filter(|((a, b), f)| b - a >= 0.3 && barred(f))
        .map(|(s, _)| *s)
        .collect();
    let without = shots
        .iter()
        .zip(&frame)
        .any(|((a, b), f)| b - a >= 0.3 && !barred(f));
    if !with.is_empty() && without {
        out.push(format!(
            "black bars in some shots and none in the others, enlarge these until they fill the \
             frame: {}",
            spans(&with)
        ));
    }
    if !seen.black.is_empty() {
        out.push(format!("black picture: {}", spans(&seen.black)));
    }
    out
}

/// The average difference between frames that is still considered still.
const CALM: f64 = 2.0;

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

/// The report of the sound for the model.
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

/// The report of the picture for the model.
pub fn see_report(s: &Seen) -> String {
    let mut out = vec![];
    match s.cuts.is_empty() {
        true => out.push("Cuts: none, it is one continuous shot.".into()),
        false => {
            let each: Vec<String> = s.cuts.iter().take(80).map(|c| stamp(*c)).collect();
            out.push(format!("Cuts at: {}", each.join(", ")));
        }
    }
    if !s.fades.is_empty() {
        out.push(format!("Soft transitions: {}", spans(&s.fades)));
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

/// The frames are placed side by side on one sheet. Every frame is the same size, three bytes per
/// pixel. What comes out: pixels of four bytes, the width, and the height. Cell numbers start from
/// 1.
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

    /// An artificial song: a kick on every beat, a hi-hat in between, and a long tone that keeps
    /// sounding.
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

    /// A simple electronic song: a short kick, a hiss in between, and a chord that keeps flowing.
    /// `skip`: cut from which second.
    fn loop_music(gap: f64, skip: f64, long: f64) -> (Vec<f32>, Vec<f64>) {
        let mut r = Rand(5);
        let turn = std::f64::consts::TAU;
        let pcm = (0..(long * 16000.0) as usize).map(|i| {
            let t = i as f64 / 16000.0 + skip;
            let kick = 0.55 * (turn * 62.0 * t).sin() * (-22.0 * (t % gap)).exp();
            let hat = 0.06 * f64::from(r.next()) * (-60.0 * ((t + gap / 2.0) % gap)).exp();
            let chord: f64 = [220.0, 277.2, 329.6]
                .iter()
                .map(|hz| (turn * hz * t).sin())
                .sum();
            let swell = 0.6 + 0.4 * (turn * t / 4.8).sin();
            let edge = (i as f64 / 16000.0).min(long - i as f64 / 16000.0).min(1.0);
            ((kick + hat + 0.09 * chord * swell) * edge) as f32
        });
        let first = (skip / gap).ceil() as usize;
        let beats = (first..)
            .map(|k| k as f64 * gap - skip)
            .take_while(|b| *b < long);
        (pcm.collect(), beats.collect())
    }

    /// Export result: the music is cut from anywhere, only a dozen seconds, and fades at the end. A
    /// mistake here makes a cut that is already right get told to shift.
    #[test]
    fn a_short_cut_of_music_keeps_its_beats() {
        let mut bad = vec![];
        for gap in [0.6, 0.5, 0.4615, 0.52, 0.66] {
            for k in 0..14 {
                let (pcm, real) = loop_music(gap, 0.0137 * f64::from(k), 15.0);
                let h = hear(&pcm, 16000);
                let inner: Vec<f64> = real.into_iter().filter(|b| *b > 1.0 && *b < 14.0).collect();
                let lost = |r: &&f64| h.beats.iter().all(|b| (b - **r).abs() > 0.045);
                let off = inner.iter().filter(lost).count();
                if off > 0 || h.beats.len() as f64 > 15.0 / gap + 3.0 {
                    bad.push((gap, k, h.bpm, off));
                }
            }
        }
        assert!(bad.is_empty(), "{} dari 70: {bad:?}", bad.len());
    }

    #[test]
    fn speech_has_no_beat_but_has_pauses() {
        // People talking: random syllables, with a two-second pause at second 5.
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

    /// An edit at 30 frames per second: a still scene wobbles slightly, one flash of two frames,
    /// one dissolve, one cut that misses, and one long scene that does not move.
    #[test]
    fn a_sloppy_edit_is_called_out() {
        let look = |scene: usize, i: usize| -> Vec<u8> {
            let own = [40u8, 150, 230, 90, 200, 60][scene];
            let sway = if scene == 4 {
                0
            } else {
                (i as i32 % 40 - 20).unsigned_abs() as u8
            };
            (0..32 * 18 * 3)
                .map(|k| {
                    let y = k / 96;
                    let dark = scene == 0 && (y < 2 || y > 15);
                    let wave = (k / 3 % 8) as u8 * 3;
                    if dark {
                        0
                    } else {
                        own.wrapping_add(wave).saturating_add(sway)
                    }
                })
                .collect()
        };
        // The start second of each scene. Number 2 is only two frames.
        let plan = [(0, 0), (60, 1), (120, 2), (122, 3), (186, 4), (276, 5)];
        let mut all = vec![];
        for i in 0..330usize {
            let (from, scene) = *plan.iter().rfind(|(f, _)| i >= *f).unwrap();
            let mut px = look(scene, i);
            if scene == 5 && i - from < 10 {
                let mix = (i - from + 1) as f64 / 11.0;
                let old = look(4, i);
                let blend =
                    |(a, b): (&u8, u8)| (f64::from(*a) * mix + f64::from(b) * (1.0 - mix)) as u8;
                px = px.iter().zip(old).map(blend).collect();
            }
            all.push(Still {
                at: i as f64 / 30.0,
                px,
            });
        }
        let seen = see(&all);
        assert_eq!(seen.fades.len(), 1, "{seen:?}");
        assert_eq!(seen.cuts.len(), 4, "{seen:?}");
        let heard = Heard {
            beats: (0..30).map(|b| f64::from(b) * 0.5).collect(),
            ..Default::default()
        };
        let all = flaws(&all, 32, &seen, Some(&heard)).join("\n");
        assert!(all.contains("only a few frames long: 4.00-4.07"), "{all}");
        assert!(all.contains("6.20 (beat 6.00)"), "{all}");
        assert!(!all.contains("2.00 (beat"), "{all}");
        assert!(all.contains("almost nothing moves: 6.20-9."), "{all}");
        assert!(all.contains("fill the frame: 0.00-2.00"), "{all}");
        let wide: Vec<Still> = (0..60)
            .map(|i| Still {
                at: f64::from(i) / 30.0,
                px: look(0, i as usize),
            })
            .collect();
        let bars = letterbox(&wide, 32).unwrap();
        assert!(
            bars.contains("22% of its height") && bars.contains("about 129%"),
            "{bars}"
        );
        // Raw footage is not commented on.
        let raw = Seen {
            cuts: vec![2.0],
            ..Default::default()
        };
        assert!(flaws(&[Still::default()], 32, &raw, None).is_empty());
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
