use crate::policy::{Policy, Verdict};
use crate::types::{Action, Cancel, Observation};

pub struct Prompt<'a> {
    pub goal: &'a str,
    pub history: &'a [String],
    pub obs: &'a Observation,
    pub sensitive: bool,
}

pub trait Desktop {
    fn observe(&self, screenshot: bool) -> Result<Observation, String>;
    fn perform(&self, action: &Action, cancel: &Cancel) -> Result<(), String>;
}

pub trait Model {
    /// `Err` di luar = gagal total (jaringan, key). `Err` di dalam = balasan model nggak valid.
    fn next(&self, prompt: &Prompt, cancel: &Cancel) -> Result<Result<Action, String>, String>;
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

pub fn run(
    goal: &str,
    max_steps: usize,
    policy: &Policy,
    desktop: &dyn Desktop,
    model: &dyn Model,
    ui: &dyn Ui,
    cancel: &Cancel,
) -> Outcome {
    let mut history: Vec<String> = Vec::new();
    let mut want_shot = false;
    let mut bad_replies = 0;

    macro_rules! bail_if_cancelled {
        () => {
            if cancel.is_cancelled() {
                return Outcome::Stopped;
            }
        };
    }
    macro_rules! observe {
        ($shot:expr) => {
            match desktop.observe($shot) {
                Ok(o) => o,
                Err(e) => return Outcome::Failed(e),
            }
        };
    }

    for _ in 0..max_steps {
        bail_if_cancelled!();
        // Screenshot baru diambil setelah layar dipastikan bukan layar sensitif.
        let mut obs = observe!(false);
        let mut sensitive = policy.sensitive(&obs);
        if !sensitive && (want_shot || obs.elements.len() < POOR_TREE) {
            obs = observe!(true);
            sensitive = policy.sensitive(&obs);
        }
        want_shot = false;
        if sensitive {
            obs = Observation {
                app: obs.app,
                bundle_id: obs.bundle_id,
                ..Default::default()
            };
        }

        let reply = model.next(
            &Prompt {
                goal,
                history: &history,
                obs: &obs,
                sensitive,
            },
            cancel,
        );
        bail_if_cancelled!();
        let action = match reply {
            Err(e) => return Outcome::Failed(e),
            Ok(Err(e)) => {
                bad_replies += 1;
                if bad_replies >= MAX_BAD_REPLIES {
                    return Outcome::Failed(format!("Balasan model nggak valid: {e}"));
                }
                history.push(format!("invalid reply: {e}"));
                continue;
            }
            Ok(Ok(a)) => a,
        };
        bad_replies = 0;

        match &action {
            Action::Done { summary } => return Outcome::Done(summary.clone()),
            Action::Look {} => {
                want_shot = true;
                history.push("requested a screenshot".into());
                continue;
            }
            Action::Ask { question } => {
                let answer = ui.ask(question, cancel);
                bail_if_cancelled!();
                match answer {
                    Some(a) => {
                        history.push(format!("asked the user {question:?}, they answered {a:?}"))
                    }
                    None => return Outcome::Failed("Nggak ada jawaban, jadi aku berhenti.".into()),
                }
                continue;
            }
            _ => {}
        }

        // Model mikir beberapa detik, jadi cek ulang layarnya sebelum menyentuh apa pun.
        let mut now = observe!(false);
        let mut what = action.describe(&now);
        if !policy.sensitive(&now) && !obs.same_target(&now, &action) {
            history.push(format!(
                "{what}: NOT executed, the screen changed. Re-check it."
            ));
            continue;
        }
        match policy.check(&action, &now) {
            Verdict::Allow => {}
            Verdict::Block(why) => {
                ui.step("blocked", &format!("{what}: {why}"));
                history.push(format!(
                    "{what}: BLOCKED by policy ({why}). Do not work around it."
                ));
                continue;
            }
            Verdict::Confirm(why) => {
                if !ui.confirm(&what, why, cancel) {
                    return if cancel.is_cancelled() {
                        Outcome::Stopped
                    } else {
                        Outcome::Rejected
                    };
                }
                let after = observe!(false);
                if !now.same_target(&after, &action)
                    || matches!(policy.check(&action, &after), Verdict::Block(_))
                {
                    history.push(format!(
                        "{what}: NOT executed, the screen changed during confirmation."
                    ));
                    continue;
                }
                now = after;
                what = action.describe(&now);
            }
        }
        bail_if_cancelled!();
        ui.step(action.kind(), &what);
        match desktop.perform(&action, cancel) {
            Ok(()) => history.push(format!("{what}: executed, verify the result on screen")),
            Err(e) => history.push(format!("{what}: FAILED ({e})")),
        }
    }
    Outcome::Failed(format!(
        "Udah {max_steps} langkah tapi belum selesai, jadi aku berhenti."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Element;
    use std::cell::{Cell, RefCell};

    struct Fake {
        screens: RefCell<Vec<Observation>>, // yang terakhir dipakai terus
        replies: RefCell<Vec<Action>>,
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
            self.performed.borrow_mut().push(a.clone());
            Ok(())
        }
    }
    impl Model for Fake {
        fn next(&self, p: &Prompt, _: &Cancel) -> Result<Result<Action, String>, String> {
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
        Fake {
            screens: RefCell::new(screens),
            replies: RefCell::new(replies),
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
