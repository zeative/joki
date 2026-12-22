use crate::instant::instant;
use crate::policy::{is_stop, normalize_keys, Policy, Verdict, BLIND};
use crate::types::{Action, Cancel, Observation};
use std::collections::HashSet;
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
    /// Balik setelah layarnya tenang, siap dibaca lagi.
    fn perform(&self, action: &Action, cancel: &Cancel) -> Result<(), String>;
    /// Tandai targetnya di layar, dipanggil sebelum minta izin dan sebelum menyentuh.
    fn show_target(&self, _action: &Action) {}
    /// Nama elemen di titik itu, dalam koordinat 0..1000 jendela aktif.
    fn label_at(&self, _x: f64, _y: f64) -> Option<String> {
        None
    }
}

/// `Err` di luar = gagal total (jaringan, key). `Err` di dalam = balasan model nggak valid.
pub type Reply = Result<Result<Vec<Action>, String>, String>;

pub trait Model {
    /// Satu atau beberapa aksi buat dijalankan berurutan.
    fn next(&self, prompt: &Prompt, cancel: &Cancel) -> Reply;
    /// Bisa lihat gambar. Kalau nggak, screenshot nggak perlu diambil.
    fn sees(&self) -> bool {
        true
    }
}

pub trait Ui {
    /// `kind` dari `Action::kind`, atau `blocked`.
    fn step(&self, kind: &str, text: &str);
    fn confirm(&self, what: &str, why: &str, cancel: &Cancel) -> Answer;
    fn ask(&self, question: &str, cancel: &Cancel) -> Option<String>;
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
    earlier: Vec<String>,
    /// App yang tombol tanpa namanya sudah diizinkan user.
    trusted: HashSet<String>,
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

/// Kenapa satu rangkaian aksi berhenti.
enum Next {
    /// Lanjut ke aksi berikutnya.
    Go,
    /// Layarnya nggak sesuai rencana. Tanya model lagi.
    Replan,
    End(Outcome),
}

struct Agent<'a> {
    crew: &'a Crew<'a>,
    memory: &'a mut Memory,
    history: Vec<String>,
    added: Vec<String>,
    want_shot: bool,
    /// Teks yang baru diketik, buat dijelaskan waktu Enter-nya minta izin.
    typed: Option<String>,
}

pub fn run(goal: &str, crew: &Crew, memory: &mut Memory) -> Outcome {
    let earlier = std::mem::take(&mut memory.earlier);
    let mut agent = Agent {
        crew,
        memory,
        history: vec![],
        added: vec![],
        want_shot: false,
        typed: None,
    };
    let outcome = agent.run(goal, &earlier);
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
    fn run(&mut self, goal: &str, earlier: &[String]) -> Outcome {
        if let Some(i) = instant(goal) {
            match self.play(&i.actions, None) {
                Ok(Next::Go) => return Outcome::Done(i.reply),
                Ok(Next::Replan) => {}
                Ok(Next::End(o)) => return o,
                Err(e) => return Outcome::Failed(e),
            }
        }
        let cancel = self.crew.cancel;
        let mut left = self.crew.max_steps;
        let mut bad_replies = 0;
        while left > 0 {
            self.overheard();
            if cancel.is_cancelled() {
                return Outcome::Stopped;
            }
            let (obs, sensitive) = match self.look() {
                Ok(o) => o,
                Err(e) => return Outcome::Failed(e),
            };
            let prompt = Prompt {
                goal,
                added: &self.added,
                earlier,
                history: &self.history,
                obs: &obs,
                sensitive,
            };
            let reply = self.crew.model.next(&prompt, cancel);
            // User keburu ngomong hal lain, jadi rencana ini sudah basi.
            let stale = self.overheard();
            if cancel.is_cancelled() {
                return Outcome::Stopped;
            }
            let actions = match reply {
                Err(e) => return Outcome::Failed(e),
                Ok(_) if stale => {
                    left -= 1;
                    continue;
                }
                Ok(Err(e)) => {
                    bad_replies += 1;
                    if bad_replies >= MAX_BAD_REPLIES {
                        return Outcome::Failed(format!("Balasan model nggak valid: {e}"));
                    }
                    self.note(&format!("invalid reply: {e}"));
                    left -= 1;
                    continue;
                }
                Ok(Ok(a)) => a,
            };
            bad_replies = 0;
            let actions = &actions[..actions.len().min(left)];
            left -= actions.len().max(1);
            match self.play(actions, Some(&obs)) {
                Ok(Next::End(o)) => return o,
                Ok(_) => {}
                Err(e) => return Outcome::Failed(e),
            }
        }
        Outcome::Failed(format!(
            "Udah {} langkah tapi belum selesai, jadi aku berhenti.",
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
                self.added.push(t);
            }
            new = true;
        }
        new
    }

    /// Layar buat ditunjukin ke model, plus apakah isinya disembunyikan.
    fn look(&mut self) -> Result<(Observation, bool), String> {
        // Screenshot baru diambil setelah layar dipastikan bukan layar sensitif.
        let mut obs = self.crew.desktop.observe(false)?;
        let mut sensitive = self.crew.policy.sensitive(&obs);
        let blurry = self.want_shot || obs.elements.len() < POOR_TREE;
        if !sensitive && blurry && self.crew.model.sees() {
            obs = self.crew.desktop.observe(true)?;
            sensitive = self.crew.policy.sensitive(&obs);
        }
        self.want_shot = false;
        if sensitive {
            obs = Observation {
                app: obs.app,
                bundle_id: obs.bundle_id,
                ..Default::default()
            };
        }
        Ok((obs, sensitive))
    }

    /// Jalankan serangkaian aksi. `seen` = layar yang dilihat model waktu merencanakannya.
    fn play(&mut self, actions: &[Action], seen: Option<&Observation>) -> Result<Next, String> {
        let mut before = seen.cloned();
        for (i, action) in actions.iter().enumerate() {
            let changed = i > 0 && self.overheard();
            if self.crew.cancel.is_cancelled() {
                return Ok(Next::End(Outcome::Stopped));
            }
            if changed {
                return Ok(Next::Replan);
            }
            match action {
                Action::Done { summary } => {
                    // Aksi ini sudah dicek waktu dijalankan. Klik dan Enter hasilnya harus dilihat dulu.
                    let proven = |a: &Action| match a {
                        Action::PressKey { keys, .. } => normalize_keys(keys) != "return",
                        Action::TypeText { text } => !text.contains('\n'),
                        a => matches!(
                            a,
                            Action::OpenApp { .. }
                                | Action::OpenUrl { .. }
                                | Action::Scroll { .. }
                                | Action::Hover { .. }
                                | Action::Volume { .. }
                                | Action::Wait { .. }
                        ),
                    };
                    if actions[..i].iter().all(proven) {
                        return Ok(Next::End(Outcome::Done(summary.clone())));
                    }
                    self.note("done: NOT accepted yet, verify the result on this screen first");
                    return Ok(Next::Replan);
                }
                Action::Look {} => {
                    self.want_shot = true;
                    self.note("requested a screenshot");
                    return Ok(Next::Replan);
                }
                Action::Ask { question } => {
                    let answer = self.crew.ui.ask(question, self.crew.cancel);
                    if self.crew.cancel.is_cancelled() {
                        return Ok(Next::End(Outcome::Stopped));
                    }
                    let Some(a) = answer else {
                        let why = "Nggak ada jawaban, jadi aku berhenti.";
                        return Ok(Next::End(Outcome::Failed(why.into())));
                    };
                    self.note(&format!("asked the user {question:?}, they answered {a:?}"));
                    return Ok(Next::Replan);
                }
                _ => {}
            }
            let screen = match self.step(action, before.as_ref(), i > 0)? {
                Ok(screen) => screen,
                Err(next) => return Ok(next),
            };
            // Ke app lain cuma boleh lewat aksi yang memang membukanya.
            before = match action {
                Action::OpenApp { .. } | Action::OpenUrl { .. } => None,
                _ if i == 0 => before.or(Some(screen)),
                _ => before,
            };
        }
        Ok(Next::Go)
    }

    fn note(&mut self, s: &str) {
        self.history.push(s.into());
    }

    /// Baca layar sampai targetnya ada. Aksi lanjutan sering lebih cepat dari app-nya.
    fn wait_for(&self, action: &Action, follow_up: bool) -> Result<(Observation, Action), String> {
        let mut now = self.crew.desktop.observe(false)?;
        for _ in 0..PATIENCE {
            let ready = match action {
                Action::ClickText { label, .. } => now.named(label).is_some(),
                Action::TypeText { .. } if follow_up => now.focus.is_some(),
                _ => true,
            };
            if ready || self.crew.cancel.is_cancelled() || self.crew.policy.sensitive(&now) {
                break;
            }
            std::thread::sleep(TICK);
            now = self.crew.desktop.observe(false)?;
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
    ) -> Result<Result<Observation, Next>, String> {
        // Model mikir beberapa detik, jadi cek ulang layarnya sebelum menyentuh apa pun.
        let (mut now, action) = self.wait_for(planned, follow_up)?;
        if self.crew.cancel.is_cancelled() {
            return Ok(Err(Next::End(Outcome::Stopped)));
        }
        let mut what = action.describe(&now);
        if let (Action::PressKey { keys, .. }, Some(t)) = (&action, &self.typed) {
            if normalize_keys(keys) == "return" {
                what = format!("Tekan Enter buat “{t}” di {}", now.app);
            }
        }
        let sensitive = self.crew.policy.sensitive(&now);
        if let Some(b) = before.filter(|_| !sensitive) {
            let same = match &action {
                // Rangkaian boleh pindah fokus dan jendela, asal app-nya tetap.
                Action::TypeText { .. } | Action::PressKey { .. } | Action::Scroll { .. }
                    if follow_up =>
                {
                    b.bundle_id == now.bundle_id
                }
                _ if matches!(planned, Action::ClickText { .. }) => b.bundle_id == now.bundle_id,
                _ => b.same_target(&now, &action),
            };
            if !same {
                self.note(&format!(
                    "{what}: NOT executed, the screen changed. Re-check it."
                ));
                return Ok(Err(Next::Replan));
            }
        }

        let mut verdict = self.crew.policy.check(&action, &now);
        if let (Verdict::Confirm(_), Some((x, y))) = (&verdict, point(&action)) {
            // Titik di gambar tetap dicek nama tombolnya, kalau app-nya mau ngasih tahu.
            let label = self.crew.desktop.label_at(x, y).unwrap_or_default();
            if let Some(why) = self.crew.policy.risk(&label, &now) {
                what = format!("Klik “{label}” di {}", now.app);
                verdict = Verdict::Confirm(why);
            }
        }
        if verdict == Verdict::Confirm(BLIND) && self.memory.trusted.contains(&now.bundle_id) {
            verdict = Verdict::Allow;
        }
        match verdict {
            Verdict::Allow => {}
            Verdict::Block(why) => {
                if matches!(action, Action::ClickText { .. }) {
                    self.note(&format!("{what}: NOT executed, no such element on screen."));
                } else {
                    self.crew.ui.step("blocked", &format!("{what}: {why}"));
                    self.note(&format!(
                        "{what}: BLOCKED by policy ({why}). Do not work around it."
                    ));
                }
                return Ok(Err(Next::Replan));
            }
            Verdict::Confirm(why) => {
                self.crew.desktop.show_target(&action);
                match self.crew.ui.confirm(&what, why, self.crew.cancel) {
                    _ if self.crew.cancel.is_cancelled() => {
                        return Ok(Err(Next::End(Outcome::Stopped)))
                    }
                    Answer::Yes => {}
                    Answer::No => return Ok(Err(Next::End(Outcome::Rejected))),
                    Answer::Instead(said) => {
                        self.note(&format!(
                            "{what}: NOT executed, the user did not approve and said {said:?}"
                        ));
                        self.added.push(said);
                        return Ok(Err(Next::Replan));
                    }
                }
                let after = self.crew.desktop.observe(false)?;
                if !now.same_target(&after, &action)
                    || matches!(self.crew.policy.check(&action, &after), Verdict::Block(_))
                {
                    self.note(&format!(
                        "{what}: NOT executed, the screen changed during confirmation."
                    ));
                    return Ok(Err(Next::Replan));
                }
                if why == BLIND {
                    self.memory.trusted.insert(after.bundle_id.clone());
                }
                now = after;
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
        match self.crew.desktop.perform(&action, self.crew.cancel) {
            Ok(()) => {
                self.typed = match &action {
                    Action::TypeText { text } => Some(text.clone()),
                    _ => None,
                };
                self.note(&format!("{what}: executed, verify the result on screen"));
                Ok(Ok(now))
            }
            Err(e) => {
                self.note(&format!("{what}: FAILED ({e})"));
                Ok(Err(Next::Replan))
            }
        }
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
        fn perform(&self, a: &Action, _: &Cancel) -> Result<(), String> {
            if self.fail {
                return Err("nggak ada".into());
            }
            self.performed.borrow_mut().push(a.clone());
            Ok(())
        }
    }
    impl Model for Fake {
        fn next(&self, p: &Prompt, _: &Cancel) -> Reply {
            self.asked.set(self.asked.get() + 1);
            self.seen
                .borrow_mut()
                .push((p.added.to_vec(), p.earlier.to_vec()));
            assert!(!p.sensitive || (p.obs.elements.is_empty() && p.obs.screenshot.is_none()));
            let mut r = self.replies.borrow_mut();
            Ok(if r.is_empty() {
                Err("kosong".into())
            } else {
                Ok(r.remove(0))
            })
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
        run(goal, &crew, memory)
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
        Action::TypeText { text: text.into() }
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

    #[test]
    fn freehand_is_asked_once_per_app() {
        let p = Action::ClickAt {
            x: 1.,
            y: 1.,
            how: Default::default(),
        };
        let f = batches(
            vec![screen("Timeline")],
            vec![vec![p.clone(), p.clone()], vec![p], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.confirms.get()), (3, 1));
    }

    #[test]
    fn trust_lasts_for_the_whole_conversation() {
        let p = Action::ClickAt {
            x: 1.,
            y: 1.,
            how: Default::default(),
        };
        let f = batches(
            vec![screen("Timeline")],
            vec![vec![p.clone()], vec![done()], vec![p], vec![done()]],
            true,
        );
        let mut memory = Memory::default();
        assert_eq!(talk(&f, "satu", &mut memory), Outcome::Done("beres".into()));
        assert_eq!(talk(&f, "dua", &mut memory), Outcome::Done("beres".into()));
        assert_eq!(f.confirms.get(), 1);
        let seen = f.seen.borrow();
        assert!(
            seen[0].1.is_empty() && seen[2].1[0].contains("satu"),
            "ingat tugas sebelumnya"
        );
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

        let f = fake(vec![screen("Inbox")], vec![CLICK; 9], true);
        assert!(matches!(go(&f), Outcome::Failed(_)));
        assert_eq!(f.performed.borrow().len(), 5);

        assert!(matches!(
            go(&fake(vec![screen("Inbox")], vec![], true)),
            Outcome::Failed(_)
        ));
    }
}
