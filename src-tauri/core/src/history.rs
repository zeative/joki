use serde::{Deserialize, Serialize};

/// One step. All times are in milliseconds since the task started.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub at: u64,
    pub kind: String,
    pub text: String,
    /// How long it waited for the user's answer.
    #[serde(default)]
    pub waited: u64,
    #[serde(default)]
    pub answer: String,
    /// The code that was run and its output.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub out: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// The start time, Unix milliseconds. It also serves as the id.
    pub id: u64,
    pub goal: String,
    pub took: u64,
    pub steps: Vec<Step>,
    /// `running`, `done`, `stopped`, `rejected`, or `failed`.
    pub outcome: String,
    pub result: String,
}
