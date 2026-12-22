use crate::instant::instant;
use crate::lang::t;
use crate::policy::{explain, is_stop, normalize_keys, Policy, Verdict};
use crate::settings::Mode;
use crate::tr;
use crate::types::{Action, Cancel, Observation};
use std::time::Duration;

pub struct Prompt<'a> {
    pub goal: &'a str,
    /// Omongan user di tengah tugas, yang lama di depan.
    pub added: &'a [String],
    /// Tugas sebelumnya di obrolan yang sama.
    pub earlier: &'a [String],
    pub history: &'a [String],
    pub obs: &'a Observation,
    pub sensitive: bool,
}

pub trait Desktop {
    fn observe(&self, screenshot: bool) -> Result<Observation, String>;
    /// Cuma app, jendela, alamat, dan kolom yang aktif. Jauh lebih cepat dari `observe`.
    fn glance(&self) -> Result<Observation, String> {
        self.observe(false)
    }
    /// Balik setelah layarnya tenang, siap dibaca lagi. Isinya hasil yang terukur, misalnya
    /// sejauh apa layarnya bergeser. Boleh kosong.
    fn perform(&self, action: &Action, cancel: &Cancel) -> Result<String, String>;
    /// Semua teks di halaman, termasuk yang belum kelihatan.
    fn read_page(&self) -> Result<String, String> {
        Ok(String::new())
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
    fn ask(&self, question: &str, cancel: &Cancel) -> Option<String>;
    /// Mode terbaru, soalnya user boleh menggantinya di tengah tugas.
    fn mode(&self) -> Option<Mode> {
        None
    }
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
const TICK: Duration = Duration::from_millis(120);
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
    End(Outcome),
}

struct Agent<'a> {
    crew: &'a Crew<'a>,
    /// Aturannya, lengkap dengan semua yang sudah diucapkan user.
    policy: Policy,
    history: Vec<String>,
    added: Vec<String>,
    want_shot: bool,
    want_text: bool,
    /// Layar terakhir yang ditunjukin ke model.
    shown: Option<Observation>,
    /// Teks yang baru diketik, buat dijelaskan waktu Enter-nya minta izin.
    typed: Option<String>,
    /// Aksi pertama dari balasan terakhir, layarnya waktu itu, dan sudah berapa kali diulang.
    last: Option<(String, Observation, u32)>,
}

const MAX_REPEATS: u32 = 2;

pub fn run(goal: &str, crew: &Crew, memory: &mut Memory, head: Option<HeadStart>) -> Outcome {
    let earlier = std::mem::take(&mut memory.earlier);
    let mut agent = Agent {
        crew,
        policy: Policy {
            said: goal.into(),
            ..crew.policy.clone()
        },
        history: vec![],
        added: vec![],
        want_shot: false,
        want_text: false,
        shown: None,
        typed: None,
        last: None,
    };
    let outcome = agent.run(goal, &earlier, head);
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
    memory.earlier = earlier;
    memory.earlier.push(format!("{goal:?} -> {how}"));
    let extra = memory.earlier.len().saturating_sub(REMEMBER);
    memory.earlier.drain(..extra);
    outcome
}

impl Agent<'_> {
    fn run(&mut self, goal: &str, earlier: &[String], mut head: Option<HeadStart>) -> Outcome {
        let cancel = self.crew.cancel;
        let mut left = self.crew.max_steps;
        if let Some(i) = instant(goal) {
            let plan = Box::new(i.actions.into_iter().map(Ok));
            match self.play(plan, None, &mut left) {
                Ok(Next::Go) => return Outcome::Done(i.reply),
                Ok(Next::End(o)) => return o,
                Ok(Next::Replan | Next::Bad(_)) => {}
                Err(e) => return Outcome::Failed(e),
            }
        }
        let mut bad_replies = 0;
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
                    let seen = look(c.desktop, c.policy, c.model.sees(), shot);
                    let (mut obs, sensitive) = match seen {
                        Ok(o) => o,
                        Err(e) => return Outcome::Failed(e),
                    };
                    if std::mem::take(&mut self.want_text) && !sensitive {
                        obs.reading = c.desktop.read_page().ok();
                    }
                    if let Some(old) = self.shown.as_ref().filter(|_| !sensitive) {
                        obs.changes = obs.since(old);
                    }
                    let prompt = Prompt {
                        goal,
                        added: &self.added,
                        earlier,
                        history: &self.history,
                        obs: &obs,
                        sensitive,
                    };
                    let plan = self.crew.model.next(&prompt, cancel);
                    (obs, plan)
                }
            };
            self.shown = Some(obs.clone());
            self.crew.ui.thinking(&obs.app);
            match self.play(plan, Some(&obs), &mut left) {
                Ok(Next::End(o)) => return o,
                Ok(Next::Bad(e)) => {
                    bad_replies += 1;
                    left = left.saturating_sub(1);
                    if bad_replies >= MAX_BAD_REPLIES {
                        return Outcome::Failed(tr!(
                            "Balasan model nggak valid: {e}",
                            "The model sent an invalid reply: {e}"
                        ));
                    }
                    self.note(&format!("invalid reply: {e}"));
                }
                Ok(_) => bad_replies = 0,
                Err(e) => return Outcome::Failed(e),
            }
        }
        Outcome::Failed(tr!(
            "Udah {} langkah tapi belum selesai, jadi aku berhenti.",
            "I stopped after {} steps without finishing.",
            self.crew.max_steps
        ))
    }

    /// Catat omongan user selama kerja. `true` kalau ada yang baru.
    fn overheard(&mut self) -> bool {
        let mut new = false;
        while let Some(t) = self.crew.ui.heard() {
            if is_stop(&t) {
                self.crew.cancel.cancel();
            } else {
                self.note(&format!("the user said while you were working: {t:?}"));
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
        for item in plan {
            // User keburu ngomong hal lain, jadi rencana ini sudah basi.
            let stale = self.overheard();
            if self.crew.cancel.is_cancelled() {
                return Ok(Next::End(Outcome::Stopped));
            }
            if stale || *left == 0 {
                *left = left.saturating_sub(1);
                return Ok(Next::Replan);
            }
            let action = match item {
                Ok(a) => a,
                Err(Slip::Fatal(e)) if played == 0 => return Err(e),
                Err(Slip::Bad(e)) if played == 0 => return Ok(Next::Bad(e)),
                // Yang sebelumnya sudah jalan, jadi lanjut dari layar yang baru.
                Err(_) => return Ok(Next::Replan),
            };
            *left -= 1;
            match &action {
                Action::Done { summary, expect } => {
                    if proven || self.proof(expect)? {
                        return Ok(Next::End(Outcome::Done(summary.clone())));
                    }
                    if self.crew.cancel.is_cancelled() {
                        return Ok(Next::End(Outcome::Stopped));
                    }
                    self.note("done: NOT accepted yet, verify the result on this screen first");
                    return Ok(Next::Replan);
                }
                Action::Look {} => {
                    self.want_shot = true;
                    self.note("requested a screenshot");
                    return Ok(Next::Replan);
                }
                Action::Read {} => {
                    self.want_text = true;
                    self.note("requested the full text");
                    return Ok(Next::Replan);
                }
                Action::Ask { question } => {
                    let answer = self.crew.ui.ask(question, self.crew.cancel);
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
                    self.note(&format!("asked the user {question:?}, they answered {a:?}"));
                    self.policy.said += &format!("\n{a}");
                    return Ok(Next::Replan);
                }
                _ => {}
            }
            let screen = match self.step(&action, before.as_ref(), played > 0)? {
                Ok(screen) => screen,
                Err(next) => return Ok(next),
            };
            proven &= checks_itself(&action);
            // Ke app lain cuma boleh lewat aksi yang memang membukanya.
            before = match action {
                Action::OpenApp { .. } | Action::OpenUrl { .. } => None,
                _ if played == 0 => before.or(screen),
                _ => before,
            };
            played += 1;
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
        self.await_text(expect, false, PROOF)
    }

    fn await_text(&self, text: &str, gone: bool, tries: u32) -> Result<bool, String> {
        for n in 0..tries {
            let now = self.crew.desktop.observe(false)?;
            if self.policy.sensitive(&now) || self.crew.cancel.is_cancelled() {
                return Ok(false);
            }
            if now.shows(text) != gone {
                return Ok(true);
            }
            if n + 1 < tries {
                std::thread::sleep(TICK);
            }
        }
        Ok(false)
    }

    /// Omongan user yang masuk di tengah tugas.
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
            Action::TypeText { id: None, .. }
            | Action::PressKey { .. }
            | Action::Menu { .. }
            | Action::ScrollTo { .. }
            | Action::HoverAt { .. }
            | Action::Scroll { id: None, .. } => self.crew.desktop.glance(),
            _ => self.crew.desktop.observe(false),
        }
    }

    /// Baca layar sampai targetnya ada. Aksi lanjutan sering lebih cepat dari app-nya.
    fn wait_for(&self, action: &Action, follow_up: bool) -> Result<(Observation, Action), String> {
        let mut now = self.read(action)?;
        // Langkah pertama direncanakan dari layar yang sudah kelihatan, jadi nggak usah lama ditunggu.
        for _ in 0..if follow_up { PATIENCE } else { 3 } {
            let ready = match action {
                Action::ClickText { label, .. } => now.named(label).is_some(),
                Action::TypeText { id: None, .. } if follow_up => now.focus.is_some(),
                _ => true,
            };
            if ready || self.crew.cancel.is_cancelled() || self.policy.sensitive(&now) {
                break;
            }
            std::thread::sleep(TICK);
            now = self.read(action)?;
        }
        let action = match action {
            Action::ClickText { label, how } => match now.named(label) {
                Some(e) => Action::Click {
                    id: e.id,
                    how: *how,
                },
                None => action.clone(),
            },
            a => a.clone(),
        };
        Ok((now, action))
    }

    /// Satu aksi, dengan layar dicek ulang tepat sebelum disentuh.
    fn step(
        &mut self,
        planned: &Action,
        before: Option<&Observation>,
        follow_up: bool,
    ) -> Result<Result<Option<Observation>, Next>, String> {
        // Model mikir beberapa detik, jadi cek ulang layarnya sebelum menyentuh apa pun.
        let (now, mut action) = self.wait_for(planned, follow_up)?;
        if self.crew.cancel.is_cancelled() {
            return Ok(Err(Next::End(Outcome::Stopped)));
        }
        let mut what = action.describe(&now);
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
        if let Some(b) = before.filter(|_| !follow_up) {
            let times = match &self.last {
                Some((w, o, n)) if *w == what && o.looks_like(b) => n + 1,
                _ => 0,
            };
            if times >= MAX_REPEATS {
                self.note(&format!(
                    "{what}: NOT executed. You already did this {times} times and nothing on the \
                     screen changed. Try a different way, or call `done` and tell the user."
                ));
                return Ok(Err(Next::Replan));
            }
            self.last = Some((what.clone(), b.clone(), times));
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
                if matches!(action, Action::ClickText { .. }) {
                    self.note(&format!("{what}: NOT executed, no such element on screen."));
                } else {
                    self.crew
                        .ui
                        .step("blocked", &format!("{what}: {}", explain(why)));
                    self.note(&format!(
                        "{what}: BLOCKED by policy ({why}). Do not work around it."
                    ));
                }
                return Ok(Err(Next::Replan));
            }
            Verdict::Confirm(why) => {
                self.crew.desktop.show_target(&action);
                match self.crew.ui.confirm(&what, explain(why), self.crew.cancel) {
                    _ if self.crew.cancel.is_cancelled() => {
                        return Ok(Err(Next::End(Outcome::Stopped)))
                    }
                    Answer::Yes => {}
                    Answer::No => return Ok(Err(Next::End(Outcome::Rejected))),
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
        if point(&action).is_some() {
            // Hasil klik di gambar cuma bisa dinilai dari gambar berikutnya.
            self.want_shot = true;
        }
        if let Action::WaitFor { text, gone } = &action {
            let ok = self.await_text(text, *gone, 80)?;
            let how = if ok { "it did" } else { "NOT within 10 s" };
            self.note(&format!("{what}: {how}"));
            return Ok(if ok { Ok(Some(now)) } else { Err(Next::Replan) });
        }
        match self.crew.desktop.perform(&action, self.crew.cancel) {
            Ok(effect) => {
                self.typed = match &action {
                    Action::TypeText { text, .. } => Some(text.clone()),
                    _ => None,
                };
                self.note(&match effect.is_empty() {
                    true => format!("{what}: executed, verify the result on screen"),
                    false => format!("{what}: executed, {effect}"),
                });
                Ok(Ok((!no_screen(&action)).then_some(now)))
            }
            Err(e) => {
                self.note(&format!("{what}: FAILED ({e})"));
                Ok(Err(Next::Replan))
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
    if !sensitive && sees && (want_shot || obs.elements.len() < POOR_TREE) {
        obs = desktop.observe(true)?;
        sensitive = policy.sensitive(&obs);
    }
    if sensitive {
        obs = Observation {
            app: obs.app,
            bundle_id: obs.bundle_id,
            ..Default::default()
        };
    }
    Ok((obs, sensitive))
}

/// Nggak tergantung apa yang lagi tampil di layar.
fn no_screen(a: &Action) -> bool {
    matches!(
        a,
        Action::OpenApp { .. }
            | Action::OpenUrl { .. }
            | Action::Volume { .. }
            | Action::Wait { .. }
            | Action::WaitFor { .. }
    )
}

/// Berhasil nggaknya sudah ketahuan waktu dijalankan. Klik dan Enter hasilnya harus dilihat dulu.
fn checks_itself(a: &Action) -> bool {
    match a {
        Action::PressKey { keys, .. } => normalize_keys(keys) != "return",
        Action::TypeText { text, .. } => !text.contains('\n'),
        a => matches!(
            a,
            Action::OpenApp { .. }
                | Action::OpenUrl { .. }
                | Action::Scroll { .. }
                | Action::ScrollTo { .. }
                | Action::SetValue { .. }
                | Action::WaitFor { .. }
                | Action::Hover { .. }
                | Action::Volume { .. }
                | Action::Wait { .. }
        ),
    }
}

fn point(a: &Action) -> Option<(f64, f64)> {
    match a {
        Action::ClickAt { x, y, .. }
        | Action::HoverAt { x, y }
        | Action::Drag { x2: x, y2: y, .. } => Some((*x, *y)),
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
    }
    impl Desktop for Fake {
        fn observe(&self, shot: bool) -> Result<Observation, String> {
            if shot {
                self.shots.set(self.shots.get() + 1);
            }
            let mut s = self.screens.borrow_mut();
            Ok(if s.len() > 1 {
                s.remove(0)
            } else {
                s[0].clone()
            })
        }
        fn perform(&self, a: &Action, _: &Cancel) -> Result<String, String> {
            if self.fail {
                return Err("nggak ada".into());
            }
            self.performed.borrow_mut().push(a.clone());
            Ok(String::new())
        }
    }
    impl Model for Fake {
        fn next<'a>(&'a self, p: &Prompt, _: &'a Cancel) -> Plan<'a> {
            self.asked.set(self.asked.get() + 1);
            self.seen
                .borrow_mut()
                .push((p.added.to_vec(), p.earlier.to_vec()));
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
        fn ask(&self, _: &str, _: &Cancel) -> Option<String> {
            Some("biru".into())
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
        }
    }
    fn talk(f: &Fake, goal: &str, memory: &mut Memory) -> Outcome {
        let crew = Crew {
            max_steps: 5,
            policy: &Policy::default(),
            desktop: f,
            model: f,
            ui: f,
            cancel: &Cancel::default(),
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
        let f = fake(vec![s], vec![CLICK, Action::Look {}, done()], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
        assert_eq!(f.shots.get(), 0);
    }

    fn typing(text: &str) -> Action {
        Action::TypeText {
            text: text.into(),
            id: None,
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
