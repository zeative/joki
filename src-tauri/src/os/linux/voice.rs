//! The voice that Linux desktops have for their screen reader, eSpeak NG. It sounds like a machine, but it
//! is there without a key and knows more than a hundred languages.

use joki_core::{spoken, t, Cancel};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::sync::{Mutex, MutexGuard, OnceLock};

pub use crate::os::plain::player::{aloud, Player};

type Callback = extern "C" fn(*mut i16, c_int, *mut c_void) -> c_int;

/// The functions of the library that are needed here.
struct Library {
    initialize: unsafe extern "C" fn(c_int, c_int, *const c_char, c_int) -> c_int,
    callback: unsafe extern "C" fn(Callback),
    parameter: unsafe extern "C" fn(c_int, c_int, c_int) -> c_int,
    voice: unsafe extern "C" fn(*const c_char) -> c_int,
    voices: unsafe extern "C" fn(*mut c_void) -> *const *const Entry,
    #[allow(clippy::type_complexity)]
    synth: unsafe extern "C" fn(
        *const c_void,
        usize,
        c_uint,
        c_int,
        c_uint,
        c_uint,
        *mut c_uint,
        *mut c_void,
    ) -> c_int,
}

/// The start of what the library tells about a voice.
#[repr(C)]
struct Entry {
    name: *const c_char,
    /// A number for how well it knows the language, the language, and that again for others.
    languages: *const c_char,
}

fn none() -> String {
    t(
        "Suara bawaannya nggak ada. Pasang espeak-ng, atau pilih suara lain di Models.",
        "There is no built-in voice. Install espeak-ng, or choose another voice in Models.",
    )
    .into()
}

/// The library, and how many samples per second it makes. It can only do one thing at a time.
fn library() -> Option<MutexGuard<'static, (Library, u32)>> {
    static KEPT: OnceLock<Option<Mutex<(Library, u32)>>> = OnceLock::new();
    let kept = KEPT.get_or_init(|| {
        let names = [c"libespeak-ng.so.1", c"libespeak.so.1"];
        // SAFETY: opens a library of the system, which has these functions since its first version.
        unsafe {
            let open = |n: &CStr| libc::dlopen(n.as_ptr(), libc::RTLD_NOW);
            let all = names.iter().map(|n| open(n)).find(|l| !l.is_null())?;
            macro_rules! function {
                ($name:literal) => {{
                    let f = libc::dlsym(all, $name.as_ptr());
                    if f.is_null() {
                        return None;
                    }
                    std::mem::transmute(f)
                }};
            }
            let library = Library {
                initialize: function!(c"espeak_Initialize"),
                callback: function!(c"espeak_SetSynthCallback"),
                parameter: function!(c"espeak_SetParameter"),
                voice: function!(c"espeak_SetVoiceByName"),
                voices: function!(c"espeak_ListVoices"),
                synth: function!(c"espeak_Synth"),
            };
            /// The sound comes back, and nothing is played.
            const SYNCHRONOUS: c_int = 2;
            /// Without its data it says so, and does not end the whole app.
            const STAY: c_int = 0x8000;
            let rate = (library.initialize)(SYNCHRONOUS, 0, std::ptr::null(), STAY);
            let rate = u32::try_from(rate).ok().filter(|r| *r > 0)?;
            (library.callback)(collect);
            Some(Mutex::new((library, rate)))
        }
    });
    Some(kept.as_ref()?.lock().unwrap_or_else(|e| e.into_inner()))
}

/// What the library has said so far, and whether it should stop.
static SAID: Mutex<(Vec<i16>, Option<Cancel>)> = Mutex::new((vec![], None));

fn said() -> MutexGuard<'static, (Vec<i16>, Option<Cancel>)> {
    SAID.lock().unwrap_or_else(|e| e.into_inner())
}

/// Called by the library with every piece of sound. Another answer than zero makes it stop.
extern "C" fn collect(sound: *mut i16, many: c_int, _: *mut c_void) -> c_int {
    let mut said = said();
    if !sound.is_null() && many > 0 {
        // SAFETY: the library says how many there are.
        let new = unsafe { std::slice::from_raw_parts(sound, many as usize) };
        said.0.extend(new);
    }
    let stop = said.1.as_ref().is_some_and(Cancel::is_cancelled);
    c_int::from(stop)
}

/// Text to sound, in a form that `Player` plays. Empty if it was cancelled. `voice` may be empty for
/// the one that belongs to the language of the text.
pub fn render(text: &str, voice: &str, speed: f32, cancel: &Cancel) -> Result<Vec<u8>, String> {
    const RATE: c_int = 1;
    const UTF8: c_uint = 1;
    const WORDS_PER_MINUTE: f32 = 170.0;
    let kept = library().ok_or_else(none)?;
    let (library, rate) = &*kept;
    let own = match spoken(text) {
        "Indonesian" => "id",
        _ => "en-us",
    };
    let words = CString::new(text.replace('\0', "")).map_err(|e| e.to_string())?;
    *said() = (vec![], Some(cancel.clone()));
    // SAFETY: every text ends with a zero and outlives the call, which only returns when it is done.
    let code = unsafe {
        (library.parameter)(RATE, (WORDS_PER_MINUTE * speed) as c_int, 0);
        let choose = |name: &str| {
            let name = CString::new(name).unwrap_or_default();
            !name.is_empty() && (library.voice)(name.as_ptr()) == 0
        };
        // The one from the settings may belong to another computer.
        if !choose(voice) {
            choose(own);
        }
        (library.synth)(
            words.as_ptr().cast(),
            words.as_bytes_with_nul().len(),
            0,
            1,
            0,
            UTF8,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    let samples = std::mem::take(&mut said().0);
    match code {
        _ if cancel.is_cancelled() => Ok(vec![]),
        0 if !samples.is_empty() => Ok(wav(&samples, *rate)),
        _ => Err(none()),
    }
}

/// One channel of sound as a file.
fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let long = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + long as usize);
    out.extend(b"RIFF");
    out.extend((36 + long).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(long.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    out
}

/// (name, language) of the Indonesian and English ones.
pub fn voices() -> Vec<(String, String)> {
    let Some(kept) = library() else {
        return vec![];
    };
    let mut out = vec![];
    // SAFETY: the list belongs to the library, ends with a null, and does not change while this has the
    // lock.
    unsafe {
        let mut all = (kept.0.voices)(std::ptr::null_mut());
        while !all.is_null() && !(*all).is_null() {
            let v = &**all;
            all = all.add(1);
            if v.name.is_null() || v.languages.is_null() || *v.languages == 0 {
                continue;
            }
            let name = CStr::from_ptr(v.name).to_string_lossy().into_owned();
            let language = CStr::from_ptr(v.languages.add(1)).to_string_lossy();
            let (kind, place) = language.split_once('-').unwrap_or((&language, ""));
            if kind == "id" || kind == "en" {
                let place = match place {
                    "" => String::new(),
                    p => format!("-{}", p.to_uppercase()),
                };
                out.push((name, format!("{kind}{place}")));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_speaks_both_languages() {
        // Not every machine that runs the tests has the library.
        if library().is_none() {
            return;
        }
        let never = Cancel::default();
        let long = |text: &str, speed: f32| render(text, "", speed, &never).unwrap().len();
        let one = long("Selamat pagi, aku Joki. Mau dibantu apa hari ini?", 1.0);
        assert!(one > 40_000, "{one}");
        assert!(long("Selamat pagi, aku Joki. Mau dibantu apa hari ini?", 2.0) < one);
        assert!(long("Good morning, how can I help you today?", 1.0) > 30_000);
        let known = voices();
        assert!(known.iter().any(|v| v.1 == "id"), "{known:?}");
        let stopped = Cancel::default();
        stopped.cancel();
        assert!(render("Halo", "", 1.0, &stopped).unwrap().is_empty());
    }
}
