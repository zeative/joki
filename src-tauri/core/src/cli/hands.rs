//! Joki's tools for an app the user is signed in to, over the Model Context Protocol. The model in that
//! app calls them as it calls any other tool, which it does far better than writing a plan in words.
//!
//! Nothing is done from here. What the model wants is read from the app's own output, step by step while
//! it is being written. Here each call only waits for its answer, and the answer to the last one of a
//! reply is the next picture of the screen.

use super::talk::lock;
use crate::wire;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

/// Everything that is waiting in one conversation.
#[derive(Default)]
struct Waiting {
    /// How many calls the model has begun to write in this reply, and how many have arrived here.
    begun: usize,
    got: usize,
    calls: Vec<(usize, Sender<Value>)>,
}

#[derive(Default)]
struct Shared {
    waiting: Mutex<Waiting>,
    news: Condvar,
}

/// One conversation, with an address that only its app knows.
pub struct Room {
    shared: Arc<Shared>,
    name: String,
    port: u16,
}

type Rooms = Mutex<HashMap<String, Weak<Shared>>>;
static ROOMS: OnceLock<Option<(u16, Arc<Rooms>)>> = OnceLock::new();

/// Every call but the last is answered with this.
fn brief() -> Value {
    json!([{"type": "text", "text": "see the answer to your last call"}])
}

impl Room {
    /// `None`: this computer does not let Joki listen, not even to itself.
    pub fn open() -> Option<Self> {
        let (port, rooms) = ROOMS.get_or_init(serve).as_ref()?;
        let shared = Arc::new(Shared::default());
        let name = secret();
        lock(rooms).insert(name.clone(), Arc::downgrade(&shared));
        Some(Self {
            shared,
            name,
            port: *port,
        })
    }

    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}/{}", self.port, self.name)
    }

    /// The model begins a new reply.
    pub fn begin(&self) {
        *lock(&self.shared.waiting) = Waiting::default();
    }

    /// The model has begun to write another call, so the ones before it were not the last.
    pub fn call(&self) {
        let mut w = lock(&self.shared.waiting);
        w.begun += 1;
        let begun = w.begun;
        w.calls.retain(|(n, to)| {
            let last = *n >= begun;
            if !last {
                let _ = to.send(brief());
            }
            last
        });
    }

    pub fn has_calls(&self) -> bool {
        lock(&self.shared.waiting).begun > 0
    }

    /// Answers the last call of the reply. `false`: it never arrived.
    pub fn answer(&self, content: &Value) -> bool {
        let begun = Instant::now();
        let mut w = lock(&self.shared.waiting);
        while w.got < w.begun {
            let left = Duration::from_millis(2500).saturating_sub(begun.elapsed());
            if left.is_zero() {
                return false;
            }
            let waited = self.shared.news.wait_timeout(w, left);
            w = waited.unwrap_or_else(|e| e.into_inner()).0;
        }
        let Some((_, last)) = w.calls.pop() else {
            return false;
        };
        for (_, to) in w.calls.drain(..) {
            let _ = to.send(brief());
        }
        *w = Waiting::default();
        last.send(content.clone()).is_ok()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        if let Some(Some((_, rooms))) = ROOMS.get() {
            lock(rooms).remove(&self.name);
        }
    }
}

/// Nobody else on this computer can guess it. The keys of a hash map come from the system's own dice.
fn secret() -> String {
    use std::hash::{BuildHasher, RandomState};
    let roll = |n: u64| RandomState::new().hash_one(n);
    format!("{:016x}{:016x}", roll(1), roll(2))
}

/// Listens only to this computer.
fn serve() -> Option<(u16, Arc<Rooms>)> {
    let ear = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
    let port = ear.local_addr().ok()?.port();
    let rooms = Arc::<Rooms>::default();
    let all = rooms.clone();
    std::thread::spawn(move || {
        for stream in ear.incoming().flatten() {
            let rooms = all.clone();
            std::thread::spawn(move || {
                let _ = stream.set_nodelay(true);
                while matches!(one(&stream, &rooms), Ok(true)) {}
            });
        }
    });
    Some((port, rooms))
}

/// The first line of a request, what it is about, and its contents.
fn read(from: &TcpStream) -> std::io::Result<Option<(String, bool, Vec<u8>)>> {
    const MOST: usize = 4_000_000;
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let mut from = BufReader::new(from);
    let mut first = String::new();
    if from.read_line(&mut first)? == 0 {
        return Ok(None);
    }
    let (mut long, mut chunked, mut web) = (0, false, false);
    loop {
        let mut line = String::new();
        if from.read_line(&mut line)? == 0 {
            return Err(bad());
        }
        let line = line.trim_end();
        let Some((name, value)) = line.split_once(':') else {
            break;
        };
        match (name.to_lowercase().as_str(), value.trim()) {
            ("content-length", n) => long = n.parse().map_err(|_| bad())?,
            ("transfer-encoding", v) => chunked = v.eq_ignore_ascii_case("chunked"),
            // Only a web page says where it comes from, and none has any business here.
            ("origin", _) => web = true,
            _ => {}
        }
    }
    let mut body = vec![];
    if chunked {
        loop {
            let mut size = String::new();
            from.read_line(&mut size)?;
            let n = size.trim().split(';').next().unwrap_or_default();
            let n = usize::from_str_radix(n, 16).map_err(|_| bad())?;
            if n + body.len() > MOST {
                return Err(bad());
            }
            let at = body.len();
            body.resize(at + n, 0);
            from.read_exact(&mut body[at..])?;
            from.read_line(&mut String::new())?;
            if n == 0 {
                break;
            }
        }
    } else {
        if long > MOST {
            return Err(bad());
        }
        body.resize(long, 0);
        from.read_exact(&mut body)?;
    }
    Ok(Some((first, web, body)))
}

fn send(mut to: &TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    let long = body.len();
    let kind = "content-type: application/json\r\n";
    write!(to, "HTTP/1.1 {status}\r\n{kind}content-length: {long}\r\n\r\n{body}")?;
    to.flush()
}

/// Handles one request. `true`: another one may come over the same connection.
fn one(stream: &TcpStream, rooms: &Rooms) -> std::io::Result<bool> {
    let Some((first, web, body)) = read(stream)? else {
        return Ok(false);
    };
    let mut first = first.split_whitespace();
    let (how, path) = (first.next(), first.next().unwrap_or_default());
    let name = path.trim_start_matches('/');
    let room = lock(rooms).get(name).and_then(Weak::upgrade);
    let Some(room) = room.filter(|_| !web) else {
        send(stream, "404 Not Found", "")?;
        return Ok(false);
    };
    if how != Some("POST") {
        // It would like to be told about news, but there never are any.
        send(stream, "405 Method Not Allowed", "")?;
        return Ok(true);
    }
    let asked: Value = serde_json::from_slice(&body).unwrap_or_default();
    let id = &asked["id"];
    let result = match asked["method"].as_str().unwrap_or_default() {
        _ if id.is_null() => {
            send(stream, "202 Accepted", "")?;
            return Ok(true);
        }
        "initialize" => json!({
            "protocolVersion": asked["params"]["protocolVersion"],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "joki", "version": env!("CARGO_PKG_VERSION")},
        }),
        "tools/list" => json!({"tools": wire::tools_for_others()}),
        "ping" => json!({}),
        "tools/call" => {
            wait(stream, &room, id)?;
            return Ok(false);
        }
        _ => {
            let no = json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": "not available"}});
            send(stream, "200 OK", &no.to_string())?;
            return Ok(true);
        }
    };
    let said = json!({"jsonrpc": "2.0", "id": id, "result": result});
    send(stream, "200 OK", &said.to_string())?;
    Ok(true)
}

/// Keeps the line open until there is an answer, for as long as the step takes.
fn wait(mut stream: &TcpStream, room: &Shared, id: &Value) -> std::io::Result<()> {
    let (tx, rx) = channel();
    {
        let mut w = lock(&room.waiting);
        w.got += 1;
        let n = w.got;
        match n < w.begun {
            true => drop(tx.send(brief())),
            false => w.calls.push((n, tx)),
        }
        room.news.notify_all();
    }
    write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\nconnection: close\r\n\r\n"
    )?;
    stream.flush()?;
    let content = loop {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(c) => break c,
            // A sign of life, so nobody thinks that the line is dead.
            Err(RecvTimeoutError::Timeout) => {
                stream.write_all(b": working\n\n")?;
                stream.flush()?;
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    };
    let said = json!({"jsonrpc": "2.0", "id": id, "result": {"content": content}});
    write!(stream, "event: message\ndata: {said}\n\n")?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an app would send, and what comes back.
    fn ask(room: &Room, body: &Value, more: &str) -> String {
        let to = TcpStream::connect(("127.0.0.1", room.port)).unwrap();
        let body = body.to_string();
        let long = body.len();
        write!(
            &to,
            "POST /{} HTTP/1.1\r\nhost: x\r\n{more}content-length: {long}\r\n\r\n{body}",
            room.name
        )
        .unwrap();
        to.shutdown(std::net::Shutdown::Write).unwrap();
        let mut said = String::new();
        (&to).read_to_string(&mut said).unwrap();
        said
    }

    fn call(id: u32) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": "click", "arguments": {"id": 1}}})
    }

    #[test]
    fn only_the_last_call_waits_for_the_screen() {
        let room = Arc::new(Room::open().unwrap());
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        assert!(ask(&room, &list, "").contains("\"name\":\"click_at\""));
        room.begin();
        room.call();
        let first = {
            let room = room.clone();
            std::thread::spawn(move || ask(&room, &call(2), ""))
        };
        std::thread::sleep(Duration::from_millis(60));
        assert!(!first.is_finished(), "it may still be the last one");
        room.call();
        assert!(first.join().unwrap().contains("see the answer to your last call"));
        let last = {
            let room = room.clone();
            std::thread::spawn(move || ask(&room, &call(3), ""))
        };
        assert!(room.answer(&json!([{"type": "text", "text": "a new screen"}])));
        assert!(last.join().unwrap().contains("a new screen"));
        assert!(!room.has_calls());
    }

    #[test]
    fn strangers_get_nothing() {
        let room = Room::open().unwrap();
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        // A web page that the user has open.
        let page = ask(&room, &list, "origin: https://example.com\r\n");
        assert!(page.starts_with("HTTP/1.1 404"), "{page}");
        let other = Room {
            name: "guess".into(),
            shared: Arc::default(),
            port: room.port,
        };
        assert!(ask(&other, &list, "").starts_with("HTTP/1.1 404"));
    }
}
