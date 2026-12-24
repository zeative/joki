//! The voice that comes with Windows.

use super::ready_for_com;
use joki_core::{t, Cancel};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation};
use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};

pub use crate::os::plain::player::{aloud, Player};

fn all() -> Vec<(VoiceInformation, String, String)> {
    ready_for_com();
    let Ok(all) = SpeechSynthesizer::AllVoices() else {
        return vec![];
    };
    let one = |v: VoiceInformation| {
        let (name, language) = (v.DisplayName().ok()?, v.Language().ok()?);
        Some((v, name.to_string(), language.to_string()))
    };
    all.into_iter().filter_map(one).collect()
}

/// (name, language) of every voice, for example `id-ID`.
pub fn voices() -> Vec<(String, String)> {
    let all = all().into_iter();
    all.map(|(_, name, language)| (name, language)).collect()
}

/// The voice with that name, or else the usual one of Windows.
fn pick(name: &str) -> Option<VoiceInformation> {
    let mut all = all().into_iter();
    let chosen = all.find(|(_, n, _)| n == name).map(|(v, ..)| v);
    chosen.or_else(|| SpeechSynthesizer::DefaultVoice().ok())
}

/// Text to a sound file that `Player` can play. Empty if it was cancelled.
pub fn render(text: &str, voice: &str, speed: f32, cancel: &Cancel) -> Result<Vec<u8>, String> {
    const MOST: Duration = Duration::from_secs(20);
    let voice = pick(voice).ok_or(t(
        "Suaranya nggak bisa diputar.",
        "Could not play the audio.",
    ))?;
    let speak = || -> windows::core::Result<Vec<u8>> {
        let mouth = SpeechSynthesizer::new()?;
        mouth.SetVoice(&voice)?;
        // Windows 10 before 2017 does not know this one, and then the usual speed is fine.
        if let Ok(o) = mouth.Options() {
            let _ = o.SetSpeakingRate(f64::from(speed.clamp(0.5, 6.0)));
        }
        let work = mouth.SynthesizeTextToStreamAsync(&HSTRING::from(text))?;
        let begun = Instant::now();
        // Zero is the state in which it is still busy.
        while work.Status()?.0 == 0 {
            if cancel.is_cancelled() || begun.elapsed() > MOST {
                let _ = work.Cancel();
                return Ok(vec![]);
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        let stream = work.GetResults()?;
        let size = stream.Size()? as u32;
        let buffer = Buffer::Create(size)?;
        let read = stream
            .ReadAsync(&buffer, size, InputStreamOptions::None)?
            .join()?;
        let mut sound = vec![0; read.Length()? as usize];
        DataReader::FromBuffer(&read)?.ReadBytes(&mut sound)?;
        Ok(sound)
    };
    speak().map_err(|e| e.message())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_speaks() {
        let all = voices();
        println!("{all:?}");
        assert!(!all.is_empty());
        let say = |speed| render("Halo, ini Joki.", "", speed, &Cancel::default()).unwrap();
        let (usual, fast) = (say(1.0), say(2.0));
        assert!(usual.starts_with(b"RIFF"), "{} bytes", usual.len());
        assert!(
            fast.len() * 10 < usual.len() * 9,
            "{} and {}",
            fast.len(),
            usual.len()
        );
        let stopped = Cancel::default();
        stopped.cancel();
        assert!(render("Halo", "", 1.0, &stopped).unwrap().is_empty());
    }
}
