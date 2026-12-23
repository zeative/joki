//! A document as a list of numbered blocks, not a picture on the screen. The content is taken
//! through a copy, changed here, and then pasted once. So the model never has to drive the cursor.

use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text,
    Heading(u8),
    Bullet,
    Number,
    Check(bool),
    Quote,
    Code,
    Table,
    Rule,
}

impl Kind {
    fn is_list(&self) -> bool {
        matches!(self, Kind::Bullet | Kind::Number | Kind::Check(_))
    }

    /// The same kind. Checked and unchecked are still told apart.
    fn name(&self) -> String {
        match self {
            Kind::Text => "plain text".into(),
            Kind::Heading(n) => format!("heading {n}"),
            Kind::Bullet => "bullet".into(),
            Kind::Number => "numbered item".into(),
            Kind::Check(true) => "checked item".into(),
            Kind::Check(false) => "unchecked item".into(),
            Kind::Quote => "quote".into(),
            Kind::Code => "code".into(),
            Kind::Table => "table".into(),
            Kind::Rule => "line".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Block {
    pub kind: Kind,
    /// How deep it is in the list.
    pub depth: usize,
    /// The content, with **bold**, *italic*, and [link](url).
    pub text: String,
    /// The original HTML: the opening tag and the content. A block that is not changed is written
    /// back exactly like this, so the fonts, colors, and images are not lost.
    raw: Option<(String, String)>,
    /// Its number in the old document, if this block really came from there.
    old: Option<usize>,
}

/// One small change inside the document. What is not mentioned is not touched at all, so
/// checkmarks, comments, and images there are safe. The numbers refer to the content at the time
/// the step is run.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Replace the text of paragraph `at`. The form stays.
    Retext {
        at: usize,
        new: Block,
    },
    /// Copy `count` paragraphs starting at `from` with their original form to before paragraph
    /// `to`.
    Copy {
        from: usize,
        count: usize,
        to: usize,
    },
    /// Write a new block before paragraph `to`.
    Insert {
        to: usize,
        new: Vec<Block>,
    },
    Delete {
        at: usize,
        count: usize,
    },
}

impl PartialEq for Block {
    fn eq(&self, o: &Self) -> bool {
        self.kind == o.kind && self.depth == o.depth && self.text == o.text
    }
}

#[derive(Clone, Debug, Default)]
pub struct Paper {
    pub blocks: Vec<Block>,
    /// `false`: plain text, like code. The markdown marks mean nothing.
    pub rich: bool,
    /// The style rules used by the original HTML.
    head: String,
}

/// One change. `lines`: "all", "4", "4-9", "after 4", "start", or "end".
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Edit {
    #[serde(default)]
    pub lines: String,
    /// The first few words of the line being replaced, so that a wrong number is detected.
    #[serde(default)]
    pub was: String,
    #[serde(default)]
    pub text: String,
}

/// Only the letters and digits. Quotation marks, spaces, and capitalization are often changed by
/// the app itself.
fn bare(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    // The link address is not visible on the screen.
    while let Some(i) = rest.find("](") {
        out.push_str(&rest[..i]);
        rest = rest[i + 2..].split_once(')').map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    let out = out.replace("<br>", " ");
    let kept: String = out.chars().filter(|c| c.is_alphanumeric()).collect();
    match kept.is_empty() {
        true => out.split_whitespace().collect(),
        false => kept.to_lowercase(),
    }
}

impl Block {
    fn new(kind: Kind, depth: usize, text: impl Into<String>) -> Self {
        Self {
            kind,
            depth,
            text: text.into(),
            raw: None,
            old: None,
        }
    }

    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty() && self.kind != Kind::Rule
    }

    /// The content only, without the paragraph form: its HTML and plain text.
    pub fn inline(&self) -> (String, String) {
        let html = format!(
            "<meta charset=\"utf-8\"><span>{}</span>",
            inline_html(&self.text)
        );
        let mut plain = String::new();
        let mut rest = html.as_str();
        while let Some((t, end)) = token(rest, 0) {
            if let Token::Text(s) = t {
                plain += &unescape(s);
            }
            rest = &rest[end..];
        }
        (html, plain)
    }

    pub fn blank() -> Self {
        Self::new(Kind::Text, 0, "")
    }

    pub fn is_list(&self) -> bool {
        self.kind.is_list()
    }

    fn markdown(&self) -> String {
        let pad = "  ".repeat(self.depth);
        match &self.kind {
            Kind::Text | Kind::Table => self.text.clone(),
            Kind::Heading(n) => format!("{} {}", "#".repeat(usize::from(*n)), self.text),
            Kind::Bullet => format!("{pad}- {}", self.text),
            Kind::Number => format!("{pad}1. {}", self.text),
            Kind::Check(true) => format!("{pad}- [x] {}", self.text),
            Kind::Check(false) => format!("{pad}- [ ] {}", self.text),
            Kind::Quote => format!("> {}", self.text),
            Kind::Code => format!("```\n{}\n```", self.text),
            Kind::Rule => "---".into(),
        }
    }
}

impl Paper {
    pub fn plain(text: &str) -> Self {
        let text = text.replace("\r\n", "\n");
        let lines = text.strip_suffix('\n').unwrap_or(&text).split('\n');
        Self {
            blocks: lines.map(|l| Block::new(Kind::Text, 0, l)).collect(),
            rich: false,
            head: String::new(),
        }
    }

    /// The content with numbers in front, starting from block `from`, up to roughly `most`
    /// characters.
    pub fn show(&self, from: usize, most: usize) -> String {
        let mut out = String::new();
        for (i, b) in self.blocks.iter().enumerate().skip(from.max(1) - 1) {
            if out.len() > most {
                let left = self.blocks.len() - i;
                out += &format!("({left} more lines, read again from line {})\n", i + 1);
                break;
            }
            out += &format!("{}| {}\n", i + 1, b.markdown().replace('\n', "\n   "));
        }
        out
    }

    pub fn words(&self) -> usize {
        let count = |b: &Block| b.text.split_whitespace().count();
        self.blocks.iter().map(count).sum()
    }

    fn parse(&self, text: &str) -> Result<Vec<Block>, String> {
        // The numbers from the reading result tend to get written again.
        let numbered = |l: &str| {
            let (n, _) = l.split_once('|')?;
            n.trim().parse::<usize>().ok()
        };
        let lines: Vec<&str> = text.trim_matches('\n').split('\n').collect();
        let copied = lines.iter().filter(|l| !l.trim().is_empty()).all(|l| {
            let dent = l.starts_with("   ");
            numbered(l).is_some() || dent
        }) && numbered(lines[0]).is_some();
        let text: String = match copied {
            true => lines
                .iter()
                .map(|l| match numbered(l) {
                    Some(_) => l
                        .split_once('|')
                        .map_or("", |(_, r)| r.strip_prefix(' ').unwrap_or(r)),
                    None => l.trim_start(),
                })
                .collect::<Vec<_>>()
                .join("\n"),
            false => text.into(),
        };
        let fresh = |t: &str| match self.rich {
            true => from_markdown(t),
            false if t.is_empty() => vec![],
            false => Self::plain(t).blocks,
        };
        // "@12" or "@12-14" means that old line is used exactly. A line that only moved does not
        // need to be rewritten, so it cannot be mistyped.
        let kept = |l: &str| -> Option<(usize, usize)> {
            let l = l.trim().strip_prefix('@')?;
            let (a, b) = l.split_once('-').unwrap_or((l, l));
            let (a, b) = (
                a.trim().parse().ok()?,
                b.trim().trim_start_matches('@').parse().ok()?,
            );
            Some((a, b))
        };
        let mut out = vec![];
        let mut mine: Vec<&str> = vec![];
        let mut code = false;
        for l in text.split('\n') {
            code ^= self.rich && l.trim_start().starts_with("```");
            match kept(l).filter(|_| !code) {
                Some((a, b)) => {
                    if a < 1 || b > self.blocks.len() || a > b {
                        return Err(format!(
                            "{:?} points outside the document, which has {} lines",
                            l.trim(),
                            self.blocks.len()
                        ));
                    }
                    if !mine.is_empty() {
                        out.extend(fresh(&mine.join("\n")));
                        mine.clear();
                    }
                    out.extend(self.own(a - 1, b));
                }
                None => mine.push(l),
            }
        }
        if !mine.is_empty() {
            out.extend(fresh(&mine.join("\n")));
        }
        Ok(out)
    }

    /// The location meant. If the number is off but the words match in one other place, that place
    /// is used.
    fn aim(&self, e: &Edit) -> Result<(usize, usize), String> {
        let n = self.blocks.len();
        let (from, to) = place(&e.lines, n)?;
        let was = bare(&e.was);
        let named = e.lines.chars().any(|c| c.is_ascii_digit());
        if was.is_empty() || !named || from == to && from == 0 {
            return Ok((from, to));
        }
        // "after 4" refers to line 4, not the line after it.
        let own = if from == to { from - 1 } else { from };
        let fits = |b: &Block| bare(&b.text).starts_with(&was);
        if self.blocks.get(own).is_some_and(fits) {
            return Ok((from, to));
        }
        let mut all = self.blocks.iter().enumerate().filter(|(_, b)| fits(b));
        match (all.next(), all.next()) {
            (Some((i, _)), None) if i + to - own <= n => Ok((i + from - own, i + to - own)),
            _ => Err(format!(
                "line {} does not start with {:?}, it says {:?}. Check the line numbers",
                own + 1,
                e.was,
                self.blocks
                    .get(own)
                    .map(|b| b.text.chars().take(60).collect::<String>())
            )),
        }
    }

    /// The new document. All numbers refer to this document.
    pub fn apply(&self, edits: &[Edit]) -> Result<Paper, String> {
        let n = self.blocks.len();
        let mut spots = vec![];
        for e in edits {
            if e.lines.trim().is_empty() && n > 0 {
                // It used to be treated as "end", and a rewritten document came out duplicated.
                return Err(
                    "say which lines to change: \"4\", \"4-9\", \"after 4\", \"end\" or \"all\""
                        .into(),
                );
            }
            let (from, to) = self.aim(e)?;
            spots.push((from, to, self.parse(&e.text)?));
        }
        spots.sort_by_key(|s| (s.0, s.1));
        for w in spots.windows(2) {
            if w[0].1 > w[1].0 {
                return Err("two edits touch the same lines. Merge them into one".into());
            }
        }
        let mut out: Vec<Block> = vec![];
        let mut at = 0;
        for (from, to, new) in spots {
            out.extend(self.own(at, from));
            out.extend(new);
            at = to;
        }
        out.extend(self.own(at, n));
        // Lines with the same content keep their original form.
        let mut used: HashSet<usize> = out.iter().filter_map(|b| b.old).collect();
        for b in &mut out {
            if b.old.is_none() && !b.is_blank() {
                let all = self.blocks.iter().enumerate();
                let twin = all
                    .filter(|(i, _)| !used.contains(i))
                    .find(|(_, o)| *o == b);
                if let Some((i, o)) = twin {
                    used.insert(i);
                    b.raw.clone_from(&o.raw);
                    b.old = Some(i);
                }
            }
        }
        Ok(Paper {
            blocks: out,
            rich: self.rich,
            head: self.head.clone(),
        })
    }

    /// The slice `a..b` of this document.
    pub fn part(&self, a: usize, b: usize) -> Paper {
        Paper {
            blocks: self.blocks[a..b].to_vec(),
            rich: self.rich,
            head: self.head.clone(),
        }
    }

    pub fn empty(rich: bool) -> Self {
        Self {
            rich,
            ..Self::default()
        }
    }

    fn own(&self, a: usize, b: usize) -> impl Iterator<Item = Block> + '_ {
        self.blocks[a..b]
            .iter()
            .enumerate()
            .map(move |(i, b)| Block {
                old: Some(a + i),
                ..b.clone()
            })
    }

    /// The small steps from this document to `new`. The old content is deleted last, after its copy
    /// is in the new place.
    pub fn steps(&self, new: &Paper) -> Vec<Op> {
        #[derive(Clone, Copy, PartialEq)]
        enum Id {
            Old(usize),
            New(usize),
        }
        let want: Vec<Option<usize>> = new.blocks.iter().map(|b| b.old).collect();
        // Those whose order does not change stay where they are.
        let mut stay: Vec<Option<usize>> = rising(&want);
        let used: HashSet<usize> = want.iter().flatten().copied().collect();
        // Between two that stay: old lines that are dropped are paired with new lines of the same
        // form. Only the text needs to be replaced.
        let mut from = 0;
        let mut j = 0;
        while j < stay.len() {
            let end = (j..stay.len())
                .find(|k| stay[*k].is_some())
                .unwrap_or(stay.len());
            let last = stay
                .get(end)
                .copied()
                .flatten()
                .unwrap_or(self.blocks.len());
            let mut spare = (from..last).filter(|i| !used.contains(i)).peekable();
            for k in j..end {
                let b = &new.blocks[k];
                if want[k].is_some() || b.is_blank() {
                    continue;
                }
                let fits = |i: &usize| {
                    let o = &self.blocks[*i];
                    !o.is_blank()
                        && o.kind == b.kind
                        && o.depth == b.depth
                        && !matches!(o.kind, Kind::Table | Kind::Rule | Kind::Code)
                };
                if let Some(i) = spare.by_ref().find(fits) {
                    stay[k] = Some(i);
                }
            }
            from = last + 1;
            j = end + 1;
        }
        let mut now: Vec<Id> = (0..self.blocks.len()).map(Id::Old).collect();
        let mut out = vec![];
        let mut at = 0;
        let mut j = 0;
        while j < want.len() {
            if let Some(i) = stay[j] {
                at = now.iter().position(|x| *x == Id::Old(i)).unwrap_or(at);
                if want[j].is_none() {
                    out.push(Op::Retext {
                        at,
                        new: new.blocks[j].clone(),
                    });
                }
                now[at] = Id::New(j);
                at += 1;
                j += 1;
                continue;
            }
            // Several consecutive lines at once.
            let next = |k: usize| k < want.len() && stay[k].is_none();
            let mut end = j + 1;
            match want[j] {
                Some(i) => {
                    let from = now.iter().position(|x| *x == Id::Old(i));
                    let Some(from) = from else {
                        // A line that was requested twice, and whose original is already marked.
                        // Written anew.
                        out.push(Op::Insert {
                            to: at,
                            new: vec![new.blocks[j].clone()],
                        });
                        now.insert(at, Id::New(j));
                        (at, j) = (at + 1, j + 1);
                        continue;
                    };
                    while next(end)
                        && want[end] == Some(i + end - j)
                        && now.get(from + end - j) == Some(&Id::Old(i + end - j))
                    {
                        end += 1;
                    }
                    out.push(Op::Copy {
                        from,
                        count: end - j,
                        to: at,
                    });
                }
                None => {
                    while next(end) && want[end].is_none() {
                        end += 1;
                    }
                    out.push(Op::Insert {
                        to: at,
                        new: new.blocks[j..end].to_vec(),
                    });
                }
            }
            for (k, x) in (j..end).enumerate() {
                now.insert(at + k, Id::New(x));
            }
            at += end - j;
            j = end;
        }
        // From the bottom, so the numbers above it do not shift.
        let mut i = now.len();
        while i > 0 {
            let end = i;
            while i > 0 && matches!(now[i - 1], Id::Old(_)) {
                i -= 1;
            }
            if i < end {
                out.push(Op::Delete {
                    at: i,
                    count: end - i,
                });
            }
            i = i.saturating_sub(1);
        }
        out
    }

    /// The document after one step.
    pub fn after(&self, op: &Op) -> Paper {
        let mut p = self.clone();
        match op {
            Op::Retext { at, new } => p.blocks[*at] = new.clone(),
            Op::Copy { from, count, to } => {
                let some = self.blocks[*from..from + count].to_vec();
                p.blocks.splice(to..to, some);
            }
            Op::Insert { to, new } => drop(p.blocks.splice(to..to, new.iter().cloned())),
            Op::Delete { at, count } => drop(p.blocks.drain(*at..at + count)),
        }
        p
    }

    /// There is content that only the app itself can make: checkmarks, images, or smart cards. Such
    /// content breaks if the document is pasted again from HTML.
    pub fn is_native(&self) -> bool {
        self.blocks.iter().any(|b| {
            let inner = b.raw.as_ref().map(|r| r.1.as_str()).unwrap_or_default();
            matches!(b.kind, Kind::Check(_))
                || inner.contains("data-rich-links")
                || inner.contains("<img") && b.text.contains("(image")
        })
    }

    /// The form of paragraph `at` in this document that does not match what `want` asks for.
    pub fn reshape(&self, want: &Paper) -> Vec<(usize, Kind)> {
        let full = |p: &Paper| -> Vec<usize> {
            (0..p.blocks.len())
                .filter(|i| !p.blocks[*i].is_blank())
                .collect()
        };
        let (mine, theirs) = (full(self), full(want));
        if mine.len() != theirs.len() {
            return vec![];
        }
        let pairs = mine.into_iter().zip(theirs);
        pairs
            .filter(|(a, b)| self.blocks[*a].kind != want.blocks[*b].kind)
            .map(|(a, b)| (a, want.blocks[b].kind.clone()))
            .collect()
    }

    /// The part that really changed: old blocks `a..b` became new blocks `a..c`.
    pub fn changed(&self, new: &Paper) -> (usize, usize, usize) {
        let (old, new) = (&self.blocks, &new.blocks);
        let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let room = old.len().min(new.len()) - same;
        let back = old.iter().rev().zip(new.iter().rev());
        let tail = back.take(room).take_while(|(a, b)| a == b).count();
        (same, old.len() - tail, new.len() - tail)
    }

    /// Lines from this document that no longer exist in `new` and were not rewritten. Compared per
    /// line: "UI" that happens to be inside "Suite" proves nothing.
    pub fn lost(&self, new: &Paper) -> Vec<(usize, String)> {
        let words = |s: &str| -> Vec<String> {
            let w = s.replace("<br>", " ").to_lowercase();
            w.split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(String::from)
                .collect()
        };
        let fresh: Vec<(String, Vec<String>)> = new
            .blocks
            .iter()
            .filter(|b| !b.is_blank())
            .map(|b| (bare(&b.text), words(&b.text)))
            .collect();
        // Identical lines are paired one by one, so that a duplicate that is reduced to one is
        // detected.
        let mut spare: HashMap<&str, usize> = HashMap::new();
        for (text, _) in &fresh {
            *spare.entry(text).or_default() += 1;
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut out = vec![];
        for (i, b) in self.blocks.iter().enumerate() {
            let text = bare(&b.text);
            if b.is_blank() || text.is_empty() {
                continue;
            }
            if let Some(n) = spare.get_mut(text.as_str()).filter(|n| **n > 0) {
                *n -= 1;
                seen.insert(text);
                continue;
            }
            // Its twin is still there. A duplicate line that was tidied up is not lost content.
            if seen.contains(&text) {
                continue;
            }
            let own = words(&b.text);
            let kept = fresh.iter().any(|(_, w)| {
                // Merged whole into another line.
                let whole = w.windows(own.len().max(1)).any(|p| p == own.as_slice());
                let big = |w: &&String| w.chars().count() > 2;
                let (mine, theirs): (HashSet<_>, HashSet<_>) = (
                    own.iter().filter(big).collect(),
                    w.iter().filter(big).collect(),
                );
                let same = mine.intersection(&theirs).count();
                whole || mine.len() >= 2 && same * 10 >= mine.len() * 6
            });
            if !kept {
                out.push((i + 1, b.text.chars().take(90).collect()));
            }
        }
        out
    }

    /// What changed silently even though the sentence still appears to be there: numbers, dates,
    /// links, and checkmarks.
    pub fn slips(&self, new: &Paper) -> Vec<String> {
        let mut out = vec![];
        let links = |p: &Paper| -> Vec<String> {
            let text = p
                .blocks
                .iter()
                .map(|b| b.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let parts = text.split("](").skip(1);
            parts
                .filter_map(|p| Some(p.split_once(')')?.0.to_string()))
                .collect()
        };
        // Numbers inside a sentence, without thousands separators. The link parentheses are removed
        // first.
        let numbers = |p: &Paper| -> Vec<(String, String)> {
            let mut all = vec![];
            for b in &p.blocks {
                let mut text = b.text.clone();
                while let Some(i) = text.find("](") {
                    let end = text[i..].find(')').map_or(text.len(), |e| i + e + 1);
                    text.replace_range(i..end, "");
                }
                for w in text.split_whitespace() {
                    let digits: String = w.chars().filter(char::is_ascii_digit).collect();
                    if !digits.is_empty() {
                        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
                        all.push((digits, w.to_string()));
                    }
                }
            }
            all
        };
        let (old, now) = (numbers(self), numbers(new));
        for (digits, word) in &old {
            if !now.iter().any(|n| n.0 == *digits) && !out.contains(&format!("{word} is gone")) {
                out.push(format!("{word} is gone"));
            }
        }
        for (digits, word) in &now {
            if !old.iter().any(|o| o.0 == *digits) && digits.len() > 1 {
                out.push(format!("{word} is new"));
            }
        }
        let now = links(new);
        let gone = links(self).into_iter().filter(|l| !now.contains(l));
        out.extend(gone.map(|l| format!("the link {l} is gone")));
        for b in &self.blocks {
            let Kind::Check(on) = b.kind else { continue };
            let text = bare(&b.text);
            let twin = new.blocks.iter().filter(|n| bare(&n.text) == text);
            let mut states = twin.map(|n| &n.kind).peekable();
            if states.peek().is_none() || states.any(|k| *k == Kind::Check(on)) {
                continue;
            }
            let short: String = b.text.chars().take(60).collect();
            out.push(match on {
                true => format!("{short:?} was checked and is not any more"),
                false => format!("{short:?} was an unchecked item and is not any more"),
            });
        }
        out
    }

    /// A fingerprint of the content, to know when the document returns to an earlier version.
    fn print(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        for b in self.blocks.iter().filter(|b| !b.is_blank()) {
            (bare(&b.text), b.kind.name(), b.depth).hash(&mut h);
        }
        h.finish()
    }

    /// The difference between the requested document (`self`) and the one that actually resulted.
    /// Empty means an exact match.
    pub fn misses(&self, got: &Paper) -> Misses {
        fn list(p: &Paper) -> Vec<(String, &Block)> {
            let full = p.blocks.iter().filter(|b| !b.is_blank());
            full.map(|b| (bare(&b.text), b))
                .filter(|b| !b.0.is_empty())
                .collect()
        }
        let (want, have) = (list(self), list(got));
        // Lines that are the same in both, in order.
        let (w, h) = (want.len(), have.len());
        let mut best = vec![vec![0u16; h + 1]; w + 1];
        for i in (0..w).rev() {
            for j in (0..h).rev() {
                best[i][j] = match want[i].0 == have[j].0 {
                    true => best[i + 1][j + 1] + 1,
                    false => best[i + 1][j].max(best[i][j + 1]),
                };
            }
        }
        let mut out = Misses::default();
        let short = |b: &Block| b.text.chars().take(80).collect::<String>();
        let (mut i, mut j) = (0, 0);
        while i < w || j < h {
            if i < w && j < h && want[i].0 == have[j].0 {
                let (a, b) = (want[i].1, have[j].1);
                let shape = |k: &Kind| match k {
                    // The document title and a level-one heading are often swapped, and it does not
                    // matter.
                    Kind::Heading(n) => Kind::Heading((*n).max(2)),
                    k => k.clone(),
                };
                if self.rich && got.rich && shape(&a.kind) != shape(&b.kind) {
                    out.shapes.push(format!(
                        "{:?} should be a {} but is a {}",
                        short(a),
                        a.kind.name(),
                        b.kind.name()
                    ));
                }
                (i, j) = (i + 1, j + 1);
            } else if j >= h || i < w && best[i + 1][j] >= best[i][j + 1] {
                out.missing.push(short(want[i].1));
                i += 1;
            } else {
                out.extra.push(short(have[j].1));
                j += 1;
            }
        }
        out
    }

    pub fn to_text(&self) -> String {
        let line = |b: &Block| match self.rich {
            true => b.markdown(),
            false => b.text.clone(),
        };
        self.blocks.iter().map(line).collect::<Vec<_>>().join("\n")
    }

    pub fn to_html(&self) -> String {
        let mut out = format!("<meta charset=\"utf-8\">{}", self.head);
        // For each level: the closing tag of the list. List items are left open, in case they have
        // children.
        let mut open: Vec<&str> = vec![];
        for b in &self.blocks {
            let level = if b.kind.is_list() { b.depth + 1 } else { 0 };
            let tag = if b.kind == Kind::Number { "ol" } else { "ul" };
            while open.len() > level || open.len() == level && level > 0 && open[level - 1] != tag {
                out += &format!("</li></{}>", open.pop().unwrap_or("ul"));
            }
            if level > 0 && open.len() == level {
                out += "</li>";
            }
            while open.len() < level {
                // A skipped level still needs a wrapper item.
                if open.len() + 1 < level && open.is_empty() {
                    out += &format!("<{tag}><li>");
                } else {
                    out += &format!("<{tag}>");
                }
                open.push(tag);
            }
            out += &b.html();
        }
        while let Some(tag) = open.pop() {
            out += &format!("</li></{tag}>");
        }
        out
    }
}

/// The document Joki is working on, and everything that has happened to it.
#[derive(Default)]
pub struct Desk {
    /// The address or title.
    pub name: String,
    /// The content the model last saw. The line numbers refer to this.
    pub seen: Option<Paper>,
    /// The content before Joki changed anything.
    pub before: Option<Paper>,
    /// All the versions that have existed.
    versions: Vec<u64>,
}

/// Why the writing was not carried out.
#[derive(Debug, PartialEq)]
pub struct Refusal {
    pub why: String,
    /// Its current content needs to be shown again.
    pub show: bool,
}

/// The plan for the writing: the new content, and what the model needs to know.
#[derive(Debug)]
pub struct Draft {
    pub paper: Paper,
    pub lost: Vec<(usize, String)>,
    pub notes: Vec<String>,
}

impl Desk {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// Judge the change before touching the document. `now`: the content that was just copied.
    pub fn draft(
        &self,
        now: &Paper,
        edits: &[Edit],
        drop: bool,
        restore: bool,
    ) -> Result<Draft, Refusal> {
        let no = |why: String| Refusal { why, show: false };
        if restore {
            let paper = self.before.clone().ok_or_else(|| {
                no("this document was not changed yet, so there is nothing to put back".into())
            })?;
            return Ok(Draft {
                paper,
                lost: vec![],
                notes: vec![],
            });
        }
        if edits.is_empty() {
            return Err(no("there are no edits".into()));
        }
        let place = |e: &Edit| e.lines.trim().to_lowercase();
        let blind = now.blocks.is_empty() || edits.iter().all(|e| place(e) == "end");
        let same = self.seen.as_ref().is_some_and(|s| s.misses(now).words_ok());
        if !same && !blind {
            let why = match self.seen {
                None => "you have not read this document yet",
                Some(_) => "the document changed since you read it",
            };
            return Err(Refusal {
                why: format!("{why}. Its lines are below, send the edits again with these numbers"),
                show: true,
            });
        }
        let paper = now.apply(edits).map_err(no)?;
        let print = paper.print();
        if print == now.print() {
            return Err(no(
                "the document already says exactly that. This part is finished, go on".into(),
            ));
        }
        if self.versions.contains(&print) {
            return Err(no(
                "that puts back a version you already replaced. You are going in circles: keep \
                 what is there now and finish, or ask the user which one they want"
                    .into(),
            ));
        }
        let lost = now.lost(&paper);
        let full = now.blocks.iter().filter(|b| !b.is_blank()).count();
        let whole = edits
            .iter()
            .any(|e| ["all", "whole", "everything"].contains(&place(e).as_str()));
        // Lines that were deleted on purpose one by one are fine. What disappears during a rewrite
        // is almost always forgotten.
        let meant = !whole
            && edits
                .iter()
                .all(|e| !e.text.trim().is_empty() || lost.len() <= 2);
        if !drop && !lost.is_empty() && (whole || !meant || lost.len() * 4 > full) {
            let some: Vec<String> = lost
                .iter()
                .take(25)
                .map(|(i, l)| format!("{i} {l:?}"))
                .collect();
            return Err(no(format!(
                "{} of {full} lines would disappear: {}. Put them in, for example as `@{}` on its \
                 own line, or set drop to true if the user asked to remove them",
                lost.len(),
                some.join(", "),
                lost[0].0
            )));
        }
        let notes = now.slips(&paper);
        Ok(Draft { paper, lost, notes })
    }

    /// The writing succeeded. `old`: the previous content, `got`: what was read back.
    pub fn wrote(&mut self, old: &Paper, got: Paper) {
        self.versions.push(old.print());
        self.seen = Some(got);
    }
}

/// The difference between what was requested and what resulted.
#[derive(Debug, Default, PartialEq)]
pub struct Misses {
    pub missing: Vec<String>,
    pub extra: Vec<String>,
    /// The text is right, the form is different.
    pub shapes: Vec<String>,
}

impl Misses {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.extra.is_empty() && self.shapes.is_empty()
    }

    pub fn words_ok(&self) -> bool {
        self.missing.is_empty() && self.extra.is_empty()
    }
}

impl std::fmt::Display for Misses {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut parts = vec![];
        for (name, l) in [("missing", &self.missing), ("not asked for", &self.extra)] {
            if !l.is_empty() {
                let some: Vec<String> = l.iter().take(8).map(|s| format!("{s:?}")).collect();
                parts.push(format!("{} lines {name}: {}", l.len(), some.join(", ")));
            }
        }
        if !self.shapes.is_empty() {
            let some = self.shapes.iter().take(8).cloned().collect::<Vec<_>>();
            parts.push(some.join("; "));
        }
        write!(f, "{}", parts.join(". "))
    }
}

impl Block {
    fn html(&self) -> String {
        let (tag, extra) = match &self.kind {
            Kind::Text => ("p", String::new()),
            Kind::Heading(n) => (
                ["h1", "h2", "h3", "h4", "h5", "h6"][usize::from(n - 1).min(5)],
                String::new(),
            ),
            Kind::Check(on) => ("li", format!(" role=\"checkbox\" aria-checked=\"{on}\"")),
            Kind::Bullet | Kind::Number => ("li", String::new()),
            Kind::Quote => ("blockquote", String::new()),
            Kind::Code => ("pre", String::new()),
            Kind::Table => ("table", String::new()),
            Kind::Rule => return "<hr>".into(),
        };
        // List items are closed later.
        let end = match self.kind.is_list() {
            true => String::new(),
            false => format!("</{tag}>"),
        };
        if let Some((open, inner)) = &self.raw {
            return format!("{open}{inner}{end}");
        }
        let inner = match &self.kind {
            Kind::Code => escape(&self.text),
            Kind::Table => table_html(&self.text),
            _ if self.is_blank() => "<br>".into(),
            _ => inline_html(&self.text),
        };
        format!("<{tag}{extra}>{inner}{end}")
    }
}

/// The longest increasing sequence. Those that do not take part become `None`.
fn rising(want: &[Option<usize>]) -> Vec<Option<usize>> {
    let mut best: Vec<(usize, Option<usize>)> = vec![(0, None); want.len()];
    for i in 0..want.len() {
        let Some(w) = want[i] else { continue };
        best[i] = (1, None);
        for j in 0..i {
            if want[j].is_some_and(|v| v < w) && best[j].0 + 1 > best[i].0 {
                best[i] = (best[j].0 + 1, Some(j));
            }
        }
    }
    let mut out = vec![None; want.len()];
    let mut at = (0..want.len())
        .filter(|i| want[*i].is_some())
        .max_by_key(|i| best[*i].0);
    while let Some(i) = at {
        out[i] = want[i];
        at = best[i].1;
    }
    out
}

/// From `lines` to the slice `[from, to)`.
fn place(lines: &str, n: usize) -> Result<(usize, usize), String> {
    let s = lines.trim().to_lowercase();
    let nums: Vec<usize> = s
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|d| d.parse().ok())
        .collect();
    let inside = |i: usize| match (1..=n).contains(&i) {
        true => Ok(i),
        false => Err(format!("there is no line {i}, the document has {n} lines")),
    };
    match (nums.as_slice(), s.as_str()) {
        ([], "all" | "whole" | "everything" | "*") => Ok((0, n)),
        ([], "end" | "after" | "append" | "bottom" | "") => Ok((n, n)),
        ([], "start" | "top" | "begin" | "beginning") => Ok((0, 0)),
        ([0], _) => Ok((0, 0)),
        ([i], s) if s.contains("after") => Ok((inside(*i)?, *i)),
        ([i], s) if s.contains("before") => Ok((inside(*i)? - 1, i - 1)),
        ([i], _) => Ok((inside(*i)? - 1, *i)),
        ([a, b], _) if a <= b => Ok((inside(*a)? - 1, inside(*b)?)),
        _ => Err(format!(
            "{lines:?} is not a place in the document. Use \"4\", \"4-9\", \"after 4\", \"start\", \"end\" or \"all\""
        )),
    }
}

fn from_markdown(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let body = line.trim();
        if body.is_empty() {
            continue;
        }
        let dent: usize = line
            .chars()
            .take_while(|c| c.is_whitespace())
            .map(|c| if c == '\t' { 2 } else { 1 })
            .sum();
        if let Some(fence) = body.strip_prefix("```") {
            // ```one line``` is rare, but it exists.
            let mut code = vec![];
            if let Some(one) = fence.strip_suffix("```").filter(|o| !o.is_empty()) {
                code.push(one);
            } else {
                for l in lines.by_ref() {
                    if l.trim_start().starts_with("```") {
                        break;
                    }
                    code.push(l);
                }
            }
            out.push(Block::new(Kind::Code, 0, code.join("\n")));
            continue;
        }
        if body.starts_with('|') && body.ends_with('|') && body.len() > 2 {
            let mut rows = vec![body.to_string()];
            while let Some(l) = lines.next_if(|l| l.trim().starts_with('|')) {
                rows.push(l.trim().into());
            }
            let rule = |r: &String| r.chars().all(|c| "|-: ".contains(c));
            rows.retain(|r| !rule(r));
            out.push(Block::new(Kind::Table, 0, rows.join("\n")));
            continue;
        }
        if body.len() >= 3
            && ["-", "*", "_"]
                .iter()
                .any(|m| body.replace([' '], "").replace(m, "").is_empty())
        {
            out.push(Block::new(Kind::Rule, 0, ""));
            continue;
        }
        let hashes = body.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && body[hashes..].starts_with(' ') {
            let text = body[hashes..].trim().trim_end_matches('#').trim();
            // A heading is already bold.
            let text = match text.strip_prefix("**").and_then(|t| t.strip_suffix("**")) {
                Some(t) if !t.contains("**") => t,
                _ => text,
            };
            out.push(Block::new(Kind::Heading(hashes as u8), 0, text));
            continue;
        }
        if let Some(q) = body.strip_prefix("> ") {
            out.push(Block::new(Kind::Quote, 0, q));
            continue;
        }
        let (kind, text) = item(body);
        // The depth compared with the list item above it, because the indentation can be 2, 3, or
        // 4.
        let depth = match kind.is_list() {
            false => 0,
            true => {
                let steps = dent.div_ceil(4).max(if dent >= 2 { dent / 2 } else { 0 });
                let above = out.last().filter(|b| b.kind.is_list());
                steps.min(above.map_or(0, |b| b.depth + 1))
            }
        };
        out.push(Block::new(kind, depth, text));
    }
    out
}

/// A list item or plain text.
fn item(body: &str) -> (Kind, &str) {
    let boxed = |s: &str| {
        let mut c = s.chars();
        let (a, mark, b) = (c.next()?, c.next()?, c.next()?);
        let rest = s.get(a.len_utf8() + mark.len_utf8() + b.len_utf8()..)?;
        let spaced = rest.is_empty() || rest.starts_with(' ');
        (a == '[' && b == ']' && spaced && " xXvV✓✔".contains(mark)).then_some(mark != ' ')
    };
    for (sign, on) in [
        ("☐", false),
        ("☑", true),
        ("✅", true),
        ("☒", true),
        ("⬜", false),
    ] {
        if let Some(rest) = body.strip_prefix(sign) {
            return (Kind::Check(on), rest.trim_start_matches('\u{fe0f}').trim());
        }
    }
    for sign in ["- ", "* ", "+ ", "• ", "– "] {
        if let Some(rest) = body.strip_prefix(sign).map(str::trim_start) {
            return match boxed(rest) {
                Some(on) => (
                    Kind::Check(on),
                    rest[3 + rest.chars().nth(1).map_or(1, char::len_utf8) - 1..].trim(),
                ),
                None => (Kind::Bullet, rest),
            };
        }
    }
    if let Some(on) = boxed(body) {
        let used: usize = body.chars().take(3).map(char::len_utf8).sum();
        return (Kind::Check(on), body[used..].trim());
    }
    let digits = body.chars().take_while(char::is_ascii_digit).count();
    let after = &body[digits..];
    if (1..=3).contains(&digits) && (after.starts_with(". ") || after.starts_with(") ")) {
        return (Kind::Number, after[2..].trim());
    }
    (Kind::Text, body)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// **bold**, *italic*, ~~strikethrough~~, `code`, and [link](url) become HTML. Unpaired marks are
/// left as they are.
fn inline_html(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    let mut before = ' ';
    while let Some(c) = rest.chars().next() {
        let pair = |mark: &str| {
            let inner = rest.strip_prefix(mark)?;
            let end = inner.find(mark)?;
            let text = &inner[..end];
            let tight = !text.is_empty() && !text.starts_with(' ') && !text.ends_with(' ');
            tight.then(|| (text, &inner[end + mark.len()..]))
        };
        let word = before.is_alphanumeric();
        let hit = match c {
            '`' => pair("`").map(|(t, r)| (format!("<code>{}</code>", escape(t)), r)),
            '*' => pair("***")
                .map(|(t, r)| (format!("<b><i>{}</i></b>", inline_html(t)), r))
                .or_else(|| pair("**").map(|(t, r)| (format!("<b>{}</b>", inline_html(t)), r)))
                .or_else(|| pair("*").map(|(t, r)| (format!("<i>{}</i>", inline_html(t)), r))),
            '_' if !word => pair("__")
                .map(|(t, r)| (format!("<b>{}</b>", inline_html(t)), r))
                .or_else(|| pair("_").map(|(t, r)| (format!("<i>{}</i>", inline_html(t)), r)))
                .filter(|(_, r)| !r.starts_with(char::is_alphanumeric)),
            '~' => pair("~~").map(|(t, r)| (format!("<s>{}</s>", inline_html(t)), r)),
            '[' => link(rest).map(|(t, u, r)| {
                let u = escape(u).replace('"', "&quot;");
                (format!("<a href=\"{u}\">{}</a>", inline_html(t)), r)
            }),
            '<' => rest.strip_prefix("<br>").map(|r| ("<br>".into(), r)),
            _ => None,
        };
        match hit {
            Some((html, r)) => {
                out += &html;
                before = ' ';
                rest = r;
            }
            None => {
                out += &escape(&c.to_string());
                before = c;
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

fn link(s: &str) -> Option<(&str, &str, &str)> {
    let (text, after) = s.strip_prefix('[')?.split_once("](")?;
    let (url, rest) = after.split_once(')')?;
    let fine = !text.contains('[') && !url.contains(char::is_whitespace) && !url.is_empty();
    // Only ordinary addresses, so that nothing strange can be slipped into the document.
    let known = ["http://", "https://", "mailto:", "#", "tel:"]
        .iter()
        .any(|p| url.starts_with(p));
    (fine && known).then_some((text, url, rest))
}

fn table_html(text: &str) -> String {
    let row = |l: &str| {
        let cells = l.trim().trim_matches('|').split('|');
        let cells: String = cells
            .map(|c| format!("<td>{}</td>", inline_html(c.trim())))
            .collect();
        format!("<tr>{cells}</tr>")
    };
    text.lines().map(row).collect()
}

// ---- HTML from the clipboard

#[derive(Clone, Copy, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
}

enum Token<'a> {
    Open { name: String, attrs: &'a str },
    Close(String),
    Text(&'a str),
}

/// The next piece, and where it ends.
fn token(html: &str, at: usize) -> Option<(Token<'_>, usize)> {
    let rest = html.get(at..).filter(|r| !r.is_empty())?;
    if !rest.starts_with('<') {
        let end = rest.find('<').unwrap_or(rest.len());
        return Some((Token::Text(&rest[..end]), at + end));
    }
    if rest.starts_with("<!--") {
        let end = rest.find("-->").map_or(rest.len(), |e| e + 3);
        return Some((Token::Text(""), at + end));
    }
    // A > inside a quotation is not a closing mark.
    let mut quote = None;
    let end = rest.char_indices().skip(1).find(|(_, c)| {
        match (quote, *c) {
            (Some(q), c) if q == c => quote = None,
            (None, '"' | '\'') => quote = Some(*c),
            _ => {}
        }
        quote.is_none() && *c == '>'
    });
    let end = end.map_or(rest.len(), |(i, _)| i + 1);
    let inside = rest[1..end].trim_end_matches('>');
    let shut = inside.starts_with('/');
    let body = inside.trim_start_matches('/');
    let cut = body
        .find(|c: char| c.is_whitespace() || c == '/')
        .unwrap_or(body.len());
    let name = body[..cut].to_lowercase();
    if ["style", "script", "head", "title"].contains(&name.as_str()) && !shut {
        let close = format!("</{name}");
        let skip = rest.to_lowercase().find(&close).map_or(rest.len(), |e| {
            e + rest[e..].find('>').map_or(rest.len() - e, |g| g + 1)
        });
        return Some((Token::Text(""), at + skip));
    }
    let token = match shut {
        true => Token::Close(name),
        false => Token::Open {
            name,
            attrs: &body[cut..],
        },
    };
    Some((token, at + end))
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    let low = attrs.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        let clean = attrs[..at].ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'');
        let after = attrs[from..].trim_start();
        if !clean || after.starts_with(|c: char| c.is_alphanumeric() || c == '-') {
            continue;
        }
        let Some(value) = after.strip_prefix('=').map(str::trim_start) else {
            return Some(String::new());
        };
        let value = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next(),
            _ => value.split(|c: char| c.is_whitespace() || c == '/').next(),
        };
        return Some(unescape(value.unwrap_or_default()));
    }
    None
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out += &rest[..i];
        rest = &rest[i..];
        let end = rest.find(';').filter(|e| *e < 12);
        let found = end.and_then(|e| {
            let name = &rest[1..e];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "ndash" => '–',
                "mdash" => '—',
                "hellip" => '…',
                "lsquo" => '‘',
                "rsquo" => '’',
                "ldquo" => '“',
                "rdquo" => '”',
                "bull" => '•',
                _ => {
                    let n = name.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, e + 1))
        });
        match found {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    (out + rest).replace('\u{a0}', " ")
}

impl Style {
    fn with(mut self, name: &str, attrs: &str) -> Self {
        match name {
            "b" | "strong" => self.bold = true,
            "i" | "em" => self.italic = true,
            "s" | "del" | "strike" => self.strike = true,
            "code" | "tt" | "kbd" => self.code = true,
            _ => {}
        }
        let style = attr(attrs, "style").unwrap_or_default().to_lowercase();
        for rule in style.split(';') {
            let Some((k, v)) = rule.split_once(':') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "font-weight" => {
                    self.bold = v.starts_with("bold") || v.parse::<u32>().is_ok_and(|n| n >= 600);
                }
                "font-style" => self.italic = v.starts_with("italic"),
                "text-decoration" | "text-decoration-line" => {
                    self.strike = v.contains("line-through");
                }
                _ => {}
            }
        }
        self
    }
}

/// The block being read.
struct Open {
    kind: Kind,
    depth: usize,
    /// The tag that closes it. Empty if the text is not wrapped in anything.
    tag: String,
    /// The opening tag, and where the content is.
    open: String,
    from: usize,
    runs: Vec<(String, Style, Option<String>)>,
}

impl Open {
    fn is_empty(&self) -> bool {
        self.runs.iter().all(|r| r.0.trim().is_empty())
    }

    fn done(self, html: &str, to: usize) -> Block {
        let code = self.kind == Kind::Code;
        let mut runs: Vec<(String, Style, Option<String>)> = vec![];
        for (text, mut style, href) in self.runs {
            // The default style of the form, not the author's choice.
            style.bold &= !matches!(self.kind, Kind::Heading(_));
            style.strike &= self.kind != Kind::Check(true);
            match runs.last_mut() {
                Some(l) if l.1 == style && l.2 == href => l.0 += &text,
                _ => runs.push((text, style, href)),
            }
        }
        let mut out = String::new();
        for (text, style, href) in runs {
            let text = match code {
                true => text,
                false => {
                    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let (a, b) = (
                        text.starts_with(char::is_whitespace),
                        text.ends_with(char::is_whitespace),
                    );
                    if flat.is_empty() {
                        if !text.is_empty() && !out.ends_with(' ') {
                            out.push(' ');
                        }
                        continue;
                    }
                    if a && !out.ends_with(' ') {
                        out.push(' ');
                    }
                    let mut s = flat;
                    // A newline inside one block needs no mark.
                    if s != "<br>" && !code {
                        if style.code {
                            s = format!("`{s}`");
                        }
                        for (on, mark) in [
                            (style.strike, "~~"),
                            (style.italic, "*"),
                            (style.bold, "**"),
                        ] {
                            if on {
                                s = format!("{mark}{s}{mark}");
                            }
                        }
                        if let Some(u) = &href {
                            s = format!("[{s}]({u})");
                        }
                    }
                    if b {
                        s.push(' ');
                    }
                    s
                }
            };
            out += &text;
        }
        let text = match code {
            true => out.trim_matches('\n').to_string(),
            false => {
                let mut t = out.trim();
                while let Some(s) = t.strip_suffix("<br>") {
                    t = s.trim_end();
                }
                t.to_string()
            }
        };
        let raw = (!self.tag.is_empty()).then(|| (self.open, html[self.from..to].to_string()));
        Block {
            kind: self.kind,
            depth: self.depth,
            text,
            raw,
            old: None,
        }
    }
}

/// A document from HTML copied from Google Docs, Word, Notion, and others.
pub fn from_html(html: &str) -> Paper {
    let mut out: Vec<Block> = vec![];
    let mut lists: Vec<bool> = vec![];
    let mut styles: Vec<(String, Style)> = vec![];
    let mut links: Vec<Option<String>> = vec![];
    let mut cur: Option<Open> = None;
    // The table content is read row by row.
    let mut table: Option<(usize, String, Vec<Vec<String>>)> = None;
    let mut at = 0;
    let shut = |cur: &mut Option<Open>, out: &mut Vec<Block>, to: usize| {
        if let Some(o) = cur.take() {
            // An empty wrapper is not a paragraph.
            if !o.is_empty() || !["", "div"].contains(&o.tag.as_str()) {
                out.push(o.done(html, to));
            }
        }
    };
    while let Some((t, end)) = token(html, at) {
        let style = styles.last().map(|s| s.1).unwrap_or_default();
        match t {
            Token::Text(s) => {
                let s = unescape(s);
                if let Some((_, _, rows)) = &mut table {
                    if let Some(cell) = rows.last_mut().and_then(|r| r.last_mut()) {
                        cell.push_str(&s);
                    }
                } else if let Some(o) = &mut cur {
                    o.runs.push((s, style, links.last().cloned().flatten()));
                } else if !s.trim().is_empty() {
                    cur = Some(Open {
                        kind: Kind::Text,
                        depth: 0,
                        tag: String::new(),
                        open: String::new(),
                        from: at,
                        runs: vec![(s, style, links.last().cloned().flatten())],
                    });
                }
            }
            Token::Open { name, attrs } => {
                let kind = match name.as_str() {
                    "p" | "div" => Some(Kind::Text),
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        Some(Kind::Heading(name.as_bytes()[1] - b'0'))
                    }
                    "blockquote" => Some(Kind::Quote),
                    "pre" => Some(Kind::Code),
                    "li" => Some(
                        match (attr(attrs, "aria-checked"), attr(attrs, "data-checked")) {
                            (Some(v), _) | (_, Some(v)) => Kind::Check(v == "true"),
                            _ if lists.last() == Some(&true) => Kind::Number,
                            _ => Kind::Bullet,
                        },
                    ),
                    _ => None,
                };
                if let Some((_, _, rows)) = &mut table {
                    match name.as_str() {
                        "tr" => rows.push(vec![]),
                        "td" | "th" => {
                            if rows.is_empty() {
                                rows.push(vec![]);
                            }
                            rows.last_mut().expect("baru diisi").push(String::new());
                        }
                        "br" | "p" | "div" | "li" => {
                            if let Some(c) = rows.last_mut().and_then(|r| r.last_mut()) {
                                c.push(' ');
                            }
                        }
                        _ => {}
                    }
                } else if name == "table" {
                    shut(&mut cur, &mut out, at);
                    table = Some((end, html[at..end].to_string(), vec![]));
                } else if name == "ul" || name == "ol" {
                    shut(&mut cur, &mut out, at);
                    lists.push(name == "ol");
                } else if name == "hr" {
                    shut(&mut cur, &mut out, at);
                    out.push(Block::new(Kind::Rule, 0, ""));
                } else if name == "br" {
                    match &mut cur {
                        Some(o) if o.tag.is_empty() => shut(&mut cur, &mut out, at),
                        Some(o) if o.kind == Kind::Code => o.runs.push(("\n".into(), style, None)),
                        Some(o) if !o.is_empty() => {
                            o.runs.push(("<br>".into(), Style::default(), None));
                        }
                        // An empty paragraph between others.
                        None if !attrs.contains("Apple-interchange-newline") => {
                            out.push(Block::new(Kind::Text, 0, ""));
                        }
                        _ => {}
                    }
                } else if name == "img" && attr(attrs, "aria-roledescription").is_none() {
                    let alt = attr(attrs, "alt").unwrap_or_default();
                    let what = if alt.trim().is_empty() {
                        "image".into()
                    } else {
                        format!("image: {}", alt.trim())
                    };
                    if let Some(o) = &mut cur {
                        o.runs.push((format!("({what})"), style, None));
                    }
                } else if name == "input" && attrs.to_lowercase().contains("checkbox") {
                    if let Some(o) = cur.as_mut().filter(|o| o.kind.is_list()) {
                        o.kind = Kind::Check(attr(attrs, "checked").is_some());
                    }
                } else if let Some(kind) = kind {
                    // A paragraph inside a list item or quotation is its content, not a new block.
                    let inner = matches!(name.as_str(), "p" | "div")
                        && cur.as_ref().is_some_and(|o| o.kind != Kind::Text);
                    if inner {
                        if let Some(o) = cur.as_mut().filter(|o| !o.is_empty()) {
                            o.runs.push(("<br>".into(), Style::default(), None));
                        }
                    } else {
                        shut(&mut cur, &mut out, at);
                        let level = attr(attrs, "aria-level").and_then(|l| l.parse::<usize>().ok());
                        let depth = match kind.is_list() {
                            true => lists.len().max(level.unwrap_or(1)).max(1) - 1,
                            false => 0,
                        };
                        cur = Some(Open {
                            kind,
                            depth,
                            tag: name.clone(),
                            open: html[at..end].to_string(),
                            from: end,
                            runs: vec![],
                        });
                    }
                }
                let empty = ["br", "hr", "img", "input", "meta", "link", "col", "wbr"];
                if !empty.contains(&name.as_str()) && !attrs.trim_end().ends_with('/') {
                    if name == "a" {
                        links.push(attr(attrs, "href").filter(|h| !h.is_empty()));
                    }
                    styles.push((name.clone(), style.with(&name, attrs)));
                }
            }
            Token::Close(name) => {
                if let Some(i) = styles.iter().rposition(|s| s.0 == name) {
                    styles.truncate(i);
                }
                match name.as_str() {
                    "a" => drop(links.pop()),
                    "ul" | "ol" => {
                        shut(&mut cur, &mut out, at);
                        lists.pop();
                    }
                    "table" => {
                        if let Some((from, open, rows)) = table.take() {
                            let flat = |c: &String| {
                                c.split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" ")
                                    .replace('|', "/")
                            };
                            let line = |r: &Vec<String>| {
                                format!(
                                    "| {} |",
                                    r.iter().map(flat).collect::<Vec<_>>().join(" | ")
                                )
                            };
                            let rows: Vec<String> =
                                rows.iter().filter(|r| !r.is_empty()).map(line).collect();
                            let mut b = Block::new(Kind::Table, 0, rows.join("\n"));
                            b.raw = Some((open, html[from..at].to_string()));
                            out.push(b);
                        }
                    }
                    n if cur.as_ref().is_some_and(|o| o.tag == n) => shut(&mut cur, &mut out, at),
                    _ => {}
                }
            }
        }
        at = end;
    }
    shut(&mut cur, &mut out, html.len());
    // Blank lines at the end are not part of the document.
    while out.last().is_some_and(Block::is_blank) {
        out.pop();
    }
    let mut head = String::new();
    let mut rest = html;
    while let Some(i) = rest.find("<style") {
        let end = rest[i..].find("</style>").map_or(rest.len(), |e| i + e + 8);
        head += &rest[i..end];
        rest = &rest[end..];
    }
    see_headings(&mut out, &head);
    Paper {
        blocks: out,
        rich: true,
        head,
    }
}

/// The font size from `font: 24.0px Times` or `font-size: 18pt`.
fn font_size(css: &str) -> Option<f64> {
    let css = css.to_lowercase();
    let at = css.find("font-size:").or_else(|| css.find("font:"))?;
    let rule = css[at..].split([';', '}']).next()?;
    rule.split([' ', ':']).find_map(|w| {
        let n = w.strip_suffix("px").or_else(|| w.strip_suffix("pt"))?;
        n.parse::<f64>().ok().filter(|n| *n > 1.0)
    })
}

/// TextEdit, Pages, and Mail do not say which is a heading, they only write the font size. Headings
/// are recognized as a person's eye would: a short line whose letters are larger than the body.
fn see_headings(blocks: &mut [Block], head: &str) {
    if blocks.iter().any(|b| matches!(b.kind, Kind::Heading(_))) {
        return;
    }
    let sizes: Vec<Option<f64>> = blocks
        .iter()
        .map(|b| {
            let (open, _) = b.raw.as_ref()?;
            let own = attr(open, "style").and_then(|s| font_size(&s));
            own.or_else(|| {
                let class = attr(open, "class")?;
                let rule = head.split('}').find(|r| {
                    let name = r.split('{').next().unwrap_or_default();
                    name.trim_end().ends_with(&format!(".{class}"))
                })?;
                font_size(rule)
            })
        })
        .collect();
    let mut most: Vec<(f64, usize)> = vec![];
    for (b, size) in blocks.iter().zip(&sizes) {
        let Some(size) = size else { continue };
        let n = b.text.chars().count();
        match most.iter_mut().find(|m| (m.0 - size).abs() < 0.1) {
            Some(m) => m.1 += n,
            None => most.push((*size, n)),
        }
    }
    let Some(body) = most.iter().max_by_key(|m| m.1).map(|m| m.0) else {
        return;
    };
    for (b, size) in blocks.iter_mut().zip(sizes) {
        let level = match size.map_or(1.0, |s| s / body) {
            r if r >= 1.8 => 1,
            r if r >= 1.35 => 2,
            r if r >= 1.12 => 3,
            _ => continue,
        };
        if b.kind == Kind::Text && !b.is_blank() && b.text.chars().count() <= 160 {
            b.kind = Kind::Heading(level);
            let plain = b.text.strip_prefix("**").and_then(|t| t.strip_suffix("**"));
            if let Some(t) = plain.filter(|t| !t.contains("**")) {
                b.text = t.to_string();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The form of a Google Docs copy: headings, checkmarks, nested lists, and blank spacing.
    /// Exactly the TextEdit output when its content was copied.
    const COCOA: &str = r##"<html><head><style type="text/css">
p.p1 {margin: 0.0px 0.0px 16.1px 0.0px; font: 24.0px Times; color: #000000}
p.p2 {margin: 0.0px 0.0px 14.9px 0.0px; font: 18.0px Times; color: #000000}
p.p3 {margin: 0.0px 0.0px 12.0px 0.0px; font: 12.0px Times; color: #000000}
span.s1 {font-kerning: none}
</style></head><body>
<p class="p1"><span class="s1"><b>todo revamp cak investment</b></span></p>
<p class="p2"><span class="s1"><b>Website &amp; Produk</b></span></p>
<p class="p3"><span class="s1">bikin halaman pricing baru, paket <b>149rb</b> sama 299rb</span></p>
<p class="p3"><span class="s1">landing page ganti foto hero</span></p>
</body></html>"##;

    #[test]
    fn headings_are_seen_by_their_size_when_the_app_does_not_name_them() {
        let got = from_html(COCOA);
        let want = "# todo revamp cak investment\n## Website & Produk\nbikin halaman pricing baru, paket **149rb** sama 299rb\nlanding page ganti foto hero";
        assert_eq!(got.to_text(), want);
        let asked = Paper {
            blocks: from_markdown(want),
            rich: true,
            head: String::new(),
        };
        assert!(asked.misses(&got).shapes.is_empty());
        // All the same size means there are no headings.
        let flat = COCOA
            .replace("24.0px", "12.0px")
            .replace("18.0px", "12.0px");
        let flat = from_html(&flat);
        assert!(flat.blocks.iter().all(|b| b.kind == Kind::Text));
    }

    const DOCS: &str = r#"<meta charset='utf-8'><b style="font-weight:normal;" id="docs-internal-guid-1"><h1 dir="ltr" style="line-height:1.38;"><span style="font-size:20pt;font-family:Arial,sans-serif;font-weight:400;">Todo Revamp</span></h1><ul style="margin-top:0;"><li dir="ltr" role="checkbox" aria-checked="true" style="list-style-type:none;" aria-level="1"><img src="data:," aria-roledescription="checkbox" /><p dir="ltr" role="presentation" style="display:inline-block;"><span style="text-decoration:line-through;">Pricing</span></p></li><li dir="ltr" role="checkbox" aria-checked="false" aria-level="1"><p dir="ltr"><span style="font-weight:700;">Landing</span><span style="font-weight:400;"> page &amp; blog</span></p></li></ul><br /><p dir="ltr"><span style="font-style:italic;">Catatan</span><span> dari </span><a href="https://x.id/a?b=1&amp;c=2" style="text-decoration:none;"><span>sini</span></a></p><ul><li aria-level="1"><p><span>satu</span></p></li><ul><li aria-level="2"><p><span>anaknya</span></p></li></ul></ul></b><br class="Apple-interchange-newline">"#;

    #[test]
    fn a_google_doc_becomes_numbered_lines() {
        let p = from_html(DOCS);
        assert_eq!(
            p.show(1, 9999),
            "1| # Todo Revamp\n2| - [x] Pricing\n3| - [ ] **Landing** page & blog\n\
             4| \n5| *Catatan* dari [sini](https://x.id/a?b=1&c=2)\n6| - satu\n7|   - anaknya\n"
        );
    }

    #[test]
    fn untouched_lines_go_back_exactly_as_they_were() {
        let p = from_html(DOCS);
        let edit = |lines: &str, text: &str| Edit {
            lines: lines.into(),
            was: String::new(),
            text: text.into(),
        };
        let new = p
            .apply(&[
                edit("after 1", "## Sudah"),
                edit("3", "- [ ] Landing page baru"),
                edit("end", "Selesai."),
            ])
            .unwrap();
        let html = new.to_html();
        assert!(html.contains("font-size:20pt") && html.contains("text-decoration:line-through"));
        assert!(html.contains("<h2>Sudah</h2>") && html.contains("<p>Selesai.</p>"));
        // Reading the result again gives exactly what was requested.
        let again = from_html(&html);
        assert_eq!(again.show(1, 9999), new.show(1, 9999));
        assert!(new.misses(&again).is_empty());
        assert_eq!(p.changed(&new), (1, 7, 9));
        let small = p.apply(&[edit("5", "Catatan baru")]).unwrap();
        assert_eq!(p.changed(&small), (4, 5, 5));
    }

    #[test]
    fn a_whole_rewrite_keeps_the_old_look_of_the_same_lines() {
        let p = from_html(DOCS);
        let all = Edit {
            lines: "all".into(), was: String::new(),
            text: "# Todo Revamp\n\n## Selesai\n- [x] Pricing\n\n## Belum\n- [ ] **Landing** page & blog\n".into(),
        };
        let new = p.apply(&[all]).unwrap();
        assert!(new.to_html().contains("font-size:20pt"));
        assert_eq!(
            p.lost(&new).iter().map(|l| l.0).collect::<Vec<_>>(),
            [5, 6, 7]
        );
        let near = Edit {
            lines: "3".into(),
            was: String::new(),
            text: "- [ ] Bikin landing page dan blog".into(),
        };
        assert!(
            p.lost(&p.apply(&[near]).unwrap()).is_empty(),
            "ditulis ulang, bukan hilang"
        );
    }

    #[test]
    fn mistakes_after_pasting_are_named() {
        let want = Paper {
            blocks: from_markdown("# Judul\n- [ ] satu\n- [ ] dua\n- [x] tiga"),
            rich: true,
            ..Default::default()
        };
        let got = from_html("<h1>Judul</h1><ul><li>satu</li><li>dua</li></ul><p>dua</p>");
        let m = want.misses(&got);
        assert_eq!(
            (m.missing.as_slice(), m.extra.as_slice()),
            (&["tiga".to_string()][..], &["dua".to_string()][..])
        );
        assert_eq!(m.shapes.len(), 2, "{m}");
        assert!(want.misses(&want).is_empty());
        // Quotation marks replaced by the app are not an error.
        let a = Paper::plain("dia bilang \"oke\" - ya");
        assert!(a.misses(&Paper::plain("Dia bilang “oke” – ya")).is_empty());
    }

    #[test]
    fn markdown_from_any_model_is_understood() {
        let md = "## **Tebal semua**\n\nBiasa *miring* dan snake_case_name 2 * 3 * 4\n1. satu\n   - anak\n\
                  * [x] beres\n☐ belum\n[ ] juga belum\n> kutipan\n---\n```py\nx = 1\n  y\n```\n| A | B |\n|---|---|\n| 1 | **2** |";
        let kinds: Vec<Kind> = from_markdown(md).into_iter().map(|b| b.kind).collect();
        use Kind::*;
        assert_eq!(
            kinds,
            [
                Heading(2),
                Text,
                Number,
                Bullet,
                Check(true),
                Check(false),
                Check(false),
                Quote,
                Rule,
                Code,
                Table
            ]
        );
        let p = Paper {
            blocks: from_markdown(md),
            rich: true,
            ..Default::default()
        };
        let html = p.to_html();
        for part in [
            "<h2>Tebal semua</h2>",
            "<i>miring</i> dan snake_case_name 2 * 3 * 4",
            "<ol><li>satu<ul><li>anak</li></ul></li></ol>",
            "<pre>x = 1\n  y</pre>",
            "<tr><td>1</td><td><b>2</b></td></tr>",
        ] {
            assert!(html.contains(part), "{part} in {html}");
        }
        // Bold inside a table is not read back.
        let same = p.show(1, 9999).replace("**", "");
        assert_eq!(from_html(&html).show(1, 9999), same);
        assert_eq!(
            inline_html("[x](javascript:alert)"),
            "[x](javascript:alert)"
        );
        assert_eq!(inline_html("a < b & **c"), "a &lt; b &amp; **c");
    }

    #[test]
    fn places_are_flexible_but_never_wrong() {
        for (s, want) in [
            ("all", (0, 9)),
            ("4", (3, 4)),
            ("4-6", (3, 6)),
            ("lines 4 to 6", (3, 6)),
            ("after 4", (4, 4)),
            ("after: 9", (9, 9)),
            ("before 4", (3, 3)),
            ("start", (0, 0)),
            ("end", (9, 9)),
            ("0", (0, 0)),
        ] {
            assert_eq!(place(s, 9), Ok(want), "{s}");
        }
        assert!(place("12", 9).is_err() && place("6-4", 9).is_err() && place("judul", 9).is_err());
        let p = Paper::plain("a\nb\nc");
        let e = |l: &str| Edit {
            lines: l.into(),
            was: String::new(),
            text: "x".into(),
        };
        assert!(p.apply(&[e("1-2"), e("2")]).is_err());
    }

    #[test]
    fn plain_text_and_code_stay_literal() {
        let p = Paper::plain("def f():\n\n    # catatan\n    return 1\n");
        assert_eq!(
            p.show(1, 999),
            "1| def f():\n2| \n3|     # catatan\n4|     return 1\n"
        );
        let e = Edit {
            lines: "4".into(),
            was: String::new(),
            text: "    x = 2\n\n    return x".into(),
        };
        let new = p.apply(&[e]).unwrap();
        assert_eq!(
            new.to_text(),
            "def f():\n\n    # catatan\n    x = 2\n\n    return x"
        );
        // The line numbers came along.
        let e = Edit {
            lines: "3-4".into(),
            was: String::new(),
            text: "3|     # baru\n4|     return 2".into(),
        };
        assert_eq!(
            p.apply(&[e]).unwrap().to_text(),
            "def f():\n\n    # baru\n    return 2"
        );
        assert_eq!(
            p.apply(&[Edit {
                lines: "2".into(),
                was: String::new(),
                text: String::new()
            }])
            .unwrap()
            .blocks
            .len(),
            3
        );
    }

    fn e(lines: &str, text: &str) -> Edit {
        Edit {
            lines: lines.into(),
            text: text.into(),
            was: String::new(),
        }
    }

    fn md(text: &str) -> Paper {
        Paper {
            blocks: from_markdown(text),
            rich: true,
            ..Default::default()
        }
    }

    #[test]
    fn lines_can_be_moved_without_rewriting_them() {
        let p = from_html(DOCS);
        let new = p
            .apply(&[e(
                "all",
                "# Todo Revamp\n## Belum\n@3\n\n## Selesai\n@2\n## Lain\n@5-7",
            )])
            .unwrap();
        assert!(p.lost(&new).is_empty() && p.slips(&new).is_empty());
        let raw = |t: &str| {
            new.blocks
                .iter()
                .find(|b| b.text.contains(t))
                .unwrap()
                .raw
                .is_some()
        };
        assert!(raw("Landing") && raw("Pricing") && raw("anaknya"));
        assert!(p.apply(&[e("all", "@9")]).is_err());
        // In code, @ is a decorator or whatever.
        assert!(md("a")
            .apply(&[e("all", "```\n@1\n```")])
            .unwrap()
            .to_html()
            .contains("<pre>@1</pre>"));
    }

    #[test]
    fn a_rewrite_becomes_small_steps() {
        let old = md("# Todo\n- [x] satu\n- [ ] dua\n- [x] tiga\n- [ ] empat\nCatatan lama\nsisa");
        let run = |text: &str| {
            let new = old.apply(&[e("all", text)]).unwrap();
            let ops = old.steps(&new);
            let end = ops.iter().fold(old.clone(), |p, op| p.after(op));
            assert_eq!(end.to_text(), new.to_text(), "{ops:?}");
            ops
        };
        // What did not change is not touched.
        assert_eq!(run("@1-7"), []);
        assert_eq!(run("# Todo\n- [x] satu\n@3-7"), []);
        // Only the text changes: the form and the checkmarks stay.
        let ops = run("@1-5\nCatatan baru\n@7");
        assert!(
            matches!(ops.as_slice(), [Op::Retext { at: 5, .. }]),
            "{ops:?}"
        );
        // Grouped: headings are inserted, those that moved are copied, and the originals are
        // deleted last.
        let ops = run("@1\n## Beres\n@2\n@4\n## Belum\n@3\n@5-7");
        let kinds: Vec<u8> = ops
            .iter()
            .map(|o| match o {
                Op::Insert { .. } => b'i',
                Op::Copy { .. } => b'c',
                Op::Retext { .. } => b'r',
                Op::Delete { .. } => b'd',
            })
            .collect();
        assert_eq!(kinds.iter().filter(|k| **k == b'c').count(), 1, "{ops:?}");
        assert_eq!(kinds.last(), Some(&b'd'));
        for text in [
            "@7\n@6\n@5\n@4\n@3\n@2\n@1",
            "@3\nbaru\n@3\n@2-4",
            "- [ ] lain\n# Beda\nsemua baru",
            "@5-6\n@1-2\n- [ ] empat koma lima\n@7",
            "x",
        ] {
            run(text);
        }
    }

    #[test]
    fn quiet_damage_is_noticed() {
        let old = md("- [ ] UI\n- [ ] Tes\n- [ ] Rilis 12 Januari, budget Rp144.000\n- [x] Pricing\n[panduan](https://x.id/a)");
        let new = md("- [ ] Suite baru\n- [ ] Ikut kontes\n- [ ] Rilis 21 Januari, budget Rp140.000\n- [ ] Pricing\n[panduan](https://x.id/b)");
        let lost: Vec<usize> = old.lost(&new).iter().map(|l| l.0).collect();
        assert_eq!(lost, [1, 2]);
        let slips = old.slips(&new).join("; ");
        for part in [
            "12 is gone",
            "Rp144.000 is gone",
            "https://x.id/a is gone",
            "\"Pricing\" was checked",
        ] {
            assert!(slips.contains(part), "{part} in {slips}");
        }
        assert!(old.slips(&old).is_empty() && old.lost(&old).is_empty());
        // Merged whole into another line is not lost.
        assert!(md("UI\nLogo").lost(&md("Beresin UI dan Logo")).is_empty());
        assert_eq!(md("Beli susu").slips(&md("Beli 2 susu")).len(), 0);
    }

    #[test]
    fn a_draft_is_judged_before_anything_is_touched() {
        let p = md("# Todo\n- satu dua\n- tiga empat\n- lima enam\n- tujuh delapan");
        let mut d = Desk::new("x");
        let no = |r: Result<Draft, Refusal>| r.map(|d| d.paper.to_text()).unwrap_err();
        let r = no(d.draft(&p, &[e("2", "- baru")], false, false));
        assert!(r.show && r.why.contains("not read"));
        d.seen = Some(p.clone());
        assert!(no(d.draft(&p, &[e("", "- baru")], false, false))
            .why
            .contains("which lines"));
        let r = no(d.draft(&p, &[e("all", "# Todo\n@2-3")], false, false));
        assert!(
            r.why.contains("2 of 5") && r.why.contains("@4"),
            "{}",
            r.why
        );
        assert!(d
            .draft(&p, &[e("all", "# Todo\n@2-3")], true, false)
            .is_ok());
        // The user added a line in the meantime.
        let moved = md("# Todo\n- nol\n- satu dua\n- tiga empat\n- lima enam\n- tujuh delapan");
        assert!(no(d.draft(&moved, &[e("3", "- baru")], false, false)).show);
        assert!(d.draft(&moved, &[e("end", "- baru")], false, false).is_ok());
        // Back and forth is detected.
        let one = d
            .draft(&p, &[e("after 1", "## A")], false, false)
            .unwrap()
            .paper;
        d.wrote(&p, one.clone());
        let r = no(d.draft(&one, &[e("2", "")], false, false));
        assert!(r.why.contains("circles"), "{}", r.why);
        assert!(no(d.draft(&one, &[e("2", "## A")], false, false))
            .why
            .contains("already says"));
        assert!(no(d.draft(&one, &[], false, true))
            .why
            .contains("nothing to put back"));
        d.before = Some(p.clone());
        assert_eq!(
            d.draft(&one, &[], false, true).unwrap().paper.to_text(),
            p.to_text()
        );
    }

    #[test]
    fn a_wrong_number_is_corrected_by_its_words() {
        let p = md("# Todo\n- satu dua\n- tiga empat\n- lima enam");
        let w = |lines: &str, was: &str| Edit {
            lines: lines.into(),
            was: was.into(),
            text: "- X".into(),
        };
        assert_eq!(p.apply(&[w("2", "- tiga")]).unwrap().blocks[2].text, "X");
        assert_eq!(
            p.apply(&[w("3", "tiga empat")]).unwrap().blocks[2].text,
            "X"
        );
        assert_eq!(
            p.apply(&[w("after 2", "tiga")]).unwrap().blocks[3].text,
            "X"
        );
        assert!(p.apply(&[w("2", "sembilan")]).is_err());
    }
}
