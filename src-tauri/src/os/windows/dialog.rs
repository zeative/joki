//! The Open and Save windows of Windows. Almost every app shows the same one, and its field for the
//! name of the file also takes a full path.

use super::apps::pid_of;
use super::screen::{bounds, class, inner, is_shown, stack};
use super::{narrow, wide};
use crate::desktop::{press, until, Machine, Show};
use joki_core::{Cancel, Effect};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Controls::{EM_REPLACESEL, EM_SETMODIFY, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetDlgCtrlID, GetDlgItem, GetWindow, PostMessageW, SendMessageTimeoutW, GA_PARENT,
    GW_OWNER, SMTO_ABORTIFHUNG, WM_COMMAND, WM_GETTEXT, WM_SETTEXT,
};

const DIALOG: &str = "#32770";
/// The numbers that Windows gives the parts of these windows. They have been the same since 1995,
/// except for the field in the newer Save window.
const CONFIRM: i32 = 1;
const NAME: i32 = 1148;
const NAME_OLD: i32 = 1152;
const NAME_SAVE: i32 = 1001;

/// The Open or Save window that is currently open.
pub struct Panel {
    window: isize,
    name: isize,
    confirm: isize,
    pub save: bool,
}

fn text_of(window: HWND) -> String {
    let mut text = vec![0u16; 4096];
    let (size, to) = (WPARAM(text.len()), LPARAM(text.as_mut_ptr() as isize));
    let brief = SMTO_ABORTIFHUNG;
    unsafe { SendMessageTimeoutW(window, WM_GETTEXT, size, to, brief, 500, None) };
    narrow(&text)
}

/// The window only knows the slashes of Windows.
fn native(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

/// The labels in the languages that Joki's users have Windows in. Only for the oldest kind of window,
/// which looks the same for opening and saving.
fn says_save(button: HWND) -> bool {
    let text = text_of(button).replace('&', "").to_lowercase();
    const SAVE: &[&str] = &[
        "save",
        "simpan",
        "speichern",
        "enregistrer",
        "guardar",
        "salvar",
        "salva",
        "opslaan",
        "zapisz",
        "сохранить",
        "保存",
        "저장",
        "lưu",
        "บันทึก",
        "kaydet",
        "حفظ",
    ];
    SAVE.iter().any(|s| text.starts_with(s))
}

fn panel(window: HWND) -> Option<Panel> {
    if class(window) != DIALOG {
        return None;
    }
    let part = |id| unsafe { GetDlgItem(Some(window), id) }.ok();
    let confirm = part(CONFIRM)?;
    let usual = || {
        let field = part(NAME).or_else(|| part(NAME_OLD))?;
        let field = match class(field).as_str() {
            "Edit" => field,
            _ => *inner(field, "Edit").first()?,
        };
        Some((field, says_save(confirm)))
    };
    let newer = || {
        let is_name = |w: &HWND| {
            let list = unsafe { GetAncestor(*w, GA_PARENT) };
            let id = unsafe { GetDlgCtrlID(*w) };
            id == NAME_SAVE && class(list) == "ComboBox"
        };
        let field = inner(window, "Edit").into_iter().find(is_name)?;
        Some((field, true))
    };
    let (name, save) = usual().or_else(newer)?;
    Some(Panel {
        window: window.0 as isize,
        name: name.0 as isize,
        confirm: confirm.0 as isize,
        save,
    })
}

/// The dialog of that app, if one is open.
pub fn find(pid: i32) -> Option<Panel> {
    let own = stack().into_iter().filter(|w| pid_of(*w) == pid);
    own.take(12).find_map(panel)
}

impl Panel {
    fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }

    /// Replaces the name as typing would. If the text is only set, the window keeps the last name that it
    /// thought of itself.
    fn fill(&self, text: &str) -> Result<(), String> {
        const TYPED: usize = 1;
        let field = HWND(self.name as *mut _);
        let raw = wide(text);
        let tell = |what, w: usize, l: isize| unsafe {
            let brief = SMTO_ABORTIFHUNG;
            SendMessageTimeoutW(field, what, WPARAM(w), LPARAM(l), brief, 1000, None)
        };
        tell(EM_SETSEL, 0, -1);
        tell(EM_REPLACESEL, TYPED, raw.as_ptr() as isize);
        if text_of(field) != text {
            tell(WM_SETTEXT, 0, raw.as_ptr() as isize);
            tell(EM_SETMODIFY, TYPED, 0);
        }
        match text_of(field) {
            now if now == text => Ok(()),
            now => Err(format!("the name field shows {now:?} instead")),
        }
    }

    fn is_closed(&self) -> bool {
        !is_shown(self.window())
    }

    /// What Windows says in the small window that came up in front of this one.
    fn complaint(&self) -> Option<String> {
        let mine = |w: &HWND| {
            let owner = unsafe { GetWindow(*w, GW_OWNER) };
            class(*w) == DIALOG && owner.is_ok_and(|o| o == self.window())
        };
        let box_ = stack().into_iter().find(mine)?;
        let texts = inner(box_, "Static").into_iter().map(text_of);
        let mut texts: Vec<String> = texts.filter(|t| !t.trim().is_empty()).collect();
        if texts.is_empty() {
            // The newer kind draws its own text.
            let root = super::tree::shown(box_)?;
            texts = root.iter().map(|e| e.label()).collect();
        }
        Some(
            texts
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    /// Presses the main button.
    fn go(&self, m: &Machine) -> Result<(), String> {
        let button = HWND(self.confirm as *mut _);
        if !unsafe { IsWindowEnabled(button) }.as_bool() {
            return Err(
                "the confirm button is off, so this app does not take that file here".into(),
            );
        }
        if let Some(p) = bounds(button).map(|b| b.centre()) {
            m.show(Show::Click { x: p.x, y: p.y });
        }
        let from = LPARAM(self.confirm);
        unsafe {
            PostMessageW(
                Some(self.window()),
                WM_COMMAND,
                WPARAM(CONFIRM as usize),
                from,
            )
        }
        .map_err(|e| e.message())
    }

    /// Presses the main button, and makes sure the dialog actually closes.
    fn accept(&self, m: &Machine, cancel: &Cancel) -> Result<(), String> {
        self.go(m)?;
        let over = || (self.is_closed() || self.complaint().is_some()).then_some(());
        if until(2000, cancel, over).is_none() {
            // Some apps put their own handling around it, which only hears the keyboard.
            m.still_front()?;
            press("return")?;
            until(2500, cancel, over);
        }
        match (self.is_closed(), self.complaint()) {
            (true, _) => Ok(()),
            (false, Some(why)) => Err(format!(
                "the window is still open and says: {why:?}. Answer that on the screen"
            )),
            (false, None) => Err(
                "the button was pressed but the window is still open. Maybe it asks something. \
                 Look at it"
                    .into(),
            ),
        }
    }

    /// Chooses these files and confirms.
    pub fn open(&self, m: &Machine, paths: &[PathBuf], cancel: &Cancel) -> Result<Effect, String> {
        let first = &paths[0];
        if paths.len() == 1 {
            self.fill(&native(first))?;
            self.accept(m, cancel)?;
            return Ok(Effect::sure("the Open window took the file and closed"));
        }
        // Several files can only be chosen in the folder that the window shows.
        let folder = first.parent().ok_or("give full paths")?;
        let (near, far): (Vec<_>, Vec<_>) = paths.iter().partition(|p| p.parent() == Some(folder));
        let folder_text = native(folder);
        self.fill(&folder_text)?;
        self.go(m)?;
        let there = || {
            let now = text_of(HWND(self.name as *mut _));
            (now != folder_text || self.is_closed()).then_some(())
        };
        until(3000, cancel, there).ok_or("the window did not go to that folder")?;
        let names = near.iter().filter_map(|p| p.file_name());
        let names: Vec<String> = names
            .map(|n| format!("\"{}\"", n.to_string_lossy()))
            .collect();
        self.fill(&names.join(" "))?;
        self.accept(m, cancel)?;
        Ok(match far.is_empty() {
            true => Effect::sure(format!(
                "the Open window took {} files and closed",
                near.len()
            )),
            false => {
                let far: Vec<String> = far.iter().map(|p| p.display().to_string()).collect();
                Effect::unsure(format!(
                    "only {} of {} went in. Do it again for: {}",
                    near.len(),
                    paths.len(),
                    far.join(", ")
                ))
            }
        })
    }

    /// Saves under this full path and confirms.
    pub fn save(&self, m: &Machine, path: &Path, cancel: &Cancel) -> Result<Effect, String> {
        let folder = path.parent().ok_or("give the full path with a folder")?;
        let stem = path
            .file_stem()
            .ok_or("give the full path with a file name")?;
        if !folder.is_dir() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        self.fill(&native(path))?;
        self.accept(m, cancel)?;
        // Many apps add the ending of their own kind of file.
        let written = || {
            let all = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path());
            let mut all = all.filter(|p| p.is_file());
            all.find(|p| p == path || p.file_stem() == Some(stem))
        };
        Ok(match until(3000, cancel, written) {
            Some(file) => Effect::sure(format!("saved as {}", file.display())),
            None => Effect::unsure(format!(
                "the Save window closed, but there is no {} yet",
                path.display()
            )),
        })
    }
}
