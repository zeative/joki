//! Reads and writes documents through copy and paste. Works in any app whose content can be copied,
//! including those that draw their own text like Google Docs. Every write is read back, and undone
//! automatically if any content was lost.

use super::*;
use joki_core::paper::{from_html, Block, Desk, Draft, Edit, Kind, Misses, Op, Paper};

/// Apps whose text is code. The colours are only decoration, so the plain text is used.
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
    /// A web page with a text box.
    Web,
    Code,
    App,
}

fn read_board(kind: &str) -> Option<Vec<u8>> {
    let board = NSPasteboard::generalPasteboard();
    let data = board.dataForType(&NSString::from_str(kind))?;
    Some(data.to_vec()).filter(|d| !d.is_empty())
}

/// Converts between RTF and HTML using macOS's built-in tool.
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
                // The unsaved marker is not part of the name.
                let title = title.split(" — ").next().unwrap_or_default().to_string();
                (Place::App, format!("{name} {title}"))
            }
        }
    }

    /// The one currently focused, if it is a place to write.
    fn field_now(&self) -> Option<CFRetained<AXUIElement>> {
        let field = element_attr(&app_ax(self.front.get()), "AXFocusedUIElement")?;
        is_field(&text_attr(&field, "AXRole")).then_some(field)
    }

    /// Copies what is currently selected, with its formatting. `None` if nothing was copied. The
    /// copy is still on the clipboard, and the user's clipboard content has not been given back
    /// yet.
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
        // The content is placed piece by piece, so we wait until it is complete.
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
        Ok(Some(paper))
    }

    /// Enters the document body. Any open menu or dialog is closed first.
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

    /// Notion selects one block first, and the whole page only on the next press.
    fn select_all(&self, cancel: &Cancel) -> Result<(), String> {
        self.still_front()?;
        press("cmd+a")?;
        let (_, name) = self.where_now();
        if name.to_lowercase().contains("notion") {
            for _ in 0..2 {
                pause(90, cancel);
                press("cmd+a")?;
            }
        }
        Ok(())
    }

    /// All the content. `None` if nothing was copied. That can mean empty, or it can mean the
    /// cursor is not there, so it is never simply taken as empty.
    fn copy_all(&self, place: Place, cancel: &Cancel) -> Result<Option<Paper>, String> {
        for round in 0..2 {
            self.enter(place, cancel)?;
            self.select_all(cancel)?;
            pause(140 + 300 * round, cancel);
            if let Some(p) = self.lift(place, cancel)? {
                return Ok(Some(p));
            }
        }
        Ok(None)
    }

    fn whole(&self, place: Place, cancel: &Cancel) -> Result<Paper, String> {
        let got = self.copy_all(place, cancel);
        clipboard::give_back();
        got?.ok_or("nothing could be copied from this document".into())
    }

    /// The content of the document that is currently open, without moving the user's cursor if
    /// possible.
    pub(super) fn read_document(&self, from: usize, cancel: &Cancel) -> Result<Effect, String> {
        let (place, name) = self.where_now();
        let field = self.field_now();
        let spot = field.as_ref().and_then(|f| attr(f, "AXSelectedTextRange"));
        let copied = self.copy_all(place, cancel);
        clipboard::give_back();
        let blank = field
            .as_ref()
            .is_some_and(|f| text_attr(f, "AXValue").trim().is_empty());
        let paper = match copied? {
            Some(p) => p,
            None if blank || place == Place::GoogleDocs => {
                let _ = press("left");
                let mut e = Effect::unsure("nothing could be copied, so it is probably empty");
                e.output = "(the document is empty. Write it with lines \"end\")".into();
                return Ok(e);
            }
            None => return Err("the text could not be copied out of this app".into()),
        };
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

    /// The workspace for this document. Switching documents means starting from empty.
    fn desk(&self, name: &str) -> std::cell::RefMut<'_, Desk> {
        let mut desk = self.papers.borrow_mut();
        if desk.name != name {
            *desk = Desk::new(name);
        }
        desk
    }

    /// Changes the document in one go, then reads it back.
    pub(super) fn write_document(
        &self,
        edits: &[Edit],
        drop: bool,
        restore: bool,
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        let (place, name) = self.where_now();
        let copied = self.copy_all(place, cancel);
        *self.original.borrow_mut() = clipboard::snapshot();
        clipboard::give_back();
        let Some(old) = copied? else {
            return self.begin(place, &name, edits, cancel);
        };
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
        self.touched.set(0);
        let got = match self.put(place, &old, &new, cancel) {
            Ok(got) => got,
            Err(e) => return Err(self.undo(place, &old, &e, cancel)),
        };
        let misses = new.misses(&got);
        // Anything lost beyond what was requested means the paste had a problem.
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

    /// The keys that change the document's content.
    fn change(&self, keys: &str) -> Result<(), String> {
        self.still_front()?;
        self.touched.set(self.touched.get() + 1);
        press(keys)
    }

    /// Writes in a document that seems empty. Never uses "select all", so if it turns out to have
    /// content, the content is safe.
    fn begin(
        &self,
        place: Place,
        name: &str,
        edits: &[Edit],
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        let new = Paper::empty(place != Place::Code).apply(edits)?;
        self.enter(place, cancel)?;
        press("cmd+down")?;
        pause(60, cancel);
        self.lay(place, &new)?;
        pause(900, cancel);
        clipboard::give_back();
        let mut got = self.whole(place, cancel)?;
        if place == Place::GoogleDocs && !new.misses(&got).shapes.is_empty() {
            self.shape(&got, &new, cancel)?;
            got = self.whole(place, cancel)?;
        }
        press("left")?;
        let mut effect = report(&new.misses(&got), &[], &[]);
        effect.output = got.show(1, 24_000);
        self.desk(name).seen = Some(got);
        Ok(effect)
    }

    /// Changes the document into `new`, then reads the final result.
    fn put(
        &self,
        place: Place,
        old: &Paper,
        new: &Paper,
        cancel: &Cancel,
    ) -> Result<Paper, String> {
        let native = place == Place::GoogleDocs && (old.is_native() || new.is_native());
        match native {
            // Checkboxes, images and cards in Google Docs cannot be created through HTML. So what
            // did not change is left alone, and what moved is copied in its original form.
            true => {
                let mut now = old.clone();
                for op in old.steps(new) {
                    if cancel.is_cancelled() {
                        return Err("stopped by the user".into());
                    }
                    self.step(&now, &op, cancel)?;
                    now = now.after(&op);
                }
            }
            false => self.swap(place, old, new, cancel)?,
        }
        let mut got = self.settled(place, new, cancel)?;
        if place == Place::GoogleDocs && new.misses(&got).words_ok() {
            // The paragraph formatting sometimes does not come along with the paste. It is fixed
            // with the shortcut.
            for _ in 0..2 {
                if new.misses(&got).shapes.is_empty() {
                    break;
                }
                self.shape(&got, new, cancel)?;
                got = self.settled(place, new, cancel)?;
            }
        }
        press("left")?;
        Ok(got)
    }

    /// Reads until the content matches or stops changing. Web apps process a paste later.
    fn settled(&self, place: Place, want: &Paper, cancel: &Cancel) -> Result<Paper, String> {
        let mut last: Option<Paper> = None;
        for round in 0..5u64 {
            pause(300 + 350 * round, cancel);
            if cancel.is_cancelled() {
                break;
            }
            let got = self.whole(place, cancel)?;
            let done = want.misses(&got).words_ok();
            let still = last.as_ref().is_some_and(|l| l.misses(&got).is_empty());
            if done || still && round > 1 {
                return Ok(got);
            }
            last = Some(got);
        }
        last.ok_or("it could not be read back".into())
    }

    /// One paste for the changed part, or for the whole thing if that part cannot be selected.
    fn swap(&self, place: Place, old: &Paper, new: &Paper, cancel: &Cancel) -> Result<(), String> {
        let (a, b, c) = old.changed(new);
        if a == b && a == c {
            return Ok(());
        }
        // What is inserted attaches to its neighbour, so the paragraph boundary is clear.
        let (a, b, c) = match a == b {
            true if a > 0 => (a - 1, b, c),
            true if b < old.blocks.len() => (a, b + 1, c + 1),
            _ => (a, b, c),
        };
        let small = b - a < old.blocks.len() && c > a;
        let exact = small
            && match place {
                Place::GoogleDocs => self.pick(old, a, b, false, cancel).is_ok(),
                _ => self.pick_plain(old, a, b, cancel)?,
            };
        let piece = match exact {
            true => new.part(a, c),
            false => {
                self.enter(place, cancel)?;
                self.select_all(cancel)?;
                pause(120, cancel);
                new.clone()
            }
        };
        self.still_front()?;
        if piece.blocks.is_empty() {
            return self.change("delete");
        }
        self.lay(place, &piece)?;
        pause(250, cancel);
        clipboard::give_back_later();
        Ok(())
    }

    /// Selects lines `a..b` in a plain text field. `false` means it cannot, and nothing has changed
    /// yet.
    fn pick_plain(&self, old: &Paper, a: usize, b: usize, cancel: &Cancel) -> Result<bool, String> {
        let Some(field) = self.field_now().filter(|_| !old.rich) else {
            return Ok(false);
        };
        let want = old.part(a, b);
        let long = |p: &Paper| p.to_text().encode_utf16().count();
        let start = match a {
            0 => 0,
            _ => long(&old.part(0, a)) + 1,
        };
        let range = objc2_core_foundation::CFRange {
            location: start as isize,
            length: long(&want) as isize,
        };
        let value = unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&range).cast()) };
        let name = CFString::from_static_str("AXSelectedTextRange");
        let set = value
            .is_some_and(|v| unsafe { field.set_attribute_value(&name, &v) == AXError::Success });
        if !set {
            return Ok(false);
        }
        pause(40, cancel);
        let got = self.lift(Place::Code, cancel)?;
        clipboard::give_back();
        Ok(got.is_some_and(|g| want.misses(&g).words_ok()))
    }

    /// Puts the cursor at the start of paragraph `at` in Google Docs. Only uses shortcuts that are
    /// actually documented.
    fn caret(&self, doc: &Paper, at: usize, cancel: &Cancel) -> Result<(), String> {
        self.enter(Place::GoogleDocs, cancel)?;
        press("cmd+up")?;
        pause(50, cancel);
        if at == 0 {
            return Ok(());
        }
        let ends = self.learn_stops(doc, cancel)?;
        press("cmd+up")?;
        for _ in 0..at {
            press("shift+alt+down")?;
        }
        press("right")?;
        if ends {
            press("right")?;
        }
        pause(40, cancel);
        Ok(())
    }

    /// Once only: does `shift+alt+down` stop at the end of the paragraph, or at the start of the
    /// next one?
    fn learn_stops(&self, doc: &Paper, cancel: &Cancel) -> Result<bool, String> {
        if let Some(known) = self.stops_at_end.get() {
            return Ok(known);
        }
        press("cmd+up")?;
        press("shift+alt+down")?;
        press("right")?;
        press("shift+right")?;
        pause(80, cancel);
        let got = self.lift(Place::GoogleDocs, cancel)?;
        clipboard::give_back();
        let next = doc.blocks.get(1).map(|b| b.inline().1).unwrap_or_default();
        let letter: String = got
            .iter()
            .flat_map(|p| &p.blocks)
            .map(|b| b.inline().1)
            .collect();
        let letter = letter.trim();
        // Hitting the first letter of the second paragraph means the cursor is already at the start
        // of that paragraph.
        let ends = letter.is_empty() || !next.trim().starts_with(letter);
        self.stops_at_end.set(Some(ends));
        crate::log::write(&format!(
            "shift+alt+down stops at the end of the paragraph: {ends}"
        ));
        Ok(ends)
    }

    /// Selects exactly paragraphs `a..b` in Google Docs, with or without the newline at the end. It
    /// is verified from the copy first, so it never overwrites anything else. The copy is left on
    /// the clipboard.
    fn pick(
        &self,
        doc: &Paper,
        a: usize,
        b: usize,
        newline: bool,
        cancel: &Cancel,
    ) -> Result<(), String> {
        let want = doc.part(a, b);
        self.caret(doc, a, cancel)?;
        for _ in a..b {
            press("shift+alt+down")?;
        }
        let ends = self.stops_at_end.get().unwrap_or(false);
        let last = b >= doc.blocks.len();
        match (newline, ends) {
            (true, true) if !last => press("shift+right")?,
            (false, false) if !last => press("shift+left")?,
            _ => {}
        }
        pause(90, cancel);
        let got = self.lift(Place::GoogleDocs, cancel)?;
        let empty = want.blocks.iter().all(Block::is_blank);
        let fits = match &got {
            Some(g) => want.misses(g).words_ok(),
            None => empty,
        };
        match fits {
            true => Ok(()),
            false => {
                let seen = got.map(|g| g.to_text()).unwrap_or_default();
                let seen: String = seen.chars().take(80).collect();
                Err(format!(
                    "lines {}-{b} could not be selected, got {seen:?}",
                    a + 1
                ))
            }
        }
    }

    /// One small change in Google Docs.
    fn step(&self, doc: &Paper, op: &Op, cancel: &Cancel) -> Result<(), String> {
        let place = Place::GoogleDocs;
        match op {
            Op::Retext { at, new } => {
                self.pick(doc, *at, at + 1, false, cancel)?;
                let (html, plain) = new.inline();
                clipboard::borrow_rich(&plain, &[("public.html", html.into_bytes())]);
                self.change("cmd+v")?;
            }
            Op::Copy { from, count, to } => {
                let mut end = from + count;
                if end >= doc.blocks.len() {
                    // The last paragraph has no newline, and without it the formatting does not get
                    // copied along.
                    press("cmd+down")?;
                    self.change("return")?;
                    end = doc.blocks.len();
                    let mut more = doc.clone();
                    more.blocks.push(Block::blank());
                    self.pick(&more, *from, end, true, cancel)?;
                } else {
                    self.pick(doc, *from, end, true, cancel)?;
                }
                let native = clipboard::snapshot();
                self.caret(doc, *to, cancel)?;
                clipboard::borrow_items(&native);
                self.change("cmd+v")?;
            }
            Op::Insert { to, new } => {
                let mut to = *to;
                let mut doc = doc.clone();
                let check = |b: &Block| matches!(b.kind, Kind::Check(_));
                for run in new.chunk_by(|a, b| check(a) == check(b)) {
                    self.insert(&doc, to, run, cancel)?;
                    pause(350, cancel);
                    doc = doc.after(&Op::Insert {
                        to,
                        new: run.to_vec(),
                    });
                    to += run.len();
                }
                clipboard::give_back();
                return Ok(());
            }
            Op::Delete { at, count } => {
                self.pick(doc, *at, at + count, true, cancel)?;
                self.still_front()?;
                self.change("delete")?;
            }
        }
        let _ = place;
        pause(320, cancel);
        clipboard::give_back();
        Ok(())
    }

    /// Writes several new blocks before paragraph `to`.
    fn insert(&self, doc: &Paper, to: usize, new: &[Block], cancel: &Cancel) -> Result<(), String> {
        let check = |i: usize| {
            doc.blocks
                .get(i)
                .is_some_and(|b| matches!(b.kind, Kind::Check(_)))
        };
        let checks = matches!(new[0].kind, Kind::Check(_));
        let plain = || {
            let lines = new.iter().map(|b| b.inline().1);
            lines.collect::<Vec<_>>().join("\n")
        };
        // A new checkbox line rides on the neighbouring checklist, so the formatting follows right
        // away.
        if checks && to > 0 && check(to - 1) {
            self.end_of(doc, to - 1, cancel)?;
            self.change("return")?;
            clipboard::borrow(&plain());
            return self.change("cmd+v");
        }
        if checks && check(to) {
            self.caret(doc, to, cancel)?;
            self.change("return")?;
            press("left")?;
            clipboard::borrow(&plain());
            return self.change("cmd+v");
        }
        // A plain empty paragraph first, so a heading stays a heading.
        if to > 0 {
            self.end_of(doc, to - 1, cancel)?;
            self.change("return")?;
            // Enter on an empty list line moves out one level.
            let above = &doc.blocks[to - 1];
            if above.is_list() {
                for _ in 0..=above.depth {
                    self.change("return")?;
                }
            }
        } else {
            self.caret(doc, 0, cancel)?;
            self.change("return")?;
            press("cmd+up")?;
            if doc.blocks.first().is_some_and(Block::is_list) {
                self.change("delete")?;
            }
            self.change("cmd+alt+0")?;
        }
        pause(60, cancel);
        if checks {
            clipboard::borrow(&plain());
        } else {
            let mut piece = Paper::empty(true);
            piece.blocks = new.to_vec();
            clipboard::borrow_rich(
                &piece.to_text(),
                &[("public.html", piece.to_html().into_bytes())],
            );
        }
        self.change("cmd+v")
    }

    /// The cursor at the end of paragraph `at`.
    fn end_of(&self, doc: &Paper, at: usize, cancel: &Cancel) -> Result<(), String> {
        self.pick(doc, at, at + 1, false, cancel)?;
        clipboard::give_back();
        press("right")?;
        pause(30, cancel);
        Ok(())
    }

    /// Fixes the paragraph formatting with Google Docs shortcuts.
    fn shape(&self, got: &Paper, want: &Paper, cancel: &Cancel) -> Result<(), String> {
        let wrong = got.reshape(want);
        // Consecutive ones of the same kind are done together, because the list key is a toggle.
        for run in wrong.chunk_by(|a, b| b.0 == a.0 + 1 && a.1 == b.1) {
            let (from, to) = (run[0].0, run[run.len() - 1].0 + 1);
            let checked = got.blocks[from..to]
                .iter()
                .all(|b| matches!(b.kind, Kind::Check(_)));
            let keys = match &run[0].1 {
                Kind::Heading(n) => format!("cmd+alt+{n}"),
                Kind::Text => "cmd+alt+0".into(),
                Kind::Number => "cmd+shift+7".into(),
                Kind::Bullet => "cmd+shift+8".into(),
                // One that is already a checkbox differs only in content, and that must be clicked.
                Kind::Check(_) if !checked => "cmd+shift+9".into(),
                _ => continue,
            };
            self.pick(got, from, to, false, cancel)?;
            clipboard::give_back();
            self.change(&keys)?;
            pause(150, cancel);
        }
        Ok(())
    }

    /// Pastes with every form the app might ask for.
    fn lay(&self, place: Place, paper: &Paper) -> Result<(), String> {
        if place == Place::Code || !paper.rich {
            clipboard::borrow(&paper.to_text());
        } else {
            let html = paper.to_html();
            // A browser only needs HTML. Mac apps usually prefer RTF.
            let rtf = match place {
                Place::App => convert(html.as_bytes(), "html", "rtf"),
                _ => None,
            };
            let mut kinds = vec![("public.html", html.into_bytes())];
            kinds.extend(rtf.map(|r| ("public.rtf", r)));
            clipboard::borrow_rich(&paper.to_text(), &kinds);
        }
        self.change("cmd+v")
    }

    /// Restores the document to `old`. The result is a sentence for the model.
    fn undo(&self, place: Place, old: &Paper, why: &str, cancel: &Cancel) -> String {
        clipboard::give_back();
        let back = |p: Result<Paper, String>| p.is_ok_and(|p| old.misses(&p).words_ok());
        // Something may not have changed at all.
        let mut safe = back(self.whole(place, cancel));
        // The stop button must not leave a half-finished document behind.
        let own = Cancel::default();
        let cancel = if cancel.is_cancelled() { &own } else { cancel };
        for round in 0..=self.touched.get() {
            if safe {
                break;
            }
            let _ = press("cmd+z");
            pause(if round < 3 { 450 } else { 250 }, cancel);
            safe = back(self.whole(place, cancel));
        }
        if !safe {
            // The original copy comes from the app itself, so checkboxes and images come back too.
            let again = self.select_all(cancel).and_then(|_| {
                pause(120, cancel);
                let original = self.original.borrow();
                match original.is_empty() {
                    true => self.lay(place, old),
                    false => {
                        clipboard::borrow_items(&original);
                        press("cmd+v")
                    }
                }
            });
            pause(1200, cancel);
            safe = again.is_ok() && back(self.whole(place, cancel));
            clipboard::give_back();
        }
        let _ = press("left");
        crate::log::write(&format!("document write cancelled, safe: {safe}"));
        match safe {
            true => format!("{why}. The document was put back exactly as it was before"),
            false => format!(
                "{why}, and it could not be put back automatically. Stop editing now and tell the \
                 user to open the version history or undo. A copy of the old text is in {}",
                copies().display()
            ),
        }
    }

    /// A short typing at the cursor position. Long ones, or ones that overwrite, must go through
    /// `write_document`.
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
            press("cmd+v")?;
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

    /// The cursor is in a document whose text cannot be read through the normal route.
    pub(super) fn in_drawn_document(&self) -> bool {
        self.where_now().0 == Place::GoogleDocs
    }
}

/// What the model needs to know, without inviting it to keep polishing.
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

/// Saves the document's content before it is touched, only on this Mac. The last 20 are kept.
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
