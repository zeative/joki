use crate::lang::t;
use crate::policy::{host, is_text_input};
use crate::tr;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone, Default)]
pub struct Cancel(Arc<Flag>);

#[derive(Default)]
struct Flag {
    on: AtomicBool,
    parent: Option<Cancel>,
}

impl Cancel {
    /// Bisa dibatalkan sendiri, dan ikut batal kalau yang ini batal.
    pub fn child(&self) -> Self {
        Self(Arc::new(Flag {
            on: AtomicBool::new(false),
            parent: Some(self.clone()),
        }))
    }
    pub fn cancel(&self) {
        self.0.on.store(true, Ordering::SeqCst);
    }
    /// Tombol batal yang sama, bukan cuma sama-sama batal.
    pub fn same(&self, other: &Cancel) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.on.load(Ordering::SeqCst) || self.0.parent.as_ref().is_some_and(Self::is_cancelled)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Press {
    #[default]
    Left,
    Double,
    Triple,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
// Dibikin satu-satu waktu modelnya jawab, jadi besarnya nggak ngaruh.
#[allow(clippy::large_enum_variant)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Click {
        id: usize,
        #[serde(default)]
        how: Press,
    },
    /// Koordinat 0..1000 relatif terhadap screenshot jendela aktif.
    ClickAt {
        x: f64,
        y: f64,
        #[serde(default)]
        how: Press,
    },
    /// Klik elemen lewat namanya. Ditunggu sebentar kalau belum muncul.
    ClickText {
        label: String,
        #[serde(default)]
        how: Press,
    },
    /// Arahkan kursor tanpa klik, buat munculin menu atau keterangan.
    Hover {
        id: usize,
    },
    HoverAt {
        x: f64,
        y: f64,
    },
    /// Tekan di titik pertama, geser, lepas di titik kedua.
    Drag {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
    },
    TypeText {
        text: String,
        /// Isi lamanya dihapus dulu.
        #[serde(default)]
        replace: bool,
        /// Kolom yang diisi. Kosong berarti yang lagi aktif.
        #[serde(default)]
        id: Option<usize>,
        /// Nama kolomnya, kalau nomornya belum ada. Dicari sendiri waktu mau diisi.
        #[serde(default)]
        into: String,
    },
    PressKey {
        keys: String,
        #[serde(default)]
        times: Option<u32>,
    },
    /// Dalam baris. `lines` positif = ke bawah, `across` positif = ke kanan.
    Scroll {
        lines: i32,
        #[serde(default)]
        across: i32,
        /// Bagian yang digulir. Kosong berarti tengah jendela.
        #[serde(default)]
        id: Option<usize>,
    },
    /// Gulir sampai teks itu kelihatan. Jaraknya diukur sendiri, tanpa nanya model.
    ScrollTo {
        text: String,
    },
    /// Pilih menu di atas layar, misalnya "File > Export". Menunya nggak perlu dibuka dulu.
    Menu {
        path: String,
    },
    /// Geser slider atau angka langsung ke nilainya.
    SetValue {
        id: usize,
        value: f64,
    },
    /// Tunggu teks itu muncul, atau hilang kalau `gone`.
    WaitFor {
        text: String,
        #[serde(default)]
        gone: bool,
    },
    /// Minta semua teks di halaman, termasuk yang belum kelihatan. `window`: jendela lain yang
    /// juga kelihatan user, tanpa pindah ke sana.
    Read {
        #[serde(default)]
        window: Option<usize>,
    },
    /// Bawa jendela lain ke depan, di layar mana pun dia ada.
    SwitchWindow {
        window: usize,
    },
    /// `up`, `down`, `mute`, `unmute`, atau angka 0 sampai 100.
    Volume {
        to: String,
    },
    OpenApp {
        name: String,
    },
    OpenUrl {
        url: String,
    },
    Wait {
        ms: u64,
    },
    /// Minta screenshot di langkah berikutnya.
    Look {
        #[serde(default)]
        window: Option<usize>,
    },
    Ask {
        question: String,
        /// Pilihannya, ditulis di layar dan bisa diklik.
        #[serde(default)]
        options: Vec<String>,
    },
    /// Tulis catatan di layar, buat jawaban yang kepanjangan kalau diucapkan.
    Write {
        text: String,
        #[serde(default)]
        title: String,
        /// Taruh di dekat elemen ini. Kosong berarti di samping jendelanya.
        #[serde(default)]
        id: Option<usize>,
        /// Pojok layar, misalnya `top-left`.
        #[serde(default)]
        place: String,
        /// Tetap di layar sampai ditutup user.
        #[serde(default)]
        keep: bool,
    },
    /// Lingkari satu elemen, buat nunjukin letaknya.
    Mark {
        id: usize,
        #[serde(default)]
        label: String,
    },
    /// Hapus semua catatan dan tanda di layar.
    Erase {},
    /// Mata dan tangan yang jalan sendiri di laptop, buat yang gerak atau yang waktunya harus pas.
    Reflex {
        #[serde(flatten)]
        rule: crate::reflex::Reflex,
    },
    /// Beberapa hal di saat yang sama: tombol ditahan, joystick, ketukan, dan geseran.
    Gesture {
        hands: Vec<crate::gesture::Hand>,
        #[serde(default)]
        times: u32,
    },
    /// Ngelukis: banyak goresan dan bentuk sekali jalan, ditulis kayak SVG.
    Draw {
        #[serde(flatten)]
        drawing: crate::draw::Drawing,
    },
    /// Baca dokumen yang lagi kebuka sebagai baris bernomor, mulai dari baris `from`.
    ReadDocument {
        #[serde(default)]
        from: Option<usize>,
    },
    /// Ubah dokumennya sekali jadi. Semua nomor baris mengacu ke bacaan terakhir.
    WriteDocument {
        #[serde(default)]
        edits: Vec<crate::paper::Edit>,
        /// User memang minta ada yang dihapus.
        #[serde(default)]
        drop: bool,
        /// Balikin ke isi sebelum Joki ngubah apa pun.
        #[serde(default)]
        restore: bool,
    },
    /// Baca sel spreadsheet yang lagi kebuka. Kosong berarti semua yang ada isinya.
    ReadCells {
        #[serde(default)]
        range: String,
    },
    /// Isi banyak sel sekaligus, mulai dari `start`, lalu dibaca balik.
    WriteCells {
        start: String,
        rows: Vec<Vec<String>>,
    },
    /// Jalankan kode di dalam app itu, atau di shell. Hasilnya dibaca di langkah berikutnya.
    Run {
        app: String,
        code: String,
        /// Buat apa, dengan bahasa user.
        #[serde(default)]
        why: String,
        /// Folder kerjanya, buat shell.
        #[serde(default)]
        folder: String,
    },
    /// Serahkan file ke app: diisikan ke jendela Open atau Save yang lagi kebuka, atau dilepas di
    /// atas jendelanya kayak ditarik dari Finder.
    GiveFiles {
        paths: Vec<String>,
        #[serde(default)]
        id: Option<usize>,
        #[serde(default)]
        x: Option<f64>,
        #[serde(default)]
        y: Option<f64>,
    },
    /// Tonton dan dengerin satu file video, lagu, atau gambar, langsung dari file-nya.
    WatchFile {
        path: String,
        #[serde(default)]
        from: Option<f64>,
        #[serde(default)]
        to: Option<f64>,
    },
    /// Rencana kerja buat tugas yang panjang. `items` kosong berarti rencananya tetap, cuma
    /// kemajuannya yang berubah.
    Plan {
        #[serde(default)]
        items: Vec<String>,
        /// Berapa yang sudah beres, dihitung dari atas.
        #[serde(default)]
        done: usize,
        /// Teks di layar yang membuktikan bagian terakhir itu beneran beres.
        #[serde(default)]
        proof: String,
    },
    /// Simpan fakta yang masih dibutuhkan nanti. Isi layar dan halaman nggak kebawa ke langkah
    /// berikutnya, catatan ini kebawa.
    Remember {
        fact: String,
        /// Nama faktanya. Yang namanya sama digantikan yang baru.
        #[serde(default)]
        key: String,
    },
    /// Simpan pelajaran buat semua tugas ke depan, waktu user ngajarin atau ngoreksi cara kerjanya.
    Learn {
        lesson: String,
        #[serde(default)]
        place: String,
    },
    /// Urusan Joki sendiri: `update`, `open`, atau `mute`. Jendelanya sendiri nggak pernah diklik,
    /// supaya isi layar nggak bisa menyuruh Joki mengubah izinnya.
    Joki {
        #[serde(rename = "do")]
        what: String,
    },
    Done {
        summary: String,
        /// Teks yang pasti muncul kalau berhasil, supaya bisa dicek tanpa nanya model lagi.
        #[serde(default)]
        expect: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Element {
    pub id: usize,
    pub role: String,
    pub label: String,
    pub value: String,
    /// x, y, lebar, tinggi di layar. Kosong kalau nggak punya posisi.
    #[serde(skip)]
    pub at: Option<[i32; 4]>,
}

impl Element {
    /// Nama yang bisa dikenali orang. Nama file di jendela Open misalnya cuma ada di isinya.
    pub fn name(&self) -> &str {
        match self.label.trim() {
            "" if self.value.chars().count() <= 60 => self.value.trim(),
            l => l,
        }
    }
}

/// Hasil mencari elemen lewat namanya.
#[derive(Debug, PartialEq)]
pub enum Named<'a> {
    None,
    One(&'a Element),
    /// Cuma mirip. Yang persis mungkin baru muncul sebentar lagi.
    Close(&'a Element),
    /// Lebih dari satu yang namanya sama, dan nggak ketahuan yang mana.
    Many(Vec<&'a Element>),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Focus {
    pub role: String,
    pub label: String,
    #[serde(skip)]
    pub value: String,
    pub secure: bool,
}

/// Jendela lain yang juga lagi dilihat user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub id: usize,
    pub app: String,
    pub bundle_id: String,
    pub title: String,
    pub url: Option<String>,
    /// Nomor layarnya, mulai dari 1.
    pub screen: usize,
    /// Isinya sekilas.
    pub text: Vec<String>,
    /// Jendela Joki sendiri.
    pub own: bool,
    /// User lagi memakai jendela ini, walaupun Joki kerjanya di app lain.
    pub front: bool,
}

/// Yang ada di bawah mouse user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pointed {
    pub app: String,
    pub bundle_id: String,
    pub name: String,
    pub screen: usize,
}

/// Semua yang dilihat user di luar jendela yang aktif, di semua layar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Around {
    /// Letak tiap layar.
    pub screens: Vec<String>,
    /// Layar tempat jendela yang aktif.
    pub here: usize,
    pub pointed: Option<Pointed>,
    pub windows: Vec<Window>,
}

#[derive(Clone, Debug, Default)]
pub struct Observation {
    pub app: String,
    pub bundle_id: String,
    pub window: String,
    pub url: Option<String>,
    /// App yang lagi kebuka, supaya model tahu nama persisnya.
    pub running: Vec<String>,
    pub focus: Option<Focus>,
    pub elements: Vec<Element>,
    /// JPEG base64 dari jendela aktif saja.
    pub screenshot: Option<String>,
    /// Kenapa gambarnya nggak ada, padahal diminta.
    pub blur: Option<String>,
    /// Bedanya gambar ini dengan gambar sebelumnya yang dilihat model.
    pub compared: Option<String>,
    /// Gambar dari file yang barusan ditonton, dan keterangannya. Terpisah dari gambar layarnya.
    pub sheet: Option<(String, String)>,
    /// Isi halaman lengkap, kalau diminta lewat `Action::Read`.
    pub reading: Option<String>,
    /// Bedanya dengan layar terakhir yang dilihat model.
    pub changes: Vec<String>,
    /// Daftar elemennya kepotong karena kebanyakan.
    pub cut: bool,
    /// Kotak jendelanya di layar.
    pub area: Option<[i32; 4]>,
    /// App-nya menggambar isinya sendiri, dan ini hasil bacaannya. `Err` = kenapa nggak kebaca.
    pub drawn: Option<Result<(), String>>,
    /// Teks yang lagi diblok user.
    pub selected: String,
    pub around: Around,
    /// `screenshot` itu gambar jendela lain, bukan yang aktif.
    pub shot_of: Option<usize>,
}

impl Observation {
    /// Sebagian besar jendelanya kosong menurut macOS, padahal pasti ada isinya. Berarti app-nya
    /// menggambar sendiri, dan isinya harus dibaca dari gambar.
    pub fn is_drawn(&self) -> bool {
        const ACROSS: i32 = 16;
        const DOWN: i32 = 12;
        let Some([x, y, w, h]) = self.area.filter(|a| a[2] > 320 && a[3] > 240) else {
            return false;
        };
        let mut covered = [false; (ACROSS * DOWN) as usize];
        for e in &self.elements {
            let Some([ex, ey, ew, eh]) = e.at.filter(|_| e.role != "AXMenuBarItem") else {
                continue;
            };
            // Dokumen kosong tetap dokumen, bukan gambar. Bungkus besar tanpa isi nggak dihitung.
            let big = i64::from(ew) * i64::from(eh) * 3 > i64::from(w) * i64::from(h);
            if big && !is_text_input(&e.role) {
                continue;
            }
            for cy in 0..DOWN {
                for cx in 0..ACROSS {
                    let (left, top) = (x + cx * w / ACROSS, y + cy * h / DOWN);
                    let hit = ex < left + w / ACROSS
                        && ex + ew > left
                        && ey < top + h / DOWN
                        && ey + eh > top;
                    covered[(cy * ACROSS + cx) as usize] |= hit;
                }
            }
        }
        let filled = covered.iter().filter(|c| **c).count() as i32;
        filled * 100 < ACROSS * DOWN * 34
    }

    /// Elemen dengan nama itu. Yang baru muncul sejak `before` didahulukan, karena rencana biasanya
    /// menunggu tombol yang keluar setelah langkah sebelumnya.
    pub fn named(&self, label: &str, before: Option<&Observation>) -> Named<'_> {
        let want = label.trim().to_lowercase();
        if want.is_empty() {
            return Named::None;
        }
        // Menu bar dan teks biasa cuma dipakai kalau nggak ada yang lain.
        let tier = |e: &Element| match e.role.as_str() {
            "AXMenuBarItem" => 2,
            "AXStaticText" | "AXSeenText" => 1,
            _ => 0,
        };
        let same = |e: &&Element| e.label.trim().to_lowercase() == want;
        for t in 0..3 {
            let mut hits: Vec<&Element> = self.elements.iter().filter(|e| tier(e) == t).collect();
            hits.retain(same);
            hits = distinct(hits);
            if hits.len() > 1 {
                let fresh = |e: &&&Element| before.is_some_and(|b| !b.has_twin(e));
                let new: Vec<&Element> = hits.iter().filter(fresh).copied().collect();
                if new.len() == 1 {
                    return Named::One(new[0]);
                }
                return Named::Many(hits);
            }
            if let Some(e) = hits.first() {
                return Named::One(e);
            }
        }
        // Sebagian nama, tapi harus kata utuh. "OK" bukan bagian dari "Bookmarks".
        let words = |s: &str| -> Vec<String> {
            let s = s.to_lowercase();
            let w = s.split(|c: char| !c.is_alphanumeric());
            w.filter(|w| !w.is_empty()).map(String::from).collect()
        };
        let part = words(&want);
        let holds = |e: &&Element| {
            tier(e) == 0
                && !part.is_empty()
                && words(&e.label).windows(part.len()).any(|w| w == part)
        };
        let close = distinct(self.elements.iter().filter(holds).collect());
        match close.as_slice() {
            [e] => Named::Close(e),
            _ => Named::None,
        }
    }

    /// Elemen yang sama persis, sampai ke tempatnya.
    fn has_twin(&self, e: &Element) -> bool {
        let same = |o: &Element| o.role == e.role && o.label == e.label && near(o.at, e.at);
        self.elements.iter().any(same)
    }

    /// Tulisan terdekat dari elemen ini, buat bedain tombol yang namanya sama atau kosong.
    pub fn beside(&self, e: &Element) -> Option<&str> {
        let [x, y, w, h] = e.at?;
        let (cx, cy) = (x + w / 2, y + h / 2);
        let far = |o: &Element| {
            let [ox, oy, ow, oh] = o.at?;
            // Jarak dari tepi, bukan dari tengah. Yang sebaris atau tepat di atasnya lebih relevan.
            let dx = (ox - cx).max(cx - (ox + ow)).max(0);
            let dy = (oy - cy).max(cy - (oy + oh)).max(0);
            let below = i32::from(oy > y + h) * 60;
            Some(dx + dy * 3 + below)
        };
        let others = self.elements.iter().filter(|o| {
            o.id != e.id && !o.label.is_empty() && o.label != e.label && o.role != "AXMenuBarItem"
        });
        others
            .filter_map(|o| Some((far(o)?, o)))
            .filter(|(d, _)| *d < 700)
            .min_by_key(|(d, o)| (*d, o.id))
            .map(|(_, o)| o.label.as_str())
    }

    /// Ada elemen lain dengan jenis dan nama yang sama, atau namanya kosong.
    pub fn is_vague(&self, e: &Element) -> bool {
        e.label.is_empty()
            || self
                .elements
                .iter()
                .any(|o| o.id != e.id && o.role == e.role && o.label == e.label)
    }

    /// Sidik layarnya, buat tahu pernah ada di sini.
    pub fn print(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (&self.bundle_id, &self.window, &self.url).hash(&mut h);
        for e in &self.elements {
            (&e.role, &e.label, &e.value).hash(&mut h);
        }
        let focus = self.focus.as_ref().map(|f| (&f.role, &f.label, &f.value));
        focus.hash(&mut h);
        h.finish()
    }

    /// Sidik keadaannya, buat tahu ada yang baru atau cuma balik lagi. Jam yang jalan sendiri nggak
    /// dihitung.
    pub fn scene(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let clock = |s: &str| {
            let near = |i: usize| s.as_bytes().get(i).is_some_and(u8::is_ascii_digit);
            s.char_indices()
                .any(|(i, c)| c == ':' && i > 0 && near(i - 1) && near(i + 1))
        };
        let mut h = DefaultHasher::new();
        (&self.bundle_id, &self.window, &self.url).hash(&mut h);
        for e in self
            .elements
            .iter()
            .filter(|e| !clock(&e.label) && !clock(&e.value))
        {
            (&e.role, &e.label, &e.value).hash(&mut h);
        }
        h.finish()
    }

    /// Kolom isian dengan nama itu: namanya sendiri, isinya, atau tulisan di sebelahnya. Kalau
    /// kolomnya cuma satu, pasti itu.
    pub fn field(&self, name: &str) -> Option<usize> {
        let want = name.trim().to_lowercase();
        let fields = || self.elements.iter().filter(|e| is_text_input(&e.role));
        let has = |s: &str| s.trim().to_lowercase().contains(&want);
        let exact = fields().find(|e| e.label.trim().to_lowercase() == want);
        let close = || fields().find(|e| has(&e.label));
        let beside = || fields().find(|e| self.beside(e).is_some_and(has));
        let role = || {
            let search = ["cari", "search", "find"].iter().any(|w| want.contains(w));
            fields().find(|e| search && e.role == "AXSearchField")
        };
        // Satu-satunya kolom, dan nggak ada tulisan apa pun yang bilang itu kolom lain.
        let only = || {
            let mut all = fields();
            let one = all.next().filter(|_| all.next().is_none());
            one.filter(|e| e.label.trim().is_empty() && self.beside(e).is_none())
        };
        exact
            .or_else(close)
            .or_else(role)
            .or_else(beside)
            .or_else(only)
            .map(|e| e.id)
    }

    /// Elemen yang dibahas teks ini, dari kata-kata yang sama. Kata yang jarang muncul di layar
    /// lebih berarti dari yang ada di mana-mana. Yang ditebalkan dihitung dobel.
    pub fn subject(&self, text: &str) -> Option<usize> {
        const DULL: &[&str] = &[
            "yang", "dan", "atau", "ini", "itu", "ada", "dari", "untuk", "buat", "dengan", "kamu",
            "aku", "bisa", "akan", "juga", "sudah", "udah", "lagi", "the", "and", "for", "with",
            "this", "that", "you", "your", "are", "from", "can", "not", "tidak", "nggak", "kalau",
            "di", "ke", "ya", "to", "of", "in", "on", "is", "it", "or", "an", "at",
        ];
        let split = |s: &str| -> Vec<String> {
            let s = s.to_lowercase();
            s.split(|c: char| !c.is_alphanumeric())
                .filter(|w| w.chars().count() > 1 && !DULL.contains(w))
                .map(String::from)
                .collect()
        };
        let mut want: HashMap<String, f32> = HashMap::new();
        for (i, part) in text.split("**").enumerate() {
            let weight = if i % 2 == 1 { 2.0 } else { 1.0 };
            for w in split(part) {
                let old = want.entry(w).or_default();
                *old = old.max(weight);
            }
        }
        let placed = |e: &&Element| e.at.is_some() && e.role != "AXMenuBarItem";
        let all: Vec<(&Element, Vec<String>)> = self
            .elements
            .iter()
            .filter(placed)
            .map(|e| (e, split(&format!("{} {}", e.label, e.value))))
            .collect();
        let mut common: HashMap<&str, f32> = HashMap::new();
        for (_, words) in &all {
            let mut words: Vec<&str> = words.iter().map(String::as_str).collect();
            words.sort_unstable();
            words.dedup();
            for w in words {
                *common.entry(w).or_default() += 1.0;
            }
        }
        let score = |words: &[String]| {
            // Cuma kena satu kata dari label pendek itu kebetulan: catatan soal update Joki
            // nggak ada urusannya dengan tombol "Update Now" di situs lain.
            let hits = words.iter().filter(|w| want.contains_key(*w)).count();
            if hits < 3 && hits * 10 < words.len() * 7 {
                return 0.0;
            }
            let mut seen: Vec<&String> = vec![];
            let mut sum = 0.0;
            for w in words {
                if let Some(weight) = want.get(w).filter(|_| !seen.contains(&w)) {
                    seen.push(w);
                    sum += weight / common.get(w.as_str()).copied().unwrap_or(1.0);
                }
            }
            // Paragraf panjang selalu punya kata yang sama, jadi bukan bukti yang kuat.
            sum / (1.0 + words.len() as f32 / 12.0)
        };
        let best = all
            .iter()
            .map(|(e, w)| (score(w), e.id))
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)))?;
        (best.0 >= 0.7).then_some(best.1)
    }

    pub fn element(&self, id: usize) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    /// `action` yang sama di layar `now`, atau `None` kalau targetnya sudah bukan itu lagi.
    /// Nomor elemen boleh geser, misalnya karena ada pesan masuk, asal elemennya tetap yang itu.
    /// `strict`: alamat halamannya juga harus persis, dipakai setelah user kasih izin.
    pub fn again(&self, now: &Observation, action: &Action, strict: bool) -> Option<Action> {
        if self.bundle_id != now.bundle_id {
            return None;
        }
        let place = match (&self.url, &now.url) {
            (Some(a), Some(b)) => a == b || !strict && host(a) == host(b),
            // Halaman yang masih dimuat belum punya alamat. Judulnya sudah cukup, kecuali
            // setelah user kasih izin.
            (None, None) => calm(&self.window) == calm(&now.window),
            _ => !strict && calm(&self.window) == calm(&now.window),
        };
        let moved = |id: usize| {
            let was = self.element(id)?;
            let twin = |e: &&Element| e.role == was.role && e.label == was.label;
            if !self.is_vague(was) {
                if now.element(id).filter(twin).is_some() {
                    return Some(id);
                }
                let mut like = now.elements.iter().filter(twin);
                let first = like.next()?;
                return like.next().is_none().then_some(first.id);
            }
            // Tombol kembar: yang dicocokkan tetangganya, karena nomornya bisa pindah ke kembarannya.
            let beside = self.beside(was);
            let kin = |e: &&Element| twin(e) && now.beside(e) == beside;
            let same: Vec<&Element> = now.elements.iter().filter(kin).collect();
            match same.as_slice() {
                [e] if beside.is_some() => Some(e.id),
                // Tetangganya juga kembar, atau nggak punya tetangga: cuma percaya tempatnya.
                all => all.iter().find(|e| near(e.at, was.at)).map(|e| e.id),
            }
        };
        match action {
            Action::Click { id, how } => {
                let id = moved(*id).filter(|_| place)?;
                Some(Action::Click { id, how: *how })
            }
            Action::SetValue { id, value } => {
                let id = moved(*id).filter(|_| place)?;
                Some(Action::SetValue { id, value: *value })
            }
            Action::TypeText {
                text,
                id: Some(id),
                replace,
                into,
            } => Some(Action::TypeText {
                into: into.clone(),
                text: text.clone(),
                id: Some(moved(*id).filter(|_| place)?),
                replace: *replace,
            }),
            Action::Hover { id } => moved(*id).filter(|_| place).map(|id| Action::Hover { id }),
            Action::Mark { id, label } => Some(Action::Mark {
                id: moved(*id).filter(|_| place)?,
                label: label.clone(),
            }),
            // Catatannya tetap berguna walaupun elemennya sudah pindah.
            Action::Write {
                text,
                title,
                id: Some(id),
                place: corner,
                keep,
            } => Some(Action::Write {
                text: text.clone(),
                title: title.clone(),
                id: moved(*id).filter(|_| place),
                place: corner.clone(),
                keep: *keep,
            }),
            Action::Scroll {
                lines,
                across,
                id: Some(id),
            } => {
                let id = Some(moved(*id).filter(|_| place)?);
                let (lines, across) = (*lines, *across);
                Some(Action::Scroll { lines, across, id })
            }
            Action::TypeText { .. } | Action::PressKey { .. } => {
                let key = |o: &Observation| o.focus.clone().map(|f| (f.role, f.label, f.secure));
                (place && key(self) == key(now)).then(|| action.clone())
            }
            Action::ClickAt { .. }
            | Action::HoverAt { .. }
            | Action::Drag { .. }
            | Action::Reflex { .. }
            | Action::Draw { .. }
            | Action::Gesture { .. } => place.then(|| action.clone()),
            _ => Some(action.clone()),
        }
    }

    /// Teks itu lagi kelihatan di layar. Yang diketik sendiri di kolom isian nggak dihitung,
    /// karena itu belum tentu sudah terkirim atau tersimpan.
    pub fn shows(&self, text: &str) -> bool {
        let want = text.trim().to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&want);
        let on_page = |e: &Element| has(&e.label) || !is_text_input(&e.role) && has(&e.value);
        !want.is_empty() && (has(&self.window) || self.elements.iter().any(on_page))
    }

    /// Yang berubah sejak `before`. Kosong berarti nggak ada yang kelihatan berubah.
    pub fn diff(&self, before: &Observation) -> Vec<String> {
        const MOST: usize = 14;
        if (&self.bundle_id, &self.window) != (&before.bundle_id, &before.window) {
            return vec![format!(
                "now in {:?} ({}), before in {:?} ({})",
                self.window, self.app, before.window, before.app
            )];
        }
        // Yang namanya kembar dihitung jumlahnya, jadi catatan kosong kedua tetap ketahuan.
        let name = |e: &Element| match e.label.is_empty() {
            true => format!("unnamed {}", e.role.trim_start_matches("AX")),
            false => format!("{:?}", e.label),
        };
        let extra = |a: &Observation, b: &Observation| {
            let mut had: HashMap<String, usize> = HashMap::new();
            for e in &b.elements {
                *had.entry(name(e)).or_default() += 1;
            }
            let mut out: Vec<String> = vec![];
            for n in a.elements.iter().map(name) {
                match had.get_mut(&n) {
                    Some(left) if *left > 0 => *left -= 1,
                    _ if out.len() < MOST && !out.contains(&n) => out.push(n),
                    _ => {}
                }
            }
            out.join(", ")
        };
        let mut out = vec![];
        if self.url != before.url {
            out.push(format!(
                "url is now {:?}",
                self.url.as_deref().unwrap_or("")
            ));
        }
        let (new, old) = (extra(self, before), extra(before, self));
        if !new.is_empty() {
            out.push(format!("appeared: {new}"));
        }
        if !old.is_empty() {
            out.push(format!("gone: {old}"));
        }
        // Isi kolom, centang, dan slider.
        let values = self.elements.iter().filter_map(|e| {
            let mut twins = before.elements.iter();
            let was = twins.find(|o| o.role == e.role && o.label == e.label && near(o.at, e.at))?;
            (was.value != e.value).then(|| {
                let short = |s: &str| s.chars().take(60).collect::<String>();
                format!(
                    "{:?} went from {:?} to {:?}",
                    e.label,
                    short(&was.value),
                    short(&e.value)
                )
            })
        });
        out.extend(values.take(6));
        let focus = |o: &Observation| o.focus.clone().map(|f| (f.role, f.label));
        if focus(self) != focus(before) {
            out.push(match &self.focus {
                Some(f) => format!(
                    "focus is now on {} {:?}",
                    f.role.trim_start_matches("AX"),
                    f.label
                ),
                None => "nothing has focus now".into(),
            });
        } else if let (Some(a), Some(b)) = (&before.focus, &self.focus) {
            if a.value != b.value && !out.iter().any(|l| l.contains("went from")) {
                out.push("the text in the focused field changed".into());
            }
        }
        out
    }

    /// `diff` buat ditunjukin ke model.
    pub fn since(&self, before: &Observation) -> Vec<String> {
        let out = self.diff(before);
        match out.is_empty() {
            true => vec!["nothing visible changed".into()],
            false => out,
        }
    }
}

/// Kira-kira di tempat yang sama. Yang nggak punya posisi dianggap sama.
fn near(a: Option<[i32; 4]>, b: Option<[i32; 4]>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a[0] - b[0]).abs() < 24 && (a[1] - b[1]).abs() < 24,
        _ => true,
    }
}

/// Satu tombol sering muncul dua kali: bungkusnya dan isinya. Yang bertumpuk dihitung satu, dan
/// yang dipilih yang paling bisa diklik.
fn distinct(hits: Vec<&Element>) -> Vec<&Element> {
    let rank = |e: &Element| match e.role.as_str() {
        "AXButton" | "AXCheckBox" | "AXRadioButton" | "AXPopUpButton" | "AXMenuButton" => 0,
        "AXLink" | "AXTab" | "AXMenuItem" => 1,
        r if is_text_input(r) => 1,
        "AXImage" | "AXCell" => 3,
        _ => 2,
    };
    let covers = |a: [i32; 4], b: [i32; 4]| {
        let (cx, cy) = (b[0] + b[2] / 2, b[1] + b[3] / 2);
        (a[0]..=a[0] + a[2]).contains(&cx) && (a[1]..=a[1] + a[3]).contains(&cy)
    };
    let mut out: Vec<&Element> = vec![];
    for e in hits {
        let stacked = |o: &&mut &Element| match (o.at, e.at) {
            (Some(a), Some(b)) => covers(a, b) || covers(b, a),
            _ => false,
        };
        match out.iter_mut().find(stacked) {
            Some(o) if rank(e) < rank(o) => *o = e,
            Some(_) => {}
            None => out.push(e),
        }
    }
    out
}

/// Judul jendela tanpa penghitung, misalnya "(3) WhatsApp" jadi "WhatsApp".
fn calm(title: &str) -> String {
    let keep = |c: &char| !c.is_ascii_digit() && !matches!(c, '(' | ')' | '•' | '●' | '*' | ' ');
    title.chars().filter(keep).collect()
}

impl Action {
    pub fn kind(&self) -> &'static str {
        match self {
            Action::Click { .. } | Action::ClickAt { .. } | Action::ClickText { .. } => "click",
            Action::Drag { .. } | Action::Gesture { .. } | Action::Draw { .. } => "drag",
            Action::Reflex { .. } => "click",
            Action::Hover { .. } | Action::HoverAt { .. } => "hover",
            Action::Volume { .. } => "volume",
            Action::ScrollTo { .. } => "scroll",
            Action::Menu { .. } => "menu",
            Action::SetValue { .. } => "drag",
            Action::WaitFor { .. } => "wait",
            Action::TypeText { .. } => "type",
            Action::PressKey { .. } => "key",
            Action::Scroll { .. } => "scroll",
            Action::OpenApp { .. } | Action::OpenUrl { .. } => "open",
            Action::Wait { .. } => "wait",
            Action::Write { .. } | Action::Mark { .. } | Action::Erase {} => "note",
            Action::Joki { .. } => "open",
            Action::Plan { .. } | Action::Remember { .. } => "think",
            Action::Learn { .. } => "learn",
            Action::Run { .. } => "code",
            Action::GiveFiles { .. } => "drag",
            Action::WatchFile { .. } => "think",
            Action::ReadCells { .. } | Action::ReadDocument { .. } => "think",
            Action::WriteCells { .. } | Action::WriteDocument { .. } => "type",
            Action::SwitchWindow { .. } => "open",
            Action::Look { .. }
            | Action::Read { .. }
            | Action::Ask { .. }
            | Action::Done { .. } => "think",
        }
    }

    /// Dibuat dari data layar, bukan dari klaim model, karena dipakai di konfirmasi.
    pub fn describe(&self, obs: &Observation) -> String {
        match self {
            Action::Click { id, how } => {
                let verb = match how {
                    Press::Left => t("Klik", "Click"),
                    Press::Double | Press::Triple => t("Klik dua kali", "Double-click"),
                    Press::Right => t("Klik kanan", "Right-click"),
                };
                match obs.element(*id) {
                    Some(e) if !e.name().is_empty() => {
                        tr!("{verb} “{}” di {}", "{verb} “{}” in {}", e.name(), obs.app)
                    }
                    _ => tr!(
                        "{verb} tombol tanpa nama di {}",
                        "{verb} an unnamed button in {}",
                        obs.app
                    ),
                }
            }
            Action::ClickAt { .. } => tr!("Klik satu titik di {}", "Click a spot in {}", obs.app),
            Action::ClickText { label, .. } => {
                tr!("Klik “{label}” di {}", "Click “{label}” in {}", obs.app)
            }
            Action::Hover { id } => match obs.element(*id) {
                Some(e) if !e.label.is_empty() => {
                    tr!("Arahin kursor ke “{}”", "Point at “{}”", e.label)
                }
                _ => tr!("Arahin kursor di {}", "Move the pointer in {}", obs.app),
            },
            Action::HoverAt { .. } => tr!("Arahin kursor di {}", "Move the pointer in {}", obs.app),
            Action::Drag { .. } => tr!("Geser sesuatu di {}", "Drag something in {}", obs.app),
            Action::Draw { drawing } => {
                let what = drawing.told();
                tr!("{what} di {}", "{what} in {}", obs.app)
            }
            Action::Reflex { rule } => {
                let s = rule.ms as f64 / 1000.0;
                tr!(
                    "Refleks {s} detik di {}",
                    "Reflexes for {s} s in {}",
                    obs.app
                )
            }
            Action::Gesture { hands, .. } => {
                let keys: Vec<&str> = hands
                    .iter()
                    .map(|h| h.keys.trim())
                    .filter(|k| !k.is_empty())
                    .collect();
                let spots = hands.iter().filter(|h| !h.path.is_empty()).count();
                let each = match (keys.is_empty(), spots) {
                    (true, n) => tr!("{n} titik", "{n} spots"),
                    (false, 0) => keys.join(", "),
                    (false, n) => tr!("{} dan {n} titik", "{} and {n} spots", keys.join(", ")),
                };
                tr!("Barengan: {each} di {}", "At once: {each} in {}", obs.app)
            }
            Action::TypeText { text, .. } => {
                tr!("Ketik “{text}” di {}", "Type “{text}” in {}", obs.app)
            }
            Action::ScrollTo { text } => tr!("Cari “{text}” di {}", "Find “{text}” in {}", obs.app),
            Action::Menu { path } => tr!("Pilih menu {path} di {}", "Choose {path} in {}", obs.app),
            Action::SetValue { id, value } => match obs.element(*id) {
                Some(e) if !e.label.is_empty() => {
                    tr!("Ubah “{}” jadi {value}", "Set “{}” to {value}", e.label)
                }
                _ => tr!("Ubah nilainya jadi {value}", "Set the value to {value}"),
            },
            Action::WaitFor { text, gone: false } => {
                tr!("Nunggu “{text}” muncul", "Wait for “{text}”")
            }
            Action::WaitFor { text, .. } => {
                tr!("Nunggu “{text}” hilang", "Wait until “{text}” is gone")
            }
            Action::SwitchWindow { window } => {
                match obs.around.windows.iter().find(|w| w.id == *window) {
                    Some(w) => tr!("Pindah ke {}", "Switch to {}", w.app),
                    None => t("Pindah jendela", "Switch window").into(),
                }
            }
            Action::Read { .. } => tr!("Baca isi {}", "Read {}", obs.app),
            Action::PressKey { keys, times } => match times {
                Some(n) if *n > 1 => tr!(
                    "Tekan {keys} {n} kali di {}",
                    "Press {keys} {n} times in {}",
                    obs.app
                ),
                _ => tr!("Tekan {keys} di {}", "Press {keys} in {}", obs.app),
            },
            Action::Scroll { lines, across, .. } => match (*lines, *across) {
                (0, x) if x < 0 => t("Scroll ke kiri", "Scroll left").into(),
                (0, x) if x > 0 => t("Scroll ke kanan", "Scroll right").into(),
                (y, _) if y < 0 => t("Scroll ke atas", "Scroll up").into(),
                _ => t("Scroll ke bawah", "Scroll down").into(),
            },
            Action::Volume { to } => match to.as_str() {
                "up" => t("Gedein volume", "Volume up").into(),
                "down" => t("Kecilin volume", "Volume down").into(),
                "mute" => t("Matiin suara", "Mute sound").into(),
                "unmute" => t("Nyalain suara", "Unmute sound").into(),
                n => tr!("Volume jadi {n}", "Volume to {n}"),
            },
            Action::OpenApp { name } => tr!("Buka {name}", "Open {name}"),
            Action::OpenUrl { url } => tr!("Buka {url}", "Open {url}"),
            Action::Wait { .. } => t("Nunggu sebentar", "Wait a moment").into(),
            Action::Look { .. } => t("Lihat layar", "Look at the screen").into(),
            Action::Ask { question, .. } => question.clone(),
            Action::Write { text, title, .. } => {
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let all = [title.as_str(), &text].join(" ");
                tr!("Catatan: {}", "Note: {}", all.trim())
            }
            Action::Mark { id, .. } => match obs.element(*id) {
                Some(e) if !e.label.is_empty() => tr!("Tandai “{}”", "Mark “{}”", e.label),
                _ => t("Tandai di layar", "Mark it on screen").into(),
            },
            Action::ReadDocument { .. } => t("Baca dokumennya", "Read the document").into(),
            Action::GiveFiles { paths, .. } => {
                let name = |p: &String| {
                    p.trim_end_matches('/')
                        .rsplit('/')
                        .next()
                        .unwrap_or(p)
                        .to_string()
                };
                let names: Vec<String> = paths.iter().take(3).map(name).collect();
                let more = match paths.len() {
                    0..=3 => String::new(),
                    n => tr!(" dan {} lagi", " and {} more", n - 3),
                };
                tr!(
                    "Masukin {}{more} ke {}",
                    "Give {}{more} to {}",
                    names.join(", "),
                    obs.app
                )
            }
            Action::Learn { lesson, .. } => tr!("Belajar: {lesson}", "Learned: {lesson}"),
            Action::WatchFile { path, .. } => {
                let name = path.rsplit('/').next().unwrap_or(path);
                tr!("Tonton {name}", "Watch {name}")
            }
            Action::WriteDocument { restore: true, .. } => {
                t("Balikin dokumennya kayak semula", "Put the document back").into()
            }
            Action::WriteDocument { edits, .. } => {
                let words = |e: &crate::paper::Edit| e.text.split_whitespace().count();
                let n: usize = edits.iter().map(words).sum();
                match n {
                    0 => t("Rapiin dokumennya", "Edit the document").into(),
                    n => tr!(
                        "Tulis {n} kata di dokumen",
                        "Write {n} words in the document"
                    ),
                }
            }
            Action::ReadCells { range } => match range.trim() {
                "" => t("Baca tabelnya", "Read the table").into(),
                r => tr!("Baca sel {r}", "Read cells {r}"),
            },
            Action::WriteCells { start, rows } => {
                let n: usize = rows.iter().map(Vec::len).sum();
                tr!("Isi {n} sel mulai {start}", "Fill {n} cells from {start}")
            }
            Action::Run { app, why, .. } => match why.trim() {
                "" => tr!("Jalanin kode di {app}", "Run code in {app}"),
                // Perintah aslinya ditunjukin di bawahnya, jadi nggak perlu bilang "shell" lagi.
                why if crate::script::tongue(app) == crate::script::Tongue::Shell => why.into(),
                why => format!("{app}: {why}"),
            },
            Action::Plan { items, .. } => tr!("Rencana: {} langkah", "Plan: {} steps", items.len()),
            Action::Remember { fact, .. } => tr!("Ingat: {fact}", "Remember: {fact}"),
            Action::Joki { what } => match what.as_str() {
                "update" => t("Update Joki", "Update Joki").into(),
                "mute" => t("Matiin mic", "Mute the mic").into(),
                _ => t("Buka Joki", "Open Joki").into(),
            },
            Action::Erase {} => t("Hapus catatan di layar", "Clear the notes").into(),
            Action::Done { summary, .. } => summary.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(id: usize, role: &str, label: &str, value: &str, at: [i32; 4]) -> Element {
        Element {
            id,
            role: role.into(),
            label: label.into(),
            value: value.into(),
            at: Some(at),
        }
    }
    fn page(elements: Vec<Element>) -> Observation {
        Observation {
            bundle_id: "x".into(),
            elements,
            ..Default::default()
        }
    }
    /// Dua baris, masing-masing nama dan tombol hapusnya.
    fn rows(names: &[&str]) -> Observation {
        let mut all = vec![];
        for (i, n) in names.iter().enumerate() {
            let y = i as i32 * 40;
            all.push(el(all.len(), "AXStaticText", n, "", [0, y, 100, 20]));
            all.push(el(all.len(), "AXButton", "Hapus", "", [300, y, 50, 20]));
        }
        page(all)
    }

    #[test]
    fn changes_include_values_and_twins() {
        let before = page(vec![
            el(0, "AXTextField", "Nama", "", [0, 0, 100, 20]),
            el(1, "AXCheckBox", "Setuju", "0", [0, 40, 100, 20]),
        ]);
        let mut after = before.clone();
        after.elements[0].value = "Rani".into();
        after.elements[1].value = "1".into();
        assert_eq!(
            after.since(&before),
            [
                "\"Nama\" went from \"\" to \"Rani\"",
                "\"Setuju\" went from \"0\" to \"1\""
            ]
        );
        assert_eq!(
            rows(&["A"]).since(&rows(&["A"])),
            ["nothing visible changed"]
        );
        assert_eq!(
            rows(&["A", "A"]).since(&rows(&["A"])),
            ["appeared: \"A\", \"Hapus\""]
        );
    }

    #[test]
    fn identical_buttons_are_told_apart_by_their_neighbours() {
        let click = |id| Action::Click {
            id,
            how: Press::Left,
        };
        let was = rows(&["Rani", "Bagas"]);
        // Pesan baru masuk di atas, jadi semua nomornya geser.
        let now = rows(&["Dewi", "Rani", "Bagas"]);
        assert_eq!(was.again(&now, &click(1), false), Some(click(3)));
        // Barisnya hilang. Jangan sampai yang kehapus baris lain.
        assert_eq!(was.again(&rows(&["Bagas"]), &click(1), false), None);
    }

    #[test]
    fn a_note_finds_what_it_is_about() {
        let o = page(vec![
            el(
                0,
                "AXStaticText",
                "Harga saham hari ini",
                "",
                [0, 0, 300, 20],
            ),
            el(1, "AXStaticText", "BBRI", "", [0, 40, 60, 20]),
            el(2, "AXStaticText", "BMRI", "", [0, 80, 60, 20]),
            el(3, "AXButton", "Unduh laporan", "", [400, 0, 90, 30]),
        ]);
        assert_eq!(
            o.subject("**BBRI** naik 2%, paling menarik buat entry"),
            Some(1)
        );
        assert_eq!(
            o.subject("Pencet unduh buat dapet laporan lengkapnya"),
            Some(3)
        );
        assert_eq!(o.subject("Cuaca di Bandung cerah"), None);
        // Satu kata yang kebetulan sama bukan berarti itu yang dibahas.
        let doku = page(vec![el(0, "AXButton", "Update Now", "", [0, 0, 90, 30])]);
        assert_eq!(
            doku.subject("**Update Joki** Belum ke-update. Klik ikon Joki"),
            None
        );
    }

    #[test]
    fn drawn_windows_are_recognised() {
        let toolbar: Vec<Element> = (0..30)
            .map(|i| el(i, "AXButton", "Bold", "", [10 + i as i32 * 30, 20, 24, 24]))
            .collect();
        let mut o = page(toolbar);
        o.area = Some([0, 0, 1200, 800]);
        assert!(o.is_drawn(), "Google Sheets: cuma toolbar-nya yang kebaca");
        let doc = el(99, "AXTextArea", "", "", [0, 60, 1200, 740]);
        o.elements.push(doc);
        assert!(!o.is_drawn(), "dokumen kosong bukan gambar");
        let mut list = page(
            (0..40)
                .map(|i| el(i, "AXStaticText", "baris", "", [0, i as i32 * 20, 900, 18]))
                .collect(),
        );
        list.area = Some([0, 0, 1200, 800]);
        assert!(!list.is_drawn());
    }

    #[test]
    fn a_field_is_found_by_its_name() {
        let o = page(vec![
            el(0, "AXStaticText", "Nama lengkap", "", [0, 0, 100, 20]),
            el(1, "AXTextField", "", "", [120, 0, 200, 20]),
            el(2, "AXTextField", "Kota asal", "", [120, 60, 200, 20]),
            el(3, "AXSearchField", "", "", [500, 300, 200, 20]),
        ]);
        assert_eq!(o.field("kota"), Some(2));
        assert_eq!(o.field("Nama lengkap"), Some(1));
        assert_eq!(o.field("alamat"), None);
        assert_eq!(o.field("kolom cari"), Some(3));
        let one = page(vec![el(4, "AXTextArea", "", "", [0, 0, 10, 10])]);
        assert_eq!(one.field("pesan"), Some(4));
        // Kolom yang dicari belum kelihatan. Jangan sampai nimpa kolom "Name".
        let form = page(vec![el(5, "AXTextField", "Name", "Rani", [0, 0, 90, 20])]);
        assert_eq!(form.field("Company name"), None);
    }

    #[test]
    fn a_wrapped_button_counts_once() {
        let mut o = page(vec![
            el(0, "AXCell", "Kirim", "", [0, 0, 120, 40]),
            el(1, "AXButton", "Kirim", "", [10, 5, 100, 30]),
            el(2, "AXMenuBarItem", "File", "", [0, 0, 30, 20]),
            el(3, "AXButton", "File", "", [0, 100, 30, 20]),
        ]);
        assert!(matches!(o.named("kirim", None), Named::One(e) if e.id == 1));
        assert!(matches!(o.named("File", None), Named::One(e) if e.id == 3));
        // Yang baru muncul didahulukan.
        let before = o.clone();
        let fresh = el(4, "AXButton", "Kirim", "", [400, 300, 100, 30]);
        o.elements.push(fresh);
        assert!(matches!(o.named("Kirim", None), Named::Many(all) if all.len() == 2));
        assert!(matches!(o.named("Kirim", Some(&before)), Named::One(e) if e.id == 4));
        // Sebagian nama cuma kalau kata utuh.
        assert!(matches!(o.named("kir", None), Named::None));
    }
}
