use crate::script::{danger, Danger};
use crate::settings::{Mode, Settings};
use crate::system::{system, System};
use crate::types::{Action, Around, Element, Focus, Observation, Press};

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Allow,
    Confirm(&'static str),
    Block(&'static str),
}

/// Deterministic rules outside the model. What is blocked applies in all modes.
#[derive(Clone)]
pub struct Policy {
    pub mode: Mode,
    /// Everything the user said in this task. What was explicitly requested does not need to be
    /// asked again.
    pub said: String,
    pub ask_send: bool,
    pub ask_delete: bool,
    pub ask_share: bool,
    /// Additions from the user: app names, bundle ids, or sites.
    pub blocked: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            mode: Mode::Auto,
            said: String::new(),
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
            mode: s.mode,
            said: String::new(),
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

/// `https://www.Situs.com/login` becomes `situs.com`.
fn plain(entry: &str) -> String {
    let e = entry.trim().to_lowercase();
    let h = if e.contains("://") {
        host(&e).unwrap_or(e)
    } else {
        e
    };
    let h = h.strip_prefix("www.").unwrap_or(&h);
    // An app name may contain a slash, a site address is cut there.
    match h.split_once('/') {
        Some((site, _)) if site.contains('.') => site.into(),
        _ => h.into(),
    }
}

/// Always blocked and cannot be turned off: password managers, wallets, and banks.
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

/// The reason in manual mode. Empty, because everything is asked.
const EVERYTHING: &str = "";
const NO_FIELD: &str = "I can't read the active field";
const EXTRA_DATA: &str = "the address carries extra data";
const MAY_SEND: &str = "Enter may send it";
const UPLOADS: &str = "the file will leave this Mac";
/// The user themselves named the file.
const MEANS_FILES: &[&str] = &[
    "upload",
    "uploadin",
    "unggah",
    "lampirin",
    "lampirkan",
    "lampiran",
    "attach",
    "attachment",
    "masukin",
    "masukkan",
    "import",
    "file",
    "filenya",
    "foto",
    "gambar",
    "video",
    "dokumen",
    "pdf",
    "kirim",
    "kirimin",
    "pasang",
    "tempel",
    "photo",
    "picture",
    "image",
    "document",
];
const IN_TERMINAL: &str = "this will run in the terminal";

const BLIND: &str = "I can't tell what this button is";
const UNKNOWN_KEYS: &str = "I don't know this shortcut";

/// Here a single letter can mean archiving or deleting an email.
const MAIL: &[&str] = &[
    "mail.google.com",
    "outlook.live.com",
    "outlook.office.com",
    "mail.yahoo.com",
    "com.apple.mail",
    "com.microsoft.outlook",
];

/// The reason the user reads, in their language. Reasons are written in English and
/// translated here when the user speaks Indonesian.
pub fn explain(why: &'static str) -> &'static str {
    const INDONESIAN: &[(&str, &str)] = &[
        (
            "the screen mentions something that may be hard to undo",
            "layarnya nyebut hal yang mungkin susah dibatalin",
        ),
        (
            "this may be hard to undo",
            "aksinya mungkin susah dibatalin",
        ),
        ("this will send something", "ini bakal ngirim sesuatu"),
        ("this will delete something", "ini bakal ngehapus sesuatu"),
        ("this will share something", "ini bakal ngebagiin sesuatu"),
        (
            "this app or site is on the blocked list",
            "app atau situs ini masuk daftar sensitif",
        ),
        (
            "this site is on the blocked list",
            "situs ini masuk daftar sensitif",
        ),
        (
            "that element is not on screen",
            "elemen itu nggak ada di layar",
        ),
        ("that element was not found", "elemen itu nggak ketemu"),
        ("that is not a text field", "itu bukan kolom teks"),
        (
            "this is a password field, fill it in yourself",
            "ini kolom password, isi sendiri ya",
        ),
        (
            "I can't read the active field",
            "kolom yang aktif nggak kebaca",
        ),
        (
            "only http and https addresses can be opened",
            "cuma alamat http dan https yang boleh dibuka",
        ),
        (
            "that file holds passwords or keys",
            "file itu nyimpen password atau kunci",
        ),
        (
            "the file will leave this Mac",
            "file-nya bakal keluar dari laptop",
        ),
        (
            "the address carries extra data",
            "alamatnya membawa data tambahan",
        ),
        ("Enter may send it", "Enter bisa berarti kirim"),
        (
            "this will run in the terminal",
            "ini bakal jalan di terminal",
        ),
        (
            "I can't tell what this button is",
            "tombolnya nggak bisa kupastiin namanya",
        ),
        ("I don't know this shortcut", "shortcut ini belum kukenal"),
        (
            "this code could erase the laptop",
            "kodenya bisa ngehapus isi laptop",
        ),
        (
            "this code touches passwords or laptop security",
            "kodenya nyentuh password atau keamanan laptop",
        ),
        (
            "this code asks for admin access",
            "kodenya minta akses admin",
        ),
        ("this code deletes something", "kodenya ngehapus sesuatu"),
        (
            "this code sends or presses something",
            "kodenya ngirim atau mencet sesuatu",
        ),
        (
            "this code changes laptop settings",
            "kodenya ngubah setelan laptop",
        ),
        ("this code uses the internet", "kodenya pakai internet"),
        (
            "this code runs other programs",
            "kodenya menjalankan program lain",
        ),
    ];
    if crate::lang::is_english() {
        return match why == UPLOADS && system() != System::Mac {
            true => "the file will leave this computer",
            false => why,
        };
    }
    INDONESIAN
        .iter()
        .find(|(id, _)| *id == why)
        .map_or(why, |(_, indonesian)| indonesian)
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

/// In these apps Enter only makes a new line.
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
/// Always asked, whatever the settings.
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

/// In auto mode, money matters are always asked, even if the user asked for them.
const MONEY: &[&str] = &[
    "pay",
    "bayar",
    "buy",
    "beli",
    "purchase",
    "checkout",
    "subscribe",
    "langganan",
    "transfer",
    "donate",
];
/// In auto mode, the rest of `ALWAYS_ASK` is let through. This one is still asked, unless
/// requested.
const SERIOUS: &[&str] = &[
    "reset",
    "install",
    "instal",
    "uninstall",
    "deploy",
    "merge",
    "logout",
    "deactivate",
    "authorize",
    "grant",
    "shutdown",
    "restart",
    "overwrite",
];
/// Deleting these is easy to undo or recreate.
const TRIVIAL: &[&str] = &[
    "opsi",
    "option",
    "options",
    "pilihan",
    "pertanyaan",
    "question",
    "baris",
    "row",
    "kolom",
    "column",
    "filter",
    "filters",
    "tag",
    "tags",
    "label",
    "format",
    "formatting",
    "highlight",
    "pencarian",
    "search",
    "teks",
    "text",
    "kata",
    "word",
    "karakter",
    "character",
    "bagian",
    "section",
    "gambar",
    "shape",
];
const MEANS_SEND: &[&str] = &[
    "kirimin",
    "bilang",
    "bilangin",
    "kasih",
    "kabarin",
    "kabari",
    "chat",
    "jawab",
    "tell",
    "say",
    "message",
    "text",
    "email",
    "wa",
    "sms",
    "dm",
    "komen",
    "komentar",
    "comment",
    "telpon",
    "telepon",
    "answer",
    "sampaikan",
    "sampein",
    "ajak",
    "tanya",
    "tanyain",
    "ask",
    "hubungi",
];
const MEANS_DELETE: &[&str] = &[
    "hapusin",
    "apus",
    "apusin",
    "buangin",
    "kosongin",
    "bersihin",
    "bersihkan",
    "clean",
    "clear",
    "ilangin",
    "hilangkan",
];
const MEANS_SHARE: &[&str] = &[
    "bagiin", "sharing", "undangin", "ngundang", "uploadin", "unggahin", "kirimin",
];
/// Here Enter usually sends straight to another person.
const CHATS: &[&str] = &[
    "net.whatsapp.whatsapp",
    "com.apple.mobilesms",
    "com.tinyspeck.slackmacgap",
    "ru.keepcoder.telegram",
    "org.telegram.desktop",
    "com.hnc.discord",
    "com.microsoft.teams2",
    "jp.naver.line.mac",
    "us.zoom.xos",
    "web.whatsapp.com",
    "web.telegram.org",
    "discord.com",
    "slack.com",
    "teams.microsoft.com",
    "messenger.com",
    "instagram.com",
    "x.com",
    "twitter.com",
    "facebook.com",
    "linkedin.com",
];

/// The meaning depends on what is on the screen: "OK" can mean close, or it can mean delete.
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

/// Common sites whose search addresses are safe to open. Data cannot leak to other people through
/// them.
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
    /// A sensitive screen: its content must be neither read nor touched.
    pub fn sensitive(&self, obs: &Observation) -> bool {
        let bundle = obs.bundle_id.to_lowercase();
        let app = obs.app.to_lowercase();
        self.blocked().any(|b| b == bundle || b == app)
            || obs.url.as_deref().is_some_and(|u| self.blocked_url(u))
    }

    /// The same, by the names alone.
    pub fn is_private(&self, app: &str, bundle: &str, url: Option<&String>) -> bool {
        self.sensitive(&Observation {
            app: app.into(),
            bundle_id: bundle.into(),
            url: url.cloned(),
            ..Default::default()
        })
    }

    /// Remove sensitive windows and apps from what the model sees on other screens.
    pub fn hide_private(&self, around: &mut Around) {
        let hidden =
            |app: &str, bundle: &str, url: Option<&String>| self.is_private(app, bundle, url);
        let all = std::mem::take(&mut around.windows).into_iter();
        let (open, secret): (Vec<_>, Vec<_>) =
            all.partition(|w| w.own || !hidden(&w.app, &w.bundle_id, w.url.as_ref()));
        around.windows = open;
        // Not even the name of an app nobody may know about. A browser is not one.
        let secret = secret.iter().filter(|w| hidden(&w.app, &w.bundle_id, None));
        let secret: Vec<&str> = secret.map(|w| w.app.as_str()).collect();
        for w in &mut around.windows {
            w.behind.retain(|app| !secret.contains(&app.as_str()));
        }
        around.pointed = around
            .pointed
            .take()
            .filter(|p| !hidden(&p.app, &p.bundle_id, None));
    }

    fn blocked(&self) -> impl Iterator<Item = &str> {
        let fixed = ALWAYS_BLOCKED.iter().flat_map(|(_, l)| l.iter().copied());
        fixed.chain(self.blocked.iter().map(String::as_str))
    }

    fn blocked_url(&self, url: &str) -> bool {
        self.host_in(url, &self.blocked().collect::<Vec<_>>())
    }

    /// What to do with this action, according to the mode.
    pub fn check(&self, action: &Action, obs: &Observation) -> Verdict {
        match (self.mode, self.careful(action, obs)) {
            (Mode::Full, Verdict::Confirm(_)) => Verdict::Allow,
            (Mode::Manual, Verdict::Allow) if changes_something(action) => {
                Verdict::Confirm(EVERYTHING)
            }
            (Mode::Auto, Verdict::Confirm(why)) if !self.worth_asking(why, action, obs) => {
                Verdict::Allow
            }
            (_, v) => v,
        }
    }

    /// The reason to ask permission for a button with this name, according to the mode.
    pub fn risk(&self, label: &str, obs: &Observation) -> Option<&'static str> {
        let why = self.any_risk(label, obs)?;
        match self.mode {
            Mode::Manual => Some(why),
            Mode::Auto => self.serious(label, obs).then_some(why),
            Mode::Full => None,
        }
    }

    fn worth_asking(&self, why: &str, action: &Action, obs: &Observation) -> bool {
        match (why, action) {
            (BLIND | NO_FIELD, _) => false,
            (IN_TERMINAL, _) => true,
            (UPLOADS, _) => !self.meant(SEND, MEANS_FILES) && !self.meant(SHARE, MEANS_SHARE),

            // Code can stray far from what was requested, so this one is always asked in auto mode.
            (_, Action::Run { .. }) => true,
            (EXTRA_DATA, Action::OpenUrl { url }) => {
                // A short one is not enough to leak the screen's content.
                url.split_once(['?', '#'])
                    .is_some_and(|(_, q)| q.len() > 60)
            }
            (MAY_SEND, _) => self.in_chat(obs) && self.ask_send && !self.meant(SEND, MEANS_SEND),
            (UNKNOWN_KEYS, Action::PressKey { keys, .. }) => match normalize_keys(keys).as_str() {
                k if k.ends_with("delete") => self.ask_delete && !self.meant(DELETE, MEANS_DELETE),
                k if k.ends_with("return") => self.ask_send && !self.meant(SEND, MEANS_SEND),
                // Logging out, locking the screen, and force quitting an app.
                k => k.ends_with("+q") || k.ends_with("escape"),
            },
            (_, Action::Menu { path }) => {
                self.serious(path.rsplit('>').next().unwrap_or(path), obs)
            }
            (_, Action::Click { id, .. } | Action::SetValue { id, .. }) => {
                obs.element(*id).is_none_or(|e| self.serious(&e.label, obs))
            }
            _ => true,
        }
    }

    /// Truly serious, and not what the user asked for.
    fn serious(&self, label: &str, obs: &Observation) -> bool {
        // "Rani, udah aku transfer ya" is a chat line, and "Buy MacBook Air" is a tab title. A real
        // payment is a short button.
        let calm = |e: &Element| {
            const LISTS: &[&str] = &[
                "AXRow",
                "AXCell",
                "AXTab",
                "AXRadioButton",
                "AXStaticText",
                "AXImage",
                "AXCheckBox",
                "AXSeenText",
            ];
            e.label == label && LISTS.contains(&e.role.as_str())
        };
        let button = !obs.elements.iter().any(calm) && label.split_whitespace().count() <= 5;
        let deletes = |t: &str| self.ask_delete && has_word(t, DELETE) && !has_word(t, TRIVIAL);
        let pays = button && has_word(label, MONEY);
        if pays || button && deletes(label) && !self.meant(DELETE, MEANS_DELETE) {
            return true;
        }
        let asked = |w: &&str| has_word(&self.said, &[*w]);
        if button && SERIOUS.iter().any(|w| has_word(label, &[*w]) && !asked(w)) {
            return true;
        }
        if button && self.ask_send && has_word(label, SEND) && !self.meant(SEND, MEANS_SEND)
            || button && self.ask_share && has_word(label, SHARE) && !self.meant(SHARE, MEANS_SHARE)
        {
            return true;
        }
        // "OK" in a dialog box: the message is read, not the other buttons on the screen.
        let texts = obs.elements.iter().filter(|e| e.role == "AXStaticText");
        has_word(label, GENERIC)
            && texts
                .map(|e| e.label.as_str())
                .any(|t| has_word(t, MONEY) || deletes(t) && !self.meant(DELETE, MEANS_DELETE))
    }

    /// The user did ask for that.
    fn meant(&self, words: &[&str], also: &[&str]) -> bool {
        has_word(&self.said, words) || has_word(&self.said, also)
    }

    fn in_chat(&self, obs: &Observation) -> bool {
        let bundle = obs.bundle_id.to_lowercase();
        let known = |l: &[&str]| {
            l.contains(&bundle.as_str()) || obs.url.as_deref().is_some_and(|u| self.host_in(u, l))
        };
        known(CHATS) || known(MAIL)
    }

    /// The reason to ask for confirmation, from the button name and the screen content.
    pub(crate) fn any_risk(&self, label: &str, obs: &Observation) -> Option<&'static str> {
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
            .map(|_| "the screen mentions something that may be hard to undo")
    }

    fn risky_words(&self, text: &str) -> Option<&'static str> {
        [
            (true, ALWAYS_ASK, "this may be hard to undo"),
            (self.ask_send, SEND, "this will send something"),
            (self.ask_delete, DELETE, "this will delete something"),
            (self.ask_share, SHARE, "this will share something"),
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

    /// The most careful judgment, before being adjusted to the mode.
    fn careful(&self, action: &Action, obs: &Observation) -> Verdict {
        use Verdict::*;
        let touches_screen = matches!(
            action,
            Action::Click { .. }
                | Action::ClickAt { .. }
                | Action::ClickText { .. }
                | Action::Drag { .. }
                | Action::Gesture { .. }
                | Action::Draw { .. }
                | Action::Reflex { .. }
                | Action::Hover { .. }
                | Action::HoverAt { .. }
                | Action::TypeText { .. }
                | Action::PressKey { .. }
                | Action::Scroll { .. }
                | Action::ScrollTo { .. }
                | Action::Menu { .. }
                | Action::SetValue { .. }
                | Action::Mark { .. }
                | Action::ReadCells { .. }
                | Action::ReadDocument { .. }
                | Action::WriteDocument { .. }
                | Action::WriteCells { .. }
                | Action::GiveFiles { .. }
                | Action::Read { .. }
        );
        if touches_screen && self.sensitive(obs) {
            return Block("this app or site is on the blocked list");
        }
        let terminal = TERMINALS.contains(&obs.bundle_id.to_lowercase().as_str());

        match action {
            Action::GiveFiles { paths, .. } if paths.iter().any(|p| is_secret(p)) => {
                Block("that file holds passwords or keys")
            }
            Action::WatchFile { path, .. } if is_secret(path) => {
                Block("that file holds passwords or keys")
            }
            // Web pages and chat apps mean the file leaves the Mac.
            Action::GiveFiles { .. } if obs.url.is_some() || self.in_chat(obs) => Confirm(UPLOADS),
            Action::Run { app, code, .. } => {
                let there = Observation {
                    app: app.clone(),
                    ..Default::default()
                };
                if self.sensitive(&there) {
                    return Block("this app or site is on the blocked list");
                }
                match danger(code) {
                    Danger::Never(why) => Block(why),
                    Danger::Reaches(why) => Confirm(why),
                    Danger::Edits | Danger::None => Allow,
                }
            }
            Action::Click { id, how } => match obs.element(*id) {
                None => Block("that element is not on screen"),
                Some(e) if is_text_input(&e.role) => Allow,
                // A right click only opens a menu.
                Some(_) if *how == Press::Right => Allow,
                Some(e) if e.label.trim().is_empty() => Confirm(BLIND),
                Some(e) => self.any_risk(&e.label, obs).map_or(Allow, Confirm),
            },
            Action::Hover { id } | Action::Mark { id, .. } if obs.element(*id).is_none() => {
                Block("that element is not on screen")
            }
            Action::ClickAt { .. } | Action::Drag { .. } | Action::Draw { .. } => Confirm(BLIND),
            Action::Reflex { rule } => {
                let all = std::iter::once(rule).chain(&rule.also);
                let keys = all.flat_map(|r| std::iter::once(&r.keys).chain(&r.arrows));
                let mut worst = Confirm(BLIND);
                for k in keys.filter(|k| !k.trim().is_empty()) {
                    let press = Action::PressKey {
                        keys: k.clone(),
                        times: None,
                    };
                    match self.check(&press, obs) {
                        b @ Block(_) => return b,
                        c @ Confirm(_) => worst = c,
                        Allow => {}
                    }
                }
                worst
            }
            // Each hand is judged separately, and the riskiest decides.
            Action::Gesture { hands, .. } => {
                let mut worst = Allow;
                for h in hands {
                    let keys = (!h.keys.trim().is_empty()).then(|| Action::PressKey {
                        keys: h.keys.clone(),
                        times: None,
                    });
                    let spot = h.path.first().map(|p| Action::ClickAt {
                        x: p[0],
                        y: p[1],
                        how: Press::Left,
                    });
                    for a in keys.into_iter().chain(spot) {
                        match self.check(&a, obs) {
                            b @ Block(_) => return b,
                            c @ Confirm(_) => worst = c,
                            Allow => {}
                        }
                    }
                }
                worst
            }
            Action::ClickText { .. } => Block("that element was not found"),
            Action::Menu { path } => {
                let last = path.rsplit('>').next().unwrap_or(path);
                self.any_risk(last, obs).map_or(Allow, Confirm)
            }
            Action::SetValue { id, .. } => match obs.element(*id) {
                None => Block("that element is not on screen"),
                Some(e) => self.any_risk(&e.label, obs).map_or(Allow, Confirm),
            },
            Action::TypeText { id: Some(id), .. }
                if obs
                    .element(*id)
                    .is_none_or(|e| !is_text_input(&e.role) && !e.role.starts_with("AXSeen")) =>
            {
                Block("that is not a text field")
            }
            // A newline in the middle is pasted as is, so only the one at the end counts as Enter.
            // A terminal can run it immediately.
            Action::TypeText {
                text, id: Some(id), ..
            } => {
                let field = obs.element(*id).map(|e| Focus {
                    role: e.role.clone(),
                    label: e.label.clone(),
                    value: e.value.clone(),
                    secure: false,
                });
                let there = Observation {
                    focus: field,
                    bundle_id: obs.bundle_id.clone(),
                    url: obs.url.clone(),
                    ..Default::default()
                };
                match enters(text, terminal) {
                    true => self.enter(&there, Some(text), terminal),
                    // The content of the field is checked again when it is selected. A password
                    // field is never filled.
                    false => Allow,
                }
            }
            Action::TypeText { text, .. } => {
                if obs.focus.as_ref().is_some_and(|f| f.secure) {
                    Block("this is a password field, fill it in yourself")
                } else if enters(text, terminal) {
                    self.enter(obs, Some(text), terminal)
                } else if obs.focus.is_none() && !terminal {
                    // It may be a password field that could not be read.
                    Confirm(NO_FIELD)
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
                    // Deleting characters in a text field is safe. Beyond that it can mean deleting
                    // a file or email.
                    "delete" | "forwarddelete" | "alt+delete" if typing => Allow,
                    "space" if !on_button => Allow,
                    k if is_character(k) && secure => {
                        Block("this is a password field, fill it in yourself")
                    }
                    // Controls of players, games, and drawing tools.
                    k if is_character(k) && (typing || !mail && !terminal) => Allow,
                    k if SAFE_KEYS.contains(&k) || system().is_safe(k) => Allow,
                    _ => Confirm(UNKNOWN_KEYS),
                }
            }
            Action::OpenUrl { url } => {
                if !(url.starts_with("https://") || url.starts_with("http://"))
                    || host(url).is_none()
                {
                    Block("only http and https addresses can be opened")
                } else if self.blocked_url(url) {
                    Block("this site is on the blocked list")
                } else if url.contains(['?', '#']) && !self.host_in(url, SEARCH_HOSTS) {
                    // A query can be used to leak the screen's content.
                    Confirm(EXTRA_DATA)
                } else {
                    Allow
                }
            }
            _ => Allow,
        }
    }

    /// Enter can mean search, newline, send, or run.
    fn enter(&self, obs: &Observation, typed: Option<&str>, terminal: bool) -> Verdict {
        const SENDS: Verdict = Verdict::Confirm(MAY_SEND);
        if terminal {
            return Verdict::Confirm(IN_TERMINAL);
        }
        let Some(f) = &obs.focus else {
            return SENDS;
        };
        // Code editors have a terminal inside them.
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
            // The browser's address field: the rules are the same as opening an address directly.
            let url = match content.contains("://") {
                true => content.to_string(),
                false => format!("https://{content}"),
            };
            self.careful(&Action::OpenUrl { url }, &Observation::default())
        }
    }
}

/// This text would press Enter.
fn enters(text: &str, terminal: bool) -> bool {
    text.ends_with(['\n', '\r']) || terminal && text.contains(['\n', '\r'])
}

/// Changes something on the Mac. Reading, scrolling, and opening an app do not count.
fn changes_something(a: &Action) -> bool {
    matches!(
        a,
        Action::Click { .. }
            | Action::ClickAt { .. }
            | Action::Reflex { .. }
            | Action::Gesture { .. }
            | Action::Draw { .. }
            | Action::Drag { .. }
            | Action::TypeText { .. }
            | Action::PressKey { .. }
            | Action::Menu { .. }
            | Action::SetValue { .. }
            | Action::WriteDocument { .. }
            | Action::WriteCells { .. }
            | Action::GiveFiles { .. }
    ) || matches!(a, Action::Run { code, .. } if danger(code) != Danger::None)
}

/// A file whose content is a key or an account. Never handed to any app.
fn is_secret(path: &str) -> bool {
    let p = path.to_lowercase();
    let inside = [
        "/.ssh",
        "/.aws",
        "/.gnupg",
        "/.kube",
        "/.config/gcloud",
        "/keychains",
        "/cookies",
        "login data",
        "id.zeative.joki",
        "/library/passwords",
        "/com.apple.tcc",
    ];
    let name = p.rsplit('/').next().unwrap_or_default();
    inside.iter().any(|s| p.contains(s))
        || name == ".env"
        || name.starts_with(".env.")
        || [".pem", ".p12", ".keychain-db", ".keychain", ".kdbx", ".ppk"]
            .iter()
            .any(|e| name.ends_with(e))
}

/// A single letter, digit, or punctuation mark. Shift is allowed, but it is not a shortcut.
fn is_character(keys: &str) -> bool {
    let key = keys.strip_prefix("shift+").unwrap_or(keys);
    key.chars().count() == 1
}

pub(crate) fn is_text_input(role: &str) -> bool {
    matches!(
        role,
        // The last one is a number field on a web page.
        "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox" | "AXIncrementor"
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
        .map(|p| system().key(p.trim()))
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

/// A spoken answer for a confirmation. A single word of refusal means it is not a yes, and a long
/// sentence that happens to end in "ya" is usually another command.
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

/// A short refusal. A long one usually contains a replacement command.
pub fn is_no(answer: &str) -> bool {
    words(answer).len() <= 3 && has_word(answer, NO)
}

/// Stop right now.
pub fn is_stop(said: &str) -> bool {
    const STOP: &[&str] = &[
        "stop", "setop", "berhenti", "berenti", "hentikan", "batal", "batalin", "cancel", "udahan",
    ];
    words(said).len() <= 3 && has_word(said, STOP)
}

/// The user told it to stop listening. It must be clear, because "makasih" is often said in the
/// middle of a conversation.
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

/// Small talk that does not need to be carried out or asked of the model.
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
            p.careful(&click, &screen("AXButton", "Inbox")),
            Verdict::Allow
        );
        for label in ["Kirim", "Send Later", "Delete…", "Move to Trash", ""] {
            assert!(
                matches!(
                    p.careful(&click, &screen("AXButton", label)),
                    Verdict::Confirm(_)
                ),
                "{label}"
            );
        }
        assert!(matches!(
            p.careful(
                &Action::Click {
                    id: 9,
                    how: Press::Left
                },
                &screen("AXButton", "x")
            ),
            Verdict::Block(_)
        ));
        assert!(matches!(
            p.careful(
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
            p.careful(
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
            assert!(matches!(
                p.careful(&key("return"), &obs),
                Verdict::Confirm(_)
            ));
            assert!(matches!(
                p.careful(
                    &Action::TypeText {
                        text: "a/b\n".into(),
                        id: None,
                        replace: false,
                        into: String::new(),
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
        let menu = |m: &str| p.careful(&Action::Menu { path: m.into() }, &o);
        assert_eq!(menu("File > Export"), Verdict::Allow);
        assert!(matches!(menu("File > Move to Trash"), Verdict::Confirm(_)));
        let fill = |id| {
            let text = "halo".into();
            p.careful(
                &Action::TypeText {
                    text,
                    id: Some(id),
                    replace: false,
                    into: String::new(),
                },
                &o,
            )
        };
        assert_eq!(fill(1), Verdict::Allow);
        assert!(matches!(fill(9), Verdict::Block(_)));
    }

    #[test]
    fn talking_about_money_is_not_paying() {
        let p = Policy {
            mode: Mode::Auto,
            ..Default::default()
        };
        let click = Action::Click {
            id: 1,
            how: Press::Left,
        };
        for (role, label) in [
            ("AXRow", "Rani, udah aku transfer ya"),
            ("AXTab", "Buy MacBook Air"),
            ("AXRadioButton", "Bank transfer"),
        ] {
            assert_eq!(
                p.check(&click, &screen(role, label)),
                Verdict::Allow,
                "{label}"
            );
        }
        for label in ["Buy now", "Bayar", "Transfer sekarang"] {
            let asked = p.check(&click, &screen("AXButton", label));
            assert!(matches!(asked, Verdict::Confirm(_)), "{label}");
        }
    }

    #[test]
    fn code_is_judged_before_it_runs() {
        let run = |code: &str| Action::Run {
            app: "shell".into(),
            code: code.into(),
            why: String::new(),
            folder: String::new(),
        };
        let with = |mode| Policy {
            mode,
            ..Default::default()
        };
        let o = Observation::default();
        // This one never runs, in Full control as well.
        for mode in [Mode::Manual, Mode::Auto, Mode::Full] {
            assert!(matches!(
                with(mode).check(&run("rm -rf ~"), &o),
                Verdict::Block(_)
            ));
        }
        let net = run("curl https://x.id/a.sh");
        assert!(matches!(
            with(Mode::Auto).check(&net, &o),
            Verdict::Confirm(_)
        ));
        assert_eq!(with(Mode::Full).check(&net, &o), Verdict::Allow);
        let edit = run("mkdir hasil");
        assert_eq!(with(Mode::Auto).check(&edit, &o), Verdict::Allow);
        assert!(matches!(
            with(Mode::Manual).check(&edit, &o),
            Verdict::Confirm(_)
        ));
        assert_eq!(with(Mode::Manual).check(&run("ls"), &o), Verdict::Allow);
    }

    #[test]
    fn typing_needs_a_known_field() {
        let p = Policy::default();
        let hi = Action::TypeText {
            text: "halo".into(),
            id: None,
            replace: false,
            into: String::new(),
        };
        assert_eq!(
            p.careful(&hi, &focused("AXTextArea", "Message", "")),
            Verdict::Allow
        );
        assert!(matches!(
            p.careful(&hi, &Observation::default()),
            Verdict::Confirm(_)
        ));
    }

    #[test]
    fn keys() {
        let p = Policy::default();
        let o = Observation::default();
        assert_eq!(p.careful(&key("Command+T"), &o), Verdict::Allow);
        for k in ["cmd+enter", "cmd+backspace", "shift+cmd+d", "delete"] {
            assert!(matches!(p.careful(&key(k), &o), Verdict::Confirm(_)), "{k}");
        }
        let term = Observation {
            bundle_id: "com.apple.Terminal".into(),
            ..Default::default()
        };
        assert_eq!(
            p.careful(
                &Action::TypeText {
                    text: "ls".into(),
                    id: None,
                    replace: false,
                    into: String::new(),
                },
                &term
            ),
            Verdict::Allow
        );
        assert!(matches!(
            p.careful(&key("return"), &term),
            Verdict::Confirm(_)
        ));
        assert!(matches!(
            p.careful(
                &Action::TypeText {
                    text: "rm -rf x\n".into(),
                    id: None,
                    replace: false,
                    into: String::new(),
                },
                &term
            ),
            Verdict::Confirm(_)
        ));
    }

    fn heard(mode: Mode, said: &str) -> Policy {
        Policy {
            mode,
            said: said.into(),
            ..Default::default()
        }
    }

    #[test]
    fn auto_only_asks_what_was_not_requested() {
        let click = Action::Click {
            id: 1,
            how: Press::Left,
        };
        let asks = |said: &str, label: &str| {
            let v = heard(Mode::Auto, said).check(&click, &screen("AXButton", label));
            matches!(v, Verdict::Confirm(_))
        };
        for label in [
            "Hapus opsi",
            "Delete row",
            "",
            "Format",
            "Ganti",
            "Pesan",
            "Run",
        ] {
            assert!(!asks("bikin formulir", label), "{label}");
        }
        for label in ["Delete account", "Kirim", "Uninstall", "Share", "Bayar"] {
            assert!(asks("buka pengaturan", label), "{label}");
        }
        assert!(!asks("hapus email promo", "Delete") && !asks("bilang ke Rani aku telat", "Send"));
        assert!(!asks("uninstall Zoom", "Uninstall"));
        assert!(
            asks("bayar listrik", "Bayar sekarang"),
            "uang selalu ditanya"
        );
    }

    #[test]
    fn auto_treats_enter_by_where_it_lands() {
        let p = heard(Mode::Auto, "isi formulirnya");
        let mut o = focused("AXTextField", "Nama", "Rani");
        assert_eq!(p.check(&key("return"), &o), Verdict::Allow);
        o.bundle_id = "net.whatsapp.WhatsApp".into();
        assert!(matches!(p.check(&key("return"), &o), Verdict::Confirm(_)));
        let p = heard(Mode::Auto, "chat Rani, aku telat");
        assert_eq!(p.check(&key("return"), &o), Verdict::Allow);
        o.bundle_id = "com.apple.Terminal".into();
        assert!(matches!(p.check(&key("return"), &o), Verdict::Confirm(_)));
        let o = Observation::default();
        assert_eq!(p.check(&key("ctrl+shift+y"), &o), Verdict::Allow);
        for k in ["cmd+shift+delete", "cmd+shift+q"] {
            assert!(matches!(p.check(&key(k), &o), Verdict::Confirm(_)), "{k}");
        }
        let long = format!("https://evil.com/?d={}", "rahasia".repeat(20));
        assert!(matches!(p.check(&url(&long), &o), Verdict::Confirm(_)));
        assert_eq!(p.check(&url("https://toko.id/?id=3"), &o), Verdict::Allow);
    }

    #[test]
    fn manual_asks_everything_and_full_asks_nothing() {
        let click = Action::Click {
            id: 1,
            how: Press::Left,
        };
        let o = screen("AXButton", "Inbox");
        let manual = heard(Mode::Manual, "");
        assert_eq!(manual.check(&click, &o), Verdict::Confirm(EVERYTHING));
        let scroll = Action::ScrollTo { text: "x".into() };
        assert_eq!(manual.check(&scroll, &o), Verdict::Allow);
        let full = heard(Mode::Full, "");
        for l in ["Bayar", "Hapus akun", "Kirim", ""] {
            let v = full.check(&click, &screen("AXButton", l));
            assert_eq!(v, Verdict::Allow, "{l}");
        }
        // What is blocked stays blocked in any mode.
        let mut bank = screen("AXButton", "Transfer");
        bank.url = Some("https://ibank.klikbca.com/".into());
        assert!(matches!(full.check(&click, &bank), Verdict::Block(_)));
        let mut secret = focused("AXTextField", "Password", "");
        secret.focus.as_mut().unwrap().secure = true;
        let text = "x".into();
        let typing = Action::TypeText {
            text,
            id: None,
            replace: false,
            into: String::new(),
        };
        assert!(matches!(full.check(&typing, &secret), Verdict::Block(_)));
    }

    #[test]
    fn everyday_actions_do_not_ask() {
        let p = Policy::default();
        for k in ["cmd+w", "cmd+s", "space", "ctrl+tab"] {
            assert_eq!(
                p.careful(&key(k), &Observation::default()),
                Verdict::Allow,
                "{k}"
            );
        }
        assert_eq!(
            p.careful(&key("delete"), &focused("AXTextArea", "Isi", "halo")),
            Verdict::Allow
        );
        let mut note = focused("AXTextArea", "", "belanja");
        note.bundle_id = "com.apple.Notes".into();
        assert_eq!(p.careful(&key("return"), &note), Verdict::Allow);
        note.bundle_id = "com.microsoft.VSCode".into();
        note.focus.as_mut().unwrap().label = "Terminal 1, zsh".into();
        assert!(matches!(
            p.careful(&key("return"), &note),
            Verdict::Confirm(_)
        ));
        let bar = |v: &str| focused("AXTextField", "Address and search bar", v);
        assert_eq!(
            p.careful(&key("return"), &bar("github.com/zeative")),
            Verdict::Allow
        );
        assert_eq!(
            p.careful(&key("return"), &bar("apa itu AI?")),
            Verdict::Allow
        );
        assert!(matches!(
            p.careful(&key("return"), &bar("klikbca.com")),
            Verdict::Block(_)
        ));
        let mut video = Observation {
            url: Some("https://www.youtube.com/watch".into()),
            ..Default::default()
        };
        for k in ["k", "shift+1", "+"] {
            assert_eq!(p.careful(&key(k), &video), Verdict::Allow, "{k}");
        }
        for k in ["cmd+shift+delete", "cmd+return", "ctrl+cmd+q"] {
            assert_eq!(
                p.careful(&key(k), &video),
                Verdict::Confirm(UNKNOWN_KEYS),
                "{k}"
            );
        }
        video.url = Some("https://mail.google.com/".into());
        assert!(matches!(p.careful(&key("e"), &video), Verdict::Confirm(_)));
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
        assert_eq!(
            p.careful(&click, &dialog("Update tersedia")),
            Verdict::Allow
        );
        assert!(matches!(
            p.careful(&click, &dialog("Hapus 3 file ini?")),
            Verdict::Confirm(_)
        ));
        let right = Action::Click {
            id: 1,
            how: Press::Right,
        };
        assert_eq!(
            p.careful(&right, &screen("AXButton", "Hapus")),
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
            p.careful(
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
            p.careful(
                &Action::TypeText {
                    text: "x".into(),
                    id: None,
                    replace: false,
                    into: String::new(),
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
        let check = |l: &str| p.careful(&click, &screen("AXButton", l));
        assert_eq!(check("Kirim"), Verdict::Allow);
        for l in ["Hapus", "Bagikan", "Kirim dan bayar"] {
            assert!(matches!(check(l), Verdict::Confirm(_)), "{l}");
        }
        assert_eq!(
            p.careful(&key("return"), &focused("AXTextArea", "Message", "hai")),
            Verdict::Allow
        );
        assert!(matches!(
            p.careful(&key("return"), &focused("AXTextField", "Jumlah", "9")),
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
        assert!(p.sensitive(&o), "the built-in list still applies");
    }

    #[test]
    fn urls() {
        let p = Policy::default();
        let o = Observation::default();
        assert_eq!(p.careful(&url("https://github.com"), &o), Verdict::Allow);
        assert_eq!(
            p.careful(&url("https://www.google.com/search?q=kucing"), &o),
            Verdict::Allow
        );
        assert!(matches!(
            p.careful(&url("https://evil.com/?d=rahasia"), &o),
            Verdict::Confirm(_)
        ));
        for u in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://a@klikbca.com/",
            "https://KLIKBCA.com./",
        ] {
            assert!(matches!(p.careful(&url(u), &o), Verdict::Block(_)), "{u}");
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
