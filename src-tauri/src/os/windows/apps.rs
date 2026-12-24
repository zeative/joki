//! The apps on this computer: which one is in front, which exist, and opening them.
//!
//! What exists is what the Start menu shows. Windows keeps that in one folder that holds the apps from
//! the Store as well as the ordinary programs, with the names that the user reads.

use super::screen::{self, bounds, class, front_window, inner, stack};
use super::{narrow, picture, wide};
use crate::os::{Front, Installed, Mods, Whereabouts};
use crate::takeover::mark_own_event;
use joki_core::app_id;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, FILETIME, HANDLE, HWND, PROPERTYKEY, SIZE, STILL_ACTIVE,
};
use windows::Win32::Security::TOKEN_QUERY;
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDataObject, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, GetExitCodeProcess, GetProcessTimes, OpenProcess,
    OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE};
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, AssocQueryStringW, BHID_DataObject, BHID_EnumItems,
    FOLDERID_AppsFolder, IApplicationActivationManager, IAssocHandler, IEnumShellItems,
    IObjectWithAppUserModelID, IShellItem, IShellItem2, IShellItemArray, IShellItemImageFactory,
    SHAssocEnumHandlers, SHCreateItemFromParsingName, SHCreateShellItemArrayFromShellItem,
    SHGetKnownFolderItem, ShellExecuteExW, ShellExecuteW, AO_NONE, ASSOCF_IS_PROTOCOL,
    ASSOCF_NOTRUNCATE, ASSOCSTR_EXECUTABLE, ASSOC_FILTER_NONE, KF_FLAG_DEFAULT,
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SIGDN, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetAncestor, GetForegroundWindow,
    GetShellWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SetForegroundWindow, ShowWindowAsync, ASFW_ANY, GA_ROOTOWNER, SW_RESTORE, SW_SHOWNORMAL,
};

/// Nothing that opens an app may take longer than this.
const MOST: Duration = Duration::from_secs(25);

fn process_of(window: HWND) -> i32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid as i32
}

/// The process whose app is in that window. Apps from the Store sit inside a frame that belongs to
/// Windows, and some apps let another program show their dialogs.
pub(super) fn pid_of(window: HWND) -> i32 {
    let top = unsafe { GetAncestor(window, GA_ROOTOWNER) };
    let window = match top.is_invalid() || !screen::is_shown(top) {
        true => window,
        false => top,
    };
    let frame = process_of(window);
    if class(window) != "ApplicationFrameWindow" {
        return frame;
    }
    let cores = inner(window, "Windows.UI.Core.CoreWindow");
    let own = cores.into_iter().map(process_of).find(|p| *p != frame);
    own.unwrap_or(frame)
}

/// Runs that with a handle to the process, as far as an ordinary app may look into it.
fn with_process<T>(pid: i32, work: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    let process =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32) }.ok()?;
    let out = work(process);
    let _ = unsafe { CloseHandle(process) };
    out
}

fn program(pid: i32) -> Option<PathBuf> {
    with_process(pid, |p| {
        let mut path = [0u16; 1024];
        let mut size = path.len() as u32;
        let to = PWSTR(path.as_mut_ptr());
        unsafe { QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, to, &mut size) }.ok()?;
        Some(narrow(&path).into())
    })
}

/// The id that an app from the Store has in the Start menu.
fn store_id(pid: i32) -> Option<String> {
    with_process(pid, |p| {
        let mut id = [0u16; 512];
        let mut size = id.len() as u32;
        let to = PWSTR(id.as_mut_ptr());
        let found = unsafe { GetApplicationUserModelId(p, &mut size, Some(to)) };
        found.is_ok().then(|| narrow(&id))
    })
}

/// The name that the maker wrote into the program, for example "Google Chrome".
fn described(program: &Path) -> Option<String> {
    let path = wide(&program.to_string_lossy());
    let path = PCWSTR(path.as_ptr());
    let size = unsafe { GetFileVersionInfoSizeW(path, None) };
    let mut all = vec![0u8; size as usize];
    unsafe { GetFileVersionInfoW(path, None, size, all.as_mut_ptr().cast()) }.ok()?;
    let ask = |what: PCWSTR| {
        let (mut at, mut long) = (std::ptr::null_mut(), 0);
        let found = unsafe { VerQueryValueW(all.as_ptr().cast(), what, &mut at, &mut long) };
        (found.as_bool() && long > 0).then_some((at, long as usize))
    };
    // The language that the texts were written in comes first.
    let (at, _) = ask(w!("\\VarFileInfo\\Translation"))?;
    let [language, page] = unsafe { *at.cast::<[u16; 2]>() };
    let name = wide(&format!(
        "\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"
    ));
    let (at, long) = ask(PCWSTR(name.as_ptr()))?;
    let text = narrow(unsafe { std::slice::from_raw_parts(at.cast::<u16>(), long) });
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

/// One entry of the Start menu.
#[derive(Clone, Debug)]
struct Entry {
    name: String,
    /// What Windows opens it by.
    id: String,
    /// The program behind it, in small letters. Apps from the Store do not tell theirs.
    program: Option<String>,
}

fn small(path: &Path) -> String {
    path.to_string_lossy().to_lowercase().replace('/', "\\")
}

/// Work with the shell, on a thread of its own because the shell wants it set up in another way than
/// the rest of Joki. `None` if it takes too long.
pub(super) fn shell<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = channel();
    std::thread::spawn(move || unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let _ = tx.send(work());
        if ready {
            CoUninitialize();
        }
    });
    rx.recv_timeout(MOST).ok()
}

fn text(got: windows::core::Result<PWSTR>) -> Option<String> {
    let raw = got.ok()?;
    let text = unsafe { raw.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(raw.0.cast())) };
    text.filter(|t| !t.is_empty())
}

fn read_menu() -> windows::core::Result<Vec<Entry>> {
    let shown = |item: &IShellItem, how: SIGDN| text(unsafe { item.GetDisplayName(how) });
    let mut out = vec![];
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let (mut one, mut count) = ([None], 0);
            if all.Next(&mut one, Some(&mut count)).is_err() || count == 0 {
                break;
            }
            let Some(item) = one[0].take() else { break };
            let (Some(name), Some(id)) = (
                shown(&item, SIGDN_NORMALDISPLAY),
                shown(&item, SIGDN_PARENTRELATIVEPARSING),
            ) else {
                continue;
            };
            let target: PROPERTYKEY = PKEY_Link_TargetParsingPath;
            let target = item.cast::<IShellItem2>();
            let target = target.and_then(|i| i.GetString(&PKEY_Link_TargetParsingPath));
            let target = text(target).map(|t| small(Path::new(&t)));
            // Manuals and web pages are in the menu too.
            const PAPERS: &[&str] = &[
                ".chm", ".doc", ".docx", ".hlp", ".htm", ".html", ".mht", ".pdf", ".rtf", ".txt",
                ".url",
            ];
            let is_paper = |t: &str| t.contains("://") || PAPERS.iter().any(|p| t.ends_with(p));
            if is_paper(&id.to_lowercase()) || target.as_deref().is_some_and(is_paper) {
                continue;
            }
            let program = target.filter(|t| t.ends_with(".exe"));
            out.push(Entry { name, id, program });
        }
    }
    Ok(out)
}

type Menu = Arc<Vec<Entry>>;
static KNOWN_MENU: Mutex<Option<(Instant, Menu)>> = Mutex::new(None);

fn known_menu() -> Option<(Instant, Menu)> {
    let known = KNOWN_MENU.lock().unwrap_or_else(|e| e.into_inner());
    known.clone()
}

/// Reading the Start menu takes a fraction of a second, so what was read once is kept.
fn menu() -> Menu {
    known_menu().map_or_else(new_menu, |(_, all)| all)
}

/// The same with what was installed since then.
fn new_menu() -> Menu {
    const KEEP: Duration = Duration::from_secs(60);
    let old = known_menu();
    if let Some((_, all)) = old.as_ref().filter(|(t, _)| t.elapsed() < KEEP) {
        return all.clone();
    }
    // Nobody who only wants to know a name waits for this.
    let new = shell(read_menu).and_then(|r| r.ok()).unwrap_or_default();
    let new = match old {
        Some((_, old)) if new.is_empty() => old,
        _ => Arc::new(new),
    };
    let mut known = KNOWN_MENU.lock().unwrap_or_else(|e| e.into_inner());
    *known = Some((Instant::now(), new.clone()));
    new
}

/// Reads the Start menu before anyone needs it.
pub(super) fn warm_up() {
    std::thread::spawn(new_menu);
}

/// Windows' own apps by a part of their id, with their English and Indonesian names. The menu only has
/// the names in the language of Windows, and people use both.
const OWN: &[(&str, &[&str])] = &[
    (
        "immersivecontrolpanel",
        &["Settings", "Pengaturan", "Setelan"],
    ),
    (
        "microsoft.windows.explorer",
        &["File Explorer", "Explorer", "Penjelajah File"],
    ),
    ("microsoft.windowscalculator", &["Calculator", "Kalkulator"]),
    ("win32calc.exe", &["Calculator", "Kalkulator"]),
    ("microsoft.windowsnotepad", &["Notepad"]),
    ("microsoft.paint", &["Paint"]),
    ("microsoft.windows.photos", &["Photos", "Foto"]),
    ("microsoft.windowscamera", &["Camera", "Kamera"]),
    ("microsoft.windowsalarms", &["Clock", "Jam", "Alarm"]),
    ("microsoft.windowsstore", &["Microsoft Store", "Store"]),
    ("microsoft.windowsmaps", &["Maps", "Peta"]),
    ("microsoft.bingweather", &["Weather", "Cuaca"]),
    ("microsoft.zunemusic", &["Media Player", "Pemutar Media"]),
    ("microsoft.zunevideo", &["Movies & TV", "Film & TV"]),
    (
        "microsoft.microsoftstickynotes",
        &["Sticky Notes", "Catatan Tempel"],
    ),
    (
        "microsoft.windowssoundrecorder",
        &["Sound Recorder", "Perekam Suara"],
    ),
    (
        "microsoft.screensketch",
        &["Snipping Tool", "Alat Pemotong"],
    ),
    ("microsoft.windowsterminal", &["Terminal"]),
    (
        "microsoft.windows.controlpanel",
        &["Control Panel", "Panel Kontrol"],
    ),
    ("microsoft.outlookforwindows", &["Outlook", "Mail", "Email"]),
    ("microsoft.todos", &["To Do"]),
];

/// The address of an entry, for `open`. It ends in the name, because that is another way to call it.
fn address(e: &Entry) -> PathBuf {
    let name = e.name.replace(['\\', '/'], " ");
    PathBuf::from(format!("{MENU}{}\\{name}.app", e.id))
}
const MENU: &str = "shell:AppsFolder\\";

/// The entry that such an address, or the path of a program, belongs to.
fn entry(path: &Path) -> Option<Entry> {
    let menu = menu();
    let path = path.to_string_lossy();
    if let Some(rest) = path.strip_prefix(MENU) {
        let id = rest.rsplit_once('\\').map_or(rest, |(id, _)| id);
        return menu.iter().find(|e| e.id == id).cloned();
    }
    let own = small(Path::new(&*path));
    let mut same = menu.iter().filter(|e| e.program.as_ref() == Some(&own));
    let first = same.next().cloned();
    // Several entries can start the same program with something else to do.
    first.filter(|_| same.next().is_none())
}

/// What is known about a process that does not change while it runs.
#[derive(Clone, Default)]
struct About {
    program: PathBuf,
    store: Option<String>,
    name: String,
}

fn about(pid: i32) -> About {
    static KNOWN: Mutex<Option<HashMap<i32, About>>> = Mutex::new(None);
    let Some(program) = program(pid) else {
        return About::default();
    };
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    // A number is given to another program later, so that is compared too.
    let old = known().as_ref().and_then(|k| k.get(&pid)).cloned();
    if let Some(a) = old.filter(|a| a.program == program) {
        return a;
    }
    let store = store_id(pid);
    let own = small(&program);
    let named = match &store {
        Some(id) => menu().iter().find(|e| e.id == *id).map(|e| e.name.clone()),
        None if own.ends_with("\\explorer.exe") => {
            let explorer = "Microsoft.Windows.Explorer";
            menu()
                .iter()
                .find(|e| e.id == explorer)
                .map(|e| e.name.clone())
        }
        None => entry(&program).map(|e| e.name),
    };
    let stem = || program.file_stem().unwrap_or_default().to_string_lossy();
    let new = About {
        name: named
            .or_else(|| described(&program))
            .unwrap_or_else(|| stem().into_owned()),
        store,
        program,
    };
    let mut known = known();
    let known = known.get_or_insert_default();
    if known.len() > 400 {
        known.clear();
    }
    known.insert(pid, new.clone());
    new
}

pub(super) fn name_of(pid: i32) -> String {
    about(pid).name
}

pub fn frontmost() -> Option<Front> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    let pid = pid_of(window);
    let about = about(pid);
    // Between two apps, the part of Windows that draws all windows holds the place for a moment.
    if small(&about.program).ends_with("\\dwm.exe") {
        return None;
    }
    keep_watch(pid);
    Some(Front {
        pid,
        id: app_id(&about.program.to_string_lossy()),
        name: match about.name {
            // A program that runs as administrator does not tell its name.
            n if n.is_empty() => screen::title(window),
            n => n,
        },
    })
}

pub fn id_of(pid: i32) -> String {
    app_id(&about(pid).program.to_string_lossy())
}

pub fn is_alive(pid: i32) -> bool {
    let running = with_process(pid, |p| {
        let mut code = 0;
        unsafe { GetExitCodeProcess(p, &mut code) }.ok()?;
        Some(code == STILL_ACTIVE.0 as u32)
    });
    running.unwrap_or(false)
}

/// The app runs as administrator and Joki does not. Then Windows drops every click and key for it,
/// without telling anyone.
pub(super) fn is_out_of_reach(pid: i32) -> bool {
    let closed = with_process(pid, |p| {
        let mut token = HANDLE::default();
        let open = unsafe { OpenProcessToken(p, TOKEN_QUERY, &mut token) };
        if open.is_ok() {
            let _ = unsafe { CloseHandle(token) };
        }
        Some(open.is_err_and(|e| e.code() == E_ACCESSDENIED))
    });
    closed.unwrap_or(false)
}

/// The apps that were in front lately, held on to so that Windows still tells how they ended.
static WATCHED: Mutex<Vec<(i32, isize)>> = Mutex::new(vec![]);

fn keep_watch(pid: i32) {
    const MOST: usize = 6;
    let mut all = WATCHED.lock().unwrap_or_else(|e| e.into_inner());
    if all.iter().any(|(p, _)| *p == pid) && is_alive(pid) {
        return;
    }
    let drop_it = |(_, h): (i32, isize)| {
        let _ = unsafe { CloseHandle(HANDLE(h as *mut _)) };
    };
    // The number belongs to a new app now.
    if let Some(i) = all.iter().position(|(p, _)| *p == pid) {
        drop_it(all.remove(i));
    }
    if all.len() >= MOST {
        drop_it(all.remove(0));
    }
    let open = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32) };
    all.extend(open.map(|h| (pid, h.0 as isize)));
}

/// It is gone, and Windows says that it failed. An app here also ends when its last window is closed,
/// and that is nothing special.
pub fn crashed(pid: i32) -> bool {
    /// What a program gets that ends itself because it found an error.
    const ABORTED: u32 = 0x4000_0015;
    let all = WATCHED.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, h)) = all.iter().find(|(p, _)| *p == pid) else {
        return false;
    };
    let mut code = 0;
    let known = unsafe { GetExitCodeProcess(HANDLE(*h as *mut _), &mut code) }.is_ok();
    // Every error of Windows itself has the highest bit.
    known && (code >= 0x8000_0000 || code == ABORTED)
}

/// Every window of that app that the user could be shown, also a minimized one.
fn windows_of(own: impl Fn(i32) -> bool) -> Vec<HWND> {
    unsafe extern "system" fn add(
        w: HWND,
        to: windows::Win32::Foundation::LPARAM,
    ) -> windows::core::BOOL {
        (*(to.0 as *mut Vec<HWND>)).push(w);
        windows::core::BOOL(1)
    }
    let mut all: Vec<HWND> = vec![];
    let to = windows::Win32::Foundation::LPARAM(&raw mut all as isize);
    let _ = unsafe { EnumWindows(Some(add), to) };
    all.retain(|w| {
        let shown = unsafe { IsWindowVisible(*w) }.as_bool();
        shown && screen::is_regular(*w) && own(pid_of(*w))
    });
    // The minimized ones, which have no place on the screen, come last.
    all.sort_by_key(|w| unsafe { IsIconic(*w) }.as_bool());
    all
}

/// Windows only lets an app come to the front that the user has just touched. An empty movement of the
/// mouse is enough for that.
fn earn_the_front() {
    mark_own_event();
    let nothing = INPUT {
        r#type: INPUT_MOUSE,
        ..Default::default()
    };
    unsafe {
        SendInput(&[nothing], size_of::<INPUT>() as i32);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// The Start menu and the search of Windows lie over everything and keep the keyboard, also when another
/// window comes to the front. For the user they close by themselves then.
fn close_start_menu() {
    const OWN: &[&str] = &[
        "searchapp",
        "searchhost",
        "shellexperiencehost",
        "shellhost",
        "startmenuexperiencehost",
    ];
    let is_open = || {
        let front = unsafe { GetForegroundWindow() };
        let host = program(process_of(front)).map(|p| app_id(&p.to_string_lossy()));
        !front.is_invalid() && host.is_some_and(|h| OWN.contains(&h.as_str()))
    };
    // The first Esc only empties the field for searching.
    for _ in 0..3 {
        if !is_open() {
            return;
        }
        for down in [true, false] {
            super::input::key("escape", down, Mods::NONE);
        }
        let begun = Instant::now();
        while is_open() && begun.elapsed() < Duration::from_millis(250) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Brings that window to the front. `false` if Windows refused.
pub(super) fn to_front(window: HWND) -> bool {
    let there = || unsafe { GetForegroundWindow() } == window;
    let arrives = || {
        let begun = Instant::now();
        while !there() && begun.elapsed() < Duration::from_millis(120) {
            std::thread::sleep(Duration::from_millis(5));
        }
        there()
    };
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        if there() {
            return true;
        }
        close_start_menu();
        earn_the_front();
        let _ = SetForegroundWindow(window);
        if arrives() {
            return true;
        }
        // Sharing the queue of the app in front also counts as having been touched.
        let (own, front) = (
            GetCurrentThreadId(),
            GetWindowThreadProcessId(GetForegroundWindow(), None),
        );
        let joined = front != 0 && AttachThreadInput(own, front, true).as_bool();
        let _ = BringWindowToTop(window);
        let _ = SetForegroundWindow(window);
        if joined {
            let _ = AttachThreadInput(own, front, false);
        }
    }
    arrives()
}

/// Asks politely. Windows may ignore it.
pub fn activate(pid: i32) {
    if let Some(w) = windows_of(|p| p == pid).first() {
        to_front(*w);
    }
}

/// Always obeyed. Without that app the next window comes, or else the desktop, which is always there.
pub fn insist(pid: i32) -> Result<(), String> {
    let own = std::process::id() as i32;
    let mut all = windows_of(|p| p == pid);
    all.extend(windows_of(|p| p != own));
    all.push(unsafe { GetShellWindow() });
    match all.into_iter().take(4).any(to_front) {
        true => Ok(()),
        false => Err("Windows did not let another app come to the front".into()),
    }
}

/// Brings that app to the front once more.
pub fn raise(pid: i32) {
    if let Some(w) = front_window(pid).or_else(|| windows_of(|p| p == pid).first().copied()) {
        to_front(w);
    }
}

/// Everything in the Start menu, running apps first. Windows' own apps are there under their English
/// and Indonesian names too.
pub fn installed() -> Vec<Installed> {
    let menu = new_menu();
    let mut all = running();
    let add = |all: &mut Vec<Installed>, name: &str, e: &Entry| {
        all.push(Installed {
            name: name.into(),
            path: address(e),
        });
    };
    for e in menu.iter() {
        if !all.iter().any(|a| a.name == e.name && a.path == address(e)) {
            add(&mut all, &e.name, e);
        }
    }
    for e in menu.iter() {
        let id = e.id.to_lowercase();
        let own = OWN.iter().filter(|(part, _)| id.contains(part));
        for name in own.flat_map(|(_, names)| *names) {
            if *name != e.name {
                add(&mut all, name, e);
            }
        }
    }
    all
}

/// Apps with a window, not background processes and not Joki.
pub fn running() -> Vec<Installed> {
    let own = std::process::id() as i32;
    let mut out: Vec<Installed> = vec![];
    for w in windows_of(|p| p != own) {
        let a = about(pid_of(w));
        if a.name.is_empty() || out.iter().any(|o| o.name == a.name) {
            continue;
        }
        let known = match &a.store {
            Some(id) => menu().iter().find(|e| e.id == *id).cloned(),
            None => entry(&a.program),
        };
        out.push(Installed {
            path: known.map_or(a.program, |e| address(&e)),
            name: a.name,
        });
    }
    out
}

/// Whether a process is the app that a path stands for.
#[derive(Clone, Default)]
struct Wanted {
    program: Option<String>,
    store: Option<String>,
}

impl Wanted {
    fn new(path: &Path) -> Self {
        if let Some(e) = entry(path) {
            let explorer = e.id == "Microsoft.Windows.Explorer";
            let windows = std::env::var("WINDIR").unwrap_or_default();
            let program = explorer.then(|| small(&Path::new(&windows).join("explorer.exe")));
            return Self {
                program: e.program.or(program),
                store: Some(e.id),
            };
        }
        Self {
            program: Some(small(path)),
            store: None,
        }
    }

    fn is(&self, pid: i32) -> bool {
        let a = about(pid);
        if a.store.is_some() && a.store == self.store {
            return true;
        }
        let own = small(&a.program);
        self.program.as_ref().is_some_and(|p| {
            // Some start through a small program next to the real one, or in the folder above it.
            let folder = p.rsplit_once('\\').map_or("", |(f, _)| f);
            let shared = [
                "\\windows",
                "\\windows\\system32",
                "\\program files",
                "\\programs",
            ];
            let shared = folder.len() < 4 || shared.iter().any(|s| folder.ends_with(s));
            own == *p || !shared && own.starts_with(&format!("{folder}\\"))
        })
    }
}

/// The windows that were there before the last app was opened. A new one belongs to it, also when it
/// is shown by another program, as Terminal does for a command line.
static BEFORE: Mutex<Option<(Instant, HashSet<isize>)>> = Mutex::new(None);

fn before() -> MutexGuard<'static, Option<(Instant, HashSet<isize>)>> {
    BEFORE.lock().unwrap_or_else(|e| e.into_inner())
}

fn remember_windows() {
    let all = stack().into_iter().map(|w| w.0 as isize).collect();
    *before() = Some((Instant::now(), all));
}

/// What the shell says when it cannot open something.
fn refusal(code: u32, what: &str) -> String {
    match code {
        2 | 3 => format!("{what} was not found"),
        5 => format!("Windows did not allow {what} to be opened"),
        1155 => format!("no app is set to open {what}. Say which app with open_app first"),
        1223 => "the user said no to the question of Windows".into(),
        n => windows::core::Error::from_hresult(windows::core::HRESULT::from_win32(n)).message(),
    }
}

/// Hands it to the shell, like a double click.
fn execute(what: &str, args: &str) -> Result<(), String> {
    close_start_menu();
    remember_windows();
    earn_the_front();
    let (what, args) = (what.to_string(), args.to_string());
    let done = shell(move || {
        let (file, args) = (wide(&what), wide(&args));
        let mut about = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        unsafe { ShellExecuteExW(&mut about) }
            .map_err(|e| refusal(e.code().0 as u32 & 0xffff, &what))
    });
    done.unwrap_or_else(|| {
        Err(
            "it did not finish opening within 25 seconds. Windows may be asking something on \
                   screen: look at it, wait for it, or use another app"
                .into(),
        )
    })
}

fn is_program(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// Opens an app, a file with its usual app, or a file with that app. An app that is already open comes
/// to the front, as it does on the taskbar.
pub fn open(what: &Path, with: Option<&str>) -> Result<(), String> {
    if let Some(app) = with {
        return open_with(what, app);
    }
    let known = entry(what);
    if known.is_some() || is_program(what) {
        let wanted = Wanted::new(what);
        if let Some(w) = windows_of(|p| wanted.is(p)).first() {
            if to_front(*w) {
                return Ok(());
            }
        } else if wanted.program.as_deref().is_some_and(is_starting) {
            return Ok(());
        }
    }
    match known {
        Some(e) => execute(&format!("{MENU}{}", e.id), ""),
        None => execute(&what.to_string_lossy(), ""),
    }
}

fn open_with(what: &Path, app: &str) -> Result<(), String> {
    let all = installed();
    let names: Vec<String> = all.iter().map(|a| a.name.clone()).collect();
    let app = joki_core::find_app(app, &names).ok_or(format!("no app called {app:?}"))?;
    let path = &all[app].path;
    let known = entry(path);
    let program = match &known {
        Some(e) => e.program.clone(),
        // A program that is open, and that the menu starts in several ways.
        None => is_program(path).then(|| path.to_string_lossy().into()),
    };
    if let Some(program) = program {
        return execute(&program, &format!("\"{}\"", what.display()));
    }
    let app = known.ok_or("that app cannot be told to open a file")?;
    // An app from the Store is told through Windows.
    close_start_menu();
    remember_windows();
    earn_the_front();
    let what = what.to_path_buf();
    let told = shell(move || unsafe {
        let file = wide(&what.to_string_lossy());
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(file.as_ptr()), None)?;
        if let Some(way) = way_to_open(&what, &app.id) {
            let files: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
            return way.Invoke(&files);
        }
        let files: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
        let start: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
        let id = wide(&app.id);
        let id = PCWSTR(id.as_ptr());
        let told = start.ActivateForFile(id, &files, PCWSTR::null());
        // An app that does not say that it opens such files may still do it when it is started with one.
        let line = wide(&format!("\"{}\"", what.display()));
        let start = |_| start.ActivateApplication(id, PCWSTR(line.as_ptr()), AO_NONE);
        told.or_else(start).map(drop)
    });
    match told {
        Some(Ok(_)) => Ok(()),
        Some(Err(e)) => Err(e.message()),
        None => Err("the app did not answer".into()),
    }
}

/// How this app opens such a file, if it is one of those that Windows offers for it in "Open with".
unsafe fn way_to_open(file: &Path, id: &str) -> Option<IAssocHandler> {
    let kind = wide(&format!(".{}", file.extension()?.to_string_lossy()));
    let all = SHAssocEnumHandlers(PCWSTR(kind.as_ptr()), ASSOC_FILTER_NONE).ok()?;
    loop {
        let mut one = [None];
        all.Next(&mut one, None).ok()?;
        let way: IAssocHandler = one[0].take()?;
        let whose = way.cast::<IObjectWithAppUserModelID>();
        let whose = whose.and_then(|w| w.GetAppID());
        if text(whose).is_some_and(|w| w.eq_ignore_ascii_case(id)) {
            return Some(way);
        }
    }
}

/// The program that opens such addresses. Not known for apps from the Store.
fn handler(scheme: &str) -> Option<PathBuf> {
    let scheme = wide(scheme);
    let mut path = [0u16; 1024];
    let mut size = path.len() as u32;
    let how = ASSOCF_IS_PROTOCOL | ASSOCF_NOTRUNCATE;
    let to = PWSTR(path.as_mut_ptr());
    let scheme = PCWSTR(scheme.as_ptr());
    unsafe { AssocQueryStringW(how, ASSOCSTR_EXECUTABLE, scheme, None, Some(to), &mut size) }
        .ok()
        .ok()?;
    let path = PathBuf::from(narrow(&path));
    let own = path.file_name()?.to_string_lossy().to_lowercase();
    // This one only passes it on.
    (path.is_file() && own != "launchwinapp.exe").then_some(path)
}

/// Opens an address. Returns the app that handles it.
pub fn open_url(url: &str) -> Result<Option<PathBuf>, String> {
    execute(url, "")?;
    let scheme = url.split_once(':').map_or("https", |(s, _)| s);
    Ok(handler(scheme).map(|p| match entry(&p) {
        Some(e) => address(&e),
        None => p,
    }))
}

/// Opens an address without waiting for anything.
pub fn show_page(url: &str) {
    let what = wide(url);
    let what = PCWSTR(what.as_ptr());
    unsafe { ShellExecuteW(None, w!("open"), what, None, None, SW_SHOWNORMAL) };
}

/// Runs a command in a console window of its own, for something only the user can do there.
pub fn in_terminal(path: &Path, args: &[&str], _home: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // The first quoted text after `start` is the title of the window.
    let line = format!("/C start \"\" \"{}\" {}", path.display(), args.join(" "));
    let opened = super::quiet("cmd").raw_arg(line).spawn();
    opened.map(drop).map_err(|e| e.to_string())
}

/// Opens the program with these arguments, without waiting for it.
pub fn start_with(app: &Path, args: &[&str]) -> Result<(), String> {
    let program = match entry(app) {
        Some(e) => PathBuf::from(e.program.ok_or("this app does not take arguments")?),
        None => app.to_path_buf(),
    };
    remember_windows();
    earn_the_front();
    let started = super::quiet(&program).args(args).spawn();
    started.map(drop).map_err(|e| e.to_string())
}

/// The processes of a program, by the name of its file.
fn processes(file: &str) -> Vec<i32> {
    let Ok(all) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return vec![];
    };
    let mut one = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut more = unsafe { Process32FirstW(all, &mut one) }.is_ok();
    let mut out = vec![];
    while more {
        if narrow(&one.szExeFile).to_lowercase() == file {
            out.push(one.th32ProcessID as i32);
        }
        more = unsafe { Process32NextW(all, &mut one) }.is_ok();
    }
    let _ = unsafe { CloseHandle(all) };
    out
}

/// A program with that name is running, whatever the case and without `.exe`.
pub fn has_process(name: &str) -> bool {
    !processes(&format!("{}.exe", name.to_lowercase())).is_empty()
}

/// It was started a moment ago, so its window is still coming. Starting it again would give two.
fn is_starting(program: &str) -> bool {
    const JUST: u64 = 12 * 10_000_000;
    let since = |pid| {
        with_process(pid, |p| {
            let [mut born, mut rest, mut a, mut b] = [FILETIME::default(); 4];
            unsafe { GetProcessTimes(p, &mut born, &mut rest, &mut a, &mut b) }.ok()?;
            let ticks =
                |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
            Some(ticks(unsafe { GetSystemTimeAsFileTime() }).saturating_sub(ticks(born)))
        })
    };
    let file = program.rsplit('\\').next().unwrap_or(program);
    processes(file)
        .into_iter()
        .filter_map(since)
        .any(|t| t < JUST)
}

/// Follows an app on its way to the front.
pub struct Tracker {
    wanted: Wanted,
}

impl Tracker {
    pub fn new(path: &Path) -> Self {
        Self {
            wanted: Wanted::new(path),
        }
    }

    /// Its process, if it is in front.
    pub fn front(&self) -> Option<i32> {
        let front = unsafe { GetForegroundWindow() };
        if front.is_invalid() {
            return None;
        }
        let pid = pid_of(front);
        let own = pid == std::process::id() as i32;
        (!own && (self.wanted.is(pid) || self.is_new(front))).then_some(pid)
    }

    /// It appeared after the app was told to open.
    fn is_new(&self, window: HWND) -> bool {
        const LATE: Duration = Duration::from_secs(90);
        let before = before();
        let known = before.as_ref().filter(|(t, _)| t.elapsed() < LATE);
        known.is_some_and(|(_, all)| !all.contains(&(window.0 as isize)))
            && unsafe { GetWindowTextLengthW(window) } > 0
            && bounds(window).is_some_and(|b| b.w > 120.0 && b.h > 80.0)
    }

    /// Slower than `front`, so it is not asked at every turn.
    pub fn whereabouts(&self) -> Whereabouts {
        if let Some(w) = windows_of(|p| self.wanted.is(p)).first() {
            return Whereabouts::Behind(pid_of(*w));
        }
        let program = self.wanted.program.as_deref();
        let stem = program.and_then(|p| Path::new(p).file_stem());
        match stem.is_some_and(|s| has_process(&s.to_string_lossy())) {
            true => Whereabouts::Starting,
            false => Whereabouts::Away,
        }
    }
}

/// The real icon of an installed app, as a data URL. `browser` means the user's default browser.
pub fn icon(id: &str) -> Option<String> {
    let id = id.to_lowercase();
    let found = match id.as_str() {
        "browser" => handler("https").map(|p| p.to_string_lossy().into_owned()),
        _ => menu().iter().find_map(|e| {
            let by_program = e.program.as_deref().map(app_id);
            let own = by_program.as_deref() == Some(id.as_str())
                || app_id(&e.name) == id
                || e.id.to_lowercase() == id;
            own.then(|| format!("{MENU}{}", e.id))
        }),
    }?;
    shell(move || {
        let path = wide(&found);
        let size = SIZE { cx: 96, cy: 96 };
        let bitmap = unsafe {
            let item: IShellItemImageFactory =
                SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None).ok()?;
            item.GetImage(size, SIIGBF_ICONONLY).ok()?
        };
        picture::png(bitmap)
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_leads_back_to_its_entry() {
        let e = Entry {
            name: "Calculator".into(),
            id: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(),
            program: None,
        };
        let path = address(&e);
        // The last part is a second way to call it.
        assert_eq!(path.file_stem().unwrap().to_string_lossy(), "Calculator");
        let rest = path.to_string_lossy();
        let rest = rest.strip_prefix(MENU).unwrap();
        assert_eq!(rest.rsplit_once('\\').unwrap().0, e.id);
    }

    #[test]
    fn the_start_menu_is_readable() {
        let all = menu();
        assert!(all.len() > 5, "{all:?}");
        let ids: Vec<&str> = all.iter().map(|e| e.id.as_str()).collect();
        println!("{ids:?}");
        let names: Vec<String> = installed().into_iter().map(|a| a.name).collect();
        println!("{names:?}");
        for name in ["Pengaturan", "Settings", "File Explorer"] {
            assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
        }
    }

    #[test]
    fn an_app_has_its_own_icon() {
        // Notepad and File Explorer are on every Windows.
        for id in ["com.apple.textedit", "browser"] {
            let icon = icon(id).unwrap_or_default();
            assert!(
                icon.starts_with("data:image/png;base64,"),
                "{id}: {icon:.40}"
            );
            use base64::Engine;
            let raw = icon.trim_start_matches("data:image/png;base64,");
            let raw = base64::engine::general_purpose::STANDARD
                .decode(raw)
                .unwrap();
            let picture = tauri::image::Image::from_bytes(&raw).unwrap();
            assert!(picture.width() >= 96, "{id}: {} wide", picture.width());
            // Something is drawn on it, and something is not.
            let clear = picture.rgba().chunks(4).filter(|p| p[3] < 128).count();
            let all = picture.rgba().len() / 4;
            assert!(
                (all / 50..all * 49 / 50).contains(&clear),
                "{id}: {clear} of {all}"
            );
            let _ = std::fs::write(std::env::temp_dir().join(format!("joki-{id}.png")), raw);
        }
        assert!(icon("no.such.app").is_none());
    }

    #[test]
    fn this_program_is_within_reach_and_has_not_failed() {
        let own = std::process::id() as i32;
        assert!(is_alive(own) && !is_out_of_reach(own));
        assert!(id_of(own).starts_with("joki"));
        keep_watch(own);
        assert!(!crashed(own));
    }

    #[test]
    fn only_a_failure_counts_as_a_crash() {
        use std::os::windows::process::CommandExt;
        let run = |code: &str| {
            let line = format!("/c ping -n 2 127.0.0.1 >nul & {code}");
            let mut child = super::super::quiet("cmd").raw_arg(line).spawn().unwrap();
            keep_watch(child.id() as i32);
            let _ = child.wait();
            crashed(child.id() as i32)
        };
        assert!(!run("exit 0") && !run("exit 1"));
        // What Windows gives a program that touched memory that is not its own.
        assert!(run("exit -1073741819"));
    }

    /// Opens windows on this desktop: `cargo test -- --ignored named`.
    #[test]
    #[ignore]
    fn a_file_opens_with_the_app_that_was_named() {
        let path = std::env::temp_dir().join(format!("joki-buka-{}.txt", std::process::id()));
        std::fs::write(&path, "dibuka").unwrap();
        for app in ["Notepad", "notepad"] {
            open(&path, Some(app)).unwrap();
        }
        // No app knows this kind of file, but a text editor opens it anyway.
        let odd = path.with_extension("joki-aneh");
        std::fs::write(&odd, "dibuka juga").unwrap();
        println!("odd: {:?}", open(&odd, Some("Notepad")));
        let begun = Instant::now();
        let there = || {
            let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
            let window = stack()
                .into_iter()
                .find(|w| screen::title(*w).contains(&stem));
            window.map(|w| name_of(pid_of(w)))
        };
        while there().is_none() && begun.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("{:?} after {:.0?}", there(), begun.elapsed());
        assert_eq!(there().as_deref(), Some("Notepad"));
        let app = installed()
            .into_iter()
            .find(|a| a.name == "Notepad")
            .unwrap();
        let front = Tracker::new(&app.path).front();
        assert!(front.is_some(), "it is not in front: {:?}", frontmost());
    }
}
