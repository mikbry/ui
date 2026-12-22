//! Selection and navigation for a single level of an action menu.
//! A branch delegates to another level. Only actions normally dismiss the chain.

use std::collections::HashMap;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Action,
    Checkbox { checked: bool, key: Option<String> },
    Radio { group: String, checked: bool },
    Branch,
}

impl Kind {
    pub fn role(&self) -> &'static str {
        match self {
            Self::Checkbox { .. } => "menuitemcheckbox",
            Self::Radio { .. } => "menuitemradio",
            _ => "menuitem",
        }
    }
    pub fn checked(&self) -> Option<bool> {
        match self {
            Self::Checkbox { checked, .. } | Self::Radio { checked, .. } => Some(*checked),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub disabled: bool,
    pub kind: Kind,
    pub close_on_click: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub items: Vec<Item>,
    pub current: Option<usize>,
    pub rtl: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Focus,
    Open,
    Select { close: bool },
    Back,
    Dismiss,
}

fn is_fixed(fixed: &[bool], index: usize) -> bool {
    fixed.get(index).copied().unwrap_or(false)
}

impl Menu {
    pub fn new(items: Vec<Item>, rtl: bool) -> Self {
        let current = items.iter().position(|i| !i.disabled);
        Self {
            items,
            current,
            rtl,
        }
    }
    /// Start each radio group with at most one checked value. A fixed checked
    /// row takes precedence over mutable rows, then source order breaks ties.
    pub(crate) fn normalize_radios(&mut self, fixed: &[bool]) {
        let mut selected = HashMap::new();
        for (index, item) in self.items.iter().enumerate() {
            if let Kind::Radio {
                group,
                checked: true,
            } = &item.kind
            {
                let selected = selected.entry(group.clone()).or_insert(index);
                if is_fixed(fixed, index) && !is_fixed(fixed, *selected) {
                    *selected = index;
                }
            }
        }
        for (index, item) in self.items.iter_mut().enumerate() {
            if let Kind::Radio { group, checked } = &mut item.kind {
                *checked = selected.get(group) == Some(&index);
            }
        }
    }

    pub fn edge(&mut self, last: bool) {
        self.current = if last {
            self.items.iter().rposition(|i| !i.disabled)
        } else {
            self.items.iter().position(|i| !i.disabled)
        };
    }
    pub fn point(&mut self, index: usize) -> Option<Outcome> {
        let item = self.items.get(index)?;
        if item.disabled {
            return None;
        }
        self.current = Some(index);
        Some(if item.kind == Kind::Branch {
            Outcome::Open
        } else {
            Outcome::Focus
        })
    }
    pub fn select(&mut self, index: usize) -> Option<Outcome> {
        self.select_with_checks(index, &[])
            .map(|(outcome, _)| outcome)
    }

    /// Apply checked-state policy and report the activated row's actual change.
    pub(crate) fn select_with_checks(
        &mut self,
        index: usize,
        fixed: &[bool],
    ) -> Option<(Outcome, Option<bool>)> {
        if self.point(index)? == Outcome::Open {
            return Some((Outcome::Open, None));
        }
        let item = &self.items[index];
        let outcome = Outcome::Select {
            close: item.close_on_click,
        };
        let before = item.kind.checked();
        if is_fixed(fixed, index) {
            return Some((outcome, None));
        }
        match &mut self.items[index].kind {
            Kind::Checkbox { checked, .. } => *checked = !*checked,
            Kind::Radio { group, .. } => {
                let group = group.clone();
                let fixed_selection = self.items.iter().enumerate().any(|(i, item)| {
                    is_fixed(fixed, i)
                        && matches!(&item.kind, Kind::Radio { group: g, checked: true } if *g == group)
                });
                if !fixed_selection {
                    for (i, item) in self.items.iter_mut().enumerate() {
                        if let Kind::Radio { group: g, checked } = &mut item.kind {
                            if *g == group {
                                *checked = i == index;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        let changed = self.items[index]
            .kind
            .checked()
            .filter(|&value| Some(value) != before);
        Some((outcome, changed))
    }
    /// Start roving focus after a pointer-opened menu has focused its panel.
    pub(crate) fn focus_from_panel(&mut self, key: &str) -> Option<usize> {
        let index = match key {
            "ArrowDown" | "Home" => self.items.iter().position(|item| !item.disabled),
            "ArrowUp" | "End" => self.items.iter().rposition(|item| !item.disabled),
            key if key != " " && key.chars().count() == 1 => {
                let needle = key.to_lowercase();
                self.items.iter().position(|item| {
                    !item.disabled && item.label.to_lowercase().starts_with(&needle)
                })
            }
            _ => None,
        }?;
        self.current = Some(index);
        Some(index)
    }
    pub fn key(&mut self, key: &str) -> Option<Outcome> {
        let index = self.current?;
        match key {
            "Enter" | " " => return self.select(index),
            "Tab" => return Some(Outcome::Dismiss),
            "Escape" => return Some(Outcome::Back),
            "Home" | "End" => self.edge(key == "End"),
            "ArrowRight" | "ArrowLeft" => {
                if (key == "ArrowRight") == self.rtl {
                    return Some(Outcome::Back);
                }
                return (self.items[index].kind == Kind::Branch).then_some(Outcome::Open);
            }
            _ => {
                let lower = key.to_lowercase();
                let search = key.chars().count() == 1;
                if !search && !matches!(key, "ArrowUp" | "ArrowDown") {
                    return None;
                }
                let n = self.items.len();
                for step in 1..=n {
                    let i = if key == "ArrowUp" {
                        (index + n - step) % n
                    } else {
                        (index + step) % n
                    };
                    let row = &self.items[i];
                    if !row.disabled && (!search || row.label.to_lowercase().starts_with(&lower)) {
                        self.current = Some(i);
                        break;
                    }
                }
            }
        }
        Some(Outcome::Focus)
    }
    pub fn sync_check(&mut self, name: &str, value: bool) {
        self.sync_check_with_policy(name, value, &[]);
    }

    pub(crate) fn sync_check_with_policy(&mut self, name: &str, value: bool, fixed: &[bool]) {
        for (index, item) in self.items.iter_mut().enumerate() {
            if let Kind::Checkbox {
                key: Some(key),
                checked,
            } = &mut item.kind
            {
                if key == name && !is_fixed(fixed, index) {
                    *checked = value;
                }
            }
        }
    }
}
