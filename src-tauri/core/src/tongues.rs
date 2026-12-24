//! Which languages each provider hears and speaks, and what they call them. Taken from their
//! documentation on December 24, 2026.

use crate::lang::{find, Language};
use crate::settings::{Engine, Wire};
use serde::Serialize;

/// https://github.com/openai/whisper, also behind Groq and whisper.cpp.
const WHISPER: &str = "af am ar as az ba be bg bn bo br bs ca cs cy da de el en es et eu fa fi fil fo fr gl gu ha haw \
    he hi hr ht hu hy id is it ja jv ka kk km kn ko la lb ln lo lt lv mg mi mk ml mn mr ms mt my nb ne nl nn oc pa pl \
    ps pt ro ru sa sd si sk sl sn so sq sr su sv sw ta te tg th tk tr tt uk ur uz vi yi yo yue zh";
/// What OpenAI names in its own guides. The others are heard too, but only without being told.
const OPENAI: &str = "af ar az be bg bs ca cs cy da de el en es et fa fi fil fr gl he hi hr hu hy id is it ja kk kn ko \
    lt lv mi mk mr ms nb ne nl pl pt ro ru sk sl sr sv sw ta th tr uk ur vi zh";
/// https://developers.deepgram.com/docs/models-languages-overview, Nova-3.
const DEEPGRAM: &str = "ab af ak am ar as az be bg bn brx bs ca ckb cs cy da de dv el en es et eu fa fi fil fr fy gl gu \
    ha he hi hr hu hy id is it ja ka kab kk kln kmr kn ko kok ks ky lg lt luo lv mk ml mn mr ms nb ne nl nr or pa pl ps \
    pt ro ru rw sat sd si sk sl sq sr sv sw ta te th tn tr ug uk ur uz ve vi xh yo yue zh zu";
/// https://elevenlabs.io/docs/overview/capabilities/speech-to-text
const SCRIBE: &str = "af am ar as ast az be bg bn bs ca ceb cs cy da de el en es et fa ff fi fil fr ga gl gu ha he hi hr \
    hu hy id ig is it ja jv ka kea kk km kn ko ku ky lb lg ln lo lt luo lv mi mk ml mn mr ms mt my nb ne nl nso ny oc or \
    pa pl ps pt ro ru sd si sk sl sn so sr sv sw ta te tg th tr uk umb ur uz vi wo xh yue zh zu";
/// https://elevenlabs.io/docs/overview/models, Flash v2.5. Multilingual v2 lacks the last three.
const FLASH: &str = "ar bg cs da de el en es fi fil fr hi hr id it ja ko ms nl pl pt ro ru sk sv ta tr uk zh hu nb vi";
/// Eleven v3 and v4.
const ELEVEN: &str = "af ar as ast az be bg bn bs ca ceb cs cy da de el en es et fa fi fil fr ga gl gu ha he hi hr hu hy \
    id is it ja jv ka kk kn ko ky lb ln lt lv mi mk ml mn mr ms mt my nb ne nl ny oc or pa pl ps pt ro ru sd sk sl so \
    sr sv sw ta te tg th tr uk ur uz vi yo yue zh";

/// A provider that can listen.
#[derive(Debug, PartialEq, Serialize)]
pub struct Hears {
    /// It finds out by itself which language it hears.
    pub auto: bool,
    /// What `Settings::locale` can be: `de-DE`, or only `sk` for a language that Joki has no texts in.
    pub locales: Vec<String>,
}

/// `built_in`: the languages of the recogniser of this computer.
pub fn hears(e: &Engine, built_in: &[String]) -> Hears {
    let list = match e.wire {
        Wire::System => {
            return Hears {
                auto: false,
                locales: locales(built_in.iter().map(String::as_str)),
            }
        }
        Wire::Deepgram => DEEPGRAM,
        Wire::Scribe => SCRIBE,
        _ => WHISPER,
    };
    Hears {
        // Only this model of Deepgram finds the language among more than two.
        auto: e.wire != Wire::Deepgram || e.model.starts_with("nova-3"),
        locales: locales(list.split_whitespace()),
    }
}

/// One for each language, no matter how many countries are named.
fn locales<'a>(tags: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for tag in tags {
        let these: Vec<&str> = match (tag, find(tag)) {
            ("zh", _) => vec!["zh-CN", "zh-TW"],
            (_, Some(l)) => vec![&l.locale],
            _ => vec![tag],
        };
        for l in these {
            if !all
                .iter()
                .any(|known| code(known) == code(l) && (code(l) != "zh" || known == l))
            {
                all.push(l.into());
            }
        }
    }
    all
}

fn code(locale: &str) -> &str {
    locale.split('-').next().unwrap_or_default()
}

/// What the built-in recogniser listens for. It has to know one language beforehand, and knows several
/// countries for some. `computer`: the languages of this computer, the main one first.
pub fn built_in_locale(chosen: &str, computer: &[String], known: &[String]) -> String {
    let tags = || computer.iter().map(|l| l.replace('_', "-"));
    let chosen = match chosen {
        "auto" if tags().any(|l| code(&l) == "id" || l.ends_with("-ID")) => "id-ID".into(),
        "auto" => tags()
            .find_map(|l| find(&l).map(|l| l.locale.clone()))
            .unwrap_or("en-US".into()),
        l => l.to_string(),
    };
    let has = |l: &str| known.iter().any(|k| k.replace('_', "-") == l);
    if ["id-ID", "en-US"].contains(&chosen.as_str()) || known.is_empty() {
        return chosen;
    }
    // The Spanish of Mexico rather than that of Spain, if that is what this computer speaks.
    let own = tags().find(|l| find(l).is_some() && find(l) == find(&chosen) && has(l));
    let any = || {
        known
            .iter()
            .find(|k| code(&k.replace('_', "-")) == code(&chosen))
    };
    match own {
        Some(l) => l,
        None if has(&chosen) => chosen,
        None => any().map_or(chosen.clone(), |k| k.replace('_', "-")),
    }
}

/// What the provider calls the language it should listen for. `None`: it finds out by itself.
pub fn heard_as(e: &Engine, locale: &str) -> Option<String> {
    let code = code(locale);
    if code == "auto" {
        return None;
    }
    let has = |list: &str| list.split_whitespace().any(|c| c == code);
    let name = match (e.wire, code) {
        (Wire::Deepgram, _) if !has(DEEPGRAM) => return None,
        (Wire::Deepgram, "zh") => locale,
        (Wire::Scribe, "nb") => "no",
        (Wire::Scribe, c) => c,
        (Wire::Transcribe, _) if e.model.starts_with("gpt-transcribe") => {
            if !has(OPENAI) {
                return None;
            }
            match code {
                "zh" => return Some(locale.to_lowercase()),
                "nb" => "no",
                "fil" => "tl",
                c => c,
            }
        }
        // whisper.cpp has an old name for this one, and Groq does not say which one it takes.
        (Wire::Transcribe, "jv") if e.id == "whisper" => "jw",
        (Wire::Transcribe, "jv") => return None,
        (_, "nb") => "no",
        (_, "fil") => "tl",
        (_, c) => c,
    };
    Some(name.into())
}

/// The provider can say something in this language. An unknown server is trusted.
pub fn speaks(e: &Engine, l: &Language) -> bool {
    let code = code(&l.locale);
    let list = match e.wire {
        Wire::ElevenLabs if e.model.contains("multilingual_v2") => {
            FLASH.trim_end_matches(" hu nb vi")
        }
        Wire::ElevenLabs if e.model.contains("v2") => FLASH,
        Wire::ElevenLabs => ELEVEN,
        Wire::Speech if e.id == "openai" => OPENAI,
        // Voices of Piper carry their language: `de_DE-thorsten-medium`.
        Wire::Piper => return e.voice.is_empty() || find(&e.voice).is_none_or(|v| v == l),
        _ => return true,
    };
    list.split_whitespace().any(|c| c == code)
}

/// What ElevenLabs calls the language. Its older models do not take one.
pub fn spoken_as(e: &Engine, l: &Language) -> Option<&'static str> {
    if e.wire != Wire::ElevenLabs || e.model.contains("multilingual_v2") || !speaks(e, l) {
        return None;
    }
    let all = ELEVEN.split_whitespace();
    let code = all.into_iter().find(|c| *c == code(&l.locale))?;
    Some(if code == "nb" { "no" } else { code })
}

/// The best built-in voice for a language. `voices`: their names and languages. `chosen`: what the user
/// picked, which wins if it speaks that language.
pub fn best_voice<'a>(
    voices: &'a [(String, String)],
    chosen: &str,
    l: &Language,
    computer: &[String],
) -> Option<&'a str> {
    /// Made for screen readers: clear at high speed, but like a robot.
    const ROBOTS: &[&str] = &[
        "Eddy", "Flo", "Grandma", "Grandpa", "Reed", "Rocko", "Sandy", "Shelley",
    ];
    /// Made for fun.
    const JOKES: &[&str] = &[
        "Albert",
        "Bad News",
        "Bahh",
        "Bells",
        "Boing",
        "Bubbles",
        "Cellos",
        "Fred",
        "Good News",
        "Jester",
        "Junior",
        "Kathy",
        "Organ",
        "Ralph",
        "Superstar",
        "Trinoids",
        "Whisper",
        "Wobble",
        "Zarvox",
    ];
    let worth = |(name, tag): &&(String, String)| {
        let has = |w: &str| name.contains(w);
        let bare = name.split(" (").next().unwrap_or(name);
        let tag = tag.replace('_', "-");
        let near = computer.iter().any(|c| c.replace('_', "-") == tag);
        i32::from(has("Premium")) * 16
            + i32::from(has("Enhanced") || has("Natural") || has("Neural")) * 8
            + i32::from(near) * 4
            + i32::from(tag == l.locale) * 2
            - i32::from(ROBOTS.contains(&bare) || JOKES.contains(&bare)) * 32
    };
    let fits = || voices.iter().filter(|(_, tag)| find(tag) == Some(l));
    let own = fits().find(|(name, _)| name == chosen);
    // The first one of the best.
    let best = || fits().rev().max_by_key(worth);
    own.or_else(best).map(|(name, _)| name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Part, Settings};

    fn engine(part: Part, id: &str) -> Engine {
        Settings::default().engine(part, id).unwrap()
    }
    fn all(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn every_provider_hears_what_it_says_it_does() {
        let apple = all(&["en_US", "en-GB", "de-AT", "zh-CN", "zh-TW", "sk-SK"]);
        let h = hears(&engine(Part::Ear, "system"), &apple);
        assert!(!h.auto);
        assert_eq!(h.locales, ["en-US", "de-DE", "zh-CN", "zh-TW", "sk-SK"]);
        for id in ["whisper", "groq", "openai", "elevenlabs", "deepgram"] {
            let h = hears(&engine(Part::Ear, id), &[]);
            assert!(h.auto, "{id}");
            for l in crate::lang::LANGUAGES.iter() {
                let missing = id == "deepgram" && l.code == "jv";
                assert_eq!(h.locales.contains(&l.locale), !missing, "{id} {}", l.code);
            }
        }
    }

    #[test]
    fn providers_have_their_own_names_for_a_language() {
        let as_ = |id: &str, locale: &str| heard_as(&engine(Part::Ear, id), locale);
        for id in ["deepgram", "elevenlabs", "openai", "groq", "whisper"] {
            assert_eq!(as_(id, "id-ID").as_deref(), Some("id"), "{id}");
            assert_eq!(as_(id, "nb-NO").as_deref(), Some("no"), "{id}");
            assert_eq!(as_(id, "auto"), None);
        }
        assert_eq!(as_("deepgram", "zh-TW").as_deref(), Some("zh-TW"));
        assert_eq!(as_("openai", "zh-TW").as_deref(), Some("zh-tw"));
        assert_eq!(as_("groq", "zh-TW").as_deref(), Some("zh"));
        assert_eq!(as_("deepgram", "fil-PH").as_deref(), Some("tl"));
        assert_eq!(as_("elevenlabs", "fil-PH").as_deref(), Some("fil"));
        assert_eq!(as_("deepgram", "jv-ID"), None);
        assert_eq!(as_("whisper", "jv-ID").as_deref(), Some("jw"));
        assert_eq!(as_("openai", "te-IN"), None);
    }

    #[test]
    fn the_recogniser_of_the_computer_gets_one_language_it_knows() {
        let known = all(&["es-ES", "es-MX", "en-US", "id-ID", "ar-SA", "pt-BR"]);
        let pick =
            |chosen: &str, computer: &[&str]| built_in_locale(chosen, &all(computer), &known);
        assert_eq!(pick("es-ES", &["es-MX", "en-US"]), "es-MX");
        assert_eq!(pick("es-ES", &["en-US"]), "es-ES");
        assert_eq!(pick("en-US", &["en-GB"]), "en-US");
        assert_eq!(pick("auto", &["en-US", "id"]), "id-ID");
        assert_eq!(pick("auto", &["pt-PT"]), "pt-BR");
        assert_eq!(pick("auto", &["xx"]), "en-US");
    }

    #[test]
    fn the_voice_speaks_the_language_of_the_answer() {
        let voices: Vec<(String, String)> = [
            ("Eddy (Deutsch (Deutschland))", "de-DE"),
            ("Anna", "de-DE"),
            ("Markus (Enhanced)", "de-DE"),
            ("Bad News", "en-US"),
            ("Samantha", "en-US"),
            ("Daniel", "en-GB"),
            ("Damayanti", "id-ID"),
            ("Tingting", "zh-CN"),
            ("Meijia", "zh-TW"),
        ]
        .map(|(n, t)| (n.to_string(), t.to_string()))
        .into();
        let pick = |code: &str, chosen: &str, computer: &[&str]| {
            best_voice(&voices, chosen, find(code).unwrap(), &all(computer)).unwrap_or("none")
        };
        assert_eq!(pick("de", "Damayanti", &[]), "Markus (Enhanced)");
        assert_eq!(pick("de", "Anna", &[]), "Anna");
        assert_eq!(pick("en", "Damayanti", &[]), "Samantha");
        assert_eq!(pick("en", "", &["en-GB"]), "Daniel");
        assert_eq!(pick("zh-Hant", "", &[]), "Meijia");
        assert_eq!(pick("fr", "Samantha", &[]), "none");
    }

    #[test]
    fn cloud_voices_say_only_what_they_can() {
        let can = |id: &str, code: &str| speaks(&engine(Part::Voice, id), find(code).unwrap());
        assert!(can("elevenlabs", "vi") && can("elevenlabs", "id") && can("openai", "he"));
        assert!(!can("elevenlabs", "th") && !can("openai", "te"));
        let mut e = engine(Part::Voice, "elevenlabs");
        assert_eq!(spoken_as(&e, find("nb").unwrap()), Some("no"));
        e.model = "eleven_v3".into();
        assert!(speaks(&e, find("te").unwrap()));
        e.model = "eleven_multilingual_v2".into();
        assert!(!speaks(&e, find("vi").unwrap()));
        assert_eq!(spoken_as(&e, find("de").unwrap()), None);
        let mut p = engine(Part::Voice, "piper");
        assert!(speaks(&p, find("fr").unwrap()));
        p.voice = "de_DE-thorsten-medium".into();
        assert!(speaks(&p, find("de").unwrap()) && !speaks(&p, find("fr").unwrap()));
    }
}
