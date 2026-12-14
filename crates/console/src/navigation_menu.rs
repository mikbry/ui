//! Terminal navigation surface backed by the shared disclosure policy.

use std::io::{self, Write};

use crossterm::{
    cursor::MoveTo,
    event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
};
use mikui_core::headless::{
    NavigationKey, NavigationLayout, NavigationMenu, NavigationOutcome, NavigationTarget,
};

use crate::components::sanitize_cell_text;
use crate::terminal_text::fit_to_columns;

/// A vertical navigation list. The host manages terminal mode, surrounding
/// focus and link destinations. Call [`Self::resize`] with the available
/// columns and rows, reserving the terminal's autowrap column if necessary.
pub struct ConsoleNavigationMenu {
    model: NavigationMenu,
    rtl: bool,
    focus: Option<NavigationTarget>,
    pressed: Option<NavigationTarget>,
    size: (u16, u16),
    offset: usize,
}

impl ConsoleNavigationMenu {
    pub fn new(mut model: NavigationMenu, rtl: bool) -> Self {
        model.dismiss(None);
        model.set_layout(NavigationLayout::Vertical);
        Self {
            model,
            rtl,
            focus: None,
            pressed: None,
            size: (0, 0),
            offset: 0,
        }
    }

    pub fn model(&self) -> &NavigationMenu {
        &self.model
    }

    pub fn focus(&self) -> Option<NavigationTarget> {
        self.focus
    }

    pub fn resize(&mut self, columns: u16, rows: u16) {
        if self.size != (columns, rows) {
            self.size = (columns, rows);
            self.pressed = None;
        }
        if columns < 4 || rows == 0 {
            self.set_focus(None);
        }
        self.reveal_focus();
    }

    pub fn set_focus(&mut self, target: Option<NavigationTarget>) {
        self.focus = target.filter(|&target| self.visible() && self.model.contains(target));
        self.model.focus_changed(self.focus);
        self.pressed = None;
        self.reveal_focus();
    }

    /// Tab returns unhandled at either boundary so the host can move focus.
    /// Key repeats move focus, while activation is restricted to presses.
    pub fn key(&mut self, key: KeyEvent) -> NavigationOutcome {
        let unhandled = NavigationOutcome::default();
        if key.kind == KeyEventKind::Release || !self.visible() {
            return unhandled;
        }
        let reverse = key.code == KeyCode::BackTab || key.modifiers == KeyModifiers::SHIFT;
        if matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
            && (key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT)
        {
            self.set_focus(self.model.next_target(self.focus, reverse));
            return NavigationOutcome {
                handled: self.focus.is_some(),
                focus: self.focus,
                activate: None,
            };
        }
        let Some(target) = self.focus.filter(|_| key.modifiers.is_empty()) else {
            return unhandled;
        };
        let outcome = match key.code {
            KeyCode::Enter | KeyCode::Char(' ') if key.kind == KeyEventKind::Press => {
                self.model.press(target)
            }
            KeyCode::Left => self.model.key(target, NavigationKey::Left, self.rtl),
            KeyCode::Right => self.model.key(target, NavigationKey::Right, self.rtl),
            KeyCode::Up => self.model.key(target, NavigationKey::Up, self.rtl),
            KeyCode::Down => self.model.key(target, NavigationKey::Down, self.rtl),
            KeyCode::Home => self.model.key(target, NavigationKey::Home, self.rtl),
            KeyCode::End => self.model.key(target, NavigationKey::End, self.rtl),
            KeyCode::Esc => self.model.key(target, NavigationKey::Escape, self.rtl),
            _ => unhandled,
        };
        self.apply(outcome)
    }

    /// Coordinates are relative to the painted area. Use `None` for an
    /// outside press, which closes the disclosure and releases local focus.
    pub fn pointer_down(&mut self, point: Option<(u16, u16)>) {
        let target = self.hit(point);
        if target.is_none() {
            self.set_focus(None);
        }
        self.pressed = target;
    }

    pub fn pointer_up(&mut self, point: Option<(u16, u16)>) -> NavigationOutcome {
        let Some(target) = self
            .pressed
            .take()
            .filter(|&target| self.hit(point) == Some(target))
        else {
            return NavigationOutcome::default();
        };
        self.set_focus(Some(target));
        let outcome = self.model.press(target);
        self.apply(outcome)
    }

    fn apply(&mut self, outcome: NavigationOutcome) -> NavigationOutcome {
        if let Some(target) = outcome.focus {
            self.set_focus(Some(target));
        } else {
            self.reveal_focus();
        }
        outcome
    }

    fn visible(&self) -> bool {
        self.size.0 >= 4 && self.size.1 > 0
    }

    fn hit(&self, point: Option<(u16, u16)>) -> Option<NavigationTarget> {
        let (x, y) = point?;
        if !self.visible() || x >= self.size.0 || y >= self.size.1 {
            return None;
        }
        self.model.targets().nth(self.offset + usize::from(y))
    }

    fn reveal_focus(&mut self) {
        let rows = usize::from(self.size.1);
        let count = self.model.targets().count();
        self.offset = self.offset.min(count.saturating_sub(rows));
        if let Some(index) = self
            .model
            .targets()
            .position(|target| Some(target) == self.focus)
        {
            self.offset = self.offset.clamp((index + 1).saturating_sub(rows), index);
        }
    }

    /// Plain, column-fitted rows for a host-owned frame. A hidden menu
    /// yields no rows. Visible menus include blank rows up to their height.
    pub fn rows(&self) -> impl Iterator<Item = String> + '_ {
        let height = if self.visible() { self.size.1 } else { 0 };
        let mut visible = self.model.targets().skip(self.offset);
        (0..height).map(move |_| {
            let text = visible
                .next()
                .map(|target| {
                    let focus = if self.focus == Some(target) { ">" } else { " " };
                    let (indent, state) = match target {
                        NavigationTarget::Link { .. } => ("  ", ""),
                        NavigationTarget::Item(index) if self.model.link(target).is_none() => (
                            "",
                            if self.model.open_group() == Some(index) {
                                " [-]"
                            } else {
                                " [+]"
                            },
                        ),
                        NavigationTarget::Item(_) => ("", ""),
                    };
                    let current = if self.model.link(target).is_some_and(|link| link.current) {
                        " (current)"
                    } else {
                        ""
                    };
                    let label = sanitize_cell_text(self.model.label(target).unwrap_or_default());
                    format!("{focus} {indent}{label}{state}{current}")
                })
                .unwrap_or_default();
            fit_to_columns(&text, usize::from(self.size.0))
        })
    }

    /// Paint exactly the assigned area when visible. The host clears old
    /// bounds on resize or hide and flushes the output.
    pub fn paint(&self, output: &mut impl Write, x: u16, y: u16) -> io::Result<()> {
        for (row, text) in (0u16..).zip(self.rows()) {
            queue!(output, MoveTo(x, y.saturating_add(row)), Print(text))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::headless::{NavigationItem, NavigationLink};

    #[test]
    fn narrow_rows_sanitize_labels_and_clip_at_grapheme_boundaries() {
        let link = NavigationLink::new("e\u{301}\t👩‍💻界", "/direct");
        let mut menu = ConsoleNavigationMenu::new(
            NavigationMenu::new(vec![NavigationItem::Link(link)]),
            false,
        );
        menu.resize(8, 1);
        menu.set_focus(Some(NavigationTarget::Item(0)));

        for (columns, expected) in [
            (8, "> e\u{301} 👩‍💻界"),
            (7, "> e\u{301} 👩‍💻…"),
            (6, "> e\u{301}  …"),
        ] {
            menu.resize(columns, 1);
            let mut output = Vec::new();
            menu.paint(&mut output, 0, 0).unwrap();
            let painted = String::from_utf8(output).unwrap();
            assert!(
                painted.ends_with(expected),
                "{columns} columns: {painted:?}"
            );
        }
    }

    #[test]
    fn exact_fit_uses_terminal_columns_for_subscript_consonants() {
        let link = NavigationLink::new("ស្ត្រី", "/direct");
        let mut menu = ConsoleNavigationMenu::new(
            NavigationMenu::new(vec![NavigationItem::Link(link)]),
            false,
        );
        menu.resize(4, 2);
        menu.set_focus(Some(NavigationTarget::Item(0)));
        assert_eq!(menu.rows().collect::<Vec<_>>(), ["> ស្ត្រី", "    "]);
        menu.resize(4, 1);
        let mut output = Vec::new();
        menu.paint(&mut output, 0, 0).unwrap();
        assert!(String::from_utf8(output).unwrap().ends_with("> ស្ត្រី"));
        menu.resize(3, 1);
        assert!(menu.rows().next().is_none());
    }

    #[test]
    fn short_terminal_scrolls_to_focus_and_dispatches_exact_visible_link() {
        let mut menu = ConsoleNavigationMenu::new(
            NavigationMenu::new(vec![
                NavigationItem::Group {
                    label: "Learn".into(),
                    links: vec![
                        NavigationLink::new("One", "/one"),
                        NavigationLink::new("Two\x1b[2J", "/two").current(true),
                    ],
                },
                NavigationItem::Link(NavigationLink::new("Direct", "/direct")),
            ]),
            false,
        );
        menu.resize(40, 2);
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert!(menu.key(key(KeyCode::Tab)).handled);
        assert_eq!(
            menu.key(key(KeyCode::Right)).focus,
            Some(NavigationTarget::Link { group: 0, index: 0 })
        );
        menu.key(key(KeyCode::Down));
        let mut output = Vec::new();
        menu.paint(&mut output, 0, 0).unwrap();
        let painted = String::from_utf8(output).unwrap();
        assert!(painted.contains(">   Two [2J (current)"));
        assert!(!painted.contains("\x1b[2J"));
        assert!(!painted.contains("Learn"));

        menu.pointer_down(Some((1, 1)));
        assert_eq!(
            menu.pointer_up(Some((1, 1))).activate,
            Some(NavigationTarget::Link { group: 0, index: 1 })
        );
        assert_eq!(menu.focus(), Some(NavigationTarget::Item(0)));
        assert_eq!(menu.model().open_group(), None);
        menu.key(key(KeyCode::End));
        assert!(!menu.key(key(KeyCode::Tab)).handled);
        assert_eq!(menu.focus(), None);
        menu.resize(3, 0);
        assert!(!menu.key(key(KeyCode::Tab)).handled);
        menu.resize(40, 5);
        assert!(menu.key(key(KeyCode::BackTab)).handled);
        assert_eq!(menu.focus(), Some(NavigationTarget::Item(1)));
    }
}
