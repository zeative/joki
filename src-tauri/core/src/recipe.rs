//! Resep: tugas yang pernah berhasil, disimpan supaya bisa diulang tanpa nanya model.
//! Yang disimpan cuma yang pasti sama tiap kali. Ragu sedikit, nggak disimpan.

use crate::policy::{host, words};
use crate::types::{Action, Element, Observation};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    /// Perintahnya, tanpa huruf besar dan tanda baca.
    pub goal: String,
    /// App dan situs tempat mulainya. Kosong kalau langkah pertamanya membuka sesuatu.
    pub app: String,
    pub site: String,
    pub steps: Vec<Action>,
    pub reply: String,
    pub losses: u32,
}

/// Tempat resepnya disimpan.
pub trait Book {
    fn find(&self, _goal: &str) -> Option<Recipe> {
        None
    }
    fn save(&self, _recipe: Recipe) {}
    /// Resepnya nggak cocok lagi dengan layarnya.
    fn failed(&self, _goal: &str) {}
    /// Pelajaran dari tugas-tugas sebelumnya yang cocok di tempat ini.
    fn learned(&self, _place: &str, _goal: &str) -> Vec<crate::lessons::Lesson> {
        vec![]
    }
    /// Yang diketahui soal user, buat perintah ini.
    fn about(&self, _goal: &str) -> Vec<String> {
        vec![]
    }
    /// User ngajarin sesuatu, buat dipakai seterusnya.
    fn teach(&self, _place: &str, _lesson: &str) {}
}

/// Nggak nyimpen apa-apa.
pub struct NoBook;
impl Book for NoBook {}

pub fn plain(goal: &str) -> String {
    words(goal).join(" ")
}

/// Perintah yang artinya tergantung obrolan atau keadaan, jadi nggak bisa diulang mentah-mentah.
fn depends(goal: &str) -> bool {
    const VAGUE: &[&str] = &[
        "itu", "ini", "tadi", "lagi", "tersebut", "dia", "nya", "lanjut", "lanjutin", "sama",
        "terakhir", "terbaru", "pertama", "kedua", "ketiga", "atasnya", "bawahnya", "sana", "sini",
        "that", "this", "it", "again", "same", "latest", "last", "newest", "first", "second",
        "them", "there", "here", "continue",
    ];
    words(goal).iter().any(|w| VAGUE.contains(&w.as_str()))
}

/// Langkah yang nggak tergantung nomor elemen dan isi layar waktu itu. `None` kalau nggak bisa.
fn portable(a: &Action, now: &Observation, goal: &str) -> Option<Action> {
    let asked = |s: &str| {
        let s = plain(s);
        !s.is_empty() && format!(" {goal} ").contains(&format!(" {s} "))
    };
    // Tombol dan menu selalu ada. Baris chat dan judul berita besok sudah beda.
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

/// Ngumpulin resep selama tugasnya jalan.
#[derive(Default)]
pub struct Cook {
    goal: String,
    start: Option<(String, String)>,
    steps: Vec<Action>,
    /// Ada yang meleset, jadi nggak layak disimpan.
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

    /// Resepnya, kalau memang layak diulang.
    pub fn finish(self, reply: &str) -> Option<Recipe> {
        let short = reply.split_whitespace().count() <= 5;
        // Jawaban yang ada angkanya hampir pasti beda besok.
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
    /// Mulainya dari tempat yang sama.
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
        let r = r.expect("harusnya kesimpan");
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
        // Isi yang bukan dari perintahnya, baris yang besok sudah beda, dan perintah yang gantung.
        assert_eq!(
            cook("bikin email", &[click(0), typing("Halo Rani")], "Beres"),
            None
        );
        assert_eq!(cook("buka email", &[click(1)], "Beres"), None);
        assert_eq!(cook("buka email yang itu", &[click(0)], "Beres"), None);
        assert_eq!(cook("cek email", &[click(0)], "Ada 3 email baru"), None);
        assert_eq!(
            cook("buka gambar", &[Action::Look { window: None }], "Beres"),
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
