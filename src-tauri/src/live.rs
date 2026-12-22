//! Transkripsi realtime: suara dialirin selama user ngomong, teksnya balik saat itu juga.

use crate::log;
use futures_util::{SinkExt, StreamExt};
use joki_core::tr;
use joki_core::{Engine, Live, LiveMessage, LiveText};
use std::sync::mpsc::{channel, Receiver};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, http, Message};

/// Satu sambungan, dipakai buat banyak kalimat.
pub struct Line {
    live: Live,
    out: UnboundedSender<Message>,
    raw: Receiver<Result<String, String>>,
    /// Kalimat lama belum disahkan server, jadi teksnya harus dilewati dulu.
    pub stale: bool,
}

impl Line {
    /// Langsung balik. Yang dikirim sebelum nyambung diantre, jadi nggak ada suara yang hilang.
    pub fn open(e: &Engine, key: Option<&str>, locale: &str, rate: u32) -> Self {
        let (live, r) = Live::new(e, key, locale, rate);
        let (out, mut queue) = unbounded_channel::<Message>();
        let (tx, raw) = channel();
        let name = e.name;
        tauri::async_runtime::spawn(async move {
            let request = r.url.as_str().into_client_request().map(|mut q| {
                for (k, v) in r.headers {
                    if let Ok(v) = http::HeaderValue::from_str(&v) {
                        q.headers_mut().insert(k, v);
                    }
                }
                q
            });
            let ws = match request {
                Ok(q) => tokio_tungstenite::connect_async(q).await,
                Err(e) => Err(e),
            };
            let (mut to, mut from) = match ws {
                Ok((ws, _)) => ws.split(),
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
            live,
            out,
            raw,
            stale: false,
        }
    }

    fn send(&self, m: LiveMessage) {
        let _ = self.out.send(match m {
            LiveMessage::Text(t) => Message::text(t),
            LiveMessage::Binary(b) => Message::binary(b),
        });
    }

    pub fn audio(&self, pcm: &[u8]) {
        if !pcm.is_empty() {
            self.send(self.live.audio(pcm));
        }
    }

    pub fn commit(&self) {
        self.send(self.live.commit());
    }

    /// Kabar terbaru tanpa nunggu. `Err` berarti sambungannya sudah mati.
    pub fn read(&mut self) -> Result<Option<LiveText>, String> {
        while let Ok(raw) = self.raw.try_recv() {
            let Some(heard) = self.live.read(&raw?) else {
                continue;
            };
            match heard {
                LiveText::Failed(e) => return Err(e),
                LiveText::Final(_) if self.stale => self.stale = false,
                LiveText::Partial(_) if self.stale => {}
                h => return Ok(Some(h)),
            }
        }
        Ok(None)
    }
}
