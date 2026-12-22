use crate::instant::instant;
use crate::policy::{Policy, Verdict, FREEHAND};
use crate::types::{Action, Cancel, Observation};
use std::collections::HashSet;
use std::time::Duration;

pub struct Prompt<'a> {
    pub goal: &'a str,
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
}

pub trait Ui {
    /// `kind` dari `Action::kind`, atau `blocked`.
    fn step(&self, kind: &str, text: &str);
    fn confirm(&self, what: &str, why: &str, cancel: &Cancel) -> bool;
    fn ask(&self, question: &str, cancel: &Cancel) -> Option<String>;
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
    policy: &'a Policy,
    desktop: &'a dyn Desktop,
    ui: &'a dyn Ui,
    cancel: &'a Cancel,
    history: Vec<String>,
    /// App yang boleh diklik bebas selama tugas ini.
    freehand: HashSet<String>,
    want_shot: bool,
}

pub fn run(
    goal: &str,
    max_steps: usize,
    policy: &Policy,
    desktop: &dyn Desktop,
    model: &dyn Model,
    ui: &dyn Ui,
    cancel: &Cancel,
) -> Outcome {
    let mut agent = Agent {
        policy,
        desktop,
        ui,
        cancel,
        history: vec![],
        freehand: HashSet::new(),
        want_shot: false,
    };
    if let Some(i) = instant(goal) {
        match agent.play(&i.actions, None) {
            Ok(Next::Go) => return Outcome::Done(i.reply),
            Ok(Next::Replan) => {}
            Ok(Next::End(o)) => return o,
            Err(e) => return Outcome::Failed(e),
        }
    }
    let mut left = max_steps;
    let mut bad_replies = 0;
    while left > 0 {
        if cancel.is_cancelled() {
            return Outcome::Stopped;
        }
        let (obs, sensitive) = match agent.look() {
            Ok(o) => o,
            Err(e) => return Outcome::Failed(e),
        };
        let reply = model.next(
            &Prompt {
                goal,
                history: &agent.history,
                obs: &obs,
                sensitive,
            },
            cancel,
        );
        if cancel.is_cancelled() {
            return Outcome::Stopped;
        }
        let actions = match reply {
            Err(e) => return Outcome::Failed(e),
            Ok(Err(e)) => {
                bad_replies += 1;
                if bad_replies >= MAX_BAD_REPLIES {
                    return Outcome::Failed(format!("Balasan model nggak valid: {e}"));
                }
                agent.history.push(format!("invalid reply: {e}"));
                left -= 1;
                continue;
            }
            Ok(Ok(a)) => a,
        };
        bad_replies = 0;
        let actions = &actions[..actions.len().min(left)];
        left -= actions.len().max(1);
        match agent.play(actions, Some(&obs)) {
            Ok(Next::End(o)) => return o,
            Ok(_) => {}
            Err(e) => return Outcome::Failed(e),
        }
    }
    Outcome::Failed(format!(
        "Udah {max_steps} langkah tapi belum selesai, jadi aku berhenti."
    ))
}

impl Agent<'_> {
    /// Layar buat ditunjukin ke model, plus apakah isinya disembunyikan.
    fn look(&mut self) -> Result<(Observation, bool), String> {
        // Screenshot baru diambil setelah layar dipastikan bukan layar sensitif.
        let mut obs = self.desktop.observe(false)?;
        let mut sensitive = self.policy.sensitive(&obs);
        if !sensitive && (self.want_shot || obs.elements.len() < POOR_TREE) {
            obs = self.desktop.observe(true)?;
            sensitive = self.policy.sensitive(&obs);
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
            if self.cancel.is_cancelled() {
                return Ok(Next::End(Outcome::Stopped));
            }
            match action {
                Action::Done { summary } => {
                    // Membuka app sudah dicek sendiri. Selain itu, hasilnya harus dilihat dulu.
                    let proven = |a: &Action| matches!(a, Action::OpenApp { .. });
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
                    let answer = self.ui.ask(question, self.cancel);
                    if self.cancel.is_cancelled() {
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
        let mut now = self.desktop.observe(false)?;
        for _ in 0..PATIENCE {
            let ready = match action {
                Action::ClickText { label } => now.named(label).is_some(),
                Action::TypeText { .. } if follow_up => now.focus.is_some(),
                _ => true,
            };
            if ready || self.cancel.is_cancelled() || self.policy.sensitive(&now) {
                break;
            }
            std::thread::sleep(TICK);
            now = self.desktop.observe(false)?;
        }
        let action = match action {
            Action::ClickText { label } => match now.named(label) {
                Some(e) => Action::Click { id: e.id },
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
        if self.cancel.is_cancelled() {
            return Ok(Err(Next::End(Outcome::Stopped)));
        }
        let mut what = action.describe(&now);
        let sensitive = self.policy.sensitive(&now);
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

        let mut verdict = self.policy.check(&action, &now);
        if let (Verdict::Confirm(_), Some((x, y))) = (&verdict, point(&action)) {
            // Titik di gambar tetap dicek nama tombolnya, kalau app-nya mau ngasih tahu.
            let label = self.desktop.label_at(x, y).unwrap_or_default();
            if let Some(why) = self.policy.risk(&label) {
                what = format!("Klik “{label}” di {}", now.app);
                verdict = Verdict::Confirm(why);
            } else if self.freehand.contains(&now.bundle_id) {
                verdict = Verdict::Allow;
            }
        }
        match verdict {
            Verdict::Allow => {}
            Verdict::Block(why) => {
                if matches!(action, Action::ClickText { .. }) {
                    self.note(&format!("{what}: NOT executed, no such element on screen."));
                } else {
                    self.ui.step("blocked", &format!("{what}: {why}"));
                    self.note(&format!(
                        "{what}: BLOCKED by policy ({why}). Do not work around it."
                    ));
                }
                return Ok(Err(Next::Replan));
            }
            Verdict::Confirm(why) => {
                self.desktop.show_target(&action);
                if !self.ui.confirm(&what, why, self.cancel) {
                    return Ok(Err(Next::End(if self.cancel.is_cancelled() {
                        Outcome::Stopped
                    } else {
                        Outcome::Rejected
                    })));
                }
                let after = self.desktop.observe(false)?;
                if !now.same_target(&after, &action)
                    || matches!(self.policy.check(&action, &after), Verdict::Block(_))
                {
                    self.note(&format!(
                        "{what}: NOT executed, the screen changed during confirmation."
                    ));
                    return Ok(Err(Next::Replan));
                }
                if why == FREEHAND {
                    self.freehand.insert(after.bundle_id.clone());
                }
                now = after;
            }
        }
        if self.cancel.is_cancelled() {
            return Ok(Err(Next::End(Outcome::Stopped)));
        }
        self.desktop.show_target(&action);
        self.ui.step(action.kind(), &what);
        if point(&action).is_some() {
            // Hasil klik di gambar cuma bisa dinilai dari gambar berikutnya.
            self.want_shot = true;
        }
        match self.desktop.perform(&action, self.cancel) {
            Ok(()) => {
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
        Action::ClickAt { x, y, .. } | Action::Drag { x2: x, y2: y, .. } => Some((*x, *y)),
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
        fn confirm(&self, _: &str, _: &str, c: &Cancel) -> bool {
            self.confirms.set(self.confirms.get() + 1);
            if self.cancel_on_confirm {
                c.cancel();
            }
            self.approve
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
        }
    }
    fn go(f: &Fake) -> Outcome {
        run("tes", 5, &Policy::default(), f, f, f, &Cancel::default())
    }
    const CLICK: Action = Action::Click { id: 0 };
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
    fn simple_goals_never_reach_the_model() {
        let run_goal = |f: &Fake| {
            run(
                "buka Notes",
                5,
                &Policy::default(),
                f,
                f,
                f,
                &Cancel::default(),
            )
        };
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
