//! Mikrofon dan suara laptop, langsung dari Core Audio. Dua-duanya pakai jam yang sama,
//! jadi suara laptop bisa dikurangi dari yang kedengeran mikrofon.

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

/// Satu potong suara mono, dan kapan bunyinya dalam detik.
pub struct Chunk {
    pub at: f64,
    pub samples: Vec<f32>,
}

const HEADPHONES: u32 = u32::from_be_bytes(*b"hdpn");

type Object = AudioObjectID;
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

/// Baca properti yang isinya satu nilai sederhana.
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

pub fn default_mic() -> Option<Object> {
    default_device(kAudioHardwarePropertyDefaultInputDevice)
}

pub fn default_speaker() -> Option<Object> {
    default_device(kAudioHardwarePropertyDefaultOutputDevice)
}

pub fn rate(device: Object) -> Option<f64> {
    let nominal = kAudioDevicePropertyNominalSampleRate;
    property(device, nominal, kAudioObjectPropertyScopeGlobal).filter(|r| *r > 0.0)
}

/// Lewat colokan headphone, suaranya nggak bakal sampai ke mikrofon.
pub fn is_headphones(device: Object) -> bool {
    let source = kAudioDevicePropertyDataSource;
    property::<u32>(device, source, kAudioObjectPropertyScopeOutput) == Some(HEADPHONES)
}

/// Jam yang sama dengan jam di tiap potongan rekaman, dalam detik.
pub fn now() -> f64 {
    unsafe { AudioConvertHostTimeToNanos(AudioGetCurrentHostTime()) as f64 / 1e9 }
}

/// Rekaman yang lagi jalan di satu perangkat. Berhenti waktu dilepas.
pub struct Tape {
    device: Object,
    id: AudioDeviceIOProcID,
    _block: RcBlock<OnSound>,
    pub rx: Receiver<Chunk>,
    pub rate: f64,
}
// Core Audio boleh dipanggil dari thread mana pun, dan block-nya cuma dipegang.
unsafe impl Send for Tape {}

impl Tape {
    pub fn start(device: Object) -> Result<Self, String> {
        let rate = rate(device).ok_or(t(
            "Perangkat suaranya nggak kebaca.",
            "Could not read the audio device.",
        ))?;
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

/// Sampel channel pertama. Core Audio selalu ngasih float 32-bit di sini.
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

/// Salinan semua suara yang keluar dari speaker, tanpa mengubah yang kamu dengar.
/// Baru ada di macOS 14.2, jadi fungsinya dicari saat jalan supaya Joki tetap kebuka di yang lama.
pub struct Speaker {
    pub tape: Tape,
    parts: Parts,
}

/// Tap dan perangkat gabungannya. Dibongkar setelah rekamannya berhenti.
struct Parts {
    device: Object,
    tap: Object,
}

impl Speaker {
    pub fn open() -> Result<Self, String> {
        type Create = unsafe extern "C-unwind" fn(&CATapDescription, *mut Object) -> i32;
        let create = symbol(c"AudioHardwareCreateProcessTap")
            .filter(|_| AnyClass::get(c"CATapDescription").is_some())
            .ok_or("macOS ini belum bisa ngasih tahu suara laptopnya.")?;
        let create: Create = unsafe { std::mem::transmute(create) };
        let mut this = Parts { device: 0, tap: 0 };
        unsafe {
            // Suara Joki sendiri juga harus kebuang, jadi nggak ada yang dikecualikan.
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
            // NSDictionary dan CFDictionary itu objek yang sama.
            let all: &CFDictionary = &*Retained::as_ptr(&all).cast();
            let status = AudioHardwareCreateAggregateDevice(all, NonNull::from(&mut this.device));
            if status != 0 || this.device == 0 {
                return Err(format!("Suara laptopnya nggak bisa disambung ({status})."));
            }
        }
        // Perangkat gabungannya butuh waktu sebentar sampai siap.
        for _ in 0..40 {
            if rate(this.device).is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        Ok(Self {
            tape: Tape::start(this.device)?,
            parts: this,
        })
    }

    /// Kecepatan sampelnya ganti, jadi harus dibuka ulang.
    pub fn changed(&self) -> bool {
        rate(self.parts.device) != Some(self.tape.rate)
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

/// Di mesin tes, suara "user" diputar oleh satu proses di laptop itu juga. Tanpa ini suaranya
/// dikira suara laptop. Nomor prosesnya dikasih lewat `JOKI_USER_TIRUAN`, cuma di CI.
fn stand_in() -> Vec<Retained<NSNumber>> {
    let pid = std::env::var("JOKI_USER_TIRUAN").ok();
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
    crate::log::write(&format!("user tiruan {pid}: objek {out}, status {status}"));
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

/// Izin dengerin suara laptop.
#[derive(Clone, Copy, PartialEq)]
pub enum Grant {
    Yes,
    No,
    /// Belum pernah ditanya.
    Unasked,
}

/// Apple nggak punya fungsi resmi buat ngecek izin ini. Kalau yang privat ini suatu saat hilang,
/// anggap saja boleh: macOS tetap nanya sendiri waktu suaranya pertama kali dibaca.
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

/// Munculin pertanyaan izinnya dan tunggu jawabannya. Jangan dipanggil dari main thread.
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
