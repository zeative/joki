use serde::{Deserialize, Serialize};

/// Satu langkah. Semua waktu dalam milidetik sejak tugasnya mulai.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub at: u64,
    pub kind: String,
    pub text: String,
    /// Lama nunggu jawaban user.
    #[serde(default)]
    pub waited: u64,
    #[serde(default)]
    pub answer: String,
    /// Kode yang dijalankan dan keluarannya.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub out: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// Waktu mulai, milidetik Unix. Sekalian jadi id.
    pub id: u64,
    pub goal: String,
    pub took: u64,
    pub steps: Vec<Step>,
    /// `running`, `done`, `stopped`, `rejected`, atau `failed`.
    pub outcome: String,
    pub result: String,
}
