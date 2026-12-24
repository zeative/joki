//! The microphone, and what the computer itself is playing, through PulseAudio. PipeWire answers to the
//! same calls. Every speaker has a second end there, called its monitor, that gives back what it plays.

use crate::os::{Chunk, Grant};
use joki_core::{t, tr};
use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::protocol::{
    port_info::PortType, ChannelMap, RecordStreamParams, SampleFormat, SampleSpec, SinkInfo,
    SourceInfo,
};
use pulseaudio::{Client, ClientError, RecordStream};
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use zbus::block_on;

/// A microphone or a speaker, by the name that the server has for it.
#[derive(Clone, PartialEq)]
pub enum Device {
    Mic(CString),
    Speaker(CString),
}

fn deaf(why: &str) -> String {
    tr!(
        "Suaranya nggak kebaca, PipeWire atau PulseAudio-nya belum jalan ({why}).",
        "Sound cannot be reached, PipeWire or PulseAudio is not running ({why})."
    )
}

/// The connection, made again when the server was restarted.
fn with<T>(what: impl Fn(&Client) -> Result<T, ClientError>) -> Result<T, String> {
    static CLIENT: Mutex<Option<Client>> = Mutex::new(None);
    let mut kept = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    let mut last = String::new();
    for _ in 0..2 {
        if kept.is_none() {
            let new = Client::from_env(c"Joki").map_err(|e| deaf(&e.to_string()))?;
            *kept = Some(new);
        }
        let Some(client) = kept.as_ref() else { break };
        match what(client) {
            Ok(v) => return Ok(v),
            Err(e) => last = e.to_string(),
        }
        *kept = None;
    }
    Err(deaf(&last))
}

fn sink(name: &CStr) -> Option<SinkInfo> {
    with(|c| block_on(c.sink_info_by_name(name.into()))).ok()
}

fn source(name: &CStr) -> Option<SourceInfo> {
    with(|c| block_on(c.source_info_by_name(name.into()))).ok()
}

/// Asked before the microphone is opened.
pub fn ready() -> Result<(), String> {
    with(|c| block_on(c.server_info())).map(drop)
}

/// The one the user picked in the system.
pub fn default_mic() -> Option<Device> {
    let server = with(|c| block_on(c.server_info())).ok()?;
    let name = server.default_source_name?;
    // Without a microphone, the server offers what the speaker plays instead.
    let real = source(&name)?.monitor_of_sink_index.is_none() || is_pretend(&name);
    real.then_some(Device::Mic(name))
}

/// The tests have no real microphone, and use the monitor of a speaker that nobody hears.
fn is_pretend(name: &CStr) -> bool {
    std::env::var("JOKI_MIC").is_ok_and(|m| m.as_bytes() == name.to_bytes())
}

pub fn default_speaker() -> Option<Device> {
    let server = with(|c| block_on(c.server_info())).ok()?;
    server.default_sink_name.map(Device::Speaker)
}

/// Samples per second.
pub fn rate(device: &Device) -> Option<f64> {
    let spec = match device {
        Device::Mic(name) => source(name)?.sample_spec,
        Device::Speaker(name) => sink(name)?.sample_spec,
    };
    Some(f64::from(spec.sample_rate)).filter(|r| *r > 0.0)
}

/// What it plays cannot be heard by the microphone.
pub fn is_headphones(device: &Device) -> bool {
    let Device::Speaker(name) = device else {
        return false;
    };
    let Some(sink) = sink(name) else { return false };
    let port = sink.ports.get(sink.active_port);
    let plugged = port.is_some_and(|p| {
        let kind = matches!(
            p.port_type,
            PortType::Headphones | PortType::Headset | PortType::Handset | PortType::Earpiece
        );
        let name = p.name.to_string_lossy().to_lowercase();
        kind || name.contains("headphone") || name.contains("headset")
    });
    let form = sink.props.get_bytes(c"device.form_factor");
    let form = String::from_utf8_lossy(form.unwrap_or_default()).into_owned();
    plugged
        || ["headphone", "headset", "handset", "hands-free"]
            .iter()
            .any(|f| form.starts_with(f))
}

/// The clock that `Chunk::at` uses, in seconds.
pub fn now() -> f64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_secs_f64()
}

/// Counts samples to know when each of them sounded. They arrive in uneven pieces and always a bit
/// late, so the earliest arrival of the last second or two is the one that tells the truth. A server can
/// also take back what it had prepared, or sleep, so nothing older counts.
struct Clock {
    rate: f64,
    count: f64,
    base: Option<f64>,
    /// The earliest in this second and in the one before, and when this one began.
    seconds: [f64; 2],
    began: f64,
}

impl Clock {
    fn new(rate: f64) -> Self {
        Self {
            rate,
            count: 0.0,
            base: None,
            seconds: [f64::MAX; 2],
            began: f64::MIN,
        }
    }

    /// When the first of these samples came in, for a piece that arrived just now.
    fn at(&mut self, now: f64, samples: usize) -> f64 {
        /// Less than this is only how unevenly they arrive.
        const UNEVEN: f64 = 0.008;
        /// Two clocks never run at exactly the same speed, but nearly.
        const DRIFT: f64 = 0.0003;
        let start = self.count;
        self.count += samples as f64;
        let seen = now - self.count / self.rate;
        if now - self.began > 1.0 {
            self.seconds = [f64::MAX, self.seconds[0]];
            self.began = now;
        }
        self.seconds[0] = self.seconds[0].min(seen);
        let truth = self.seconds[0].min(self.seconds[1]);
        let most = samples as f64 / self.rate * DRIFT;
        let base = match self.base {
            Some(b) if (truth - b).abs() < UNEVEN => b + (truth - b).clamp(-most, most),
            _ => truth,
        };
        self.base = Some(base);
        base + start / self.rate
    }
}

/// The delay of a device flutters with every piece it plays. Subtracting one sound from another needs a
/// clock that runs evenly, so only a change that lasts is followed.
#[derive(Default)]
struct Steady {
    mean: Option<f64>,
    used: i64,
}

impl Steady {
    fn follow(&mut self, now: i64) -> i64 {
        const LASTING: f64 = 20_000.0;
        let now = now as f64;
        match &mut self.mean {
            None => (self.mean, self.used) = (Some(now), now as i64),
            Some(m) => {
                *m += (now - *m) * 0.1;
                if (*m - self.used as f64).abs() > LASTING {
                    self.used = *m as i64;
                }
            }
        }
        self.used
    }
}

/// A recording that is running. It stops when dropped.
pub struct Tape {
    pub rx: Receiver<Chunk>,
    pub rate: f64,
    _stream: RecordStream,
    over: Arc<AtomicBool>,
}

impl Drop for Tape {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
    }
}

impl Tape {
    /// As fast as possible, so the first word is not missed.
    pub fn start(device: &Device) -> Result<Self, String> {
        let gone = || {
            t(
                "Perangkat suaranya nggak kebaca.",
                "Could not read the audio device.",
            )
        };
        let name = match device {
            Device::Mic(name) => name.clone(),
            Device::Speaker(name) => sink(name)
                .and_then(|s| s.monitor_source_name)
                .ok_or_else(gone)?,
        };
        let info = source(&name).ok_or_else(gone)?;
        let rate = info.sample_spec.sample_rate;
        let (tx, rx) = channel();
        // How much later than its arrival a sample sounds, in millionths of a second.
        let shift = Arc::new(AtomicI64::new(0));
        let over = Arc::new(AtomicBool::new(false));
        let made = with(|client| {
            let (tx, shift) = (tx.clone(), shift.clone());
            let mut clock = Clock::new(rate.into());
            let mut rest: Vec<u8> = vec![];
            let hear = move |data: &[u8]| {
                rest.extend(data);
                let whole = rest.len() / 4 * 4;
                let samples: Vec<f32> = rest[..whole]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b))
                    .collect();
                rest.drain(..whole);
                if samples.is_empty() {
                    return;
                }
                let at = clock.at(now(), samples.len());
                let at = at + shift.load(Ordering::Relaxed) as f64 / 1e6;
                let _ = tx.send(Chunk { at, samples });
            };
            let how = RecordStreamParams {
                sample_spec: SampleSpec {
                    format: SampleFormat::Float32Le,
                    channels: 1,
                    sample_rate: rate,
                },
                channel_map: ChannelMap::mono(),
                source_index: Some(info.index),
                buffer_attr: BufferAttr {
                    // A hundredth of a second at a time.
                    fragment_size: rate / 100 * 4,
                    ..Default::default()
                },
                flags: StreamFlags {
                    adjust_latency: true,
                    no_move: true,
                    ..Default::default()
                },
                ..Default::default()
            };
            block_on(client.create_record_stream(how, hear))
        });
        let stream = made.map_err(|e| {
            tr!(
                "Perangkat suaranya nolak dibuka ({e}).",
                "The audio device would not open ({e})."
            )
        })?;
        // What the speaker plays is known here before it is heard, and what the microphone hears a
        // moment after. How long that takes can change while it runs. The device is asked, because
        // PulseAudio gives a stream the same sound twice when it is the stream that is asked.
        let (device, stop) = (device.clone(), over.clone());
        std::thread::spawn(move || {
            let mut steady = Steady::default();
            while !stop.load(Ordering::Relaxed) {
                let most = |v: u64| i64::try_from(v).unwrap_or(0).min(2_000_000);
                let now = match &device {
                    Device::Speaker(name) => sink(name).map(|s| most(s.actual_latency)),
                    Device::Mic(name) => source(name).map(|s| -most(s.actual_latency)),
                };
                if let Some(now) = now {
                    shift.store(steady.follow(now), Ordering::Relaxed);
                }
                for _ in 0..4 {
                    if !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        });
        Ok(Self {
            rx,
            rate: rate.into(),
            _stream: stream,
            over,
        })
    }
}

/// A copy of everything that comes out of the default speaker, Joki's own voice included.
pub struct Speaker {
    pub tape: Tape,
    device: Device,
}

impl Speaker {
    pub fn open() -> Result<Self, String> {
        let device =
            default_speaker().ok_or(t("Nggak ada speaker yang kebaca.", "No speaker found."))?;
        Ok(Self {
            tape: Tape::start(&device)?,
            device,
        })
    }

    /// The sample rate changed, so it has to be opened again.
    pub fn changed(&self) -> bool {
        rate(&self.device) != Some(self.tape.rate)
    }
}

/// Every app of the user may listen to it.
pub fn granted() -> Grant {
    Grant::Yes
}

pub fn ask() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunk_knows_when_it_sounded() {
        let mut clock = Clock::new(1000.0);
        // Pieces of 10 ms that arrive up to 30 ms late.
        let late = [0.03, 0.0, 0.02, 0.01, 0.03, 0.0, 0.01];
        let mut at = vec![];
        for (i, late) in late.iter().enumerate() {
            let arrives = 5.0 + 0.01 * (i + 1) as f64 + late;
            at.push(clock.at(arrives, 10));
        }
        // From the first one that came on time, each is where it belongs.
        for (i, at) in at.iter().enumerate().skip(1) {
            assert!((at - (5.0 + 0.01 * i as f64)).abs() < 0.001, "{i} {at}");
        }
        // The server had prepared two seconds and takes most of it back. Soon after that the time is
        // right again.
        let mut clock = Clock::new(1000.0);
        clock.at(5.0, 2000);
        let last = (1..=300)
            .map(|i| clock.at(5.0 + 0.01 * f64::from(i), 10))
            .last();
        assert!(last.is_some_and(|l| (l - 7.99).abs() < 0.001), "{last:?}");
    }

    #[test]
    fn a_fluttering_delay_is_not_followed() {
        let mut s = Steady::default();
        assert_eq!(s.follow(12_000), 12_000);
        for now in [0, 13_000, 4_000, 9_000, 0, 13_000] {
            assert_eq!(s.follow(now), 12_000);
        }
        // Another speaker, a quarter of a second later.
        let last = (0..40).map(|_| s.follow(250_000)).last();
        assert!(
            last.is_some_and(|l| (l - 250_000).abs() < 25_000),
            "{last:?}"
        );
    }

    fn power(all: &[f32]) -> f32 {
        let sum: f32 = all.iter().map(|s| s * s).sum();
        10.0 * (sum / all.len().max(1) as f32 + 1e-12).log10()
    }

    /// Needs the pretend room of `scripts/linux-room.sh`: a speaker that the microphone hears a moment
    /// later, and a second sound that only the microphone hears.
    #[test]
    #[ignore]
    fn the_computer_does_not_hear_itself() {
        let var = |k: &str| std::env::var(k).unwrap();
        ready().unwrap();
        let mic = default_mic().expect("a microphone");
        let speaker = Speaker::open().unwrap();
        assert!(!speaker.changed() && !is_headphones(&speaker.device));
        let tape = Tape::start(&mic).unwrap();
        // A pretend speaker of PulseAudio only gives its sound after two seconds.
        let first = tape.rx.recv_timeout(Duration::from_secs(5));
        first.expect("the microphone is silent");
        // And it needs a while until it runs evenly.
        std::thread::sleep(Duration::from_secs(9));
        let _ = (
            tape.rx.try_iter().count(),
            speaker.tape.rx.try_iter().count(),
        );
        let mut echo = joki_core::Echo::new(tape.rate, speaker.tape.rate).unwrap();
        let play = |file: &str, sink: Option<&str>| {
            let mut c = std::process::Command::new("paplay");
            c.args(sink.map(|s| format!("--device={s}"))).arg(file);
            c.spawn().unwrap()
        };
        let mut story = play(&var("STORY"), None);
        let begun = Instant::now();
        let mut user = None;
        let (mut raw, mut alone, mut both) = (vec![], vec![], vec![]);
        let mut late = vec![];
        while begun.elapsed() < Duration::from_secs(14) {
            let Ok(c) = tape.rx.recv_timeout(Duration::from_millis(500)) else {
                panic!("the microphone went silent");
            };
            for s in speaker.tape.rx.try_iter() {
                late.push(now() - s.at);
                echo.speaker(s.at, &s.samples);
            }
            let clean = echo.clean(c.at, &c.samples);
            match begun.elapsed().as_secs() {
                // The filter learns the room first.
                0..4 => {}
                4..9 => {
                    raw.extend(c.samples);
                    alone.extend(clean.samples);
                }
                _ => {
                    user.get_or_insert_with(|| play(&var("USER_VOICE"), Some(&var("ROOM"))));
                    both.extend(clean.samples);
                }
            }
        }
        let _ = (story.kill(), story.wait(), user.map(|mut u| u.kill()));
        late.sort_by(f64::total_cmp);
        println!(
            "in the room {:.1} dB, after the filter {:.1} dB, with the user {:.1} dB; the speaker's \
             sound is known {:.0} ms before now",
            power(&raw),
            power(&alone),
            power(&both),
            late[late.len() / 2] * 1000.0
        );
        assert!(power(&raw) > -45.0, "the room is deaf");
        assert!(
            power(&alone) < power(&raw) - 20.0,
            "Joki hears the computer"
        );
        assert!(
            power(&both) > power(&alone) + 15.0,
            "Joki does not hear the user"
        );
    }
}
