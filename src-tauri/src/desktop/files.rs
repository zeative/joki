//! Hands a file to any app in two ways that are the same for all apps: macOS's own Open and Save
//! dialogs, or dropping the file onto the app, exactly as if dragged from Finder.

use super::*;
use dispatch2::DispatchQueue;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSDragOperation, NSDraggingContext, NSDraggingItem,
    NSDraggingSession, NSDraggingSource, NSEvent, NSPanel, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use std::sync::mpsc::{channel, Sender};

/// The Open or Save dialog that is currently open.
struct Panel {
    root: CFRetained<AXUIElement>,
    save: bool,
}

fn expand(p: &str) -> PathBuf {
    let p = p.trim().trim_matches(['"', '\'']);
    let p = p.strip_prefix("file://").unwrap_or(p);
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    match p.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if p == "~" => home,
        None if !p.starts_with('/') => home.join(p),
        None => p.into(),
    }
}

/// Similar names in the same folder, for slightly misspelled names.
fn missing(p: &Path) -> String {
    let near = p.parent().and_then(|d| std::fs::read_dir(d).ok());
    let names: Vec<String> = near
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
        .filter(|n| !n.starts_with('.'))
        .take(12)
        .collect();
    match names.is_empty() {
        true => format!("there is no file {}", p.display()),
        false => format!(
            "there is no file {}. In that folder: {}",
            p.display(),
            names.join(", ")
        ),
    }
}

/// Finds one element inside `root`, shallowest first.
fn seek(
    root: &AXUIElement,
    most: usize,
    is: impl Fn(&AXUIElement) -> bool,
) -> Option<CFRetained<AXUIElement>> {
    let begun = Instant::now();
    let mut queue: VecDeque<_> = children(root).into();
    let mut seen = 0;
    while let Some(el) = queue.pop_front() {
        seen += 1;
        if seen > most || begun.elapsed() > Duration::from_millis(1500) {
            return None;
        }
        if is(&el) {
            return Some(el);
        }
        queue.extend(children(&el));
    }
    None
}

fn named(id: &'static str) -> impl Fn(&AXUIElement) -> bool {
    move |e| text_attr(e, "AXIdentifier") == id
}

/// Waits until there is an answer.
fn until<T>(ms: u64, cancel: &Cancel, f: impl Fn() -> Option<T>) -> Option<T> {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if Instant::now() > end || cancel.is_cancelled() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

impl Mac {
    fn panel(&self) -> Option<Panel> {
        let ax = app_ax(self.front.get());
        let mut roots = vec![];
        roots.extend(element_attr(&ax, "AXFocusedWindow"));
        roots.extend(element_attr(&ax, "AXMainWindow"));
        if let Some(all) = attr(&ax, "AXWindows") {
            roots.extend(elements_of(&all));
        }
        let mut sheets = vec![];
        for r in &roots {
            let own = children(r).into_iter();
            sheets.extend(own.filter(|c| text_attr(c, "AXRole") == "AXSheet"));
        }
        let kind = |e: &AXUIElement| match text_attr(e, "AXIdentifier").as_str() {
            "open-panel" => Some(false),
            "save-panel" => Some(true),
            _ => None,
        };
        // Apps that do not give their window's name: recognised by the default macOS buttons and
        // fields.
        let looks = |e: &AXUIElement| {
            let dialog = ["AXSheet", "AXWindow"].contains(&text_attr(e, "AXRole").as_str());
            if !dialog || seek(e, 300, named("OKButton")).is_none() {
                return None;
            }
            if seek(e, 300, named("saveAsNameTextField")).is_some() {
                return Some(true);
            }
            let list = |e: &AXUIElement| {
                ["AXBrowser", "AXOutline", "AXTable"].contains(&text_attr(e, "AXRole").as_str())
            };
            seek(e, 300, list).map(|_| false)
        };
        let all = sheets.into_iter().chain(roots);
        let mut all: Vec<_> = all.collect();
        let found = all.iter().position(|e| kind(e).is_some());
        let found = found.or_else(|| all.iter().position(|e| looks(e).is_some()));
        let root = all.swap_remove(found?);
        let save = kind(&root).or_else(|| looks(&root)).unwrap_or(false);
        Some(Panel { root, save })
    }

    pub(super) fn give_files(
        &self,
        paths: &[String],
        at: Option<CGPoint>,
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        let paths: Vec<PathBuf> = paths.iter().map(|p| expand(p)).collect();
        let first = paths.first().ok_or("no file was given")?;
        self.still_front()?;
        // The window often appears only a moment after the button is pressed.
        let wait = if at.is_some() { 0 } else { 900 };
        if let Some(p) = until(wait, cancel, || self.panel()) {
            return match p.save {
                true => self.save_to(&p, first, cancel),
                false => self.open_these(&p, &paths, cancel),
            };
        }
        if let Some(gone) = paths.iter().find(|p| !p.exists()) {
            return Err(missing(gone));
        }
        let at = at
            .or_else(|| self.at(500.0, 500.0))
            .ok_or("no active window")?;
        self.drop_these(&paths, at, cancel)
    }

    /// Jumps to that folder or file through "Go to Folder", which exists in every Open and Save
    /// dialog.
    fn go_to_path(&self, panel: &Panel, path: &Path, cancel: &Cancel) -> Result<(), String> {
        let field = || {
            let ax = app_ax(self.front.get());
            let focus = element_attr(&ax, "AXFocusedUIElement");
            let focus = focus.filter(|f| {
                let id = text_attr(f, "AXIdentifier");
                let own = ["saveAsNameTextField", "search-field"].contains(&id.as_str());
                let role = text_attr(f, "AXRole");
                is_field(&role) && role != "AXSearchField" && !own
            });
            focus.or_else(|| {
                let sheet = seek(&panel.root, 200, named("GoToWindow"))?;
                seek(&sheet, 60, |e| is_field(&text_attr(e, "AXRole")))
            })
        };
        press("cmd+shift+g")?;
        let mut there = until(1500, cancel, field);
        if there.is_none() {
            // Another way that is also always available: the slash opens the same field.
            write_out("/");
            there = until(1500, cancel, field);
        }
        let there = there.ok_or("the Go to Folder field did not open")?;
        let text = path.to_string_lossy().into_owned();
        let reads = || text_attr(&there, "AXValue");
        for round in 0..3 {
            let all = reads().encode_utf16().count() as isize;
            select_range(&there, 0, all);
            write_out(&text);
            if until(700, cancel, || (reads() == text).then_some(())).is_some() {
                break;
            }
            if round == 1 {
                let value = CFString::from_str(&text);
                let name = CFString::from_static_str("AXValue");
                unsafe { there.set_attribute_value(&name, &value) };
            }
        }
        if reads() != text {
            press("escape")?;
            return Err(format!("the path field shows {:?} instead", reads()));
        }
        // The suggestion list is given a moment, because Enter picks the highlighted one.
        pause(250, cancel);
        press("return")?;
        let gone = || (frame(&there).is_none() || field().is_none()).then_some(());
        if until(1500, cancel, gone).is_none() {
            press("return")?;
            until(1500, cancel, gone).ok_or("the Go to Folder field did not accept the path")?;
        }
        pause(250, cancel);
        Ok(())
    }

    fn open_these(
        &self,
        panel: &Panel,
        paths: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        let gone: Vec<_> = paths.iter().filter(|p| !p.exists()).collect();
        if let Some(gone) = gone.first() {
            return Err(missing(gone));
        }
        let first = &paths[0];
        self.go_to_path(panel, first, cancel)?;
        let folder = first.parent();
        let (near, far): (Vec<_>, Vec<_>) = paths[1..].iter().partition(|p| p.parent() == folder);
        let mut lost: Vec<String> = far.iter().map(|p| p.display().to_string()).collect();
        for p in near {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            let stem = p.file_stem().unwrap_or_default().to_string_lossy();
            let row = |e: &AXUIElement| {
                let own = ["AXValue", "AXTitle", "AXDescription", "AXFilename"];
                own.iter().any(|a| {
                    let t = text_attr(e, a);
                    t == name || t == stem
                })
            };
            // The list often shifts once the preview appears, so each selection is verified first.
            let mut chosen = false;
            for _ in 0..3 {
                let Some(row) = seek(&panel.root, 3000, row) else {
                    break;
                };
                still(&row, cancel);
                let at = self.point_at(&row, cancel)?;
                click_with(at, CGEventFlags::MaskCommand);
                let is_in = || picked(&row).filter(|on| *on).map(|_| ());
                chosen = until(500, cancel, is_in).is_some() || picked(&row).is_none();
                if chosen {
                    break;
                }
            }
            if !chosen {
                lost.push(name.into_owned());
            }
        }
        self.accept(panel, cancel)?;
        let n = paths.len() - lost.len();
        Ok(match lost.is_empty() {
            true => Effect::sure(format!("the Open window took {n} files and closed")),
            false => Effect::unsure(format!(
                "only {n} of {} went in. Do it again for: {}",
                paths.len(),
                lost.join(", ")
            )),
        })
    }

    fn save_to(&self, panel: &Panel, path: &Path, cancel: &Cancel) -> Result<Effect, String> {
        let name = path
            .file_name()
            .ok_or("give the full path with a file name")?;
        let name = name.to_string_lossy().into_owned();
        let folder = path.parent().ok_or("give the full path with a folder")?;
        if !folder.is_dir() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        self.go_to_path(panel, folder, cancel)?;
        let field = seek(&panel.root, 400, named("saveAsNameTextField"))
            .or_else(|| {
                seek(&panel.root, 400, |e| {
                    text_attr(e, "AXRole") == "AXTextField"
                })
            })
            .ok_or("the name field was not found")?;
        if let Some(yes) = unsafe { kCFBooleanTrue } {
            unsafe { field.set_attribute_value(&CFString::from_static_str("AXFocused"), yes) };
        }
        pause(80, cancel);
        let all = text_attr(&field, "AXValue").encode_utf16().count() as isize;
        select_range(&field, 0, all);
        write_out(&name);
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let right = || {
            let v = text_attr(&field, "AXValue");
            (v == name || v == stem).then_some(())
        };
        if until(900, cancel, right).is_none() {
            return Err(format!(
                "the name field shows {:?} instead of {name:?}",
                text_attr(&field, "AXValue")
            ));
        }
        self.accept(panel, cancel)?;
        Ok(Effect::sure(format!("saved as {}", path.display())))
    }

    /// Presses the main button, and makes sure the dialog actually closes.
    fn accept(&self, panel: &Panel, cancel: &Cancel) -> Result<(), String> {
        let button = || {
            seek(&panel.root, 400, named("OKButton"))
                .or_else(|| element_attr(&panel.root, "AXDefaultButton"))
        };
        let on = || {
            let b = button()?;
            let on = attr(&b, "AXEnabled")?.downcast::<CFBoolean>().ok()?;
            on.as_bool().then_some(b)
        };
        let Some(b) = until(1200, cancel, on) else {
            return Err(
                "the confirm button is off, so this app does not take that file here".into(),
            );
        };
        let name = label(&b);
        if let Some(p) = frame(&b) {
            self.show(Show::Click {
                x: p.origin.x + p.size.width / 2.0,
                y: p.origin.y + p.size.height / 2.0,
            });
        }
        unsafe { b.perform_action(&CFString::from_static_str("AXPress")) };
        if until(1500, cancel, || self.panel().is_none().then_some(())).is_some() {
            return Ok(());
        }
        // Some apps do not accept a press through Accessibility.
        self.still_front()?;
        press("return")?;
        match until(2500, cancel, || self.panel().is_none().then_some(())) {
            Some(()) => Ok(()),
            None => Err(format!(
                "{name:?} was pressed but the window is still open. Maybe it asks something, for \
                 example to replace an old file. Look at it"
            )),
        }
    }

    fn drop_these(
        &self,
        paths: &[PathBuf],
        to: CGPoint,
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        use CGEventType as T;
        self.yield_mouse(cancel);
        let from = CGPoint {
            x: to.x - 90.0,
            y: to.y - 60.0,
        };
        let area = display_at(to);
        let from = CGPoint {
            x: from.x.max(area.origin.x + 30.0),
            y: from.y.max(area.origin.y + 50.0),
        };
        let (tx, rx) = channel();
        let list: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into()).collect();
        DispatchQueue::main().exec_async(move || carry(list, from, tx));
        match rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Carried::Ready) => {}
            _ => return Err("the files could not be picked up".into()),
        }
        let left = CGMouseButton::Left;
        mouse(T::MouseMoved, from, left, 0);
        pause(40, cancel);
        mouse(T::LeftMouseDown, from, left, 1);
        let began = rx.recv_timeout(Duration::from_millis(1500));
        if !matches!(began, Ok(Carried::Lifted)) {
            mouse(T::LeftMouseUp, from, left, 1);
            put_down();
            return Err("the drag did not start".into());
        }
        // It proceeds in steps, so the app has time to show where the file will land.
        for i in 1..=14 {
            let t = f64::from(i) / 14.0;
            let p = CGPoint {
                x: from.x + (to.x - from.x) * t,
                y: from.y + (to.y - from.y) * t,
            };
            mouse(T::LeftMouseDragged, p, left, 1);
            std::thread::sleep(Duration::from_millis(12));
        }
        for i in 0..12 {
            let p = CGPoint {
                x: to.x + f64::from(i % 3) - 1.0,
                y: to.y,
            };
            mouse(T::LeftMouseDragged, p, left, 1);
            std::thread::sleep(Duration::from_millis(30));
        }
        mouse(T::LeftMouseUp, to, left, 1);
        let end = rx.recv_timeout(Duration::from_secs(5));
        put_down();
        self.show(Show::Click { x: to.x, y: to.y });
        match end {
            Ok(Carried::Dropped(0)) => {
                Err("the app did not take the files at that spot. Drop them \
                 on its media, upload or timeline area, or use its import button"
                    .into())
            }
            Ok(Carried::Dropped(_)) => {
                pause(400, cancel);
                Ok(Effect::sure(format!("the app took {} files", paths.len())))
            }
            _ => Ok(Effect::unsure("the files were dropped, check on screen")),
        }
    }
}

/// That row is currently selected. `None` if the app does not say.
fn picked(el: &AXUIElement) -> Option<bool> {
    let mut up = Some(el.retain());
    let mut known = None;
    for _ in 0..6 {
        let Some(x) = up else { break };
        let own = attr(&x, "AXSelected").and_then(|v| v.downcast::<CFBoolean>().ok());
        if let Some(on) = own {
            if on.as_bool() {
                return Some(true);
            }
            known = Some(false);
        }
        let parent = element_attr(&x, "AXParent");
        let list = parent
            .as_ref()
            .and_then(|p| attr(p, "AXSelectedChildren").or_else(|| attr(p, "AXSelectedRows")));
        if let Some(list) = list {
            if elements_of(&list).iter().any(|c| **c == *x) {
                return Some(true);
            }
            known = Some(false);
        }
        up = parent;
    }
    known
}

fn select_range(el: &AXUIElement, from: isize, len: isize) {
    let mut range = objc2_core_foundation::CFRange {
        location: from,
        length: len,
    };
    let value = unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&mut range).cast()) };
    if let Some(v) = value {
        let name = CFString::from_static_str("AXSelectedTextRange");
        unsafe { el.set_attribute_value(&name, &v) };
    }
}

fn click_with(p: CGPoint, flags: CGEventFlags) {
    use CGEventType as T;
    for kind in [T::MouseMoved, T::LeftMouseDown, T::LeftMouseUp] {
        let e = CGEvent::new_mouse_event(None, kind, p, CGMouseButton::Left);
        CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventClickState, 1);
        CGEvent::set_flags(e.as_deref(), flags);
        post(e);
        std::thread::sleep(Duration::from_millis(8));
    }
}

enum Carried {
    /// The small window is ready to be pressed.
    Ready,
    /// The drag has started.
    Lifted,
    /// Dropped, with the app's answer. Zero means rejected.
    Dropped(usize),
}

struct Load {
    paths: Vec<String>,
    tell: Sender<Carried>,
}

define_class!(
    // A plain NSView subclass, used only on the main thread.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "JokiCarrier"]
    #[ivars = Load]
    struct Carrier;

    unsafe impl NSObjectProtocol for Carrier {}

    impl Carrier {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self, _: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn pressed(&self, event: &NSEvent) {
            let load = self.ivars();
            let spot = self.bounds();
            let items = load.paths.iter().enumerate().map(|(i, p)| {
                let path = NSString::from_str(p);
                let url = NSURL::fileURLWithPath(&path);
                let item = NSDraggingItem::initWithPasteboardWriter(
                    NSDraggingItem::alloc(),
                    ProtocolObject::from_ref(&*url),
                );
                let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
                let shift = (i.min(6) * 3) as f64;
                let place = NSRect::new(
                    NSPoint::new(shift, shift),
                    NSSize::new(spot.size.width, spot.size.height),
                );
                unsafe { item.setDraggingFrame_contents(place, Some(&icon)) };
                item
            });
            let items: Vec<_> = items.collect();
            self.beginDraggingSessionWithItems_event_source(
                &NSArray::from_retained_slice(&items),
                event,
                ProtocolObject::from_ref(self),
            );
            let _ = load.tell.send(Carried::Lifted);
        }
    }

    unsafe impl NSDraggingSource for Carrier {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn allowed(&self, _: &NSDraggingSession, _: NSDraggingContext) -> NSDragOperation {
            // Only copied or linked. The original file is never moved.
            NSDragOperation::Copy | NSDragOperation::Link | NSDragOperation::Generic
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _: &NSDraggingSession, _: NSPoint, done: NSDragOperation) {
            let _ = self.ivars().tell.send(Carried::Dropped(done.0));
        }
    }
);

thread_local! {
    // Only touched from the main thread.
    static CARRIER: RefCell<Option<Retained<NSPanel>>> = const { RefCell::new(None) };
}

/// Creates a small window with the file's icon, at the starting point of the drag.
fn carry(paths: Vec<String>, at: CGPoint, tell: Sender<Carried>) {
    const SIDE: f64 = 48.0;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // Window coordinates are counted from the bottom of the main screen.
    let tall = NSScreen::screens(mtm)
        .firstObject()
        .map_or(0.0, |s| s.frame().size.height);
    let place = NSRect::new(
        NSPoint::new(at.x - SIDE / 2.0, tall - at.y - SIDE / 2.0),
        NSSize::new(SIDE, SIDE),
    );
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        place,
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    let window: &NSWindow = &panel;
    // Slightly tinted: a fully transparent window does not receive clicks.
    window.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.15)));
    window.setOpaque(false);
    window.setHasShadow(false);
    window.setIgnoresMouseEvents(false);
    window.setLevel(1500);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    unsafe { window.setReleasedWhenClosed(false) };
    let view = Carrier::alloc(mtm).set_ivars(Load {
        paths,
        tell: tell.clone(),
    });
    let size = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(SIDE, SIDE));
    let view: Retained<Carrier> = unsafe { msg_send![super(view), initWithFrame: size] };
    window.setContentView(Some(&view));
    window.orderFrontRegardless();
    CARRIER.with(|c| *c.borrow_mut() = Some(panel));
    let _ = tell.send(Carried::Ready);
}

fn put_down() {
    DispatchQueue::main().exec_async(|| {
        CARRIER.with(|c| {
            if let Some(p) = c.borrow_mut().take() {
                p.orderOut(None);
            }
        });
    });
}
