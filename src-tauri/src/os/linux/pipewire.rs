//! The live picture of a display from PipeWire, and where the mouse is on it. The library is only opened
//! when it is needed, so Joki also starts on a computer without it.

use crate::os::photo::Photo;
use crate::os::{Point, Rect};
use std::ffi::{c_char, c_int, c_void};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

type Ptr = *mut c_void;

/// The functions of the library that are needed here.
struct Library {
    init: unsafe extern "C" fn(Ptr, Ptr),
    loop_new: unsafe extern "C" fn(*const c_char, Ptr) -> Ptr,
    loop_start: unsafe extern "C" fn(Ptr) -> c_int,
    loop_stop: unsafe extern "C" fn(Ptr),
    loop_destroy: unsafe extern "C" fn(Ptr),
    lock: unsafe extern "C" fn(Ptr),
    unlock: unsafe extern "C" fn(Ptr),
    get_loop: unsafe extern "C" fn(Ptr) -> Ptr,
    context_new: unsafe extern "C" fn(Ptr, Ptr, usize) -> Ptr,
    context_destroy: unsafe extern "C" fn(Ptr),
    connect_fd: unsafe extern "C" fn(Ptr, c_int, Ptr, usize) -> Ptr,
    stream_new: unsafe extern "C" fn(Ptr, *const c_char, Ptr) -> Ptr,
    add_listener: unsafe extern "C" fn(Ptr, *mut Hook, *const Events, Ptr),
    connect: unsafe extern "C" fn(Ptr, c_int, u32, c_int, *const *const u8, u32) -> c_int,
    update_params: unsafe extern "C" fn(Ptr, *const *const u8, u32) -> c_int,
    dequeue: unsafe extern "C" fn(Ptr) -> *mut Buffer,
    queue: unsafe extern "C" fn(Ptr, *mut Buffer) -> c_int,
    stream_destroy: unsafe extern "C" fn(Ptr),
    set_active: unsafe extern "C" fn(Ptr, bool) -> c_int,
}

fn library() -> Option<&'static Library> {
    static KEPT: OnceLock<Option<Library>> = OnceLock::new();
    let open = || {
        // SAFETY: opens a library of the system, and every function has the shape it has there.
        unsafe {
            let all = libc::dlopen(c"libpipewire-0.3.so.0".as_ptr(), libc::RTLD_NOW);
            if all.is_null() {
                return None;
            }
            macro_rules! function {
                ($name:literal) => {{
                    let f = libc::dlsym(all, $name.as_ptr());
                    if f.is_null() {
                        return None;
                    }
                    std::mem::transmute(f)
                }};
            }
            let library = Library {
                init: function!(c"pw_init"),
                loop_new: function!(c"pw_thread_loop_new"),
                loop_start: function!(c"pw_thread_loop_start"),
                loop_stop: function!(c"pw_thread_loop_stop"),
                loop_destroy: function!(c"pw_thread_loop_destroy"),
                lock: function!(c"pw_thread_loop_lock"),
                unlock: function!(c"pw_thread_loop_unlock"),
                get_loop: function!(c"pw_thread_loop_get_loop"),
                context_new: function!(c"pw_context_new"),
                context_destroy: function!(c"pw_context_destroy"),
                connect_fd: function!(c"pw_context_connect_fd"),
                stream_new: function!(c"pw_stream_new"),
                add_listener: function!(c"pw_stream_add_listener"),
                connect: function!(c"pw_stream_connect"),
                update_params: function!(c"pw_stream_update_params"),
                dequeue: function!(c"pw_stream_dequeue_buffer"),
                queue: function!(c"pw_stream_queue_buffer"),
                stream_destroy: function!(c"pw_stream_destroy"),
                set_active: function!(c"pw_stream_set_active"),
            };
            (library.init)(std::ptr::null_mut(), std::ptr::null_mut());
            Some(library)
        }
    };
    KEPT.get_or_init(open).as_ref()
}

/// Room for what the library keeps about a listener.
#[repr(C)]
struct Hook([usize; 8]);

type Unused = Option<unsafe extern "C" fn()>;

/// What the library calls. The order and the version are part of its interface.
#[repr(C)]
struct Events {
    version: u32,
    destroy: Unused,
    state_changed: Unused,
    control_info: Unused,
    io_changed: Unused,
    param_changed: Option<unsafe extern "C" fn(Ptr, u32, *const u8)>,
    add_buffer: Unused,
    remove_buffer: Option<unsafe extern "C" fn(Ptr, *mut Buffer)>,
    process: Option<unsafe extern "C" fn(Ptr)>,
    drained: Unused,
    command: Unused,
    trigger_done: Unused,
}

#[repr(C)]
struct Buffer {
    inner: *mut Inner,
    user: Ptr,
    size: u64,
    requested: u64,
    time: u64,
}

#[repr(C)]
struct Inner {
    metas: u32,
    datas: u32,
    meta: *mut Meta,
    data: *mut Data,
}

#[repr(C)]
struct Meta {
    kind: u32,
    size: u32,
    data: Ptr,
}

#[repr(C)]
struct Data {
    kind: u32,
    flags: u32,
    fd: i64,
    offset: u32,
    size: u32,
    data: *mut u8,
    chunk: *mut Chunk,
}

#[repr(C)]
struct Chunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}

/// The start of what is known about the mouse.
#[repr(C)]
struct Cursor {
    id: u32,
    flags: u32,
    x: i32,
    y: i32,
}

/// A value in the format that PipeWire uses to agree on something.
struct Pod(Vec<u8>);

mod kind {
    pub const ID: u32 = 3;
    pub const INT: u32 = 4;
    pub const RECTANGLE: u32 = 10;
    pub const FRACTION: u32 = 11;
    pub const OBJECT: u32 = 15;
    pub const CHOICE: u32 = 19;
}

/// How several values are meant.
const RANGE: u32 = 1;
const ONE_OF: u32 = 3;

fn numbers(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|n| n.to_ne_bytes()).collect()
}

fn value(kind: u32, body: &[u8]) -> Vec<u8> {
    let mut out = numbers(&[body.len() as u32, kind]);
    out.extend(body);
    out.resize(out.len().next_multiple_of(8), 0);
    out
}

/// The first is the one that is liked best.
fn choice(how: u32, kind: u32, each: usize, all: &[u32]) -> Vec<u8> {
    let mut body = numbers(&[how, 0, each as u32, kind]);
    body.extend(numbers(all));
    value(kind::CHOICE, &body)
}

fn object(kind: u32, id: u32, fields: &[(u32, Vec<u8>)]) -> Pod {
    let mut body = numbers(&[kind, id]);
    for (key, value) in fields {
        body.extend(numbers(&[*key, 0]));
        body.extend(value);
    }
    Pod(value(kind::OBJECT, &body))
}

/// The picture formats that are understood here: four bytes per pixel, blue first.
fn offer() -> Pod {
    const FORMAT: u32 = 0x40003;
    let (enumeration, video, raw) = (3, 2, 1);
    object(
        FORMAT,
        enumeration,
        &[
            (1, value(kind::ID, &numbers(&[video]))),
            (2, value(kind::ID, &numbers(&[raw]))),
            (0x20001, choice(ONE_OF, kind::ID, 4, &[8, 8, 12])),
            (
                0x20003,
                choice(RANGE, kind::RECTANGLE, 8, &[1920, 1080, 1, 1, 16384, 16384]),
            ),
            (
                0x20004,
                choice(RANGE, kind::FRACTION, 8, &[60, 1, 0, 1, 240, 1]),
            ),
        ],
    )
}

/// Its pictures should lie in ordinary memory, and come with the place of the mouse.
fn wishes() -> [Pod; 2] {
    const BUFFERS: u32 = 0x40004;
    const META: u32 = 0x40005;
    const CURSOR: u32 = 5;
    let mouse = |side: u32| 48 + side * side * 4;
    [
        object(
            BUFFERS,
            5,
            &[(6, choice(4, kind::INT, 4, &[1 << 1 | 1 << 2]))],
        ),
        object(
            META,
            6,
            &[
                (1, value(kind::ID, &numbers(&[CURSOR]))),
                (
                    2,
                    choice(RANGE, kind::INT, 4, &[mouse(64), mouse(1), mouse(1024)]),
                ),
            ],
        ),
    ]
}

/// The size in an agreed format.
fn size_of_format(pod: &[u8]) -> Option<(usize, usize)> {
    let number = |at: usize| Some(u32::from_ne_bytes(pod.get(at..at + 4)?.try_into().ok()?));
    let mut at = 16;
    while at + 16 <= pod.len() {
        let (key, size, kind) = (number(at)?, number(at + 8)? as usize, number(at + 12)?);
        if key == 0x20003 {
            // It may still be written as a choice with one value.
            let from = if kind == kind::CHOICE {
                at + 32
            } else {
                at + 16
            };
            return Some((number(from)? as usize, number(from + 4)? as usize));
        }
        at = (at + 16 + size).next_multiple_of(8);
    }
    None
}

/// What is known about one display right now.
struct Now {
    /// The latest picture stays with Joki until there is a newer one.
    buffer: *mut Buffer,
    size: (usize, usize),
    mouse: Option<(f64, f64)>,
    /// How many pictures there have been, and when the last one came.
    count: u64,
    at: Instant,
}

// SAFETY: the buffer is only touched while the loop of the library is locked.
unsafe impl Send for Now {}

struct Shared {
    now: Mutex<Now>,
    new: Condvar,
    stream: std::sync::atomic::AtomicPtr<c_void>,
}

/// The live picture of one display. It stops when dropped.
pub struct Screen {
    /// Where it is, in units of the whole screen, and in those of the desktop.
    pub spot: Rect,
    pub there: Rect,
    /// The number of its stream, which the portal also uses for the mouse.
    pub node: u32,
    looper: Ptr,
    context: Ptr,
    shared: Arc<Shared>,
    /// Pictures only flow while somebody looks. The first one that counts after a rest.
    awake: AtomicBool,
    first: AtomicU64,
    _events: Box<Events>,
    _hook: Box<Hook>,
}

// SAFETY: the library may be used from any thread while its loop is locked, and that is how it is used.
unsafe impl Send for Screen {}
unsafe impl Sync for Screen {}

unsafe extern "C" fn agreed(shared: Ptr, id: u32, pod: *const u8) {
    const FORMAT: u32 = 4;
    if id != FORMAT || pod.is_null() {
        return;
    }
    let (Some(library), shared) = (library(), &*shared.cast::<Shared>()) else {
        return;
    };
    let long = pod.cast::<u32>().read() as usize + 8;
    let Some(size) = size_of_format(std::slice::from_raw_parts(pod, long)) else {
        return;
    };
    shared.now.lock().unwrap_or_else(|e| e.into_inner()).size = size;
    let wishes = wishes();
    let all = [wishes[0].0.as_ptr(), wishes[1].0.as_ptr()];
    let stream = shared.stream.load(Ordering::Acquire);
    (library.update_params)(stream, all.as_ptr(), 2);
}

unsafe extern "C" fn gone(shared: Ptr, buffer: *mut Buffer) {
    let shared = &*shared.cast::<Shared>();
    let mut now = shared.now.lock().unwrap_or_else(|e| e.into_inner());
    if now.buffer == buffer {
        now.buffer = std::ptr::null_mut();
    }
}

unsafe extern "C" fn arrived(shared: Ptr) {
    let (Some(library), shared) = (library(), &*shared.cast::<Shared>()) else {
        return;
    };
    let stream = shared.stream.load(Ordering::Acquire);
    let mut now = shared.now.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let buffer = (library.dequeue)(stream);
        if buffer.is_null() {
            break;
        }
        let inner = &*(*buffer).inner;
        for i in 0..inner.metas as usize {
            const CURSOR: u32 = 5;
            let meta = &*inner.meta.add(i);
            if meta.kind == CURSOR
                && meta.size as usize >= size_of::<Cursor>()
                && !meta.data.is_null()
            {
                let c = meta.data.cast::<Cursor>().read_unaligned();
                if c.id != 0 {
                    now.mouse = Some((c.x.into(), c.y.into()));
                }
            }
        }
        // Without pixels, only the mouse has moved.
        const BROKEN: i32 = 1;
        let data = (inner.datas > 0).then(|| &*inner.data);
        let full = data.is_some_and(|d| {
            let chunk = &*d.chunk;
            !d.data.is_null() && chunk.size > 0 && chunk.flags & BROKEN == 0
        });
        let old = match full {
            true => std::mem::replace(&mut now.buffer, buffer),
            false => buffer,
        };
        if !old.is_null() {
            (library.queue)(stream, old);
        }
        if full {
            now.count += 1;
            now.at = Instant::now();
        }
    }
    shared.new.notify_all();
}

impl Screen {
    /// `door`: the way into PipeWire that the portal opened. It only leads to what the user allowed.
    pub fn open(door: OwnedFd, node: u32, spot: Rect) -> Option<Self> {
        let library = library()?;
        let shared = Arc::new(Shared {
            now: Mutex::new(Now {
                buffer: std::ptr::null_mut(),
                size: (0, 0),
                mouse: None,
                count: 0,
                at: Instant::now(),
            }),
            new: Condvar::new(),
            stream: Default::default(),
        });
        let events = Box::new(Events {
            version: 2,
            destroy: None,
            state_changed: None,
            control_info: None,
            io_changed: None,
            param_changed: Some(agreed),
            add_buffer: None,
            remove_buffer: Some(gone),
            process: Some(arrived),
            drained: None,
            command: None,
            trigger_done: None,
        });
        let mut hook = Box::new(Hook([0; 8]));
        let none = std::ptr::null_mut();
        // SAFETY: the steps are those from the examples of the library, and everything it is given lives
        // in this struct for as long as the stream does.
        unsafe {
            let looper = (library.loop_new)(c"joki".as_ptr(), none);
            if looper.is_null() || (library.loop_start)(looper) < 0 {
                return None;
            }
            (library.lock)(looper);
            let context = (library.context_new)((library.get_loop)(looper), none, 0);
            let open = || {
                let core = (library.connect_fd)(context, door.into_raw_fd(), none, 0);
                if core.is_null() {
                    return None;
                }
                let stream = (library.stream_new)(core, c"Joki".as_ptr(), none);
                if stream.is_null() {
                    return None;
                }
                shared
                    .stream
                    .store(stream, Ordering::Release);
                let own = Arc::as_ptr(&shared).cast_mut().cast();
                (library.add_listener)(stream, &mut *hook, &*events, own);
                const INPUT: c_int = 0;
                const CONNECT_AND_MAP: c_int = 1 | 4;
                let offer = offer();
                let all = [offer.0.as_ptr()];
                let done = (library.connect)(stream, INPUT, node, CONNECT_AND_MAP, all.as_ptr(), 1);
                (done >= 0).then_some(())
            };
            let works = (!context.is_null()).then(open).flatten();
            (library.unlock)(looper);
            let this = Self {
                spot,
                there: spot,
                node,
                looper,
                context,
                shared,
                awake: AtomicBool::new(true),
                first: AtomicU64::new(1),
                _events: events,
                _hook: hook,
            };
            works?;
            this.wait(0, Duration::from_secs(3))?;
            Some(this)
        }
    }

    pub fn is_awake(&self) -> bool {
        self.awake.load(Ordering::Acquire)
    }

    /// Lets the pictures flow, or stops them, which costs the computer nothing then. `true` if that is
    /// new.
    pub fn wake(&self, awake: bool) -> bool {
        if self.awake.swap(awake, Ordering::AcqRel) == awake {
            return false;
        }
        let Some(library) = library() else {
            return false;
        };
        if awake {
            let seen = self.shared.now.lock().unwrap_or_else(|e| e.into_inner());
            self.first.store(seen.count + 1, Ordering::Release);
        }
        // SAFETY: the loop is locked while its stream is changed.
        unsafe {
            (library.lock)(self.looper);
            (library.set_active)(self.shared.stream.load(Ordering::Acquire), awake);
            (library.unlock)(self.looper);
        }
        true
    }

    /// Until there is a newer picture than that one. Gives its number, and when it came.
    pub fn wait(&self, seen: u64, most: Duration) -> Option<(u64, Instant)> {
        let now = self.shared.now.lock().unwrap_or_else(|e| e.into_inner());
        let old = |n: &mut Now| n.count <= seen;
        let (now, _) = self
            .shared
            .new
            .wait_timeout_while(now, most, old)
            .unwrap_or_else(|e| e.into_inner());
        (now.count > seen).then_some((now.count, now.at))
    }

    /// Where the mouse is, in units of the whole screen. `None` if it is on another display.
    pub fn mouse(&self) -> Option<Point> {
        let now = self.shared.now.lock().unwrap_or_else(|e| e.into_inner());
        let known = self.is_awake() && now.count >= self.first.load(Ordering::Acquire);
        let (x, y) = now.mouse.filter(|_| known)?;
        let k = self.spot.w / now.size.0.max(1) as f64;
        Some(Point::new(self.spot.x + x * k, self.spot.y + y * k))
    }

    /// The latest picture of that part, in units of the whole screen.
    pub fn take(&self, part: Rect) -> Option<Photo> {
        let library = library()?;
        let part = part.meet(&self.spot)?;
        // The one from before a rest shows how it was then.
        let first = self.first.load(Ordering::Acquire);
        self.wait(first.saturating_sub(1), Duration::from_millis(900))?;
        // SAFETY: the buffer stays with Joki while the loop is locked, and only what its chunk says is
        // there is read.
        unsafe {
            (library.lock)(self.looper);
            let photo = {
                let now = self.shared.now.lock().unwrap_or_else(|e| e.into_inner());
                crop(&now, &self.spot, &part)
            };
            (library.unlock)(self.looper);
            photo
        }
    }
}

unsafe fn crop(now: &Now, spot: &Rect, part: &Rect) -> Option<Photo> {
    if now.buffer.is_null() {
        return None;
    }
    let data = &*(*(*now.buffer).inner).data;
    let chunk = &*data.chunk;
    let row = usize::try_from(chunk.stride).ok()?;
    let long = (chunk.size as usize).min(data.size.saturating_sub(chunk.offset) as usize);
    let px = std::slice::from_raw_parts(data.data.add(chunk.offset as usize), long);
    let k = now.size.0 as f64 / spot.w.max(1.0);
    let at = |v: f64, from: f64| ((v - from) * k).round().max(0.0) as usize;
    let (x, y) = (at(part.x, spot.x), at(part.y, spot.y));
    let w = at(part.right(), spot.x).min(now.size.0).checked_sub(x)?;
    let h = at(part.bottom(), spot.y).min(now.size.1).checked_sub(y)?;
    Photo::new(w, h, row, px.get(y * row + x * 4..)?)
}

impl Drop for Screen {
    fn drop(&mut self) {
        let Some(library) = library() else { return };
        // SAFETY: once the loop has stopped, nothing calls back any more.
        unsafe {
            (library.loop_stop)(self.looper);
            let stream = self
                .shared
                .stream
                .load(Ordering::Acquire);
            if !stream.is_null() {
                (library.stream_destroy)(stream);
            }
            (library.context_destroy)(self.context);
            (library.loop_destroy)(self.looper);
        }
    }
}

/// The library is there.
pub fn exists() -> bool {
    library().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_written_as_pipewire_reads_them() {
        let id = value(kind::ID, &numbers(&[2]));
        assert_eq!(id, numbers(&[4, 3, 2, 0]));
        let o = object(
            0x40003,
            4,
            &[
                (1, value(kind::ID, &numbers(&[2]))),
                (0x20003, value(kind::RECTANGLE, &numbers(&[1440, 900]))),
            ],
        );
        assert_eq!(o.0.len() % 8, 0);
        assert_eq!(size_of_format(&o.0), Some((1440, 900)));
        let range = object(
            0x40003,
            4,
            &[(
                0x20003,
                choice(RANGE, kind::RECTANGLE, 8, &[800, 600, 1, 1, 9, 9]),
            )],
        );
        assert_eq!(size_of_format(&range.0), Some((800, 600)));
    }
}
