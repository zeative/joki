//! Which element has the focus. An app cannot be asked for it, so Joki remembers what each of them last
//! told everybody.

use super::bus::Bus;
use super::tree::Place;
use std::collections::HashMap;
use std::sync::Mutex;
use zbus::message::Message;
use zbus::zvariant::OwnedValue;

/// By the name of the app on the bus: the path of its element, and the window that one is in, as soon
/// as somebody had to find out.
static LAST: Mutex<Option<HashMap<String, (String, Place)>>> = Mutex::new(None);

pub fn listen(bus: &Bus) {
    bus.subscribe(
        "object:state-changed:focused",
        "type='signal',interface='org.a11y.atspi.Event.Object',member='StateChanged',arg0='focused'",
    );
}

/// Called with everything that is not an answer.
pub fn hear(m: &Message) {
    let head = m.header();
    let (Some(who), Some(path)) = (head.sender(), head.path()) else {
        return;
    };
    if head.member().is_none_or(|n| n != "StateChanged") {
        return;
    }
    // Every toolkit adds something of its own at the end.
    let body = m.body();
    let came = match body.deserialize::<(
        String,
        i32,
        i32,
        OwnedValue,
        (String, zbus::zvariant::OwnedObjectPath),
    )>() {
        Ok(b) => b.1 == 1,
        Err(_) => {
            type Props = HashMap<String, OwnedValue>;
            let b = body.deserialize::<(String, i32, i32, OwnedValue, Props)>();
            b.is_ok_and(|b| b.1 == 1)
        }
    };
    if came {
        remember(who.as_str(), path.as_str(), Place::default());
    }
}

/// The last one, which may have lost it since.
pub fn last(app: &str) -> Option<(String, Place)> {
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.as_ref()?.get(app).cloned()
}

pub fn remember(app: &str, path: &str, place: Place) {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let all = last.get_or_insert_default();
    if all.get(app).is_none_or(|(old, _)| old != path) {
        all.insert(app.into(), (path.into(), place));
    }
}
