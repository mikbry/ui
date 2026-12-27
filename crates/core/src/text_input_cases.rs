//! The cases of composed and clustered text input that every backend runs.
//!
//! The data is `text_input_cases.json`, so that a browser script reads the same
//! ones. A case has the field's `start` text with the caret at its end, the
//! `steps` of a user, the field's `texts` after each step and the `reports` of
//! its change handler.

use serde_json::Value;

#[derive(Debug)]
pub struct Case {
    pub name: String,
    pub start: String,
    pub steps: Vec<Step>,
    pub texts: Vec<String>,
    pub reports: Vec<String>,
}

#[derive(Debug)]
pub enum Step {
    /// The composing text, and the caret within it as a UTF-8 offset.
    Compose {
        text: String,
        cursor: usize,
    },
    Commit(String),
    Cancel,
    /// `Backspace`, `Delete`, `ArrowLeft` or `ArrowRight`.
    Key(String),
}

pub fn cases() -> Vec<Case> {
    let file: Value =
        serde_json::from_str(include_str!("text_input_cases.json")).expect("valid JSON");
    let text = |value: &Value| value.as_str().expect("a string").to_owned();
    let list = |value: &Value| value.as_array().expect("a list").clone();
    list(&file)
        .iter()
        .map(|case| Case {
            name: text(&case["name"]),
            start: text(&case["start"]),
            steps: list(&case["steps"])
                .iter()
                .map(|step| {
                    if let Some(composing) = step["compose"].as_str() {
                        Step::Compose {
                            text: composing.to_owned(),
                            cursor: step["cursor"].as_u64().expect("a cursor") as usize,
                        }
                    } else if step["cancel"] == true {
                        Step::Cancel
                    } else if step["commit"].is_string() {
                        Step::Commit(text(&step["commit"]))
                    } else {
                        Step::Key(text(&step["key"]))
                    }
                })
                .collect(),
            texts: list(&case["texts"]).iter().map(text).collect(),
            reports: list(&case["reports"]).iter().map(text).collect(),
        })
        .collect()
}
