//! Ordered questionnaire answers, navigation, validation, and focus intent.

mod keyboard;
mod semantics;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
    pub disabled: bool,
    pub default_checked: bool,
}

impl Choice {
    pub fn new(value: impl Into<String>) -> Self {
        let value = value.into();
        Self {
            label: value.clone(),
            value,
            description: None,
            disabled: false,
            default_checked: false,
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn default_checked(mut self, checked: bool) -> Self {
        self.default_checked = checked;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub label: String,
    pub description: Option<String>,
    pub required: bool,
    pub multiple: bool,
    pub disabled: bool,
    pub choices: Vec<Choice>,
    /// A freeform answer and its default draft, when present.
    pub input: Option<String>,
    pub input_label: Option<String>,
    pub placeholder: Option<String>,
    pub input_disabled: bool,
    enabled_if: Option<(String, String)>,
}

impl Item {
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            label: name.clone(),
            name,
            description: None,
            required: false,
            multiple: false,
            disabled: false,
            choices: vec![],
            input: None,
            input_label: None,
            placeholder: None,
            input_disabled: false,
            enabled_if: None,
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    pub fn multiple(mut self, multiple: bool) -> Self {
        self.multiple = multiple;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn choice(mut self, choice: Choice) -> Self {
        self.choices.push(choice);
        self
    }

    pub fn input(mut self, default_value: impl Into<String>) -> Self {
        self.input = Some(default_value.into());
        self
    }

    pub fn input_label(mut self, label: impl Into<String>) -> Self {
        self.input_label = Some(label.into());
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    pub fn input_disabled(mut self, disabled: bool) -> Self {
        self.input_disabled = disabled;
        self
    }

    /// Enable only while the named earlier item includes the given choice.
    /// A missing, later, or disabled controlling item leaves this item disabled.
    pub fn enabled_if(mut self, previous: impl Into<String>, value: impl Into<String>) -> Self {
        self.enabled_if = Some((previous.into(), value.into()));
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Unanswered,
    Answered,
    Skipped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shortcuts {
    #[default]
    None,
    Letters,
    Numbers,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// One-based position in the enabled items, or zero without an active item.
    pub current: usize,
    pub total: usize,
    pub first: bool,
    pub last: bool,
}

impl Progress {
    pub fn label(self) -> Option<String> {
        (self.total > 0).then(|| format!("Question {} of {}", self.current, self.total))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Navigation {
    pub previous: bool,
    pub skip: bool,
    pub next: bool,
    pub submit: bool,
    pub next_disabled: bool,
    pub submit_disabled: bool,
    pub status: Option<Status>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Item(usize),
    Choice { item: usize, choice: usize },
    Input(usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The stored model changed and its projection may need to refresh.
    pub changed: bool,
    /// The source event was consumed.
    pub handled: bool,
    pub focus: Option<Focus>,
    /// Controlled navigation asks the caller to accept the step via `set_active`.
    pub requested_item: Option<String>,
    pub submission: Option<Submission>,
}

impl Outcome {
    fn handled() -> Self {
        Self {
            handled: true,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub name: String,
    /// Selected choices in display order, followed by any selected freeform answer.
    pub values: Vec<String>,
    pub status: Status,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Submission {
    pub answers: Vec<Answer>,
}

impl Submission {
    pub fn get(&self, name: &str) -> Option<&Answer> {
        self.answers.iter().find(|answer| answer.name == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Answers {
    checked: Vec<bool>,
    draft: Option<String>,
    input_selected: bool,
    skipped: bool,
    attempted: bool,
    error: Option<String>,
}

impl Answers {
    fn defaults(item: &Item) -> Self {
        let mut selected = false;
        let checked = item
            .choices
            .iter()
            .map(|choice| {
                let checked =
                    !choice.disabled && choice.default_checked && (!selected || item.multiple);
                selected |= checked;
                checked
            })
            .collect();
        let input_selected = !item.input_disabled
            && (!selected || item.multiple)
            && item
                .input
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty());
        Self {
            checked,
            draft: item.input.clone(),
            input_selected,
            skipped: false,
            attempted: false,
            error: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Questionnaire {
    items: Vec<Item>,
    answers: Vec<Answers>,
    enabled: Vec<bool>,
    initial: Option<String>,
    active: Option<usize>,
    pending_focus: Option<(usize, Focus)>,
    controlled: bool,
    shortcuts: Shortcuts,
    require_answer: bool,
}

impl Questionnaire {
    /// Create a questionnaire with unique item names and unique choices within each item.
    pub fn new(items: Vec<Item>) -> Self {
        let answers = items.iter().map(Answers::defaults).collect();
        let mut model = Self {
            items,
            answers,
            enabled: vec![],
            initial: None,
            active: None,
            pending_focus: None,
            controlled: false,
            shortcuts: Shortcuts::None,
            require_answer: false,
        };
        model.sync_enabled();
        model.active = model.initial_item();
        model
    }

    pub fn default_item(mut self, name: impl Into<String>) -> Self {
        self.initial = Some(name.into());
        self.active = self.initial_item();
        self
    }

    pub fn controlled(mut self, controlled: bool) -> Self {
        self.controlled = controlled;
        self.pending_focus = None;
        self
    }

    pub fn shortcuts(mut self, mode: Shortcuts) -> Self {
        self.shortcuts = mode;
        self
    }

    /// Disable the Next and Submit buttons until the current item has an answer.
    pub fn require_answer_to_navigate(mut self, required: bool) -> Self {
        self.require_answer = required;
        self
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn active(&self) -> Option<usize> {
        self.active.filter(|&index| self.enabled(index))
    }

    pub fn shortcuts_mode(&self) -> Shortcuts {
        self.shortcuts
    }

    pub fn set_shortcuts(&mut self, mode: Shortcuts) -> Outcome {
        let changed = self.shortcuts != mode;
        self.shortcuts = mode;
        Outcome {
            changed,
            ..Outcome::handled()
        }
    }

    pub fn enabled(&self, item: usize) -> bool {
        self.enabled.get(item).copied().unwrap_or_default()
    }

    pub fn checked(&self, item: usize, choice: usize) -> bool {
        self.answers
            .get(item)
            .and_then(|answers| answers.checked.get(choice))
            .copied()
            .unwrap_or_default()
    }

    /// The editor's draft survives selecting a fixed answer or skipping.
    pub fn input(&self, item: usize) -> Option<&str> {
        self.answers.get(item)?.draft.as_deref()
    }

    pub fn input_selected(&self, item: usize) -> bool {
        self.answers
            .get(item)
            .is_some_and(|answers| answers.input_selected)
    }

    pub fn status(&self, item: usize) -> Status {
        if !self.enabled(item) {
            return Status::Unanswered;
        }
        let answers = &self.answers[item];
        if answers.skipped {
            Status::Skipped
        } else if answers.input_selected || answers.checked.iter().any(|&checked| checked) {
            Status::Answered
        } else {
            Status::Unanswered
        }
    }

    pub fn error(&self, item: usize) -> Option<&str> {
        if !self.enabled(item) || self.status(item) == Status::Skipped {
            return None;
        }
        let answers = &self.answers[item];
        answers.error.as_deref().or_else(|| {
            (answers.attempted && self.status(item) == Status::Unanswered).then_some(
                if self.items[item].required {
                    "Choose an answer to continue."
                } else {
                    "Choose an answer or skip this question."
                },
            )
        })
    }

    pub fn progress(&self) -> Progress {
        let enabled = self.enabled.iter().filter(|&&enabled| enabled).count();
        let current = self.active().map_or(0, |item| {
            self.enabled[..=item]
                .iter()
                .filter(|&&enabled| enabled)
                .count()
        });
        Progress {
            current,
            total: enabled,
            first: current == 1,
            last: current > 0 && current == enabled,
        }
    }

    pub fn navigation(&self) -> Navigation {
        let Some(active) = self.active() else {
            return Navigation::default();
        };
        let status = self.status(active);
        let progress = self.progress();
        let gated = self.require_answer && status == Status::Unanswered;
        Navigation {
            previous: !progress.first,
            skip: !self.items[active].required,
            next: !progress.last,
            submit: progress.last,
            next_disabled: !progress.last && gated,
            submit_disabled: progress.last && gated,
            status: Some(status),
        }
    }

    pub fn select(&mut self, choice: usize) -> Outcome {
        let Some(item) = self
            .active()
            .filter(|&item| self.choice_enabled(item, choice))
        else {
            return Outcome::default();
        };
        let answers = &mut self.answers[item];
        let checked = !self.items[item].multiple || !answers.checked[choice];
        let changed = answers.checked[choice] != checked || answers.skipped;
        if !changed {
            return Outcome::handled();
        }
        if !self.items[item].multiple {
            answers.checked.fill(false);
            answers.input_selected = false;
        }
        answers.checked[choice] = checked;
        answers.skipped = false;
        answers.error = None;
        self.sync_enabled();
        Outcome {
            changed,
            ..Outcome::handled()
        }
    }

    pub fn edit(&mut self, text: impl Into<String>) -> Outcome {
        let Some(item) = self.active().filter(|&item| self.input_enabled(item)) else {
            return Outcome::default();
        };
        let text = text.into();
        let filled = !text.trim().is_empty();
        let answers = &mut self.answers[item];
        let changed = answers.draft.as_ref() != Some(&text)
            || answers.input_selected != filled
            || answers.skipped;
        if !changed {
            return Outcome::handled();
        }
        if filled && !self.items[item].multiple {
            answers.checked.fill(false);
        }
        answers.draft = Some(text);
        answers.input_selected = filled;
        answers.skipped = false;
        answers.error = None;
        self.sync_enabled();
        Outcome {
            changed,
            ..Outcome::handled()
        }
    }

    pub fn previous(&mut self) -> Outcome {
        let Some(item) = self
            .active()
            .and_then(|active| (0..active).rev().find(|&item| self.enabled(item)))
        else {
            return Outcome::default();
        };
        self.navigate(item, Focus::Item(item))
    }

    pub fn next_item(&mut self) -> Outcome {
        let Some(active) = self.active() else {
            return Outcome::default();
        };
        if self.navigation().next_disabled {
            return Outcome::default();
        }
        let Some(next) = self.next_enabled(active) else {
            return Outcome::default();
        };
        self.advance(active, next)
    }

    fn advance(&mut self, active: usize, next: usize) -> Outcome {
        if self.valid(active) {
            self.navigate(next, Focus::Item(next))
        } else {
            self.reject(active)
        }
    }

    pub fn skip(&mut self) -> Outcome {
        let Some(item) = self.active().filter(|&item| !self.items[item].required) else {
            return Outcome::default();
        };
        let answers = &mut self.answers[item];
        answers.checked.fill(false);
        answers.input_selected = false;
        answers.skipped = true;
        answers.error = None;
        self.sync_enabled();
        let mut outcome = if let Some(next) = self.next_enabled(item) {
            self.navigate(next, Focus::Item(next))
        } else {
            self.submit()
        };
        outcome.changed = true;
        outcome
    }

    /// Validate every enabled item and return an ordered snapshot for the caller.
    /// The caller can apply cross-answer validation with `set_errors`.
    pub fn submit(&mut self) -> Outcome {
        if self.active().is_none() {
            return Outcome::default();
        }
        if let Some(item) =
            (0..self.items.len()).find(|&item| self.enabled(item) && !self.valid(item))
        {
            return self.reject(item);
        }
        let answers = (0..self.items.len())
            .filter(|&index| self.enabled(index))
            .map(|index| self.answer(index))
            .collect();
        Outcome {
            submission: Some(Submission { answers }),
            ..Outcome::handled()
        }
    }

    pub fn reset(&mut self) -> Outcome {
        let answers: Vec<_> = self.items.iter().map(Answers::defaults).collect();
        let changed = self.pending_focus.take().is_some() || self.answers != answers;
        self.answers = answers;
        self.sync_enabled();
        let mut outcome = match self.initial_item() {
            Some(item) => self.navigate(item, Focus::Item(item)),
            None => Outcome::handled(),
        };
        outcome.changed |= changed;
        outcome
    }

    /// Select a programmatically controlled step or acknowledge a navigation request.
    pub fn set_active(&mut self, name: &str) -> Outcome {
        let Some(item) = self.index(name).filter(|&item| self.enabled(item)) else {
            return Outcome::default();
        };
        let changed = self.active != Some(item);
        self.active = Some(item);
        let pending = self
            .pending_focus
            .take()
            .filter(|&(target, _)| target == item);
        Outcome {
            changed,
            focus: pending
                .map(|(_, focus)| focus)
                .or_else(|| changed.then_some(Focus::Item(item))),
            ..Outcome::handled()
        }
    }

    pub fn set_disabled(&mut self, name: &str, disabled: bool) -> Outcome {
        let Some(item) = self.index(name) else {
            return Outcome::default();
        };
        if self.items[item].disabled == disabled {
            return Outcome::handled();
        }
        self.items[item].disabled = disabled;
        self.sync_enabled();
        let mut outcome = if self.active().is_some() {
            Outcome::handled()
        } else if let Some(next) = self.enabled.iter().position(|&enabled| enabled) {
            self.navigate(next, Focus::Item(next))
        } else {
            self.active = None;
            self.pending_focus = None;
            Outcome::handled()
        };
        outcome.changed = true;
        outcome
    }

    /// Replace external errors and navigate to the first invalid enabled item.
    /// Editing an item clears its own external error.
    pub fn set_errors<K, V>(&mut self, errors: impl IntoIterator<Item = (K, V)>) -> Outcome
    where
        K: AsRef<str>,
        V: Into<String>,
    {
        let mut messages = vec![None; self.items.len()];
        for (name, message) in errors {
            if let Some(index) = self.index(name.as_ref()) {
                messages[index] = Some(message.into());
            }
        }
        let mut changed = false;
        for (answer, message) in self.answers.iter_mut().zip(messages) {
            changed |= answer.error != message;
            answer.error = message;
        }
        let mut outcome = if let Some(item) = (0..self.items.len()).find(|&item| {
            self.enabled(item)
                && self.status(item) != Status::Skipped
                && self.answers[item].error.is_some()
        }) {
            self.reject(item)
        } else {
            Outcome::handled()
        };
        outcome.changed |= changed;
        outcome
    }

    fn index(&self, name: &str) -> Option<usize> {
        self.items.iter().position(|item| item.name == name)
    }

    fn initial_item(&self) -> Option<usize> {
        self.initial
            .as_deref()
            .and_then(|name| self.index(name))
            .filter(|&item| self.enabled(item))
            .or_else(|| self.enabled.iter().position(|&enabled| enabled))
    }

    fn sync_enabled(&mut self) {
        self.enabled.clear();
        for (index, item) in self.items.iter().enumerate() {
            let enabled =
                !item.disabled
                    && item.enabled_if.as_ref().is_none_or(|(name, value)| {
                        self.items[..index]
                            .iter()
                            .enumerate()
                            .any(|(previous, candidate)| {
                                &candidate.name == name
                                    && self.enabled[previous]
                                    && candidate.choices.iter().enumerate().any(
                                        |(choice, answer)| {
                                            &answer.value == value
                                                && !answer.disabled
                                                && self.checked(previous, choice)
                                        },
                                    )
                            })
                    });
            self.enabled.push(enabled);
        }
    }

    fn next_enabled(&self, item: usize) -> Option<usize> {
        (item + 1..self.items.len()).find(|&item| self.enabled(item))
    }

    fn choice_enabled(&self, item: usize, choice: usize) -> bool {
        self.items[item]
            .choices
            .get(choice)
            .is_some_and(|choice| !choice.disabled)
    }

    fn input_enabled(&self, item: usize) -> bool {
        self.items[item].input.is_some() && !self.items[item].input_disabled
    }

    fn valid(&self, item: usize) -> bool {
        match self.status(item) {
            Status::Answered => self.answers[item].error.is_none(),
            Status::Skipped => !self.items[item].required,
            Status::Unanswered => false,
        }
    }

    fn reject(&mut self, item: usize) -> Outcome {
        let attempted = std::mem::replace(&mut self.answers[item].attempted, true);
        let focus = if self.input_selected(item) {
            Focus::Input(item)
        } else if let Some(choice) = self.items[item]
            .choices
            .iter()
            .position(|choice| !choice.disabled)
        {
            Focus::Choice { item, choice }
        } else if self.input_enabled(item) {
            Focus::Input(item)
        } else {
            Focus::Item(item)
        };
        let mut outcome = self.navigate(item, focus);
        outcome.changed |= !attempted;
        outcome
    }

    fn navigate(&mut self, item: usize, focus: Focus) -> Outcome {
        let changed = self.active != Some(item);
        if changed && self.controlled {
            self.pending_focus = Some((item, focus));
            return Outcome {
                requested_item: Some(self.items[item].name.clone()),
                ..Outcome::handled()
            };
        }
        self.pending_focus = None;
        self.active = Some(item);
        Outcome {
            changed,
            focus: Some(focus),
            ..Outcome::handled()
        }
    }

    fn answer(&self, index: usize) -> Answer {
        let item = &self.items[index];
        let mut values: Vec<_> = item
            .choices
            .iter()
            .enumerate()
            .filter(|(choice, _)| {
                self.choice_enabled(index, *choice) && self.checked(index, *choice)
            })
            .map(|(_, choice)| choice.value.clone())
            .collect();
        if self.input_selected(index) {
            values.extend(self.answers[index].draft.clone());
        }
        Answer {
            name: item.name.clone(),
            values,
            status: self.status(index),
        }
    }
}

#[cfg(test)]
mod tests;
