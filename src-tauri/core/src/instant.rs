//! Common commands that are carried out immediately without waiting for the model. When in doubt,
//! return `None` and let the model think.

use crate::system::system;
use crate::tr;
use crate::types::{Action, Press};
use crate::words::{self, Kind, Langs};

/// Everyday names to app names, as they are called on the Mac.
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
/// These words mean the command has more than one step.
const JOINERS: &[&str] = &[
    "dan", "terus", "lalu", "trus", "abis", "habis", "and", "then", "sambil", "buat", "yang",
];

/// Commonly requested, and the shortcut is the same in almost every app.
const KEYS: &[(&str, &str)] = &[
    ("balik", "cmd+["),
    ("kembali", "cmd+["),
    ("back", "cmd+["),
    ("go back", "cmd+["),
    ("refresh", "cmd+r"),
    ("reload", "cmd+r"),
    ("tab baru", "cmd+t"),
    ("buka tab baru", "cmd+t"),
    ("new tab", "cmd+t"),
    ("tutup tab", "cmd+w"),
    ("tutup tab ini", "cmd+w"),
    ("close tab", "cmd+w"),
    ("undo", "cmd+z"),
    ("copy", "cmd+c"),
    ("salin", "cmd+c"),
    ("paste", "cmd+v"),
    ("tempel", "cmd+v"),
    ("pilih semua", "cmd+a"),
    ("select all", "cmd+a"),
    ("simpan", "cmd+s"),
    ("save", "cmd+s"),
];

fn spoken_key(word: &str) -> Option<&'static str> {
    Some(match word {
        "enter" | "return" => "return",
        "escape" | "esc" => "escape",
        "spasi" | "space" => "space",
        "tab" => "tab",
        _ => return None,
    })
}

pub struct Instant {
    pub actions: Vec<Action>,
    /// Spoken when everything succeeds.
    pub reply: String,
}

pub fn instant(goal: &str) -> Option<Instant> {
    let goal = goal
        .trim()
        .trim_end_matches(['.', '!', '?', '。', '！', '？', '।', '۔', '؟']);
    local(goal).or_else(|| abroad(goal, words::mine()))
}

/// The languages without rules of their own: only whole requests that their table knows.
fn abroad(goal: &str, mine: Langs) -> Option<Instant> {
    if goal.contains([',', '\n', '"', '“', '„', '«', '、', '，', '،']) {
        return None;
    }
    let whole = words::whole(goal, mine);
    let has = |k: Kind| whole.has(k);
    let one = |a: Action| {
        Some(Instant {
            actions: vec![a],
            reply: String::new(),
        })
    };
    const KEYS: &[(Kind, &str)] = &[
        (Kind::Back, "cmd+["),
        (Kind::Reload, "cmd+r"),
        (Kind::NewTab, "cmd+t"),
        (Kind::CloseTab, "cmd+w"),
        (Kind::Undo, "cmd+z"),
        (Kind::Copy, "cmd+c"),
        (Kind::Paste, "cmd+v"),
        (Kind::SelectAll, "cmd+a"),
        (Kind::Save, "cmd+s"),
    ];
    if let Some((_, keys)) = KEYS.iter().find(|(k, _)| has(*k)) {
        return one(press(system().shortcut(keys)));
    }
    if has(Kind::Enter) {
        return one(press("return"));
    }
    const SCROLLS: &[(Kind, i32)] = &[
        (Kind::Down, 12),
        (Kind::Up, -12),
        (Kind::Bottom, 200),
        (Kind::Top, -200),
    ];
    if let Some((_, lines)) = SCROLLS.iter().find(|(k, _)| has(*k)) {
        return one(Action::Scroll {
            lines: *lines,
            across: 0,
            id: None,
        });
    }
    const VOLUMES: &[(Kind, &str)] = &[
        (Kind::Louder, "up"),
        (Kind::Quieter, "down"),
        (Kind::Mute, "mute"),
        (Kind::Unmute, "unmute"),
    ];
    if let Some((_, to)) = VOLUMES.iter().find(|(k, _)| has(*k)) {
        return one(Action::Volume { to: (*to).into() });
    }
    let name = words::opens(goal, mine)?;
    let small = words::said_in(&name, mine).any(&[Kind::Common, Kind::More]);
    (!small && words::length(&name) <= 3).then(|| open(goal, &name.to_lowercase()))?
}

fn press(keys: &str) -> Action {
    Action::PressKey {
        keys: keys.into(),
        times: None,
    }
}

/// Indonesian and English.
fn local(goal: &str) -> Option<Instant> {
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

    // The original words after the command, with the capitalization as spoken.
    let after = |skip: &[&str]| {
        let mut left = goal.split_whitespace().skip_while(|w| {
            let w = w.to_lowercase();
            FILLER.contains(&w.as_str()) || w == *verb
        });
        let mut text: Vec<&str> = left.by_ref().collect();
        while text
            .first()
            .is_some_and(|w| skip.contains(&w.to_lowercase().as_str()))
        {
            text.remove(0);
        }
        while text
            .last()
            .is_some_and(|w| FILLER.contains(&w.to_lowercase().as_str()))
        {
            text.pop();
        }
        text.join(" ")
    };
    let key = |keys: &str| one(press(keys), String::new());
    if let Some((_, keys)) = KEYS.iter().find(|(said, _)| *said == words.join(" ")) {
        return key(system().shortcut(keys));
    }
    if ["klik", "pencet", "tekan", "click", "press", "tap"].contains(verb) {
        const SKIP: &[&str] = &[
            "tombol", "ikon", "icon", "link", "menu", "tulisan", "the", "button", "dua", "kali",
            "kanan", "double", "right",
        ];
        if let Some(k) = rest
            .iter()
            .find(|w| **w != "tombol")
            .and_then(|w| spoken_key(w))
            .filter(|_| rest.iter().filter(|w| **w != "tombol").count() == 1)
        {
            return key(k);
        }
        let how = match rest {
            ["dua", "kali", ..] | ["double", ..] => Press::Double,
            ["kanan", _, ..] | ["right", _, ..] => Press::Right,
            _ => Press::Left,
        };
        let label = after(SKIP);
        let vague = [
            "itu", "ini", "situ", "sini", "dia", "aja", "lagi", "that", "it",
        ];
        let parts: Vec<String> = label.split_whitespace().map(str::to_lowercase).collect();
        let clear = (1..=4).contains(&parts.len())
            && !parts
                .iter()
                .any(|w| JOINERS.contains(&w.as_str()) || vague.contains(&w.as_str()));
        return clear
            .then_some(Action::ClickText { label, how })
            .and_then(|a| one(a, String::new()));
    }
    if ["ketik", "ketikin", "type"].contains(verb) {
        // Everything after that is the content, including "tolong" and "ya".
        let text: Vec<&str> = goal
            .split_whitespace()
            .skip_while(|w| w.to_lowercase() != *verb)
            .skip(1)
            .collect();
        let text = text.join(" ");
        let more = rest
            .iter()
            .any(|w| ["terus", "lalu", "trus", "then", "di"].contains(w));
        return (!text.is_empty() && !more)
            .then_some(Action::TypeText {
                text,
                id: None,
                replace: false,
                into: String::new(),
            })
            .and_then(|a| one(a, String::new()));
    }

    if *verb == "scroll" || *verb == "gulir" {
        let lines = match rest {
            ["sampai" | "sampe" | "to", ..] => {
                let text = after(&["sampai", "sampe", "to", "ke", "ketemu", "ada", "the"]);
                let edge = ["bawah", "atas", "mentok", "habis", "paling"];
                if text
                    .split_whitespace()
                    .all(|w| edge.contains(&w.to_lowercase().as_str()))
                {
                    match rest.last() {
                        Some(&"atas") => -200,
                        _ => 200,
                    }
                } else if text.split_whitespace().count() <= 6 {
                    return one(Action::ScrollTo { text }, String::new());
                } else {
                    return None;
                }
            }
            [] | ["ke", "bawah"] | ["bawah"] | ["down"] | ["lagi"] => 12,
            ["dikit" | "sedikit"] | [.., "bawah", "dikit"] => 5,
            [.., "atas", "dikit"] => -5,
            ["ke", "atas"] | ["atas"] | ["up"] => -12,
            ["paling" | "mentok", "bawah"] | ["ke", "paling", "bawah"] => 200,
            ["paling" | "mentok", "atas"] | ["ke", "paling", "atas"] => -200,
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
    // If there are no notes on the screen, the action fails and the model decides.
    const NOTES: &[&str] = &[
        "catatan",
        "catatannya",
        "catetan",
        "catetannya",
        "note",
        "notes",
        "notenya",
        "notesnya",
    ];
    const WIPE: &[&str] = &[
        "hapus", "apus", "bersihin", "tutup", "hilangin", "ilangin", "clear", "close", "hide",
    ];
    if let [v, n] | [v, "semua" | "all" | "the", n] = words.as_slice() {
        if WIPE.contains(v) && NOTES.contains(n) {
            return one(Action::Erase {}, String::new());
        }
    }
    // "joki" and "aplikasi" have already been removed above.
    let own = |what: &str| one(Action::Joki { what: what.into() }, String::new());
    match words.as_slice() {
        ["update"]
        | ["update", "sekarang" | "now" | "diri" | "sendiri" | "yourself"]
        | ["cek" | "check", "update"]
        | ["check", "for", "updates"]
        | ["install" | "pasang", "update" | "updatenya"] => return own("update"),
        ["buka" | "open", "about" | "settings" | "pengaturan"] if clean.contains("joki") => {
            return own("open")
        }
        _ => {}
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
            tr!(
                "Ini hasil {what} di {site}.",
                "Here are the results for {what} on {site}."
            ),
        );
    }
    if !OPEN.contains(verb) || rest.len() > 3 || rest.iter().any(|w| JOINERS.contains(w)) {
        return None;
    }
    open(goal, &rest.join(" "))
}

/// An app, a site everybody knows, or an address. `name` is in small letters.
fn open(goal: &str, name: &str) -> Option<Instant> {
    let one = |a: Action, reply: String| {
        Some(Instant {
            actions: vec![a],
            reply,
        })
    };
    if let Some((_, url)) = SITES.iter().find(|(n, _)| *n == name) {
        return one(
            Action::OpenUrl { url: (*url).into() },
            tr!("{} udah kebuka.", "{} is open.", title(name)),
        );
    }
    if !name.contains(' ') && name.contains('.') && !name.ends_with(".app") {
        let ok = name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
        return ok
            .then(|| Action::OpenUrl {
                url: format!("https://{name}"),
            })
            .and_then(|a| one(a, tr!("{name} udah kebuka.", "{name} is open.")));
    }
    let app = APPS
        .iter()
        .find(|(n, _)| *n == name)
        .map_or_else(|| spelled(goal, name), |(_, a)| system().app(a).into());
    one(
        Action::OpenApp { name: app.clone() },
        tr!("{app} udah kebuka.", "{app} is open."),
    )
}

/// Uses the capitalization from the original speech if present, for example TextEdit.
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

pub(crate) fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' => (b as char).to_string(),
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
    fn hands_move_without_the_model() {
        let click = |l: &str, how| {
            let label = l.into();
            Some(Action::ClickText { label, how })
        };
        assert_eq!(act("klik Kirim"), click("Kirim", Press::Left));
        assert_eq!(
            act("klik tombol Save As dong"),
            click("Save As", Press::Left)
        );
        assert_eq!(act("klik dua kali Foto"), click("Foto", Press::Double));
        assert_eq!(act("klik kanan Dokumen"), click("Dokumen", Press::Right));
        let key = |k: &str| {
            let keys = k.into();
            Some(Action::PressKey { keys, times: None })
        };
        assert_eq!(act("tekan enter"), key("return"));
        assert_eq!(act("tutup tab ini"), key("cmd+w"));
        assert_eq!(act("balik dong"), key("cmd+["));
        let to = |t: &str| Some(Action::ScrollTo { text: t.into() });
        assert_eq!(act("scroll sampai Kontak Kami"), to("Kontak Kami"));
        assert_eq!(act("scroll sampe ketemu harga"), to("harga"));
        let lines = |lines| {
            Some(Action::Scroll {
                lines,
                across: 0,
                id: None,
            })
        };
        assert_eq!(act("scroll paling bawah"), lines(200));
        assert_eq!(act("scroll sampai mentok atas"), lines(-200));
        assert_eq!(
            act("ketik halo Semua"),
            Some(Action::TypeText {
                text: "halo Semua".into(),
                id: None,
                replace: false,
                into: String::new(),
            })
        );
        assert_eq!(
            act("tolong ketik coba dong ya"),
            Some(Action::TypeText {
                text: "coba dong ya".into(),
                id: None,
                replace: false,
                into: String::new(),
            })
        );
        for g in [
            "klik yang itu",
            "klik tombol yang biru",
            "klik Kirim terus tutup",
            "klik itu",
            "ketik halo terus kirim",
        ] {
            assert!(instant(g).is_none(), "{g}");
        }
    }

    #[test]
    fn joki_looks_after_itself() {
        let own = |what: &str| Some(Action::Joki { what: what.into() });
        for g in [
            "update joki",
            "Update dong",
            "tolong update aplikasi Joki",
            "cek update",
        ] {
            assert_eq!(act(g), own("update"), "{g}");
        }
        assert_eq!(act("buka pengaturan joki"), own("open"));
        // This one is clearly not about Joki.
        assert_eq!(act("update data perusahaan"), None);
    }

    #[test]
    fn volume() {
        let to = |t: &str| Some(Action::Volume { to: t.into() });
        assert_eq!(act("kecilin volumenya dong"), to("down"));
        assert_eq!(act("volume 30%"), to("30"));
        assert_eq!(act("volume 300"), None);
    }

    #[test]
    fn whole_requests_of_other_languages_skip_the_model_too() {
        let act = |code: &str, said: &str| {
            abroad(said, Langs::of(["en", code])).map(|i| i.actions[0].clone())
        };
        assert_eq!(act("de", "Öffne Spotify"), app("Spotify"));
        assert_eq!(act("fr", "ouvre YouTube"), url("https://www.youtube.com"));
        assert_eq!(act("ja", "Safariを開いて"), app("Safari"));
        assert_eq!(act("tr", "Chrome aç"), app("Google Chrome"));
        let key = |k: &str| {
            let keys = k.into();
            Some(Action::PressKey { keys, times: None })
        };
        assert_eq!(act("de", "neuer Tab"), key("cmd+t"));
        assert_eq!(act("es", "atrás"), key("cmd+["));
        assert_eq!(act("ko", "새 탭"), key("cmd+t"));
        // More than one step, or something that only the screen can explain.
        for (code, said) in [
            ("de", "Öffne Notizen und schreib eine Liste"),
            ("fr", "ouvre le fichier de Rani"),
            ("es", "abre el correo"),
            ("ja", "メモを開いて、買い物リストを書いて"),
            ("fr", "ouvre"),
        ] {
            assert_eq!(act(code, said), None, "{said}");
        }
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
