use crate::settings::Settings;
use crate::types::{Action, Observation};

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

/// Izin yang berlaku buat satu app selama satu tugas.
pub const FREEHAND: &str =
    "targetnya ditebak dari gambar, jadi izinnya berlaku buat app ini sampai tugasnya selesai";

const TERMINALS: &[&str] = &[
    "com.apple.terminal",
    "com.googlecode.iterm2",
    "dev.warp.warp-stable",
    "com.mitchellh.ghostty",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "com.github.wez.wezterm",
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
    "accept",
    "terima",
    "agree",
    "setuju",
    "approve",
    "setujui",
    "confirm",
    "konfirmasi",
    "ok",
    "oke",
    "yes",
    "ya",
    "continue",
    "lanjutkan",
    "proceed",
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
];

const SEARCH_HOSTS: &[&str] = &["google.com", "duckduckgo.com", "bing.com", "youtube.com"];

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

    /// Alasan minta konfirmasi, dari nama tombolnya.
    pub fn risk(&self, label: &str) -> Option<&'static str> {
        [
            (true, ALWAYS_ASK, "aksinya mungkin susah dibatalin"),
            (self.ask_send, SEND, "ini bakal ngirim sesuatu"),
            (self.ask_delete, DELETE, "ini bakal ngehapus sesuatu"),
            (self.ask_share, SHARE, "ini bakal ngebagiin sesuatu"),
        ]
        .into_iter()
        .find(|(on, words, _)| *on && has_word(label, words))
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
                | Action::TypeText { .. }
                | Action::PressKey { .. }
                | Action::Scroll { .. }
        );
        if touches_screen && self.sensitive(obs) {
            return Block("app atau situs ini masuk daftar sensitif");
        }
        let terminal = TERMINALS.contains(&obs.bundle_id.to_lowercase().as_str());

        match action {
            Action::Click { id } => match obs.element(*id) {
                None => Block("elemen itu nggak ada di layar"),
                Some(e) if is_text_input(&e.role) => Allow,
                Some(e) if e.label.trim().is_empty() => Confirm("tombolnya nggak punya nama"),
                Some(e) => self.risk(&e.label).map_or(Allow, Confirm),
            },
            Action::ClickAt { .. } | Action::Drag { .. } => Confirm(FREEHAND),
            Action::ClickText { .. } => Block("elemen itu nggak ketemu"),
            Action::TypeText { text } => {
                if obs.focus.as_ref().is_some_and(|f| f.secure) {
                    Block("ini kolom password, isi sendiri ya")
                } else if terminal {
                    Confirm("ini terminal")
                } else if obs.focus.is_none() {
                    // Bisa jadi kolom password yang nggak kebaca.
                    Confirm("kolom yang aktif nggak kebaca")
                } else if text.contains(['\n', '\r']) {
                    self.enter(obs, Some(text))
                } else {
                    Allow
                }
            }
            Action::PressKey { keys } => {
                let keys = normalize_keys(keys);
                if terminal {
                    Confirm("ini terminal")
                } else if keys == "return" {
                    self.enter(obs, None)
                } else if SAFE_KEYS.contains(&keys.as_str()) {
                    Allow
                } else {
                    Confirm("shortcut ini belum masuk daftar aman")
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

    /// Enter bisa berarti "cari" atau "kirim". Aman cuma di kolom pencarian.
    fn enter(&self, obs: &Observation, typed: Option<&str>) -> Verdict {
        let Some(f) = &obs.focus else {
            return Verdict::Confirm("Enter bisa berarti kirim");
        };
        let search = f.role == "AXSearchField"
            || has_word(
                &f.label,
                &["search", "cari", "telusuri", "penelusuran", "pencarian"],
            );
        // Tanpa konfirmasi kirim, Enter di kotak pesan dianggap memang mau dikirim.
        if f.role == "AXTextArea" && !self.ask_send {
            return Verdict::Allow;
        }
        let content = format!("{}{}", f.value, typed.unwrap_or(""));
        if search && !content.contains(['?', '/', ':']) {
            Verdict::Allow
        } else {
            Verdict::Confirm("Enter bisa berarti kirim")
        }
    }
}

fn is_text_input(role: &str) -> bool {
    matches!(
        role,
        "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox"
    )
}

fn words(s: &str) -> Vec<String> {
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

/// Jawaban suara buat konfirmasi. Ada satu kata penolakan saja berarti batal.
pub fn is_yes(answer: &str) -> bool {
    const YES: &[&str] = &[
        "ya", "iya", "yes", "oke", "ok", "okay", "lanjut", "gas", "boleh", "setuju",
    ];
    const NO: &[&str] = &[
        "jangan", "nggak", "enggak", "gak", "ga", "tidak", "bukan", "batal", "batalin", "stop",
        "no", "cancel", "tunggu", "bentar", "nanti", "belum",
    ];
    has_word(answer, YES) && !has_word(answer, NO)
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
        Action::PressKey { keys: k.into() }
    }
    fn url(u: &str) -> Action {
        Action::OpenUrl { url: u.into() }
    }

    #[test]
    fn clicks() {
        let p = Policy::default();
        let click = Action::Click { id: 1 };
        assert_eq!(
            p.check(&click, &screen("AXButton", "Inbox")),
            Verdict::Allow
        );
        for label in ["Kirim", "Send Later", "Delete…", "Move to Trash", "OK", ""] {
            assert!(
                matches!(
                    p.check(&click, &screen("AXButton", label)),
                    Verdict::Confirm(_)
                ),
                "{label}"
            );
        }
        assert!(matches!(
            p.check(&Action::Click { id: 9 }, &screen("AXButton", "x")),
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
                        text: "a/b\n".into()
                    },
                    &obs
                ),
                Verdict::Confirm(_)
            ));
        }
    }

    #[test]
    fn typing_needs_a_known_field() {
        let p = Policy::default();
        let hi = Action::TypeText {
            text: "halo".into(),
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
        for k in [
            "cmd+enter",
            "cmd+backspace",
            "shift+cmd+d",
            "cmd+q",
            "space",
        ] {
            assert!(matches!(p.check(&key(k), &o), Verdict::Confirm(_)), "{k}");
        }
        let term = Observation {
            bundle_id: "com.apple.Terminal".into(),
            ..Default::default()
        };
        assert!(matches!(p.check(&key("cmd+v"), &term), Verdict::Confirm(_)));
        assert!(matches!(
            p.check(&Action::TypeText { text: "ls".into() }, &term),
            Verdict::Confirm(_)
        ));
    }

    #[test]
    fn sensitive_screens_and_passwords() {
        let p = Policy::default();
        let mut o = screen("AXButton", "Inbox");
        o.bundle_id = "com.bitwarden.desktop".into();
        assert!(matches!(
            p.check(&Action::Click { id: 1 }, &o),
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
            p.check(&Action::TypeText { text: "x".into() }, &o),
            Verdict::Block(_)
        ));
    }

    #[test]
    fn turning_a_question_off_only_affects_that_kind() {
        let click = Action::Click { id: 1 };
        let p = Policy {
            ask_send: false,
            ..Default::default()
        };
        let check = |l: &str| p.check(&click, &screen("AXButton", l));
        assert_eq!(check("Kirim"), Verdict::Allow);
        for l in ["Hapus", "Bagikan", "Kirim dan bayar", "OK"] {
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
        assert!(is_yes("Iya, lanjut"));
        for s in ["", "ya jangan", "enggak", "eh bentar ya", "apa?"] {
            assert!(!is_yes(s), "{s}");
        }
    }
}
