//! The fast eye is wired directly to the hand. The model only decides the rules.

use super::hands::Held;
use super::*;
use crate::eyes::Eye;
use joki_core::aim::{Aim, Aimer, Pull};
use joki_core::reflex::{Band, Deed, Do, Reflex};

/// From the decision until the app feels the click, plus the time the app takes to draw before the
/// picture appears on screen, in milliseconds. It starts from sizes measured on a real Mac, and
/// after that follows what is measured on this Mac.
static HAND: AtomicU64 = AtomicU64::new(46);

fn hand() -> f64 {
    HAND.load(Ordering::Relaxed) as f64
}

fn measured(lag: Option<f64>) {
    if let Some(l) = lag.filter(|l| (5.0..150.0).contains(l)) {
        HAND.store(((hand() + l) / 2.0).round() as u64, Ordering::Relaxed);
    }
}

/// While this is alive, macOS prioritises this thread and does not delay waking it to save battery.
struct Alert;

extern "C" {
    fn pthread_set_qos_class_self_np(class: u32, priority: i32) -> i32;
}

impl Alert {
    fn new() -> Self {
        // QOS_CLASS_USER_INTERACTIVE
        unsafe { pthread_set_qos_class_self_np(0x21, 0) };
        Self
    }
}

impl Drop for Alert {
    fn drop(&mut self) {
        // QOS_CLASS_DEFAULT
        unsafe { pthread_set_qos_class_self_np(0x15, 0) };
    }
}

/// Sleep that wakes up exactly on time. `sleep` alone tends to overshoot by a few milliseconds.
fn exactly(ms: f64) {
    let end = Instant::now() + Duration::from_secs_f64(ms.max(0.0) / 1000.0);
    if ms > 2.5 {
        std::thread::sleep(Duration::from_secs_f64((ms - 2.5) / 1000.0));
    }
    while Instant::now() < end {
        std::hint::spin_loop();
    }
}

impl Mac {
    pub(super) fn reflex(&self, rule: &Reflex, cancel: &Cancel) -> Result<Effect, String> {
        let _alert = Alert::new();
        self.still_front()?;
        let area = (*self.window.borrow()).ok_or("no active window")?;
        let eye = Eye::open(area)?;
        let mut shot = eye
            .next(0, Duration::from_secs(2))
            .ok_or("the screen did not send a picture")?;
        if rule.act == Do::Aim {
            return self.aim(rule, &eye, cancel);
        }
        let mut band = Band::new(rule, &shot.frame())?;
        self.yield_mouse(cancel);
        let place = |p: [f64; 2]| self.at(p[0], p[1]).ok_or("no active window");
        let nap = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
        let mut held = Held::default();
        let begun = Instant::now();
        let most = Duration::from_millis(match rule.act {
            Do::Report => rule.ms.min(700),
            _ => rule.ms.max(200),
        });
        let mut checked = begun;
        let mut said = begun;
        let (mut lull, mut looked, mut over) = (joki_core::Lull::default(), begun, false);
        let mut path: Vec<[f64; 2]> = vec![];
        // What obeys the key, so it is clear which one is the player.
        let (mut agency, mut film) = (joki_core::Agency::default(), joki_core::Film::default());
        while begun.elapsed() < most && !band.finished() && !over {
            // `Dodge` knows by itself when the round is over, and then starts again.
            let watch = most.as_secs() > 8 && rule.act != Do::Dodge;
            if watch && looked.elapsed() > Duration::from_millis(500) {
                looked = Instant::now();
                let f = shot.frame();
                over = lull.is_over(joki_core::Picture::new(f.px, f.w, f.h, f.row, 4, 0, 4));
            }
            if cancel.is_cancelled() {
                return Err("stopped by the user".into());
            }
            if checked.elapsed() > Duration::from_millis(200) {
                checked = Instant::now();
                self.still_front()?;
                if user_is_moving() {
                    return Err("the user took the mouse, so everything was let go".into());
                }
            }
            let next = eye.next(shot.id, Duration::from_millis(12));
            let new = next.is_some() || band.runs[0].frames == 0;
            if let Some(next) = next {
                shot = next;
            }
            let now = begun.elapsed().as_secs_f64() * 1000.0;
            // A still screen does not send new frames, so its age is not counted continuously.
            let age = shot.age().min(120.0);
            if new && !rule.keys.is_empty() && most.as_secs() > 4 {
                let f = shot.frame();
                let small = joki_core::Picture::new(f.px, f.w, f.h, f.row, 4, 0, 4);
                film.frame(now - age, &f, &small);
                agency.frame(now - age, small);
            }
            for d in band.step(&shot.frame(), now, age, hand(), new) {
                match d {
                    Deed::Click(p) => {
                        let at = place(p)?;
                        self.show(Show::Click { x: at.x, y: at.y });
                        held.down(at, false);
                        nap(14);
                        held.up(at);
                    }
                    Deed::Go(p, hold) => {
                        let at = place(p)?;
                        match (hold, held.is_down()) {
                            (true, false) => held.down(at, false),
                            (true, true) => held.drag(at),
                            (false, _) => held.hover(at),
                        }
                    }
                    Deed::Nap(ms) => exactly(ms),
                    Deed::Key(k, down) => {
                        if down && k == rule.keys.trim().to_lowercase() {
                            agency.press(now);
                            film.press(now);
                        }
                        held.key(&k, down);
                    }
                }
            }
            let run = &band.runs[0];
            if let Some(b) = run.blobs.first() {
                path.push(b.at);
            }
            if said.elapsed() > Duration::from_millis(250) {
                said = Instant::now();
                self.show(Show::Say {
                    text: match run.hits {
                        0 => t("Ngawasin", "Watching").into(),
                        n => tr!("{n} kena", "{n} hits"),
                    },
                });
            }
        }
        drop(held);
        let run = &band.runs[0];
        measured(run.lag());
        let took = begun.elapsed().as_secs_f64().max(0.001);
        let mut effect = Effect::sure(format!(
            "{}{}",
            band.told(took),
            match over {
                true => ", then stopped by itself because everything stopped moving: the round is probably over",
                false => "",
            }
        ));
        if let Some(yours) = agency.told(&rule.keys) {
            effect.note += &format!(". {yours}");
        }
        if let Some((px, w, h, about)) = film.strip(&rule.keys) {
            effect.picture = crate::footage::jpeg(px, w, h);
            effect.about = about;
        }
        let blobs = run.blobs.iter().take(30).enumerate().map(|(i, b)| {
            format!(
                "{}. centre {:.1},{:.1} size {:.1}x{:.1}",
                i + 1,
                b.at[0],
                b.at[1],
                b.size[0],
                b.size[1]
            )
        });
        let spots: Vec<String> = blobs.collect();
        if rule.act == Do::Report || run.hits == 0 && rule.act != Do::Dodge {
            effect.output = match spots.is_empty() {
                true => "nothing like that is on the screen".into(),
                false => format!(
                    "where it is now, 0 to 1000, biggest first:\n{}",
                    spots.join("\n")
                ),
            };
        }
        effect.sure = run.seen > 0;
        Ok(effect)
    }

    /// Aims and releases, as many times as requested.
    fn aim(&self, rule: &Reflex, eye: &Eye, cancel: &Cancel) -> Result<Effect, String> {
        let place = |p: [f64; 2]| self.at(p[0], p[1]).ok_or("no active window");
        let mut shot = eye
            .next(0, Duration::from_secs(1))
            .ok_or("the screen did not send a picture")?;
        let goal = Aim::plan(rule, &shot.frame())?;
        self.yield_mouse(cancel);
        let mut held = Held::default();
        let begun = Instant::now();
        let ms = || begun.elapsed().as_secs_f64() * 1000.0;
        let (mut aimer, first) = Aimer::new(goal, &shot.frame(), ms());
        let mut todo = first;
        let mut told = vec![];
        let shots = rule.times.max(1);
        let mut checked = begun;
        let mut quiet = begun;
        for n in 1..=shots {
            loop {
                for p in std::mem::take(&mut todo) {
                    match p {
                        Pull::Down(p) => held.down(place(p)?, false),
                        Pull::Drag(p) => held.drag(place(p)?),
                        Pull::Up => held.up(mouse_position()),
                    }
                }
                if aimer.finished() {
                    break;
                }
                if cancel.is_cancelled() {
                    return Err("stopped by the user".into());
                }
                if checked.elapsed() > Duration::from_millis(200) {
                    checked = Instant::now();
                    self.still_front()?;
                    if user_is_moving() {
                        return Err("the user took the mouse, so everything was let go".into());
                    }
                }
                let age = match eye.next(shot.id, Duration::from_millis(40)) {
                    Some(new) => {
                        shot = new;
                        shot.age().min(200.0)
                    }
                    // The screen is still, so the last frame is still the current one.
                    None if quiet.elapsed() > Duration::from_millis(120) => 0.0,
                    None => continue,
                };
                quiet = Instant::now();
                todo = aimer.step(&shot.frame(), ms(), age, hand());
                #[cfg(feature = "e2e")]
                if aimer.lost() {
                    let f = shot.frame();
                    let px: Vec<u8> = (0..f.w * f.h)
                        .flat_map(|i| {
                            let at = i / f.w * f.row + i % f.w * 4;
                            [f.px[at], f.px[at + 1], f.px[at + 2], 255]
                        })
                        .collect();
                    if let Some(j) = crate::footage::jpeg(px, f.w, f.h) {
                        println!("HILANG {n} {:.0} {j}", ms());
                    }
                }
            }
            let (at, sight) = aimer.where_now();
            let sight = sight.map_or(String::new(), |s| format!("{:.0},{:.0}", s[0], s[1]));
            told.push(match (aimer.why, aimer.off) {
                (Some(why), _) => format!("shot {n}: let go because {why}"),
                (_, off) => format!(
                                        "shot {n}: let go with the sight at {sight} for a target at {:.0},{:.0}, about {:.1} off, {:.0} ms behind",
                    at[0],
                    at[1],
                    off.unwrap_or_default(),
                    aimer.lag().unwrap_or_default()
                ),
            });
            self.show(Show::Say {
                text: tr!("Tembakan {n}", "Shot {n}"),
            });
            if aimer.why.is_some() || n == shots {
                break;
            }
            // The arrow needs time to arrive and the bow to be ready again. We wait until the scene
            // is back to how it was before shooting, instead of guessing.
            pause(rule.every.max(900), cancel);
            let since = Instant::now();
            while !cancel.is_cancelled() && since.elapsed() < Duration::from_secs(9) {
                if let Some(new) = eye.next(shot.id, Duration::from_millis(120)) {
                    shot = new;
                }
                if aimer.is_ready(&shot.frame()) {
                    break;
                }
            }
            pause(350, cancel);
            if let Some(new) = eye.next(shot.id, Duration::from_millis(60)) {
                shot = new;
            }
            todo = aimer.again(&shot.frame(), ms());
        }
        measured(aimer.lag());
        #[cfg(feature = "e2e")]
        println!("bidikan {rule:?}\n{}", aimer.tale.join("\n"));
        let fine = aimer.why.is_none();
        // The result needs to be seen after the arrow has arrived.
        pause(900, cancel);
        let note = told.join("; ");
        Ok(if fine {
            Effect::sure(note)
        } else {
            Effect::unsure(note)
        })
    }
}
