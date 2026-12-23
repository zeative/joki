//! Several hands at once: a key held, a joystick pushed, and another point tapped, all with their
//! own timing. Only the schedule is here. The actual pressing is in the app.

use serde::{Deserialize, Serialize};

type Point = [f64; 2];

/// One hand.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hand {
    /// Keys pressed together, for example "shift+w".
    pub keys: String,
    /// The points passed through, 0 to 1000. One point means a tap, more means a swipe.
    pub path: Vec<Point>,
    /// Its start, in milliseconds since the gesture began.
    pub at: u64,
    /// How long it is held or swiped.
    pub ms: u64,
    /// Stays at the last point before release, for the joystick.
    pub hold: u64,
    pub times: u32,
    /// The interval between repeats.
    pub every: u64,
    pub right: bool,
}

/// One event in the schedule.
#[derive(Clone, Debug, PartialEq)]
pub enum Beat {
    KeyDown(String),
    KeyUp(String),
    Down(Point, bool),
    Move(Point),
    Up(Point, bool),
    /// Pick this color in the app before the next stroke, as six hex digits.
    Color(String),
}

const TAP: u64 = 35;
const STEP: u64 = 16;
/// The limit of one gesture. A longer one is repeated in the next reply.
pub const LONGEST: u64 = 600_000;

impl Hand {
    fn long(&self) -> u64 {
        let least = match (self.path.len(), self.keys.is_empty()) {
            (0 | 1, _) => TAP,
            _ => 120,
        };
        self.ms.max(least) + self.hold
    }

    fn is_tap(&self) -> bool {
        self.path.len() == 1 && self.long() <= 150
    }

    /// The position after `t` milliseconds.
    fn spot(&self, t: u64) -> Point {
        let last = self.path[self.path.len() - 1];
        let move_for = self.long() - self.hold;
        if self.path.len() < 2 || t >= move_for {
            return last;
        }
        // The speed is even along the line, not per point.
        let gap = |a: &Point, b: &Point| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        let all: f64 = self.path.windows(2).map(|w| gap(&w[0], &w[1])).sum();
        let mut left = all * t as f64 / move_for as f64;
        for w in self.path.windows(2) {
            let d = gap(&w[0], &w[1]);
            if left <= d && d > 0.0 {
                let k = left / d;
                return [
                    w[0][0] + (w[1][0] - w[0][0]) * k,
                    w[0][1] + (w[1][1] - w[0][1]) * k,
                ];
            }
            left -= d;
        }
        last
    }
}

/// Every hand with its repeats is expanded.
fn spread(hands: &[Hand], times: u32) -> Vec<Hand> {
    let mut one = vec![];
    for h in hands
        .iter()
        .filter(|h| !h.path.is_empty() || !h.keys.trim().is_empty())
    {
        let every = if h.every > 0 { h.every } else { h.long() + 80 };
        for i in 0..u64::from(h.times.clamp(1, 1000)) {
            one.push(Hand {
                at: h.at + i * every.max(h.long() + 5),
                times: 1,
                ..h.clone()
            });
        }
    }
    let whole = one.iter().map(|h| h.at + h.long()).max().unwrap_or(0) + 60;
    let mut out = vec![];
    for i in 0..u64::from(times.clamp(1, 1000)) {
        out.extend(one.iter().map(|h| Hand {
            at: h.at + i * whole,
            ..h.clone()
        }));
    }
    out.retain(|h| h.at + h.long() <= LONGEST);
    out
}

/// The complete schedule, in time order.
///
/// The Mac has only one mouse. So a tap that falls in the middle of a held joystick is inserted:
/// the joystick is released briefly, that point is tapped, and then it is gripped again at the same
/// place. Two long swipes that collide are run in turn.
pub fn timeline(hands: &[Hand], times: u32) -> Vec<(u64, Beat)> {
    let all = spread(hands, times);
    let mut out: Vec<(u64, Beat)> = vec![];
    for h in all.iter().filter(|h| !h.keys.trim().is_empty()) {
        let keys: Vec<String> = h.keys.split('+').map(|k| k.trim().to_lowercase()).collect();
        for (i, k) in keys.iter().enumerate() {
            out.push((h.at + i as u64 * 2, Beat::KeyDown(k.clone())));
        }
        // A key that also moves the mouse is held until the swipe is finished.
        for (i, k) in keys.iter().rev().enumerate() {
            out.push((h.at + h.long() + i as u64 * 2, Beat::KeyUp(k.clone())));
        }
    }
    let mut taps: Vec<Hand> = vec![];
    let mut grips: Vec<Hand> = vec![];
    for h in all.into_iter().filter(|h| !h.path.is_empty()) {
        if h.is_tap() { &mut taps } else { &mut grips }.push(h);
    }
    grips.sort_by_key(|h| h.at);
    let mut free = 0;
    for h in &mut grips {
        h.at = h.at.max(free);
        free = h.at + h.long() + 20;
    }
    taps.sort_by_key(|h| h.at);
    let mut busy = 0;
    for h in &mut taps {
        h.at = h.at.max(busy);
        busy = h.at + h.long() + 12;
    }
    for h in &grips {
        let end = h.at + h.long();
        out.push((h.at, Beat::Down(h.path[0], h.right)));
        let mut inside = taps.iter().filter(|t| t.at > h.at && t.at < end).peekable();
        let mut t = h.at + STEP;
        while t < end {
            if let Some(tap) = inside.next_if(|x| x.at <= t) {
                let here = h.spot(t - h.at);
                out.push((t, Beat::Up(here, h.right)));
                out.push((t + 2, Beat::Down(tap.path[0], tap.right)));
                out.push((t + 2 + tap.long(), Beat::Up(tap.path[0], tap.right)));
                // The joystick is gripped from its center, and only then pushed again.
                let back = t + tap.long() + 6;
                out.push((back, Beat::Down(h.path[0], h.right)));
                out.push((back + 6, Beat::Move(h.spot(back + 6 - h.at))));
                t = back + 6 + STEP;
                continue;
            }
            out.push((t, Beat::Move(h.spot(t - h.at))));
            t += STEP;
        }
        let end = end.max(t.saturating_sub(STEP));
        out.push((end, Beat::Up(h.spot(h.long()), h.right)));
    }
    let gripped = |t: u64| grips.iter().any(|h| t > h.at && t < h.at + h.long());
    for h in taps.iter().filter(|h| !gripped(h.at)) {
        out.push((h.at, Beat::Down(h.path[0], h.right)));
        out.push((h.at + h.long(), Beat::Up(h.path[0], h.right)));
    }
    out.sort_by_key(|b| b.0);
    out
}

/// The joystick direction from a word or degrees. Zero means right, 90 means up.
pub fn degrees(way: &str) -> Option<f64> {
    let w = way.to_lowercase().replace(['-', '_', ' '], "");
    if let Ok(n) = w.trim_end_matches('°').parse::<f64>() {
        return Some(n);
    }
    Some(match w.as_str() {
        "right" | "kanan" | "east" => 0.0,
        "upright" | "kananatas" | "northeast" => 45.0,
        "up" | "atas" | "maju" | "forward" | "north" => 90.0,
        "upleft" | "kiriatas" | "northwest" => 135.0,
        "left" | "kiri" | "west" => 180.0,
        "downleft" | "kiribawah" | "southwest" => 225.0,
        "down" | "bawah" | "mundur" | "back" | "south" => 270.0,
        "downright" | "kananbawah" | "southeast" => 315.0,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tap(x: f64, at: u64) -> Hand {
        Hand {
            path: vec![[x, 500.0]],
            at,
            ..Hand::default()
        }
    }

    /// Nothing is left pressed, and the mouse is never pressed twice.
    fn sound(beats: &[(u64, Beat)]) {
        let mut down = 0i32;
        let mut keys: Vec<&String> = vec![];
        for (_, b) in beats {
            match b {
                Beat::Down(..) => down += 1,
                Beat::Up(..) => down -= 1,
                Beat::KeyDown(k) => keys.push(k),
                Beat::KeyUp(k) => {
                    let i = keys
                        .iter()
                        .position(|x| *x == k)
                        .expect("released without being pressed");
                    keys.remove(i);
                }
                Beat::Move(_) => assert_eq!(down, 1),
                Beat::Color(_) => panic!("a gesture never picks a color"),
            }
            assert!((0..=1).contains(&down), "{beats:?}");
        }
        assert!(down == 0 && keys.is_empty());
        assert!(beats.windows(2).all(|w| w[0].0 <= w[1].0));
    }

    #[test]
    fn walking_and_shooting_at_the_same_time() {
        let walk = Hand {
            keys: "shift+w".into(),
            ms: 1000,
            ..Hand::default()
        };
        let fire = Hand {
            times: 3,
            every: 250,
            ..tap(700.0, 100)
        };
        let b = timeline(&[walk, fire], 1);
        sound(&b);
        assert_eq!(b[0].1, Beat::KeyDown("shift".into()));
        let up = b.iter().find(|x| x.1 == Beat::KeyUp("w".into())).unwrap().0;
        let taps: Vec<u64> = b
            .iter()
            .filter(|x| matches!(x.1, Beat::Down(..)))
            .map(|x| x.0)
            .collect();
        assert_eq!(taps, [100, 350, 600]);
        assert!(taps.iter().all(|t| *t < up));
    }

    #[test]
    fn a_joystick_stays_pushed_while_other_spots_are_tapped() {
        let stick = Hand {
            path: vec![[150.0, 800.0], [150.0, 700.0]],
            ms: 100,
            hold: 900,
            ..Hand::default()
        };
        let b = timeline(&[stick, tap(900.0, 400), tap(950.0, 700)], 1);
        sound(&b);
        let downs: Vec<f64> = b
            .iter()
            .filter_map(|x| match x.1 {
                Beat::Down(p, _) => Some(p[0]),
                _ => None,
            })
            .collect();
        assert_eq!(downs, [150.0, 900.0, 150.0, 950.0, 150.0]);
        // After the insertion, the joystick returns to the same position.
        let after = b
            .iter()
            .skip_while(|x| !matches!(x.1, Beat::Down([900.0, _], _)));
        let back = after
            .clone()
            .find(|x| matches!(x.1, Beat::Move(_)))
            .unwrap();
        assert_eq!(back.1, Beat::Move([150.0, 700.0]));
        assert!(b.last().unwrap().0 >= 1000);
    }

    #[test]
    fn long_drags_take_turns_and_repeats_add_up() {
        let line = |x: f64| Hand {
            path: vec![[x, 100.0], [x, 900.0]],
            ms: 300,
            ..Hand::default()
        };
        let b = timeline(&[line(100.0), line(200.0)], 3);
        sound(&b);
        assert_eq!(
            b.iter().filter(|x| matches!(x.1, Beat::Down(..))).count(),
            6
        );
        // Exactly halfway in time, exactly halfway along the line.
        assert_eq!(line(100.0).spot(150), [100.0, 500.0]);
        assert!(timeline(&[Hand::default()], 1).is_empty());
        assert_eq!(
            (degrees("up-left"), degrees("30"), degrees("x")),
            (Some(135.0), Some(30.0), None)
        );
    }
}
