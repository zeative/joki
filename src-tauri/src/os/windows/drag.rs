//! Hands files to an app exactly as if they were dragged from File Explorer: a small window appears
//! under the mouse, and starts the drag as soon as it is pressed.

use super::wide;
use crate::os::{Carried, Point};
use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, HBRUSH, WHITE_BRUSH};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    OleInitialize, OleUninitialize, DROPEFFECT_COPY, DROPEFFECT_LINK,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
    PostMessageW, PostQuitMessage, RegisterClassW, SetLayeredWindowAttributes, SetTimer,
    SetWindowPos, ShowWindow, HWND_TOPMOST, LWA_ALPHA, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, WM_CLOSE, WM_DESTROY, WM_LBUTTONDOWN, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const SIDE: i32 = 48;

/// The window that is waiting to be pressed, as a number so that any thread may close it.
static CARRIER: Mutex<Option<isize>> = Mutex::new(None);

thread_local! {
    /// Belongs to the window of this thread.
    static LOAD: RefCell<Option<(IDataObject, Sender<Carried>)>> = const { RefCell::new(None) };
}

/// The files in the form that File Explorer hands out.
fn bundle(paths: &[String]) -> windows::core::Result<IDataObject> {
    let mut all: Vec<*const ITEMIDLIST> = vec![];
    let made = (|| unsafe {
        for p in paths {
            let mut one = std::ptr::null_mut();
            let path = wide(&p.replace('/', "\\"));
            SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut one, 0, None)?;
            all.push(one);
        }
        SHCreateShellItemArrayFromIDLists(&all)?.BindToHandler(None, &BHID_DataObject)
    })();
    all.iter().for_each(|p| unsafe { ILFree(Some(*p)) });
    made
}

unsafe extern "system" fn answer(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let Some((files, tell)) = LOAD.with(|l| l.borrow_mut().take()) else {
                return LRESULT(0);
            };
            let _ = tell.send(Carried::Lifted);
            let _ = ShowWindow(w, SW_HIDE);
            // Only copied or linked. The original file is never moved.
            let may = DROPEFFECT_COPY | DROPEFFECT_LINK;
            let done = SHDoDragDrop(Some(w), &files, None, may);
            let _ = tell.send(Carried::Dropped(done.map_or(0, |d| d.0 as usize)));
            LRESULT(0)
        }
        WM_TIMER | WM_CLOSE => {
            let _ = DestroyWindow(w);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(w, msg, wp, lp),
    }
}

/// `tell` hears when the window is ready, when the drag has started, and what the app did with the
/// files.
pub fn carry(paths: Vec<String>, at: Point, tell: Sender<Carried>) {
    // The drag of Windows blocks the thread it runs on.
    std::thread::spawn(move || unsafe {
        if OleInitialize(None).is_err() {
            return;
        }
        if let Err(e) = wait_for_the_mouse(&paths, at, tell) {
            crate::log::write(&format!("carrying files: {}", e.message()));
        }
        LOAD.with(|l| l.borrow_mut().take());
        OleUninitialize();
    });
}

unsafe fn wait_for_the_mouse(
    paths: &[String],
    at: Point,
    tell: Sender<Carried>,
) -> windows::core::Result<()> {
    const KIND: PCWSTR = w!("JokiCarrier");
    /// Longer than anyone needs to pick them up.
    const MOST: u32 = 60_000;
    let files = bundle(paths)?;
    let here = GetModuleHandleW(None)?.into();
    let kind = WNDCLASSW {
        lpfnWndProc: Some(answer),
        hInstance: here,
        lpszClassName: KIND,
        hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
        ..Default::default()
    };
    // The second time it is already known, and that is fine.
    RegisterClassW(&kind);
    let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
    let (x, y) = (at.x as i32 - SIDE / 2, at.y as i32 - SIDE / 2);
    let w = CreateWindowExW(
        style,
        KIND,
        None,
        WS_POPUP,
        x,
        y,
        SIDE,
        SIDE,
        None,
        None,
        Some(here),
        None,
    )?;
    // Slightly tinted: a fully transparent window does not receive clicks.
    SetLayeredWindowAttributes(w, COLORREF(0), 40, LWA_ALPHA)?;
    LOAD.with(|l| *l.borrow_mut() = Some((files, tell.clone())));
    let shown = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
    SetWindowPos(w, Some(HWND_TOPMOST), 0, 0, 0, 0, shown)?;
    *CARRIER.lock().unwrap_or_else(|e| e.into_inner()) = Some(w.0 as isize);
    SetTimer(Some(w), 1, MOST, None);
    let _ = tell.send(Carried::Ready);
    drop(tell);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        DispatchMessageW(&msg);
    }
    let _ = KillTimer(Some(w), 1);
    Ok(())
}

/// The files are let go, so the window can disappear.
pub fn put_down() {
    let carrier = CARRIER.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(w) = carrier {
        let _ = unsafe { PostMessageW(Some(HWND(w as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}
