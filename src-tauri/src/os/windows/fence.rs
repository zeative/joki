//! The fence around shell commands: an AppContainer, the same wall that Windows puts around apps from
//! the Store and that browsers put around pages. Inside it nothing can be read, written or reached
//! that was not opened for it by name, whatever the code does to hide it.
//!
//! Opened are the user's ordinary folders. That is an entry in the access list of each of them, for an
//! account that only exists inside the fence, so it changes nothing for the user or for other
//! programs. It is made once, the first time a command runs. Closed stay the home folder itself, the
//! hidden folders, AppData, the other places where accounts, keys and programs that start by themselves
//! live, and the internet.
//!
//! Joki starts itself once more to do this. That second Joki builds the fence, runs PowerShell inside
//! it, and holds everything that was started there. When it is stopped, all of that stops with it.

use super::{about, code, narrow, wide};
use std::ffi::{c_void, OsString};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows::core::{w, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, SetHandleInformation, ERROR_ALREADY_EXISTS, HANDLE,
    HANDLE_FLAG_INHERIT, HLOCAL, WIN32_ERROR,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, GetNamedSecurityInfoW, SetEntriesInAclW, SetNamedSecurityInfoW,
    EXPLICIT_ACCESS_W, GRANT_ACCESS, SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_W,
};
use windows::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile,
    DeriveAppContainerSidFromAppContainerName, GetAppContainerFolderPath,
};
use windows::Win32::Security::{
    CreateWellKnownSid, DeleteAce, EqualSid, GetAce, WinCapabilityInternetClientSid,
    WinCapabilityPrivateNetworkClientServerSid, ACCESS_ALLOWED_ACE, ACE_FLAGS, ACL,
    CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, INHERITED_ACE, OBJECT_INHERIT_ACE,
    OBJECT_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES,
};
use windows::Win32::Storage::FileSystem::{
    SetFileAttributesW, DELETE, FILE_ATTRIBUTE_HIDDEN, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicUIRestrictions,
    JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_BASIC_UI_RESTRICTIONS,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
};
use windows::Win32::System::Threading::{
    CreateProcessW, GetExitCodeProcess, InitializeProcThreadAttributeList, ResumeThread,
    UpdateProcThreadAttribute, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_SUSPENDED,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
    STARTF_USESTDHANDLES, STARTUPINFOEXW,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

/// How the second Joki is called: this, one of the three ways, and the file with the code. Anyone could
/// do that, but it can do no more than starting PowerShell directly.
pub const MARK: &str = "--shell";
/// How the uninstaller calls it: takes back every line in the access lists.
const FORGET: &str = "--forget-shell";
pub const FREE: &str = "free";
pub const INSIDE: &str = "inside";
pub const ONLINE: &str = "online";

const NAME: PCWSTR = w!("id.zeative.joki.shell");
/// Read, write, make, rename and delete, but not change who may do that.
const USE: u32 = FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0 | FILE_GENERIC_EXECUTE.0 | DELETE.0;
/// PowerShell runs what lies in these, in Documents, every time the user opens it.
const STARTS: &[&str] = &["WindowsPowerShell", "PowerShell"];
/// What the user has installed only for themselves, below the home folder. The shell may look there, but
/// not change a program that the user starts later.
const TOOLS: &[&str] = &[
    "AppData\\Local\\Programs",
    "AppData\\Local\\Microsoft\\WinGet",
    "AppData\\Roaming\\npm",
    "scoop",
];
const LOOK: u32 = FILE_GENERIC_READ.0 | FILE_GENERIC_EXECUTE.0;
const DOWNWARDS: ACE_FLAGS = ACE_FLAGS(CONTAINER_INHERIT_ACE.0 | OBJECT_INHERIT_ACE.0);

pub fn powershell() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
    PathBuf::from(windows).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe")
}

/// Joki was started to run a command for another Joki. Gives the code to exit with.
pub fn stand_in() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.as_slice() == [FORGET] {
        forget();
        return Some(0);
    }
    let [mark, way, file] = args.as_slice() else {
        return None;
    };
    if mark != MARK {
        return None;
    }
    Some(
        run(&way.to_string_lossy(), Path::new(file)).unwrap_or_else(|e| {
            eprintln!("Joki could not run the command: {e}");
            125
        }),
    )
}

fn run(way: &str, file: &Path) -> Result<i32, String> {
    let code = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(file);
    let folder = std::env::current_dir().map_err(|e| e.to_string())?;
    let fence = match way {
        FREE => None,
        way => Some(Fence::around(&folder, way == ONLINE)?),
    };
    if let Some(f) = &fence {
        // What programs keep for themselves goes to the place that belongs to the fence.
        for name in ["TEMP", "TMP"] {
            std::env::set_var(name, f.own.join("Temp"));
        }
        for name in ["APPDATA", "LOCALAPPDATA"] {
            std::env::set_var(name, &f.own);
        }
    }
    // A newer PowerShell leaves the place of its own commands behind, which this one cannot use.
    let shared = std::env::var("ProgramFiles").unwrap_or_default();
    let system = powershell().with_file_name("Modules");
    let modules = format!("{};{shared}\\WindowsPowerShell\\Modules", system.display());
    std::env::set_var("PSModulePath", modules);
    let place = std::env::temp_dir();
    std::fs::create_dir_all(&place).map_err(|e| e.to_string())?;
    let script = place.join(format!("joki-{}.ps1", std::process::id()));
    let first = if fence.is_some() {
        include_str!("fence.ps1")
    } else {
        ""
    };
    // Whether the last command worked is only known right after it.
    let code = format!("{first}\n{code}\n$global:JokiWorked = $?\n");
    std::fs::write(&script, code).map_err(|e| e.to_string())?;
    let done = start(&script, fence.as_ref());
    let _ = std::fs::remove_file(&script);
    done
}

/// Text comes out as UTF-8 and in wide lines, files are written as UTF-8, and no progress bars.
const FIRST: &str = "$ProgressPreference = 'SilentlyContinue'; \
    [Console]::OutputEncoding = $OutputEncoding = [Text.UTF8Encoding]::new($false); \
    $PSDefaultParameterValues['*:Encoding'] = 'utf8'; \
    try { $Host.UI.RawUI.BufferSize = [Management.Automation.Host.Size]::new(220, 3000) } catch { }";

/// Runs the script to its end.
fn start(script: &Path, fence: Option<&Fence>) -> Result<i32, String> {
    let at = |step: &'static str| move |e: windows::core::Error| format!("{step}: {}", e.message());
    // Not as a script file: a company may have forbidden those.
    let script = code::quote(&script.to_string_lossy());
    let line = format!(
        "powershell.exe -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -OutputFormat Text \
         -Command \"{FIRST}; & ([ScriptBlock]::Create([IO.File]::ReadAllText({script}))); \
         if (-not $global:JokiWorked) {{ exit 1 }}\""
    );
    let (program, mut line) = (wide(&powershell().to_string_lossy()), wide(&line));
    let mut about = STARTUPINFOEXW::default();
    about.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    about.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    let pass = |which| unsafe {
        let h = GetStdHandle(which).unwrap_or_default();
        let _ = SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT);
        h
    };
    about.StartupInfo.hStdInput = pass(STD_INPUT_HANDLE);
    about.StartupInfo.hStdOutput = pass(STD_OUTPUT_HANDLE);
    about.StartupInfo.hStdError = pass(STD_ERROR_HANDLE);

    // Only these three go along, and nothing else that Joki has open.
    let given = [
        about.StartupInfo.hStdInput,
        about.StartupInfo.hStdOutput,
        about.StartupInfo.hStdError,
    ];
    let mut handles: Vec<HANDLE> = vec![];
    for h in given {
        if !h.is_invalid() && !handles.contains(&h) {
            handles.push(h);
        }
    }
    let mut open: Vec<SID_AND_ATTRIBUTES> = vec![];
    let mut inside = SECURITY_CAPABILITIES::default();
    let mut room = vec![0u64; 64];
    let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
    let mut size = size_of_val(room.as_slice());
    let add = |what: u32, from: *const c_void, size: usize| unsafe {
        UpdateProcThreadAttribute(list, 0, what as usize, Some(from), size, None, None)
    };
    unsafe { InitializeProcThreadAttributeList(Some(list), 2, None, &mut size) }
        .map_err(at("preparing"))?;
    if !handles.is_empty() {
        let size = size_of_val(handles.as_slice());
        add(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            handles.as_ptr().cast(),
            size,
        )
        .map_err(at("passing on the pipes"))?;
    }
    if let Some(f) = fence {
        const ENABLED: u32 = 4;
        open.extend(f.open.iter().map(|sid| SID_AND_ATTRIBUTES {
            Sid: PSID(sid.as_ptr().cast_mut().cast()),
            Attributes: ENABLED,
        }));
        inside.AppContainerSid = f.who;
        if !open.is_empty() {
            // Windows on ARM refuses an address with nothing behind it.
            inside.Capabilities = open.as_mut_ptr();
            inside.CapabilityCount = open.len() as u32;
        }
        let size = size_of::<SECURITY_CAPABILITIES>();
        let from = (&raw const inside).cast();
        add(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, from, size).map_err(at("the fence"))?;
    }
    about.lpAttributeList = list;
    let all = Everything::new().map_err(at("the group"))?;
    if fence.is_some() {
        all.keep_off_the_screen().map_err(at("the limits"))?;
    }
    let mut made = PROCESS_INFORMATION::default();
    let mut code = 0;
    unsafe {
        CreateProcessW(
            PCWSTR(program.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW | CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT,
            None,
            PCWSTR::null(),
            &about.StartupInfo,
            &mut made,
        )
        .map_err(at("PowerShell"))?;
        let held = AssignProcessToJobObject(all.0, made.hProcess);
        ResumeThread(made.hThread);
        WaitForSingleObject(made.hProcess, INFINITE);
        GetExitCodeProcess(made.hProcess, &mut code).map_err(at("its end"))?;
        let _ = CloseHandle(made.hThread);
        let _ = CloseHandle(made.hProcess);
        held.map_err(at("joining the group"))?;
    }
    if fence.is_none() {
        // An app that the code opened for the user stays open.
        all.let_go();
    }
    Ok(code as i32)
}

/// Everything that a command started. It ends together with this process.
struct Everything(HANDLE);

impl Everything {
    fn new() -> windows::core::Result<Self> {
        let this = Self(unsafe { CreateJobObjectW(None, None) }?);
        this.limit(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)?;
        Ok(this)
    }

    fn limit(&self, what: JOB_OBJECT_LIMIT) -> windows::core::Result<()> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = what;
        let size = size_of_val(&limits) as u32;
        let kind = JobObjectExtendedLimitInformation;
        unsafe { SetInformationJobObject(self.0, kind, (&raw const limits).cast(), size) }
    }

    /// No touching of other apps' windows, no other desktop, and no settings of the display or the system.
    fn keep_off_the_screen(&self) -> windows::core::Result<()> {
        let limits = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
        };
        let size = size_of_val(&limits) as u32;
        let kind = JobObjectBasicUIRestrictions;
        unsafe { SetInformationJobObject(self.0, kind, (&raw const limits).cast(), size) }
    }

    fn let_go(&self) {
        let _ = self.limit(JOB_OBJECT_LIMIT(0));
    }
}

/// Not opened for the fence, wherever it lies.
fn is_hidden(path: &Path) -> bool {
    let dot = path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'));
    let hidden = std::fs::symlink_metadata(path)
        .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0 != 0);
    dot || hidden
}

/// A folder of the user's own to work in, and not one that decides how the computer runs.
pub fn is_ordinary(folder: &Path) -> Result<(), String> {
    let shared = [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
    ];
    let mut shut: Vec<PathBuf> = shared
        .iter()
        .filter_map(std::env::var_os)
        .map(Into::into)
        .collect();
    shut.push(about::home().join("AppData"));
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    let inside = shut.iter().any(|s| low(folder).starts_with(&low(s)));
    let below_home = folder.ancestors().take_while(|p| *p != about::home());
    let hidden = below_home.filter(|p| p.parent().is_some()).any(is_hidden);
    match inside || hidden || holds_home(folder) || folder.parent().is_none() {
        true => Err("pick an ordinary folder of the user, for example ~/Documents/project".into()),
        false => Ok(()),
    }
}

struct Fence {
    /// The account that only exists in there.
    who: PSID,
    /// What it may reach besides files.
    open: Vec<Vec<u8>>,
    /// A folder that belongs to it.
    own: PathBuf,
}

/// Everything becomes as it was before the first command.
fn forget() {
    let Ok(who) = (unsafe { DeriveAppContainerSidFromAppContainerName(NAME) }) else {
        return;
    };
    let fence = Fence {
        who,
        open: vec![],
        own: PathBuf::new(),
    };
    let home = about::home();
    let mut all = ordinary();
    all.extend(TOOLS.iter().map(|t| home.join(t)));
    all.push(home);
    for folder in all {
        // What was looked after one by one has a line of its own.
        let inside = std::fs::read_dir(&folder).into_iter().flatten().flatten();
        fence.leave(&folder);
        inside.for_each(|e| fence.leave(&e.path()));
    }
    let _ = unsafe { DeleteAppContainerProfile(NAME) };
}

/// The user's own folders that are not hidden, also those that lie somewhere else, for example in
/// OneDrive or on another disk.
fn ordinary() -> Vec<PathBuf> {
    let home = about::home();
    let own = std::fs::read_dir(&home).into_iter().flatten().flatten();
    let own = own.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    // Some people show AppData in File Explorer, and then it is not hidden.
    let shut = |p: &Path| ["AppData", "scoop"].iter().any(|s| *p == home.join(s));
    let own = own.map(|e| e.path()).filter(|p| !is_hidden(p) && !shut(p));
    let known = known_folders().into_iter();
    let known = known.filter(|p| p.is_dir() && !holds_home(p));
    own.chain(known).collect()
}

/// The home folder lies in it, or is it. Whoever opens that opens everything.
fn holds_home(folder: &Path) -> bool {
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    low(&about::home()).starts_with(low(folder))
}

impl Fence {
    fn around(folder: &Path, online: bool) -> Result<Self, String> {
        let make = || unsafe {
            let title = w!("Joki shell");
            let new = CreateAppContainerProfile(NAME, title, title, None);
            match new {
                Err(e) if e.code() == HRESULT::from_win32(ERROR_ALREADY_EXISTS.0) => {
                    DeriveAppContainerSidFromAppContainerName(NAME)
                }
                new => new,
            }
        };
        let who = make().map_err(|e| format!("the account: {}", e.message()))?;
        let own = own_folder(who).map_err(|e| format!("its folder: {}", e.message()))?;
        let mut open = vec![];
        if online {
            for kind in [
                WinCapabilityInternetClientSid,
                WinCapabilityPrivateNetworkClientServerSid,
            ] {
                let mut sid = vec![0u8; 68];
                let (mut size, to) = (sid.len() as u32, PSID(sid.as_mut_ptr().cast()));
                unsafe { CreateWellKnownSid(kind, None, Some(to), &mut size) }
                    .map_err(|e| e.message())?;
                open.push(sid);
            }
        }
        let this = Self { who, open, own };
        this.open_folders(folder)?;
        Ok(this)
    }

    fn open_folders(&self, folder: &Path) -> Result<(), String> {
        let home = about::home();
        // Only the names in it, so that a path through it can be followed. Nothing can be made there:
        // it would also be possible to make hidden things that programs obey.
        if !self.has(&home) {
            self.enter(&home, LOOK, ACE_FLAGS(0));
        }
        let ordinary = ordinary();
        for f in &ordinary {
            self.open_folder(f, USE);
        }
        self.open_folder(folder, USE)
            .then_some(())
            .ok_or("Windows does not let this folder be opened for the shell")?;
        for tools in TOOLS.iter().map(|t| home.join(t)) {
            if tools.is_dir() {
                self.open_folder(&tools, LOOK);
            }
        }
        for documents in ordinary.iter().filter(|p| p.ends_with("Documents")) {
            for own in STARTS {
                self.shut(&documents.join(own))?;
            }
        }
        Ok(())
    }

    /// `true` if it is open. What was moved into it later keeps the rights from where it was, so that is
    /// looked at every time.
    fn open_folder(&self, folder: &Path, rights: u32) -> bool {
        const MOST: usize = 2000;
        let open = |p: &Path| self.has(p) || self.enter(p, rights, DOWNWARDS);
        if !open(folder) {
            return false;
        }
        let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
        for e in all.take(MOST) {
            let path = e.path();
            let starts = STARTS.iter().any(|s| path.ends_with(s));
            if !starts && !is_hidden(&path) && !e.file_type().is_ok_and(|t| t.is_symlink()) {
                open(&path);
            }
        }
        true
    }

    /// Nothing in there can be reached, and it cannot be made from inside the fence either. Windows
    /// ignores a line that forbids something to an account like this one, so there must be none that
    /// allows it: the folder stops taking over what holds for the one around it.
    fn shut(&self, folder: &Path) -> Result<(), String> {
        if !folder.is_dir() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
            let name = wide(&folder.to_string_lossy());
            let _ = unsafe { SetFileAttributesW(PCWSTR(name.as_ptr()), FILE_ATTRIBUTE_HIDDEN) };
        }
        if !self.has(folder) {
            return Ok(());
        }
        let list = List::of(folder).ok_or("it has no access list")?;
        unsafe {
            for i in (0..list.count()).rev() {
                let Some(line) = list.line(i) else { continue };
                if self.is_ours(line) {
                    let _ = DeleteAce(list.acl, i);
                } else {
                    // What it took over so far is its own from now on.
                    (*line).Header.AceFlags &= !(INHERITED_ACE.0 as u8);
                }
            }
        }
        let own = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
        match list.write(folder, own, list.acl) && !self.has(folder) {
            true => Ok(()),
            false => Err(format!("{} could not be closed off", folder.display())),
        }
    }

    /// Takes the fence out of that list again.
    fn leave(&self, path: &Path) {
        let Some(list) = List::of(path) else { return };
        let mut any = false;
        for i in (0..list.count()).rev() {
            // What came from the folder around it goes together with that.
            let own = |l: *mut ACCESS_ALLOWED_ACE| {
                let flags = unsafe { (*l).Header.AceFlags };
                self.is_ours(l) && flags & INHERITED_ACE.0 as u8 == 0
            };
            if list.line(i).is_some_and(own) {
                any |= unsafe { DeleteAce(list.acl, i) }.is_ok();
            }
        }
        if any {
            list.write(path, DACL_SECURITY_INFORMATION, list.acl);
        }
    }

    fn is_ours(&self, line: *mut ACCESS_ALLOWED_ACE) -> bool {
        const ALLOWED: u8 = 0;
        unsafe {
            let sid = PSID((&raw mut (*line).SidStart).cast());
            (*line).Header.AceType == ALLOWED && EqualSid(sid, self.who).is_ok()
        }
    }

    /// That place is open, by itself or because of the folder around it.
    fn has(&self, path: &Path) -> bool {
        let list = List::of(path);
        list.is_some_and(|l| {
            (0..l.count())
                .filter_map(|i| l.line(i))
                .any(|l| self.is_ours(l))
        })
    }

    /// Adds the fence to that list, and to everything below it as far as `inherit` says.
    fn enter(&self, path: &Path, rights: u32, inherit: ACE_FLAGS) -> bool {
        let Some(list) = List::of(path) else {
            return false;
        };
        let line = EXPLICIT_ACCESS_W {
            grfAccessPermissions: rights,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: inherit,
            Trustee: TRUSTEE_W {
                TrusteeForm: TRUSTEE_IS_SID,
                ptstrName: PWSTR(self.who.0.cast()),
                ..Default::default()
            },
        };
        let mut new = std::ptr::null_mut();
        let added = unsafe { SetEntriesInAclW(Some(&[line]), Some(list.acl), &mut new) };
        let done = added == WIN32_ERROR(0) && list.write(path, DACL_SECURITY_INFORMATION, new);
        unsafe { LocalFree(Some(HLOCAL(new.cast()))) };
        done
    }
}

/// Who may do what with one file or folder.
struct List {
    all: PSECURITY_DESCRIPTOR,
    acl: *mut ACL,
}

impl List {
    fn of(path: &Path) -> Option<Self> {
        let name = wide(&path.to_string_lossy());
        let (mut all, mut acl) = (PSECURITY_DESCRIPTOR::default(), std::ptr::null_mut());
        let read = unsafe {
            GetNamedSecurityInfoW(
                PCWSTR(name.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut acl),
                None,
                &mut all,
            )
        };
        (read == WIN32_ERROR(0) && !acl.is_null()).then_some(Self { all, acl })
    }

    fn count(&self) -> u32 {
        unsafe { self.acl.as_ref() }.map_or(0, |a| a.AceCount.into())
    }

    /// Every kind of line starts the same way.
    fn line(&self, i: u32) -> Option<*mut ACCESS_ALLOWED_ACE> {
        let mut line = std::ptr::null_mut();
        unsafe { GetAce(self.acl, i, &mut line) }.ok()?;
        Some(line.cast())
    }

    fn write(&self, path: &Path, what: OBJECT_SECURITY_INFORMATION, acl: *const ACL) -> bool {
        let name = wide(&path.to_string_lossy());
        let name = PCWSTR(name.as_ptr());
        let set = unsafe {
            SetNamedSecurityInfoW(name, SE_FILE_OBJECT, what, None, None, Some(acl), None)
        };
        set == WIN32_ERROR(0)
    }
}

impl Drop for List {
    fn drop(&mut self) {
        unsafe { LocalFree(Some(HLOCAL(self.all.0))) };
    }
}

fn known_folders() -> Vec<PathBuf> {
    let all = [
        FOLDERID_Documents,
        FOLDERID_Desktop,
        FOLDERID_Downloads,
        FOLDERID_Music,
        FOLDERID_Pictures,
        FOLDERID_Videos,
    ];
    let place = |id| unsafe {
        let raw = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        path.map(PathBuf::from)
    };
    all.into_iter().filter_map(place).collect()
}

fn own_folder(who: PSID) -> windows::core::Result<PathBuf> {
    unsafe {
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(who, &mut text)?;
        let place = GetAppContainerFolderPath(PCWSTR(text.0));
        LocalFree(Some(HLOCAL(text.0.cast())));
        let place = place?;
        let path = narrow(place.as_wide());
        CoTaskMemFree(Some(place.0.cast()));
        Ok(path.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_of_the_user_are_opened() {
        let home = about::home();
        for bad in [
            home.clone(),
            home.join("AppData"),
            home.join("AppData\\Roaming\\x"),
            home.join(".ssh"),
            home.join("proyek\\.git"),
            home.parent().unwrap().into(),
            "C:\\".into(),
            "C:\\Windows\\Temp".into(),
            "c:\\program files\\x".into(),
        ] {
            assert!(is_ordinary(&bad).is_err(), "{}", bad.display());
        }
        for good in [
            home.join("Documents\\Joki"),
            home.join("proyek"),
            "D:\\foto".into(),
        ] {
            assert!(is_ordinary(&good).is_ok(), "{}", good.display());
        }
        let all = ordinary();
        assert!(all.contains(&home.join("Desktop")), "{all:?}");
        assert!(
            !all.contains(&home) && !all.contains(&home.join("AppData")),
            "{all:?}"
        );
    }
}
