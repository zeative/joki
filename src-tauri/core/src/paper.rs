//! Dokumen sebagai daftar blok bernomor, bukan gambar di layar. Isinya diambil lewat salinan, diubah
//! di sini, lalu ditempel sekali jadi. Jadi modelnya nggak pernah perlu nyetir kursor.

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

    /// Jenisnya sama. Yang dicentang dan belum tetap dibedakan.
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
    /// Seberapa dalam di daftarnya.
    pub depth: usize,
    /// Isinya, dengan **tebal**, *miring*, dan [tautan](url).
    pub text: String,
    /// HTML aslinya: tanda pembuka dan isinya. Blok yang nggak diubah ditulis balik persis begini,
    /// jadi huruf, warna, dan gambarnya nggak hilang.
    raw: Option<(String, String)>,
    /// Nomor urutnya di dokumen lama, kalau blok ini memang dari sana.
    old: Option<usize>,
}

/// Satu perubahan kecil di dalam dokumen. Yang nggak disebut nggak disentuh sama sekali, jadi
/// centang, komentar, dan gambar di sana aman. Nomornya mengacu ke isi saat langkah itu dijalankan.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Ganti tulisan paragraf `at`. Bentuknya tetap.
    Retext {
        at: usize,
        new: Block,
    },
    /// Salin `count` paragraf mulai `from` dengan bentuk aslinya ke depan paragraf `to`.
    Copy {
        from: usize,
        count: usize,
        to: usize,
    },
    /// Tulis blok baru di depan paragraf `to`.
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
    /// `false`: teks polos, kayak kode. Tanda markdown-nya nggak punya arti apa-apa.
    pub rich: bool,
    /// Aturan gaya yang dipakai HTML aslinya.
    head: String,
}

/// Satu perubahan. `lines`: "all", "4", "4-9", "after 4", "start", atau "end".
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Edit {
    #[serde(default)]
    pub lines: String,
    /// Beberapa kata pertama dari baris yang diganti, supaya nomor yang meleset ketahuan.
    #[serde(default)]
    pub was: String,
    #[serde(default)]
    pub text: String,
}

/// Huruf dan angkanya saja. Tanda kutip, spasi, dan huruf besar sering diganti sendiri sama app-nya.
fn bare(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    // Alamat tautan nggak kelihatan di layar.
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

    /// Isinya saja, tanpa bentuk paragrafnya: HTML dan teks polosnya.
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

    /// Isinya dengan nomor di depan, mulai dari blok `from`, sampai kira-kira `most` huruf.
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
        // Nomor dari hasil bacaan suka ikut ditulis lagi.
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
        // "@12" atau "@12-14" berarti baris lama itu dipakai persis. Baris yang cuma pindah tempat
        // nggak perlu ditulis ulang, jadi nggak mungkin salah tulis.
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

    /// Letak yang dimaksud. Kalau nomornya meleset tapi kata-katanya cocok di satu tempat lain,
    /// yang dipakai tempat itu.
    fn aim(&self, e: &Edit) -> Result<(usize, usize), String> {
        let n = self.blocks.len();
        let (from, to) = place(&e.lines, n)?;
        let was = bare(&e.was);
        let named = e.lines.chars().any(|c| c.is_ascii_digit());
        if was.is_empty() || !named || from == to && from == 0 {
            return Ok((from, to));
        }
        // "after 4" mengacu ke baris 4, bukan baris sesudahnya.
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

    /// Dokumen barunya. Semua nomor mengacu ke dokumen yang ini.
    pub fn apply(&self, edits: &[Edit]) -> Result<Paper, String> {
        let n = self.blocks.len();
        let mut spots = vec![];
        for e in edits {
            if e.lines.trim().is_empty() && n > 0 {
                // Dulu dianggap "end", dan dokumen yang ditulis ulang jadi dobel.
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
        // Baris yang isinya sama tetap memakai bentuk aslinya.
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

    /// Potongan `a..b` dari dokumen ini.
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

    /// Langkah-langkah kecil dari dokumen ini ke `new`. Isi lama baru dihapus paling akhir, setelah
    /// salinannya ada di tempat yang baru.
    pub fn steps(&self, new: &Paper) -> Vec<Op> {
        #[derive(Clone, Copy, PartialEq)]
        enum Id {
            Old(usize),
            New(usize),
        }
        let want: Vec<Option<usize>> = new.blocks.iter().map(|b| b.old).collect();
        // Yang urutannya nggak berubah tetap di tempatnya.
        let mut stay: Vec<Option<usize>> = rising(&want);
        let used: HashSet<usize> = want.iter().flatten().copied().collect();
        // Di antara dua yang tetap: baris lama yang dibuang dipasangkan dengan baris baru yang
        // bentuknya sama. Cukup diganti tulisannya.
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
            // Beberapa baris berurutan sekalian.
            let next = |k: usize| k < want.len() && stay[k].is_none();
            let mut end = j + 1;
            match want[j] {
                Some(i) => {
                    let from = now.iter().position(|x| *x == Id::Old(i));
                    let Some(from) = from else {
                        // Baris yang diminta dua kali, dan aslinya sudah ditandai. Ditulis baru.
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
        // Dari bawah, supaya nomor yang di atasnya nggak geser.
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

    /// Dokumennya setelah satu langkah.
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

    /// Ada isi yang cuma bisa dibikin app-nya sendiri: centang, gambar, atau kartu pintar. Yang
    /// begini rusak kalau dokumennya ditempel ulang dari HTML.
    pub fn is_native(&self) -> bool {
        self.blocks.iter().any(|b| {
            let inner = b.raw.as_ref().map(|r| r.1.as_str()).unwrap_or_default();
            matches!(b.kind, Kind::Check(_))
                || inner.contains("data-rich-links")
                || inner.contains("<img") && b.text.contains("(image")
        })
    }

    /// Bentuk paragraf `at` di dokumen ini yang nggak sesuai dengan yang diminta `want`.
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

    /// Bagian yang beneran berubah: blok lama `a..b` jadi blok baru `a..c`.
    pub fn changed(&self, new: &Paper) -> (usize, usize, usize) {
        let (old, new) = (&self.blocks, &new.blocks);
        let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let room = old.len().min(new.len()) - same;
        let back = old.iter().rev().zip(new.iter().rev());
        let tail = back.take(room).take_while(|(a, b)| a == b).count();
        (same, old.len() - tail, new.len() - tail)
    }

    /// Baris dari dokumen ini yang nggak ada lagi di `new`, juga nggak ditulis ulang. Dibandingkan
    /// per baris: "UI" yang kebetulan ada di dalam "Suite" bukan bukti apa-apa.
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
        // Baris yang sama persis dipasangkan satu-satu, jadi yang dobel lalu tinggal satu ketahuan.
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
            // Kembarannya masih ada. Baris dobel yang dirapikan bukan isi yang hilang.
            if seen.contains(&text) {
                continue;
            }
            let own = words(&b.text);
            let kept = fresh.iter().any(|(_, w)| {
                // Digabung utuh ke baris lain.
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

    /// Yang berubah diam-diam walaupun kalimatnya kelihatan masih ada: angka, tanggal, tautan, dan
    /// centang.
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
        // Angka di dalam kalimat, tanpa pemisah ribuan. Tanda kurung tautan dibuang dulu.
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

    /// Sidik isinya, buat tahu dokumennya balik ke versi yang dulu.
    fn print(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        for b in self.blocks.iter().filter(|b| !b.is_blank()) {
            (bare(&b.text), b.kind.name(), b.depth).hash(&mut h);
        }
        h.finish()
    }

    /// Bedanya dokumen yang diminta (`self`) sama yang beneran jadi. Kosong berarti pas.
    pub fn misses(&self, got: &Paper) -> Misses {
        fn list(p: &Paper) -> Vec<(String, &Block)> {
            let full = p.blocks.iter().filter(|b| !b.is_blank());
            full.map(|b| (bare(&b.text), b))
                .filter(|b| !b.0.is_empty())
                .collect()
        }
        let (want, have) = (list(self), list(got));
        // Baris yang sama di dua-duanya, urut.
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
                    // Judul dokumen dan judul tingkat satu sering tertukar, dan nggak masalah.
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
        // Tiap tingkat: penutup daftarnya. Baris daftar dibiarkan kebuka, siapa tahu ada anaknya.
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
                // Tingkat yang kelewat tetap butuh baris pembungkus.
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

/// Dokumen yang lagi dikerjain Joki, dan apa saja yang sudah terjadi padanya.
#[derive(Default)]
pub struct Desk {
    /// Alamat atau judulnya.
    pub name: String,
    /// Isi yang terakhir dilihat modelnya. Nomor barisnya mengacu ke sini.
    pub seen: Option<Paper>,
    /// Isinya sebelum Joki ngubah apa pun.
    pub before: Option<Paper>,
    /// Semua versi yang pernah ada.
    versions: Vec<u64>,
}

/// Kenapa tulisannya nggak dijalankan.
#[derive(Debug, PartialEq)]
pub struct Refusal {
    pub why: String,
    /// Isinya yang sekarang perlu ditunjukin ulang.
    pub show: bool,
}

/// Rencana tulisannya: isi barunya, dan yang perlu diketahui modelnya.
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

    /// Nilai perubahannya sebelum menyentuh dokumennya. `now`: isi yang barusan disalin.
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
        // Baris yang sengaja dihapus satu-satu boleh. Yang hilang waktu nulis ulang hampir selalu
        // kelupaan.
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

    /// Tulisannya jadi. `old`: isi sebelumnya, `got`: yang dibaca balik.
    pub fn wrote(&mut self, old: &Paper, got: Paper) {
        self.versions.push(old.print());
        self.seen = Some(got);
    }
}

/// Bedanya yang diminta dan yang jadi.
#[derive(Debug, Default, PartialEq)]
pub struct Misses {
    pub missing: Vec<String>,
    pub extra: Vec<String>,
    /// Tulisannya benar, bentuknya beda.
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
        // Baris daftar ditutup belakangan.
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

/// Deret naik terpanjang. Yang nggak ikut jadi `None`.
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

/// Dari `lines` jadi potongan `[dari, sampai)`.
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
            // ```satu baris``` jarang, tapi ada.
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
            // Judul memang sudah tebal.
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
        // Kedalamannya dibanding baris daftar di atasnya, karena indentasinya bisa 2, 3, atau 4.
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

/// Baris daftar atau teks biasa.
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

/// **tebal**, *miring*, ~~coret~~, `kode`, dan [tautan](url) jadi HTML. Tanda yang nggak berpasangan
/// dibiarkan apa adanya.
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
    // Cuma alamat biasa, supaya dokumennya nggak bisa disisipi yang aneh.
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

// ---- HTML dari clipboard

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

/// Potongan berikutnya, dan letak akhirnya.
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
    // Tanda > di dalam kutipan bukan penutup.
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

/// Blok yang lagi dibaca.
struct Open {
    kind: Kind,
    depth: usize,
    /// Tanda yang menutupnya. Kosong kalau teksnya nggak dibungkus apa-apa.
    tag: String,
    /// Tanda pembukanya, dan letak isinya.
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
            // Gaya bawaan bentuknya, bukan pilihan penulisnya.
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
                    // Baris baru di dalam satu blok nggak butuh tanda apa-apa.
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

/// Dokumen dari HTML yang disalin Google Docs, Word, Notion, dan yang lain.
pub fn from_html(html: &str) -> Paper {
    let mut out: Vec<Block> = vec![];
    let mut lists: Vec<bool> = vec![];
    let mut styles: Vec<(String, Style)> = vec![];
    let mut links: Vec<Option<String>> = vec![];
    let mut cur: Option<Open> = None;
    // Isi tabel dibaca per baris.
    let mut table: Option<(usize, String, Vec<Vec<String>>)> = None;
    let mut at = 0;
    let shut = |cur: &mut Option<Open>, out: &mut Vec<Block>, to: usize| {
        if let Some(o) = cur.take() {
            // Pembungkus kosong bukan paragraf.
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
                        // Paragraf kosong di antara yang lain.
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
                    // Paragraf di dalam baris daftar atau kutipan itu isinya, bukan blok baru.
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
    // Baris kosong di ujung itu bukan bagian dokumennya.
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

/// Ukuran huruf dari `font: 24.0px Times` atau `font-size: 18pt`.
fn font_size(css: &str) -> Option<f64> {
    let css = css.to_lowercase();
    let at = css.find("font-size:").or_else(|| css.find("font:"))?;
    let rule = css[at..].split([';', '}']).next()?;
    rule.split([' ', ':']).find_map(|w| {
        let n = w.strip_suffix("px").or_else(|| w.strip_suffix("pt"))?;
        n.parse::<f64>().ok().filter(|n| *n > 1.0)
    })
}

/// TextEdit, Pages, dan Mail nggak nyebut mana yang judul, cuma nulis ukuran hurufnya. Judulnya
/// dikenali kayak mata orang: baris pendek yang hurufnya lebih gede dari isi.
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

    /// Bentuk salinan Google Docs: judul, centang, daftar bertingkat, dan spasi kosong.
    /// Persis keluaran TextEdit waktu isinya disalin.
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
        // Semua sama besar berarti nggak ada judulnya.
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
        // Dibaca lagi hasilnya persis yang diminta.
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
        // Tanda kutip yang diganti app-nya bukan kesalahan.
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
        // Tebal di dalam tabel nggak dibaca balik.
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
        // Nomor barisnya kebawa.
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
        // Di dalam kode, @ itu dekorator atau apa pun.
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
        // Yang nggak berubah nggak disentuh.
        assert_eq!(run("@1-7"), []);
        assert_eq!(run("# Todo\n- [x] satu\n@3-7"), []);
        // Cuma tulisannya yang ganti: bentuk dan centangnya tetap.
        let ops = run("@1-5\nCatatan baru\n@7");
        assert!(
            matches!(ops.as_slice(), [Op::Retext { at: 5, .. }]),
            "{ops:?}"
        );
        // Dikelompokkan: judul disisipkan, yang pindah disalin, aslinya dihapus paling akhir.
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
        // Digabung utuh ke baris lain itu bukan hilang.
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
        // User keburu nambah baris.
        let moved = md("# Todo\n- nol\n- satu dua\n- tiga empat\n- lima enam\n- tujuh delapan");
        assert!(no(d.draft(&moved, &[e("3", "- baru")], false, false)).show);
        assert!(d.draft(&moved, &[e("end", "- baru")], false, false).is_ok());
        // Bolak-balik ketahuan.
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
