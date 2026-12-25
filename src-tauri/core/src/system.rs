//! The system Joki works on. Prompts, shortcuts and advice are written for the Mac, and adapted here
//! for the others, so everything that differs per system in the brain is in one place.
//!
//! Inside Joki a shortcut always uses the same names. `cmd` is the main modifier: Command on the
//! Mac, Ctrl elsewhere. `delete` erases backwards and `forwarddelete` forwards. `win` is the Windows
//! or Super key and does not exist on the Mac.

use crate::lang::t;
use serde_json::Value;
use std::borrow::Cow;
use std::ffi::OsString;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Mac,
    Windows,
    Linux,
}

static NOW: AtomicU8 = AtomicU8::new(0);

/// Called once when the app starts. Until then it is the Mac, also in the tests, whatever they run on.
pub fn run_on(system: System) {
    NOW.store(system as u8, Ordering::Relaxed);
}

pub fn system() -> System {
    match NOW.load(Ordering::Relaxed) {
        1 => System::Windows,
        2 => System::Linux,
        _ => System::Mac,
    }
}

impl System {
    pub fn name(self) -> &'static str {
        match self {
            System::Mac => "macOS",
            System::Windows => "Windows",
            System::Linux => "Linux",
        }
    }

    /// The shortcuts that call and mute Joki, until the user picks others. Alt+Space opens the window
    /// menu on Windows and most Linux desktops.
    pub fn shortcuts(self) -> (&'static str, &'static str) {
        match self {
            System::Mac => ("Alt+Space", "Alt+Shift+Space"),
            _ => ("Control+Alt+Space", "Control+Alt+Shift+Space"),
        }
    }

    /// The system has a speech recogniser that Joki can use. Linux has none. The one of Windows opens the
    /// microphone by itself, so Joki's own voice cannot be taken out of it, and it does not know
    /// Indonesian. There Joki brings its own, see `hearing`.
    pub fn hears(self) -> bool {
        self == System::Mac
    }

    /// Joki can use the voice that comes with the system. This changes together with `os::voice`.
    pub fn talks(self) -> bool {
        // On every one of them so far.
        true
    }

    /// Where a server may be without https.
    pub(crate) fn own_computer(self) -> &'static str {
        match self {
            System::Mac => t(
                "server URL harus https, kecuali yang di laptop sendiri.",
                "the server URL must use https unless it is on this Mac.",
            ),
            _ => t(
                "server URL harus https, kecuali yang di laptop sendiri.",
                "the server URL must use https unless it is on this computer.",
            ),
        }
    }

    /// The name of one key as a model writes it, to the name used inside Joki.
    pub(crate) fn key(self, said: &str) -> String {
        let pc = self != System::Mac;
        match said {
            "control" | "ctrl" | "command" | "cmd" if pc => "cmd".into(),
            "meta" | "super" | "win" | "windows" if pc => "win".into(),
            "delete" | "del" if pc => "forwarddelete".into(),
            "command" | "meta" | "super" => "cmd".into(),
            "control" => "ctrl".into(),
            "option" => "alt".into(),
            "enter" => "return".into(),
            "esc" => "escape".into(),
            "backspace" => "delete".into(),
            other => other.to_string(),
        }
    }

    /// A shortcut that is safe here, in addition to those that are safe everywhere.
    pub(crate) fn is_safe(self, keys: &str) -> bool {
        const PC: &[&str] = &[
            "alt+f4",
            "alt+tab",
            "alt+up",
            "cmd+end",
            "cmd+home",
            "cmd+y",
            "cmd+shift+end",
            "cmd+shift+home",
            "cmd+shift+tab",
            "f11",
            "f5",
            "shift+end",
            "shift+home",
            "win",
            "win+d",
            "win+e",
            "win+s",
        ];
        self != System::Mac && PC.contains(&keys)
    }

    /// An everyday command whose shortcut differs from the one on the Mac.
    pub(crate) fn shortcut(self, mac: &'static str) -> &'static str {
        match (self, mac) {
            (System::Mac, k) => k,
            (_, "cmd+[") => "alt+left",
            (_, k) => k,
        }
    }

    /// The name of an app that comes with the Mac, to the one that does its job here.
    pub(crate) fn app(self, mac: &'static str) -> &'static str {
        let row = OWN_APPS.iter().find(|r| r.0 == mac);
        match (self, row) {
            (System::Windows, Some(r)) => r.1,
            (System::Linux, Some(r)) => r.2,
            _ => mac,
        }
    }

    /// Instructions written for the Mac, in the words of this system.
    pub fn words(self, mac: &str) -> Cow<'_, str> {
        let table = match self {
            System::Mac => return Cow::Borrowed(mac),
            System::Windows => 0,
            System::Linux => 1,
        };
        let mut out = mac.to_string();
        for (from, to) in WORDS {
            if out.contains(from) {
                out = out.replace(from, to[table]);
            }
        }
        Cow::Owned(out)
    }

    /// The same for every piece of text inside a tool description.
    pub(crate) fn words_in(self, v: &mut Value) {
        if self == System::Mac {
            return;
        }
        match v {
            Value::String(s) => *s = self.words(s).into_owned(),
            Value::Array(all) => all.iter_mut().for_each(|v| self.words_in(v)),
            Value::Object(all) => all.values_mut().for_each(|v| self.words_in(v)),
            _ => {}
        }
    }
}

/// The surroundings for a program that is not a part of Joki. An AppImage brings its own libraries and
/// settings along, and another program would load those instead of the ones it was made with.
pub fn for_others(vars: Vec<(OsString, OsString)>) -> Vec<(OsString, OsString)> {
    match system() {
        System::Linux => without_own(vars),
        _ => vars,
    }
}

fn without_own(vars: Vec<(OsString, OsString)>) -> Vec<(OsString, OsString)> {
    // Joki asks for this backend for its own windows, and the last ones belong to the AppImage itself.
    const OWN: &[&str] = &["GDK_BACKEND", "APPDIR", "APPIMAGE", "ARGV0", "OWD"];
    /// An AppImage sets these for itself, without a folder of its own in them.
    const SET: &[&str] = &["GTK_THEME", "PYTHONDONTWRITEBYTECODE"];
    let inside = vars.iter().find(|(k, _)| k == "APPDIR");
    let inside = inside.map(|(_, v)| v.to_string_lossy().into_owned());
    let inside = inside.filter(|d| d.len() > 1);
    let clean = |(k, v): (OsString, OsString)| {
        let own = |names: &[&str]| names.iter().any(|o| k == *o);
        if own(OWN) || inside.is_some() && own(SET) {
            return None;
        }
        let (Some(dir), Some(text)) = (&inside, v.to_str()) else {
            return Some((k, v));
        };
        if !text.contains(dir.as_str()) {
            return Some((k, v));
        }
        // Of a list of folders, only its own go.
        let rest = text.split(':');
        let rest = rest.filter(|p| !p.is_empty() && !p.contains(dir.as_str()));
        let rest = rest.collect::<Vec<_>>().join(":");
        (!rest.is_empty()).then(|| (k, rest.into()))
    };
    vars.into_iter().filter_map(clean).collect()
}

/// Mac, Windows, Linux.
const OWN_APPS: &[(&str, &str, &str)] = &[
    ("Calculator", "Calculator", "Calculator"),
    ("Calendar", "Calendar", "Calendar"),
    ("Mail", "Outlook", "Mail"),
    ("Maps", "Maps", "Maps"),
    ("Music", "Media Player", "Music"),
    ("Notes", "Notepad", "Text Editor"),
    ("Photos", "Photos", "Photos"),
    ("Reminders", "To Do", "To Do"),
    ("System Settings", "Settings", "Settings"),
];

/// From the text for the Mac to the text for Windows and for Linux. The longest pieces come first.
const WORDS: &[(&str, [&str; 2])] = &[
    (
        "Any other scriptable Mac app (Finder, Numbers, Excel, Keynote, Mail, Notes, Music, Safari): AppleScript, only the lines that go inside `tell application`. \
             shell: zsh, set `folder`. No admin rights.",
        [
            "shell: PowerShell, set `folder`. Office apps: PowerShell too, through their COM objects. No admin rights.",
            "LibreOffice: Python with UNO, `doc` is the open document and `desktop` opens others, put what you want back in `result`. \
             shell: bash, set `folder`. No admin rights.",
        ],
    ),
    (
        "Only while the app shows the standard macOS Colors panel with its RGB sliders: the panel stays open and nothing needs to be clicked. In all other apps use `tap`",
        ["Does not work on Windows, use `tap`", "Does not work on Linux, use `tap`"],
    ),
    (
        "in apps such as editors, Finder, Photoshop or Premiere",
        ["in apps that have one", "in apps that have one"],
    ),
    ("(Google Docs, Word, Pages, Notes, Notion, a code editor)", ["(Google Docs, Word, Notion, a code editor)"; 2]),
    ("(Google Sheets, Excel, Numbers)", ["(Google Sheets, Excel)", "(Google Sheets, LibreOffice)"]),
    ("open_app Notes, press_key cmd+n", ["open_app Notepad, press_key ctrl+n", "open_app \"Text Editor\", press_key ctrl+n"]),
    ("{\"tool\": \"open_app\", \"name\": \"Notes\"}", ["{\"tool\": \"open_app\", \"name\": \"Notepad\"}", "{\"tool\": \"open_app\", \"name\": \"Text Editor\"}"]),
    ("user's Mac", ["user's Windows computer", "user's Linux computer"]),
    ("operates a Mac", ["operates a Windows computer", "operates a Linux computer"]),
    ("this Mac", ["this computer"; 2]),
    ("~/Movies/", ["C:\\Users\\name\\Videos\\", "~/Videos/"]),
    ("from Finder", ["from File Explorer", "from the file manager"]),
    ("cmd+", ["ctrl+"; 2]),
];

/// Programs by the name of their file, to the id that the rules and the advice know them by. An
/// unknown program keeps its own name as its id.
const PROGRAMS: &[(&str, &str)] = &[
    ("1password", "com.1password.1password"),
    ("alacritty", "org.alacritty"),
    ("bash", "com.apple.terminal"),
    ("bitwarden", "com.bitwarden.desktop"),
    ("blender", "org.blenderfoundation.blender"),
    ("brave", "com.brave.browser"),
    ("brave-browser", "com.brave.browser"),
    ("chrome", "com.google.chrome"),
    ("chromium", "org.chromium.chromium"),
    ("chromium-browser", "org.chromium.chromium"),
    ("cmd", "com.apple.terminal"),
    ("code", "com.microsoft.vscode"),
    ("cursor", "com.todesktop.230313mzl4w4u92"),
    ("dashlane", "com.dashlane.dashlanephonefinal"),
    ("excel", "com.microsoft.excel"),
    ("exodus", "exodusmovement.exodus"),
    ("firefox", "org.mozilla.firefox"),
    ("firefox-bin", "org.mozilla.firefox"),
    ("firefox-esr", "org.mozilla.firefox"),
    ("gedit", "com.apple.textedit"),
    ("ghostty", "com.mitchellh.ghostty"),
    ("gnome-terminal", "com.apple.terminal"),
    ("gnome-terminal-server", "com.apple.terminal"),
    ("gnome-text-editor", "com.apple.textedit"),
    ("google-chrome", "com.google.chrome"),
    ("kate", "com.apple.textedit"),
    ("keepass", "org.keepassxc.keepassxc"),
    ("keepassxc", "org.keepassxc.keepassxc"),
    ("kitty", "net.kovidgoyal.kitty"),
    ("konsole", "com.apple.terminal"),
    ("kwalletmanager5", "com.apple.keychainaccess"),
    ("lastpass", "com.lastpass.lastpassmacdesktop"),
    ("ledger live", "com.ledger.live"),
    ("ledger-live-desktop", "com.ledger.live"),
    ("mousepad", "com.apple.textedit"),
    ("msedge", "com.microsoft.edgemac"),
    ("notepad", "com.apple.textedit"),
    ("obsidian", "md.obsidian"),
    ("olk", "com.microsoft.outlook"),
    ("outlook", "com.microsoft.outlook"),
    ("powerpnt", "com.microsoft.powerpoint"),
    ("powershell", "com.apple.terminal"),
    ("ptyxis", "com.apple.terminal"),
    ("pwsh", "com.apple.terminal"),
    ("seahorse", "com.apple.keychainaccess"),
    ("soffice", "org.libreoffice"),
    ("soffice.bin", "org.libreoffice"),
    ("sublime_text", "com.sublimetext.4"),
    ("thunderbird", "org.mozilla.thunderbird"),
    ("tilix", "com.apple.terminal"),
    ("trezor suite", "io.trezor.trezorsuite"),
    ("warp", "dev.warp.warp-stable"),
    ("wezterm-gui", "com.github.wez.wezterm"),
    ("whatsapp", "net.whatsapp.whatsapp"),
    ("windowsterminal", "com.apple.terminal"),
    ("winword", "com.microsoft.word"),
    ("xfce4-terminal", "com.apple.terminal"),
    ("xterm", "com.apple.terminal"),
    ("zed", "dev.zed.zed"),
];

/// The id of a program from its file name, for example `chrome.exe`. The rules about sensitive apps,
/// terminals and editors are written with these ids, so every system must report apps through this.
pub fn app_id(program: &str) -> String {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let name = name.to_lowercase();
    let name = name.trim_end_matches(".exe").trim_end_matches(".desktop");
    match PROGRAMS.iter().find(|(p, _)| *p == name) {
        Some((_, id)) => (*id).into(),
        None => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_programs_get_none_of_the_appimage() {
        let vars = |all: &[(&str, &str)]| {
            let all = all
                .iter()
                .map(|(k, v)| (OsString::from(k), OsString::from(v)));
            all.collect::<Vec<_>>()
        };
        let own = vars(&[
            ("APPDIR", "/tmp/.mount_Joki1"),
            ("APPIMAGE", "/home/u/Joki.AppImage"),
            ("GDK_BACKEND", "x11"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_Joki1/usr/lib"),
            ("PATH", "/tmp/.mount_Joki1/usr/bin:/usr/bin:/bin"),
            ("GTK_THEME", "Adwaita:light"),
            ("XDG_DATA_DIRS", "/tmp/.mount_Joki1/usr/share:/usr/share:"),
            ("HOME", "/home/u"),
        ]);
        let rest = vars(&[
            ("PATH", "/usr/bin:/bin"),
            ("XDG_DATA_DIRS", "/usr/share"),
            ("HOME", "/home/u"),
        ]);
        assert_eq!(without_own(own.clone()), rest);
        // A theme that the user has chosen for everything stays.
        let theirs = vars(&[("GTK_THEME", "Adwaita:dark"), ("HOME", "/home/u")]);
        assert_eq!(without_own(theirs.clone()), theirs);
        // Elsewhere there is nothing to take out.
        assert_eq!(for_others(own.clone()), own);
    }

    #[test]
    fn a_shortcut_means_the_same_everywhere() {
        let key = |s: System, k: &str| s.key(k);
        assert_eq!(key(System::Mac, "command"), "cmd");
        assert_eq!(key(System::Mac, "control"), "ctrl");
        assert_eq!(key(System::Mac, "delete"), "delete");
        for pc in [System::Windows, System::Linux] {
            assert_eq!(key(pc, "ctrl"), "cmd");
            assert_eq!(key(pc, "win"), "win");
            assert_eq!(key(pc, "delete"), "forwarddelete");
            assert_eq!(key(pc, "backspace"), "delete");
            assert_eq!(pc.shortcut("cmd+["), "alt+left");
            assert!(pc.is_safe("alt+f4"));
        }
        assert!(!System::Mac.is_safe("alt+f4"));
    }

    #[test]
    fn the_text_for_the_mac_is_left_alone() {
        let mac = "operate the user's Mac, cmd+n";
        assert!(matches!(System::Mac.words(mac), Cow::Borrowed(s) if s == mac));
        assert_eq!(
            System::Windows.words(mac),
            "operate the user's Windows computer, ctrl+n"
        );
    }

    #[test]
    fn sensitive_programs_are_recognised_by_their_file() {
        assert_eq!(app_id("C:\\Apps\\1Password.exe"), "com.1password.1password");
        assert_eq!(app_id("/usr/bin/keepassxc"), "org.keepassxc.keepassxc");
        assert_eq!(app_id("WindowsTerminal.exe"), "com.apple.terminal");
        assert_eq!(app_id("Krita.exe"), "krita");
    }
}
