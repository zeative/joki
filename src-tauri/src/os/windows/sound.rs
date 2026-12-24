//! The microphone, and what the speaker plays, through WASAPI. Windows stamps both with the same
//! clock, so the second can be subtracted from what the microphone hears.

use super::{access, ready_for_com};
use crate::os::{Chunk, Grant};
use joki_core::{t, tr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use windows::core::{implement, Interface, Ref, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, ActivateAudioInterfaceAsync, EDataFlow, Headphones, Headset,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
    IAudioRenderClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    PKEY_AudioEndpoint_FormFactor, PKEY_AudioEngine_DeviceFormat, AUDCLNT_BUFFERFLAGS_SILENT,
    AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, BLOB, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;

/// The driver decides how much comes at a time, usually 10 ms. This is how much it may hold back, in
/// units of 100 nanoseconds.
const HOLDS: i64 = 200 * 10_000;
/// Nothing that a driver does while it opens may take longer.
const PATIENCE: Duration = Duration::from_secs(5);

/// A microphone or a speaker, by the id that Windows gives it.
#[derive(Clone, PartialEq)]
pub struct Device(String);

fn find(device: &Device) -> windows::core::Result<IMMDevice> {
    let id = super::wide(&device.0);
    unsafe { all()?.GetDevice(PCWSTR(id.as_ptr())) }
}

fn all() -> windows::core::Result<IMMDeviceEnumerator> {
    ready_for_com();
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn default_device(flow: EDataFlow) -> Option<Device> {
    let id: PWSTR = unsafe {
        all()
            .ok()?
            .GetDefaultAudioEndpoint(flow, eConsole)
            .ok()?
            .GetId()
    }
    .ok()?;
    let name = unsafe { id.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(id.0.cast())) };
    name.map(Device)
}

fn unreadable() -> String {
    t(
        "Perangkat suaranya nggak kebaca.",
        "Could not read the audio device.",
    )
    .into()
}

fn denied() -> String {
    t(
        "Mic belum diizinkan. Buka Permissions di Joki.",
        "Microphone access is off. Open Permissions in Joki.",
    )
    .into()
}

/// The switch for the microphone in the settings of Windows holds for every app that was not
/// installed from the Store.
pub fn ready() -> Result<(), String> {
    match access::microphone_denied() {
        true => Err(denied()),
        false => Ok(()),
    }
}

/// The one the user picked in Windows.
pub fn default_mic() -> Option<Device> {
    default_device(eCapture)
}

pub fn default_speaker() -> Option<Device> {
    default_device(eRender)
}

/// Samples per second, as the user can set it in Windows.
pub fn rate(device: &Device) -> Option<f64> {
    let device = find(device).ok()?;
    let known = unsafe {
        let all = device.OpenPropertyStore(STGM_READ).ok();
        all.and_then(|a| a.GetValue(&PKEY_AudioEngine_DeviceFormat).ok())
    };
    // The value is the usual description of a sound, as a piece of memory.
    let known = known.and_then(|v| unsafe {
        let raw = &v.Anonymous.Anonymous.Anonymous.blob;
        let long = raw.cbSize as usize >= size_of::<WAVEFORMATEX>();
        (long && !raw.pBlobData.is_null()).then(|| {
            raw.pBlobData
                .cast::<WAVEFORMATEX>()
                .read_unaligned()
                .nSamplesPerSec
        })
    });
    let rate = known.or_else(|| Some(Format::of(&open(&device).ok()?).ok()?.rate));
    rate.filter(|r| *r > 0).map(f64::from)
}

/// What it plays cannot be heard by the microphone.
pub fn is_headphones(device: &Device) -> bool {
    let kind = || unsafe {
        let all = find(device).ok()?.OpenPropertyStore(STGM_READ).ok()?;
        u32::try_from(&all.GetValue(&PKEY_AudioEndpoint_FormFactor).ok()?).ok()
    };
    kind().is_some_and(|k| [Headphones.0 as u32, Headset.0 as u32].contains(&k))
}

/// The clock that Windows stamps the sound with, in seconds.
pub fn now() -> f64 {
    static PER_SECOND: OnceLock<f64> = OnceLock::new();
    let per_second = PER_SECOND.get_or_init(|| {
        let mut n = 0;
        let _ = unsafe { QueryPerformanceFrequency(&mut n) };
        n.max(1) as f64
    });
    let mut n = 0;
    let _ = unsafe { QueryPerformanceCounter(&mut n) };
    n as f64 / per_second
}

fn open(device: &IMMDevice) -> windows::core::Result<IAudioClient> {
    unsafe { device.Activate(CLSCTX_ALL, None) }
}

/// The form in which Windows mixes all sound on that device. It is always made of 32-bit floats.
struct Format {
    raw: *mut WAVEFORMATEX,
    rate: u32,
    channels: usize,
}

impl Format {
    fn of(client: &IAudioClient) -> windows::core::Result<Self> {
        let raw = unsafe { client.GetMixFormat() }?;
        let f = unsafe { raw.read_unaligned() };
        Ok(Self {
            raw,
            rate: f.nSamplesPerSec,
            channels: usize::from(f.nChannels.max(1)),
        })
    }
}

impl Drop for Format {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.raw.cast())) };
    }
}

/// In words for the user.
fn trouble(e: &windows::core::Error) -> String {
    if e.code() == E_ACCESSDENIED {
        return denied();
    }
    let status = format!("0x{:08x}", e.code().0);
    tr!(
        "Perangkat suaranya nolak dibuka ({status}).",
        "The audio device would not open ({status})."
    )
}

/// Windows says when a sound comes out of the speaker and when it reaches the microphone, but both can be
/// off by some milliseconds, differently every time. If the microphone then seems to hear something before
/// it was played, the echo of it is not recognised, so what is played counts from this many seconds earlier.
const AHEAD: f64 = 0.02;

/// A recording that is running, first channel only. It stops when dropped.
pub struct Tape {
    pub rx: Receiver<Chunk>,
    pub rate: f64,
    stop: Arc<AtomicBool>,
}

impl Drop for Tape {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Tape {
    pub fn start(device: &Device) -> Result<Self, String> {
        Self::open(device, false)
    }

    /// `played`: record what this speaker plays instead of what a microphone hears.
    fn open(device: &Device, played: bool) -> Result<Self, String> {
        let (tx, rx) = channel();
        let (tell, told) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (device, stopped) = (device.clone(), stop.clone());
        // Everything that belongs to the recording stays on its own thread.
        std::thread::spawn(move || {
            let _alert = super::about::Alert::new();
            let machine = match Machine::start(&device, played) {
                Ok(m) => m,
                Err(e) => return drop(tell.send(Err(trouble(&e)))),
            };
            if tell.send(Ok(f64::from(machine.format.rate))).is_err() {
                return;
            }
            while !stopped.load(Ordering::Relaxed) {
                // It ends by itself when the device is unplugged, and then `rx` tells so.
                if machine.turn(&tx).is_err() {
                    break;
                }
            }
        });
        let rate = told
            .recv_timeout(PATIENCE)
            .unwrap_or_else(|_| Err(unreadable()))?;
        Ok(Self { rx, rate, stop })
    }
}

/// The running recording, on the thread that made it.
struct Machine {
    client: IAudioClient,
    sound: IAudioCaptureClient,
    format: Format,
    /// Set by Windows as soon as there is something new.
    new: HANDLE,
    /// Windows only hands over what a speaker plays while it plays something, so silence is played.
    silence: Option<(IAudioClient, IAudioRenderClient, u32)>,
}

impl Machine {
    fn start(device: &Device, played: bool) -> windows::core::Result<Self> {
        let device = find(device)?;
        unsafe {
            let silence = match played {
                true => Some(silence(&device)?),
                false => None,
            };
            let (client, format) = match played.then(stand_in).flatten() {
                Some(pid) => (without(pid)?, Format::of(&open(&device)?)?),
                None => {
                    let client = open(&device)?;
                    let format = Format::of(&client)?;
                    (client, format)
                }
            };
            let flags = match played {
                true => AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                false => AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, HOLDS, 0, format.raw, None)?;
            let new = CreateEventW(None, false, false, None)?;
            let this = Self {
                sound: client.GetService()?,
                client,
                format,
                new,
                silence,
            };
            this.client.SetEventHandle(new)?;
            this.client.Start()?;
            Ok(this)
        }
    }

    /// Waits for a moment, and hands over everything that came in.
    fn turn(&self, to: &Sender<Chunk>) -> windows::core::Result<()> {
        unsafe { WaitForSingleObject(self.new, 20) };
        if let Some((client, out, size)) = &self.silence {
            unsafe {
                let left = size - client.GetCurrentPadding()?;
                if left > 0 {
                    out.GetBuffer(left)?;
                    out.ReleaseBuffer(left, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
                }
            }
        }
        while unsafe { self.sound.GetNextPacketSize() }? > 0 {
            let (mut raw, mut frames, mut flags, mut at) = (std::ptr::null_mut(), 0, 0, 0);
            let samples = unsafe {
                self.sound
                    .GetBuffer(&mut raw, &mut frames, &mut flags, None, Some(&mut at))?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let samples = match silent || raw.is_null() {
                    true => vec![0.0; frames as usize],
                    false => {
                        let all = frames as usize * self.format.channels;
                        let all = std::slice::from_raw_parts(raw.cast::<f32>(), all);
                        all.iter().step_by(self.format.channels).copied().collect()
                    }
                };
                self.sound.ReleaseBuffer(frames)?;
                samples
            };
            let lost = flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0;
            let at = match lost || at == 0 {
                // It ended just now.
                true => now() - f64::from(frames) / f64::from(self.format.rate),
                false => at as f64 / 1e7,
            };
            let at = at - if self.silence.is_some() { AHEAD } else { 0.0 };
            if !samples.is_empty() && to.send(Chunk { at, samples }).is_err() {
                break;
            }
        }
        Ok(())
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            if let Some((client, ..)) = &self.silence {
                let _ = client.Stop();
            }
            let _ = CloseHandle(self.new);
        }
    }
}

/// On the test machine, the "user" is a program on that same computer. Without this its voice would be
/// taken for the sound of the computer. The process number is given through `JOKI_FAKE_USER`, only in CI.
fn stand_in() -> Option<u32> {
    std::env::var("JOKI_FAKE_USER").ok()?.parse().ok()
}

/// What the computer plays, except for that program.
fn without(pid: u32) -> windows::core::Result<IAudioClient> {
    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Told(Sender<()>);
    impl IActivateAudioInterfaceCompletionHandler_Impl for Told_Impl {
        fn ActivateCompleted(
            &self,
            _: Ref<IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            let _ = self.0.send(());
            Ok(())
        }
    }
    let which = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    let mut asked = PROPVARIANT::default();
    let (tx, rx) = channel();
    unsafe {
        let inner = &mut *asked.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: size_of_val(&which) as u32,
            pBlobData: (&raw const which).cast_mut().cast(),
        };
        let path = VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK;
        let told: IActivateAudioInterfaceCompletionHandler = Told(tx).into();
        let work = ActivateAudioInterfaceAsync(path, &IAudioClient::IID, Some(&asked), &told);
        // It points to memory of this function, so nobody may give it back to Windows.
        std::mem::forget(asked);
        let work = work?;
        let _ = rx.recv_timeout(PATIENCE);
        let (mut how, mut client) = (HRESULT(0), None);
        work.GetActivateResult(&mut how, &mut client)?;
        how.ok()?;
        client.ok_or(windows::core::Error::empty())?.cast()
    }
}

/// Plays nothing on that speaker, for as long as it is kept filled.
unsafe fn silence(
    device: &IMMDevice,
) -> windows::core::Result<(IAudioClient, IAudioRenderClient, u32)> {
    let client = open(device)?;
    let format = Format::of(&client)?;
    client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, HOLDS, 0, format.raw, None)?;
    let (size, out) = (
        client.GetBufferSize()?,
        client.GetService::<IAudioRenderClient>()?,
    );
    out.GetBuffer(size)?;
    out.ReleaseBuffer(size, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
    client.Start()?;
    Ok((client, out, size))
}

/// A copy of everything that comes out of the default speaker, Joki's own voice included.
pub struct Speaker {
    device: Device,
    pub tape: Tape,
}

impl Speaker {
    pub fn open() -> Result<Self, String> {
        let device = default_speaker().ok_or_else(unreadable)?;
        let tape = Tape::open(&device, true)?;
        Ok(Self { device, tape })
    }

    /// The sample rate changed, so it has to be opened again.
    pub fn changed(&self) -> bool {
        rate(&self.device).is_some_and(|r| r != self.tape.rate)
    }
}

/// Windows lets every app hear what the computer plays.
pub fn granted() -> Grant {
    Grant::Yes
}

pub fn ask() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::voice;
    use joki_core::{Cancel, Echo};

    /// Joki speaks, the microphone hears it, and it is recognised as Joki's own voice. Needs a microphone
    /// that hears the speaker, for example a virtual cable: `cargo test -- --ignored own_voice`.
    #[test]
    #[ignore]
    fn joki_does_not_hear_its_own_voice() {
        const STEP: f64 = 0.01;
        let (mic, speaker) = (default_mic().expect("a microphone"), default_speaker());
        let speaker = speaker.expect("a speaker");
        println!("microphone {:?}, speaker {:?}", rate(&mic), rate(&speaker));
        println!("headphones: {}", is_headphones(&speaker));
        let begun = now();
        let heard = Tape::start(&mic).unwrap();
        println!(
            "the microphone was on after {:.0} ms",
            (now() - begun) * 1000.0
        );
        let played = Speaker::open().unwrap();
        assert!(!played.changed());
        let mut echo = Echo::new(heard.rate, played.tape.rate).expect("a rate that works");
        let text = "Halo, ini Joki. Sekarang aku ngomong agak panjang, biar kedengeran jelas di mikrofon, \
                    terus dicek apakah suaraku sendiri dikenalin.";
        let sound = voice::render(text, "", 1.0, &Cancel::default()).unwrap();
        let player = voice::Player::start(&sound, 1.0).expect("it plays");
        let begun = now();
        // How loud it was in each hundredth of a second, on both sides.
        let (mut mic_loud, mut speaker_loud) = (vec![0.0f32; 1500], vec![0.0f32; 1500]);
        let note = |loud: &mut Vec<f32>, c: &Chunk, rate: f64| {
            for (i, s) in c.samples.iter().enumerate() {
                let slot = (c.at + i as f64 / rate - begun) / STEP;
                if let Some(l) = loud.get_mut(slot.max(0.0) as usize).filter(|_| slot >= 0.0) {
                    *l = l.max(s.abs());
                }
            }
        };
        let (mut frames, mut users) = (0, 0);
        let long = player.seconds().min(12.0) + 1.0;
        while now() - begun < long {
            let Ok(c) = heard.rx.recv_timeout(Duration::from_millis(200)) else {
                panic!("the microphone went silent");
            };
            for s in played.tape.rx.try_iter() {
                note(&mut speaker_loud, &s, played.tape.rate);
                echo.speaker(s.at, &s.samples);
            }
            note(&mut mic_loud, &c, heard.rate);
            let clean = echo.clean(c.at, &c.samples);
            // It needs a moment to learn the room.
            if now() - begun > 2.0 {
                frames += 1;
                users += usize::from(clean.level > 0.0);
            }
        }
        let same = |shift: i32| -> f32 {
            let at = |i: usize| {
                i.checked_add_signed(shift as isize)
                    .and_then(|i| mic_loud.get(i))
            };
            let all = speaker_loud.iter().enumerate();
            all.map(|(i, s)| s * at(i).copied().unwrap_or(0.0)).sum()
        };
        let shift = (-30..60)
            .max_by(|a, b| same(*a).total_cmp(&same(*b)))
            .unwrap();
        let most = |l: &[f32]| l.iter().fold(0.0f32, |m, s| m.max(*s));
        println!(
            "speaker {:.2}, microphone {:.2}, {} ms later, {users} of {frames} taken for the user",
            most(&speaker_loud),
            most(&mic_loud),
            shift * 10
        );
        assert!(most(&speaker_loud) > 0.02 && most(&mic_loud) > 0.02);
        assert!((-2..30).contains(&shift), "the two clocks do not agree");
        assert!(users * 20 < frames, "Joki takes its own voice for the user");
        drop(player);
        // Also while nothing plays, or it would be unknown whether the speaker is only late.
        std::thread::sleep(Duration::from_millis(300));
        let quiet = played
            .tape
            .rx
            .try_iter()
            .last()
            .expect("silence is handed over too");
        assert!(now() - quiet.at < 0.2);
    }
}
