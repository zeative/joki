use crate::policy::host;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Press {
    #[default]
    Left,
    Double,
    Triple,
    Right,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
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
        /// Kolom yang diisi. Kosong berarti yang lagi aktif.
        #[serde(default)]
        id: Option<usize>,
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
    /// Minta semua teks di halaman, termasuk yang belum kelihatan.
    Read {},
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
    Look {},
    Ask {
        question: String,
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
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Focus {
    pub role: String,
    pub label: String,
    #[serde(skip)]
    pub value: String,
    pub secure: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Observation {
    pub app: String,
    pub bundle_id: String,
    pub window: String,
    pub url: Option<String>,
    pub focus: Option<Focus>,
    pub elements: Vec<Element>,
    /// JPEG base64 dari jendela aktif saja.
    pub screenshot: Option<String>,
    /// Isi halaman lengkap, kalau diminta lewat `Action::Read`.
    pub reading: Option<String>,
    /// Bedanya dengan layar terakhir yang dilihat model.
    pub changes: Vec<String>,
}

impl Observation {
    /// Elemen dengan nama itu. Sama persis dulu, baru yang mengandung, asal cuma satu.
    pub fn named(&self, label: &str) -> Option<&Element> {
        let want = label.trim().to_lowercase();
        if want.is_empty() {
            return None;
        }
        let usable = || self.elements.iter().filter(|e| e.role != "AXStaticText");
        usable()
            .find(|e| e.label.to_lowercase() == want)
            .or_else(|| {
                let mut close = usable().filter(|e| e.label.to_lowercase().contains(&want));
                close.next().filter(|_| close.next().is_none())
            })
            .or_else(|| {
                self.elements
                    .iter()
                    .find(|e| e.label.to_lowercase() == want)
            })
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
            (None, None) => calm(&self.window) == calm(&now.window),
            _ => false,
        };
        let moved = |id: usize| {
            let was = self.element(id)?;
            let same = |e: &&Element| e.role == was.role && e.label == was.label;
            if now.element(id).filter(same).is_some() {
                return Some(id);
            }
            let mut like = now.elements.iter().filter(same);
            let first = like.next().filter(|_| !was.label.is_empty())?;
            like.next().is_none().then_some(first.id)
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
            Action::TypeText { text, id: Some(id) } => {
                let id = Some(moved(*id).filter(|_| place)?);
                let text = text.clone();
                Some(Action::TypeText { text, id })
            }
            Action::Hover { id } => moved(*id).filter(|_| place).map(|id| Action::Hover { id }),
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
            Action::ClickAt { .. } | Action::HoverAt { .. } | Action::Drag { .. } => {
                place.then(|| action.clone())
            }
            _ => Some(action.clone()),
        }
    }

    /// Teks itu lagi kelihatan di layar.
    pub fn shows(&self, text: &str) -> bool {
        let want = text.trim().to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&want);
        !want.is_empty()
            && (has(&self.window) || self.elements.iter().any(|e| has(&e.label) || has(&e.value)))
    }

    /// Yang muncul dan hilang sejak `before`.
    pub fn since(&self, before: &Observation) -> Vec<String> {
        const MOST: usize = 14;
        let names = |o: &Observation| {
            let l = o.elements.iter().map(|e| e.label.clone());
            l.filter(|l| !l.is_empty()).collect::<HashSet<_>>()
        };
        let fresh = |a: &Observation, b: &HashSet<String>| {
            let mut seen = HashSet::new();
            let l = a.elements.iter().map(|e| e.label.as_str());
            l.filter(|l| !l.is_empty() && !b.contains(*l) && seen.insert(*l))
                .take(MOST)
                .map(|l| format!("{l:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if (&self.bundle_id, &self.window) != (&before.bundle_id, &before.window) {
            return vec![format!(
                "now in {:?}, before in {:?}",
                self.window, before.window
            )];
        }
        let (new, old) = (fresh(self, &names(before)), fresh(before, &names(self)));
        let mut out = vec![];
        if !new.is_empty() {
            out.push(format!("appeared: {new}"));
        }
        if !old.is_empty() {
            out.push(format!("gone: {old}"));
        }
        if out.is_empty() {
            out.push("nothing visible changed".into());
        }
        out
    }

    /// Yang kelihatan di layar, buat ngecek apakah sebuah aksi ada efeknya.
    pub fn looks_like(&self, other: &Observation) -> bool {
        self.bundle_id == other.bundle_id
            && (&self.window, &self.url) == (&other.window, &other.url)
            && (&self.focus, &self.elements) == (&other.focus, &other.elements)
            && self.focus.as_ref().map(|f| &f.value) == other.focus.as_ref().map(|f| &f.value)
    }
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
            Action::Drag { .. } => "drag",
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
            Action::Look {} | Action::Read {} | Action::Ask { .. } | Action::Done { .. } => "think",
        }
    }

    /// Dibuat dari data layar, bukan dari klaim model, karena dipakai di konfirmasi.
    pub fn describe(&self, obs: &Observation) -> String {
        match self {
            Action::Click { id, how } => {
                let verb = match how {
                    Press::Left => "Klik",
                    Press::Double | Press::Triple => "Klik dua kali",
                    Press::Right => "Klik kanan",
                };
                match obs.element(*id) {
                    Some(e) if !e.label.is_empty() => {
                        format!("{verb} “{}” di {}", e.label, obs.app)
                    }
                    _ => format!("{verb} tombol tanpa nama di {}", obs.app),
                }
            }
            Action::ClickAt { .. } => format!("Klik satu titik di {}", obs.app),
            Action::ClickText { label, .. } => format!("Klik “{label}” di {}", obs.app),
            Action::Hover { id } => match obs.element(*id) {
                Some(e) if !e.label.is_empty() => format!("Arahin kursor ke “{}”", e.label),
                _ => format!("Arahin kursor di {}", obs.app),
            },
            Action::HoverAt { .. } => format!("Arahin kursor di {}", obs.app),
            Action::Drag { .. } => format!("Geser sesuatu di {}", obs.app),
            Action::TypeText { text, .. } => format!("Ketik “{text}” di {}", obs.app),
            Action::ScrollTo { text } => format!("Cari “{text}” di {}", obs.app),
            Action::Menu { path } => format!("Pilih menu {path} di {}", obs.app),
            Action::SetValue { id, value } => match obs.element(*id) {
                Some(e) if !e.label.is_empty() => format!("Ubah “{}” jadi {value}", e.label),
                _ => format!("Ubah nilainya jadi {value}"),
            },
            Action::WaitFor { text, gone: false } => format!("Nunggu “{text}” muncul"),
            Action::WaitFor { text, .. } => format!("Nunggu “{text}” hilang"),
            Action::Read {} => format!("Baca isi {}", obs.app),
            Action::PressKey { keys, times } => match times {
                Some(n) if *n > 1 => format!("Tekan {keys} {n} kali di {}", obs.app),
                _ => format!("Tekan {keys} di {}", obs.app),
            },
            Action::Scroll { lines, across, .. } => match (*lines, *across) {
                (0, x) if x < 0 => "Scroll ke kiri".into(),
                (0, x) if x > 0 => "Scroll ke kanan".into(),
                (y, _) if y < 0 => "Scroll ke atas".into(),
                _ => "Scroll ke bawah".into(),
            },
            Action::Volume { to } => match to.as_str() {
                "up" => "Gedein volume".into(),
                "down" => "Kecilin volume".into(),
                "mute" => "Matiin suara".into(),
                "unmute" => "Nyalain suara".into(),
                n => format!("Volume jadi {n}"),
            },
            Action::OpenApp { name } => format!("Buka {name}"),
            Action::OpenUrl { url } => format!("Buka {url}"),
            Action::Wait { .. } => "Nunggu sebentar".into(),
            Action::Look {} => "Lihat layar".into(),
            Action::Ask { question } => question.clone(),
            Action::Done { summary, .. } => summary.clone(),
        }
    }
}
