//! Accessibility projections derived from the active item and answer state.

use super::Questionnaire;
use mikui_runtime::{AccessAction, AccessChecked, AccessRole, AccessSemantics};

impl Questionnaire {
    /// A radio group has one Tab stop; each enabled checkbox is independently tabbable.
    pub fn tab_stop(&self, item: usize, choice: usize) -> bool {
        if self.active() != Some(item) || !self.choice_enabled(item, choice) {
            return false;
        }
        if self.items[item].multiple {
            return true;
        }
        let choices = &self.items[item].choices;
        let stop = choices
            .iter()
            .enumerate()
            .position(|(index, entry)| !entry.disabled && self.checked(item, index))
            .or_else(|| choices.iter().position(|entry| !entry.disabled));
        stop == Some(choice)
    }

    pub fn choice_semantics(&self, item: usize, choice: usize) -> AccessSemantics {
        let Some(question) = self.items.get(item) else {
            return AccessSemantics::default();
        };
        let Some(answer) = question.choices.get(choice) else {
            return AccessSemantics::default();
        };
        let checked = self.checked(item, choice);
        let disabled = answer.disabled || !self.enabled(item);
        let focusable = !disabled && self.active() == Some(item);
        AccessSemantics {
            role: if question.multiple {
                AccessRole::Checkbox(if checked {
                    AccessChecked::Checked
                } else {
                    AccessChecked::Unchecked
                })
            } else {
                AccessRole::Radio(checked)
            },
            name: Some(answer.label.clone()),
            description: answer.description.clone(),
            disabled,
            focusable,
            actions: if focusable {
                vec![AccessAction::Press]
            } else {
                vec![]
            },
        }
    }

    pub fn progress_semantics(&self) -> AccessSemantics {
        AccessSemantics {
            role: AccessRole::ProgressBar,
            name: Some("Questionnaire progress".into()),
            description: self.progress().label(),
            ..Default::default()
        }
    }
}
