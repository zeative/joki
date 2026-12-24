//! The accessibility bus, where every app shows its elements. A question takes about a twentieth of a
//! millisecond, but most of that is waiting for the other program to get its turn. So many are asked at
//! once, and the answers are read afterwards.

use serde::Serialize;
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use zbus::blocking::{connection::Builder, Connection, MessageIterator};
use zbus::message::{Message, Type};
use zbus::zvariant::{DynamicDeserialize, DynamicType, OwnedObjectPath, OwnedValue};

pub const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
pub const ACTION: &str = "org.a11y.atspi.Action";
pub const COMPONENT: &str = "org.a11y.atspi.Component";
pub const DOCUMENT: &str = "org.a11y.atspi.Document";
pub const SELECTION: &str = "org.a11y.atspi.Selection";
pub const TABLE: &str = "org.a11y.atspi.Table";
pub const TEXT: &str = "org.a11y.atspi.Text";
pub const VALUE: &str = "org.a11y.atspi.Value";
const DBUS: &str = "org.freedesktop.DBus";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const REGISTRY: &str = "org.a11y.atspi.Registry";
/// The object that every app starts with.
pub const ROOT: &str = "/org/a11y/atspi/accessible/root";

/// Where an element is: the name of its app on the bus, and its own path there.
pub type Ref = (String, OwnedObjectPath);

/// How long to wait for an app, and whether it has let us wait in vain. A hung app is only given a
/// moment, until it answers again.
#[derive(Clone)]
pub struct Patience {
    pub most: Duration,
    stuck: Arc<AtomicBool>,
}

impl Patience {
    pub fn new(most: Duration) -> Self {
        let stuck = Arc::default();
        Self { most, stuck }
    }

    /// The same app, with another limit.
    pub fn of(&self, most: Duration) -> Self {
        let stuck = self.stuck.clone();
        Self { most, stuck }
    }

    fn now(&self) -> Duration {
        match self.stuck.load(Ordering::Relaxed) {
            true => self.most.min(Duration::from_millis(40)),
            false => self.most,
        }
    }
}

/// What is asked and not answered yet, and when each app last said something.
#[derive(Default)]
struct Desk {
    waiting: HashMap<NonZeroU32, Sender<Message>>,
    heard: HashMap<String, Instant>,
}

type Shared = Arc<Mutex<Desk>>;

fn lock(d: &Shared) -> MutexGuard<'_, Desk> {
    d.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Bus {
    conn: Connection,
    desk: Shared,
    over: Arc<AtomicBool>,
}

/// The answer to one question, which may still be on its way.
pub struct Answer {
    serial: NonZeroU32,
    who: String,
    desk: Shared,
    rx: Receiver<Message>,
}

impl Drop for Answer {
    fn drop(&mut self) {
        lock(&self.desk).waiting.remove(&self.serial);
    }
}

/// What came back, or why nothing did.
pub enum Reply {
    Got(Message),
    Refused,
    /// The app is too busy to answer.
    Late,
}

impl Answer {
    /// An app that is working through many questions is not late, however long the queue is. It is late
    /// when it has said nothing at all for that long.
    pub fn wait(&self, patience: &Patience) -> Reply {
        const LOOK: Duration = Duration::from_millis(25);
        let begun = Instant::now();
        let got = loop {
            let heard = lock(&self.desk).heard.get(&self.who).copied();
            let silent = heard.map_or(begun, |h| h.max(begun)).elapsed();
            let Some(left) = patience.now().checked_sub(silent).filter(|l| !l.is_zero()) else {
                break self.rx.try_recv().map_err(|_| RecvTimeoutError::Timeout);
            };
            match self.rx.recv_timeout(left.min(LOOK)) {
                Err(RecvTimeoutError::Timeout) => {}
                got => break got,
            }
        };
        let late = matches!(got, Err(RecvTimeoutError::Timeout));
        patience.stuck.store(late, Ordering::Relaxed);
        match got {
            Ok(m) if m.message_type() == Type::MethodReturn => Reply::Got(m),
            Ok(_) | Err(RecvTimeoutError::Disconnected) => Reply::Refused,
            Err(_) => Reply::Late,
        }
    }

    /// `None` if the app does not know it, or does not answer in time.
    pub fn read<T>(&self, patience: &Patience) -> Option<T>
    where
        T: for<'d> DynamicDeserialize<'d>,
    {
        match self.wait(patience) {
            Reply::Got(m) => m.body().deserialize().ok(),
            _ => None,
        }
    }

    /// The same for a property, which comes wrapped.
    pub fn property<T: TryFrom<OwnedValue>>(&self, patience: &Patience) -> Option<T> {
        T::try_from(self.read::<OwnedValue>(patience)?).ok()
    }

    pub fn text(&self, patience: &Patience) -> String {
        self.property(patience).unwrap_or_default()
    }

    pub fn number(&self, patience: &Patience) -> Option<f64> {
        self.property(patience)
    }
}

/// Where the bus is.
fn address() -> Option<String> {
    let own = std::env::var("AT_SPI_BUS_ADDRESS").ok();
    if let Some(a) = own.filter(|a| !a.is_empty()) {
        return Some(a);
    }
    let session = Connection::session().ok()?;
    let to = Some("org.a11y.Bus");
    let said = session.call_method(to, "/org/a11y/bus", to, "GetAddress", &());
    let said = said.ok()?.body().deserialize::<String>().ok()?;
    Some(said).filter(|a| !a.is_empty())
}

/// The connection, shared by all threads. Made again when the bus was restarted.
pub fn bus() -> Option<Arc<Bus>> {
    static NOW: Mutex<Option<Arc<Bus>>> = Mutex::new(None);
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    let alive = |b: &&Arc<Bus>| !b.over.load(Ordering::Relaxed);
    if let Some(b) = now.as_ref().filter(alive) {
        return Some(b.clone());
    }
    *now = Bus::open().map(Arc::new);
    now.clone()
}

impl Bus {
    fn open() -> Option<Self> {
        let conn = Builder::address(address()?.as_str()).ok()?;
        let conn = conn.max_queued(16_384).build().ok()?;
        let desk = Shared::default();
        let over = Arc::new(AtomicBool::new(false));
        let (all, own, end) = (MessageIterator::from(&conn), desk.clone(), over.clone());
        std::thread::spawn(move || {
            for message in all {
                let Ok(m) = message else { break };
                let head = m.header();
                match head.reply_serial() {
                    Some(s) => {
                        let mut desk = lock(&own);
                        if let Some(who) = head.sender() {
                            let now = Instant::now();
                            match desk.heard.get_mut(who.as_str()) {
                                Some(at) => *at = now,
                                None => drop(desk.heard.insert(who.to_string(), now)),
                            }
                        }
                        if let Some(tx) = desk.waiting.remove(&s) {
                            let _ = tx.send(m.clone());
                        }
                    }
                    None => super::focus::hear(&m),
                }
            }
            end.store(true, Ordering::Relaxed);
            lock(&own).waiting.clear();
        });
        let bus = Self { conn, desk, over };
        super::focus::listen(&bus);
        Some(bus)
    }

    pub fn ask<B>(&self, who: &str, path: &str, face: &str, what: &str, with: &B) -> Answer
    where
        B: Serialize + DynamicType,
    {
        let (tx, rx) = channel();
        let message = || {
            let m = Message::method_call(path, what).ok()?;
            let m = m.destination(who).ok()?.interface(face).ok()?;
            m.build(with).ok()
        };
        // Without a message the sender is dropped, and the answer is that there is none.
        let message = message();
        let serial = message
            .as_ref()
            .map_or(NonZeroU32::MIN, |m| m.primary_header().serial_num());
        if let Some(m) = message {
            lock(&self.desk).waiting.insert(serial, tx);
            if self.conn.send(&m).is_err() {
                lock(&self.desk).waiting.remove(&serial);
            }
        }
        Answer {
            serial,
            who: who.into(),
            desk: self.desk.clone(),
            rx,
        }
    }

    pub fn property(&self, who: &str, path: &str, face: &str, name: &str) -> Answer {
        self.ask(who, path, PROPERTIES, "Get", &(face, name))
    }

    /// Changes a number that an element has.
    pub fn set(&self, who: &str, path: &str, face: &str, name: &str, to: f64) -> Answer {
        let to = zbus::zvariant::Value::from(to);
        self.ask(who, path, PROPERTIES, "Set", &(face, name, to))
    }

    /// Every app that shows its elements.
    pub fn apps(&self) -> Vec<Ref> {
        let all = self.ask(REGISTRY, ROOT, ACCESSIBLE, "GetChildren", &());
        all.read(&Patience::new(Duration::from_millis(500)))
            .unwrap_or_default()
    }

    /// The process behind a name on the bus.
    pub fn process(&self, name: &str) -> Answer {
        let path = "/org/freedesktop/DBus";
        self.ask(DBUS, path, DBUS, "GetConnectionUnixProcessID", &name)
    }

    /// Asks for one kind of event. Apps only send what somebody asked for.
    pub fn subscribe(&self, event: &str, rule: &str) {
        let path = "/org/freedesktop/DBus";
        drop(self.ask(DBUS, path, DBUS, "AddMatch", &rule));
        let registry = "/org/a11y/atspi/registry";
        drop(self.ask(REGISTRY, registry, REGISTRY, "RegisterEvent", &event));
    }
}

/// The switch of the desktop that lets apps show their elements. Most listen to it while they run, but
/// browsers only look when they start. It stays on for the next time the user logs in.
pub fn switch_on() -> Result<(), String> {
    let session = Connection::session().map_err(|e| e.to_string())?;
    let to = Some("org.a11y.Bus");
    let call = |what: &str| {
        let body = ("org.a11y.Status", "IsEnabled");
        session.call_method(to, "/org/a11y/bus", Some(PROPERTIES), what, &body)
    };
    let on = call("Get").map_err(|e| e.to_string())?;
    let on = on.body().deserialize::<OwnedValue>().ok();
    if on.and_then(|v| bool::try_from(v).ok()) == Some(true) {
        return Ok(());
    }
    let yes = zbus::zvariant::Value::from(true);
    let body = ("org.a11y.Status", "IsEnabled", yes);
    session
        .call_method(to, "/org/a11y/bus", Some(PROPERTIES), "Set", &body)
        .map(drop)
        .map_err(|e| e.to_string())
}
