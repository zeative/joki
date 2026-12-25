//! The seam between Joki and the system it runs on.
//!
//! Everything outside this folder is the same on every system: the agent loop in `joki-core`, and in
//! this crate the parts that find a target, check a click against the screen before it, read typed
//! text back, wait until an app is calm, scroll to a piece of text, edit documents and tables, run
//! reflexes and drawings, subtract the computer's own sound from the microphone, and show the island,
//! the notes and the app window. They only know the types in `shape` and the functions below.
//!
//! Each system has a folder with the same modules in it: `macos`, `windows` and `linux`. A caller
//! writes `os::input::mouse(..)` and gets the one it was built for. There is no trait in between,
//! because there is never more than one system in a build: a function that is missing or different in
//! one of them simply does not compile there.
//!
//! # What every primitive guarantees
//!
//! - It does one small thing, and decides nothing. Retrying, checking and waiting happen above.
//! - It never pretends. What did not work comes back as an error, `None` or `false`, never as success.
//!   Errors are sentences that the model can read, and `t()` or `tr!` when the user reads them.
//! - It never panics and never waits forever for another app.
//! - It may be called from any thread, unless it says that it needs the main thread.
//! - Every place is in units of the whole screen, the same for the mouse, the elements, the windows and
//!   the pictures: points on the Mac, real pixels elsewhere. `Display::scale` leads to the CSS pixels of
//!   a window, and only `island` and `notes` need it.
//! - Every key has the name that `joki_core::normalize_keys` gives it. `cmd` is Command on the Mac and
//!   Ctrl elsewhere.
//! - Every app is known by the id that `joki_core::app_id` gives it, because the rules about password
//!   managers, banks, terminals and editors depend on it.
//!
//! What each single function must do is written at the functions in `absent`, which are also what a
//! system uses for as long as it has nothing better. A system may of course do more: `snap` on the Mac
//! leaves out other apps even where they cover the window, and `Panel` drives its Open window in a way
//! that no other system has.
//!
//! # The modules, and where they are missing
//!
//! | Module | What it gives | Windows | Linux |
//! | --- | --- | --- | --- |
//! | `tree` | The elements of other apps: reading, pressing, focus, selection, menus | there, through UI Automation, with several questions on their way at once | there, through AT-SPI2, with many questions on their way at once |
//! | `input` | Mouse, wheel, keys, typing; where the mouse is, and Esc | there, through SendInput. Windows drops what is meant for an app that runs as administrator | there, through XTest, and through the portal under Wayland. KWin does not tell about Esc |
//! | `screen` | Displays, windows from front to back, the top edge for the island | there | there. Under Wayland `desk` asks the desktop: an extension of GNOME, a script of KWin |
//! | `eyes` | Pictures of an app, of a window, of what is around the mouse; live at 60 per second | there, through PrintWindow, and live through Graphics Capture | there, through Composite, Damage and shared memory. Under Wayland the desktop gives the picture of a window, and PipeWire the live one |
//! | `photo` | A picture in memory, JPEG | there, in `plain` | there, in `plain` |
//! | `ocr` | The text in a picture | there, through Windows.Media.Ocr | there, through the models of PP-OCR, which come with the app |
//! | `apps` | The app in front, all apps, opening, bringing to the front, icons | there, through the Start menu, with the apps from the Store | there, through desktop entries |
//! | `board` | The clipboard with all its forms, lent and given back | there | there. On KWin through its protocol for clipboard managers |
//! | `dialog` | Open and Save windows | there, through the fields of the common dialog | there, for GTK 3, GTK 4, Qt and KDE |
//! | `drag` | Dropping files into an app | there, through OLE | there, through GTK |
//! | `colors` | The color panel that apps share | does not exist here | does not exist here |
//! | `code` | A shell inside a fence, code inside apps | there: PowerShell inside an AppContainer. What drives Office runs outside of it, after a question | there: a shell inside Landlock and seccomp, LibreOffice through UNO, Blender |
//! | `film` | Frames and sound of media files | there, through Media Foundation | there, through the programs ffmpeg, pdftoppm and LibreOffice |
//! | `sound` | The microphone, and what the speaker plays, on one clock | there, through WASAPI with loopback | there, through the protocol of PulseAudio, which PipeWire speaks too |
//! | `recognizer` | Speech to text on this computer | an open model, in `hearing` | the same |
//! | `voice` | The built-in voice, and playing sound | there, the voices of Windows | there, through eSpeak NG, which sounds like a machine |
//! | `vault` | The API keys | Credential Manager | Secret Service, or a private file without one |
//! | `surface` | What Joki's own windows need: above everything, never the focus, clicks fall through | there | there. On KDE under Wayland as layers of the desktop |
//! | `access` | Permissions of the system | only the microphone has a switch | nothing to ask on X11. Under Wayland the user allows it once |
//! | `about` | Version, languages, folders, volume, thread priority, what does not work in this session | there | there |
//! | `practice` | What the self-test works with | there | there |
//!
//! Where the elements are missing but the hands and the eyes are there, Joki works from the picture
//! alone. That is enough for drawings and games, but then it does not know the address of a page or a
//! password field, and the rules about sensitive sites need those. So a system may not be released
//! before it has its `tree`.
//!
//! # Adding one
//!
//! Copy the module out of `absent` into the folder of the system, fill it in, and change its line in
//! that `mod.rs`. A recogniser or a voice also has to be announced in `System::hears` or `System::talks`
//! of `joki-core`, which is what the models page and the first settings follow. Then run the scenario
//! that needs it: `scripts/selftest.sh [scenario]` with the installed app. Once all of them pass in
//! `release.yml`, the switch at its top puts the system into the public releases.

use joki_core::System;

/// The system that this copy of Joki was built for.
pub const HERE: System = if cfg!(target_os = "macos") {
    System::Mac
} else if cfg!(target_os = "windows") {
    System::Windows
} else {
    System::Linux
};

mod shape;
pub use shape::*;

#[cfg(not(target_os = "macos"))]
mod absent;
#[cfg(not(target_os = "macos"))]
pub mod hearing;
#[cfg(not(target_os = "macos"))]
mod plain;
#[cfg(unix)]
mod unix;

#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod here;
#[cfg(target_os = "windows")]
#[path = "windows/mod.rs"]
mod here;
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod here;

#[cfg(not(target_os = "macos"))]
pub use here::ocr;
pub use here::{
    about, access, apps, board, code, colors, dialog, drag, eyes, film, input, photo, practice,
    recognizer, screen, sound, surface, tree, vault, voice, KEYS,
};
