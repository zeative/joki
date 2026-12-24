//! The macOS permissions that Joki needs.

use super::eyes::granted as screen_granted;
use super::sound;
use super::tree::trusted;
use crate::os::{Access, Grant};
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_speech::{SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus};
use std::process::Command;

fn microphone() -> AVAuthorizationStatus {
    match unsafe { AVMediaTypeAudio } {
        Some(audio) => unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) },
        None => AVAuthorizationStatus::Denied,
    }
}

pub fn status() -> Access {
    Access {
        accessibility: Some(trusted(false)),
        screen: Some(screen_granted(false)),
        microphone: Some(microphone() == AVAuthorizationStatus::Authorized),
        speech: Some(
            unsafe { SFSpeechRecognizer::authorizationStatus() }
                == SFSpeechRecognizerAuthorizationStatus::Authorized,
        ),
        audio: Some(sound::granted() == Grant::Yes),
    }
}

/// The hands and the eyes may be used, so a task can start.
pub fn can_work() -> bool {
    trusted(false)
}

pub fn microphone_denied() -> bool {
    matches!(
        microphone(),
        AVAuthorizationStatus::Denied | AVAuthorizationStatus::Restricted
    )
}

/// macOS is asking the user for permission. Joki never clicks the answer itself.
pub fn permission_asked() -> bool {
    const ASKS: &[&str] = &[
        "UserNotificationCenter",
        "universalAccessAuthWarn",
        "CoreServicesUIAgent",
    ];
    super::screen::owners()
        .iter()
        .any(|o| ASKS.contains(&o.as_str()))
}

/// The macOS dialog appears only once per permission. After that the user has to go through System
/// Settings.
pub fn request(kind: &str) {
    let pane = match kind {
        "accessibility" => {
            // The dialog has its own button to System Settings.
            trusted(true);
            return;
        }
        "screen" if !screen_granted(true) => "Privacy_ScreenCapture",
        "microphone" => {
            if microphone() == AVAuthorizationStatus::NotDetermined {
                if let Some(audio) = unsafe { AVMediaTypeAudio } {
                    let done = RcBlock::new(|_: Bool| {});
                    unsafe {
                        AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &done)
                    };
                }
                return;
            }
            "Privacy_Microphone"
        }
        "audio" => {
            if sound::granted() == Grant::Unasked {
                std::thread::spawn(sound::ask);
                return;
            }
            "Privacy_AudioCapture"
        }
        "speech" => {
            let now = unsafe { SFSpeechRecognizer::authorizationStatus() };
            if now == SFSpeechRecognizerAuthorizationStatus::NotDetermined {
                let done = RcBlock::new(|_: SFSpeechRecognizerAuthorizationStatus| {});
                unsafe { SFSpeechRecognizer::requestAuthorization(&done) };
                return;
            }
            "Privacy_SpeechRecognition"
        }
        _ => return,
    };
    let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
    let _ = Command::new("/usr/bin/open").arg(url).status();
}
