//! The menus that Win32 draws. Their items can be read and chosen from outside, without opening
//! anything on the screen.

use super::narrow;
use super::screen::rect;
use crate::os::Rect;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMenu, GetMenuInfo, GetMenuItemCount, GetMenuItemID, GetMenuItemRect, GetMenuState,
    GetMenuStringW, GetSubMenu, PostMessageW, SendMessageTimeoutW, HMENU, MENUINFO, MF_BYPOSITION,
    MF_DISABLED, MF_GRAYED, MIM_STYLE, MNS_NOTIFYBYPOS, SMTO_ABORTIFHUNG, WM_COMMAND,
    WM_INITMENUPOPUP, WM_MENUCOMMAND,
};

/// One entry of a menu, or the bar itself. Handles are kept as numbers, so any thread may use them.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    window: isize,
    /// The menu that this entry is in.
    menu: isize,
    /// `None`: this is the bar.
    at: Option<u32>,
    /// This entry is on the bar.
    top: bool,
}

/// The menu bar of that window.
pub fn bar(window: HWND) -> Option<Item> {
    let menu = unsafe { GetMenu(window) };
    let bar = Item {
        window: window.0 as isize,
        menu: menu.0 as isize,
        at: None,
        top: false,
    };
    let filled = !menu.is_invalid() && unsafe { GetMenuItemCount(Some(menu)) } > 0;
    filled.then_some(bar)
}

/// "&Save As...\tCtrl+S" without the marks for the keyboard.
fn plain(text: &str) -> String {
    let name = text.split('\t').next().unwrap_or_default();
    let name = name.replace("&&", "\u{1}").replace('&', "");
    name.replace('\u{1}', "&").trim().into()
}

impl Item {
    fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }
    fn menu(&self) -> HMENU {
        HMENU(self.menu as *mut _)
    }
    /// The menu that opens from here.
    fn below(&self) -> Option<HMENU> {
        match self.at {
            None => Some(self.menu()),
            Some(at) => {
                let menu = unsafe { GetSubMenu(self.menu(), at as i32) };
                (!menu.is_invalid()).then_some(menu)
            }
        }
    }

    pub fn role(&self) -> &'static str {
        match self.at {
            None => "AXMenuBar",
            Some(_) if self.top => "AXMenuBarItem",
            Some(_) => "AXMenuItem",
        }
    }

    pub fn title(&self) -> String {
        let Some(at) = self.at else {
            return String::new();
        };
        let mut text = [0u16; 256];
        unsafe { GetMenuStringW(self.menu(), at, Some(&mut text), MF_BYPOSITION) };
        plain(&narrow(&text))
    }

    pub fn items(&self) -> Vec<Item> {
        let Some(menu) = self.below() else {
            return vec![];
        };
        if self.at.is_some() {
            // The app fills it in, and decides what is greyed out, just before it would open.
            let (which, at) = (WPARAM(menu.0 as usize), self.at.unwrap_or(0));
            let place = LPARAM(at as isize);
            unsafe {
                SendMessageTimeoutW(
                    self.window(),
                    WM_INITMENUPOPUP,
                    which,
                    place,
                    SMTO_ABORTIFHUNG,
                    300,
                    None,
                )
            };
        }
        let count = unsafe { GetMenuItemCount(Some(menu)) }.max(0) as u32;
        let one = |at| Item {
            window: self.window,
            menu: menu.0 as isize,
            at: Some(at),
            top: self.at.is_none(),
        };
        (0..count)
            .map(one)
            .filter(|i| !i.title().is_empty())
            .collect()
    }

    pub fn is_enabled(&self) -> bool {
        let Some(at) = self.at else { return true };
        let state = unsafe { GetMenuState(self.menu(), at, MF_BYPOSITION) };
        state & (MF_GRAYED.0 | MF_DISABLED.0) == 0
    }

    /// Only what is on the bar has a place while no menu is open.
    pub fn frame(&self) -> Option<Rect> {
        let mut r = RECT::default();
        let at = self.at.filter(|_| self.top)?;
        unsafe { GetMenuItemRect(Some(self.window()), self.menu(), at, &mut r) }.ok()?;
        Some(rect(r))
    }

    /// Tells the app that this was chosen, as Windows does after a click on it.
    pub fn press(&self) -> Result<(), String> {
        let at = self.at.ok_or("a menu bar cannot be pressed")?;
        if !unsafe { GetSubMenu(self.menu(), at as i32) }.is_invalid() {
            return Err("this opens a menu, so it has to be clicked".into());
        }
        let mut about = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_STYLE,
            ..Default::default()
        };
        let known = unsafe { GetMenuInfo(self.menu(), &mut about) }.is_ok();
        let by_place = known && about.dwStyle.0 & MNS_NOTIFYBYPOS.0 != 0;
        let sent = unsafe {
            match by_place {
                true => {
                    let (at, menu) = (WPARAM(at as usize), LPARAM(self.menu));
                    PostMessageW(Some(self.window()), WM_MENUCOMMAND, at, menu)
                }
                false => {
                    let id = GetMenuItemID(self.menu(), at as i32);
                    PostMessageW(
                        Some(self.window()),
                        WM_COMMAND,
                        WPARAM(id as usize),
                        LPARAM(0),
                    )
                }
            }
        };
        sent.map_err(|e| e.message())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_is_named_as_it_is_read() {
        assert_eq!(plain("&Save As...\tCtrl+Shift+S"), "Save As...");
        assert_eq!(plain("Copy && &Paste"), "Copy & Paste");
    }
}
