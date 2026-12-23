//! Task memory: what was asked, where, when, what the result was, and what was written or found.
//! The recent ones are always carried along, and the old ones are searched again if they relate to
//! the new command, so the user does not need to explain again.

use crate::policy::words;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Past {
    /// When the task started, in Unix milliseconds. Same as its history number.
    pub id: u64,
    pub goal: String,
    /// `done: …`, `failed: …`, or `stopped …`.
    pub result: String,
    /// The apps and sites that were used.
    pub places: Vec<String>,
    /// What the user said along the way, and the questions and answers.
    pub said: Vec<String>,
    /// Facts noted down during the work.
    pub facts: Vec<String>,
    /// What was made: notes, typed text, files, and opened addresses.
    pub made: Vec<String>,
}

/// At most this many tasks are kept.
pub const KEEP: usize = 400;
/// The most recent tasks are always included, and some of them in full.
const RECENT: usize = 8;
const FULL: usize = 3;
/// Older tasks, found by their words.
const FOUND: usize = 4;
const LETTERS: usize = 7000;
const HOUR: u64 = 3_600_000;

const COMMON: &[&str] = &[
    "yang", "di", "ke", "dari", "dan", "atau", "ini", "itu", "tadi", "dong", "ya", "nih", "sih",
    "deh", "aja", "buat", "bikin", "bikinin", "buatin", "tolong", "coba", "gue", "gua", "gw", "lu",
    "lo", "aku", "kamu", "saya", "sama", "terus", "trus", "lagi", "mau", "bisa", "nggak", "enggak",
    "gak", "ga", "udah", "sudah", "belum", "kayak", "kaya", "jadi", "kalo", "kalau", "pake",
    "pakai", "buka", "bukain", "cari", "cariin", "kasih", "ada", "semua", "satu", "dua", "nya",
    "bro", "guys", "mas", "the", "a", "an", "to", "of", "in", "on", "and", "or", "it", "this",
    "that", "my", "me", "i", "you", "please", "can", "with", "for", "is", "do", "open", "make",
    "again", "now", "then",
];

fn telling(s: &str) -> Vec<String> {
    let keep = |w: &String| w.chars().count() > 2 && !COMMON.contains(&w.as_str());
    words(s)
        .into_iter()
        .filter(keep)
        .map(|w| root(&w))
        .collect()
}

/// Everyday affixes are stripped, so "dokumennya" matches "dokumen".
fn root(w: &str) -> String {
    for end in ["nya", "kan", "in", "an"] {
        if let Some(r) = w.strip_suffix(end).filter(|r| r.chars().count() >= 4) {
            return r.to_string();
        }
    }
    w.to_string()
}

fn clip(s: &str, most: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.chars().count() > most {
        true => format!("{}…", flat.chars().take(most).collect::<String>()),
        false => flat,
    }
}

impl Past {
    /// Built from the events of the task that just finished. Small talk does not need to be
    /// remembered.
    pub fn new(id: u64, t: &crate::lessons::Trace) -> Option<Self> {
        let empty = t.outcome == "done: " && t.history.is_empty();
        (!t.goal.trim().is_empty() && !empty).then(|| {
            Self {
                id,
                goal: t.goal.clone(),
                result: t.outcome.clone(),
                places: t.places.clone(),
                said: t.added.iter().chain(&t.talk).cloned().collect(),
                facts: t.facts.clone(),
                made: t.made.clone(),
            }
            .trimmed()
        })
    }

    /// Built from history that existed before Joki had memory.
    pub fn from_run(r: &crate::history::Run) -> Self {
        let text = |kinds: &'static [&'static str]| {
            let own = r
                .steps
                .iter()
                .filter(move |s| kinds.contains(&s.kind.as_str()));
            own.map(|s| s.text.clone())
        };
        let asked = r
            .steps
            .iter()
            .filter(|s| s.kind == "ask" && !s.answer.is_empty());
        Self {
            id: r.id,
            goal: r.goal.clone(),
            result: format!("{}: {}", r.outcome, r.result),
            places: vec![],
            said: asked
                .map(|s| format!("Joki asked {:?}, the user answered {:?}", s.text, s.answer))
                .collect(),
            facts: vec![],
            made: text(&["note", "type", "open"]).collect(),
        }
        .trimmed()
    }

    fn all_words(&self) -> Vec<String> {
        let parts = [&self.goal, &self.result].into_iter();
        let lists = self
            .places
            .iter()
            .chain(&self.said)
            .chain(&self.facts)
            .chain(&self.made);
        parts.chain(lists).flat_map(|s| telling(s)).collect()
    }

    /// Trimmed as needed before saving.
    pub fn trimmed(mut self) -> Self {
        self.goal = clip(&self.goal, 600);
        self.result = clip(&self.result, 600);
        for (list, each, most) in [
            (&mut self.said, 300, 8),
            (&mut self.facts, 400, 14),
            (&mut self.made, 700, 10),
        ] {
            // The most recent ones are asked about again most often.
            let extra = list.len().saturating_sub(most);
            list.drain(..extra);
            list.iter_mut().for_each(|s| *s = clip(s, each));
        }
        self
    }

    fn line(&self, now: u64, full: bool) -> String {
        let place = match self.places.is_empty() {
            true => String::new(),
            false => format!(
                ", in {}",
                self.places
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        let mut out = format!(
            "[{}{place}] {:?} -> {}",
            ago(now.saturating_sub(self.id)),
            clip(&self.goal, if full { 600 } else { 220 }),
            clip(&self.result, if full { 500 } else { 200 })
        );
        if full {
            for (name, list) in [
                ("user added", &self.said),
                ("facts", &self.facts),
                ("made", &self.made),
            ] {
                if !list.is_empty() {
                    out += &format!("\n  {name}: {}", list.join(" | "));
                }
            }
        }
        out
    }
}

/// "12 minutes ago" and the like, in a language the model reads.
fn ago(ms: u64) -> String {
    match ms / 60_000 {
        0 => "just now".into(),
        m @ 1..=89 => format!("{m} min ago"),
        m if m < 36 * 60 => format!("{} hours ago", (m + 30) / 60),
        m => format!("{} days ago", (m + 720) / 1440),
    }
}

/// How many days ago the user meant, if they mention it.
fn day_meant(goal: &str) -> Option<std::ops::RangeInclusive<u64>> {
    let w = words(goal);
    let has = |l: &[&str]| w.iter().any(|x| l.contains(&x.as_str()));
    if has(&["kemarin", "kemaren", "yesterday", "semalem", "semalam"]) {
        return Some(6..=52);
    }
    if goal.to_lowercase().contains("minggu lalu") || goal.to_lowercase().contains("last week") {
        return Some(4 * 24..=14 * 24);
    }
    None
}

/// What needs to be remembered for this command, with the most recent at the end. `all`: newest
/// first.
pub fn recall(all: &[Past], goal: &str, now: u64) -> Vec<String> {
    let recent = all
        .iter()
        .take(RECENT)
        .take_while(|p| now.saturating_sub(p.id) < 20 * HOUR)
        .count();
    let mut out: Vec<(u64, String)> = vec![];
    let mut left = LETTERS;
    let mut take = |p: &Past, full: bool| {
        let line = p.line(now, full);
        if line.len() <= left {
            left -= line.len();
            out.push((p.id, line));
        }
    };
    // "Buka Spotify" has no content, so it does not use up the allowance for full entries.
    let rich = |p: &Past| !(p.made.is_empty() && p.facts.is_empty() && p.said.is_empty());
    let whole: Vec<usize> = (0..recent).filter(|i| rich(&all[*i])).take(FULL).collect();
    for (i, p) in all[..recent].iter().enumerate() {
        take(p, whole.contains(&i));
    }
    for i in search(all, goal, now).into_iter().take(FOUND) {
        // A recent task that was only carried as a summary is carried in full if that is what is
        // being discussed.
        if !whole.contains(&i) {
            take(&all[i], true);
        }
    }
    out.sort_by_key(|o| o.0);
    // A task carried twice only needs the full version.
    let mut kept: Vec<(u64, String)> = vec![];
    for (id, line) in out {
        match kept.last_mut().filter(|k| k.0 == id) {
            Some(k) if line.len() > k.1.len() => k.1 = line,
            Some(_) => {}
            None => kept.push((id, line)),
        }
    }
    kept.into_iter().map(|k| k.1).collect()
}

/// Indexes of the related tasks, best match first.
fn search(all: &[Past], goal: &str, now: u64) -> Vec<usize> {
    let mut want = telling(goal);
    want.sort();
    want.dedup();
    let docs: Vec<Vec<String>> = all.iter().map(Past::all_words).collect();
    let mut seen_in: HashMap<&str, f64> = HashMap::new();
    for d in &docs {
        let mut own: Vec<&str> = d.iter().map(String::as_str).collect();
        own.sort_unstable();
        own.dedup();
        for w in own {
            *seen_in.entry(w).or_default() += 1.0;
        }
    }
    let n = all.len() as f64;
    let day = day_meant(goal);
    let mut found: Vec<(f64, usize)> = vec![];
    for (i, d) in docs.iter().enumerate() {
        let mut score = 0.0;
        for w in &want {
            let times = d.iter().filter(|x| *x == w).count() as f64;
            if times > 0.0 {
                // Rare words distinguish the most.
                let rare = (1.0 + (n + 1.0) / (seen_in[w.as_str()] + 0.5)).ln();
                let title = telling(&all[i].goal).contains(w);
                score += rare * (times / (times + 1.2)) * if title { 1.6 } else { 1.0 };
            }
        }
        let hours = now.saturating_sub(all[i].id) / HOUR;
        if day.as_ref().is_some_and(|d| d.contains(&hours)) {
            score += 1.4;
        }
        let age = 1.0 / (1.0 + hours as f64 / (24.0 * 30.0));
        let enough = if want.len() <= 2 { 0.9 } else { 1.3 };
        if score > enough {
            found.push((score * (0.7 + 0.3 * age), i));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().map(|f| f.1).collect()
}

/// The user mentioned something about themselves, their work, or their habits, so it is worth
/// remembering.
pub fn is_personal(said: &str) -> bool {
    const SELF: &[&str] = &[
        "gue", "gua", "gw", "aku", "saya", "kita", "kami", "punyaku", "my", "our", "i", "we", "me",
    ];
    const LASTING: &[&str] = &[
        "biasanya", "selalu", "tiap", "setiap", "jangan", "inget", "ingat", "ingetin", "nama",
        "namanya", "proyek", "project", "klien", "client", "bos", "tim", "kantor", "kerja",
        "usaha", "toko", "istri", "suami", "temen", "teman", "sukanya", "suka", "pakenya",
        "folder", "always", "never", "usually", "remember", "prefer", "team", "boss", "company",
        "work", "called",
    ];
    let w = words(said);
    let has = |l: &[&str]| w.iter().any(|x| l.contains(&x.as_str()));
    w.len() >= 5 && has(SELF) && has(LASTING)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn past(hours: f64, goal: &str, result: &str, made: &[&str]) -> Past {
        Past {
            id: NOW - (hours * HOUR as f64) as u64,
            goal: goal.into(),
            result: format!("done: {result}"),
            places: vec!["Safari".into()],
            made: made.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    fn life() -> Vec<Past> {
        vec![
            past(
                0.05,
                "cariin harga tiket kereta ke Jogja",
                "Paling murah 210 ribu.",
                &["note: Taksaka 09.20, 210 ribu, Gambir"],
            ),
            past(0.4, "buka Spotify", "Lagi muter.", &[]),
            past(
                27.0,
                "rapihin dokumen todo cak investment",
                "Udah rapi, 5 bagian.",
                &["https://docs.google.com/document/d/abc"],
            ),
            past(
                80.0,
                "bikinin surat penawaran buat Pak Hendra",
                "Suratnya di Desktop.",
                &["file: ~/Desktop/Penawaran Hendra.docx"],
            ),
            past(
                200.0,
                "edit video promo toko Rani di CapCut",
                "Jadi, 15 detik.",
                &["file: ~/Desktop/promo.mp4"],
            ),
        ]
    }

    #[test]
    fn what_just_happened_comes_with_its_content() {
        let got = recall(&life(), "kirim itu ke Rani", NOW);
        let last = got.last().unwrap();
        assert!(
            last.contains("Taksaka 09.20") && last.starts_with("[3 min ago"),
            "{last}"
        );
        // The most recent is always at the end.
        assert!(got[got.len() - 2].contains("Spotify"));
    }

    #[test]
    fn old_work_is_found_by_its_words() {
        let has =
            |goal: &str, part: &str| recall(&life(), goal, NOW).iter().any(|l| l.contains(part));
        assert!(has(
            "buka lagi dokumennya yang cak investment",
            "docs.google.com/document/d/abc"
        ));
        assert!(has(
            "surat buat hendra tadi taruh di mana ya",
            "Penawaran Hendra.docx"
        ));
        assert!(has("yang kemarin gue kerjain apa aja", "cak investment"));
        // A small task with no content does not push out one that has content.
        let mut busy = life();
        for i in 0..5 {
            busy.insert(
                0,
                past(0.01 + f64::from(i) * 0.005, "gedein volume", "oke", &[]),
            );
        }
        assert!(recall(&busy, "kirim itu ke Rani", NOW)
            .iter()
            .any(|l| l.contains("Taksaka 09.20")));
        // Unrelated entries do not tag along.
        assert!(!has("volume naikin", "Hendra") && !has("volume naikin", "promo.mp4"));
    }

    #[test]
    fn memory_never_swallows_the_prompt() {
        let long = "kata ".repeat(900);
        let all: Vec<Past> = (0..300)
            .map(|i| {
                let mut p = past(
                    f64::from(i) * 0.3,
                    &format!("proyek alfa bagian {i}"),
                    &long,
                    &[&long, &long],
                );
                p.facts = vec![long.clone(); 30];
                p.trimmed()
            })
            .collect();
        let got = recall(&all, "lanjutin proyek alfa", NOW);
        assert!(!got.is_empty());
        assert!(got.iter().map(String::len).sum::<usize>() <= LETTERS + 200);
    }

    #[test]
    fn talk_about_oneself_is_noticed() {
        assert!(is_personal(
            "inget ya, gue kerja di Cak Invest bareng Dimas"
        ));
        assert!(is_personal("folder kerjaan gue ada di Documents/Klien"));
        assert!(!is_personal("buka Safari terus cari resep rendang"));
        assert!(!is_personal("scroll ke bawah"));
    }
}
