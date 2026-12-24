//! The microphone and the Mac's sound, straight from Core Audio. Both use the same clock, so the
//! Mac's sound can be subtracted from what the microphone hears.

use crate::os::{Chunk, Grant};
use block2::{DynBlock, RcBlock};
use joki_core::{t, tr};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, ProtocolObject};
use objc2::AnyThread;
use objc2_core_audio::*;
use objc2_core_audio_types::{AudioBufferList, AudioTimeStamp, AudioTimeStampFlags};
use objc2_core_foundation::{CFDictionary, CFString};
use objc2_foundation::{NSArray, NSCopying, NSDictionary, NSNumber, NSString, NSUUID};
use std::ffi::{c_char, c_void, CStr};
use std::ptr::NonNull;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const HEADPHONES: u32 = u32::from_be_bytes(*b"hdpn");

type Object = AudioObjectID;
/// A microphone or a speaker.
#[derive(Clone, PartialEq)]
pub struct Device(Object);
type OnSound = dyn Fn(
    NonNull<AudioTimeStamp>,
    NonNull<AudioBufferList>,
    NonNull<AudioTimeStamp>,
    NonNull<AudioBufferList>,
    NonNull<AudioTimeStamp>,
);

fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// Reads a property that holds a single simple value.
fn property<T: Default>(object: Object, selector: u32, scope: u32) -> Option<T> {
    let (mut at, mut size) = (address(selector, scope), size_of::<T>() as u32);
    let mut out = T::default();
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut at),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut out).cast(),
        )
    };
    (status == 0).then_some(out)
}

fn default_device(selector: u32) -> Option<Object> {
    let system = kAudioObjectSystemObject as Object;
    property(system, selector, kAudioObjectPropertyScopeGlobal).filter(|d| *d != 0)
}

/// Sound can be recorded. The permission is asked separately.
pub fn ready() -> Result<(), String> {
    Ok(())
}

/// The one the user picked in the system.
pub fn default_mic() -> Option<Device> {
    default_device(kAudioHardwarePropertyDefaultInputDevice).map(Device)
}

pub fn default_speaker() -> Option<Device> {
    default_device(kAudioHardwarePropertyDefaultOutputDevice).map(Device)
}

pub fn rate(device: &Device) -> Option<f64> {
    let nominal = kAudioDevicePropertyNominalSampleRate;
    property(device.0, nominal, kAudioObjectPropertyScopeGlobal).filter(|r| *r > 0.0)
}

/// Through the headphone jack, the sound will not reach the microphone.
pub fn is_headphones(device: &Device) -> bool {
    let source = kAudioDevicePropertyDataSource;
    property::<u32>(device.0, source, kAudioObjectPropertyScopeOutput) == Some(HEADPHONES)
}

/// The same clock as the one in each recorded chunk, in seconds.
pub fn now() -> f64 {
    unsafe { AudioConvertHostTimeToNanos(AudioGetCurrentHostTime()) as f64 / 1e9 }
}

/// A recording that is running on one device. It stops when dropped.
pub struct Tape {
    device: Object,
    id: AudioDeviceIOProcID,
    _block: RcBlock<OnSound>,
    pub rx: Receiver<Chunk>,
    pub rate: f64,
}
// Core Audio may be called from any thread, and the block is only held.
unsafe impl Send for Tape {}

impl Tape {
    pub fn start(device: &Device) -> Result<Self, String> {
        let rate = rate(device).ok_or(t(
            "Perangkat suaranya nggak kebaca.",
            "Could not read the audio device.",
        ))?;
        let device = device.0;
        let (tx, rx) = channel();
        let block: RcBlock<OnSound> = RcBlock::new(
            move |now: NonNull<AudioTimeStamp>,
                  input: NonNull<AudioBufferList>,
                  taken: NonNull<AudioTimeStamp>,
                  _: NonNull<AudioBufferList>,
                  _: NonNull<AudioTimeStamp>| {
                let (now, taken) = unsafe { (now.as_ref(), taken.as_ref()) };
                let known = |t: &AudioTimeStamp| {
                    t.mFlags.contains(AudioTimeStampFlags::HostTimeValid) && t.mHostTime != 0
                };
                let at = if known(taken) { taken } else { now };
                let at = unsafe { AudioConvertHostTimeToNanos(at.mHostTime) } as f64 / 1e9;
                let samples = unsafe { first_channel(input) };
                if !samples.is_empty() {
                    let _ = tx.send(Chunk { at, samples });
                }
            },
        );
        let mut id: AudioDeviceIOProcID = None;
        let raw: *const DynBlock<OnSound> = &*block;
        let status = unsafe {
            AudioDeviceCreateIOProcIDWithBlock(NonNull::from(&mut id), device, None, raw.cast_mut())
        };
        if status != 0 || id.is_none() {
            return Err(tr!(
                "Perangkat suaranya nolak dibuka ({status}).",
                "The audio device would not open ({status})."
            ));
        }
        let this = Self {
            device,
            id,
            _block: block,
            rx,
            rate,
        };
        match unsafe { AudioDeviceStart(device, id) } {
            0 => Ok(this),
            e => Err(tr!(
                "Perangkat suaranya gagal nyala ({e}).",
                "The audio device would not start ({e})."
            )),
        }
    }
}

impl Drop for Tape {
    fn drop(&mut self) {
        unsafe {
            AudioDeviceStop(self.device, self.id);
            AudioDeviceDestroyIOProcID(self.device, self.id);
        }
    }
}

/// The samples of the first channel. Core Audio always gives 32-bit float here.
unsafe fn first_channel(list: NonNull<AudioBufferList>) -> Vec<f32> {
    let list = list.as_ref();
    let b = &list.mBuffers[0];
    if list.mNumberBuffers == 0 || b.mData.is_null() || b.mNumberChannels == 0 {
        return vec![];
    }
    let all = std::slice::from_raw_parts(b.mData.cast::<f32>(), b.mDataByteSize as usize / 4);
    all.iter()
        .step_by(b.mNumberChannels as usize)
        .copied()
        .collect()
}

fn symbol(name: &CStr) -> Option<NonNull<c_void>> {
    extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    const DEFAULT: *mut c_void = -2isize as *mut c_void;
    NonNull::new(unsafe { dlsym(DEFAULT, name.as_ptr()) })
}

/// A copy of all the sound coming out of the speaker, without changing what you hear. It exists
/// only from macOS 14.2, so the function is looked up at runtime so that Joki still opens on older
/// versions.
pub struct Speaker {
    pub tape: Tape,
    parts: Parts,
}

/// The tap and its aggregate device. Torn down after the recording stops.
struct Parts {
    device: Object,
    tap: Object,
}

impl Speaker {
    pub fn open() -> Result<Self, String> {
        type Create = unsafe extern "C-unwind" fn(&CATapDescription, *mut Object) -> i32;
        let create = symbol(c"AudioHardwareCreateProcessTap")
            .filter(|_| AnyClass::get(c"CATapDescription").is_some())
            .ok_or(t(
                "macOS ini belum bisa ngasih tahu suara laptopnya.",
                "This macOS cannot provide the laptop audio yet.",
            ))?;
        let create: Create = unsafe { std::mem::transmute(create) };
        let mut this = Parts { device: 0, tap: 0 };
        unsafe {
            // Joki's own sound must also be removed, so nothing is excluded.
            let what = CATapDescription::initMonoGlobalTapButExcludeProcesses(
                CATapDescription::alloc(),
                &NSArray::from_retained_slice(&stand_in()),
            );
            what.setName(&NSString::from_str("Joki"));
            what.setPrivate(true);
            let status = create(&what, &mut this.tap);
            if status != 0 || this.tap == 0 {
                return Err(tr!(
                    "Suara laptopnya nggak bisa dibaca ({status}).",
                    "Could not read system audio ({status})."
                ));
            }
            let tap = dictionary(&[
                (kAudioSubTapUIDKey, &what.UUID().UUIDString()),
                (kAudioSubTapDriftCompensationKey, &NSNumber::new_bool(true)),
            ]);
            let all = dictionary(&[
                (kAudioAggregateDeviceNameKey, &NSString::from_str("Joki")),
                (kAudioAggregateDeviceUIDKey, &NSUUID::new().UUIDString()),
                (
                    kAudioAggregateDeviceTapListKey,
                    &NSArray::from_slice(&[&*tap]),
                ),
                (
                    kAudioAggregateDeviceTapAutoStartKey,
                    &NSNumber::new_bool(false),
                ),
                (kAudioAggregateDeviceIsPrivateKey, &NSNumber::new_bool(true)),
            ]);
            // NSDictionary and CFDictionary are the same object.
            let all: &CFDictionary = &*Retained::as_ptr(&all).cast();
            let status = AudioHardwareCreateAggregateDevice(all, NonNull::from(&mut this.device));
            if status != 0 || this.device == 0 {
                return Err(tr!(
                    "Suara laptopnya nggak bisa disambung ({status}).",
                    "Could not connect to the laptop audio ({status})."
                ));
            }
        }
        // The aggregate device needs a moment before it is ready.
        for _ in 0..40 {
            if rate(&Device(this.device)).is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        Ok(Self {
            tape: Tape::start(&Device(this.device))?,
            parts: this,
        })
    }

    /// The sample rate changed, so it has to be reopened.
    pub fn changed(&self) -> bool {
        rate(&Device(self.parts.device)) != Some(self.tape.rate)
    }
}

impl Drop for Parts {
    fn drop(&mut self) {
        unsafe {
            if self.device != 0 {
                AudioHardwareDestroyAggregateDevice(self.device);
            }
            if let Some(f) = symbol(c"AudioHardwareDestroyProcessTap").filter(|_| self.tap != 0) {
                type Destroy = unsafe extern "C-unwind" fn(Object) -> i32;
                std::mem::transmute::<NonNull<c_void>, Destroy>(f)(self.tap);
            }
        }
    }
}

/// On the test machine, the "user" voice is played by a process on that same Mac. Without this the
/// voice would be taken for the Mac's sound. The process number is given through
/// `JOKI_FAKE_USER`, only in CI.
fn stand_in() -> Vec<Retained<NSNumber>> {
    let pid = std::env::var("JOKI_FAKE_USER").ok();
    let Some(pid) = pid.and_then(|p| p.parse::<i32>().ok()) else {
        return vec![];
    };
    let mut at = address(
        kAudioHardwarePropertyTranslatePIDToProcessObject,
        kAudioObjectPropertyScopeGlobal,
    );
    let (mut out, mut size): (Object, u32) = (0, size_of::<Object>() as u32);
    let status = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject as Object,
            NonNull::from(&mut at),
            size_of::<i32>() as u32,
            std::ptr::from_ref(&pid).cast(),
            NonNull::from(&mut size),
            NonNull::from(&mut out).cast(),
        )
    };
    crate::log::write(&format!("fake user {pid}: object {out}, status {status}"));
    match out {
        0 => vec![],
        o => vec![NSNumber::new_u32(o)],
    }
}

fn dictionary(pairs: &[(&CStr, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<_> = pairs
        .iter()
        .map(|(k, _)| NSString::from_str(&k.to_string_lossy()))
        .collect();
    let keys: Vec<&ProtocolObject<dyn NSCopying>> = keys
        .iter()
        .map(|k| ProtocolObject::from_ref(&**k))
        .collect();
    let values: Vec<&AnyObject> = pairs.iter().map(|(_, v)| *v).collect();
    let all: Retained<NSDictionary<AnyObject, AnyObject>> = unsafe {
        NSDictionary::dictionaryWithObjects_forKeys(
            &NSArray::from_slice(&values),
            &NSArray::from_slice(&keys),
        )
    };
    unsafe { Retained::cast_unchecked(all) }
}

/// Apple has no official function for checking this permission. If this private one ever
/// disappears, assume it is allowed: macOS still asks by itself when the sound is first read.
fn tcc(name: &CStr) -> Option<NonNull<c_void>> {
    extern "C" {
        fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    }
    let path = c"/System/Library/PrivateFrameworks/TCC.framework/TCC";
    unsafe { dlopen(path.as_ptr(), 2) };
    symbol(name)
}

const SERVICE: &str = "kTCCServiceAudioCapture";

pub fn granted() -> Grant {
    type Preflight = unsafe extern "C" fn(&CFString, *const c_void) -> i32;
    let Some(f) = tcc(c"TCCAccessPreflight") else {
        return Grant::Yes;
    };
    let ask: Preflight = unsafe { std::mem::transmute(f) };
    match unsafe { ask(&CFString::from_static_str(SERVICE), std::ptr::null()) } {
        0 => Grant::Yes,
        1 => Grant::No,
        _ => Grant::Unasked,
    }
}

/// Shows the permission question and waits for the answer. Must not be called from the main thread.
pub fn ask() -> bool {
    type Request = unsafe extern "C" fn(&CFString, *const c_void, &DynBlock<dyn Fn(u8)>);
    let Some(f) = tcc(c"TCCAccessRequest") else {
        return true;
    };
    let request: Request = unsafe { std::mem::transmute(f) };
    let (tx, rx) = channel();
    let done = RcBlock::new(move |yes: u8| {
        let _ = tx.send(yes != 0);
    });
    unsafe { request(&CFString::from_static_str(SERVICE), std::ptr::null(), &done) };
    rx.recv_timeout(Duration::from_secs(120)).unwrap_or(false)
}
