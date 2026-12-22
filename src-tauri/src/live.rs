//! Transkripsi realtime: suara dialirin selama user ngomong, teksnya balik saat itu juga.

use crate::log;
use futures_util::{SinkExt, StreamExt};
use joki_core::tr;
use joki_core::{Engine, Live, LiveMessage, LiveText};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, http, Message};

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
type Failure = tokio_tungstenite::tungstenite::Error;

/// Model terbaru ditolak akun ini, jadi seterusnya pakai yang lama.
static PLAIN: AtomicBool = AtomicBool::new(false);

/// Satu sambungan, dipakai buat banyak kalimat.
pub struct Line {
    engine: Engine,
    rate: u32,
    names: bool,
    /// Suara yang sudah dikirim tapi belum dicatat, dalam byte.
    heard: usize,
    live: Live,
    out: UnboundedSender<Message>,
    raw: Receiver<Result<String, String>>,
    /// Kalimat yang diminta disahkan tapi belum ada jawabannya.
    owed: u32,
    /// Dari yang belum dijawab itu, sekian yang depan sudah nggak ditunggu lagi.
    skip: u32,
    pub born: Instant,
    /// Kenapa sambungannya mati.
    fault: Option<String>,
}

async fn connect(url: &str, headers: &[(&'static str, String)]) -> Result<Socket, Failure> {
    let mut q = url.into_client_request()?;
    for (k, v) in headers {
        if let Ok(v) = http::HeaderValue::from_str(v) {
            q.headers_mut().insert(*k, v);
        }
    }
    Ok(tokio_tungstenite::connect_async(q).await?.0)
}

/// Sambungan yang servernya sudah bilang siap, plus kabar pertamanya.
/// `Ok(None)` kalau modelnya atau parameternya ditolak.
async fn greet(
    url: &str,
    headers: &[(&'static str, String)],
) -> Result<Option<(Socket, Option<String>)>, Failure> {
    let mut ws = match connect(url, headers).await {
        Ok(ws) => ws,
        Err(Failure::Http(r)) if matches!(r.status().as_u16(), 400 | 404 | 422) => return Ok(None),
        Err(e) => return Err(e),
    };
    let first = tokio::time::timeout(Duration::from_millis(1500), ws.next()).await;
    let Ok(Some(Ok(Message::Text(t)))) = first else {
        // Belum bilang apa-apa. Itu bukan penolakan, kecuali langsung ditutup.
        let shut = matches!(first, Ok(None | Some(Err(_)) | Some(Ok(Message::Close(_)))));
        return Ok((!shut).then_some((ws, None)));
    };
    let refused = t.contains("invalid_request") || t.contains("input_error");
    Ok((!refused).then(|| (ws, Some(t.to_string()))))
}

impl Line {
    /// Langsung balik. Yang dikirim sebelum nyambung diantre, jadi nggak ada suara yang hilang.
    pub fn open(e: &Engine, key: Option<&str>, locale: &str, rate: u32, names: &[String]) -> Self {
        let (live, r) = Live::new(e, key, locale, rate, names);
        let (out, mut queue) = unbounded_channel::<Message>();
        let (tx, raw) = channel();
        let name = e.name;
        tauri::async_runtime::spawn(async move {
            let plain = Live::plain(&r.url);
            let mut ws = match &plain {
                Some(p) if PLAIN.load(Ordering::SeqCst) => greet(p, &r.headers).await,
                _ => greet(&r.url, &r.headers).await,
            };
            if let (Ok(None), Some(p)) = (&ws, &plain) {
                log::write(&format!(
                    "telinga {name}: model terbaru ditolak, pakai yang lama"
                ));
                PLAIN.store(true, Ordering::SeqCst);
                ws = greet(p, &r.headers).await;
            }
            let ws = ws.and_then(|w| w.ok_or(Failure::ConnectionClosed));
            let (mut to, mut from) = match ws {
                Ok((ws, first)) => {
                    if let Some(t) = first {
                        let _ = tx.send(Ok(t));
                    }
                    ws.split()
                }
                Err(e) => {
                    log::write(&format!("telinga {name}: {e}"));
                    let _ = tx.send(Err(match e {
                        tokio_tungstenite::tungstenite::Error::Http(r)
                            if matches!(r.status().as_u16(), 401 | 403) =>
                        {
                            tr!("{name} nolak API key-nya.", "{name} rejected the API key.")
                        }
                        _ => tr!(
                            "Nggak bisa nyambung ke {name}.",
                            "Could not connect to {name}."
                        ),
                    }));
                    return;
                }
            };
            loop {
                tokio::select! {
                    m = queue.recv() => match m {
                        Some(m) => if to.send(m).await.is_err() { break },
                        None => {
                            let _ = to.close().await;
                            return;
                        }
                    },
                    m = from.next() => match m {
                        Some(Ok(Message::Text(t))) => {
                            if tx.send(Ok(t.to_string())).is_err() { return }
                        }
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                        Some(Ok(_)) => {}
                    }
                }
            }
            let _ = tx.send(Err(tr!(
                "Sambungan ke {name} putus.",
                "Lost the connection to {name}."
            )));
        });
        Self {
            engine: e.clone(),
            rate,
            names: !names.is_empty(),
            heard: 0,
            live,
            out,
            raw,
            owed: 0,
            skip: 0,
            born: Instant::now(),
            fault: None,
        }
    }

    fn send(&self, m: LiveMessage) {
        let _ = self.out.send(match m {
            LiveMessage::Text(t) => Message::text(t),
            LiveMessage::Binary(b) => Message::binary(b),
        });
    }

    pub fn audio(&mut self, pcm: &[u8]) {
        if !pcm.is_empty() {
            self.heard += pcm.len();
            self.send(self.live.audio(pcm));
        }
    }

    /// Minta potongan yang barusan disahkan.
    pub fn commit(&mut self) {
        self.owed += 1;
        self.send(self.live.commit());
    }

    /// Masih ada yang belum disahkan.
    pub fn waiting(&self) -> bool {
        self.owed > self.skip
    }

    /// Yang belum disahkan nggak ditunggu lagi.
    pub fn abandon(&mut self) {
        self.skip = self.owed;
        self.tally();
    }

    fn tally(&mut self) {
        let secs = std::mem::take(&mut self.heard) as f64 / 2.0 / f64::from(self.rate.max(1));
        if secs > 0.0 {
            let used = joki_core::cost::Used {
                secs,
                names: self.names && self.engine.id == "elevenlabs",
                ..Default::default()
            };
            crate::usage::note(
                joki_core::Part::Ear,
                &self.engine,
                used,
                Duration::ZERO,
                false,
            );
        }
    }

    /// Kabar terbaru tanpa nunggu. `Err` berarti sambungannya sudah mati.
    pub fn read(&mut self) -> Result<Option<LiveText>, String> {
        loop {
            let raw = match self.raw.try_recv() {
                Ok(Ok(raw)) => raw,
                Ok(Err(e)) => {
                    self.fault = Some(e.clone());
                    return Err(e);
                }
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => {
                    return Err(self.fault.clone().unwrap_or_default());
                }
            };
            let Some(heard) = self.live.read(&raw) else {
                continue;
            };
            match heard {
                LiveText::Failed(e) => return Err(e),
                LiveText::Final(t) => {
                    self.owed = self.owed.saturating_sub(1);
                    if self.skip > 0 {
                        self.skip -= 1;
                        continue;
                    }
                    return Ok(Some(LiveText::Final(t)));
                }
                LiveText::Partial(_) if self.skip > 0 => {}
                h => return Ok(Some(h)),
            }
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.tally();
    }
}
