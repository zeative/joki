use std::collections::HashMap;
use std::path::Path;

/// What macOS asks for Joki, with the reason. The question itself is in the language of the system, so
/// the reason has to be too, whatever language Joki is set to.
const REASONS: &[(&str, (&str, &str))] = &[
    (
        "NSMicrophoneUsageDescription",
        text(
            "Joki dengerin perintah suara kamu waktu kamu panggil.",
            "Joki listens to what you ask for when you call it.",
        ),
    ),
    (
        "NSAudioCaptureUsageDescription",
        text(
            "Biar Joki bisa bedain omongan kamu sama musik atau video yang lagi diputar. Suaranya nggak disimpan dan nggak dikirim.",
            "So that Joki can tell you apart from the music or video that is playing. The sound is not stored and not sent.",
        ),
    ),
    (
        "NSAppleEventsUsageDescription",
        text(
            "Biar Joki bisa ngerjain tugas langsung di dalam app ini, bukan cuma ngeklik.",
            "So that Joki can work inside this app directly, not only by clicking.",
        ),
    ),
    (
        "NSSpeechRecognitionUsageDescription",
        text(
            "Joki mengubah perintah suara kamu jadi teks.",
            "Joki turns what you say into text.",
        ),
    ),
];

/// `scripts/texts.mjs` finds the texts by this name.
const fn text(id: &'static str, en: &'static str) -> (&'static str, &'static str) {
    (id, en)
}

/// Writes `<language>.lproj/InfoPlist.strings` for every language. `tauri.macos.conf.json` puts them
/// into the app, which is also how macOS knows the languages that Joki speaks.
fn write_reasons() -> Option<()> {
    println!("cargo:rerun-if-changed=../src/locales");
    let read = |path: &Path| std::fs::read_to_string(path).ok();
    let mut all = vec!["en".to_string(), "id".to_string()];
    for f in std::fs::read_dir("../src/locales").ok()?.flatten() {
        all.push(f.path().file_stem()?.to_str()?.into());
    }
    for code in all {
        let table: HashMap<String, String> =
            read(Path::new(&format!("../src/locales/{code}.json")))
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
        let lines = REASONS.iter().map(|(key, (id, en))| {
            let own = if code == "id" { id } else { en };
            let own = table.get(*en).map_or(*own, String::as_str);
            format!("\"{key}\" = \"{}\";\n", own.replace('"', "\\\""))
        });
        let name = if code == "pt" { "pt-BR" } else { &code };
        let dir = format!("gen/lproj/{name}.lproj");
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(
            format!("{dir}/InfoPlist.strings"),
            lines.collect::<String>(),
        )
        .ok()?;
    }
    Some(())
}

fn main() {
    write_reasons().expect("the reasons for the permissions could not be written");
    // Some editions of Windows come without these two. Joki still has to open there, so they are only
    // looked for when a video is watched.
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        for library in ["mfplat.dll", "mfreadwrite.dll"] {
            println!("cargo:rustc-link-arg=/DELAYLOAD:{library}");
        }
        println!("cargo:rustc-link-lib=delayimp");
    }
    tauri_build::build()
}
