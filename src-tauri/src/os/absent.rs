//! The primitives that a system does not have yet, and what each of them must guarantee.
//!
//! `windows/mod.rs` and `linux/mod.rs` take a module from here until they have their own, so the
//! lines there that say `absent::` are exactly what is still missing. To add one, copy the module
//! into a file with that name, fill it in, and point `mod.rs` to it. Everything built on top of it
//! starts to work at once, because nothing outside `os` knows which system it is.
//!
//! Nothing here pretends. What can fail says so, in words for both the user and the model. What
//! cannot fail is guarded by a `ready` that is asked first. A type that only exists when something
//! works is an empty enum, so the compiler knows that its methods are never called.

use joki_core::tr;

/// One sentence for everything that is not there yet.
pub fn missing(id: &str, en: &str) -> String {
    let here = joki_core::system().name();
    match joki_core::language().code.as_str() {
        "id" => format!("Joki belum bisa {id} di {here}."),
        "en" => format!("Joki can't {en} on {here} yet."),
        _ => tr!(
            "Ini belum jalan di {here}.",
            "This does not work on {here} yet."
        ),
    }
}

/// The elements of other apps: UI Automation on Windows, AT-SPI2 on Linux.
///
/// - Roles are written the way the brain knows them, which are the names of the Mac: `AXButton`,
///   `AXLink`, `AXTextField` (one line), `AXTextArea` (many lines), `AXSearchField`, `AXComboBox`,
///   `AXCheckBox`, `AXRadioButton`, `AXPopUpButton`, `AXMenuButton`, `AXMenuItem`, `AXMenuBarItem`,
///   `AXMenuBar`, `AXMenu`, `AXTab`, `AXSlider`, `AXIncrementor`, `AXRow`, `AXCell`, `AXImage`,
///   `AXStaticText`, `AXWebArea` (a page, with its address in `url`), `AXWindow`, `AXSheet`,
///   `AXGroup`. The rules about what is risky are written with them.
/// - A handle may be used from any thread, and stays valid when its element is gone: then it answers
///   with nothing.
/// - No call may wait longer than about half a second for a slow app.
/// - Joki's own process is never read through here.
pub mod tree {
    use super::missing;
    use crate::os::{Number, Pane, Point, Rect, Selection};

    /// The elements of other apps can be read. Asks for a permission if that is what is missing.
    pub fn ready() -> Result<(), String> {
        Err(missing("ngebaca layar", "read the screen"))
    }

    /// Called once at the start, to limit how long one answer may take.
    pub fn limit_patience() {}

    /// Reads many elements quickly, with everything that `Node` has in one round trip per element, or
    /// better in one for many (a cache request in UI Automation).
    pub struct Reader;

    impl Reader {
        pub fn new() -> Self {
            Self
        }
        pub fn read(&self, el: &El) -> Node {
            match *el {}
        }
    }

    /// What was read about one element.
    pub enum Node {}

    impl Node {
        pub fn role(&self) -> String {
            match *self {}
        }
        /// A password field. When in doubt, yes.
        pub fn is_secret(&self) -> bool {
            match *self {}
        }
        /// `close window`, `minimize window`, `full screen`, `increase`, `decrease`, or empty: what an
        /// unnamed button does if every window or scroll bar has one.
        pub fn usual(&self) -> &'static str {
            match *self {}
        }
        /// `None` if it has no place. An empty rectangle is something that is not shown.
        pub fn frame(&self) -> Option<Rect> {
            match *self {}
        }
        /// The name the app itself gives, through `os::clip`.
        pub fn label(&self) -> String {
            match *self {}
        }
        /// The whole text or value, never of a password field.
        pub fn value(&self) -> String {
            match *self {}
        }
        /// The address of a page, only for `AXWebArea`.
        pub fn url(&self) -> String {
            match *self {}
        }
        /// In reading order.
        pub fn children(&self) -> Vec<El> {
            match *self {}
        }
    }

    /// One element of another app. Two handles to the same element are equal.
    #[derive(Clone, PartialEq)]
    pub enum El {}

    impl El {
        pub fn role(&self) -> String {
            match *self {}
        }
        pub fn title(&self) -> String {
            match *self {}
        }
        pub fn value(&self) -> String {
            match *self {}
        }
        pub fn url(&self) -> String {
            match *self {}
        }
        pub fn selected_text(&self) -> String {
            match *self {}
        }
        /// The `id` attribute of an element on a page.
        pub fn page_id(&self) -> String {
            match *self {}
        }
        /// Every identifier the maker gave it, most reliable first.
        pub fn ids(&self) -> impl Iterator<Item = String> + '_ {
            std::iter::empty()
        }
        pub fn is_secret(&self) -> bool {
            match *self {}
        }
        pub fn is_search(&self) -> bool {
            match *self {}
        }
        pub fn label(&self) -> String {
            match *self {}
        }
        /// The text of the label next to it, for an element without a name of its own.
        pub fn beside(&self) -> String {
            match *self {}
        }
        pub fn frame(&self) -> Option<Rect> {
            match *self {}
        }
        pub fn children(&self) -> Vec<El> {
            match *self {}
        }
        pub fn parent(&self) -> Option<El> {
            match *self {}
        }
        pub fn window(&self) -> Option<El> {
            match *self {}
        }
        pub fn is_enabled(&self) -> Option<bool> {
            match *self {}
        }
        /// An open menu, or a chosen row or tab.
        pub fn is_selected(&self) -> Option<bool> {
            match *self {}
        }
        /// Presses it without the mouse. `Ok` also when the app was too busy to answer: it was still
        /// pressed, and pressing twice is worse than not knowing.
        pub fn press(&self) -> Result<(), String> {
            match *self {}
        }
        /// Asks the app to scroll until it is visible. `true` if the app took the request.
        pub fn reveal(&self) -> bool {
            match *self {}
        }
        /// Asks for the text cursor. Whether it came is checked afterwards through `Root::focus`.
        pub fn take_focus(&self) {
            match *self {}
        }
        pub fn number(&self, _: Number) -> Option<f64> {
            match *self {}
        }
        pub fn set_number(&self, _: f64) {
            match *self {}
        }
        pub fn step(&self, _up: bool) {
            match *self {}
        }
        pub fn selection(&self) -> Option<Selection> {
            match *self {}
        }
        /// `true` only if the app accepted exactly this selection.
        pub fn select(&self, _: Selection) -> bool {
            match *self {}
        }
        pub fn scroll_bar(&self) -> Option<Bar> {
            match *self {}
        }
        /// Moves a window. Used only by tests.
        pub fn move_to(&self, _: Point) -> bool {
            match *self {}
        }
    }

    pub enum Bar {}

    impl Bar {
        /// How far down it is, from 0 to 1.
        pub fn place(&self) -> Option<f64> {
            match *self {}
        }
    }

    /// A whole app, by its process.
    pub struct Root;

    impl Root {
        pub fn of(_pid: i32) -> Self {
            Self
        }
        /// The same, but it gives up on a slow app after that many seconds.
        pub fn hurried(_pid: i32, _seconds: f32) -> Self {
            Self
        }
        /// Why nothing of this app can be read, for the user to change it. Only for one where that matters:
        /// without the address of a page, nobody knows whether Joki may look at it.
        pub fn hides(&self, _name: &str) -> Option<String> {
            None
        }

        /// Tells apps that hide their page until someone reads it (Chromium, Electron) to show it.
        pub fn open_up(&self, _id: &str) {}
        /// The window the user works in, or the dialog in front of it.
        pub fn window(&self) -> Option<El> {
            None
        }
        /// Any window, for when the app does not say which one is in use.
        pub fn main_window(&self) -> Option<El> {
            None
        }
        pub fn focus(&self) -> Option<El> {
            None
        }
        pub fn menu_bar(&self) -> Option<El> {
            None
        }
        /// The items of a menu bar or a menu, without having to open it on the screen if possible.
        pub fn menu_items(menu: &El) -> Vec<El> {
            match *menu {}
        }
        /// The deepest element of that app at that place.
        pub fn at(&self, _: Point) -> Option<El> {
            None
        }
    }

    /// The element of that window.
    pub fn window_of(_: &Pane) -> Option<El> {
        None
    }

    /// Brings that window in front of the others of its app.
    pub fn raise(window: &El) {
        match *window {}
    }
}

/// The mouse and the keyboard: SendInput on Windows, XTest on Linux.
///
/// - Every event is announced through `takeover::mark_own_event` right before it is sent, so it is
///   not mistaken for the user.
/// - Events arrive in order, and none may be dropped or merged: drawings and games depend on it.
/// - Key names are those of `joki_core::normalize_keys`, for a US layout. `cmd` and `ctrl` are both
///   Ctrl here.
pub mod input {
    use super::missing;
    use crate::os::{Mods, Point, Stroke, Unit};

    /// Asked before the hands are used. After `Ok`, everything below works.
    pub fn ready() -> Result<(), String> {
        Err(missing(
            "gerakin mouse dan keyboard",
            "use the mouse and the keyboard",
        ))
    }

    /// Hides or shows the real cursor everywhere, while Joki draws its own. Called on the main thread.
    pub fn hide_cursor(_: bool) {}

    /// A plain move, without touching the modifier keys.
    pub fn glide(_: Point) {}

    /// `clicks`: which click of a double or triple click this is, 0 for a move. `held`: the modifiers
    /// that must be down during it, and no others.
    pub fn mouse(_: Stroke, _: Point, _right: bool, _clicks: i64, _held: Mods) {}

    /// Positive scrolls down and to the right. A line is what one line of text in a list is, about a
    /// third of a wheel notch.
    pub fn wheel(_: Unit, _down: i32, _right: i32) {}

    pub fn knows(_key: &str) -> bool {
        false
    }

    /// One key goes down or up. `held`: the modifiers that are down after it. Modifiers come through
    /// here too, one by one, before and after the key they belong to.
    pub fn key(_name: &str, _down: bool, _held: Mods) {}

    /// Types any text as a keyboard would, whatever the layout is.
    pub fn write(_text: &str) {}
}

/// Finding and opening apps.
pub mod apps {
    use super::missing;
    use crate::os::{Installed, Whereabouts};
    use std::path::Path;

    /// Asks an app to come to the front. It may be refused.
    pub fn activate(_pid: i32) {}

    /// The same, in a way that is always obeyed. If the app is gone, the file manager comes, or whatever
    /// else can be in front.
    pub fn insist(_pid: i32) -> Result<(), String> {
        Err(missing(
            "mindahin fokus ke app lain",
            "bring an app to the front",
        ))
    }

    /// A second way to bring an app to the front, for when the first was ignored.
    pub fn raise(_pid: i32) {}

    /// Everything the user can open, running apps first, with the names they read. Not Joki itself.
    pub fn installed() -> Vec<Installed> {
        vec![]
    }

    /// Apps with a window, not background processes and not Joki.
    pub fn running() -> Vec<Installed> {
        vec![]
    }

    /// Opens an app, a file with its usual app, or a file with that app. Returns once the system took
    /// the request, and never waits longer than 25 seconds.
    pub fn open(_what: &Path, _with: Option<&str>) -> Result<(), String> {
        Err(missing("buka app", "open apps"))
    }

    /// Opens a program with arguments, without waiting for it.
    pub fn start_with(_app: &Path, _args: &[&str]) -> Result<(), String> {
        Err(missing("buka app", "open apps"))
    }

    /// A program with that name is running, without `.exe` and whatever the case.
    pub fn has_process(_name: &str) -> bool {
        false
    }

    /// Follows an app on its way to the front.
    pub struct Tracker;

    impl Tracker {
        pub fn new(_path: &Path) -> Self {
            Self
        }
        /// Its process, if it is in front. Asked every 15 ms, so it must be cheap.
        pub fn front(&self) -> Option<i32> {
            None
        }
        /// `Behind` only when it has a window that could be in front.
        pub fn whereabouts(&self) -> Whereabouts {
            Whereabouts::Away
        }
    }

    /// The icon of an installed app as a data URL, 96 pixels or larger. `browser`: the default browser.
    pub fn icon(_id: &str) -> Option<String> {
        None
    }
}

/// The clipboard with all its forms.
///
/// `count` must change with every new content, also with the content that Joki puts there itself.
pub mod board {
    use super::missing;
    use crate::os::Items;

    pub fn count() -> isize {
        0
    }

    pub fn clear() {}

    pub fn text() -> Option<String> {
        None
    }

    /// Puts text there for a moment, with its formatting if `html` is given. Clipboard history must
    /// not keep it. `app`: it goes into an ordinary app and not into a page, which may need another
    /// format.
    pub fn lend(_text: &str, _html: Option<&str>, _app: bool) -> Result<(), String> {
        Err(missing("minjem clipboard", "use the clipboard"))
    }

    /// The content with its formatting as HTML, converted if the app gave another form.
    pub fn html() -> Option<Vec<u8>> {
        None
    }

    /// Everything, so that `write` can put it back exactly.
    pub fn read() -> Items {
        vec![]
    }

    pub fn write(_: &Items) {}
}

/// Pictures of the screen: Windows Graphics Capture or DXGI on Windows, XShm or PipeWire on Linux.
/// Joki's own windows are never in them, except in `around`.
pub mod eyes {
    use super::missing;
    use crate::eyes::Feed;
    use crate::os::photo::Photo;
    use crate::os::{Point, Rect};
    use std::sync::Arc;

    fn blind() -> String {
        missing("motret layar", "take pictures of the screen")
    }

    /// Asked before every picture. `prompt`: ask the user for the permission if that is missing.
    pub fn ready(_prompt: bool) -> Result<(), String> {
        Err(blind())
    }

    /// This part of the screen, but only the windows of that app: other apps stay out of the picture,
    /// also when they lie over it. `most`: the longest side in pixels, 0 for as sharp as the screen.
    pub fn snap(_area: Rect, _pid: i32, _most: f64) -> Result<Photo, String> {
        Err(blind())
    }

    /// One window by its number, also when it is behind another one.
    pub fn window(_id: i64) -> Result<Photo, String> {
        Err(blind())
    }

    /// The same as a JPEG in base64 for the model, at most 1280 pixels long.
    pub fn window_jpeg(_id: i64) -> Result<String, String> {
        Err(blind())
    }

    /// The window of that app at that place, for when `snap` refuses it.
    pub fn window_at(_pid: i32, _area: &Rect) -> Result<String, String> {
        Err(blind())
    }

    /// Every display as the user sees it, by its number from 1. Left out: Joki's layers, the windows in
    /// `hide`, and every window of an app that is `private`, by its name and its id. `most`: the longest
    /// side in pixels.
    pub fn screens(
        _hide: &[i64],
        _private: &dyn Fn(&str, &str) -> bool,
        _most: f64,
    ) -> Result<Vec<(usize, Photo)>, String> {
        Err(blind())
    }

    /// Everything the user sees around the mouse, about 460 by 190 units, to read a tooltip.
    pub fn around(_at: Point) -> Result<Photo, String> {
        Err(blind())
    }

    /// The live picture of a part of the screen, until it is dropped.
    pub enum Stream {}

    impl Stream {
        /// Up to 60 pictures per second, `wide` pixels wide, go to `feed`, each with the moment it
        /// appeared on the screen. While nothing changes, none has to come.
        pub fn open(_area: Rect, _wide: f64, _feed: Arc<Feed>) -> Result<Self, String> {
            Err(blind())
        }
    }
}

/// Reading the text in a picture: Windows.Media.Ocr on Windows.
pub mod ocr {
    use super::missing;
    use crate::os::photo::Photo;

    /// Every line of text with its place: x, y, width and height from 0 to 1, from the top left.
    /// Button names are not sentences, so nothing may be "corrected".
    pub fn words(_: &Photo) -> Result<Vec<(String, [f64; 4])>, String> {
        Err(missing(
            "ngebaca teks di gambar",
            "read the text in a picture",
        ))
    }
}

/// The microphone, and what the computer itself is playing: WASAPI with loopback on Windows,
/// PipeWire or PulseAudio with a monitor on Linux.
///
/// Both use the same clock, so the second can be subtracted from the first. That only works if the
/// time of a chunk is when it sounded, and not when it was delivered.
pub mod sound {
    use super::missing;
    use crate::os::{Chunk, Grant};
    use std::sync::mpsc::Receiver;
    use std::time::Instant;

    /// A microphone or a speaker.
    #[derive(Clone, PartialEq)]
    pub enum Device {}

    fn deaf() -> String {
        missing("dengerin mikrofon", "use the microphone")
    }

    /// Asked before the microphone is opened.
    pub fn ready() -> Result<(), String> {
        Err(deaf())
    }

    /// The one the user picked in the system. `None` if there is none.
    pub fn default_mic() -> Option<Device> {
        None
    }

    pub fn default_speaker() -> Option<Device> {
        None
    }

    /// Samples per second.
    pub fn rate(device: &Device) -> Option<f64> {
        match *device {}
    }

    /// What it plays cannot be heard by the microphone.
    pub fn is_headphones(device: &Device) -> bool {
        match *device {}
    }

    /// The clock that `Chunk::at` uses, in seconds.
    pub fn now() -> f64 {
        static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
        START.elapsed().as_secs_f64()
    }

    /// A recording that is running, first channel only. It stops when dropped.
    pub struct Tape {
        pub rx: Receiver<Chunk>,
        pub rate: f64,
    }

    impl Tape {
        /// As fast as possible, so the first word is not missed.
        pub fn start(device: &Device) -> Result<Self, String> {
            match *device {}
        }
    }

    /// A copy of everything that comes out of the default speaker, Joki's own voice included.
    pub struct Speaker {
        pub tape: Tape,
    }

    impl Speaker {
        pub fn open() -> Result<Self, String> {
            Err(deaf())
        }
        /// The sample rate changed, so it has to be opened again.
        pub fn changed(&self) -> bool {
            false
        }
    }

    pub fn granted() -> Grant {
        Grant::Yes
    }

    pub fn ask() -> bool {
        true
    }
}

/// The speech recogniser that comes with the system.
pub mod recognizer {
    use crate::os::Heard;
    use joki_core::tr;
    use std::sync::mpsc::Sender;
    use tauri::AppHandle;

    fn none() -> String {
        let here = joki_core::system().name();
        tr!(
            "Pengenal suara bawaan {here} belum bisa dipakai. Pilih yang lain di Models.",
            "Joki can't use the speech recognition of {here} yet. Choose another one in Models."
        )
    }

    /// Asked when a conversation starts with it. Asks for a permission if there is one.
    pub fn authorize() -> Result<(), String> {
        Err(none())
    }

    /// What it can listen for, for example `id-ID`. Empty if there is no recogniser.
    pub fn languages() -> Vec<String> {
        vec![]
    }

    /// Starts listening to one sentence. The previous one is over.
    pub fn start(_: &AppHandle, _locale: &str, _: Sender<Heard>) -> Result<(), String> {
        Err(none())
    }

    /// The next piece of sound for it, without the computer's own sound.
    pub fn feed(_samples: &[f32], _rate: f64) {}
}

/// The voice that comes with the system.
pub mod speaker {
    use super::missing;
    use joki_core::Cancel;

    /// Text to a sound file that `Player` can play. `voice` may be empty for the usual one.
    pub fn render(_: &str, _voice: &str, _speed: f32, _: &Cancel) -> Result<Vec<u8>, String> {
        Err(missing("pakai suara bawaan", "use the built-in voice"))
    }

    /// (name, language) of every voice, for example `id-ID`. The best one for a language is picked in
    /// `joki_core::best_voice`.
    pub fn voices() -> Vec<(String, String)> {
        vec![]
    }
}

/// The pictures and the sound inside media files: Media Foundation on Windows, GStreamer or ffmpeg on
/// Linux.
pub mod film {
    use super::missing;
    use crate::os::{Still, Video};
    use joki_core::Cancel;
    use std::path::Path;

    /// A video or a song.
    pub struct Film {
        /// Its length in seconds.
        pub long: f64,
        pub video: Option<Video>,
        pub sound: bool,
        never: Stills,
    }

    impl Film {
        /// `None` if it is not something that plays, for example a picture or a document.
        pub fn open(_: &Path) -> Result<Option<Self>, String> {
            Err(missing("nonton file", "watch files"))
        }
        /// Reads the pictures one after the other, made about that size. `keep` gets the second, the
        /// pixels (four bytes, blue first), their size and the bytes per row. `false` if the format
        /// cannot be read this way.
        pub fn in_order(
            &self,
            _range: (f64, f64),
            _size: (usize, usize),
            _: &Cancel,
            _keep: impl FnMut(f64, &[u8], (usize, usize), usize),
        ) -> bool {
            match self.never {}
        }
        /// Opens single pictures. `side`: about their longest side. `slack`: how many seconds beside
        /// the asked time is still fine.
        pub fn stills(&self, _side: f64, _slack: f64) -> Stills {
            match self.never {}
        }
    }

    pub enum Stills {}

    impl Stills {
        /// The picture at that second, three bytes per pixel and made exactly that size.
        pub fn at(&self, _second: f64, _w: usize, _h: usize) -> Option<Vec<u8>> {
            match *self {}
        }
    }

    /// The sound, one channel, 16 thousand samples per second.
    pub fn sound(_: &Path, _from: f64, _to: f64) -> Option<Vec<f32>> {
        None
    }

    /// A photo, or the first page of a document, with its longest side at most `most` pixels.
    pub fn picture(_: &Path, _most: f64) -> Result<Option<Still>, String> {
        Err(missing("nonton file", "watch files"))
    }
}

/// The Open and Save windows of the system.
pub mod dialog {
    use crate::desktop::Machine;
    use joki_core::{Cancel, Effect};
    use std::path::{Path, PathBuf};

    pub struct Panel {
        /// It asks where to save, and not what to open.
        pub save: bool,
        never: Never,
    }
    enum Never {}

    /// The dialog of that app, if one is open.
    pub fn find(_pid: i32) -> Option<Panel> {
        None
    }

    impl Panel {
        /// Chooses these files, which all exist, and confirms. Succeeds only if the window closed.
        pub fn open(&self, _: &Machine, _: &[PathBuf], _: &Cancel) -> Result<Effect, String> {
            match self.never {}
        }
        /// Saves under this full path and confirms. Succeeds only if the window closed.
        pub fn save(&self, _: &Machine, _: &Path, _: &Cancel) -> Result<Effect, String> {
            match self.never {}
        }
    }
}

/// Dragging files into another app: a small window of Joki under the mouse starts the drag of the
/// system as soon as it is pressed.
pub mod drag {
    use crate::os::{Carried, Point};
    use std::sync::mpsc::Sender;

    /// `tell` hears when the window is ready, when the drag has started, and what the app did with the
    /// files. Dropping it without a word means that it does not work here.
    pub fn carry(_paths: Vec<String>, _at: Point, _tell: Sender<Carried>) {}

    pub fn put_down() {}
}

/// Code inside apps and in a shell.
pub mod code {
    use super::missing;
    use joki_core::Cancel;
    use std::path::Path;
    use std::process::Command;

    /// The scripting language of the system, inside that app. Only the Mac has one.
    pub fn script(_app: &str, _code: &str, _: &Cancel) -> Result<String, String> {
        Err(missing(
            "jalanin kode di app itu",
            "run code inside that app",
        ))
    }

    /// Lets an Adobe app run an ExtendScript file.
    pub fn adobe(_app: &str, _file: &str, _: &Cancel) -> Result<(), String> {
        Err(missing(
            "jalanin kode di app itu",
            "run code inside that app",
        ))
    }

    /// A shell that will run this code in this folder. Unless it is `free`, a fence must keep it from
    /// writing outside the user's ordinary folders and from reading keys. `openly`: whether the internet
    /// and other apps are allowed, because the user was asked. Without a fence it must be refused.
    pub fn shell(
        _code: &str,
        _folder: &Path,
        _free: bool,
        _openly: (bool, bool),
    ) -> Result<Command, String> {
        Err(missing("jalanin perintah shell", "run shell commands"))
    }

    /// The Python that can talk to LibreOffice, if there is one.
    pub fn office() -> Option<String> {
        None
    }

    /// Makes LibreOffice listen under that name, also one that is open already.
    pub fn open_office(_name: &str) -> Result<(), String> {
        Err(missing("ngobrol sama LibreOffice", "talk to LibreOffice"))
    }

    /// What the model must know when the fence stopped something.
    pub fn fenced(_said: &str) -> Option<&'static str> {
        None
    }
}
