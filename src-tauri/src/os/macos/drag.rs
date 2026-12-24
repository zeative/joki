//! Hands files to an app exactly as if they were dragged from Finder: a small window appears under the
//! mouse, and macOS starts the drag as soon as it is pressed.

use crate::os::{Carried, Point};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSDragOperation, NSDraggingContext, NSDraggingItem,
    NSDraggingSession, NSDraggingSource, NSEvent, NSPanel, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
};
use std::cell::RefCell;
use std::sync::mpsc::Sender;

/// Puts the files under the mouse at that place. `tell` hears when it is ready, when the mouse has
/// picked them up, and what the app did with them.
pub fn carry(paths: Vec<String>, at: Point, tell: Sender<Carried>) {
    DispatchQueue::main().exec_async(move || lay_out(paths, at, tell));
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
fn lay_out(paths: Vec<String>, at: Point, tell: Sender<Carried>) {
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

/// The files are let go, so the window can disappear.
pub fn put_down() {
    DispatchQueue::main().exec_async(|| {
        CARRIER.with(|c| {
            if let Some(p) = c.borrow_mut().take() {
                p.orderOut(None);
            }
        });
    });
}
