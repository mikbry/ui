//! Selection and roving focus for a group of toggle buttons.
use crate::input::Key;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToggleGroupMode {
    #[default]
    Single,
    Multiple,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToggleItemState {
    pub pressed: bool,
    pub disabled: bool,
}

#[derive(Clone, Debug)]
pub struct ToggleGroupState {
    mode: ToggleGroupMode,
    items: Vec<ToggleItemState>,
    focus: Option<usize>,
}

impl ToggleGroupState {
    /// Prefer the last focused enabled item, then a selected item, then the
    /// first enabled item. In single mode the first initial selection wins.
    pub fn new(
        mode: ToggleGroupMode,
        mut items: Vec<ToggleItemState>,
        focus: Option<usize>,
    ) -> Self {
        if mode == ToggleGroupMode::Single {
            let mut selected = false;
            for item in &mut items {
                item.pressed &= !selected;
                selected |= item.pressed;
            }
        }
        let focus = focus
            .filter(|&i| items.get(i).is_some_and(|item| !item.disabled))
            .or_else(|| items.iter().position(|item| !item.disabled && item.pressed))
            .or_else(|| items.iter().position(|item| !item.disabled));
        Self { mode, items, focus }
    }

    pub fn items(&self) -> &[ToggleItemState] {
        &self.items
    }

    pub fn focus(&self) -> Option<usize> {
        self.focus
    }

    /// Movement never changes selection.
    pub fn navigate(&mut self, key: Key) -> Option<usize> {
        let current = self.focus?;
        let n = self.items.len();
        self.focus = match key {
            Key::Home => self.items.iter().position(|item| !item.disabled),
            Key::End => self.items.iter().rposition(|item| !item.disabled),
            Key::Left | Key::Up => (1..=n)
                .map(|i| (current + n - i) % n)
                .find(|&i| !self.items[i].disabled),
            Key::Right | Key::Down => (1..=n)
                .map(|i| (current + i) % n)
                .find(|&i| !self.items[i].disabled),
            _ => return None,
        };
        self.focus
    }

    /// Both modes allow clearing the last selection.
    pub fn activate(&mut self, index: usize) -> Option<bool> {
        let item = self.items.get(index)?;
        if item.disabled {
            return None;
        }
        let pressed = !item.pressed;
        if self.mode == ToggleGroupMode::Single {
            for item in &mut self.items {
                item.pressed = false;
            }
        }
        self.items[index].pressed = pressed;
        self.focus = Some(index);
        Some(pressed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn movement_skips_disabled_wraps_and_does_not_select() {
        let items = vec![
            ToggleItemState::default(),
            ToggleItemState {
                disabled: true,
                pressed: true,
            },
            ToggleItemState::default(),
        ];
        let mut group = ToggleGroupState::new(ToggleGroupMode::Multiple, items.clone(), Some(1));
        assert_eq!(group.focus(), Some(0));
        for (key, target) in [
            (Key::Left, 2),
            (Key::Down, 0),
            (Key::End, 2),
            (Key::Home, 0),
            (Key::Right, 2),
            (Key::Up, 0),
        ] {
            assert_eq!(group.navigate(key), Some(target));
        }
        assert_eq!(group.activate(1), None);
        assert_eq!(group.activate(3), None);
        assert_eq!(group.items(), items);
        for items in [vec![], vec![items[1]]] {
            let mut group = ToggleGroupState::new(ToggleGroupMode::Single, items, None);
            assert_eq!(group.navigate(Key::Right), None);
            assert_eq!(group.activate(0), None);
        }
    }
}
