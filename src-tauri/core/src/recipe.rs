//! Recipe: a task that succeeded once, saved so it can be repeated without asking the model. Only
//! what is certain to be the same every time is saved. If there is any doubt, it is not saved.

use crate::policy::{host, words};
use crate::types::{Action, Element, Observation};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    /// The command, without capital letters and punctuation.
    pub goal: String,
    /// The app and site where it starts. Empty if the first step opens something.
    pub app: String,
    pub site: String,
    pub steps: Vec<Action>,
    pub reply: String,
    pub losses: u32,
}

/// Where recipes are stored.
pub trait Book {
    fn find(&self, _goal: &str) -> Option<Recipe> {
        None
    }
    fn save(&self, _recipe: Recipe) {}
    /// The recipe no longer matches the screen.
    fn failed(&self, _goal: &str) {}
    /// Lessons from earlier tasks that apply at this place.
    fn learned(&self, _place: &str, _goal: &str) -> Vec<crate::lessons::Lesson> {
        vec![]
    }
    /// What is known about the user, for this command.
    fn about(&self, _goal: &str) -> Vec<String> {
        vec![]
    }
    /// The user taught something, to be used from now on.
    fn teach(&self, _place: &str, _lesson: &str) {}
}

/// Stores nothing.
pub struct NoBook;
impl Book for NoBook {}

pub fn plain(goal: &str) -> String {
    words(goal).join(" ")
}

/// A command whose meaning depends on the conversation or the situation, so it cannot be repeated
/// verbatim.
fn depends(goal: &str) -> bool {
    const VAGUE: &[&str] = &[
        "itu", "ini", "tadi", "lagi", "tersebut", "dia", "nya", "lanjut", "lanjutin", "sama",
        "terakhir", "terbaru", "pertama", "kedua", "ketiga", "atasnya", "bawahnya", "sana", "sini",
        "that", "this", "it", "again", "same", "latest", "last", "newest", "first", "second",
        "them", "there", "here", "continue",
    ];
    words(goal).iter().any(|w| VAGUE.contains(&w.as_str()))
}

/// A step that does not depend on the element number or the screen content at that time. `None` if
/// there is none.
fn portable(a: &Action, now: &Observation, goal: &str) -> Option<Action> {
    let asked = |s: &str| {
        let s = plain(s);
        !s.is_empty() && format!(" {goal} ").contains(&format!(" {s} "))
    };
    // Buttons and menus are always there. Chat rows and news headlines are different tomorrow.
    let lasting = |e: &Element| {
        const FIXED: &[&str] = &[
            "AXButton",
            "AXMenuButton",
            "AXPopUpButton",
            "AXMenuItem",
            "AXMenuBarItem",
            "AXTab",
            "AXCheckBox",
            "AXRadioButton",
            "AXTextField",
            "AXTextArea",
            "AXSearchField",
            "AXComboBox",
        ];
        let named = !e.label.is_empty() && !now.is_vague(e);
        named && (FIXED.contains(&e.role.as_str()) || asked(&e.label))
    };
    match a {
        Action::Click { id, how } => {
            let e = now.element(*id).filter(|e| lasting(e))?;
            Some(Action::ClickText {
                label: e.label.clone(),
                how: *how,
            })
        }
        Action::TypeText {
            text, id, replace, ..
        } => {
            let into = match id {
                Some(id) => now.element(*id).filter(|e| lasting(e))?.label.clone(),
                None => String::new(),
            };
            asked(text).then(|| Action::TypeText {
                text: text.clone(),
                replace: *replace,
                id: None,
                into,
            })
        }
        Action::Scroll { id: None, .. }
        | Action::ScrollTo { .. }
        | Action::PressKey { .. }
        | Action::Menu { .. }
        | Action::Volume { .. }
        | Action::OpenApp { .. }
        | Action::OpenUrl { .. }
        | Action::Wait { .. }
        | Action::WaitFor { .. } => Some(a.clone()),
        _ => None,
    }
}

/// Collects the recipe while the task runs.
#[derive(Default)]
pub struct Cook {
    goal: String,
    start: Option<(String, String)>,
    steps: Vec<Action>,
    /// Something went off target, so it is not worth saving.
    spoiled: bool,
}

impl Cook {
    pub fn new(goal: &str) -> Self {
        Self {
            goal: plain(goal),
            spoiled: depends(goal),
            ..Default::default()
        }
    }

    pub fn spoil(&mut self) {
        self.spoiled = true;
    }

    pub fn add(&mut self, a: &Action, now: &Observation) {
        if self.start.is_none() {
            let opens = matches!(a, Action::OpenApp { .. } | Action::OpenUrl { .. });
            self.start = Some(match opens {
                true => Default::default(),
                false => (now.bundle_id.clone(), site(now)),
            });
        }
        match portable(a, now, &self.goal) {
            Some(a) => self.steps.push(a),
            None => self.spoiled = true,
        }
    }

    /// The recipe, if it is worth repeating.
    pub fn finish(self, reply: &str) -> Option<Recipe> {
        let short = reply.split_whitespace().count() <= 5;
        // An answer that contains numbers is almost certainly different tomorrow.
        let fixed = short && !reply.contains(|c: char| c.is_ascii_digit());
        let (app, site) = self.start?;
        (!self.spoiled && fixed && !self.steps.is_empty()).then(|| Recipe {
            goal: self.goal,
            app,
            site,
            steps: self.steps,
            reply: reply.into(),
            losses: 0,
        })
    }
}

fn site(o: &Observation) -> String {
    let url = o.url.as_deref().and_then(host);
    url.map(|h| h.to_string()).unwrap_or_default()
}

impl Recipe {
    /// Starts from the same place.
    pub fn fits(&self, now: &Observation) -> bool {
        self.app.is_empty() || self.app == now.bundle_id && self.site == site(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Press;

    fn screen() -> Observation {
        let el = |id, role: &str, label: &str| Element {
            id,
            role: role.into(),
            label: label.into(),
            ..Default::default()
        };
        Observation {
            bundle_id: "com.apple.mail".into(),
            elements: vec![
                el(0, "AXButton", "Compose"),
                el(1, "AXRow", "Rani: Meeting besok"),
                el(2, "AXTextField", "Subject"),
            ],
            ..Default::default()
        }
    }
    fn click(id: usize) -> Action {
        Action::Click {
            id,
            how: Press::Left,
        }
    }
    fn typing(text: &str) -> Action {
        Action::TypeText {
            text: text.into(),
            id: Some(2),
            replace: false,
            into: String::new(),
        }
    }
    fn cook(goal: &str, steps: &[Action], reply: &str) -> Option<Recipe> {
        let mut c = Cook::new(goal);
        steps.iter().for_each(|a| c.add(a, &screen()));
        c.finish(reply)
    }

    #[test]
    fn only_repeatable_work_is_kept() {
        let r = cook(
            "Bikin email, subjeknya laporan!",
            &[click(0), typing("laporan")],
            "Beres.",
        );
        let r = r.expect("should have been saved");
        assert_eq!(r.goal, "bikin email subjeknya laporan");
        assert_eq!(
            r.steps[0],
            Action::ClickText {
                label: "Compose".into(),
                how: Press::Left
            }
        );
        assert!(
            matches!(&r.steps[1], Action::TypeText { into, id: None, .. } if into == "Subject")
        );
        assert!(r.fits(&screen()) && !r.fits(&Observation::default()));
        // Content that does not come from the command, rows that are different tomorrow, and a
        // dangling command.
        assert_eq!(
            cook("bikin email", &[click(0), typing("Halo Rani")], "Beres"),
            None
        );
        assert_eq!(cook("buka email", &[click(1)], "Beres"), None);
        assert_eq!(cook("buka email yang itu", &[click(0)], "Beres"), None);
        assert_eq!(cook("cek email", &[click(0)], "Ada 3 email baru"), None);
        assert_eq!(
            cook(
                "buka gambar",
                &[Action::Look {
                    window: None,
                    all: false
                }],
                "Beres"
            ),
            None
        );
    }

    #[test]
    fn recipes_survive_a_trip_to_disk() {
        let r = cook("bikin email", &[click(0)], "Beres").unwrap();
        let text = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Recipe>(&text).unwrap(), r);
    }
}
