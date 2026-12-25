use crate::lang::{t, text};
use crate::script::{danger, Danger};
use crate::settings::{Mode, Settings};
use crate::system::{system, System};
use crate::types::{Action, Around, Element, Focus, Observation, Press};
pub(crate) use crate::words::words;
use crate::words::{self, length, Kind, Kinds, Langs};
use std::cell::OnceCell;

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
    /// Languages of the user on top of `words::mine`.
    pub languages: Langs,
}

/// What an agent may not decide alone, even in auto mode, unless it was requested.
const SERIOUS: &[Kind] = &[
    Kind::Reset,
    Kind::Install,
    Kind::Uninstall,
    Kind::Deploy,
    Kind::Merge,
    Kind::SignOut,
    Kind::Deactivate,
    Kind::Authorize,
    Kind::ShutDown,
    Kind::Restart,
    Kind::Overwrite,
];

impl Default for Policy {
    fn default() -> Self {
        Self {
            mode: Mode::Auto,
            said: String::new(),
            ask_send: true,
            ask_delete: true,
            ask_share: true,
            blocked: vec![],
            languages: Langs::default(),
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
            languages: Langs::default(),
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
    ("Bank dan dompet di negara lain", BANKS),
];

/// The largest banks and payment apps where the languages of Joki are spoken. Only the user can add
/// the others.
const BANKS: &[&str] = &[
    // Several countries
    "hsbc.com",
    "santander.com",
    "revolut.com",
    "n26.com",
    "alipay.com",
    "nordea.com",
    // English
    "chase.com",
    "bankofamerica.com",
    "wellsfargo.com",
    "citi.com",
    "capitalone.com",
    "usbank.com",
    "americanexpress.com",
    "schwab.com",
    "fidelity.com",
    "venmo.com",
    "cash.app",
    "barclays.co.uk",
    "hsbc.co.uk",
    "lloydsbank.co.uk",
    "natwest.com",
    "santander.co.uk",
    "monzo.com",
    "commbank.com.au",
    "westpac.com.au",
    "nab.com.au",
    "anz.com.au",
    "rbcroyalbank.com",
    "td.com",
    "scotiabank.com",
    // French
    "bnpparibas.net",
    "mabanque.bnpparibas",
    "credit-agricole.fr",
    "societegenerale.fr",
    "labanquepostale.fr",
    "creditmutuel.fr",
    "caisse-epargne.fr",
    "boursobank.com",
    "lcl.fr",
    // German
    "sparkasse.de",
    "deutsche-bank.de",
    "commerzbank.de",
    "ing.de",
    "dkb.de",
    "postbank.de",
    "comdirect.de",
    "volksbank.de",
    "sparkasse.at",
    "ubs.com",
    "postfinance.ch",
    // Spanish, Catalan
    "bbva.es",
    "bbva.mx",
    "bancosantander.es",
    "caixabank.es",
    "bancsabadell.com",
    "bankinter.com",
    "banorte.com",
    "banamex.com",
    "bancolombia.com",
    "mercadopago.com",
    // Portuguese
    "itau.com.br",
    "bradesco.com.br",
    "bb.com.br",
    "caixa.gov.br",
    "santander.com.br",
    "nubank.com.br",
    "cgd.pt",
    "millenniumbcp.pt",
    // Italian, Dutch, Greek
    "intesasanpaolo.com",
    "unicredit.it",
    "poste.it",
    "ing.nl",
    "rabobank.nl",
    "abnamro.nl",
    "bunq.com",
    "piraeusbank.gr",
    "nbg.gr",
    "alpha.gr",
    "eurobank.gr",
    // Danish, Finnish, Norwegian, Swedish
    "danskebank.dk",
    "mobilepay.dk",
    "op.fi",
    "dnb.no",
    "vipps.no",
    "swedbank.se",
    "seb.se",
    "handelsbanken.se",
    // Polish, Czech, Hungarian, Romanian
    "pkobp.pl",
    "mbank.pl",
    "pekao.com.pl",
    "ing.pl",
    "santander.pl",
    "csas.cz",
    "kb.cz",
    "csob.cz",
    "otpbank.hu",
    "kh.hu",
    "bancatransilvania.ro",
    "bcr.ro",
    "brd.ro",
    // Russian, Ukrainian
    "sberbank.ru",
    "tbank.ru",
    "tinkoff.ru",
    "vtb.ru",
    "alfabank.ru",
    "privatbank.ua",
    "monobank.ua",
    "oschadbank.ua",
    // Turkish, Hebrew, Arabic, Persian, Urdu
    "ziraatbank.com.tr",
    "isbank.com.tr",
    "garantibbva.com.tr",
    "akbank.com",
    "yapikredi.com.tr",
    "bankhapoalim.co.il",
    "leumi.co.il",
    "discountbank.co.il",
    "alrajhibank.com.sa",
    "alahli.com",
    "nbe.com.eg",
    "emiratesnbd.com",
    "bmi.ir",
    "bankmellat.ir",
    "hbl.com",
    // Hindi, Marathi, Tamil, Telugu, Bengali
    "onlinesbi.sbi",
    "sbi.co.in",
    "hdfcbank.com",
    "icicibank.com",
    "axisbank.com",
    "kotak.com",
    "paytm.com",
    "phonepe.com",
    "bkash.com",
    "dutchbanglabank.com",
    // Chinese
    "icbc.com.cn",
    "ccb.com",
    "boc.cn",
    "abchina.com",
    "cmbchina.com",
    "bankcomm.com",
    "ctbcbank.com",
    "cathaybk.com.tw",
    "esunbank.com",
    "hsbc.com.hk",
    "hangseng.com",
    // Japanese, Korean
    "mufg.jp",
    "smbc.co.jp",
    "mizuhobank.co.jp",
    "rakuten-bank.co.jp",
    "jp-bank.japanpost.jp",
    "kbstar.com",
    "shinhan.com",
    "wooribank.com",
    "kebhana.com",
    "kakaobank.com",
    "toss.im",
    // Vietnamese, Thai, Malay, Filipino, Swahili
    "vietcombank.com.vn",
    "techcombank.com",
    "bidv.com.vn",
    "vietinbank.vn",
    "momo.vn",
    "kasikornbank.com",
    "scb.co.th",
    "bangkokbank.com",
    "krungthai.com",
    "maybank2u.com.my",
    "cimbclicks.com.my",
    "bdo.com.ph",
    "bpi.com.ph",
    "gcash.com",
    "kcbgroup.com",
];

/// The reason in manual mode. Empty, because everything is asked.
const EVERYTHING: &str = "";
const NO_FIELD: &str = "I can't read the active field";
const EXTRA_DATA: &str = "the address carries extra data";
const MAY_SEND: &str = "Enter may send it";
const UPLOADS: &str = "the file will leave this Mac";
const IN_TERMINAL: &str = "this will run in the terminal";

const BLIND: &str = "I can't tell what this button is";
/// Settings and other apps have addresses of their own.
pub(crate) const NO_WEB: &str = "only http and https addresses can be opened";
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

/// The reason the user reads, in their language. Reasons are written in English and translated here.
pub fn explain(why: &'static str) -> &'static str {
    const REASONS: &[(&str, &str)] = &[
        text(
            "layarnya nyebut hal yang mungkin susah dibatalin",
            "the screen mentions something that may be hard to undo",
        ),
        text(
            "aksinya mungkin susah dibatalin",
            "this may be hard to undo",
        ),
        text("ini bakal ngirim sesuatu", "this will send something"),
        text("ini bakal ngehapus sesuatu", "this will delete something"),
        text("ini bakal ngebagiin sesuatu", "this will share something"),
        text(
            "app atau situs ini masuk daftar sensitif",
            "this app or site is on the blocked list",
        ),
        text(
            "situs ini masuk daftar sensitif",
            "this site is on the blocked list",
        ),
        text(
            "elemen itu nggak ada di layar",
            "that element is not on screen",
        ),
        text("elemen itu nggak ketemu", "that element was not found"),
        text("itu bukan kolom teks", "that is not a text field"),
        text(
            "ini kolom password, isi sendiri ya",
            "this is a password field, fill it in yourself",
        ),
        text(
            "kolom yang aktif nggak kebaca",
            "I can't read the active field",
        ),
        text(
            "cuma alamat http dan https yang boleh dibuka",
            "only http and https addresses can be opened",
        ),
        text(
            "file itu nyimpen password atau kunci",
            "that file holds passwords or keys",
        ),
        text(
            "file-nya bakal keluar dari laptop",
            "the file will leave this Mac",
        ),
        text(
            "alamatnya membawa data tambahan",
            "the address carries extra data",
        ),
        text("Enter bisa berarti kirim", "Enter may send it"),
        text(
            "ini bakal jalan di terminal",
            "this will run in the terminal",
        ),
        text(
            "tombolnya nggak bisa kupastiin namanya",
            "I can't tell what this button is",
        ),
        text("shortcut ini belum kukenal", "I don't know this shortcut"),
        text(
            "kodenya bisa ngehapus isi laptop",
            "this code could erase the laptop",
        ),
        text(
            "kodenya nyentuh password atau keamanan laptop",
            "this code touches passwords or laptop security",
        ),
        text(
            "kodenya minta akses admin",
            "this code asks for admin access",
        ),
        text("kodenya ngehapus sesuatu", "this code deletes something"),
        text(
            "kodenya ngirim atau mencet sesuatu",
            "this code sends or presses something",
        ),
        text(
            "kodenya ngubah setelan laptop",
            "this code changes laptop settings",
        ),
        text("kodenya pakai internet", "this code uses the internet"),
        text(
            "kodenya menjalankan program lain",
            "this code runs other programs",
        ),
    ];
    if why == UPLOADS && system() != System::Mac {
        return t(
            "file-nya bakal keluar dari laptop",
            "the file will leave this computer",
        );
    }
    let known = REASONS.iter().find(|(_, en)| *en == why);
    known.map_or(why, |(id, en)| t(id, en))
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
            (UPLOADS, _) => !self.meant(&[Kind::Send, Kind::SayFiles, Kind::Share, Kind::SayShare]),

            // Code can stray far from what was requested, so this one is always asked in auto mode.
            (_, Action::Run { .. }) => true,
            (EXTRA_DATA, Action::OpenUrl { url }) => {
                // A short one is not enough to leak the screen's content.
                url.split_once(['?', '#'])
                    .is_some_and(|(_, q)| q.len() > 60)
            }
            (MAY_SEND, _) => self.in_chat(obs) && self.ask_send && !self.meant(TO_SEND),
            (UNKNOWN_KEYS, Action::PressKey { keys, .. }) => match normalize_keys(keys).as_str() {
                k if k.ends_with("delete") => self.ask_delete && !self.meant(TO_DELETE),
                k if k.ends_with("return") => self.ask_send && !self.meant(TO_SEND),
                // Logging out, locking the screen, and force quitting an app.
                k => k.ends_with("+q") || k.ends_with("escape"),
            },
            (_, Action::Menu { path }) => {
                self.serious(path.rsplit('>').next().unwrap_or(path), obs)
            }
            (_, Action::Click { id, .. } | Action::SetValue { id, .. }) => {
                obs.element(*id).is_none_or(|e| match e.label.trim() {
                    // Only the text on it says that it is a button.
                    "" => self.weighs(&obs.written_on(e), true, obs),
                    _ => self.serious(&e.label, obs),
                })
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
        self.weighs(label, !obs.elements.iter().any(calm), obs)
    }

    /// The same for something that is known to be a button, or known not to be one.
    fn weighs(&self, label: &str, button: bool, obs: &Observation) -> bool {
        let button = button && length(label) <= 5;
        let says = self.reader(obs);
        let deletes = |k: Kinds| {
            self.ask_delete
                && k.has(Kind::Delete)
                && !k.has(Kind::Harmless)
                && !self.meant(TO_DELETE)
        };
        let own = says(label);
        let asked = |k: &Kind| self.meant(&[*k]);
        // In auto mode, money matters are always asked, even if the user asked for them.
        let risky = own.has(Kind::Pay)
            || deletes(own)
            || SERIOUS.iter().any(|k| own.has(*k) && !asked(k))
            || self.ask_send && own.has(Kind::Send) && !self.meant(TO_SEND)
            || self.ask_share
                && own.has(Kind::Share)
                && !self.meant(&[Kind::Share, Kind::SayShare]);
        if button && risky {
            return true;
        }
        // "OK" in a dialog box: the message is read, not the other buttons on the screen.
        let texts = obs.elements.iter().filter(|e| e.role == "AXStaticText");
        own.has(Kind::Generic)
            && texts
                .map(|e| says(&e.label))
                .any(|k| k.has(Kind::Pay) || deletes(k))
    }

    /// The user did ask for one of these.
    fn meant(&self, any: &[Kind]) -> bool {
        words::said_in(&self.said, self.mine()).any(any)
    }

    fn mine(&self) -> Langs {
        words::mine().and(self.languages)
    }

    /// Tells what the texts on this screen say. Which languages are on it is only looked up when a text
    /// needs it, and only once.
    fn reader<'a>(&self, obs: &'a Observation) -> impl Fn(&str) -> Kinds + 'a {
        let (mine, seen) = (self.mine(), OnceCell::new());
        move |text| {
            words::shown(text, mine, || {
                *seen.get_or_init(|| {
                    let all = obs.elements.iter().map(|e| e.label.as_str());
                    words::languages_on(all.chain([obs.window.as_str()]))
                })
            })
        }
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
        let says = self.reader(obs);
        let own = says(label);
        if let Some(why) = self.risky(own) {
            return Some(why);
        }
        if !own.has(Kind::Generic) {
            return None;
        }
        let around = obs.elements.iter().filter(|e| e.label != label);
        around
            .map(|e| e.label.as_str())
            .chain([obs.window.as_str()])
            .find_map(|t| self.risky(says(t)))
            .map(|_| "the screen mentions something that may be hard to undo")
    }

    fn risky(&self, k: Kinds) -> Option<&'static str> {
        [
            // Always asked, whatever the settings.
            (
                k.any(&[Kind::Ask, Kind::Pay]) || k.any(SERIOUS),
                "this may be hard to undo",
            ),
            (
                self.ask_send && k.has(Kind::Send),
                "this will send something",
            ),
            (
                self.ask_delete && k.has(Kind::Delete),
                "this will delete something",
            ),
            (
                self.ask_share && k.has(Kind::Share),
                "this will share something",
            ),
        ]
        .into_iter()
        .find_map(|(on, why)| on.then_some(why))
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
                Some(e) => match obs.written_on(e) {
                    none if none.is_empty() => Confirm(BLIND),
                    name => self.any_risk(&name, obs).map_or(Allow, Confirm),
                },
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
                text,
                id: Some(id),
                replace,
                ..
            } => {
                let field = obs.element(*id).map(|e| Focus {
                    role: e.role.clone(),
                    label: e.label.clone(),
                    value: match replace {
                        true => String::new(),
                        false => e.value.clone(),
                    },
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
            Action::TypeText { text, replace, .. } => {
                if obs.focus.as_ref().is_some_and(|f| f.secure) {
                    Block("this is a password field, fill it in yourself")
                } else if enters(text, terminal) {
                    let mut there = obs.clone();
                    if let Some(f) = there.focus.as_mut().filter(|_| *replace) {
                        f.value.clear();
                    }
                    self.enter(&there, Some(text), terminal)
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
                    Block(NO_WEB)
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
        let editor =
            EDITORS.contains(&obs.bundle_id.to_lowercase().as_str()) && !in_terminal(&f.label);
        if f.role == "AXTextArea" && (editor || !self.ask_send) {
            return Verdict::Allow;
        }
        let search = f.role == "AXSearchField" || self.reader(obs)(&f.label).has(Kind::Search);
        // What is typed takes the place of what is selected, as in an address field that was just
        // entered.
        let gone = typed.is_some() && {
            // A browser may leave the "https://" out of one of them.
            let (all, chosen) = (f.value.trim(), obs.selected.trim());
            !chosen.is_empty() && chosen.ends_with(all)
        };
        let kept = if gone { "" } else { &f.value };
        let content = format!("{kept}{}", typed.unwrap_or(""));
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

const TO_SEND: &[Kind] = &[Kind::Send, Kind::SaySend];
const TO_DELETE: &[Kind] = &[Kind::Delete, Kind::SayDelete];

/// The terminal inside a code editor, as VS Code calls it in its own languages.
fn in_terminal(field: &str) -> bool {
    let f = field.to_lowercase();
    [
        "terminal",
        "terminál",
        "терминал",
        "ターミナル",
        "终端",
        "終端",
        "터미널",
    ]
    .iter()
    .any(|t| f.contains(t))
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

/// A spoken answer for a confirmation. A single word of refusal means it is not a yes, and a long
/// sentence that happens to end in "ya" is usually another command.
pub fn is_yes(answer: &str) -> bool {
    is_yes_in(answer, words::mine())
}

fn is_yes_in(answer: &str, mine: Langs) -> bool {
    let said = words::said_in(answer, mine);
    length(answer) <= 4 && said.has(Kind::Yes) && !said.has(Kind::No)
}

/// A short refusal. A long one usually contains a replacement command.
pub fn is_no(answer: &str) -> bool {
    is_no_in(answer, words::mine())
}

fn is_no_in(answer: &str, mine: Langs) -> bool {
    length(answer) <= 3 && words::said_in(answer, mine).has(Kind::No)
}

/// Stop right now.
pub fn is_stop(said: &str) -> bool {
    is_stop_in(said, words::mine())
}

fn is_stop_in(said: &str, mine: Langs) -> bool {
    length(said) <= 3 && words::said_in(said, mine).has(Kind::Stop)
}

/// The user told it to stop listening. It must be clear, because "makasih" is often said in the
/// middle of a conversation.
pub fn is_bye(said: &str) -> bool {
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
        || length(said) <= 5
            && (words::said(said).has(Kind::Bye) || HUSH.iter().any(|(a, b)| has(a) && has(b)))
}

/// Small talk that does not need to be carried out or asked of the model.
pub fn is_chatter(said: &str) -> bool {
    words::only(said, &[Kind::Small])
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
        // A new address goes in the place of the old one, but only if that is selected.
        let types = |text: &str, replace| Action::TypeText {
            text: text.into(),
            id: None,
            replace,
            into: String::new(),
        };
        let mut old = bar("github.com/zeative");
        let new = "https://id.wikipedia.org/wiki/Telepon\n";
        assert_ne!(p.careful(&types(new, false), &old), Verdict::Allow);
        assert_eq!(p.careful(&types(new, true), &old), Verdict::Allow);
        old.selected = "https://github.com/zeative".into();
        assert_eq!(p.careful(&types(new, false), &old), Verdict::Allow);
        assert!(matches!(
            p.careful(&types("klikbca.com\n", false), &old),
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
    fn a_button_without_a_name_is_known_by_the_text_on_it() {
        let shop = |text: &str, inside: bool| {
            let mut o = screen("AXGroup", "");
            o.elements[0].at = Some([100, 500, 200, 40]);
            o.elements.push(Element {
                id: 7,
                role: "AXStaticText".into(),
                label: text.into(),
                at: Some([140, if inside { 510 } else { 300 }, 120, 20]),
                ..Default::default()
            });
            o
        };
        let auto = Policy {
            mode: Mode::Auto,
            said: "lihat isi keranjang".into(),
            ..Policy::default()
        };
        let click = Action::Click {
            id: 1,
            how: Press::Left,
        };
        for text in ["Buy now", "Jetzt kaufen", "Delete account"] {
            let v = auto.check(&click, &shop(text, true));
            assert!(matches!(v, Verdict::Confirm(_)), "{text}: {v:?}");
        }
        // A text somewhere else on the page says nothing about it, and most buttons are harmless.
        assert_eq!(auto.check(&click, &shop("Buy now", false)), Verdict::Allow);
        assert_eq!(auto.check(&click, &shop("Next page", true)), Verdict::Allow);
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

    /// A window in another language, on the computer of somebody who uses Joki in English.
    fn abroad(role: &str, label: &str, more: &[&str]) -> Observation {
        let mut o = screen(role, label);
        o.bundle_id = "com.apple.Safari".into();
        for (i, text) in more.iter().enumerate() {
            o.elements.push(Element {
                id: i + 2,
                role: "AXStaticText".into(),
                label: (*text).into(),
                ..Default::default()
            });
        }
        o
    }

    #[test]
    fn buttons_in_any_language_are_asked() {
        let click = Action::Click {
            id: 1,
            how: Press::Left,
        };
        let asks = |said: &str, languages: &[&str], o: &Observation| {
            let p = Policy {
                said: said.into(),
                languages: Langs::of(languages.iter().copied()),
                ..Default::default()
            };
            matches!(p.check(&click, o), Verdict::Confirm(_))
        };
        for label in [
            "Envoyer",
            "Supprimer",
            "Payer maintenant",
            "Senden",
            "Löschen",
            "Jetzt kaufen",
            "Enviar",
            "Eliminar",
            "Wyślij",
            "Usuń",
            "Отправить",
            "Удалить",
            "送信",
            "削除",
            "购买",
            "刪除",
            "보내기",
            "إرسال",
            "حذف",
            "भेजें",
            "ส่ง",
            "Gönder",
            "Satın al",
            "Xóa",
            "Poista",
        ] {
            let o = abroad("AXButton", label, &[]);
            assert!(asks("", &[], &o), "{label}");
            // The user's own language does not make it less serious.
            assert!(asks("", &["fr", "ja", "tr"], &o), "{label}");
        }
        // Asked for, so not asked again. Paying is always asked.
        let o = abroad(
            "AXButton",
            "Envoyer",
            &["Bonjour Rani, je te confirme la réunion"],
        );
        assert!(!asks("envoie le mail à Rani", &["fr"], &o));
        assert!(!asks("send it to Rani", &[], &o));
        assert!(asks("ouvre la page de Rani", &["fr"], &o));
        let o = abroad("AXButton", "Payer", &["Votre panier est prêt"]);
        assert!(asks("paie la commande", &["fr"], &o));
        // The Danish "Del" is an ordinary word elsewhere, so the screen decides.
        let danish = [
            "Kopier linket og send det til dine venner",
            "Du kan også hente det her",
        ];
        assert!(asks("", &[], &abroad("AXButton", "Del", &danish)));
        assert!(!asks(
            "",
            &[],
            &abroad("AXButton", "Costa del Sol", &["Things to do"])
        ));
        // A dialog that only says OK.
        for text in [
            "Möchtest du diese 3 Dateien löschen?",
            "このファイルを削除しますか？",
            "Удалить эти файлы?",
        ] {
            assert!(asks("", &[], &abroad("AXButton", "OK", &[text])), "{text}");
        }
        assert!(!asks(
            "",
            &[],
            &abroad("AXButton", "OK", &["更新が利用できます"])
        ));
    }

    /// A dialog on a page with hundreds of texts is judged before every click.
    #[test]
    fn a_full_screen_is_judged_at_once() {
        let many: Vec<String> = (0..1500)
            .map(|i| format!("Del {i} af installer, kommentarer og meget mere"))
            .collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let o = abroad("AXButton", "OK", &many);
        let p = Policy::default();
        p.any_risk("OK", &o);
        let begun = std::time::Instant::now();
        assert!(p.any_risk("OK", &o).is_some());
        // Unoptimised, and on a busy machine.
        assert!(begun.elapsed().as_millis() < 400, "{:?}", begun.elapsed());
    }

    #[test]
    fn answers_in_any_language_are_understood() {
        let mine = |code: &str| Langs::of(["en", code]);
        for (code, yes, no, stop) in [
            ("fr", "oui, vas-y", "non, pas ça", "arrête tout"),
            ("de", "ja, mach das", "nein, warte", "stopp, das reicht"),
            ("es", "sí, dale", "no, espera", "para ya"),
            ("ja", "はい、お願いします", "いや、待って", "止めて"),
            ("zh-Hans", "好的", "不要", "停下来"),
            ("ko", "네 보내주세요", "아니요", "그만해"),
            ("ru", "да, давай", "нет, не надо", "хватит, стоп"),
            ("ar", "نعم تمام", "لا، انتظر", "توقف الآن"),
            ("hi", "हाँ कर दो", "नहीं, रुको", "रुक जाओ"),
            ("vi", "được, gửi đi", "không, khoan đã", "dừng lại ngay"),
            ("th", "ได้เลย", "ไม่ต้อง", "หยุดก่อน"),
            ("tr", "evet, gönder", "hayır, bekle", "dur artık"),
        ] {
            let m = mine(code);
            assert!(is_yes_in(yes, m), "{yes}");
            assert!(!is_yes_in(no, m) && is_no_in(no, m), "{no}");
            assert!(is_stop_in(stop, m) && !is_yes_in(stop, m), "{stop}");
        }
        // "Non" in the middle of a new request is not an answer.
        assert!(!is_no_in(
            "non, écris plutôt à Paul que je serai en retard",
            mine("fr")
        ));
        // Said to be friendly, and nothing to do.
        for (code, said) in [
            ("de", "vielen Dank"),
            ("es", "muchas gracias"),
            ("fr", "merci beaucoup"),
            ("ja", "ありがとうございます"),
            ("ko", "고마워요"),
            ("ru", "большое спасибо"),
        ] {
            assert!(words::only_in(said, &[Kind::Small], mine(code)), "{said}");
        }
        assert!(!words::only_in(
            "danke, öffne Notizen",
            &[Kind::Small],
            mine("de")
        ));
        // Words of a language that the user does not speak do not decide anything: the Polish "tak"
        // is yes, and in Malay it is no.
        assert!(is_yes_in("tak", mine("pl")) && !is_yes_in("tak", mine("ms")));
    }
}
