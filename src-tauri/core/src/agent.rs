use crate::apps::similar;
use crate::instant::instant;
use crate::lang::t;
use crate::picture::{Area, Picture};
use crate::policy::{
    explain, is_chatter, is_stop, is_text_input, normalize_keys, words, Policy, Verdict,
};
use crate::recipe::{Book, Cook};
use crate::settings::Mode;
use crate::tr;
use crate::types::{Action, Around, Cancel, Named, Observation, Press};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub struct Prompt<'a> {
    pub goal: &'a str,
    /// Omongan user di tengah tugas, yang lama di depan.
    pub added: &'a [String],
    /// Tugas sebelumnya di obrolan yang sama.
    pub earlier: &'a [String],
    pub history: &'a [String],
    pub desk: &'a Desk,
    /// Pelajaran dari tugas-tugas sebelumnya yang berlaku di sini.
    pub learned: &'a [String],
    /// Yang diketahui soal user dari omongannya sendiri.
    pub about: &'a [String],
    pub obs: &'a Observation,
    pub sensitive: bool,
    /// Layak dipikir lebih lama: tugasnya berat, atau yang barusan nggak jalan.
    pub hard: bool,
}

/// Meja kerja: rencana dan fakta yang dibawa terus selama tugasnya jalan.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Desk {
    pub plan: Vec<String>,
    pub done: usize,
    pub facts: Vec<String>,
}

/// Langkah berturut-turut di keadaan yang sudah pernah dilihat, sebelum modelnya diingatkan. Dua
/// kali lipatnya: mulai lagi dengan kepala dingin.
const CIRCLE: usize = 12;
/// Berapa kali mulai lagi tanpa ada satu pun yang baru di layar, sebelum tanya user, dan sebelum
/// benar-benar menyerah. Ini satu-satunya alasan Joki berhenti sendiri.
const TRIES: u32 = 3;
const LAST_TRY: u32 = 6;

/// Batas catatannya, dalam huruf. Cukup buat puluhan baris tabel.
const FACTS_MOST: usize = 14_000;

impl Desk {
    fn plan(&mut self, items: &[String], done: usize) {
        if !items.is_empty() {
            self.plan = items.to_vec();
        }
        self.done = done.min(self.plan.len());
    }

    /// `Err` kalau mejanya penuh.
    fn remember(&mut self, key: &str, fact: &str) -> Result<(), String> {
        let (key, fact) = (key.trim(), fact.trim());
        let line = match key.is_empty() {
            true => fact.to_string(),
            false => format!("{key}: {fact}"),
        };
        if fact.is_empty() || self.facts.contains(&line) {
            return Ok(());
        }
        if !key.is_empty() {
            let head = format!("{key}: ");
            self.facts.retain(|f| !f.starts_with(&head));
        }
        let used: usize = self.facts.iter().map(String::len).sum();
        if used + line.len() > FACTS_MOST {
            return Err(format!(
                "not saved, your notes are full ({used} characters). Reuse a `key` to replace an \
                 old note, or keep facts shorter"
            ));
        }
        self.facts.push(line);
        Ok(())
    }

    /// Yang belum beres dari rencananya.
    fn open(&self) -> &[String] {
        &self.plan[self.done.min(self.plan.len())..]
    }
}

/// Laporan yang isinya "nggak bisa".
pub fn gives_up(summary: &str) -> bool {
    const LOST: &[&str] = &[
        "nggak bisa",
        "enggak bisa",
        "gak bisa",
        "ga bisa",
        "tidak bisa",
        "tidak dapat",
        "belum bisa",
        "belum jadi",
        "belum berhasil",
        "tidak berhasil",
        "nggak berhasil",
        "gak berhasil",
        "gagal",
        "ditolak",
        "diblokir",
        "mentok",
        "nyerah",
        "can't",
        "cannot",
        "could not",
        "couldn't",
        "unable",
        "not able",
        "failed",
        "not possible",
        "impossible",
        "blocked",
        "gave up",
    ];
    let s = summary.to_lowercase().replace('’', "'");
    LOST.iter().any(|w| s.contains(w))
}

/// Setelan gerakannya, buat dibandingkan waktu nyoba yang lain dan buat dijadikan pelajaran.
fn numbers(a: &Action) -> String {
    let spot = |p: [f64; 2]| format!("{:.0},{:.0}", p[0], p[1]);
    let each: Vec<String> = match a {
        Action::ClickAt { x, y, .. } | Action::HoverAt { x, y } => {
            vec![format!("at {}", spot([*x, *y]))]
        }
        Action::Drag { x1, y1, x2, y2 } => {
            vec![format!("from {} to {}", spot([*x1, *y1]), spot([*x2, *y2]))]
        }
        Action::Draw { drawing } => {
            let mut v = vec![format!("on the canvas {:.0?}", drawing.canvas)];
            if let Some(s) = drawing.size {
                v.push(format!("size {:.0} x {:.0}", s[0], s[1]));
            }
            v
        }
        Action::Gesture { hands, .. } => hands
            .iter()
            .take(4)
            .map(|h| {
                let path: Vec<String> = h.path.iter().take(4).map(|p| spot(*p)).collect();
                let mut s = [h.keys.clone(), path.join(" to ")].concat();
                if h.ms > 0 {
                    s += &format!(" held {} ms", h.ms);
                }
                if h.times > 1 {
                    s += &format!(", {} times, every {} ms", h.times, h.every);
                }
                s
            })
            .collect(),
        Action::Reflex { rule } => {
            let what = match rule.act {
                crate::reflex::Do::Dodge => &rule.me,
                _ => &rule.find,
            };
            let mut v = vec![format!("{:?} {what}", rule.act).to_lowercase()];
            if !rule.keys.is_empty() {
                v.push(format!("key {}", rule.keys));
            }
            if rule.aim != [0.0; 2] {
                v.push(format!("aim offset {}", spot(rule.aim)));
            }
            if rule.lead != 0.0 {
                v.push(format!("lead {:.0} ms", rule.lead));
            }
            if let Some(z) = rule.zone {
                v.push(format!("zone {:.0?}", z));
            }
            if rule.near > 0.0 {
                v.push(format!("near {:.0} of {}", rule.near, rule.me));
            }
            if rule.down > 20 {
                v.push(format!("held {} ms", rule.down));
            }
            if !rule.also.is_empty() {
                v.push(format!("and {} more rules", rule.also.len()));
            }
            v
        }
        _ => return String::new(),
    };
    format!(" ({})", each.join("; "))
}

fn size(a: &Area) -> i64 {
    i64::from(a[2]) * i64::from(a[3])
}

/// Luas bagian yang ketemu di dua-duanya.
fn both(a: &Area, b: &Area) -> i64 {
    let side = |i: usize| (a[i] + a[i + 2]).min(b[i] + b[i + 2]) - a[i].max(b[i]);
    i64::from(side(0).max(0)) * i64::from(side(1).max(0))
}

/// User minta menang, dan laporannya bilang kalah.
fn lost(goal: &str, summary: &str) -> bool {
    let (goal, said) = (words(goal), words(summary));
    let has = |all: &[String], any: &[&str]| all.iter().any(|w| any.contains(&w.as_str()));
    let wants = [
        "menang",
        "menangin",
        "menangkan",
        "kalahin",
        "juara",
        "win",
        "beat",
        "winning",
    ];
    let fell = [
        "kalah", "lost", "lose", "loses", "losing", "defeat", "defeated",
    ];
    has(&goal, &wants) && has(&said, &fell) && !has(&said, &["menang", "won", "win"])
}

/// Perintah yang kelihatannya panjang, dari kata-katanya saja.
pub fn is_heavy(goal: &str) -> bool {
    const MANY: &[&str] = &[
        "semua",
        "setiap",
        "tiap",
        "masing",
        "bandingin",
        "bandingkan",
        "rangkum",
        "rekap",
        "kumpulin",
        "tabel",
        "spreadsheet",
        "sheet",
        "excel",
        "satu-satu",
        "edit",
        "desain",
        "bikin",
        "buatkan",
        "all",
        "every",
        "each",
        "compare",
        "table",
        "collect",
        "summarize",
        "build",
        "design",
        "create",
        "rapiin",
        "susun",
    ];
    let w = words(goal);
    let many = w.iter().filter(|w| MANY.contains(&w.as_str())).count();
    // "20 chat terakhir" jauh lebih berat dari "3 tab".
    let plenty = w
        .iter()
        .any(|w| w.parse::<u32>().is_ok_and(|n| (5..1000).contains(&n)));
    w.len() >= 22 || many >= 2 || (many == 1 || plenty) && w.len() >= 8
}

/// Hasil satu aksi yang terukur.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effect {
    /// Penjelasannya buat model, misalnya sejauh apa layarnya bergeser. Boleh kosong.
    pub note: String,
    /// Sudah dicek dan memang berhasil.
    pub sure: bool,
    /// Keluaran yang panjang, ditunjukin utuh di balasan berikutnya.
    pub output: String,
    /// Gambar yang ikut ditunjukin di balasan berikutnya, JPEG base64.
    pub picture: Option<String>,
    /// Isi gambarnya, kalau bukan dari file.
    pub about: String,
}

impl Effect {
    pub fn sure(note: impl Into<String>) -> Self {
        Self {
            note: note.into(),
            sure: true,
            output: String::new(),
            picture: None,
            about: String::new(),
        }
    }
    pub fn unsure(note: impl Into<String>) -> Self {
        Self {
            note: note.into(),
            sure: false,
            output: String::new(),
            picture: None,
            about: String::new(),
        }
    }
}

pub trait Desktop {
    fn observe(&self, screenshot: bool) -> Result<Observation, String>;
    /// Cuma app, jendela, alamat, dan kolom yang aktif. Jauh lebih cepat dari `observe`.
    fn glance(&self) -> Result<Observation, String> {
        self.observe(false)
    }
    /// Balik setelah layarnya tenang, siap dibaca lagi.
    fn perform(&self, action: &Action, cancel: &Cancel) -> Result<Effect, String>;
    /// Tekanan barusan nggak ada efeknya, jadi coba klik pakai mouse beneran.
    /// `false` kalau yang barusan memang sudah pakai mouse.
    fn insist(&self, _action: &Action, _cancel: &Cancel) -> Result<bool, String> {
        Ok(false)
    }
    /// Semua teks di halaman, termasuk yang belum kelihatan.
    fn read_page(&self, _window: Option<usize>) -> Result<String, String> {
        Ok(String::new())
    }
    /// Jendela lain yang juga kelihatan user, di semua layar.
    fn around(&self) -> Around {
        Around::default()
    }
    /// Pekerjaan di belakang: yang barusan selesai dengan hasilnya, dan yang masih jalan.
    fn jobs(&self) -> (Vec<(String, String)>, Vec<String>) {
        (vec![], vec![])
    }
    /// Hal penting yang terjadi sendiri sejak terakhir ditanya, misalnya app-nya mati mendadak.
    fn news(&self) -> Vec<String> {
        vec![]
    }
    /// Gambar satu jendela lain.
    fn shot_of(&self, _window: usize) -> Result<String, String> {
        Err("no such window".into())
    }
    /// Gulir ke teks itu kalau memang ada di jendela ini tapi belum kelihatan. Cepat, dan `false`
    /// kalau nggak ada.
    fn reveal(&self, _text: &str, _cancel: &Cancel) -> bool {
        false
    }
    /// Sidik keadaan jendela yang aktif. Murah dibaca, dan berubah begitu layarnya bereaksi.
    fn pulse(&self) -> u64 {
        0
    }
    /// Sidik gambar jendela yang aktif, atau nol kalau nggak bisa dipotret.
    fn face(&self) -> u64 {
        0
    }
    /// Gambar kecil jendela yang aktif, buat tahu bagian mana yang berubah.
    fn scene(&self) -> Option<Picture> {
        None
    }
    /// Tandai targetnya di layar, dipanggil sebelum minta izin dan sebelum menyentuh.
    fn show_target(&self, _action: &Action) {}
    /// Nama elemen di titik itu, dalam koordinat 0..1000 jendela aktif.
    fn label_at(&self, _x: f64, _y: f64) -> Option<String> {
        None
    }
}

/// Yang bisa salah di tengah balasan model.
#[derive(Clone, Debug, PartialEq)]
pub enum Slip {
    /// Formatnya salah. Boleh ditanya lagi.
    Bad(String),
    /// Dijawab pakai kalimat, tanpa memanggil tool apa pun.
    Prose(String),
    /// Jaringan, API key, atau modelnya menolak. Percuma diulang.
    Fatal(String),
}

/// Aksi yang datang satu-satu, selama modelnya masih mikirin sisanya.
pub type Plan<'a> = Box<dyn Iterator<Item = Result<Action, Slip>> + Send + 'a>;

pub trait Model {
    /// Langsung balik. Nunggunya terjadi waktu aksinya diambil.
    fn next<'a>(&'a self, prompt: &Prompt, cancel: &'a Cancel) -> Plan<'a>;
    /// Bisa lihat gambar. Kalau nggak, screenshot nggak perlu diambil.
    fn sees(&self) -> bool {
        true
    }
}

/// Balasan yang sudah diminta duluan, waktu user belum selesai ngomong.
pub struct HeadStart<'a> {
    /// Layar yang dilihat model waktu itu.
    pub obs: Observation,
    pub plan: Plan<'a>,
}

pub trait Ui {
    /// `kind` dari `Action::kind`, atau `blocked`.
    fn step(&self, kind: &str, text: &str);
    fn confirm(&self, what: &str, why: &str, cancel: &Cancel) -> Answer;
    /// `options` kosong kalau jawabannya bebas.
    fn ask(&self, question: &str, options: &[String], cancel: &Cancel) -> Option<String>;
    /// Mode terbaru, soalnya user boleh menggantinya di tengah tugas.
    fn mode(&self) -> Option<Mode> {
        None
    }
    /// Rencananya berubah, atau ada yang selesai.
    fn progress(&self, _desk: &Desk) {}
    /// Kode yang mau dijalankan, persis apa adanya: waktu minta izin, dan waktu mulai jalan.
    fn preview(&self, _code: &str) {}
    fn code(&self, _code: &str) {}
    /// Keluaran kode yang barusan selesai, atau kenapa gagalnya.
    fn ran(&self, _output: &str) {}
    /// Joki lagi nunggu model. `_where` = app yang lagi dilihat.
    fn thinking(&self, _where: &str) {}
    /// Omongan user yang masuk selama Joki kerja. Nggak boleh nunggu.
    fn heard(&self) -> Option<String> {
        None
    }
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Yes,
    No,
    /// Bukan iya atau nggak, tapi perintah lain.
    Instead(String),
}

/// Yang diingat selama satu obrolan.
#[derive(Default)]
pub struct Memory {
    pub earlier: Vec<String>,
    /// Tugas terakhir yang belum selesai, supaya "lanjutin" nggak mulai dari nol.
    pub unfinished: Option<Unfinished>,
    /// Kejadian tugas terakhir, buat dievaluasi.
    pub trace: Option<crate::lessons::Trace>,
}

/// Semua yang dibutuhkan buat melanjutkan tugas, juga setelah app-nya ditutup.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Unfinished {
    pub goal: String,
    pub desk: Desk,
    pub history: Vec<String>,
}

/// User minta tugas yang tadi diteruskan, tanpa perintah baru.
fn is_resume(goal: &str) -> bool {
    const GO: &[&str] = &[
        "lanjut",
        "lanjutin",
        "lanjutkan",
        "terusin",
        "teruskan",
        "continue",
        "resume",
    ];
    const FILL: &[&str] = &[
        "yang",
        "tadi",
        "tugas",
        "tugasnya",
        "kerjaan",
        "kerjaannya",
        "dong",
        "ya",
        "aja",
        "lagi",
        "tolong",
        "coba",
        "joki",
        "it",
        "the",
        "task",
        "please",
        "ke",
        "sekarang",
        "now",
    ];
    let w = words(goal);
    w.iter().any(|w| GO.contains(&w.as_str()))
        && w.iter()
            .all(|w| GO.contains(&w.as_str()) || FILL.contains(&w.as_str()))
}

const REMEMBER: usize = 6;

/// Semua yang dibutuhkan buat ngerjain tugas.
pub struct Crew<'a> {
    pub max_steps: usize,
    pub policy: &'a Policy,
    pub desktop: &'a dyn Desktop,
    pub model: &'a dyn Model,
    pub ui: &'a dyn Ui,
    pub cancel: &'a Cancel,
    pub book: &'a dyn Book,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done(String),
    Stopped,
    Rejected,
    Failed(String),
}

const MAX_BAD_REPLIES: u32 = 3;
/// Di bawah ini Accessibility tree dianggap terlalu miskin, jadi sertakan screenshot.
const POOR_TREE: usize = 8;
/// Berapa kali layar dibaca ulang selama nunggu elemen atau kolom muncul.
const PATIENCE: u32 = 14;
const TICK: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 120 });
/// Berapa kali dicek sampai hasil yang dijanjikan `done` dianggap nggak muncul.
const PROOF: u32 = 18;

/// Kenapa satu rangkaian aksi berhenti.
enum Next {
    /// Lanjut ke aksi berikutnya.
    Go,
    /// Layarnya nggak sesuai rencana. Tanya model lagi.
    Replan,
    /// Belum ada satu pun aksi yang bisa dipakai.
    Bad(String),
    Prose(String),
    End(Outcome),
}

struct Agent<'a> {
    crew: &'a Crew<'a>,
    /// Aturannya, lengkap dengan semua yang sudah diucapkan user.
    policy: Policy,
    history: Vec<String>,
    added: Vec<String>,
    want_shot: bool,
    /// Gambar terakhir yang dilihat model, dan kapan.
    scene: Option<(Picture, Instant)>,
    /// Ada yang dilakukan sejak gambar itu, dan lewat tombol papan ketik.
    since: bool,
    keyed: bool,
    /// Yang dilakukan itu mestinya kelihatan akibatnya.
    acted: bool,
    scrolled: bool,
    /// Di mana Joki terakhir nyentuh gambarnya.
    touch: Option<(f64, f64)>,
    /// Gambarnya persis sebelum aksi pertama, dan bagian yang suka bergerak sendiri: iklan, jam,
    /// video. Yang kedua: berapa kali ketahuan begitu.
    still: Option<Picture>,
    wild: Vec<(Area, u32)>,
    /// Bagian yang bergerak waktu tombolnya masih sampai ke sana.
    reach: Option<Area>,
    /// Berapa kali minta gambar lagi tanpa melakukan apa-apa.
    looks: u32,
    /// Jendela lain yang mau dibaca atau difoto di langkah berikutnya.
    want_other: Option<usize>,
    /// Layar terakhir yang ditunjukin ke model.
    shown: Option<Observation>,
    /// Teks yang baru diketik, buat dijelaskan waktu Enter-nya minta izin.
    typed: Option<String>,
    /// Layar yang baru saja dibaca buat ngecek hasil aksi, supaya nggak dibaca dua kali.
    fresh: Option<(Observation, Instant)>,
    /// Bacaan lengkap terakhir, dan layar tepat sebelum aksi terakhir.
    full: Option<Observation>,
    past: Option<Observation>,
    /// Klik terakhir nggak ada efeknya.
    dud: bool,
    cook: Cook,
    desk: Desk,
    /// Berapa balasan berturut-turut yang nggak menghasilkan apa-apa.
    stuck: u32,
    /// Ada langkah yang berhasil sejak balasan terakhir.
    moved: bool,
    /// Berapa kali `done` ditolak karena rencananya belum beres.
    warned: u32,
    /// Gambar dari file yang barusan ditonton, buat balasan berikutnya.
    sheet: Option<(String, String)>,
    /// Soal user, dan yang bakal diingat dari tugas ini: yang dibuat dan tanya jawabnya.
    about: Vec<String>,
    made: Vec<String>,
    talk: Vec<String>,
    /// Tempat yang dikerjakan dan berapa lama di sana, dan pelajaran yang sempat ditunjukin.
    places: Vec<(String, u32)>,
    lessons: Vec<u64>,
    /// Pakai refleks atau gerakan barengan, jadi bisa dilatih.
    practice: bool,
    /// Berapa kali disuruh nunggu pekerjaan di belakang.
    waited: u32,
    /// Berapa kali dicegah nyerah, dan berapa kali disuruh main lagi.
    pushed: u32,
    lost: u32,
    /// Hasilnya sudah dibandingkan dengan patokannya.
    reviewed: bool,
    /// Yang masih salah menurut ukuran di file yang terakhir ditonton, dan sudah berapa kali
    /// diingatkan.
    flaws: String,
    nagged: u32,
    /// Pekerjaan yang masih jalan di belakang.
    busy: Vec<String>,

    /// Teks halaman yang sudah dibaca tapi belum ditunjukin ke model.
    pages: Vec<String>,
    /// Yang baru saja ditunjukin, buat dikembalikan kalau rencananya keburu dibuang user.
    showed: Vec<String>,
    /// Sidik halaman yang pernah dibaca. Baca ulang halaman yang sama bukan kemajuan.
    known_pages: Vec<u64>,
    /// Aksi terakhirnya sudah dibaca balik dan pas.
    checked: bool,
    /// Isi dokumen atau tabel yang terakhir dibaca.
    shown_text: String,
    /// Sidik semua yang pernah ditulis dan dibaca.
    news: std::collections::HashSet<u64>,
    /// Kemajuan rencana dan catatan waktu terakhir dihitung.
    marks: (usize, usize),
    /// Sidik semua keadaan yang pernah dilihat di tugas ini.
    scenes: std::collections::HashSet<u64>,
    /// Langkah sejak terakhir ada yang baru.
    idle: usize,
    /// Langkah sejak balasan terakhir, dan apakah ada hasil yang sudah pasti.
    walked: usize,
    /// Semua langkah di tugas ini.
    all_steps: usize,
    solid: bool,
    told: bool,
    /// Sudah berapa kali mulai lagi dari kepala dingin.
    restarts: u32,
    /// Sisa balasan yang perlu dipikir lebih lama.
    think: u32,
    /// Aksi yang sama di layar yang sama persis, sudah berapa kali.
    tried: HashMap<(u64, String), (u32, u64)>,
    /// User nyela, jadi balasan ini nggak dihitung mentok.
    interrupted: bool,
    /// Berapa kali user bilang jangan berturut-turut.
    refused: u32,
    /// Bagian rencana yang barusan selesai atau baru mulai. Layak dipikir lebih lama.
    turning: bool,
}

/// Setelah segini balasan tanpa hasil, modelnya disuruh ganti cara. Dua kali lipatnya, berhenti.
const STUCK: u32 = 4;
/// Riwayat yang ditunjukin ke model. Yang lebih lama cukup dari rencana dan catatannya.
const RECENT: usize = 45;

/// Bacaan layar yang lebih tua dari ini dibaca ulang.
const FRESH: Duration = Duration::from_millis(250);

/// Satu langkah yang sudah jalan.
struct Did {
    screen: Option<Observation>,
    sure: bool,
}

const MAX_REPEATS: u32 = 2;

pub fn run(goal: &str, crew: &Crew, memory: &mut Memory, head: Option<HeadStart>) -> Outcome {
    let earlier = std::mem::take(&mut memory.earlier);
    let old = memory.unfinished.take();
    let resumed = old.clone().filter(|_| is_resume(goal));
    let whole = resumed.as_ref().map(|u| u.goal.clone());
    let goal = whole.as_deref().unwrap_or(goal);
    // Tebakan waktu user ngomong "lanjut" belum tahu tugasnya apa.
    let head = head.filter(|_| resumed.is_none());
    let mut agent = Agent {
        crew,
        policy: Policy {
            said: goal.into(),
            ..crew.policy.clone()
        },
        history: vec![],
        added: vec![],
        want_shot: false,
        scene: None,
        since: false,
        keyed: false,
        acted: false,
        scrolled: false,
        touch: None,
        still: None,
        wild: vec![],
        reach: None,
        looks: 0,
        want_other: None,
        shown: None,
        typed: None,
        fresh: None,
        full: None,
        past: None,
        dud: false,
        cook: Cook::new(goal),
        desk: Desk::default(),
        stuck: 0,
        moved: false,
        warned: 0,
        sheet: None,
        about: crew.book.about(goal),
        made: vec![],
        talk: vec![],
        places: vec![],
        lessons: vec![],
        practice: false,
        waited: 0,

        pushed: 0,
        lost: 0,
        reviewed: false,
        flaws: String::new(),
        nagged: 0,

        busy: vec![],

        pages: vec![],
        showed: vec![],
        known_pages: vec![],
        tried: HashMap::new(),
        interrupted: false,
        refused: 0,
        turning: false,
        checked: false,
        shown_text: String::new(),
        news: std::collections::HashSet::new(),
        marks: (0, 0),
        scenes: std::collections::HashSet::new(),
        idle: 0,
        walked: 0,
        all_steps: 0,
        solid: false,
        told: false,
        restarts: 0,
        think: 0,
    };
    if let Some(u) = resumed {
        agent.desk = u.desk;
        agent.history = u.history;
        agent.note("(the task was interrupted here. Look at the screen now: some things may have changed.)");
        agent.cook.spoil();
        crew.ui.progress(&agent.desk);
    }
    let outcome = agent.run(goal, &earlier, head);
    let worth = agent.history.len() > 2 || agent.desk != Desk::default();
    memory.unfinished = match &outcome {
        Outcome::Done(_) => None,
        _ if !worth => old,
        _ => {
            let keep = agent.history.len().saturating_sub(RECENT);
            Some(Unfinished {
                goal: goal.into(),
                desk: agent.desk.clone(),
                history: agent.history[keep..].to_vec(),
            })
        }
    };
    if let Outcome::Done(reply) = &outcome {
        let cook = std::mem::take(&mut agent.cook);
        cook.finish(reply)
            .into_iter()
            .for_each(|r| crew.book.save(r));
    }
    let tail = agent.history.len().saturating_sub(6);
    let how = match &outcome {
        Outcome::Done(s) => format!("done: {s}"),
        // Langkah terakhirnya disimpan supaya bisa dilanjutin.
        Outcome::Stopped => format!(
            "stopped halfway by the user after: {}",
            agent.history[tail..].join("; ")
        ),
        Outcome::Rejected => "the user refused to approve a step".into(),
        Outcome::Failed(e) => format!("failed: {e}"),
    };
    agent.places.sort_by_key(|p| std::cmp::Reverse(p.1));
    memory.trace = Some(crate::lessons::Trace {
        goal: goal.into(),
        places: agent.places.into_iter().map(|p| p.0).take(6).collect(),
        history: agent.history,
        added: agent.added,
        outcome: how.clone(),
        shown: agent.lessons,
        facts: agent.desk.facts.clone(),
        made: agent.made,
        talk: agent.talk,
        practice: agent.practice,
    });
    memory.earlier = earlier;
    memory.earlier.push(format!("{goal:?} -> {how}"));
    let extra = memory.earlier.len().saturating_sub(REMEMBER);
    memory.earlier.drain(..extra);
    outcome
}

impl Agent<'_> {
    fn run(&mut self, goal: &str, earlier: &[String], mut head: Option<HeadStart>) -> Outcome {
        let cancel = self.crew.cancel;
        // Nol berarti tanpa batas.
        let mut left = match self.crew.max_steps {
            0 => usize::MAX,
            n => n,
        };
        if let Some(i) = instant(goal) {
            let plan = Box::new(i.actions.into_iter().map(Ok));
            match self.play(plan, None, &mut left) {
                Ok(Next::Go) => return Outcome::Done(i.reply),
                Ok(Next::End(o)) => return o,
                Ok(Next::Replan | Next::Bad(_) | Next::Prose(_)) => {}
                Err(e) => return Outcome::Failed(e),
            }
        }
        if let Some(o) = self.repeat(goal, &mut left) {
            return o;
        }
        let mut bad_replies = 0;
        let mut prose = 0;
        let heavy = is_heavy(goal);
        while left > 0 {
            self.overheard();
            if cancel.is_cancelled() {
                return Outcome::Stopped;
            }
            let (obs, plan) = match head.take() {
                Some(h) => (h.obs, h.plan),
                None => {
                    let shot = std::mem::take(&mut self.want_shot);
                    let c = self.crew;
                    // Yang barusan dibaca buat ngecek hasil aksi masih berlaku.
                    let known = self.known().filter(|o| {
                        let enough = o.elements.len() >= POOR_TREE && o.drawn.is_none();
                        !shot && enough && !c.policy.sensitive(o)
                    });
                    let seen = match known {
                        Some(o) => Ok((o, false)),
                        None => look_patiently(c, shot),
                    };
                    let (mut obs, sensitive) = match seen {
                        Ok(o) => o,
                        Err(e) => return Outcome::Failed(e),
                    };
                    let other = self.want_other.take();
                    self.gather();

                    self.showed = std::mem::take(&mut self.pages);
                    if !self.showed.is_empty() && !sensitive {
                        obs.reading = Some(self.showed.join("\n\n"));
                    }
                    let sheet = self.sheet.take();
                    obs.sheet = sheet.filter(|_| c.model.sees() && !sensitive);
                    if let (Some(w), true) = (other, c.model.sees()) {
                        obs.screenshot = c.desktop.shot_of(w).ok();
                        obs.shot_of = obs.screenshot.is_some().then_some(w);
                    }
                    if obs.screenshot.is_some() && obs.shot_of.is_none() && !sensitive {
                        obs.compared = self.compare();
                    }
                    if obs.around == Around::default() && !sensitive {
                        obs.around = surroundings(c.desktop, c.policy);
                    }
                    if let Some(old) = self.shown.as_ref().filter(|_| !sensitive) {
                        obs.changes = obs.since(old);
                    }
                    if !sensitive {
                        self.compass(&obs);
                    }
                    // Riwayat yang sangat panjang bikin model lupa tujuannya, dan makin lambat.
                    let cut = self.history.len().saturating_sub(RECENT);
                    let mut recent = self.history[cut..].to_vec();
                    if !self.busy.is_empty() {
                        recent.push(format!("(still running: {})", self.busy.join(", ")));
                    }
                    if cut > 0 {
                        recent.insert(0, format!("({cut} earlier steps, see your plan and notes)"));
                    }
                    let learned = match sensitive {
                        true => vec![],
                        false => self.recall(goal, &obs),
                    };
                    // Komposisinya harus dipikirin di tiap babak, bukan cuma di awal.
                    let art = crate::skills::craft(goal, &obs) == Some(crate::skills::PAINT);
                    let prompt = Prompt {
                        goal,
                        learned: &learned,
                        about: &self.about,
                        added: &self.added,
                        earlier,
                        history: &recent,
                        desk: &self.desk,
                        obs: &obs,
                        sensitive,
                        hard: art
                            || self.stuck > 0
                            || self.think > 0
                            || heavy && obs.reading.is_some()
                            || heavy && self.desk.plan.is_empty()
                            || self.turning && !self.desk.plan.is_empty(),
                    };
                    let plan = self.crew.model.next(&prompt, cancel);
                    (obs, plan)
                }
            };
            self.shown = Some(obs.clone());
            self.full = Some(obs.clone());
            self.crew.ui.thinking(&obs.app);
            self.moved = false;
            self.interrupted = false;
            self.turning = false;
            let had = left;
            let end = self.play(plan, Some(&obs), &mut left);
            // Balasan yang isinya cuma catatan juga bayar, jadi tetap dihitung.
            if left == had {
                left = left.saturating_sub(1);
            }
            if self.interrupted {
                // Halaman yang baru dibaca belum sempat dipakai.
                self.pages.splice(0..0, std::mem::take(&mut self.showed));
            }
            // Yang dihitung hasilnya, bukan banyaknya langkah. Tugas panjang boleh jalan terus
            // selama masih maju.
            self.stuck = match (self.moved, self.interrupted) {
                (true, _) => 0,
                (_, true) => self.stuck,
                _ => self.stuck + 1,
            };
            if self.stuck == STUCK {
                self.want_shot = true;
                self.note(
                    "nothing has worked for a while. Stop repeating yourself: study the attached \
                     picture, then try a completely different way. If a part of the app stays \
                     blank or ignores everything, it loaded broken: save, quit the app, open it \
                     again, and start that part fresh.",
                );
            }
            self.think = self.think.saturating_sub(1);
            let going = !matches!(end, Ok(Next::End(_)));
            if going && self.idle >= CIRCLE && !self.told {
                self.told = true;
                self.note(&format!(
                    "You are going in circles: the last {} steps only led back to screens you \
                     already saw. The task is still {goal:?}. Decide what single result is missing \
                     and get it in a different way.",
                    self.idle
                ));
            }
            if going && (self.idle >= CIRCLE * 2 || self.stuck >= STUCK * 2) {
                self.restarts += 1;
                if self.restarts >= LAST_TRY {
                    return Outcome::Failed(
                        t(
                            "Aku udah coba banyak cara, tapi layarnya nggak berubah sama sekali.",
                            "I tried many ways, but nothing on the screen changes.",
                        )
                        .into(),
                    );
                }
                self.fresh_start();
                if self.restarts == TRIES {
                    let q = t(
                        "Aku mentok di sini. Enaknya gimana?",
                        "I'm stuck here. What should I try?",
                    );
                    let answer = self.crew.ui.ask(q, &[], cancel);
                    if cancel.is_cancelled() {
                        return Outcome::Stopped;
                    }
                    // Nggak dijawab bukan alasan buat berhenti.
                    if let Some(a) = answer {
                        self.restarts = 0;
                        self.note(&format!("you said you are stuck, the user answered {a:?}"));
                        self.add(a);
                    }
                }
            }
            match end {
                Ok(Next::End(o)) => return o,
                Ok(Next::Bad(e)) => {
                    bad_replies += 1;
                    if bad_replies == MAX_BAD_REPLIES {
                        self.fresh_start();
                    }
                    if bad_replies >= MAX_BAD_REPLIES * 2 {
                        return Outcome::Failed(tr!(
                            "Balasan model nggak valid: {e}",
                            "The model sent an invalid reply: {e}"
                        ));
                    }
                    self.note(&format!("invalid reply: {e}"));
                }
                Ok(Next::Prose(said)) => {
                    // Sekali diingatkan. Kalau tetap kalimat, berarti memang itu jawabannya.
                    prose += 1;
                    if prose > 1 {
                        return Outcome::Done(said);
                    }
                    self.note(&format!(
                        "you replied with plain text, so nothing was done. Call a tool now. If \
                         that text is the final answer, call `done` with it: {said:?}"
                    ));
                }
                Ok(_) => (bad_replies, prose) = (0, 0),
                Err(e) => return Outcome::Failed(e),
            }
        }
        Outcome::Failed(tr!(
            "Udah {} langkah tapi belum selesai, jadi aku berhenti.",
            "I stopped after {} steps without finishing.",
            self.crew.max_steps
        ))
    }

    /// Tugas ini pernah berhasil, jadi diulang tanpa nanya model. Tiap langkahnya tetap dicek, dan
    /// begitu ada yang meleset modelnya yang lanjut dari situ.
    fn repeat(&mut self, goal: &str, left: &mut usize) -> Option<Outcome> {
        let r = self.crew.book.find(goal)?;
        let here = match r.app.is_empty() {
            true => Observation::default(),
            false => self.crew.desktop.glance().ok()?,
        };
        if !r.fits(&here) {
            return None;
        }
        self.cook = Cook::new(goal);
        let end = self.play(Box::new(r.steps.iter().cloned().map(Ok)), None, left);
        let reply = r.reply.as_str();
        let clean = std::mem::replace(&mut self.cook, Cook::new(goal)).finish(reply);
        match end {
            Ok(Next::Go) if clean.is_some() => return Some(Outcome::Done(r.reply)),
            Ok(Next::End(o)) => return Some(o),
            _ => {}
        }
        // Yang sudah jalan nggak bisa dianggap langkah dari nol, jadi hasilnya nggak disimpan.
        self.cook.spoil();
        self.crew.book.failed(goal);
        self.note(
            "the steps above came from the last time this worked, but the screen is different \
             now. Keep what already worked and finish the rest yourself.",
        );
        None
    }

    /// Catat omongan user selama kerja. `true` kalau ada yang baru.
    fn overheard(&mut self) -> bool {
        let mut new = false;
        while let Some(t) = self.crew.ui.heard() {
            if is_stop(&t) {
                self.crew.cancel.cancel();
            } else if is_chatter(&t) {
                // "Sip" dan "oke" bukan perintah baru, jadi rencananya jalan terus.
                continue;
            } else {
                self.note(&format!("the user said while you were working: {t:?}"));
                self.cook.spoil();
                self.add(t);
            }
            new = true;
        }
        new
    }

    /// Jalankan aksi begitu datang. `seen` = layar yang dilihat model waktu merencanakannya.
    fn play(
        &mut self,
        plan: Plan,
        seen: Option<&Observation>,
        left: &mut usize,
    ) -> Result<Next, String> {
        let mut before = seen.cloned();
        // Semua aksi sejauh ini sudah dicek hasilnya waktu dijalankan.
        let mut proven = true;
        let mut played = 0;
        // Yang beneran nyentuh layar. Catatan dan rencana nggak bikin layarnya boleh berubah.
        let mut acted = 0;
        let mut opened = false;
        self.dud = false;
        self.past = None;
        for item in plan {
            // User keburu ngomong hal lain, jadi rencana ini sudah basi.
            let stale = self.overheard();
            if self.crew.cancel.is_cancelled() {
                return Ok(Next::End(Outcome::Stopped));
            }
            if stale || *left == 0 {
                self.interrupted = stale;
                return Ok(Next::Replan);
            }
            let action = match item {
                Ok(a) => a,
                Err(Slip::Fatal(e)) if played == 0 => return Err(e),
                Err(Slip::Bad(e)) if played == 0 => return Ok(Next::Bad(e)),
                Err(Slip::Prose(said)) if played == 0 => return Ok(Next::Prose(said)),
                // Yang sebelumnya sudah jalan, jadi lanjut dari layar yang baru.
                Err(Slip::Bad(e)) => {
                    self.note(&format!("the next step was NOT run: {e}"));
                    return Ok(Next::Replan);
                }
                Err(_) => return Ok(Next::Replan),
            };
            match &action {
                Action::Plan { items, done, proof } => {
                    let old = self.desk.clone();
                    // Bagian yang dibilang beres dicek dulu, bukan cuma dipercaya.
                    if *done > old.done && !proof.trim().is_empty() && !self.shows_now(proof)? {
                        self.note(&format!(
                            "plan: item {done} was NOT closed, {proof:?} is not visible on screen"
                        ));
                        self.desk.plan(items, old.done);
                    } else {
                        self.desk.plan(items, *done);
                    }
                    if self.desk != old {
                        self.moved = true;
                        self.turning = true;
                        self.crew.ui.progress(&self.desk);
                    }
                    played += 1;
                    continue;
                }
                Action::Learn { lesson, place } => {
                    self.crew
                        .ui
                        .step("learn", &action.describe(&Observation::default()));
                    self.crew.book.teach(place, lesson);
                    self.note("saved as a lesson for all future tasks");
                    self.moved = true;
                    self.cook.spoil();
                    played += 1;
                    continue;
                }
                Action::Remember { fact, key } => {
                    let old = self.desk.facts.clone();
                    if let Err(e) = self.desk.remember(key, fact) {
                        self.note(&e);
                    }
                    self.moved |= self.desk.facts != old;
                    // Fakta dari layar hari ini nggak berlaku buat besok.
                    self.cook.spoil();
                    played += 1;
                    continue;
                }
                _ => *left -= 1,
            }
            match &action {
                Action::Done { summary, expect } => {
                    // Rencana yang belum beres semua berarti belum selesai.
                    let open = self.desk.open().to_vec();
                    if !open.is_empty() && self.warned < 3 {
                        self.warned += 1;
                        self.note(&format!(
                            "done: NOT accepted, your plan still has {} open items: {}. Finish \
                             them. If one really cannot be done, close it with `plan` and say why \
                             in `done`.",
                            open.len(),
                            open.join("; ")
                        ));
                        return Ok(Next::Replan);
                    }
                    let had = self.pages.len();
                    self.gather();
                    if (!self.busy.is_empty() || self.pages.len() > had) && self.waited < 40 {
                        self.waited += 1;
                        self.note(
                            "done: NOT accepted, work is still running in the background. `wait` \
                             for it, then check its result.",
                        );
                        return Ok(Next::Replan);
                    }
                    if let Some(push) = self.too_early(summary) {
                        self.note(&push);
                        self.think = self.think.max(2);
                        return Ok(Next::Replan);
                    }
                    // Hasil karya dicek dulu sama pembuatnya, persis sebelum diserahin.
                    let bar = seen.and_then(|s| crate::skills::craft(&self.policy.said, s));
                    let craft = bar.is_some();
                    if craft && !self.reviewed && self.all_steps >= 4 {
                        self.reviewed = true;
                        self.want_shot = true;
                        self.think = self.think.max(3);
                        if bar.is_some_and(|b| b == crate::skills::PLAY) {
                            // Skor yang naik gampang dikira skor sendiri.
                            self.note(
                                "done: one check first. Read the attached picture literally. Which \
                                 side is yours: the one your keys moved, the one with your key hint \
                                 next to it? Who does the screen name as the winner, and what is the \
                                 score of YOUR side? CPU, computer or a rival winning means you \
                                 lost. Correct any wrong note or lesson with `learn`. If you did \
                                 what the user asked, call `done` again right now with the true \
                                 result and press nothing: this screen is the user's proof, and a \
                                 new round wipes it. Only if the goal is not reached, play on.",
                            );
                            return Ok(Next::Replan);
                        }
                        self.note(
                            "done: one check first. Compare the finished result with every point in \
                             <craft> and with what the user asked: open or `watch_file` the exported \
                             file, or look at the screen. Fix the weakest points now. If everything \
                             already holds, call `done` again.",
                        );
                        return Ok(Next::Replan);
                    }
                    // Yang keukur masih salah nggak bisa ditutup pakai kata-kata.
                    if craft && !self.flaws.is_empty() && self.nagged < 3 {
                        self.nagged += 1;
                        self.think = self.think.max(2);
                        let list = std::mem::take(&mut self.flaws);
                        self.note(&format!(
                            "done: NOT accepted yet. Measured in the last file you watched:{list}\n\
                             Fix what is really wrong at exactly those times in the editor, export \
                             again and `watch_file` the new export. If a point is meant to be like \
                             that, leave it and call `done` again."
                        ));
                        return Ok(Next::Replan);
                    }
                    // Tugas panjang ditutup setelah hasil akhirnya dilihat, bukan di balasan yang
                    // sama dengan langkah terakhirnya.
                    let long = !self.desk.plan.is_empty() || self.history.len() > 15;
                    // Tulisan yang sudah dibaca balik nggak perlu dilihat lagi.
                    let proven = proven && (self.checked || !(long && acted > 0));
                    // Yang sudah kelihatan sebelum rencananya jalan bukan bukti.
                    let old = seen.is_some_and(|s| s.shows(expect));
                    if proven || !old && self.proof(expect)? {
                        return Ok(Next::End(Outcome::Done(summary.clone())));
                    }
                    if self.crew.cancel.is_cancelled() {
                        return Ok(Next::End(Outcome::Stopped));
                    }
                    self.note("done: NOT accepted yet, verify the result on this screen first");
                    return Ok(Next::Replan);
                }
                Action::Look { window } | Action::Read { window } => {
                    self.cook.spoil();
                    // Cuma jendela yang memang ditunjukin ke model. Yang sensitif nggak pernah ada
                    // di daftarnya.
                    let shown = self.shown.as_ref();
                    let known = |id: &usize| {
                        shown.is_some_and(|s| s.around.windows.iter().any(|w| w.id == *id))
                    };
                    if window.as_ref().is_some_and(|w| !known(w)) {
                        self.note("there is no such window, pick one from the list");
                        return Ok(Next::Replan);
                    }
                    if matches!(action, Action::Read { .. }) {
                        self.keep_page(*window, before.as_ref())?;
                        played += 1;
                        continue;
                    }
                    self.want_other = *window;
                    self.want_shot = window.is_none();
                    let had = self
                        .shown
                        .as_ref()
                        .is_some_and(|s| s.screenshot.is_some() && s.shot_of.is_none());
                    if acted == 0 && had && window.is_none() {
                        // Gambarnya sudah ada di tangan. Yang ditunggu pasti layarnya berubah, jadi
                        // ditungguin di sini, bukan lewat tanya model berkali-kali.
                        self.looks += 1;
                        self.think = self.think.max(1);
                        self.note(match self.await_scene() {
                            true if self.looks > 2 => {
                                "looked again: something in the picture moves all the time. Looking \
                                 once more will not settle it. Decide from it now."
                            }
                            true => "looked again: the picture has changed",
                            false => {
                                "looked again: the picture is still the same, and looking once more \
                                 will not change that. Decide from it now."
                            }
                        });
                    }
                    return Ok(Next::Replan);
                }
                Action::Ask { question, options } => {
                    self.cook.spoil();
                    let answer = self.crew.ui.ask(question, options, self.crew.cancel);
                    if self.crew.cancel.is_cancelled() {
                        return Ok(Next::End(Outcome::Stopped));
                    }
                    let Some(a) = answer else {
                        let why = t(
                            "Nggak ada jawaban, jadi aku berhenti.",
                            "No answer, so I stopped.",
                        );
                        return Ok(Next::End(Outcome::Failed(why.into())));
                    };
                    self.talk
                        .push(format!("Joki asked {question:?}, the user answered {a:?}"));
                    let of = match options.is_empty() {
                        true => String::new(),
                        false => format!(" with the options {options:?}"),
                    };
                    self.moved = true;
                    self.note(&format!(
                        "asked the user {question:?}{of}, they answered {a:?}"
                    ));
                    self.policy.said += &format!("\n{a}");
                    // Jawaban user nggak boleh ikut hilang waktu riwayatnya kepanjangan.
                    let _ = self.desk.remember(question, &a);
                    return Ok(Next::Replan);
                }
                _ => {}
            }
            let own = |id: usize| {
                let shown = self.shown.iter().flat_map(|s| &s.around.windows);
                shown.into_iter().any(|w| w.own && w.id == id)
            };
            if matches!(&action, Action::SwitchWindow { window } if own(*window)) {
                self.note(
                    "NOT executed: that is your own window. You can read it, but never operate it. \
                     Use the `joki` tool instead.",
                );
                return Ok(Next::Replan);
            }
            if opened && target(&action).is_some() {
                self.note(
                    "the next step was NOT executed: its element id is from the screen before you \
                     opened something. Use the ids below.",
                );
                return Ok(Next::Replan);
            }
            // Nomor yang nggak pernah ada di daftar, bukan elemen yang berubah.
            let known = self.shown.as_ref().filter(|s| !s.elements.is_empty());
            if let (Some(id), Some(s)) = (target(&action), known) {
                if s.element(id).is_none() {
                    self.note(&format!(
                        "the next step was NOT executed: there is no element {id}, the list goes \
                         from 0 to {}. Pick one from it, or use `click_text` with a name.",
                        s.elements.len() - 1
                    ));
                    return Ok(Next::Replan);
                }
            }
            let did = match self.step(&action, before.as_ref(), acted > 0)? {
                Ok(did) => did,
                Err(next) => return Ok(next),
            };
            proven &= did.sure;
            // Ke app lain cuma boleh lewat aksi yang memang membukanya. Setelah itu, app yang
            // pertama disentuh jadi patokan yang baru.
            before = match action {
                Action::OpenApp { .. } | Action::OpenUrl { .. } | Action::SwitchWindow { .. } => {
                    opened = true;
                    None
                }
                _ => before.or(did.screen),
            };
            played += 1;
            acted += 1;
        }
        if self.crew.cancel.is_cancelled() {
            return Ok(Next::End(Outcome::Stopped));
        }
        Ok(match played {
            0 => Next::Bad("no tool was called".into()),
            _ => Next::Go,
        })
    }

    /// Cek sendiri apakah hasil yang dijanjikan model sudah kelihatan di layar.
    fn proof(&self, expect: &str) -> Result<bool, String> {
        if expect.trim().is_empty() {
            return Ok(false);
        }
        self.await_text(expect, false, TICK * PROOF)
    }

    fn await_text(&self, text: &str, gone: bool, most: Duration) -> Result<bool, String> {
        let begun = Instant::now();
        loop {
            let now = self.crew.desktop.observe(false)?;
            if self.policy.sensitive(&now) || self.crew.cancel.is_cancelled() {
                return Ok(false);
            }
            if now.shows(text) != gone {
                return Ok(true);
            }
            if begun.elapsed() >= most {
                return Ok(false);
            }
            std::thread::sleep(TICK);
        }
    }

    /// Tunggu sampai gambarnya beda dari yang terakhir dilihat model, lalu sampai diam lagi.
    fn await_scene(&self) -> bool {
        let Some((seen, _)) = &self.scene else {
            return true;
        };
        let changed = |now: &Picture, old: &Picture| now.changed(old).is_none_or(|c| !c.is_empty());
        let mut last: Option<Picture> = None;
        let mut moved = false;
        // Makin sering diminta, makin lama ditungguin.
        for _ in 0..(8 * self.looks.min(4)) {
            std::thread::sleep(TICK * 2);
            if self.crew.cancel.is_cancelled() {
                break;
            }
            let Some(now) = self.crew.desktop.scene() else {
                return true;
            };
            moved |= changed(&now, seen);
            if moved && last.as_ref().is_some_and(|l| !changed(&now, l)) {
                break;
            }
            last = Some(now);
        }
        moved
    }

    /// Selama modelnya mikir, layarnya jalan terus. Yang berubah di situ bukan karena Joki.
    fn settle_scene(&mut self) {
        let Some(now) = self.crew.desktop.scene() else {
            return;
        };
        for w in &mut self.wild {
            // Yang cuma sekali lewat, misalnya giliran lawan, nggak dianggap bergerak terus.
            if w.1 == 1 {
                w.1 = 0;
            }
        }
        self.wild.retain(|w| w.1 > 0);
        let parts = self.scene.as_ref().and_then(|(old, _)| now.changed(old));
        for p in parts.unwrap_or_default() {
            // Yang bergerak hampir selayar itu permainannya sendiri.
            if size(&p) > 300_000 {
                continue;
            }
            match self.wild.iter_mut().find(|w| both(&w.0, &p) * 2 > size(&p)) {
                Some(w) => {
                    let (x, y) = (w.0[0].min(p[0]), w.0[1].min(p[1]));
                    let (r, b) = (
                        (w.0[0] + w.0[2]).max(p[0] + p[2]),
                        (w.0[1] + w.0[3]).max(p[1] + p[3]),
                    );
                    *w = ([x, y, r - x, b - y], w.1 + 2);
                }
                None => self.wild.push((p, 1)),
            }
        }
        self.still = Some(now);
    }

    /// Model cuma dapat satu gambar tiap kali, jadi bedanya dengan yang tadi harus dikasih tahu.
    /// Tanpa itu, game yang sudah berhenti dari tadi pun nggak ketahuan.
    fn compare(&mut self) -> Option<String> {
        let now = self.crew.desktop.scene()?;
        let old = self.scene.replace((now.clone(), Instant::now()));
        let since = std::mem::take(&mut self.since);
        let keyed = std::mem::take(&mut self.keyed);
        let acted = std::mem::take(&mut self.acted);
        let scrolled = std::mem::take(&mut self.scrolled);
        let still = self.still.take();
        let (old, at) = old?;
        let ago = at.elapsed().as_secs_f32();
        // Setelah beraksi, yang dibandingin keadaan persis sebelum aksinya.
        let base = still.filter(|_| since).unwrap_or(old);
        let Some(all) = now.changed(&base) else {
            self.reach = None;
            return None;
        };
        let area = size;
        // Yang bergerak di tempat Joki main itu permainannya, bukan iklan.
        let stage = |w: &Area| {
            let here = self.touch.is_some_and(|(x, y)| {
                let [a, b, c, d] = w.map(f64::from);
                x > a - 60.0 && x < a + c + 60.0 && y > b - 60.0 && y < b + d + 60.0
            });
            here || match (&self.reach, keyed) {
                (Some(r), _) => both(w, r) > 0,
                (None, keyed) => keyed,
            }
        };
        let wild: Vec<&Area> = self
            .wild
            .iter()
            .map(|w| &w.0)
            .filter(|w| !stage(w))
            .collect();
        let mine = |p: &&Area| !wild.iter().any(|w| both(p, w) * 10 > size(p) * 6);
        let parts: Vec<Area> = match since {
            true => all.iter().filter(mine).copied().collect(),
            false => all.clone(),
        };
        let what = match parts.first() {
            None if all.is_empty() => "NOTHING in it changed".to_string(),
            None => "NOTHING changed except a part that moves by itself, such as an advert".into(),
            Some(a) if area(a) > 600_000 => "most of it changed".into(),
            Some(_) => {
                let each = parts
                    .iter()
                    .take(5)
                    .map(|[x, y, w, h]| format!("x {x} to {}, y {y} to {}", x + w, y + h));
                format!("what changed is at {}", each.collect::<Vec<_>>().join("; "))
            }
        };
        // Iklan di sebelahnya bisa bergerak sendiri, jadi yang dilihat bagian yang tadinya memang
        // nurut sama tombolnya.
        let lost = keyed
            && match &self.reach {
                Some(r) => parts.iter().all(|p| both(p, r) == 0),
                None => parts.is_empty(),
            };
        if keyed && !lost {
            let big = parts.first().filter(|p| area(p) > 100_000);
            self.reach = big.copied().or(self.reach);
        }
        let lost = match (lost, &self.reach) {
            (false, _) if scrolled && parts.is_empty() => {
                ". Nothing scrolled: that list is already at its end, or the pointer is not over it. \
                 Scroll the other way, or point at the list first"
                    .into()
            }
            (false, _) if acted && parts.is_empty() && !keyed => {
                ". So that step did not count. Do not send it again: find out what this really \
                 needs, for example a press that is held, or dragging back and letting go"
                    .into()
            }
            (false, _) => String::new(),
            (_, None) => ". Your keys did not get there: click once on a harmless spot inside the \
                          part that should react, then press them again"
                .into(),
            (_, Some([x, y, w, h])) => format!(
                ". The part your keys moved before (x {x} to {}, y {y} to {}) stood completely \
                 still, so they no longer reach it. Do not press them again yet: first click once \
                 on a harmless spot inside that part",
                x + w,
                y + h
            ),
        };
        if since {
            self.note(&format!("(picture after that: {what}{lost})"));
        }
        if !lost.is_empty() {
            self.think = self.think.max(1);
        }
        Some(format!(
            "compared with your previous picture, {ago:.0} s ago: {what}{lost}"
        ))
    }

    /// Teks itu kelihatan sekarang, di layar yang ditunjukin ke model atau yang paling baru.
    fn shows_now(&self, text: &str) -> Result<bool, String> {
        let typed = |o: &Observation| {
            let want = text.trim().to_lowercase();
            o.elements
                .iter()
                .any(|e| e.value.to_lowercase().contains(&want))
        };
        if self
            .shown
            .as_ref()
            .is_some_and(|s| s.shows(text) || typed(s))
        {
            return Ok(true);
        }
        // Isi dokumen yang panjang nggak kelihatan semua di layar.
        let flat = |s: &str| -> String {
            let s = s.chars().filter(|c| c.is_alphanumeric());
            s.flat_map(char::to_lowercase).collect()
        };
        let want = flat(text);
        if want.len() > 2 && flat(&self.shown_text).contains(&want) {
            return Ok(true);
        }
        let now = self.crew.desktop.observe(false)?;
        Ok(!self.policy.sensitive(&now) && (now.shows(text) || typed(&now)))
    }

    /// Belum pernah ditulis atau dibaca di tugas ini.
    fn is_news(&mut self, text: &str) -> bool {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        text.hash(&mut h);
        self.news.insert(h.finish())
    }

    /// Masih maju, atau balik ke keadaan yang itu-itu saja? Yang dilihat cuma layarnya, bukan alat
    /// apa yang dipakai. Jadi berlaku buat kerja apa pun: catur, desain, atau baca puluhan halaman.
    fn compass(&mut self, obs: &Observation) {
        let marks = (self.desk.done, self.desk.facts.len());
        let grew = marks != self.marks;
        self.marks = marks;
        let steps = std::mem::take(&mut self.walked);
        let solid = std::mem::take(&mut self.solid);
        let mut new = self.scenes.insert(obs.scene());
        if !new && !solid && !grew {
            // App yang menggambar sendiri daftarnya bisa tetap sama walaupun gambarnya berubah.
            let face = self.crew.desktop.face();
            new = face != 0 && self.scenes.insert(face);
        }
        if solid || grew {
            self.restarts = 0;
        }
        match new || solid || grew {
            true => {
                self.idle = 0;
                self.told = false;
            }
            false => self.idle += steps.max(1),
        }
    }

    /// Buang riwayat yang bikin modelnya terus mengulang, sisakan rencana, catatan, dan apa saja
    /// yang sudah terbukti gagal. Modelnya mulai dari layar yang sekarang.
    fn fresh_start(&mut self) {
        let mut failed: Vec<String> = vec![];
        for h in self.history.iter().rev() {
            let bad = ["FAILED", "NOT ", "NOTHING", "no effect"]
                .iter()
                .any(|w| h.contains(w));
            if bad && !h.starts_with("You are") && !failed.contains(h) && failed.len() < 8 {
                failed.push(h.chars().take(220).collect());
            }
        }
        let done: Vec<String> = self.history.iter().rev().take(6).rev().cloned().collect();
        let failed = match failed.is_empty() {
            true => String::new(),
            false => format!(
                " These did not work, do not repeat them: {}.",
                failed.join(" | ")
            ),
        };
        self.history = vec![format!(
            "(A fresh look: the older steps were cleared because they led nowhere. The last ones \
             were: {}.{failed} Look at the screen as if for the first time, check what is already \
             finished, and reach the goal in a completely different way.)",
            done.join(" | ")
        )];
        self.idle = 0;
        self.stuck = 0;
        self.told = false;
        self.want_shot = true;
        self.think = 3;
        self.cook.spoil();
    }

    /// Baca satu halaman sekarang juga, supaya beberapa tab bisa dibaca dalam satu balasan.
    fn keep_page(
        &mut self,
        window: Option<usize>,
        before: Option<&Observation>,
    ) -> Result<(), String> {
        let now = self.crew.desktop.glance()?;
        if window.is_none() && self.policy.sensitive(&now) {
            self.note("read: NOT done, this app or site is off limits");
            return Ok(());
        }
        let name = match window {
            Some(id) => {
                let all = self.shown.iter().flat_map(|s| &s.around.windows);
                let w = all.into_iter().find(|w| w.id == id);
                w.map(|w| format!("{} {}", w.app, w.title))
                    .unwrap_or_default()
            }
            None => {
                let from = before.unwrap_or(&now);
                let title = if now.window.is_empty() {
                    &from.window
                } else {
                    &now.window
                };
                format!("{} {title}", now.app)
            }
        };
        match self.crew.desktop.read_page(window) {
            Ok(text) => {
                use std::hash::{DefaultHasher, Hash, Hasher};
                let mut h = DefaultHasher::new();
                text.hash(&mut h);
                let print = h.finish();
                if !self.known_pages.contains(&print) {
                    self.known_pages.push(print);
                    self.moved = true;
                    self.solid = true;
                }
                self.note(&format!(
                    "read {name:?}: {} characters",
                    text.chars().count()
                ));
                self.pages.push(format!("== {name} ==\n{text}"));
            }
            Err(e) => self.note(&format!("read {name:?}: FAILED ({e})")),
        }
        Ok(())
    }

    /// Omongan user yang masuk di tengah tugas.
    /// Pelajaran yang cocok dengan layar ini, dan catat di mana saja tugasnya dikerjakan.
    fn recall(&mut self, goal: &str, obs: &Observation) -> Vec<String> {
        let place = crate::lessons::place(obs);
        if place.is_empty() {
            return vec![];
        }
        match self.places.iter_mut().find(|p| p.0 == place) {
            Some(p) => p.1 += 1,
            None => self.places.push((place.clone(), 1)),
        }
        let all = self.crew.book.learned(&place, goal);
        for l in &all {
            if !self.lessons.contains(&l.id) {
                self.lessons.push(l.id);
            }
        }
        all.into_iter().map(|l| l.text).collect()
    }

    /// Ambil hasil pekerjaan di belakang yang sudah selesai.
    fn gather(&mut self) {
        for n in self.crew.desktop.news() {
            self.note(&n);
        }
        let (ready, busy) = self.crew.desktop.jobs();
        for (what, out) in ready {
            self.note(&format!("{what}: finished in the background"));
            self.pages.push(format!("== output of {what} ==\n{out}"));
        }
        self.busy = busy;
    }

    /// Model kecil gampang nyerah begitu ada satu cara yang nggak jalan. Sebelum dipercaya, dia
    /// diingatkan alat apa saja yang belum dicoba.
    fn too_early(&mut self, summary: &str) -> Option<String> {
        if self.lost < 12 && lost(&self.policy.said, summary) {
            self.lost += 1;
            return Some(
                "done: NOT accepted yet, the user wants a win and you lost. Work out from the \
                 pictures and your notes why you lost, `learn` the one thing to do differently, \
                 then start another round and play it that way. Do not repeat what lost."
                    .into(),
            );
        }
        if self.pushed >= 2 || !gives_up(summary) {
            return None;
        }
        self.pushed += 1;
        let done = |w: &str| self.history.iter().any(|h| h.contains(w));
        let mut ways = vec![];
        if self.crew.model.sees() && !done("screenshot") {
            ways.push(
                "`look` shows the window as a picture, and `click_at`, `drag` and `gesture` work on \
                 anything drawn in it, even when no element is listed",
            );
        }
        if !done("Reflex") && !done("Refleks") {
            ways.push("`reflex` with do \"report\" gives exact positions of things in the picture");
        }
        if done("BLOCKED") {
            ways.push(
                "a script that was blocked can be sent again without the part that was not allowed",
            );
        }
        ways.push("`menu`, shortcuts, `run` with code, or another app that can do the same");
        Some(format!(
            "done: NOT accepted yet. You are giving up, but there are ways left: {}. Try them \
             now, step by step. Only stop if the user alone can fix it (a password, a payment, a \
             permission, a missing file), and then say exactly what they must do.",
            ways.join("; ")
        ))
    }

    fn add(&mut self, said: String) {
        self.policy.said += &format!("\n{said}");
        self.added.push(said);
    }

    fn note(&mut self, s: &str) {
        self.history.push(s.into());
    }

    /// Baca layar secukupnya buat aksi ini. Membaca semua elemen itu bagian yang paling lambat.
    fn read(&self, action: &Action) -> Result<Observation, String> {
        match action {
            _ if no_screen(action) => Ok(Observation::default()),
            Action::TypeText { id: None, into, .. } if !into.is_empty() => {
                self.crew.desktop.observe(false)
            }
            Action::TypeText { id: None, .. }
            | Action::ReadCells { .. }
            | Action::ReadDocument { .. }
            | Action::WriteDocument { .. }
            | Action::WriteCells { .. }
            | Action::PressKey { .. }
            | Action::Menu { .. }
            | Action::ScrollTo { .. }
            | Action::HoverAt { .. }
            | Action::Scroll { id: None, .. } => self.crew.desktop.glance(),
            _ => self.crew.desktop.observe(false),
        }
    }

    /// Layar yang baru saja dibaca, kalau belum basi.
    fn known(&mut self) -> Option<Observation> {
        let (o, at) = self.fresh.take()?;
        (at.elapsed() < FRESH).then_some(o)
    }

    /// Baca layar sampai targetnya ada. Aksi lanjutan sering lebih cepat dari app-nya.
    /// `Err` di dalamnya: kenapa aksinya nggak bisa dijalankan.
    #[allow(clippy::type_complexity)]
    fn wait_for(
        &mut self,
        action: &Action,
        follow_up: bool,
    ) -> Result<(Observation, Result<Action, String>), String> {
        let mut now = match self.known().filter(|_| !no_screen(action)) {
            Some(o) => o,
            None => self.read(action)?,
        };
        // Langkah pertama direncanakan dari layar yang sudah kelihatan, jadi nggak usah lama ditunggu.
        let begun = Instant::now();
        let most = TICK * if follow_up { PATIENCE } else { 3 };
        let mut n = 0;
        while begun.elapsed() < most {
            n += 1;
            let ready = match action {
                Action::ClickText { label, .. } => {
                    matches!(
                        now.named(label, self.past.as_ref()),
                        Named::One(_) | Named::Many(_)
                    )
                }
                Action::TypeText { id: None, into, .. } if !into.is_empty() => {
                    now.field(into).is_some()
                }
                // Kolomnya sering baru aktif sebentar setelah diklik. Sebagian app nggak pernah
                // bilang kolomnya kolom teks, jadi jangan kelamaan.
                Action::TypeText { id: None, .. } if follow_up => match &now.focus {
                    Some(f) => is_text_input(&f.role) || n >= 4,
                    None => false,
                },
                _ => true,
            };
            if ready || self.crew.cancel.is_cancelled() || self.policy.sensitive(&now) {
                break;
            }
            std::thread::sleep(TICK);
            now = self.read(action)?;
        }
        // Belum kelihatan, tapi mungkin ada di bawah atau di atas. Digulir ke sana sekali.
        let missing = match action {
            Action::ClickText { label, .. } => {
                matches!(now.named(label, self.past.as_ref()), Named::None).then_some(label)
            }
            Action::TypeText { id: None, into, .. } if !into.is_empty() => {
                now.field(into).is_none().then_some(into)
            }
            _ => None,
        };
        if let Some(label) = missing.filter(|_| !self.policy.sensitive(&now)) {
            if self.crew.desktop.reveal(label, self.crew.cancel) {
                now = self.crew.desktop.observe(false)?;
            }
        }
        if let Action::TypeText {
            text,
            replace,
            id: None,
            into,
        } = action
        {
            if !into.is_empty() {
                let filled = |id| Action::TypeText {
                    text: text.clone(),
                    replace: *replace,
                    id: Some(id),
                    into: String::new(),
                };
                let found = now
                    .field(into)
                    .map(filled)
                    .ok_or(format!("there is no text field called {into:?} here"));
                return Ok((now, found));
            }
        }
        let Action::ClickText { label, how } = action else {
            return Ok((now, Ok(action.clone())));
        };
        let found = match now.named(label, self.past.as_ref()) {
            Named::One(e) | Named::Close(e) => Ok(Action::Click {
                id: e.id,
                how: *how,
            }),
            Named::Many(all) => {
                let each = all.iter().take(6).map(|e| match now.beside(e) {
                    Some(near) => format!("[{}] near {near:?}", e.id),
                    None => format!("[{}]", e.id),
                });
                Err(format!(
                    "{} elements are called {label:?}: {}. Pick one by its id",
                    all.len(),
                    each.collect::<Vec<_>>().join(", ")
                ))
            }
            Named::None => {
                let names: Vec<String> = now
                    .elements
                    .iter()
                    .filter(|e| !e.label.is_empty() && e.label.len() < 60)
                    .map(|e| e.label.clone())
                    .collect();
                let close = match self.policy.sensitive(&now) {
                    true => vec![],
                    false => similar(label, &names, 5),
                };
                Err(match close.is_empty() {
                    true => "no such element on screen".into(),
                    false => format!("no such element on screen. Closest: {}", close.join(", ")),
                })
            }
        };
        Ok((now, found))
    }

    /// Bandingkan layarnya dengan sebelum aksi. Ditunggu sebentar, karena app sering telat bereaksi.
    /// `None` kalau nggak ada yang bisa diukur, kosong kalau memang nggak ada yang berubah.
    fn react(&mut self, action: &Action, now: &Observation) -> Result<Option<Vec<String>>, String> {
        let light = matches!(action, Action::PressKey { .. }) && !enters(action);
        // Shortcut cuma baca sekilas, jadi elemen sebelumnya diambil dari bacaan lengkap terakhir.
        let mut before = now.clone();
        if before.elements.is_empty() {
            let full = self.full.as_ref().filter(|f| f.bundle_id == now.bundle_id);
            before.elements = full.map(|f| f.elements.clone()).unwrap_or_default();
        }
        // Shortcut dicek sebentar aja, supaya ketikan setelahnya nggak keburu masuk jendela lama.
        let most = match action {
            _ if quiet(action) => Duration::ZERO,
            _ if light => TICK + TICK / 2,
            _ if enters(action) => TICK * 10,
            _ => TICK * 5,
        };
        let begun = Instant::now();
        let mut halfway = false;
        loop {
            let pulse = self.crew.desktop.pulse();
            let last = begun.elapsed() >= most;
            let after = match light {
                true => self.crew.desktop.glance()?,
                false => self.crew.desktop.observe(false)?,
            };
            if self.policy.sensitive(&after) || self.crew.cancel.is_cancelled() {
                return Ok(None);
            }
            if before.elements.is_empty() || light {
                before.elements = after.elements.clone();
            }
            let changes = after.diff(&before);
            // Layar yang elemennya hampir kosong nggak bisa dinilai dari sini.
            let blind = after.elements.len() < POOR_TREE;
            if !light {
                self.full = Some(after.clone());
                self.fresh = Some((after, Instant::now()));
            }
            if !changes.is_empty() {
                return Ok(Some(changes));
            }
            if blind && !light {
                return Ok(None);
            }
            if last {
                break;
            }
            // Baca lengkap itu mahal. Jadi ditunggu sampai ada tanda layarnya bereaksi, dan
            // sekali di tengah buat app yang nggak pernah ngasih tanda.
            loop {
                std::thread::sleep(TICK / 6);
                let gone = begun.elapsed();
                if gone >= most || self.crew.desktop.pulse() != pulse {
                    break;
                }
                if !halfway && gone >= most * 2 / 5 {
                    halfway = true;
                    break;
                }
            }
        }
        // Titik di gambar biasanya dipakai di kanvas, yang isinya nggak ada di daftar elemen.
        let on_list = matches!(action, Action::Click { .. } | Action::Menu { .. });
        Ok((on_list || enters(action)).then(Vec::new))
    }

    /// Boleh diklik sekali lagi pakai mouse kalau tekanan pertama nggak ngaruh.
    /// Yang bisa ngirim, ngehapus, atau gonta-ganti keadaan nggak pernah diulang.
    fn may_insist(&self, action: &Action, now: &Observation) -> bool {
        let Action::Click {
            id,
            how: Press::Left,
        } = action
        else {
            return false;
        };
        let Some(e) = now.element(*id).filter(|e| !e.label.is_empty()) else {
            return false;
        };
        let plain = [
            "AXButton",
            "AXLink",
            "AXCell",
            "AXRow",
            "AXImage",
            "AXTab",
            "AXMenuButton",
            "AXStaticText",
        ];
        let toggles = [
            "play",
            "pause",
            "putar",
            "jeda",
            "like",
            "suka",
            "follow",
            "ikuti",
            "mute",
            "bisu",
            "record",
            "rekam",
            "add",
            "tambah",
            "next",
            "previous",
            "berikutnya",
            "+",
            "-",
        ];
        let label = e.label.to_lowercase();
        plain.contains(&e.role.as_str())
            && !toggles.iter().any(|t| label.contains(t))
            && self.policy.any_risk(&e.label, now).is_none()
    }

    /// Satu aksi, dengan layar dicek ulang tepat sebelum disentuh.
    fn step(
        &mut self,
        planned: &Action,
        before: Option<&Observation>,
        follow_up: bool,
    ) -> Result<Result<Did, Next>, String> {
        // Model mikir beberapa detik, jadi cek ulang layarnya sebelum menyentuh apa pun.
        let (mut now, found) = self.wait_for(planned, follow_up)?;
        // Bacaan yang belum lengkap kelihatan kayak elemennya hilang, terutama kalau halamannya
        // baru berubah. Dibaca ulang sebentar sebelum menyerah.
        if let Some(b) = before.filter(|_| target(planned).is_some()) {
            for _ in 0..3 {
                let gone = b.bundle_id == now.bundle_id && b.again(&now, planned, false).is_none();
                if !gone || self.crew.cancel.is_cancelled() || self.policy.sensitive(&now) {
                    break;
                }
                std::thread::sleep(TICK * 2);
                now = self.crew.desktop.observe(false)?;
            }
        }
        if self.crew.cancel.is_cancelled() {
            return Ok(Err(Next::End(Outcome::Stopped)));
        }
        let mut action = match found {
            Ok(a) => a,
            // Layar sensitif tetap diperiksa di bawah, supaya alasannya jelas.
            Err(_) if self.policy.sensitive(&now) => planned.clone(),
            Err(why) => {
                self.note(&format!("{}: NOT executed, {why}.", planned.describe(&now)));
                return Ok(Err(Next::Replan));
            }
        };
        // Tanpa klik itu, ketikannya bakal nyasar ke tempat lain.
        let aimless = matches!(
            action,
            Action::TypeText { id: None, .. } | Action::PressKey { .. }
        );
        if std::mem::take(&mut self.dud) && aimless {
            self.note(&format!(
                "{}: NOT executed, because the click before it had no effect.",
                action.describe(&now)
            ));
            return Ok(Err(Next::Replan));
        }
        // Nama jendelanya ada di layar yang dilihat model, bukan di bacaan yang ini.
        let mut what = match (&action, &self.shown) {
            (Action::SwitchWindow { .. }, Some(s)) => action.describe(s),
            _ => action.describe(&now),
        };
        if let (Action::PressKey { keys, .. }, Some(t)) = (&action, &self.typed) {
            if normalize_keys(keys) == "return" {
                what = tr!(
                    "Tekan Enter buat “{t}” di {}",
                    "Press Enter for “{t}” in {}",
                    now.app
                );
            }
        }
        let sensitive = self.policy.sensitive(&now);
        if let Some(b) = before.filter(|_| !sensitive && !no_screen(&action)) {
            let loose = match &action {
                // Rangkaian boleh pindah fokus dan jendela, asal app-nya tetap.
                Action::TypeText { id: None, .. }
                | Action::PressKey { .. }
                | Action::Menu { .. }
                | Action::ScrollTo { .. }
                | Action::Scroll { .. } => follow_up,
                Action::TypeText { id: Some(_), .. } => target(planned).is_none(),
                _ => matches!(planned, Action::ClickText { .. }),
            };
            let same = match loose {
                true => (b.bundle_id == now.bundle_id).then(|| action.clone()),
                false => b.again(&now, &action, false),
            };
            let Some(same) = same else {
                self.note(&format!(
                    "{what}: NOT executed, the screen changed. Re-check it."
                ));
                return Ok(Err(Next::Replan));
            };
            action = same;
        }
        // Aksi yang sama persis di layar yang sama persis. Bolak-balik antara dua layar juga kena.
        // Yang digambar sendiri nggak ketahuan berubahnya, jadi scroll di sana dibiarkan.
        let blind = now.elements.is_empty() || now.drawn.is_some();
        let scrolls = matches!(action, Action::Scroll { .. });
        let screen = match now.elements.is_empty() {
            true => self.full.as_ref().map_or(0, Observation::print) ^ now.print(),
            false => now.print(),
        };
        if !follow_up && !(blind && scrolls) {
            // Lengkap dengan titik dan nomornya, karena namanya bisa sama.
            let key = (screen, format!("{action:?}"));
            let (mut times, mut face) = self.tried.get(&key).copied().unwrap_or_default();
            times += 1;
            if times >= MAX_REPEATS {
                // Daftar elemennya bisa tetap sama padahal gambarnya jalan terus, misalnya di
                // permainan. Selama gambarnya berubah, mengulang itu wajar.
                let now = self.crew.desktop.face();
                if now != face {
                    times = times.min(MAX_REPEATS);
                }
                face = now;
            }
            self.tried.insert(key, (times, face));
            if times > MAX_REPEATS {
                let times = times - 1;
                self.note(&format!(
                    "{what}: NOT executed. You already did this {times} times on this exact \
                     screen. Try a different way, or call `done` and tell the user."
                ));
                return Ok(Err(Next::Replan));
            }
        }

        self.policy.mode = self.crew.ui.mode().unwrap_or(self.policy.mode);
        let mut verdict = self.policy.check(&action, &now);
        let passing = !matches!(verdict, Verdict::Block(_));
        if let (true, Some((x, y))) = (passing, point(&action)) {
            // Titik di gambar tetap dicek nama tombolnya, kalau app-nya mau ngasih tahu.
            let label = self.crew.desktop.label_at(x, y).unwrap_or_default();
            if let Some(why) = self.policy.risk(&label, &now) {
                what = tr!("Klik “{label}” di {}", "Click “{label}” in {}", now.app);
                verdict = Verdict::Confirm(why);
            }
        }
        match verdict {
            Verdict::Allow => {}
            Verdict::Block(why) => {
                self.crew
                    .ui
                    .step("blocked", &format!("{what}: {}", explain(why)));
                self.note(&match &action {
                    Action::Run { .. } => format!(
                        "{what}: BLOCKED, the script was not run ({why}). That part is never \
                         allowed. If the task does not need it, send the script again without it."
                    ),
                    _ => format!("{what}: BLOCKED by policy ({why}). Do not work around it."),
                });
                return Ok(Err(Next::Replan));
            }
            Verdict::Confirm(why) => {
                self.crew.desktop.show_target(&action);
                if let Action::Run { code, .. } = &action {
                    self.crew.ui.preview(code);
                }
                match self.crew.ui.confirm(&what, explain(why), self.crew.cancel) {
                    _ if self.crew.cancel.is_cancelled() => {
                        return Ok(Err(Next::End(Outcome::Stopped)))
                    }
                    Answer::Yes => self.refused = 0,
                    // Satu "jangan" berarti lewati yang ini, bukan buang semua yang sudah jalan.
                    Answer::No => {
                        self.refused += 1;
                        if self.refused >= 2 || self.desk.plan.is_empty() {
                            return Ok(Err(Next::End(Outcome::Rejected)));
                        }
                        self.interrupted = true;
                        self.note(&format!(
                            "{what}: NOT executed, the user said no. Never try it again. Go on \
                             with the rest of the plan without it."
                        ));
                        return Ok(Err(Next::Replan));
                    }
                    Answer::Instead(said) => {
                        self.note(&format!(
                            "{what}: NOT executed, the user did not approve and said {said:?}"
                        ));
                        self.add(said);
                        return Ok(Err(Next::Replan));
                    }
                }
                let after = self.read(&action)?;
                // Yang bisa ngirim atau ngehapus harus persis sama dengan yang disetujui. Shortcut
                // dan titik di gambar nggak punya nama, jadi cukup app-nya yang sama.
                let loose = match &action {
                    Action::PressKey { keys, .. } => normalize_keys(keys) != "return",
                    a => point(a).is_some(),
                };
                let same = match loose {
                    true => (now.bundle_id == after.bundle_id).then(|| action.clone()),
                    false => now.again(&after, &action, true),
                };
                let blocked =
                    |a: &Action| matches!(self.policy.check(a, &after), Verdict::Block(_));
                let Some(same) = same.filter(|a| !blocked(a)) else {
                    self.note(&format!(
                        "{what}: NOT executed, the screen changed during confirmation."
                    ));
                    return Ok(Err(Next::Replan));
                };
                action = same;
            }
        }
        if self.crew.cancel.is_cancelled() {
            return Ok(Err(Next::End(Outcome::Stopped)));
        }
        self.crew.desktop.show_target(&action);
        self.crew.ui.step(action.kind(), &what);
        let runs = matches!(action, Action::Run { .. });
        if let Action::Run { code, .. } = &action {
            self.crew.ui.code(code);
        }

        // Yang lagi kerja lewat gambar butuh gambar baru juga setelah mencet tombol atau nunggu.
        let eyed = self.shown.as_ref().is_some_and(|s| s.screenshot.is_some());
        if eyed && !self.since {
            self.settle_scene();
        }
        if point(&action).is_some() {
            self.touch = point(&action);
        }
        self.scrolled = matches!(action, Action::Scroll { .. })
            || self.scrolled && matches!(action, Action::Wait { .. });
        self.acted |= matches!(
            action,
            Action::ClickAt { .. }
                | Action::Drag { .. }
                | Action::PressKey { .. }
                | Action::Gesture { .. }
                | Action::Draw { .. }
                | Action::Reflex { .. }
        );
        let blind = matches!(
            action,
            Action::PressKey { .. } | Action::Wait { .. } | Action::Scroll { .. }
        );
        self.looks = 0;
        self.since = true;
        self.keyed |= matches!(action, Action::PressKey { .. })
            || matches!(&action, Action::Reflex { rule } if !rule.keys.is_empty() || !rule.arrows.is_empty())
            || matches!(&action, Action::Gesture { hands, .. } if hands.iter().any(|h| !h.keys.is_empty()));
        if point(&action).is_some()
            || eyed && blind
            || matches!(action, Action::Gesture { .. } | Action::Reflex { .. })
        {
            // Hasil klik di gambar cuma bisa dinilai dari gambar berikutnya.
            self.want_shot = true;
            self.practice |= matches!(action, Action::Gesture { .. } | Action::Reflex { .. });
        }
        if let Action::WaitFor { text, gone } = &action {
            let ok = self.await_text(text, *gone, TICK * 80)?;
            let how = if ok { "it did" } else { "NOT within 10 s" };
            self.note(&format!("{what}: {how}"));
            return Ok(match ok {
                true => Ok(Did {
                    screen: None,
                    sure: true,
                }),
                false => Err(Next::Replan),
            });
        }
        self.past = match now.elements.is_empty() {
            true => self.full.clone(),
            false => Some(now.clone()),
        };
        let mut effect = match self.crew.desktop.perform(&action, self.crew.cancel) {
            Ok(e) => {
                if runs {
                    self.crew.ui.ran(if e.output.is_empty() {
                        &e.note
                    } else {
                        &e.output
                    });
                }
                e
            }
            Err(e) => {
                if runs {
                    self.crew.ui.ran(&e);
                }
                self.cook.spoil();
                self.note(&format!("{what}: FAILED ({e})"));
                return Ok(Err(Next::Replan));
            }
        };
        self.checked = matches!(
            action,
            Action::WriteDocument { .. } | Action::WriteCells { .. }
        ) && effect.sure;
        if matches!(action, Action::WatchFile { .. }) {
            let after = effect.output.split_once(crate::media::FIX);
            self.flaws = after.map(|a| a.1.into()).unwrap_or_default();
        }
        if !effect.output.is_empty() {
            self.shown_text.clone_from(&effect.output);
            self.pages
                .push(format!("== output of {what} ==\n{}", effect.output));
            self.moved = true;
        }
        if let Some(p) = effect.picture.take() {
            let about = std::mem::take(&mut effect.about);
            self.sheet = Some((
                p,
                if about.is_empty() {
                    what.clone()
                } else {
                    about
                },
            ));
        }
        if matches!(action, Action::GiveFiles { .. }) {
            self.want_shot = true;
        }
        if matches!(action, Action::Run { .. }) {
            // Kodenya jalan bukan berarti hasilnya sesuai. Dilihat dulu.
            self.want_shot = true;
        }
        self.typed = match &action {
            Action::TypeText { text, .. } => Some(text.clone()),
            _ => None,
        };
        self.cook.add(&action, &now);
        let secret = now.focus.as_ref().is_some_and(|f| f.secure);
        if let Some(m) = made(&action).filter(|_| !secret) {
            if self.made.last() != Some(&m) {
                self.made.push(m);
            }
        }
        let solid = effect.sure
            && match &action {
                Action::WriteDocument { .. } | Action::WriteCells { .. } | Action::Run { .. } => {
                    true
                }
                Action::ReadDocument { .. }
                | Action::ReadCells { .. }
                | Action::WatchFile { .. } => self.is_news(&effect.output),
                Action::GiveFiles { .. } => true,
                Action::TypeText { text, .. } => self.is_news(text),
                Action::SetValue { .. } => self.is_news(&what),
                _ => false,
            };
        self.walked += 1;
        self.all_steps += 1;
        self.solid |= solid;
        let sure = self.judge(&action, &now, &what, effect)?;
        // Klik yang nggak ngubah apa-apa bukan kemajuan.
        self.moved |= !self.dud;
        Ok(Ok(Did {
            screen: (!no_screen(&action)).then_some(now),
            sure,
        }))
    }

    /// Catat apa yang beneran terjadi. `true` kalau berhasilnya sudah pasti.
    fn judge(
        &mut self,
        action: &Action,
        now: &Observation,
        what: &str,
        effect: Effect,
    ) -> Result<bool, String> {
        let said = |note: &str| match note.is_empty() {
            true => String::new(),
            false => format!(", {note}"),
        };
        // Tanpa angkanya, model nggak ingat yang tadi sudah dicoba itu yang mana.
        let what = &format!("{what}{}", numbers(action));
        if !leaves_a_mark(action) {
            let doubt = match effect.sure {
                true => "",
                false => ", check it on screen",
            };
            self.note(&format!("{what}: executed{}{doubt}", said(&effect.note)));
            return Ok(effect.sure);
        }
        // Klik di kolom isian cuma mindahin kursor teks.
        let field = match action {
            Action::Click { id, .. } => now.element(*id).is_some_and(|e| is_text_input(&e.role)),
            _ => false,
        };
        let mut changes = match field {
            true => None,
            false => self.react(action, now)?,
        };
        let mut how = "";
        if changes.as_ref().is_some_and(Vec::is_empty)
            && self.may_insist(action, now)
            && self.crew.desktop.insist(action, self.crew.cancel)?
        {
            how = " with the mouse, after a plain press did nothing";
            changes = self.react(action, now)?;
        }
        let head = format!("{what}: executed{how}{}", said(&effect.note));
        match changes {
            Some(c) if c.is_empty() => {
                self.cook.spoil();
                self.dud = matches!(action, Action::Click { .. });
                self.note(&format!("{head}, but NOTHING changed on screen"));
                Ok(false)
            }
            Some(c) => {
                let c: String = c.join("; ").chars().take(320).collect();
                let only = c.starts_with("focus is now on") && !c.contains("; ");
                let extra = if only {
                    ", and nothing else changed"
                } else {
                    ""
                };
                self.note(&format!("{head}. Result: {c}{extra}"));
                // Klik dan Enter baru terbukti kalau hasilnya memang yang dimaksud.
                Ok(matches!(action, Action::PressKey { .. }) && !enters(action))
            }
            None if field => {
                self.note(&head);
                Ok(false)
            }
            None => {
                self.note(&format!("{head}, check the result on screen"));
                Ok(quiet(action))
            }
        }
    }
}

/// Layar buat ditunjukin ke model, plus apakah isinya disembunyikan karena sensitif.
pub fn look(
    desktop: &dyn Desktop,
    policy: &Policy,
    sees: bool,
    want_shot: bool,
) -> Result<(Observation, bool), String> {
    // Screenshot baru diambil setelah layar dipastikan bukan layar sensitif.
    let mut obs = desktop.observe(false)?;
    let mut sensitive = policy.sensitive(&obs);
    if !sensitive && sees && (want_shot || obs.elements.len() < POOR_TREE || obs.drawn.is_some()) {
        obs = desktop.observe(true)?;
        sensitive = policy.sensitive(&obs);
    }
    if sensitive {
        obs = Observation {
            app: obs.app,
            bundle_id: obs.bundle_id,
            ..Default::default()
        };
    } else {
        obs.around = surroundings(desktop, policy);
    }
    Ok((obs, sensitive))
}

/// App yang lagi dibuka atau ditutup bisa bikin layarnya gagal dibaca sebentar. Tugasnya nggak boleh
/// berhenti cuma gara-gara itu.
fn look_patiently(c: &Crew, shot: bool) -> Result<(Observation, bool), String> {
    let mut last = String::new();
    for wait in [0, 150, 400, 900, 1800] {
        std::thread::sleep(Duration::from_millis(wait));
        if c.cancel.is_cancelled() {
            break;
        }
        match look(c.desktop, c.policy, c.model.sees(), shot) {
            Ok(o) => return Ok(o),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn surroundings(desktop: &dyn Desktop, policy: &Policy) -> Around {
    let mut around = desktop.around();
    policy.hide_private(&mut around);
    around
}

/// Nggak tergantung apa yang lagi tampil di layar.
fn no_screen(a: &Action) -> bool {
    matches!(
        a,
        Action::OpenApp { .. }
            | Action::OpenUrl { .. }
            | Action::SwitchWindow { .. }
            | Action::Volume { .. }
            | Action::Wait { .. }
            | Action::WaitFor { .. }
            | Action::Write { id: None, .. }
            | Action::Joki { .. }
            | Action::Run { .. }
            | Action::WatchFile { .. }
            | Action::Erase {}
    )
}

/// Yang bakal ditanyain user lagi nanti: "kirim itu", "buka file yang tadi".
fn made(a: &Action) -> Option<String> {
    Some(match a {
        Action::Write { text, title, .. } => format!("note: {} {text}", title.trim()),
        Action::TypeText { text, .. } if text.chars().count() >= 12 => format!("typed: {text}"),
        Action::OpenUrl { url } => format!("opened {url}"),
        Action::GiveFiles { paths, .. } => format!("files: {}", paths.join(", ")),
        Action::WatchFile { path, .. } => format!("file: {path}"),
        Action::Run {
            why, folder, app, ..
        } if !why.trim().is_empty() => match folder.trim() {
            "" => format!("code in {app}: {why}"),
            f => format!("code in {app}, folder {f}: {why}"),
        },
        Action::WriteDocument { edits, .. } if !edits.is_empty() => {
            let all: Vec<&str> = edits.iter().map(|e| e.text.as_str()).collect();
            format!("wrote in the document: {}", all.join(" "))
        }
        _ => return None,
    })
}

/// Menekan Enter, entah lewat tombolnya atau lewat baris baru di ujung teks.
fn enters(a: &Action) -> bool {
    match a {
        Action::PressKey { keys, .. } => normalize_keys(keys) == "return",
        Action::TypeText { text, .. } => text.ends_with('\n'),
        _ => false,
    }
}

/// Hasilnya cuma kelihatan dari layarnya. Aksi lain ngecek hasilnya sendiri waktu dijalankan.
fn leaves_a_mark(a: &Action) -> bool {
    enters(a)
        || matches!(
            a,
            Action::Click { .. }
                | Action::ClickAt { .. }
                | Action::Drag { .. }
                | Action::Gesture { .. }
                | Action::Draw { .. }
                | Action::Reflex { .. }
                | Action::Menu { .. }
                | Action::PressKey { .. }
        )
}

/// Shortcut yang memang nggak ngubah apa-apa di layar.
fn quiet(a: &Action) -> bool {
    match a {
        Action::PressKey { keys, .. } => {
            ["cmd+c", "cmd+a", "escape"].contains(&normalize_keys(keys).as_str())
        }
        _ => false,
    }
}

/// Nomor elemen yang disentuh aksi ini.
fn target(a: &Action) -> Option<usize> {
    match a {
        Action::Click { id, .. }
        | Action::Hover { id }
        | Action::SetValue { id, .. }
        | Action::Mark { id, .. } => Some(*id),
        Action::TypeText { id, .. } | Action::Scroll { id, .. } => *id,
        _ => None,
    }
}

fn point(a: &Action) -> Option<(f64, f64)> {
    match a {
        Action::ClickAt { x, y, .. }
        | Action::HoverAt { x, y }
        | Action::Drag { x2: x, y2: y, .. } => Some((*x, *y)),
        Action::Gesture { hands, .. } => {
            let p = hands.iter().find_map(|h| h.path.last())?;
            Some((p[0], p[1]))
        }
        Action::Draw { drawing } => {
            let [x1, y1, x2, y2] = drawing.canvas;
            Some(((x1 + x2) / 2.0, (y1 + y2) / 2.0))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Element;
    use std::cell::{Cell, RefCell};

    struct Fake {
        screens: RefCell<Vec<Observation>>, // yang terakhir dipakai terus
        replies: RefCell<Vec<Vec<Action>>>,
        asked: Cell<u32>,
        fail: bool,
        performed: RefCell<Vec<Action>>,
        approve: bool,
        confirms: Cell<u32>,
        shots: Cell<u32>,
        cancel_on_confirm: bool,
        says: RefCell<Vec<(u32, String)>>,
        instead: Option<String>,
        seen: RefCell<Vec<(Vec<String>, Vec<String>)>>,
        history: RefCell<Vec<String>>,
        insisted: Cell<u32>,
        recipes: RefCell<Vec<crate::recipe::Recipe>>,
        desks: RefCell<Vec<Desk>>,
        readings: RefCell<Vec<String>>,
        scenes: RefCell<Vec<Picture>>, // yang terakhir dipakai terus
        compared: RefCell<Vec<Option<String>>>,
    }
    impl Book for Fake {
        fn find(&self, goal: &str) -> Option<crate::recipe::Recipe> {
            let goal = crate::recipe::plain(goal);
            self.recipes
                .borrow()
                .iter()
                .find(|r| r.goal == goal)
                .cloned()
        }
        fn save(&self, r: crate::recipe::Recipe) {
            self.recipes.borrow_mut().push(r);
        }
        fn failed(&self, _: &str) {
            self.recipes.borrow_mut().clear();
        }
    }
    impl Desktop for Fake {
        fn observe(&self, shot: bool) -> Result<Observation, String> {
            if shot {
                self.shots.set(self.shots.get() + 1);
            }
            let mut s = self.screens.borrow_mut();
            let mut o = if s.len() > 1 {
                s.remove(0)
            } else {
                s[0].clone()
            };
            if shot && !self.scenes.borrow().is_empty() {
                o.screenshot = Some("QUJD".into());
            }
            Ok(o)
        }
        fn scene(&self) -> Option<Picture> {
            let mut s = self.scenes.borrow_mut();
            match s.len() {
                0 => None,
                1 => s.first().cloned(),
                _ => Some(s.remove(0)),
            }
        }
        fn perform(&self, a: &Action, _: &Cancel) -> Result<Effect, String> {
            if self.fail {
                return Err("nggak ada".into());
            }
            self.performed.borrow_mut().push(a.clone());
            let mut e = Effect::sure("");
            if let Action::WatchFile { path, .. } = a {
                // Tontonan kedua sudah bersih.
                let again = self.performed.borrow().iter().filter(|p| *p == a).count() > 1;
                e.output = match again {
                    true => format!("{path}, 14 seconds"),
                    false => format!("{path}\n{}\n- flashes: 9.00-9.07", crate::media::FIX),
                };
            }
            Ok(e)
        }
        fn insist(&self, _: &Action, _: &Cancel) -> Result<bool, String> {
            self.insisted.set(self.insisted.get() + 1);
            Ok(true)
        }
    }
    impl Model for Fake {
        fn next<'a>(&'a self, p: &Prompt, _: &'a Cancel) -> Plan<'a> {
            self.asked.set(self.asked.get() + 1);
            self.seen
                .borrow_mut()
                .push((p.added.to_vec(), p.earlier.to_vec()));
            *self.history.borrow_mut() = p.history.to_vec();
            self.desks.borrow_mut().push(p.desk.clone());
            self.readings.borrow_mut().extend(p.obs.reading.clone());
            self.compared.borrow_mut().push(p.obs.compared.clone());
            assert!(!p.sensitive || (p.obs.elements.is_empty() && p.obs.screenshot.is_none()));
            let mut r = self.replies.borrow_mut();
            let plan = if r.is_empty() { vec![] } else { r.remove(0) };
            Box::new(plan.into_iter().map(Ok))
        }
    }
    impl Ui for Fake {
        fn step(&self, _: &str, _: &str) {}
        fn heard(&self) -> Option<String> {
            let mut s = self.says.borrow_mut();
            let due = s
                .first()
                .is_some_and(|(after, _)| self.asked.get() >= *after);
            due.then(|| s.remove(0).1)
        }
        fn confirm(&self, _: &str, _: &str, c: &Cancel) -> Answer {
            self.confirms.set(self.confirms.get() + 1);
            if self.cancel_on_confirm {
                c.cancel();
            }
            match &self.instead {
                Some(t) => Answer::Instead(t.clone()),
                None if self.approve => Answer::Yes,
                None => Answer::No,
            }
        }
        fn ask(&self, q: &str, _: &[String], _: &Cancel) -> Option<String> {
            // Nggak ada orangnya waktu Joki mentok.
            (!q.contains("mentok")).then(|| "biru".into())
        }
    }

    fn screen(label: &str) -> Observation {
        let el = |id, l: &str| Element {
            id,
            role: "AXButton".into(),
            label: l.into(),
            ..Default::default()
        };
        let mut elements = vec![el(0, label)];
        elements.extend((1..10).map(|i| el(i, "Tab")));
        Observation {
            bundle_id: "x".into(),
            elements,
            ..Default::default()
        }
    }
    fn fake(screens: Vec<Observation>, replies: Vec<Action>, approve: bool) -> Fake {
        batches(
            screens,
            replies.into_iter().map(|a| vec![a]).collect(),
            approve,
        )
    }
    fn batches(screens: Vec<Observation>, replies: Vec<Vec<Action>>, approve: bool) -> Fake {
        Fake {
            screens: RefCell::new(screens),
            replies: RefCell::new(replies),
            asked: Cell::new(0),
            fail: false,
            performed: Default::default(),
            approve,
            confirms: Cell::new(0),
            shots: Cell::new(0),
            cancel_on_confirm: false,
            says: Default::default(),
            instead: None,
            seen: Default::default(),
            history: Default::default(),
            insisted: Cell::new(0),
            recipes: Default::default(),
            desks: Default::default(),
            readings: Default::default(),
            scenes: Default::default(),
            compared: Default::default(),
        }
    }

    fn picture(v: u8) -> Picture {
        Picture {
            w: 80,
            h: 50,
            gray: vec![v; 4000],
        }
    }

    /// Gambarnya sudah ada, jadi minta lagi berarti nungguin layarnya berubah, bukan nanya terus.
    #[test]
    fn asking_for_the_same_picture_waits_and_says_so() {
        let look = Action::Look { window: None };
        let f = fake(
            vec![screen("Main")],
            vec![look.clone(), look.clone(), look],
            true,
        );
        f.scenes.borrow_mut().push(picture(90));
        talk(&f, "main game", &mut Memory::default());
        let h = f.history.borrow().join("\n");
        assert_eq!(h.matches("still the same").count(), 2, "{h}");
        assert!(!h.contains("requested"), "{h}");
        let seen = f.compared.borrow();
        assert_eq!(seen[0], None);
        assert!(seen[2].as_ref().unwrap().contains("NOTHING in it changed"));
    }

    #[test]
    fn losing_is_not_the_end_when_the_user_wants_a_win() {
        assert!(lost(
            "mainin basket, usahain menang",
            "Selesai, tapi kalah 0-5."
        ));
        assert!(lost("play until you win", "I lost 2 to 5."));
        assert!(!lost("mainin basket", "Kalah 0-5."));
        assert!(!lost("usahain menang", "Menang 5-3, sempat kalah sekali."));
        let done = |s: &str| Action::Done {
            summary: s.into(),
            expect: String::new(),
        };
        let f = fake(
            vec![screen("Main")],
            vec![done("Kalah 1-5."), done("Menang 5-2!")],
            true,
        );
        let end = talk(&f, "mainin basket sampai menang", &mut Memory::default());
        assert_eq!(end, Outcome::Done("Menang 5-2!".into()));
    }

    /// Editan yang keukur masih ada kedipannya nggak boleh dibilang beres.
    #[test]
    fn a_measured_flaw_stops_done_once() {
        let mut editor = screen("Export");
        editor.bundle_id = "com.lemon.lvoverseas".into();
        editor.app = "CapCut".into();
        let watch = Action::WatchFile {
            path: "~/Desktop/promo.mov".into(),
            from: None,
            to: None,
        };
        let done = || Action::Done {
            summary: "Beres".into(),
            expect: String::new(),
        };
        let f = fake(
            vec![editor],
            vec![watch.clone(), done(), watch, done()],
            true,
        );
        let end = talk(&f, "editin video promo", &mut Memory::default());
        assert_eq!(end, Outcome::Done("Beres".into()));
        assert_eq!(f.asked.get(), 4);
        let h = f.history.borrow().join("\n");
        assert!(
            h.contains("NOT accepted yet. Measured") && h.contains("9.00-9.07"),
            "{h}"
        );
    }

    /// Iklannya ganti sendiri waktu modelnya mikir. Kliknya nggak ngaruh, dan itu harus ketahuan.
    #[test]
    fn an_advert_does_not_hide_a_step_that_did_nothing() {
        let look = Action::Look { window: None };
        let click = |x: f64| Action::ClickAt {
            x,
            y: 300.0,
            how: Press::Left,
        };
        let f = fake(
            vec![screen("Main")],
            vec![look, click(200.0), click(300.0)],
            true,
        );
        let ad = |v: u8| {
            let mut p = picture(90);
            p.gray[3440..].fill(v);
            p
        };
        let mut ball = ad(60);
        for y in 10..20 {
            ball.gray[y * 80 + 20..y * 80 + 30].fill(250);
        }
        f.scenes
            .borrow_mut()
            .extend([ad(20), ad(140), ad(220), ad(20), ball]);
        talk(&f, "mainin biliar", &mut Memory::default());
        let seen = f.compared.borrow();
        let first = seen[2].as_ref().unwrap();
        assert!(
            first.contains("such as an advert. So that step did not count"),
            "{first}"
        );
        let second = seen[3].as_ref().unwrap();
        assert!(
            second.contains("what changed is at x 250 to 400"),
            "{second}"
        );
        assert!(!second.contains("y 840"), "{second}");
    }

    /// Game yang berhenti dari tadi cuma ketahuan kalau gambarnya dibandingin.
    #[test]
    fn keys_that_change_nothing_are_noticed() {
        let look = Action::Look { window: None };
        let jump = |keys: &str| Action::PressKey {
            keys: keys.into(),
            times: None,
        };
        let f = fake(
            vec![screen("Main")],
            vec![look, jump("w"), jump("w"), jump("d")],
            true,
        );
        let mut last = picture(90);
        last.gray[..2000].fill(10);
        // Gambarnya diambil waktu dilihat model, tepat sebelum beraksi, dan setelahnya. Yang
        // pertama nggak ada hasilnya, yang kedua bergerak, yang ketiga cuma iklannya.
        let mut ad = last.clone();
        ad.gray[3200..].fill(200);
        let same = || picture(90);
        f.scenes
            .borrow_mut()
            .extend([same(), same(), same(), same(), last.clone(), last, ad]);
        talk(&f, "main game", &mut Memory::default());
        let seen = f.compared.borrow();
        assert!(seen[2]
            .as_ref()
            .unwrap()
            .contains("Your keys did not get there"));
        let moved = seen[3].as_ref().unwrap();
        assert!(moved.contains("x 0 to 1000, y 0 to"), "{moved}");
        assert!(!moved.contains("our keys"), "{moved}");
        // Cuma iklannya yang ganti, permainannya diam.
        let still = seen[4].as_ref().unwrap();
        assert!(still.contains("no longer reach it"), "{still}");
        let h = f.history.borrow().join("\n");
        assert!(
            h.contains("(picture after that: NOTHING in it changed. Your keys"),
            "{h}"
        );
    }
    fn talk(f: &Fake, goal: &str, memory: &mut Memory) -> Outcome {
        let crew = Crew {
            max_steps: 5,
            policy: &Policy::default(),
            desktop: f,
            model: f,
            ui: f,
            cancel: &Cancel::default(),
            book: f,
        };
        run(goal, &crew, memory, None)
    }
    fn go(f: &Fake) -> Outcome {
        talk(f, "tes", &mut Memory::default())
    }
    const CLICK: Action = Action::Click {
        id: 0,
        how: crate::types::Press::Left,
    };
    fn done() -> Action {
        Action::Done {
            summary: "beres".into(),
            expect: String::new(),
        }
    }

    #[test]
    fn giving_up_too_early_is_sent_back() {
        let end = |s: &str| Action::Done {
            summary: s.into(),
            expect: String::new(),
        };
        let lost = "Papannya cuma gambar, jadi nggak bisa.";
        // Didorong dua kali, habis itu dipercaya.
        let f = fake(
            vec![screen("Inbox")],
            vec![end(lost), end(lost), end(lost)],
            false,
        );
        assert_eq!(go(&f), Outcome::Done(lost.into()));
        assert_eq!(f.asked.get(), 3);
        // Kalau ternyata bisa, ya selesai.
        let f = fake(vec![screen("Inbox")], vec![end(lost), CLICK, done()], false);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.performed.borrow().len(), 1);
        assert!(gives_up("Couldn’t open it") && !gives_up("Udah beres, 3 file"));
    }

    #[test]
    fn safe_action_runs_without_confirmation() {
        let f = fake(vec![screen("Inbox")], vec![CLICK, done()], false);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(
            (f.performed.borrow().len(), f.confirms.get(), f.shots.get()),
            (1, 0, 0)
        );
    }

    #[test]
    fn risky_action_needs_approval() {
        let f = fake(vec![screen("Kirim")], vec![CLICK, done()], false);
        assert_eq!(go(&f), Outcome::Rejected);
        assert!(f.performed.borrow().is_empty());

        let f = fake(vec![screen("Kirim")], vec![CLICK, done()], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.confirms.get()), (1, 1));
    }

    #[test]
    fn changed_screen_is_never_clicked() {
        // Berubah saat model mikir.
        let f = fake(
            vec![screen("Inbox"), screen("Hapus")],
            vec![CLICK, done()],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
        // Berubah saat nunggu konfirmasi.
        let f = fake(
            vec![screen("Kirim"), screen("Kirim"), screen("Hapus")],
            vec![CLICK, done()],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
    }

    #[test]
    fn sensitive_screen_is_hidden_and_untouched() {
        let mut s = screen("Inbox");
        s.bundle_id = "com.bitwarden.desktop".into();
        let f = fake(
            vec![s],
            vec![CLICK, Action::Look { window: None }, done()],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
        assert_eq!(f.shots.get(), 0);
    }

    fn typing(text: &str) -> Action {
        Action::TypeText {
            text: text.into(),
            id: None,
            replace: false,
            into: String::new(),
        }
    }
    fn at(label: &str, focus: Option<&str>) -> Observation {
        let mut s = screen(label);
        s.focus = focus.map(|l| crate::types::Focus {
            role: "AXTextArea".into(),
            label: l.into(),
            ..Default::default()
        });
        s
    }

    #[test]
    fn one_reply_can_do_many_things() {
        // Kolomnya baru aktif setelah tombolnya diklik, dan tombol kedua muncul belakangan.
        let f = batches(
            vec![
                at("Baru", None),
                at("Baru", None),
                at("x", None),
                at("x", Some("Isi")),
                at("x", Some("Isi")),
                at("Simpan", Some("Isi")),
            ],
            vec![
                vec![
                    CLICK,
                    typing("halo"),
                    Action::ClickText {
                        label: "simpan".into(),
                        how: Default::default(),
                    },
                ],
                vec![done()],
            ],
            false,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(*f.performed.borrow(), [CLICK, typing("halo"), CLICK]);
        assert_eq!((f.asked.get(), f.confirms.get()), (2, 0));
    }

    #[test]
    fn a_batch_stops_when_another_app_steps_in() {
        let mut other = at("x", Some("Chat"));
        other.bundle_id = "lain".into();
        let f = batches(
            vec![at("Baru", None), at("Baru", None), other],
            vec![vec![CLICK, typing("rahasia")], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(*f.performed.borrow(), [CLICK]);
    }

    #[test]
    fn done_after_an_action_needs_another_look() {
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![CLICK, done()], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 2);
        let f = batches(
            vec![at("Baru", Some("Isi"))],
            vec![vec![typing("halo"), done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 1);
        let open = Action::OpenApp {
            name: "Notes".into(),
        };
        let f = batches(vec![screen("Inbox")], vec![vec![open, done()]], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 1);
    }

    #[test]
    fn a_promised_result_is_checked_without_asking_again() {
        let sure = |text: &str| Action::Done {
            summary: "terkirim".into(),
            expect: text.into(),
        };
        let f = batches(
            vec![
                screen("Inbox"),
                screen("Inbox"),
                screen("Inbox"),
                screen("Pesan terkirim"),
            ],
            vec![vec![CLICK, sure("terkirim")]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("terkirim".into()));
        assert_eq!(f.asked.get(), 1);
        // Nggak muncul, jadi model harus lihat sendiri.
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![CLICK, sure("terkirim")], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 2);
    }

    #[test]
    fn the_model_hears_what_changed() {
        let mut after = screen("Inbox");
        after.elements.push(Element {
            id: 10,
            label: "Balasan baru".into(),
            ..Default::default()
        });
        assert_eq!(
            after.since(&screen("Inbox")),
            ["appeared: \"Balasan baru\""]
        );
        assert_eq!(
            screen("Inbox").since(&screen("Inbox")),
            ["nothing visible changed"]
        );
    }

    #[test]
    fn risky_steps_inside_a_batch_still_ask() {
        let f = batches(
            vec![screen("Kirim")],
            vec![vec![Action::ClickText {
                label: "Kirim".into(),
                how: Default::default(),
            }]],
            false,
        );
        assert_eq!(go(&f), Outcome::Rejected);
        assert!(f.performed.borrow().is_empty());
    }

    fn keys(k: &str) -> Action {
        Action::PressKey {
            keys: k.into(),
            times: None,
        }
    }

    #[test]
    fn an_approved_shortcut_runs_even_if_the_page_moves() {
        // Judul dan fokusnya berubah waktu user nge-klik "Ya".
        let page = |title: &str, focus: Option<&str>| {
            let mut s = at("Kanvas", focus);
            s.window = title.into();
            s
        };
        let odd = keys("cmd+shift+q");
        let f = batches(
            vec![
                page("Gambar", None),
                page("Gambar", None),
                page("Gambar - diedit", Some("x")),
            ],
            vec![vec![odd.clone()], vec![odd.clone()], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.confirms.get()), (2, 2));
    }

    #[test]
    fn a_button_that_moved_is_still_the_same_button() {
        let mut later = screen("Pesan baru");
        later.elements.push(Element {
            id: 10,
            role: "AXButton".into(),
            label: "Kirim".into(),
            ..Default::default()
        });
        let f = batches(
            vec![screen("Kirim"), screen("Kirim"), later],
            vec![vec![CLICK], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        let moved = Action::Click {
            id: 10,
            how: Default::default(),
        };
        assert_eq!(*f.performed.borrow(), [moved]);
        assert_eq!(f.confirms.get(), 1);
    }

    #[test]
    fn repeating_without_any_effect_stops() {
        let f = batches(vec![screen("Inbox")], vec![vec![CLICK]; 4], true);
        assert!(matches!(go(&f), Outcome::Failed(_)));
        assert_eq!(f.performed.borrow().len(), 2);
    }

    fn click_text(label: &str) -> Action {
        Action::ClickText {
            label: label.into(),
            how: Default::default(),
        }
    }
    fn with(mut s: Observation, more: &[(&str, [i32; 4])]) -> Observation {
        for (label, at) in more {
            s.elements.push(Element {
                id: s.elements.len(),
                role: "AXButton".into(),
                label: (*label).into(),
                at: Some(*at),
                ..Default::default()
            });
        }
        s
    }

    #[test]
    fn old_ids_die_when_another_app_is_opened() {
        let open = Action::OpenApp {
            name: "Notes".into(),
        };
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![open.clone(), CLICK], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(*f.performed.borrow(), [open.clone()]);
        // App yang dibuka jadi patokan baru. Kalau ada app lain nyelonong, berhenti.
        let app = |id: &str| {
            let mut s = at("Isi", Some("Isi"));
            s.bundle_id = id.into();
            s
        };
        let f = batches(
            vec![app("x"), app("notes"), app("notes"), app("lain")],
            vec![
                vec![open.clone(), keys("cmd+n"), typing("halo")],
                vec![done()],
            ],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(*f.performed.borrow(), [open, keys("cmd+n")]);
    }

    #[test]
    fn a_name_must_point_at_one_thing() {
        // "OK" bukan bagian dari "Bookmarks", jadi ditunggu sampai muncul.
        let f = batches(
            vec![
                screen("Bookmarks"),
                screen("Bookmarks"),
                screen("Buka"),
                screen("OK"),
            ],
            vec![vec![CLICK, click_text("OK")], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.performed.borrow().len(), 2);
        // Dua tombol yang sama: nggak ditebak, modelnya dikasih tahu bedanya.
        let two = with(
            screen("Kotak"),
            &[
                ("Rani", [0, 0, 80, 20]),
                ("Arsip", [300, 0, 60, 20]),
                ("Bagas", [0, 200, 80, 20]),
                ("Arsip", [300, 200, 60, 20]),
            ],
        );
        let f = batches(
            vec![two],
            vec![vec![click_text("Arsip")], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
        let told = f.history.borrow().join("\n");
        assert!(
            told.contains("[11] near \"Rani\"") && told.contains("[13] near \"Bagas\""),
            "{told}"
        );
    }

    #[test]
    fn a_click_without_effect_is_noticed() {
        // Nggak ada yang berubah, jadi ketikannya jangan nyasar ke kolom lain.
        let same = at("Arsip", Some("Cari"));
        let f = batches(
            vec![same],
            vec![vec![CLICK, typing("rahasia")], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(*f.performed.borrow(), [CLICK]);
        assert_eq!(f.insisted.get(), 1, "dicoba sekali lagi pakai mouse");
        assert!(f.history.borrow()[0].contains("NOTHING changed"));
        // Yang bisa ngirim nggak pernah diulang.
        let f = batches(vec![screen("Kirim")], vec![vec![CLICK], vec![done()]], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.insisted.get()), (1, 0));
    }

    #[test]
    fn a_weak_model_is_told_what_went_wrong() {
        // Nomor yang nggak ada bukan "layarnya berubah".
        let odd = Action::Click {
            id: 312,
            how: Press::Left,
        };
        let f = batches(vec![screen("Inbox")], vec![vec![odd], vec![done()]], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.history.borrow()[0].contains("there is no element 312"));
        // Nama kolom cukup, nomornya dicari sendiri.
        let mut form = screen("Kirim");
        form.elements.push(Element {
            id: 10,
            role: "AXTextField".into(),
            label: "Nama".into(),
            ..Default::default()
        });
        let named = Action::TypeText {
            text: "Rani".into(),
            replace: false,
            id: None,
            into: "nama".into(),
        };
        let f = batches(vec![form], vec![vec![named], vec![done()]], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(matches!(
            f.performed.borrow()[0],
            Action::TypeText { id: Some(10), .. }
        ));
    }

    #[test]
    fn work_that_succeeded_is_repeated_without_the_model() {
        // Tiap klik, layarnya berubah.
        let screens = || {
            let mut all = vec![];
            for l in ["Baru", "Baru", "Isi", "Isi"] {
                all.push(screen(l));
            }
            all
        };
        let f = batches(screens(), vec![vec![CLICK], vec![done()]], true);
        let ask = |f: &Fake| talk(f, "bikin dokumen", &mut Memory::default());
        assert_eq!(ask(&f), Outcome::Done("beres".into()));
        assert_eq!((f.asked.get(), f.recipes.borrow().len()), (2, 1));
        // Kedua kalinya modelnya nggak ditanya sama sekali.
        *f.screens.borrow_mut() = screens();
        assert_eq!(ask(&f), Outcome::Done("beres".into()));
        assert_eq!((f.asked.get(), f.performed.borrow().len()), (2, 2));
        // Tombolnya sudah nggak ada, jadi modelnya yang beresin dan resepnya dibuang.
        *f.screens.borrow_mut() = vec![screen("Lain")];
        *f.replies.borrow_mut() = vec![vec![done()]];
        assert_eq!(ask(&f), Outcome::Done("beres".into()));
        assert_eq!((f.asked.get(), f.recipes.borrow().len()), (3, 0));
        assert!(f
            .history
            .borrow()
            .join(" ")
            .contains("last time this worked"));
    }

    #[test]
    fn long_work_keeps_its_plan_and_facts() {
        let plan = |items: &[&str], done| Action::Plan {
            items: items.iter().map(|s| (*s).to_string()).collect(),
            done,
            proof: String::new(),
        };
        let fact = Action::Remember {
            fact: "BBRI 4.120".into(),
            key: String::new(),
        };
        let f = batches(
            vec![screen("Inbox")],
            vec![
                vec![
                    plan(&["kumpulin harga", "tulis di Notes"], 0),
                    fact.clone(),
                    fact,
                ],
                vec![done()],
                vec![plan(&[], 2), done()],
            ],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        // `done` yang pertama ditolak karena rencananya belum beres.
        assert_eq!(f.asked.get(), 3);
        assert!(f.history.borrow().join(" ").contains("tulis di Notes"));
        let desk = f.desks.borrow();
        assert_eq!((desk[1].facts.len(), desk[1].done), (1, 0));
    }

    #[test]
    fn a_busy_model_cannot_spin_forever() {
        // Cuma bikin rencana yang sama terus, tanpa ngerjain apa-apa.
        let plan = Action::Plan {
            items: vec!["a".into()],
            done: 0,
            proof: String::new(),
        };
        let f = batches(vec![screen("Inbox")], vec![vec![plan]; 60], true);
        let crew = crew(&f, 100);
        let end = run("tes", &crew, &mut Memory::default(), None);
        assert!(matches!(end, Outcome::Failed(_)) && f.asked.get() < 60);
        let look = Action::Look { window: None };
        let f = batches(vec![screen("Inbox")], vec![vec![look]; 60], true);
        let end = run(
            "tes",
            &super::tests::crew(&f, 100),
            &mut Memory::default(),
            None,
        );
        assert!(matches!(end, Outcome::Failed(_)) && f.asked.get() < 60);
    }

    fn crew(f: &Fake, max_steps: usize) -> Crew<'_> {
        static CANCEL: std::sync::LazyLock<Cancel> = std::sync::LazyLock::new(Cancel::default);
        static POLICY: std::sync::LazyLock<Policy> = std::sync::LazyLock::new(Policy::default);
        Crew {
            max_steps,
            policy: &POLICY,
            desktop: f,
            model: f,
            ui: f,
            cancel: &CANCEL,
            book: &crate::recipe::NoBook,
        }
    }

    #[test]
    fn notes_do_not_loosen_the_focus_check() {
        // Fokusnya pindah waktu model mikir. Catatan di depan nggak bikin itu boleh.
        let f = batches(
            vec![at("Isi", Some("Catatan")), at("Isi", Some("Chat bos"))],
            vec![
                vec![
                    Action::Remember {
                        fact: "x".into(),
                        key: String::new(),
                    },
                    typing("rahasia"),
                ],
                vec![done()],
            ],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
    }

    #[test]
    fn a_no_skips_one_step_and_the_rest_can_continue_later() {
        let plan = Action::Plan {
            items: vec!["kirim".into(), "arsipkan".into()],
            done: 0,
            proof: String::new(),
        };
        let f = batches(
            vec![screen("Kirim")],
            vec![vec![plan, CLICK], vec![CLICK]],
            false,
        );
        let mut memory = Memory::default();
        assert_eq!(talk(&f, "beresin inbox", &mut memory), Outcome::Rejected);
        assert_eq!(
            f.asked.get(),
            2,
            "satu penolakan nggak menghentikan semuanya"
        );
        let left = memory.unfinished.clone().expect("harusnya bisa dilanjutin");
        assert_eq!(
            (left.goal.as_str(), left.desk.plan.len()),
            ("beresin inbox", 2)
        );
        // "Lanjutin" melanjutkan yang tadi, lengkap dengan rencananya.
        *f.replies.borrow_mut() = vec![vec![done()]; 5];
        talk(&f, "lanjutin yang tadi", &mut memory);
        assert_eq!(f.desks.borrow().last().unwrap().plan.len(), 2);
        assert!(is_resume("lanjut dong") && !is_resume("lanjut ke halaman dua"));
    }

    #[test]
    fn several_pages_can_be_read_in_one_reply() {
        let read = Action::Read { window: None };
        let f = batches(
            vec![screen("Harga")],
            vec![vec![read.clone(), keys("ctrl+tab"), read], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.readings.borrow().len(), 1);
        assert_eq!(f.readings.borrow()[0].matches("== ").count(), 2);
    }

    #[test]
    fn work_that_goes_nowhere_ends_by_itself() {
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![click_text("Nggak Ada")]; 200],
            true,
        );
        let crew = Crew {
            max_steps: 100,
            policy: &Policy::default(),
            desktop: &f,
            model: &f,
            ui: &f,
            cancel: &Cancel::default(),
            book: &crate::recipe::NoBook,
        };
        let end = run("tes", &crew, &mut Memory::default(), None);
        assert!(matches!(end, Outcome::Failed(_)));
        // Dicoba dari kepala dingin beberapa kali dulu.
        assert_eq!(f.asked.get(), STUCK * 2 * LAST_TRY);
        assert!(f.history.borrow()[0].contains("A fresh look"));
        assert!(is_heavy(
            "bandingin harga semua laptop di empat tab ini terus tulis di Notes"
        ));
        assert!(!is_heavy("buka Safari") && !is_heavy("bikin catatan baru"));
    }

    #[test]
    fn only_going_in_circles_counts_as_being_lost() {
        let long = |f: &Fake, goal: &str| {
            let crew = Crew {
                max_steps: 0,
                policy: &Policy::default(),
                desktop: f,
                model: f,
                ui: f,
                cancel: &Cancel::default(),
                book: &crate::recipe::NoBook,
            };
            run(goal, &crew, &mut Memory::default(), None)
        };
        // Main catur: ratusan klik, tiap kali papannya beda. Nggak pernah dihentikan.
        let board = |i: i32| {
            let mut o = screen("Papan");
            o.elements[1].label = format!("Langkah {i}");
            o
        };
        let boards: Vec<Observation> = (0..9000).map(board).collect();
        let mut replies = vec![vec![CLICK, CLICK]; 700];
        replies.push(vec![done(), done()]);
        replies.push(vec![done()]);
        let f = batches(boards, replies, true);
        assert_eq!(long(&f, "main catur"), Outcome::Done("beres".into()));
        assert!(f.asked.get() > 700);
        assert!(!f
            .history
            .borrow()
            .iter()
            .any(|h| h.contains("circles") || h.contains("fresh")));
        // Bolak-balik di dua layar yang sama.
        let two: Vec<Observation> = (0..2000)
            .map(|i| screen(if i % 2 == 0 { "Inbox" } else { "Lain" }))
            .collect();
        let open = |i: usize| Action::OpenApp {
            name: format!("App {i}"),
        };
        let f = batches(two, (0..400).map(|i| vec![open(i)]).collect(), true);
        assert!(matches!(long(&f, "rapiin dokumennya"), Outcome::Failed(_)));
        assert!(f.asked.get() < 200, "{}", f.asked.get());
    }

    #[test]
    fn a_checked_document_needs_no_second_look() {
        let write = Action::WriteDocument {
            edits: vec![crate::paper::Edit {
                lines: "all".into(),
                text: "# Judul".into(),
                ..Default::default()
            }],
            drop: false,
            restore: false,
        };
        let plan = |done| Action::Plan {
            items: if done == 0 {
                vec!["Tulis".into()]
            } else {
                vec![]
            },
            done,
            proof: String::new(),
        };
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![plan(0)], vec![write, plan(1), done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 2);
    }

    #[test]
    fn done_needs_real_proof() {
        let asked = |screens, plan: Vec<Action>| {
            let f = batches(screens, vec![plan, vec![done()]], true);
            assert_eq!(go(&f), Outcome::Done("beres".into()));
            f.asked.get()
        };
        let sure = |text: &str| Action::Done {
            summary: "beres".into(),
            expect: text.into(),
        };
        let focused = || at("Baru", Some("Isi"));
        assert_eq!(asked(vec![focused()], vec![keys("cmd+s"), done()]), 2);
        assert_eq!(asked(vec![focused()], vec![keys("cmd+c"), done()]), 1);
        // Sudah kelihatan sebelum diklik, jadi bukan bukti.
        assert_eq!(asked(vec![screen("Inbox")], vec![CLICK, sure("Inbox")]), 2);
        // Teks yang masih di kolom isian belum tentu terkirim.
        let mut draft = screen("Tulis");
        draft.elements.push(Element {
            id: 10,
            role: "AXTextArea".into(),
            value: "halo Rani".into(),
            ..Default::default()
        });
        let screens = vec![screen("Tulis"), screen("Tulis"), draft];
        assert_eq!(asked(screens, vec![CLICK, sure("halo Rani")]), 2);
    }

    #[test]
    fn private_windows_on_other_screens_stay_private() {
        let w = |id, app: &str, bundle: &str| crate::types::Window {
            id,
            app: app.into(),
            bundle_id: bundle.into(),
            ..Default::default()
        };
        let mut around = Around {
            windows: vec![
                w(1, "Notes", "com.apple.Notes"),
                w(2, "Bitwarden", "com.bitwarden.desktop"),
            ],
            pointed: Some(crate::types::Pointed {
                app: "Bitwarden".into(),
                bundle_id: "com.bitwarden.desktop".into(),
                name: "rahasia".into(),
                screen: 2,
            }),
            ..Default::default()
        };
        Policy::default().hide_private(&mut around);
        assert_eq!(around.windows.len(), 1);
        assert!(around.pointed.is_none());
        // Jendela yang nggak ada di daftar nggak bisa dibaca.
        let plan = vec![vec![Action::Read { window: Some(2) }], vec![done()]];
        let f = batches(vec![screen("Inbox")], plan, true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.history.borrow()[0].contains("no such window"));
    }

    #[test]
    fn small_talk_does_not_drop_the_plan() {
        let f = batches(
            vec![screen("Inbox"), screen("Inbox"), screen("Surat")],
            vec![vec![CLICK, CLICK], vec![done()]],
            true,
        );
        f.says.borrow_mut().push((1, "sip".into()));
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(!f.performed.borrow().is_empty());
        assert!(f.seen.borrow()[1].0.is_empty());
    }

    #[test]
    fn earlier_tasks_are_remembered() {
        let f = batches(
            vec![screen("Timeline")],
            vec![vec![CLICK], vec![done()], vec![CLICK], vec![done()]],
            true,
        );
        let mut memory = Memory::default();
        assert_eq!(talk(&f, "satu", &mut memory), Outcome::Done("beres".into()));
        assert_eq!(talk(&f, "dua", &mut memory), Outcome::Done("beres".into()));
        let seen = f.seen.borrow();
        assert!(seen[0].1.is_empty() && seen[2].1[0].contains("satu"));
        drop(seen);
        // Isinya ikut diingat, bukan cuma judul tugasnya.
        let note = Action::Write {
            text: "Taksaka 09.20".into(),
            title: "Kereta".into(),
            id: None,
            place: String::new(),
            keep: false,
        };
        let f = fake(vec![screen("Timeline")], vec![note, done()], true);
        talk(&f, "cariin kereta", &mut memory);
        let t = memory.trace.take().unwrap();
        assert_eq!(t.made, ["note: Kereta Taksaka 09.20"]);
        let past = crate::recall::Past::new(1, &t).unwrap();
        assert!(past.result.contains("beres") && past.made[0].contains("Taksaka"));
    }

    #[test]
    fn what_the_user_asked_for_is_not_asked_again() {
        let f = fake(vec![screen("Hapus")], vec![CLICK, done()], false);
        let end = talk(&f, "hapus email promo", &mut Memory::default());
        assert_eq!(end, Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.confirms.get()), (1, 0));
        // Disuruhnya di tengah jalan juga dihitung.
        let f = batches(
            vec![screen("Kirim")],
            vec![vec![CLICK], vec![CLICK], vec![done()]],
            false,
        );
        f.says.borrow_mut().push((1, "sekalian kirim".into()));
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.confirms.get()), (1, 0));
    }

    #[test]
    fn thinking_can_start_before_the_task() {
        let f = fake(vec![screen("Inbox")], vec![done()], true);
        let crew = Crew {
            max_steps: 5,
            policy: &Policy::default(),
            desktop: &f,
            model: &f,
            ui: &f,
            cancel: &Cancel::default(),
            book: &crate::recipe::NoBook,
        };
        let head = |plan: Vec<Result<Action, Slip>>| {
            Some(HeadStart {
                obs: screen("Inbox"),
                plan: Box::new(plan.into_iter()),
            })
        };
        let mut memory = Memory::default();
        let end = run("tes", &crew, &mut memory, head(vec![Ok(CLICK)]));
        assert_eq!(end, Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.asked.get()), (1, 1));
        let dead = head(vec![Err(Slip::Fatal("key salah".into()))]);
        let end = run("tes", &crew, &mut memory, dead);
        assert_eq!(end, Outcome::Failed("key salah".into()));
    }

    #[test]
    fn talking_midway_changes_the_plan() {
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![CLICK, CLICK], vec![done()]],
            true,
        );
        f.says.borrow_mut().push((1, "yang kedua aja".into()));
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty(), "rencana lama dibuang");
        assert_eq!(f.seen.borrow()[1].0, ["yang kedua aja"]);

        let f = batches(vec![screen("Inbox")], vec![vec![CLICK; 3]], true);
        f.says.borrow_mut().push((1, "stop".into()));
        assert_eq!(go(&f), Outcome::Stopped);
        assert!(f.performed.borrow().is_empty());
    }

    #[test]
    fn answering_with_another_request_replans() {
        let mut f = batches(vec![screen("Kirim")], vec![vec![CLICK], vec![done()]], true);
        f.instead = Some("ganti jadi jam empat".into());
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
        assert_eq!(f.seen.borrow()[1].0, ["ganti jadi jam empat"]);
    }

    #[test]
    fn simple_goals_never_reach_the_model() {
        let run_goal = |f: &Fake| talk(f, "buka Notes", &mut Memory::default());
        let f = fake(vec![screen("Inbox")], vec![], true);
        assert_eq!(run_goal(&f), Outcome::Done("Notes udah kebuka.".into()));
        assert_eq!(f.asked.get(), 0);
        // App-nya nggak ada, jadi model yang ambil alih.
        let mut f = fake(vec![screen("Inbox")], vec![done()], true);
        f.fail = true;
        assert_eq!(run_goal(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 1);
    }

    #[test]
    fn stops() {
        let mut f = fake(vec![screen("Kirim")], vec![CLICK, done()], true);
        f.cancel_on_confirm = true;
        assert_eq!(go(&f), Outcome::Stopped);
        assert!(f.performed.borrow().is_empty());

        let f = batches(vec![screen("Inbox")], vec![vec![CLICK; 9]], true);
        assert!(matches!(go(&f), Outcome::Failed(_)));
        assert_eq!(f.performed.borrow().len(), 5);

        assert!(matches!(
            go(&fake(vec![screen("Inbox")], vec![], true)),
            Outcome::Failed(_)
        ));
    }
}
