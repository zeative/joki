//! Izin macOS yang dibutuhkan Joki.

use crate::desktop::{accessibility_granted, screen_granted};
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_speech::{SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus};
use serde::Serialize;
use std::process::Command;

#[derive(Serialize)]
pub struct Access {
    accessibility: bool,
    screen: bool,
    microphone: bool,
    speech: bool,
}

fn microphone() -> AVAuthorizationStatus {
    match unsafe { AVMediaTypeAudio } {
        Some(audio) => unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) },
        None => AVAuthorizationStatus::Denied,
    }
}

pub fn status() -> Access {
    Access {
        accessibility: accessibility_granted(false),
        screen: screen_granted(false),
        microphone: microphone() == AVAuthorizationStatus::Authorized,
        speech: unsafe { SFSpeechRecognizer::authorizationStatus() }
            == SFSpeechRecognizerAuthorizationStatus::Authorized,
    }
}

/// Dialog macOS cuma muncul sekali per izin. Setelah itu user harus lewat System Settings.
pub fn request(kind: &str) {
    let pane = match kind {
        "accessibility" => {
            // Dialognya punya tombol ke System Settings sendiri.
            accessibility_granted(true);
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
