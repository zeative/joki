use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Click {
        id: usize,
    },
    /// Koordinat 0..1000 relatif terhadap screenshot jendela aktif.
    ClickAt {
        x: f64,
        y: f64,
    },
    TypeText {
        text: String,
    },
    PressKey {
        keys: String,
    },
    /// Positif = ke bawah, dalam baris.
    Scroll {
        lines: i32,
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
}

impl Observation {
    pub fn element(&self, id: usize) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    /// Apakah `action` masih mengenai target yang sama di layar `now`?
    pub fn same_target(&self, now: &Observation, action: &Action) -> bool {
        let same_window =
            self.bundle_id == now.bundle_id && self.window == now.window && self.url == now.url;
        match action {
            Action::Click { id } => {
                let key =
                    |o: &Observation| o.element(*id).map(|e| (e.role.clone(), e.label.clone()));
                same_window && key(self).is_some() && key(self) == key(now)
            }
            Action::TypeText { .. } | Action::PressKey { .. } => {
                let key = |o: &Observation| o.focus.clone().map(|f| (f.role, f.label, f.secure));
                same_window && key(self) == key(now)
            }
            Action::ClickAt { .. } | Action::Scroll { .. } => same_window,
            _ => true,
        }
    }
}

impl Action {
    pub fn kind(&self) -> &'static str {
        match self {
            Action::Click { .. } | Action::ClickAt { .. } => "click",
            Action::TypeText { .. } => "type",
            Action::PressKey { .. } => "key",
            Action::Scroll { .. } => "scroll",
            Action::OpenApp { .. } | Action::OpenUrl { .. } => "open",
            Action::Wait { .. } => "wait",
            Action::Look {} | Action::Ask { .. } | Action::Done { .. } => "think",
        }
    }

    /// Dibuat dari data layar, bukan dari klaim model, karena dipakai di konfirmasi.
    pub fn describe(&self, obs: &Observation) -> String {
        match self {
            Action::Click { id } => match obs.element(*id) {
                Some(e) if !e.label.is_empty() => format!("Klik “{}” di {}", e.label, obs.app),
                _ => format!("Klik elemen tanpa nama di {}", obs.app),
            },
            Action::ClickAt { .. } => format!("Klik satu titik di jendela {}", obs.app),
            Action::TypeText { text } => format!("Ketik “{text}” di {}", obs.app),
            Action::PressKey { keys } => format!("Tekan {keys} di {}", obs.app),
            Action::Scroll { lines } if *lines < 0 => "Scroll ke atas".into(),
            Action::Scroll { .. } => "Scroll ke bawah".into(),
            Action::OpenApp { name } => format!("Buka {name}"),
            Action::OpenUrl { url } => format!("Buka {url}"),
            Action::Wait { .. } => "Nunggu sebentar".into(),
            Action::Look {} => "Lihat layar".into(),
            Action::Ask { question } => question.clone(),
            Action::Done { summary } => summary.clone(),
        }
    }
}
