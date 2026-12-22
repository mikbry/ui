//! Questionnaire shortcuts and answer focus movement.

use super::{Focus, Outcome, Questionnaire, Shortcuts, Status};

impl Questionnaire {
    /// A fixed choice's keyboard mnemonic, ignoring disabled choices.
    pub fn shortcut(&self, item: usize, choice: usize) -> Option<char> {
        let slot = self.items.get(item)?.choices.get(..=choice)?;
        if !self.enabled(item) || slot.last()?.disabled {
            return None;
        }
        let index = slot.iter().filter(|choice| !choice.disabled).count() - 1;
        match self.shortcuts {
            Shortcuts::Letters if index < 26 => Some(char::from(b'A' + index as u8)),
            Shortcuts::Numbers if index < 9 => Some(char::from(b'1' + index as u8)),
            _ => None,
        }
    }

    /// Handle a key on the active item, a given choice, or its freeform editor.
    /// `Control+Enter` and `Meta+Enter` confirm the current answer. Button and
    /// other external control keys should reach their own normal handlers.
    pub fn key(&mut self, key: &str, choice: Option<usize>, editor: bool, rtl: bool) -> Outcome {
        let Some(item) = self.active() else {
            return Outcome::default();
        };
        let target = if editor && self.input_enabled(item) {
            Focus::Input(item)
        } else if let Some(choice) = choice.filter(|&choice| self.choice_enabled(item, choice)) {
            Focus::Choice { item, choice }
        } else if editor || choice.is_some() {
            return Outcome::default();
        } else {
            Focus::Item(item)
        };
        match key {
            "Meta+Enter" | "Ctrl+Enter" | "Control+Enter" => self.confirm(item),
            "Enter" if target != Focus::Item(item) => {
                if self.filled(target) {
                    self.confirm(item)
                } else {
                    Outcome::handled()
                }
            }
            "ArrowUp" | "ArrowDown" => self.move_answer(item, target, key == "ArrowDown", true),
            "ArrowLeft" | "ArrowRight" if !editor => {
                let forward = (key == "ArrowRight") != rtl;
                if choice.is_some() && !self.items[item].multiple {
                    return self.move_answer(item, target, forward, false);
                }
                if !forward {
                    let mut outcome = self.previous();
                    outcome.handled = true;
                    return outcome;
                }
                if self.status(item) != Status::Unanswered {
                    if let Some(next) = self.next_enabled(item) {
                        return self.advance(item, next);
                    }
                }
                Outcome::handled()
            }
            " " | "Space" | "Spacebar" if !editor && choice.is_some() => {
                self.select(choice.expect("matched a choice"))
            }
            _ if !editor => {
                let Some(choice) = self.shortcut_choice(item, key) else {
                    return Outcome::default();
                };
                let mut outcome = self.select(choice);
                outcome.focus = Some(Focus::Choice { item, choice });
                outcome
            }
            _ => Outcome::default(),
        }
    }

    /// Repeating a held command should not toggle a checkbox twice, advance
    /// through several steps or submit more than once.
    pub fn consume_repeat(&self, key: &str, choice: bool, editor: bool) -> bool {
        let Some(item) = self.active() else {
            return false;
        };
        match key {
            "Enter" | "Control+Enter" | "Ctrl+Enter" | "Meta+Enter" => true,
            " " | "Space" | "Spacebar" => choice,
            "ArrowLeft" | "ArrowRight" => !editor && (!choice || self.items[item].multiple),
            _ => !editor && self.shortcut_choice(item, key).is_some(),
        }
    }

    fn shortcut_choice(&self, item: usize, key: &str) -> Option<usize> {
        if key.len() != 1 || self.shortcuts == Shortcuts::None {
            return None;
        }
        let key = char::from(key.as_bytes()[0].to_ascii_uppercase());
        (0..self.items[item].choices.len()).find(|&choice| self.shortcut(item, choice) == Some(key))
    }

    fn confirm(&mut self, item: usize) -> Outcome {
        if let Some(next) = self.next_enabled(item) {
            self.advance(item, next)
        } else {
            self.submit()
        }
    }

    fn filled(&self, target: Focus) -> bool {
        match target {
            Focus::Choice { item, choice } => self.checked(item, choice),
            Focus::Input(item) => self.input_selected(item),
            Focus::Item(_) => false,
        }
    }

    fn move_answer(
        &mut self,
        item: usize,
        target: Focus,
        forward: bool,
        include_input: bool,
    ) -> Outcome {
        if target == Focus::Input(item)
            && self.input(item).is_some_and(|text| !text.trim().is_empty())
        {
            return Outcome::default();
        }
        let mut order: Vec<_> = (0..self.items[item].choices.len())
            .filter(|&choice| self.choice_enabled(item, choice))
            .map(|choice| Focus::Choice { item, choice })
            .collect();
        if include_input && self.input_enabled(item) {
            order.push(Focus::Input(item));
        }
        if order.is_empty() {
            return Outcome::default();
        }
        let next = if let Some(current) = order.iter().position(|&entry| entry == target) {
            let step = if forward { 1 } else { order.len() - 1 };
            order[(current + step) % order.len()]
        } else {
            order
                .iter()
                .copied()
                .find(|&entry| self.filled(entry))
                .unwrap_or_else(|| {
                    if forward {
                        order[0]
                    } else {
                        order[order.len() - 1]
                    }
                })
        };
        if next == target {
            return Outcome::default();
        }
        let mut outcome = if let Focus::Choice { choice, .. } = next {
            if self.items[item].multiple {
                Outcome::handled()
            } else {
                self.select(choice)
            }
        } else {
            Outcome::handled()
        };
        outcome.focus = Some(next);
        outcome
    }
}
