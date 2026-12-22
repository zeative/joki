//! Baca dan tulis dokumen lewat salin dan tempel. Jalan di app apa pun yang bisa disalin isinya,
//! termasuk yang menggambar teksnya sendiri kayak Google Docs. Tiap tulisan dibaca balik, dan
//! dikembalikan sendiri kalau ada isi yang hilang.

use super::*;
use joki_core::paper::{from_html, Desk, Draft, Edit, Misses, Paper};

/// App yang teksnya kode. Warnanya cuma hiasan, jadi yang dipakai teks polosnya.
const CODE: &[&str] = &[
    "com.microsoft.vscode",
    "com.todesktop.230313mzl4w4u92",
    "com.apple.dt.xcode",
    "com.sublimetext.4",
    "com.sublimetext.3",
    "dev.zed.zed",
    "com.jetbrains",
    "com.google.android.studio",
    "com.panic.nova",
    "com.barebones.bbedit",
];

#[derive(Clone, Copy, PartialEq)]
enum Place {
    GoogleDocs,
    /// Halaman web dengan kotak tulis.
    Web,
    Code,
    App,
}

fn read_board(kind: &str) -> Option<Vec<u8>> {
    let board = NSPasteboard::generalPasteboard();
    let data = board.dataForType(&NSString::from_str(kind))?;
    Some(data.to_vec()).filter(|d| !d.is_empty())
}

/// Ubah antara RTF dan HTML pakai alat bawaan macOS.
fn convert(data: &[u8], from: &str, to: &str) -> Option<Vec<u8>> {
    use std::io::Write;
    let mut child = Command::new("/usr/bin/textutil")
        .args(["-stdin", "-stdout", "-format", from, "-convert", to])
        .args(["-inputencoding", "UTF-8", "-encoding", "UTF-8"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut to = child.stdin.take()?;
    let data = data.to_vec();
    std::thread::spawn(move || to.write_all(&data));
    let out = child.wait_with_output().ok()?;
    Some(out.stdout).filter(|o| out.status.success() && !o.is_empty())
}

impl Mac {
    fn where_now(&self) -> (Place, String) {
        let page = self.page.borrow();
        let area = page.as_ref().and_then(|p| p.area.as_ref());
        let url = area.map(|a| text_attr(a, "AXURL")).unwrap_or_default();
        let (_, app, name) = frontmost().unwrap_or_default();
        let app = app.to_lowercase();
        if url.contains("docs.google.com/document") {
            let id = url.split(['?', '#']).next().unwrap_or_default();
            return (Place::GoogleDocs, id.trim_end_matches("/edit").into());
        }
        if CODE.iter().any(|c| app.starts_with(c)) {
            let title = page.as_ref().map(|p| p.title.clone()).unwrap_or_default();
            return (Place::Code, format!("{name} {title}"));
        }
        match url.is_empty() {
            false => (Place::Web, url),
            true => {
                let ax = app_ax(self.front.get());
                let window = element_attr(&ax, "AXFocusedWindow");
                let title = window.map(|w| text_attr(&w, "AXTitle")).unwrap_or_default();
                // Tanda belum disimpan bukan bagian namanya.
                let title = title.split(" — ").next().unwrap_or_default().to_string();
                (Place::App, format!("{name} {title}"))
            }
        }
    }

    /// Yang lagi difokus, kalau itu tempat menulis.
    fn field_now(&self) -> Option<CFRetained<AXUIElement>> {
        let field = element_attr(&app_ax(self.front.get()), "AXFocusedUIElement")?;
        is_field(&text_attr(&field, "AXRole")).then_some(field)
    }

    /// Salin yang lagi dipilih, dengan bentuknya. `None` kalau nggak ada yang kesalin.
    fn lift(&self, place: Place, cancel: &Cancel) -> Result<Option<Paper>, String> {
        self.still_front()?;
        clipboard::borrow("");
        let board = NSPasteboard::generalPasteboard();
        let before = board.changeCount();
        press("cmd+c")?;
        let begun = Instant::now();
        while board.changeCount() == before {
            if begun.elapsed() > Duration::from_millis(2500) || cancel.is_cancelled() {
                clipboard::give_back();
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        // Isinya ditaruh sepotong-sepotong, jadi ditunggu sampai lengkap.
        let mut count = board.changeCount();
        let mut calm = Instant::now();
        while calm.elapsed() < Duration::from_millis(70) {
            std::thread::sleep(Duration::from_millis(10));
            if board.changeCount() != count {
                (count, calm) = (board.changeCount(), Instant::now());
            }
        }
        let text = || {
            let t = board.stringForType(unsafe { NSPasteboardTypeString });
            t.map(|t| t.to_string()).unwrap_or_default()
        };
        let rich = || {
            let html = read_board("public.html")
                .or_else(|| convert(&read_board("public.rtf")?, "rtf", "html"))?;
            Some(from_html(&String::from_utf8_lossy(&html)))
        };
        let paper = match place {
            Place::Code => Paper::plain(&text()),
            _ => rich()
                .filter(|p| !p.blocks.is_empty())
                .unwrap_or_else(|| Paper::plain(&text())),
        };
        clipboard::take_over();
        clipboard::give_back();
        Ok(Some(paper))
    }

    /// Masuk ke badan dokumennya. Menu atau dialog yang kebuka ditutup dulu.
    fn enter(&self, place: Place, cancel: &Cancel) -> Result<(), String> {
        self.still_front()?;
        match place {
            Place::GoogleDocs => {
                press("escape")?;
                pause(80, cancel);
            }
            _ if self.field_now().is_none() => {
                return Err(
                    "the cursor is not in a text area. Click inside the document text first".into(),
                )
            }
            _ => {}
        }
        Ok(())
    }

    fn whole(&self, place: Place, cancel: &Cancel) -> Result<Paper, String> {
        self.enter(place, cancel)?;
        press("cmd+a")?;
        pause(140, cancel);
        let mut got = self.lift(place, cancel)?;
        if got.is_none() && place == Place::GoogleDocs {
            // Dokumen yang baru kebuka kadang belum siap.
            pause(500, cancel);
            press("cmd+a")?;
            pause(200, cancel);
            got = self.lift(place, cancel)?;
        }
        let full = |f: CFRetained<AXUIElement>| !text_attr(&f, "AXValue").trim().is_empty();
        if got.is_none() && self.field_now().is_some_and(full) {
            return Err("the text could not be copied out of this app".into());
        }
        match (got, place) {
            (Some(p), _) => Ok(p),
            // Dokumen yang masih kosong memang nggak bisa disalin.
            (None, Place::GoogleDocs | Place::App) => Ok(Paper::empty(true)),
            (None, Place::Code) => Ok(Paper::empty(false)),
            (None, Place::Web) => Err("nothing could be copied from this page".into()),
        }
    }

    /// Isi dokumen yang lagi kebuka, tanpa mindahin kursor user kalau bisa.
    pub(super) fn read_document(&self, from: usize, cancel: &Cancel) -> Result<Effect, String> {
        let (place, name) = self.where_now();
        let field = self.field_now();
        let spot = field.as_ref().and_then(|f| attr(f, "AXSelectedTextRange"));
        let paper = self.whole(place, cancel)?;
        match (field, spot) {
            (Some(f), Some(s)) if place != Place::GoogleDocs => unsafe {
                f.set_attribute_value(&CFString::from_static_str("AXSelectedTextRange"), &s);
            },
            _ => press("left")?,
        }
        let mut effect = Effect::sure(format!(
            "{} lines, {} words",
            paper.blocks.len(),
            paper.words()
        ));
        effect.output = match paper.blocks.is_empty() {
            true => "(the document is empty)".into(),
            false => paper.show(from, 24_000),
        };
        self.desk(&name).seen = Some(paper);
        Ok(effect)
    }

    /// Meja kerja buat dokumen ini. Pindah dokumen berarti mulai dari kosong.
    fn desk(&self, name: &str) -> std::cell::RefMut<'_, Desk> {
        let mut desk = self.papers.borrow_mut();
        if desk.name != name {
            *desk = Desk::new(name);
        }
        desk
    }

    /// Ubah dokumennya sekali jadi, lalu baca balik.
    pub(super) fn write_document(
        &self,
        edits: &[Edit],
        drop: bool,
        restore: bool,
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        let (place, name) = self.where_now();
        let old = self.whole(place, cancel)?;
        let draft = self.desk(&name).draft(&old, edits, drop, restore);
        let Draft {
            paper: new,
            lost,
            notes,
        } = match draft {
            Ok(d) => d,
            Err(no) => {
                press("left")?;
                let why = format!("NOT written: {}", no.why);
                if !no.show {
                    return Err(why);
                }
                let mut e = Effect::unsure(why);
                e.output = old.show(1, 24_000);
                self.desk(&name).seen = Some(old);
                return Ok(e);
            }
        };
        if self.desk(&name).before.is_none() {
            self.desk(&name).before = Some(old.clone());
            keep_copy(&name, &old);
        }
        let got = match self.put(place, &old, &new, cancel) {
            Ok(got) => got,
            Err(e) => return Err(self.undo(place, &old, &e, cancel)),
        };
        let misses = new.misses(&got);
        // Yang hilang di luar yang memang diminta berarti tempelannya bermasalah.
        let hurt = new.lost(&got);
        if !hurt.is_empty() || misses.missing.len() + misses.extra.len() > 2 + new.blocks.len() / 20
        {
            let why = format!("the result did not match what was written ({misses})");
            return Err(self.undo(place, &old, &why, cancel));
        }
        let mut effect = report(&misses, &lost, &notes);
        effect.output = got.show(1, 24_000);
        self.desk(&name).wrote(&old, got);
        Ok(effect)
    }

    /// Tempel bagian yang berubah saja kalau bisa, lalu baca hasil akhirnya.
    fn put(
        &self,
        place: Place,
        old: &Paper,
        new: &Paper,
        cancel: &Cancel,
    ) -> Result<Paper, String> {
        let (a, b, c) = old.changed(new);
        if a == b && a == c {
            return Ok(old.clone());
        }
        // Yang disisipkan nempel ke tetangganya, supaya batas paragrafnya jelas.
        let (a, b, c) = match a == b {
            true if a > 0 => (a - 1, b, c),
            true if b < old.blocks.len() => (a, b + 1, c + 1),
            _ => (a, b, c),
        };
        let small = b - a < old.blocks.len() && c > a;
        let exact = small && self.pick(place, old, a, b, cancel)?;
        let piece = match exact {
            true => new.part(a, c),
            false => {
                self.enter(place, cancel)?;
                press("cmd+a")?;
                pause(120, cancel);
                new.clone()
            }
        };
        self.still_front()?;
        if piece.blocks.is_empty() {
            press("delete")?;
        } else {
            self.lay(place, &piece)?;
        }
        // App web memproses tempelan besar belakangan. Dibaca lagi sampai isinya nggak berubah.
        let mut last: Option<Paper> = None;
        for round in 0..5u64 {
            pause(350 + 350 * round, cancel);
            if cancel.is_cancelled() {
                break;
            }
            let got = self.whole(place, cancel)?;
            let done = new.misses(&got).words_ok();
            let still = last.as_ref().is_some_and(|l| l.misses(&got).is_empty());
            if done || still && round > 1 {
                clipboard::give_back();
                press("left")?;
                return Ok(got);
            }
            last = Some(got);
        }
        clipboard::give_back();
        last.ok_or("it could not be read back".into())
    }

    /// Pilih persis blok `a..b`. Dipastikan dulu dari salinannya, jadi nggak pernah menimpa yang
    /// lain. `false` berarti nggak bisa, dan belum ada yang berubah.
    fn pick(
        &self,
        place: Place,
        old: &Paper,
        a: usize,
        b: usize,
        cancel: &Cancel,
    ) -> Result<bool, String> {
        let want = old.part(a, b);
        match place {
            Place::GoogleDocs => {
                self.enter(place, cancel)?;
                press("cmd+up")?;
                pause(60, cancel);
                for _ in 0..a {
                    press("alt+down")?;
                }
                for _ in a..b {
                    press("shift+alt+down")?;
                }
                if b < old.blocks.len() {
                    // Baris baru di ujungnya jangan ikut, supaya paragraf berikutnya nggak nyambung.
                    press("shift+left")?;
                }
                pause(120, cancel);
            }
            _ if !old.rich => {
                let Some(field) = self.field_now() else {
                    return Ok(false);
                };
                let long = |p: &Paper| p.to_text().encode_utf16().count();
                let start = match a {
                    0 => 0,
                    _ => long(&old.part(0, a)) + 1,
                };
                let range = objc2_core_foundation::CFRange {
                    location: start as isize,
                    length: long(&want) as isize,
                };
                let value =
                    unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&range).cast()) };
                let name = CFString::from_static_str("AXSelectedTextRange");
                let set = value.is_some_and(|v| unsafe {
                    field.set_attribute_value(&name, &v) == AXError::Success
                });
                if !set {
                    return Ok(false);
                }
                pause(40, cancel);
            }
            _ => return Ok(false),
        }
        let got = self.lift(place, cancel)?;
        Ok(got.is_some_and(|g| want.misses(&g).words_ok()))
    }

    /// Tempel dengan semua bentuk yang mungkin diminta app-nya.
    fn lay(&self, place: Place, paper: &Paper) -> Result<(), String> {
        if place == Place::Code || !paper.rich {
            clipboard::borrow(&paper.to_text());
        } else {
            let html = paper.to_html();
            // Browser cuma butuh HTML. App Mac biasanya lebih suka RTF.
            let rtf = match place {
                Place::App => convert(html.as_bytes(), "html", "rtf"),
                _ => None,
            };
            let mut kinds = vec![("public.html", html.into_bytes())];
            kinds.extend(rtf.map(|r| ("public.rtf", r)));
            clipboard::borrow_rich(&paper.to_text(), &kinds);
        }
        press("cmd+v")
    }

    /// Balikin dokumennya ke `old`. Hasilnya kalimat buat modelnya.
    fn undo(&self, place: Place, old: &Paper, why: &str, cancel: &Cancel) -> String {
        clipboard::give_back();
        let back = |p: Result<Paper, String>| p.is_ok_and(|p| old.misses(&p).words_ok());
        // Belum tentu ada yang berubah.
        let mut safe = back(self.whole(place, cancel));
        for _ in 0..3 {
            if safe {
                break;
            }
            let _ = press("cmd+z");
            pause(500, cancel);
            safe = back(self.whole(place, cancel));
        }
        if !safe {
            let again = press("cmd+a").and_then(|_| {
                pause(120, cancel);
                self.lay(place, old)
            });
            pause(1200, cancel);
            safe = again.is_ok() && back(self.whole(place, cancel));
            clipboard::give_back();
        }
        let _ = press("left");
        crate::log::write(&format!("tulisan dokumen dibatalkan, aman: {safe}"));
        match safe {
            true => format!("{why}. The document was put back exactly as it was before"),
            false => format!(
                "{why}, and it could not be put back automatically. Stop editing now and tell the \
                 user to open the version history or undo. A copy of the old text is in {}",
                copies().display()
            ),
        }
    }

    /// Ketikan pendek di posisi kursor. Yang panjang atau yang menimpa harus lewat `write_document`.
    pub(super) fn jot(&self, text: &str, wipe: bool, cancel: &Cancel) -> Result<Effect, String> {
        let body = text.trim_end_matches(['\n', '\r']);
        if wipe || body.contains('\n') || body.chars().count() > 120 {
            return Err(
                "NOT typed: this is a document. Use read_document, then write_document".into(),
            );
        }
        self.show(Show::Say { text: body.into() });
        self.still_front()?;
        if !body.is_empty() {
            clipboard::borrow(body);
            press("cmd+shift+v")?;
            pause(250, cancel);
            clipboard::give_back_later();
        }
        for _ in text[body.len()..].matches('\n') {
            press("return")?;
        }
        Ok(Effect::unsure(
            "typed at the cursor. This document does not show its text here, so do not type it \
             again. Use read_document to check",
        ))
    }

    /// Kursor lagi ada di dokumen yang teksnya nggak bisa dibaca lewat jalur biasa.
    pub(super) fn in_drawn_document(&self) -> bool {
        self.where_now().0 == Place::GoogleDocs
    }
}

/// Yang perlu diketahui modelnya, tanpa mengundang dia buat memoles terus.
fn report(misses: &Misses, lost: &[(usize, String)], notes: &[String]) -> Effect {
    let mut more = String::new();
    if !lost.is_empty() {
        let some: Vec<String> = lost.iter().take(6).map(|l| format!("{:?}", l.1)).collect();
        more += &format!(
            ". {} old lines were removed: {}",
            lost.len(),
            some.join(", ")
        );
    }
    if !notes.is_empty() {
        let some = notes.iter().take(8).cloned().collect::<Vec<_>>().join("; ");
        more += &format!(". Check that these changes were meant: {some}");
    }
    match misses.is_empty() {
        true => Effect::sure(format!(
            "read back and it matches{more}. This part is finished, do not polish it again"
        )),
        false => Effect::unsure(format!("written, but {misses}{more}")),
    }
}

fn copies() -> PathBuf {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    home.join("Library/Application Support/id.zeative.joki/dokumen")
}

/// Simpan isi dokumen sebelum disentuh, cuma di laptop ini. Yang disimpan 20 terakhir.
fn keep_copy(name: &str, paper: &Paper) {
    use std::os::unix::fs::PermissionsExt;
    let folder = copies();
    if std::fs::create_dir_all(&folder).is_err() || paper.blocks.is_empty() {
        return;
    }
    let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700));
    let clean: String = name
        .chars()
        .rev()
        .take(40)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let kind = if paper.rich { "html" } else { "txt" };
    let text = if paper.rich {
        paper.to_html()
    } else {
        paper.to_text()
    };
    let at = now.map_or(0, |d| d.as_secs());
    let path = folder.join(format!("{at}-{clean}.{kind}"));
    if std::fs::write(&path, text).is_ok() {
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    let mut all: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    all.sort();
    let extra = all.len().saturating_sub(20);
    for old in &all[..extra] {
        let _ = std::fs::remove_file(old);
    }
}
