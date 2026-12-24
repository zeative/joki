//! The clipboard of KWin under Wayland. What a program copies through X11 only counts there while that
//! program is in front. For one that looks after the clipboard, KWin has a way of its own.

use super::{form, Forms, PATIENCE, PLAIN, SECRET};
use std::io::{Read, Write};
use std::os::fd::{AsFd, AsRawFd};
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{delegate_noop, event_created_child};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self as device, ZwlrDataControlDeviceV1 as Device},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1 as Manager,
    zwlr_data_control_offer_v1::{self as offer, ZwlrDataControlOfferV1 as Offer},
    zwlr_data_control_source_v1::{self as source, ZwlrDataControlSourceV1 as Source},
};

/// What an app offers, which is told in pieces.
type Kinds = Arc<Mutex<Vec<String>>>;

#[derive(Default)]
struct Shared {
    /// What is on the clipboard now.
    now: Mutex<Option<(Offer, Kinds)>>,
    held: Mutex<Forms>,
    /// The number of what Joki has put there, or 0 once somebody else has copied something.
    own: AtomicU64,
    /// How often the clipboard has changed, and how often KWin has said something about it. That can be
    /// more than once for the same change.
    count: AtomicIsize,
    told: AtomicIsize,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Control {
    conn: Connection,
    queue: QueueHandle<Listener>,
    manager: Manager,
    device: Device,
    shared: Arc<Shared>,
}

struct Listener(Arc<Shared>);

/// `None` where the usual way works.
pub fn control() -> Option<&'static Control> {
    static KEPT: OnceLock<Option<Control>> = OnceLock::new();
    let open = || {
        crate::os::here::layer::needed()?;
        Control::open()
    };
    KEPT.get_or_init(open).as_ref()
}

impl Control {
    fn open() -> Option<Self> {
        let conn = Connection::connect_to_env().ok()?;
        let (all, mut events) = registry_queue_init::<Listener>(&conn).ok()?;
        let queue = events.handle();
        let manager: Manager = all.bind(&queue, 1..=2, ()).ok()?;
        let seat: WlSeat = all.bind(&queue, 1..=1, ()).ok()?;
        let device = manager.get_data_device(&seat, &queue, ());
        let shared = Arc::new(Shared::default());
        let mut listener = Listener(shared.clone());
        events.roundtrip(&mut listener).ok()?;
        std::thread::spawn(move || while events.blocking_dispatch(&mut listener).is_ok() {});
        Some(Self {
            conn,
            queue,
            manager,
            device,
            shared,
        })
    }

    pub fn count(&self) -> isize {
        self.shared.count.load(Ordering::SeqCst)
    }

    /// Becomes the owner of the clipboard, with this in it. Returns when everybody has been told.
    pub fn hold(&self, mut forms: Forms) -> Option<()> {
        static NUMBER: AtomicU64 = AtomicU64::new(1);
        let number = NUMBER.fetch_add(1, Ordering::SeqCst);
        // Without anything in it, nobody would say when somebody else copies something.
        if forms.is_empty() {
            forms.push((SECRET.into(), b"secret".to_vec()));
        }
        let source = self.manager.create_data_source(&self.queue, number);
        for (label, _) in &forms {
            source.offer(form(label).0.into());
        }
        let before = self.shared.told.load(Ordering::SeqCst);
        *lock(&self.shared.held) = forms;
        self.shared.own.store(number, Ordering::SeqCst);
        self.device.set_selection(Some(&source));
        self.conn.flush().ok()?;
        let begun = Instant::now();
        while self.shared.told.load(Ordering::SeqCst) == before {
            if begun.elapsed() > PATIENCE {
                return None;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.shared.count.fetch_add(1, Ordering::SeqCst);
        Some(())
    }

    fn owns(&self) -> bool {
        self.shared.own.load(Ordering::SeqCst) != 0
    }

    fn receive(&self, offer: &Offer, kind: &str) -> Option<Vec<u8>> {
        let (mut from, to) = std::io::pipe().ok()?;
        offer.receive(kind.into(), to.as_fd());
        self.conn.flush().ok()?;
        drop(to);
        let (begun, mut out, mut piece) = (Instant::now(), vec![], vec![0; 64 * 1024]);
        loop {
            let left = PATIENCE.checked_sub(begun.elapsed())?;
            let mut fd = libc::pollfd {
                fd: from.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one entry, which lives during the call.
            if unsafe { libc::poll(&mut fd, 1, left.as_millis() as i32) } <= 0 {
                return None;
            }
            match from.read(&mut piece).ok()? {
                0 => return Some(out),
                n if out.len() + n > super::MOST => return None,
                n => out.extend(&piece[..n]),
            }
        }
    }

    /// The first of these forms that there is.
    pub fn first(&self, wanted: &[&str]) -> Option<Vec<u8>> {
        if self.owns() {
            let held = lock(&self.shared.held);
            let own = |f: &&str| held.iter().find(|(n, _)| form(n).0 == *f);
            return wanted.iter().find_map(own).map(|(_, data)| data.clone());
        }
        let (offer, kinds) = lock(&self.shared.now).clone()?;
        let kinds = lock(&kinds).clone();
        let there = wanted.iter().filter(|w| kinds.iter().any(|k| k == *w));
        there
            .filter_map(|k| self.receive(&offer, k))
            .find(|d| !d.is_empty())
    }

    pub fn read(&self) -> Forms {
        if self.owns() {
            return lock(&self.shared.held).clone();
        }
        let Some((offer, kinds)) = lock(&self.shared.now).clone() else {
            return vec![];
        };
        let mut all = vec![];
        // The names that X11 has for things are left out, except those for text.
        let kinds = lock(&kinds).clone().into_iter();
        let mut pictures = 0;
        for kind in kinds.filter(|k| k.contains('/') || PLAIN.contains(&k.as_str())) {
            let picture = kind.starts_with("image/");
            if picture && pictures >= 2 {
                continue;
            }
            if let Some(data) = self.receive(&offer, &kind) {
                pictures += usize::from(picture);
                all.push((kind, data));
            }
        }
        all
    }
}

impl Dispatch<Device, ()> for Listener {
    fn event(
        this: &mut Self,
        _: &Device,
        event: device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let device::Event::Selection { id } = event {
            let new = id.and_then(|o| {
                let kinds = o.data::<Kinds>()?.clone();
                Some((o, kinds))
            });
            let old = std::mem::replace(&mut *lock(&this.0.now), new);
            if let Some((o, _)) = old {
                o.destroy();
            }
            this.0.told.fetch_add(1, Ordering::SeqCst);
            if this.0.own.load(Ordering::SeqCst) == 0 {
                this.0.count.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    event_created_child!(Listener, Device, [
        device::EVT_DATA_OFFER_OPCODE => (Offer, Kinds::default()),
    ]);
}

impl Dispatch<Offer, Kinds> for Listener {
    fn event(
        _: &mut Self,
        _: &Offer,
        event: offer::Event,
        kinds: &Kinds,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let offer::Event::Offer { mime_type } = event {
            lock(kinds).push(mime_type);
        }
    }
}

impl Dispatch<Source, u64> for Listener {
    fn event(
        this: &mut Self,
        source: &Source,
        event: source::Event,
        number: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            source::Event::Send { mime_type, fd } => {
                let held = lock(&this.0.held);
                let own = held.iter().find(|(n, _)| form(n).0 == mime_type);
                let data = own.map(|(_, d)| d.clone()).unwrap_or_default();
                // An app may take its time to read it.
                std::thread::spawn(move || {
                    let _ = std::fs::File::from(fd).write_all(&data);
                });
            }
            source::Event::Cancelled => {
                let own = &this.0.own;
                let now = own.compare_exchange(*number, 0, Ordering::SeqCst, Ordering::SeqCst);
                if now.is_ok() {
                    this.0.count.fetch_add(1, Ordering::SeqCst);
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Listener {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Listener: Manager);
delegate_noop!(Listener: ignore WlSeat);
