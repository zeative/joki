//! Perintah umum yang langsung dikerjakan tanpa nunggu model.
//! Kalau ragu, balikin `None` dan biarkan model yang mikir.

use crate::types::Action;

/// Nama sehari-hari ke nama app di macOS.
const APPS: &[(&str, &str)] = &[
    ("catatan", "Notes"),
    ("note", "Notes"),
    ("kalender", "Calendar"),
    ("kalkulator", "Calculator"),
    ("musik", "Music"),
    ("foto", "Photos"),
    ("peta", "Maps"),
    ("email", "Mail"),
    ("pengaturan", "System Settings"),
    ("setting", "System Settings"),
    ("settings", "System Settings"),
    ("pengingat", "Reminders"),
    ("chrome", "Google Chrome"),
    ("whatsapp", "WhatsApp"),
    ("vs code", "Visual Studio Code"),
    ("vscode", "Visual Studio Code"),
];
const SITES: &[(&str, &str)] = &[
    ("youtube", "https://www.youtube.com"),
    ("gmail", "https://mail.google.com"),
    ("google", "https://www.google.com"),
    ("google drive", "https://drive.google.com"),
    ("google docs", "https://docs.google.com"),
    ("github", "https://github.com"),
    ("instagram", "https://www.instagram.com"),
    ("tokopedia", "https://www.tokopedia.com"),
    ("shopee", "https://shopee.co.id"),
    ("chatgpt", "https://chatgpt.com"),
    ("netflix", "https://www.netflix.com"),
];
const FILLER: &[&str] = &[
    "tolong", "coba", "dong", "ya", "deh", "please", "joki", "hai", "hei", "eh", "aplikasi", "app",
    "situs", "web", "website",
];
const OPEN: &[&str] = &["buka", "bukain", "bukakan", "open", "jalanin", "launch"];
const SEARCH: &[&str] = &["cari", "cariin", "carikan", "search", "googling"];
/// Ada kata ini berarti perintahnya lebih dari satu langkah.
const JOINERS: &[&str] = &[
    "dan", "terus", "lalu", "trus", "abis", "habis", "and", "then", "sambil", "buat", "yang",
];

pub struct Instant {
    pub actions: Vec<Action>,
    /// Diucapkan kalau semuanya berhasil.
    pub reply: String,
}

pub fn instant(goal: &str) -> Option<Instant> {
    let goal = goal.trim().trim_end_matches(['.', '!', '?']);
    let clean = goal.to_lowercase();
    if clean.contains([',', '\n', '"', '“']) {
        return None;
    }
    let words: Vec<&str> = clean
        .split_whitespace()
        .filter(|w| !FILLER.contains(w))
        .collect();
    let (verb, rest) = words.split_first()?;
    let one = |a: Action, reply: String| {
        Some(Instant {
            actions: vec![a],
            reply,
        })
    };

    if *verb == "scroll" || *verb == "gulir" {
        let lines = match rest {
            [] | ["ke", "bawah"] | ["bawah"] | ["down"] => 12,
            ["ke", "atas"] | ["atas"] | ["up"] => -12,
            _ => return None,
        };
        return one(
            Action::Scroll {
                lines,
                across: 0,
                id: None,
            },
            String::new(),
        );
    }
    let volume = |to: &str| one(Action::Volume { to: to.into() }, String::new());
    match words.as_slice() {
        ["kecilin" | "turunin", "volume" | "suara" | "suaranya" | "volumenya"]
        | ["volume", "down"] => return volume("down"),
        ["gedein" | "kencengin" | "kerasin" | "naikin", "volume" | "suara" | "suaranya" | "volumenya"]
        | ["volume", "up"] => return volume("up"),
        ["mute"] | ["matiin", "suara" | "suaranya"] => return volume("mute"),
        ["unmute"] | ["nyalain", "suara" | "suaranya"] => return volume("unmute"),
        ["volume", n] | ["volume", "jadi" | "ke", n] => {
            let n = n.trim_end_matches('%');
            return n
                .parse::<u8>()
                .ok()
                .filter(|n| *n <= 100)
                .and_then(|_| volume(n));
        }
        _ => {}
    }
    if rest.is_empty() {
        return None;
    }
    if SEARCH.contains(verb) {
        let (what, base, site) = match rest {
            [what @ .., "di", "youtube"] | [what @ .., "on", "youtube"] => (
                what,
                "https://www.youtube.com/results?search_query=",
                "YouTube",
            ),
            [what @ .., "di", "google"] | [what @ .., "on", "google"] => {
                (what, "https://www.google.com/search?q=", "Google")
            }
            what if *verb == "googling" => (what, "https://www.google.com/search?q=", "Google"),
            _ => return None,
        };
        if what.is_empty()
            || what
                .iter()
                .any(|w| ["terus", "lalu", "trus", "then"].contains(w))
        {
            return None;
        }
        let what = what.join(" ");
        let url = format!("{base}{}", encode(&what));
        return one(
            Action::OpenUrl { url },
            format!("Ini hasil {what} di {site}."),
        );
    }
    if !OPEN.contains(verb) || rest.len() > 3 || rest.iter().any(|w| JOINERS.contains(w)) {
        return None;
    }
    let name = rest.join(" ");
    if let Some((_, url)) = SITES.iter().find(|(n, _)| *n == name) {
        return one(
            Action::OpenUrl { url: (*url).into() },
            format!("{} udah kebuka.", title(&name)),
        );
    }
    if rest.len() == 1 && name.contains('.') && !name.ends_with(".app") {
        let ok = name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
        return ok
            .then(|| Action::OpenUrl {
                url: format!("https://{name}"),
            })
            .and_then(|a| one(a, format!("{name} udah kebuka.")));
    }
    let app = APPS
        .iter()
        .find(|(n, _)| *n == name)
        .map_or_else(|| spelled(goal, &name), |(_, a)| (*a).into());
    one(
        Action::OpenApp { name: app.clone() },
        format!("{app} udah kebuka."),
    )
}

/// Pakai huruf besar kecil dari ucapan aslinya kalau ada, misalnya TextEdit.
fn spelled(goal: &str, name: &str) -> String {
    let original = |w: &str| {
        let mut words = goal.split_whitespace();
        words.find(|g| g.to_lowercase() == w && *g != w)
    };
    let words = name
        .split(' ')
        .map(|w| original(w).map_or_else(|| title(w), String::from));
    words.collect::<Vec<_>>().join(" ")
}

fn title(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(goal: &str) -> Option<Action> {
        instant(goal).map(|i| i.actions[0].clone())
    }
    fn app(n: &str) -> Option<Action> {
        Some(Action::OpenApp { name: n.into() })
    }
    fn url(u: &str) -> Option<Action> {
        Some(Action::OpenUrl { url: u.into() })
    }

    #[test]
    fn simple_commands_skip_the_model() {
        assert_eq!(act("Buka Notes."), app("Notes"));
        assert_eq!(act("tolong bukain kalender dong"), app("Calendar"));
        assert_eq!(act("Buka Visual Studio Code"), app("Visual Studio Code"));
        assert_eq!(act("buka TextEdit"), app("TextEdit"));
        assert_eq!(act("buka spotify"), app("Spotify"));
        assert_eq!(act("buka YouTube"), url("https://www.youtube.com"));
        assert_eq!(act("buka tokopedia.com"), url("https://tokopedia.com"));
        assert_eq!(
            act("cari resep rendang & sambal di youtube"),
            url("https://www.youtube.com/results?search_query=resep+rendang+%26+sambal")
        );
        assert_eq!(
            act("scroll ke atas"),
            Some(Action::Scroll {
                lines: -12,
                across: 0,
                id: None
            })
        );
    }

    #[test]
    fn volume() {
        let to = |t: &str| Some(Action::Volume { to: t.into() });
        assert_eq!(act("kecilin volumenya dong"), to("down"));
        assert_eq!(act("volume 30%"), to("30"));
        assert_eq!(act("volume 300"), None);
    }

    #[test]
    fn anything_else_goes_to_the_model() {
        for g in [
            "",
            "buka",
            "buka Notes terus tulis belanja",
            "buka Notes, bikin catatan",
            "buka email dari Rani yang kemarin",
            "cari file laporan",
            "balas email Rani",
            "buka evil.com/?q=1",
        ] {
            assert!(instant(g).is_none(), "{g}");
        }
    }
}
