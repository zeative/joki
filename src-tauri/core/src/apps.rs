//! Find an app from a spoken name. The user rarely says the full name, and speech recognizers often
//! mishear.

/// Letters and digits only, lowercase, per word.
fn parts(name: &str) -> Vec<String> {
    let name = name.to_lowercase();
    let name = name.trim_end_matches(".app");
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

pub(crate) fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (up + 1).min(row[j] + 1).min(corner + usize::from(x != *y));
            corner = up;
        }
    }
    row[b.len()]
}

/// How far it is from what is searched for. Zero means exact, `None` means clearly not it.
fn far(want: &[String], name: &[String]) -> Option<usize> {
    let (w, n) = (want.concat(), name.concat());
    if w.is_empty() || n.is_empty() {
        return None;
    }
    if w == n {
        return Some(0);
    }
    // "T3 Code" for "T3 Code (Alpha)", or "Google Chrome Beta" for "Chrome".
    let inside = |a: &[String], b: &[String]| b.windows(a.len()).any(|s| s == a);
    if want.len() <= name.len() && inside(want, name) {
        return Some(10 + name.len() - want.len());
    }
    if name.len() < want.len() && inside(name, want) {
        return Some(20 + want.len() - name.len());
    }
    // "VS Code" for "Visual Studio Code".
    let first = |s: &[String]| {
        s.iter()
            .filter_map(|w| w.chars().next())
            .collect::<String>()
    };
    if want.len() >= 2 && name.len() > want.len() {
        let (short, tail) = (&want[0], &want[1..]);
        let head = name.len() - tail.len();
        if name[head..] == *tail && first(&name[..head]) == *short {
            return Some(15);
        }
    }
    if n.starts_with(&w) && w.len() >= 3 {
        return Some(30 + n.len() - w.len());
    }
    // Misheard: a slight difference in letters, and the longer the name, the more lenient.
    let off = distance(&w, &n);
    let most = w.chars().count().max(n.chars().count());
    (off * 4 <= most && most >= 4).then_some(40 + off)
}

/// The order of `names` decides when several are equally close, so put the running ones first.
pub fn find_app(want: &str, names: &[String]) -> Option<usize> {
    let want = parts(want);
    names
        .iter()
        .enumerate()
        .filter_map(|(i, n)| Some((far(&want, &parts(n))?, i)))
        .min()
        .map(|(_, i)| i)
}

/// The most similar names, to tell the model when nothing is found.
pub fn similar(want: &str, names: &[String], most: usize) -> Vec<String> {
    let w = parts(want);
    let score = |n: &String| {
        let n = parts(n);
        let shared = w.iter().filter(|x| n.contains(x)).count();
        (
            std::cmp::Reverse(shared),
            distance(&w.concat(), &n.concat()),
        )
    };
    let mut all: Vec<&String> = names.iter().collect();
    all.sort_by_key(|n| score(n));
    all.into_iter().take(most).cloned().collect()
}

/// A readable name from a technical identifier, for example "sendButton" becomes "send button".
/// `None` if it is just random code.
pub fn readable(id: &str) -> Option<String> {
    let mut out = String::new();
    let mut small = false;
    for c in id.chars() {
        if !c.is_alphanumeric() || c.is_uppercase() && small {
            out.push(' ');
        }
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        }
        small = c.is_lowercase();
    }
    let words: Vec<&str> = out.split_whitespace().collect();
    let digits = out.chars().filter(char::is_ascii_digit).count();
    let real = |w: &&str| (3..=16).contains(&w.len()) && w.contains(['a', 'e', 'i', 'o', 'u']);
    let fine = digits <= 1 && (1..=5).contains(&words.len()) && words.iter().any(real);
    (fine && !id.starts_with("_NS")).then(|| words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn technical_names_become_words() {
        let name = |id: &str| readable(id);
        assert_eq!(name("sendButton").as_deref(), Some("send button"));
        assert_eq!(
            name("btn-close_dialog").as_deref(),
            Some("btn close dialog")
        );
        for junk in ["_NS:128", "a8f3e19c", "x", "", "r2d2", "3f2504e0-4f89-11d3"] {
            assert_eq!(name(junk), None, "{junk}");
        }
    }

    const APPS: &[&str] = &[
        "T3 Code (Alpha)",
        "Safari",
        "Google Chrome",
        "Visual Studio Code",
        "Code",
        "Notes",
        "Notion",
        "WhatsApp",
        "Adobe Premiere Pro 2026",
        "System Settings",
        "Xcode",
    ];
    fn find(want: &str) -> Option<&'static str> {
        let names: Vec<String> = APPS.iter().map(|s| s.to_string()).collect();
        find_app(want, &names).map(|i| APPS[i])
    }

    #[test]
    fn names_people_actually_say() {
        for (want, app) in [
            ("T3 Code", "T3 Code (Alpha)"),
            ("t3code", "T3 Code (Alpha)"),
            ("T3 Code (Alpha)", "T3 Code (Alpha)"),
            ("chrome", "Google Chrome"),
            ("VS Code", "Visual Studio Code"),
            ("Premiere", "Adobe Premiere Pro 2026"),
            ("premiere pro", "Adobe Premiere Pro 2026"),
            ("whatsap", "WhatsApp"),
            ("Whats App", "WhatsApp"),
            ("notes", "Notes"),
            ("notion", "Notion"),
            ("settings", "System Settings"),
            ("xcode.app", "Xcode"),
        ] {
            assert_eq!(find(want), Some(app), "{want}");
        }
    }

    #[test]
    fn unknown_apps_stay_unknown() {
        for want in ["Photoshop", "", "Spotify", "Zed", "no"] {
            assert_eq!(find(want), None, "{want}");
        }
        let names: Vec<String> = APPS.iter().map(|s| s.to_string()).collect();
        assert_eq!(similar("t3 kode", &names, 1), ["T3 Code (Alpha)"]);
    }
}
