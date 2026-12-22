use crate::settings::Settings;
use crate::types::{Action, Observation, Press};

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Allow,
    Confirm(&'static str),
    Block(&'static str),
}

/// Aturan deterministik di luar model. Prinsipnya: kalau ragu, minta konfirmasi.
pub struct Policy {
    pub ask_send: bool,
    pub ask_delete: bool,
    pub ask_share: bool,
    /// Tambahan dari user: nama app, bundle id, atau situs.
    pub blocked: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            ask_send: true,
            ask_delete: true,
            ask_share: true,
            blocked: vec![],
        }
    }
}

impl From<&Settings> for Policy {
    fn from(s: &Settings) -> Self {
        Self {
            ask_send: s.ask_send,
            ask_delete: s.ask_delete,
            ask_share: s.ask_share,
            blocked: s
                .blocked
                .iter()
                .map(|b| plain(b))
                .filter(|b| !b.is_empty())
                .collect(),
        }
    }
}

/// `https://www.Situs.com/login` jadi `situs.com`.
fn plain(entry: &str) -> String {
    let e = entry.trim().to_lowercase();
    let h = if e.contains("://") {
        host(&e).unwrap_or(e)
    } else {
        e
    };
    let h = h.strip_prefix("www.").unwrap_or(&h);
    // Nama app boleh mengandung garis miring, alamat situs dipotong di situ.
    match h.split_once('/') {
        Some((site, _)) if site.contains('.') => site.into(),
        _ => h.into(),
    }
}

/// Selalu diblokir dan nggak bisa dimatikan: password manager, wallet, dan bank.
pub const ALWAYS_BLOCKED: &[(&str, &[&str])] = &[
    (
        "Keychain dan Passwords",
        &[
            "com.apple.keychainaccess",
            "com.apple.passwords",
            "passwords.google.com",
        ],
    ),
    (
        "1Password",
        &[
            "com.1password.1password",
            "com.agilebits.onepassword7",
            "1password.com",
        ],
    ),
    ("Bitwarden", &["com.bitwarden.desktop", "bitwarden.com"]),
    (
        "LastPass",
        &["com.lastpass.lastpassmacdesktop", "lastpass.com"],
    ),
    (
        "Dashlane",
        &["com.dashlane.dashlanephonefinal", "dashlane.com"],
    ),
    ("KeePassXC", &["org.keepassxc.keepassxc"]),
    (
        "Ledger, Trezor, dan Exodus",
        &[
            "com.ledger.live",
            "io.trezor.trezorsuite",
            "exodusmovement.exodus",
        ],
    ),
    ("BCA", &["klikbca.com", "bca.co.id"]),
    ("Mandiri", &["bankmandiri.co.id"]),
    ("BRI", &["bri.co.id"]),
    ("BNI", &["bni.co.id"]),
    ("PayPal dan Wise", &["paypal.com", "wise.com"]),
    ("Coinbase dan Binance", &["coinbase.com", "binance.com"]),
];

/// Izin ini cukup sekali per app, berlaku sampai obrolannya selesai.
pub const BLIND: &str =
    "tombolnya nggak bisa kupastiin namanya, jadi cukup izinin sekali buat app ini";

/// Izin ini cukup sekali per shortcut di app yang sama.
pub const UNKNOWN_KEYS: &str = "shortcut ini belum kukenal, jadi cukup izinin sekali";

/// Di sini satu huruf bisa berarti arsipkan atau hapus email.
const MAIL: &[&str] = &[
    "mail.google.com",
    "outlook.live.com",
    "outlook.office.com",
    "mail.yahoo.com",
    "com.apple.mail",
    "com.microsoft.outlook",
];

/// Alasan yang dibaca user, dalam bahasanya.
pub fn explain(why: &'static str) -> &'static str {
    const ENGLISH: &[(&str, &str)] = &[
        (
            BLIND,
            "I can't tell what this button is, so allow it once for this app",
        ),
        (UNKNOWN_KEYS, "I don't know this shortcut, so allow it once"),
        (
            "layarnya nyebut hal yang mungkin susah dibatalin",
            "the screen mentions something that may be hard to undo",
        ),
        (
            "aksinya mungkin susah dibatalin",
            "this may be hard to undo",
        ),
        ("ini bakal ngirim sesuatu", "this will send something"),
        ("ini bakal ngehapus sesuatu", "this will delete something"),
        ("ini bakal ngebagiin sesuatu", "this will share something"),
        (
            "app atau situs ini masuk daftar sensitif",
            "this app or site is on the blocked list",
        ),
        (
            "situs ini masuk daftar sensitif",
            "this site is on the blocked list",
        ),
        (
            "elemen itu nggak ada di layar",
            "that element is not on screen",
        ),
        ("elemen itu nggak ketemu", "that element was not found"),
        ("itu bukan kolom teks", "that is not a text field"),
        (
            "ini kolom password, isi sendiri ya",
            "this is a password field, fill it in yourself",
        ),
        (
            "kolom yang aktif nggak kebaca",
            "I can't read the active field",
        ),
        (
            "cuma alamat http dan https yang boleh dibuka",
            "only http and https addresses can be opened",
        ),
        (
            "alamatnya membawa data tambahan",
            "the address carries extra data",
        ),
        ("Enter bisa berarti kirim", "Enter may send it"),
        (
            "ini bakal jalan di terminal",
            "this will run in the terminal",
        ),
    ];
    let found = ENGLISH.iter().find(|(id, _)| *id == why);
    found
        .filter(|_| crate::lang::is_english())
        .map_or(why, |(_, en)| en)
}

const TERMINALS: &[&str] = &[
    "com.apple.terminal",
    "com.googlecode.iterm2",
    "dev.warp.warp-stable",
    "com.mitchellh.ghostty",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "com.github.wez.wezterm",
];

/// Di app ini Enter cuma bikin baris baru.
const EDITORS: &[&str] = &[
    "com.apple.textedit",
    "com.apple.notes",
    "com.apple.iwork.pages",
    "com.apple.iwork.numbers",
    "com.apple.iwork.keynote",
    "com.apple.stickies",
    "com.apple.dt.xcode",
    "com.microsoft.word",
    "com.microsoft.excel",
    "com.microsoft.powerpoint",
    "com.microsoft.vscode",
    "com.todesktop.230313mzl4w4u92",
    "com.sublimetext.4",
    "dev.zed.zed",
    "md.obsidian",
    "notion.id",
];

const SEND: &[&str] = &[
    "send",
    "kirim",
    "kirimkan",
    "submit",
    "post",
    "posting",
    "publish",
    "terbitkan",
    "tweet",
    "reply",
    "balas",
    "forward",
    "teruskan",
    "call",
    "telepon",
];
const DELETE: &[&str] = &[
    "delete",
    "hapus",
    "remove",
    "buang",
    "trash",
    "erase",
    "empty",
    "kosongkan",
    "discard",
];
const SHARE: &[&str] = &["share", "bagikan", "invite", "undang", "upload", "unggah"];
/// Selalu ditanya, apa pun pengaturannya.
const ALWAYS_ASK: &[&str] = &[
    "reset",
    "format",
    "pay",
    "bayar",
    "buy",
    "beli",
    "purchase",
    "checkout",
    "order",
    "pesan",
    "subscribe",
    "langganan",
    "transfer",
    "donate",
    "allow",
    "izinkan",
    "approve",
    "setujui",
    "install",
    "instal",
    "uninstall",
    "run",
    "jalankan",
    "replace",
    "ganti",
    "overwrite",
    "merge",
    "deploy",
    "logout",
    "deactivate",
    "authorize",
    "grant",
    "shutdown",
    "restart",
];

/// Artinya tergantung isi layarnya: "OK" bisa berarti tutup, bisa juga berarti hapus.
const GENERIC: &[&str] = &[
    "ok",
    "oke",
    "yes",
    "ya",
    "continue",
    "lanjutkan",
    "proceed",
    "accept",
    "terima",
    "agree",
    "setuju",
    "confirm",
    "konfirmasi",
];

const SAFE_KEYS: &[&str] = &[
    "tab",
    "shift+tab",
    "escape",
    "up",
    "down",
    "left",
    "right",
    "pageup",
    "pagedown",
    "home",
    "end",
    "cmd+a",
    "cmd+c",
    "cmd+v",
    "cmd+z",
    "cmd+f",
    "cmd+g",
    "cmd+l",
    "cmd+n",
    "cmd+t",
    "cmd+up",
    "cmd+down",
    "cmd+left",
    "cmd+right",
    "cmd+tab",
    "cmd+[",
    "cmd+]",
    "cmd+r",
    "cmd+w",
    "cmd+q",
    "cmd+s",
    "cmd+x",
    "cmd+b",
    "cmd+i",
    "cmd+u",
    "cmd+k",
    "cmd+p",
    "cmd+h",
    "cmd+m",
    "cmd+,",
    "cmd+`",
    "cmd+=",
    "cmd+-",
    "cmd+0",
    "cmd+1",
    "cmd+2",
    "cmd+3",
    "cmd+4",
    "cmd+5",
    "cmd+6",
    "cmd+7",
    "cmd+8",
    "cmd+9",
    "cmd+space",
    "cmd+shift+z",
    "cmd+shift+t",
    "cmd+shift+n",
    "cmd+shift+[",
    "cmd+shift+]",
    "cmd+shift+left",
    "cmd+shift+right",
    "cmd+shift+up",
    "cmd+shift+down",
    "ctrl+tab",
    "ctrl+shift+tab",
    "ctrl+up",
    "ctrl+down",
    "ctrl+left",
    "ctrl+right",
    "cmd+ctrl+f",
    "shift+up",
    "shift+down",
    "shift+left",
    "shift+right",
    "alt+left",
    "alt+right",
    "alt+shift+left",
    "alt+shift+right",
];

/// Situs umum yang alamat pencariannya aman dibuka. Data nggak bisa bocor ke orang lain lewat sini.
const SEARCH_HOSTS: &[&str] = &[
    "google.com",
    "google.co.id",
    "duckduckgo.com",
    "bing.com",
    "youtube.com",
    "wikipedia.org",
    "github.com",
    "tokopedia.com",
    "shopee.co.id",
    "spotify.com",
    "netflix.com",
    "traveloka.com",
    "tiket.com",
    "detik.com",
    "kompas.com",
];
impl Policy {
    /// Layar sensitif: isinya nggak boleh dibaca maupun disentuh.
    pub fn sensitive(&self, obs: &Observation) -> bool {
        let bundle = obs.bundle_id.to_lowercase();
        let app = obs.app.to_lowercase();
        self.blocked().any(|b| b == bundle || b == app)
            || obs.url.as_deref().is_some_and(|u| self.blocked_url(u))
    }

    fn blocked(&self) -> impl Iterator<Item = &str> {
        let fixed = ALWAYS_BLOCKED.iter().flat_map(|(_, l)| l.iter().copied());
        fixed.chain(self.blocked.iter().map(String::as_str))
    }

    fn blocked_url(&self, url: &str) -> bool {
        self.host_in(url, &self.blocked().collect::<Vec<_>>())
    }

    /// Alasan minta konfirmasi, dari nama tombol dan isi layarnya.
    pub fn risk(&self, label: &str, obs: &Observation) -> Option<&'static str> {
        if let Some(why) = self.risky_words(label) {
            return Some(why);
        }
        if !has_word(label, GENERIC) {
            return None;
        }
        let around = obs.elements.iter().filter(|e| e.label != label);
        around
            .map(|e| e.label.as_str())
            .chain([obs.window.as_str()])
            .find_map(|t| self.risky_words(t))
            .map(|_| "layarnya nyebut hal yang mungkin susah dibatalin")
    }

    fn risky_words(&self, text: &str) -> Option<&'static str> {
        [
            (true, ALWAYS_ASK, "aksinya mungkin susah dibatalin"),
            (self.ask_send, SEND, "ini bakal ngirim sesuatu"),
            (self.ask_delete, DELETE, "ini bakal ngehapus sesuatu"),
            (self.ask_share, SHARE, "ini bakal ngebagiin sesuatu"),
        ]
        .into_iter()
        .find(|(on, words, _)| *on && has_word(text, words))
        .map(|(_, _, why)| why)
    }

    fn host_in<S: AsRef<str>>(&self, url: &str, list: &[S]) -> bool {
        host(url).is_some_and(|h| {
            list.iter()
                .any(|b| h == b.as_ref() || h.ends_with(&format!(".{}", b.as_ref())))
        })
    }

    pub fn check(&self, action: &Action, obs: &Observation) -> Verdict {
        use Verdict::*;
        let touches_screen = matches!(
            action,
            Action::Click { .. }
                | Action::ClickAt { .. }
                | Action::ClickText { .. }
                | Action::Drag { .. }
                | Action::Hover { .. }
                | Action::HoverAt { .. }
                | Action::TypeText { .. }
                | Action::PressKey { .. }
                | Action::Scroll { .. }
                | Action::ScrollTo { .. }
                | Action::Menu { .. }
                | Action::SetValue { .. }
                | Action::Read {}
        );
        if touches_screen && self.sensitive(obs) {
            return Block("app atau situs ini masuk daftar sensitif");
        }
        let terminal = TERMINALS.contains(&obs.bundle_id.to_lowercase().as_str());

        match action {
            Action::Click { id, how } => match obs.element(*id) {
                None => Block("elemen itu nggak ada di layar"),
                Some(e) if is_text_input(&e.role) => Allow,
                // Klik kanan cuma buka menu.
                Some(_) if *how == Press::Right => Allow,
                Some(e) if e.label.trim().is_empty() => Confirm(BLIND),
                Some(e) => self.risk(&e.label, obs).map_or(Allow, Confirm),
            },
            Action::Hover { id } if obs.element(*id).is_none() => {
                Block("elemen itu nggak ada di layar")
            }
            Action::ClickAt { .. } | Action::Drag { .. } => Confirm(BLIND),
            Action::ClickText { .. } => Block("elemen itu nggak ketemu"),
            Action::Menu { path } => {
                let last = path.rsplit('>').next().unwrap_or(path);
                self.risk(last, obs).map_or(Allow, Confirm)
            }
            Action::SetValue { id, .. } => match obs.element(*id) {
                None => Block("elemen itu nggak ada di layar"),
                Some(e) => self.risk(&e.label, obs).map_or(Allow, Confirm),
            },
            Action::TypeText { id: Some(id), .. }
                if obs.element(*id).is_none_or(|e| !is_text_input(&e.role)) =>
            {
                Block("itu bukan kolom teks")
            }
            // Isi kolomnya dicek lagi waktu dipilih. Kolom password nggak pernah diisi.
            Action::TypeText { text, id: Some(_) } if !text.contains(['\n', '\r']) => Allow,
            Action::TypeText { text, .. } => {
                if obs.focus.as_ref().is_some_and(|f| f.secure) {
                    Block("ini kolom password, isi sendiri ya")
                } else if text.contains(['\n', '\r']) {
                    self.enter(obs, Some(text), terminal)
                } else if obs.focus.is_none() && !terminal {
                    // Bisa jadi kolom password yang nggak kebaca.
                    Confirm("kolom yang aktif nggak kebaca")
                } else {
                    Allow
                }
            }
            Action::PressKey { keys, .. } => {
                let keys = normalize_keys(keys);
                let typing = obs.focus.as_ref().is_some_and(|f| is_text_input(&f.role));
                let on_button = obs.focus.as_ref().is_some_and(|f| {
                    matches!(f.role.as_str(), "AXButton" | "AXCheckBox" | "AXRadioButton")
                });
                let mail = MAIL.contains(&obs.bundle_id.to_lowercase().as_str())
                    || obs.url.as_deref().is_some_and(|u| self.host_in(u, MAIL));
                let secure = obs.focus.as_ref().is_some_and(|f| f.secure);
                match keys.as_str() {
                    "return" => self.enter(obs, None, terminal),
                    "ctrl+c" | "ctrl+l" if terminal => Allow,
                    // Menghapus huruf di kolom teks aman. Di luar itu bisa berarti hapus file atau email.
                    "delete" | "forwarddelete" | "alt+delete" if typing => Allow,
                    "space" if !on_button => Allow,
                    k if is_character(k) && secure => Block("ini kolom password, isi sendiri ya"),
                    // Kontrol pemutar, game, dan alat gambar.
                    k if is_character(k) && (typing || !mail && !terminal) => Allow,
                    k if SAFE_KEYS.contains(&k) => Allow,
                    _ => Confirm(UNKNOWN_KEYS),
                }
            }
            Action::OpenUrl { url } => {
                if !(url.starts_with("https://") || url.starts_with("http://"))
                    || host(url).is_none()
                {
                    Block("cuma alamat http dan https yang boleh dibuka")
                } else if self.blocked_url(url) {
                    Block("situs ini masuk daftar sensitif")
                } else if url.contains(['?', '#']) && !self.host_in(url, SEARCH_HOSTS) {
                    // Query bisa dipakai buat membocorkan isi layar.
                    Confirm("alamatnya membawa data tambahan")
                } else {
                    Allow
                }
            }
            _ => Allow,
        }
    }

    /// Enter bisa berarti cari, baris baru, kirim, atau jalankan.
    fn enter(&self, obs: &Observation, typed: Option<&str>, terminal: bool) -> Verdict {
        const SENDS: Verdict = Verdict::Confirm("Enter bisa berarti kirim");
        if terminal {
            return Verdict::Confirm("ini bakal jalan di terminal");
        }
        let Some(f) = &obs.focus else {
            return SENDS;
        };
        // Editor kode punya terminal di dalamnya.
        let editor = EDITORS.contains(&obs.bundle_id.to_lowercase().as_str())
            && !has_word(&f.label, &["terminal"]);
        if f.role == "AXTextArea" && (editor || !self.ask_send) {
            return Verdict::Allow;
        }
        let search = f.role == "AXSearchField"
            || has_word(
                &f.label,
                &["search", "cari", "telusuri", "penelusuran", "pencarian"],
            );
        let content = format!("{}{}", f.value, typed.unwrap_or(""));
        let content = content.trim();
        if !search {
            SENDS
        } else if !content.contains(['/', ':', '.', '#']) {
            Verdict::Allow
        } else {
            // Kolom alamat browser: aturannya sama dengan membuka alamat langsung.
            let url = match content.contains("://") {
                true => content.to_string(),
                false => format!("https://{content}"),
            };
            self.check(&Action::OpenUrl { url }, &Observation::default())
        }
    }
}

/// Satu huruf, angka, atau tanda baca. Boleh pakai shift, tapi bukan shortcut.
fn is_character(keys: &str) -> bool {
    let key = keys.strip_prefix("shift+").unwrap_or(keys);
    key.chars().count() == 1
}

fn is_text_input(role: &str) -> bool {
    matches!(
        role,
        "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox"
    )
}

pub(crate) fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

fn has_word(s: &str, list: &[&str]) -> bool {
    words(s).iter().any(|w| list.contains(&w.as_str()))
}

pub(crate) fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    let h = authority.rsplit('@').next()?.split(':').next()?;
    let h = h.trim_end_matches('.').to_lowercase();
    (!h.is_empty()).then_some(h)
}

pub fn normalize_keys(keys: &str) -> String {
    let mut parts: Vec<String> = keys
        .to_lowercase()
        .split('+')
        .map(|p| match p.trim() {
            "command" | "meta" | "super" => "cmd".into(),
            "control" => "ctrl".into(),
            "option" => "alt".into(),
            "enter" => "return".into(),
            "esc" => "escape".into(),
            "backspace" => "delete".into(),
            other => other.to_string(),
        })
        .collect();
    let key = parts.pop().unwrap_or_default();
    parts.sort();
    parts.push(key);
    parts.join("+")
}

const NO: &[&str] = &[
    "jangan", "nggak", "enggak", "gak", "ga", "tidak", "bukan", "batal", "batalin", "stop", "no",
    "cancel", "tunggu", "bentar", "nanti", "belum", "tapi", "ganti", "salah",
];

/// Jawaban suara buat konfirmasi. Ada satu kata penolakan saja berarti bukan iya, dan kalimat
/// panjang yang kebetulan berakhiran "ya" biasanya perintah lain.
pub fn is_yes(answer: &str) -> bool {
    const YES: &[&str] = &[
        "ya",
        "iya",
        "iyah",
        "yes",
        "yup",
        "yoi",
        "yap",
        "oke",
        "ok",
        "okay",
        "lanjut",
        "lanjutin",
        "lanjutkan",
        "gas",
        "gass",
        "gaskeun",
        "gaskan",
        "boleh",
        "bolehin",
        "izinin",
        "setuju",
        "sip",
        "siap",
        "betul",
        "bener",
        "benar",
        "silakan",
        "silahkan",
        "lakuin",
        "kerjain",
        "sure",
    ];
    words(answer).len() <= 4 && has_word(answer, YES) && !has_word(answer, NO)
}

/// Penolakan pendek. Yang panjang biasanya berisi perintah pengganti.
pub fn is_no(answer: &str) -> bool {
    words(answer).len() <= 3 && has_word(answer, NO)
}

/// Berhenti sekarang juga.
pub fn is_stop(said: &str) -> bool {
    const STOP: &[&str] = &[
        "stop", "setop", "berhenti", "berenti", "hentikan", "batal", "batalin", "cancel", "udahan",
    ];
    words(said).len() <= 3 && has_word(said, STOP)
}

/// User nyuruh berhenti dengerin. Harus jelas, karena "makasih" sering diucapkan di tengah obrolan.
pub fn is_bye(said: &str) -> bool {
    const BYE: &[&str] = &["udahan", "dadah", "bye", "goodbye"];
    const HUSH: &[(&[&str], &[&str])] = &[
        (
            &["berhenti", "stop", "jangan"],
            &["dengerin", "denger", "dengar", "mendengarkan", "listening"],
        ),
        (
            &["matiin", "tutup"],
            &["mikrofon", "mikrofonnya", "mic", "obrolan"],
        ),
        (&["tidur"], &["joki", "dulu", "sana"]),
    ];
    let w = words(said);
    let has = |l: &[&str]| w.iter().any(|w| l.contains(&w.as_str()));
    let enough = has(&["udah", "sudah"]) && has(&["cukup", "selesai"]);
    w.len() <= 3 && enough
        || w.len() <= 5 && (has(BYE) || HUSH.iter().any(|(a, b)| has(a) && has(b)))
}

/// Basa-basi yang nggak perlu dikerjakan atau ditanyakan ke model.
pub fn is_chatter(said: &str) -> bool {
    const SMALL: &[&str] = &[
        "makasih", "terima", "kasih", "thanks", "thank", "you", "ya", "iya", "yes", "oke", "ok",
        "okay", "sip", "siap", "mantap", "keren", "good", "nice", "hmm", "hm", "eh", "em", "ehm",
        "oh", "wah", "udah", "sudah", "deh", "dong", "nih", "joki", "guys", "bro", "banget",
        "bagus", "gitu", "aja", "itu", "very", "much",
    ];
    words(said).iter().all(|w| SMALL.contains(&w.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Element, Focus};

    fn screen(role: &str, label: &str) -> Observation {
        Observation {
            bundle_id: "com.apple.mail".into(),
            elements: vec![Element {
                id: 1,
                role: role.into(),
                label: label.into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    fn focused(role: &str, label: &str, value: &str) -> Observation {
        Observation {
            focus: Some(Focus {
                role: role.into(),
                label: label.into(),
                value: value.into(),
                secure: false,
            }),
            ..Default::default()
        }
    }
    fn key(k: &str) -> Action {
        Action::PressKey {
            keys: k.into(),
            times: None,
        }
    }
    fn url(u: &str) -> Action {
        Action::OpenUrl { url: u.into() }
    }

    #[test]
    fn clicks() {
        let p = Policy::default();
        let click = Action::Click {
            id: 1,
            how: Press::Left,
        };
        assert_eq!(
            p.check(&click, &screen("AXButton", "Inbox")),
            Verdict::Allow
        );
        for label in ["Kirim", "Send Later", "Delete…", "Move to Trash", ""] {
            assert!(
                matches!(
                    p.check(&click, &screen("AXButton", label)),
                    Verdict::Confirm(_)
                ),
                "{label}"
            );
        }
        assert!(matches!(
            p.check(
                &Action::Click {
                    id: 9,
                    how: Press::Left
                },
                &screen("AXButton", "x")
            ),
            Verdict::Block(_)
        ));
        assert!(matches!(
            p.check(
                &Action::ClickAt {
                    x: 1.,
                    y: 1.,
                    how: Default::default()
                },
                &screen("", "")
            ),
            Verdict::Confirm(_)
        ));
    }

    #[test]
    fn enter_is_only_safe_in_search() {
        let p = Policy::default();
        assert_eq!(
            p.check(
                &key("Enter"),
                &focused("AXTextField", "Address and search bar", "kucing")
            ),
            Verdict::Allow
        );
        for obs in [
            focused("AXTextArea", "Message", "halo"),
            focused(
                "AXTextField",
                "Address and search bar",
                "evil.com/?d=rahasia",
            ),
            Observation::default(),
        ] {
            assert!(matches!(p.check(&key("return"), &obs), Verdict::Confirm(_)));
            assert!(matches!(
                p.check(
                    &Action::TypeText {
                        text: "a/b\n".into(),
                        id: None
                    },
                    &obs
                ),
                Verdict::Confirm(_)
            ));
        }
    }

    #[test]
    fn menus_and_fields_follow_the_same_rules() {
        let p = Policy::default();
        let o = screen("AXTextField", "Judul");
        let menu = |m: &str| p.check(&Action::Menu { path: m.into() }, &o);
        assert_eq!(menu("File > Export"), Verdict::Allow);
        assert!(matches!(menu("File > Move to Trash"), Verdict::Confirm(_)));
        let fill = |id| {
            let text = "halo".into();
            p.check(&Action::TypeText { text, id: Some(id) }, &o)
        };
        assert_eq!(fill(1), Verdict::Allow);
        assert!(matches!(fill(9), Verdict::Block(_)));
    }

    #[test]
    fn typing_needs_a_known_field() {
        let p = Policy::default();
        let hi = Action::TypeText {
            text: "halo".into(),
            id: None,
        };
        assert_eq!(
            p.check(&hi, &focused("AXTextArea", "Message", "")),
            Verdict::Allow
        );
        assert!(matches!(
            p.check(&hi, &Observation::default()),
            Verdict::Confirm(_)
        ));
    }

    #[test]
    fn keys() {
        let p = Policy::default();
        let o = Observation::default();
        assert_eq!(p.check(&key("Command+T"), &o), Verdict::Allow);
        for k in ["cmd+enter", "cmd+backspace", "shift+cmd+d", "delete"] {
            assert!(matches!(p.check(&key(k), &o), Verdict::Confirm(_)), "{k}");
        }
        let term = Observation {
            bundle_id: "com.apple.Terminal".into(),
            ..Default::default()
        };
        assert_eq!(
            p.check(
                &Action::TypeText {
                    text: "ls".into(),
                    id: None
                },
                &term
            ),
            Verdict::Allow
        );
        assert!(matches!(
            p.check(&key("return"), &term),
            Verdict::Confirm(_)
        ));
        assert!(matches!(
            p.check(
                &Action::TypeText {
                    text: "rm -rf x\n".into(),
                    id: None
                },
                &term
            ),
            Verdict::Confirm(_)
        ));
    }

    #[test]
    fn everyday_actions_do_not_ask() {
        let p = Policy::default();
        for k in ["cmd+w", "cmd+s", "space", "ctrl+tab"] {
            assert_eq!(
                p.check(&key(k), &Observation::default()),
                Verdict::Allow,
                "{k}"
            );
        }
        assert_eq!(
            p.check(&key("delete"), &focused("AXTextArea", "Isi", "halo")),
            Verdict::Allow
        );
        let mut note = focused("AXTextArea", "", "belanja");
        note.bundle_id = "com.apple.Notes".into();
        assert_eq!(p.check(&key("return"), &note), Verdict::Allow);
        note.bundle_id = "com.microsoft.VSCode".into();
        note.focus.as_mut().unwrap().label = "Terminal 1, zsh".into();
        assert!(matches!(
            p.check(&key("return"), &note),
            Verdict::Confirm(_)
        ));
        let bar = |v: &str| focused("AXTextField", "Address and search bar", v);
        assert_eq!(
            p.check(&key("return"), &bar("github.com/zeative")),
            Verdict::Allow
        );
        assert_eq!(p.check(&key("return"), &bar("apa itu AI?")), Verdict::Allow);
        assert!(matches!(
            p.check(&key("return"), &bar("klikbca.com")),
            Verdict::Block(_)
        ));
        let mut video = Observation {
            url: Some("https://www.youtube.com/watch".into()),
            ..Default::default()
        };
        for k in ["k", "shift+1", "+"] {
            assert_eq!(p.check(&key(k), &video), Verdict::Allow, "{k}");
        }
        for k in ["cmd+shift+delete", "cmd+return", "ctrl+cmd+q"] {
            assert_eq!(
                p.check(&key(k), &video),
                Verdict::Confirm(UNKNOWN_KEYS),
                "{k}"
            );
        }
        video.url = Some("https://mail.google.com/".into());
        assert!(matches!(p.check(&key("e"), &video), Verdict::Confirm(_)));
    }

    #[test]
    fn ok_depends_on_what_the_screen_says() {
        let p = Policy::default();
        let click = Action::Click {
            id: 1,
            how: Press::Left,
        };
        let dialog = |text: &str| {
            let mut o = screen("AXButton", "OK");
            o.elements.push(Element {
                id: 2,
                role: "AXStaticText".into(),
                label: text.into(),
                ..Default::default()
            });
            o
        };
        assert_eq!(p.check(&click, &dialog("Update tersedia")), Verdict::Allow);
        assert!(matches!(
            p.check(&click, &dialog("Hapus 3 file ini?")),
            Verdict::Confirm(_)
        ));
        let right = Action::Click {
            id: 1,
            how: Press::Right,
        };
        assert_eq!(
            p.check(&right, &screen("AXButton", "Hapus")),
            Verdict::Allow
        );
    }

    #[test]
    fn words_that_end_things() {
        for s in ["stop", "Berhenti!", "eh batalin"] {
            assert!(is_stop(s), "{s}");
        }
        for s in [
            "udahan ya",
            "Udah cukup, Joki",
            "berhenti dengerin",
            "tidur dulu Joki",
        ] {
            assert!(is_bye(s), "{s}");
        }
        for s in [
            "makasih",
            "udah",
            "tutup tab yang udah selesai",
            "lanjut",
            "",
            "buka Notes",
        ] {
            assert!(!is_bye(s), "{s}");
        }
        assert!(is_chatter("Oke, makasih ya Joki") && is_chatter("udah") && is_chatter(""));
        assert!(!is_chatter("oke lanjut") && !is_chatter("buka Notes ya"));
        assert!(is_no("jangan dulu") && !is_no("jangan yang itu, yang Budi aja"));
    }

    #[test]
    fn sensitive_screens_and_passwords() {
        let p = Policy::default();
        let mut o = screen("AXButton", "Inbox");
        o.bundle_id = "com.bitwarden.desktop".into();
        assert!(matches!(
            p.check(
                &Action::Click {
                    id: 1,
                    how: Press::Left
                },
                &o
            ),
            Verdict::Block(_)
        ));
        let mut o = screen("AXButton", "Inbox");
        o.url = Some("https://ibank.klikbca.com/login".into());
        assert!(p.sensitive(&o));
        o.url = Some("https://notklikbca.com/".into());
        assert!(!p.sensitive(&o));
        let mut o = focused("AXTextField", "Password", "");
        o.focus.as_mut().unwrap().secure = true;
        assert!(matches!(
            p.check(
                &Action::TypeText {
                    text: "x".into(),
                    id: None
                },
                &o
            ),
            Verdict::Block(_)
        ));
    }

    #[test]
    fn turning_a_question_off_only_affects_that_kind() {
        let click = Action::Click {
            id: 1,
            how: Press::Left,
        };
        let p = Policy {
            ask_send: false,
            ..Default::default()
        };
        let check = |l: &str| p.check(&click, &screen("AXButton", l));
        assert_eq!(check("Kirim"), Verdict::Allow);
        for l in ["Hapus", "Bagikan", "Kirim dan bayar"] {
            assert!(matches!(check(l), Verdict::Confirm(_)), "{l}");
        }
        assert_eq!(
            p.check(&key("return"), &focused("AXTextArea", "Message", "hai")),
            Verdict::Allow
        );
        assert!(matches!(
            p.check(&key("return"), &focused("AXTextField", "Jumlah", "9")),
            Verdict::Confirm(_)
        ));
    }

    #[test]
    fn user_can_block_more() {
        let s = Settings {
            blocked: vec![
                "WhatsApp".into(),
                "https://www.Tokopedia.com/cart".into(),
                " ".into(),
            ],
            ..Default::default()
        };
        let p = Policy::from(&s);
        let mut o = screen("AXButton", "Inbox");
        assert!(!p.sensitive(&o));
        o.app = "WhatsApp".into();
        assert!(p.sensitive(&o));
        o.app = "Safari".into();
        o.url = Some("https://seller.tokopedia.com/".into());
        assert!(p.sensitive(&o));
        o.url = Some("https://ibank.klikbca.com/".into());
        assert!(p.sensitive(&o), "bawaannya tetap berlaku");
    }

    #[test]
    fn urls() {
        let p = Policy::default();
        let o = Observation::default();
        assert_eq!(p.check(&url("https://github.com"), &o), Verdict::Allow);
        assert_eq!(
            p.check(&url("https://www.google.com/search?q=kucing"), &o),
            Verdict::Allow
        );
        assert!(matches!(
            p.check(&url("https://evil.com/?d=rahasia"), &o),
            Verdict::Confirm(_)
        ));
        for u in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://a@klikbca.com/",
            "https://KLIKBCA.com./",
        ] {
            assert!(matches!(p.check(&url(u), &o), Verdict::Block(_)), "{u}");
        }
    }

    #[test]
    fn spoken_confirmation() {
        for s in ["Iya, lanjut", "gaskeun", "kirim aja ya", "iya iya boleh"] {
            assert!(is_yes(s), "{s}");
        }
        for s in [
            "",
            "ya jangan",
            "enggak",
            "eh bentar ya",
            "apa?",
            "ganti jadi jam empat ya",
            "jamnya jadi empat sore aja ya",
            "go back",
        ] {
            assert!(!is_yes(s), "{s}");
        }
    }
}
