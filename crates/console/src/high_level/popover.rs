use std::ops::Range;

use super::{Mikui, CONTENT_START_ROW};
use crate::components::{popover_rows, Line, Selectable, SelectableId};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use mikui_core::{
    components::popover::{place, Parts, Popovers},
    geometry::{Point, Rect, Size},
};
use mikui_runtime::AppTree;

#[derive(Default)]
pub(super) struct Panels {
    owner: Popovers,
    controls: Range<usize>,
}

fn trigger(tree: &AppTree, item: &Selectable) -> Option<Parts> {
    let Selectable::Button(button) = item else {
        return None;
    };
    Parts::for_trigger(tree, button.node)
}

fn enabled(item: &Selectable) -> bool {
    match item {
        Selectable::Button(b) => !b.disabled,
        Selectable::Combobox(field) => !field.disabled,
        Selectable::TextField(f) => !f.disabled,
        Selectable::Textarea(f) => !f.disabled,
        Selectable::Checkbox(c) => !c.disabled,
        Selectable::Toggle(t) => !t.disabled,
        Selectable::InputOtp(o) => !o.disabled,
        Selectable::Slider(s) => !s.disabled,
        Selectable::Select(s) => !s.disabled,
        _ => true,
    }
}

impl Panels {
    pub(super) fn open(&self) -> bool {
        self.owner.top().is_some()
    }

    pub(super) fn allows_control(&self, index: usize) -> bool {
        !self.open() || self.controls.contains(&index)
    }

    pub(super) fn project(
        &mut self,
        tree: &AppTree,
        layout: &mut Vec<Line>,
        controls: &mut Vec<Selectable>,
        size: (u16, u16),
        selected: Option<SelectableId>,
    ) {
        self.owner.reconcile(tree);
        let limit = usize::from(size.1.saturating_sub(CONTENT_START_ROW + 1));
        let mut mounted = 0;
        let panels: Vec<_> = self.owner.panels().collect();
        let mut bounds = Rect::default();
        for (depth, &parts) in panels.iter().enumerate() {
            let Some(anchor) = layout.iter().take(limit).position(|line| {
                matches!(line, Line::Button(i) if controls[*i].id() == SelectableId::Node(parts.trigger))
            }) else { break };
            let first = controls.len();
            let rows = popover_rows(tree, parts.body, size.0.into(), controls);
            let area = place(
                Rect::new(Point::new(0.0, anchor as f32), Size::new(1.0, 1.0)),
                Size::new(1.0, rows.len() as f32),
                Size::new(1.0, limit as f32),
                0.0,
            );
            let start = area.origin.y as usize;
            let len = area.size.height as usize;
            // The parent must keep its nested trigger on screen even when
            // the selected field belongs to the child panel.
            let selected = panels
                .get(depth + 1)
                .map(|p| SelectableId::Node(p.trigger))
                .or(selected);
            let focus = rows
                .iter()
                .position(|row| row.any_control(|i| Some(controls[i].id()) == selected))
                .or_else(|| {
                    rows.iter()
                        .position(|row| row.any_control(|i| enabled(&controls[i])))
                });
            let skip = focus.map_or(0, |row| (row + 1).saturating_sub(len));
            bounds = Rect::new(
                Point::new(0.0, start as f32 + f32::from(CONTENT_START_ROW)),
                Size::new(f32::from(size.0), len as f32),
            );
            self.controls = first..controls.len();
            layout.resize(layout.len().max(start + len), Line::Spacer);
            layout.splice(start..start + len, rows.into_iter().skip(skip).take(len));
            mounted += 1;
        }
        for _ in mounted..panels.len() {
            self.owner.close();
        }
        if mounted > 0 {
            self.owner.set_bounds(bounds);
        }
    }
}

impl Mikui {
    pub(super) fn has_popover(&self) -> bool {
        self.selectables
            .iter()
            .any(|item| trigger(self.core.tree(), item).is_some())
    }

    pub(super) fn activate_popover(&mut self) -> bool {
        let Some(parts) = self
            .selectables
            .get(self.app.selected_index())
            .and_then(|item| trigger(self.core.tree(), item))
        else {
            return false;
        };
        if self.popovers.owner.top() == Some(parts) {
            return self.close_popover();
        }
        self.popovers.owner.open(self.core.tree(), parts);
        self.build_layout();
        if self.popovers.owner.top() == Some(parts) {
            if let Some(first) = self
                .popovers
                .controls
                .clone()
                .find(|&i| enabled(&self.selectables[i]))
            {
                self.app.set_selected_index(first);
            }
        }
        true
    }

    fn close_popover(&mut self) -> bool {
        let Some(id) = self.popovers.owner.close() else {
            return false;
        };
        self.stop_editing();
        self.build_layout();
        if let Some(index) = self
            .selectables
            .iter()
            .position(|item| item.id() == SelectableId::Node(id))
        {
            self.app.set_selected_index(index);
            self.build_layout();
        }
        true
    }

    pub(super) fn popover_key(&mut self, key: KeyEvent) -> bool {
        if !self.popovers.open() {
            return false;
        }
        let reverse = match key.code {
            KeyCode::Esc => return key.kind != KeyEventKind::Press || self.close_popover(),
            KeyCode::Tab | KeyCode::Down => false,
            KeyCode::BackTab | KeyCode::Up => true,
            KeyCode::Left | KeyCode::Right if !self.selected_is_adjustable() => {
                key.code == KeyCode::Left
            }
            KeyCode::PageUp | KeyCode::PageDown => return true,
            _ => return false,
        };
        self.move_popover_cursor(reverse);
        true
    }

    pub(super) fn move_popover_cursor(&mut self, reverse: bool) {
        let current = self.app.selected_index();
        let mut indices = self
            .popovers
            .controls
            .clone()
            .filter(|&i| enabled(&self.selectables[i]));
        let next = if reverse {
            indices.rfind(|&i| i < current)
        } else {
            indices.find(|&i| i > current)
        };
        if let Some(index) = next {
            self.app.set_selected_index(index);
            self.build_layout();
        } else {
            self.close_popover();
        }
    }

    pub(super) fn popover_press(&mut self, column: u16, row: u16) -> bool {
        let (width, height) = self.app.last_terminal_size();
        if column >= width.saturating_sub(crate::renderer::RESERVED_COLUMNS)
            || row >= height.saturating_sub(1)
        {
            return false;
        }
        if self.toast.browsing()
            || self
                .selected_menubar()
                .and_then(|id| self.menubars.visible(id))
                .is_some_and(|bar| bar.model.open_menu().is_some())
            || matches!(self.selectables.get(self.app.selected_index()), Some(Selectable::AlertDialogTrigger(t)) if t.open)
            || matches!(self.selectables.get(self.app.selected_index()), Some(Selectable::ContextMenuTrigger(t)) if t.open)
        {
            return false;
        }
        let line = row.checked_sub(CONTENT_START_ROW).map(usize::from);
        let point = Point::new(f32::from(column) + 0.5, f32::from(row) + 0.5);
        let inside = self.popovers.open() && !self.popovers.owner.outside(point, None);
        let Some(index) = line.and_then(|i| self.layout.get(i)).and_then(|line| {
            let logical = if line.buttons_rtl(self.core.tree(), &self.selectables) {
                width - 1 - column
            } else {
                column
            };
            line.control_at(logical.into(), &self.selectables)
        }) else {
            return inside || self.close_popover();
        };
        let item = &self.selectables[index];
        if !inside {
            if self.popovers.open() {
                return self.close_popover();
            }
            if trigger(self.core.tree(), item).is_none() || self.editing {
                return false;
            }
        }
        // The Combobox owns only its painted columns and requires a
        // matching release. A press on row padding must not activate it.
        if matches!(item, Selectable::Combobox(_)) {
            return true;
        }
        if matches!(item, Selectable::Menubar(_)) {
            return false;
        }
        if !enabled(item) {
            return true;
        }
        let checkbox = matches!(item, Selectable::Checkbox(_));
        self.stop_editing();
        self.app.set_selected_index(index);
        if checkbox {
            self.activate_selected();
        } else {
            self.handle_enter();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;
    use mikui_core::components::{Button, Menubar, MenubarMenu, Popover, TextField};

    #[test]
    fn exact_width_group_preserves_focus_and_the_last_button_hit() {
        use crossterm::style::Attribute;
        use mikui_core::components::ButtonGroup;
        use std::{cell::Cell, rc::Rc};

        let calls = Rc::new(Cell::new(0));
        let clicked = calls.clone();
        let mut app = Mikui::new().unwrap().child(
            Popover::new("Show", "Delivery").child(
                ButtonGroup::new()
                    .child(Button::new("Send").on_press(|| {}))
                    .child(
                        Button::new("Schedule").on_press(move || clicked.set(clicked.get() + 1)),
                    ),
            ),
        );
        // Indent + Send + Schedule takes exactly 24 columns. Only one row fits.
        let height = CONTENT_START_ROW + 2;
        app.handle_resize((25, height));
        app.handle_enter();
        assert!(matches!(app.layout[0], Line::ButtonGroup(_)));
        assert!(app.popover_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        let selected = app.app.selected_index();
        assert_eq!(app.selectables[selected].label(), "Schedule");
        app.handle_resize((24, height));
        assert_eq!(app.layout[0], Line::Button(selected));
        assert_eq!(app.app.selected_index(), selected);
        let frame = app.interactive_frame((24, height)).unwrap();
        let row = &frame.rows[usize::from(CONTENT_START_ROW)];
        let visible = crate::renderer::visible_spans(row, 23);
        let last = visible.last().unwrap();
        assert_eq!(last.content(), "[ Schedule ]");
        assert!(last.style().attributes.has(Attribute::Bold));
        app.handle_enter();
        assert_eq!(calls.get(), 1);
        assert!(!app.popover_press(23, CONTENT_START_ROW));
        assert!(app.popover_press(15, CONTENT_START_ROW));
        assert_eq!(calls.get(), 2);
        app.handle_resize((25, height));
        assert!(app.popover_press(23, CONTENT_START_ROW));
        assert_eq!(calls.get(), 3);

        // Switching direction mirrors the joined spans and the stacked rows.
        let root = app
            .core
            .tree()
            .get(app.core.tree().root())
            .unwrap()
            .children[0];
        app.core
            .tree_mut()
            .set_direction(root, Some(mikui_runtime::Direction::Rtl));
        app.handle_resize((25, height));
        assert!(app.popover_press(1, CONTENT_START_ROW));
        assert_eq!(calls.get(), 4);
        app.handle_resize((24, height));
        assert!(app.popover_press(19, CONTENT_START_ROW));
        assert_eq!(calls.get(), 5);
    }

    #[test]
    fn clipped_panel_follows_grouped_actions_across_reflow() {
        use mikui_core::components::ButtonGroup;
        use std::{cell::Cell, rc::Rc};

        let calls = Rc::new(Cell::new(0));
        let clicked = calls.clone();
        let mut app = Mikui::new().unwrap().child(
            Popover::new("Show", "History")
                .child(TextField::new("Name"))
                .child(
                    ButtonGroup::new()
                        .child(Button::new("Undo").on_press(|| {}))
                        .child(Button::new("Redo").disabled(true))
                        .separator()
                        .child(
                            Button::new("Reset").on_press(move || clicked.set(clicked.get() + 1)),
                        ),
                ),
        );
        // Only one content row fits. Tab past the field and disabled Redo.
        let height = CONTENT_START_ROW + 2;
        app.handle_resize((40, height));
        app.handle_enter();
        app.move_popover_cursor(false);
        app.move_popover_cursor(false);
        let reset = app.app.selected_index();
        assert_eq!(app.selectables[reset].label(), "Reset");
        assert!(matches!(&app.layout[0], Line::ButtonGroup(items) if items.contains(&Some(reset))));
        app.handle_resize((20, height));
        assert_eq!(app.layout[0], Line::Button(reset));
        app.handle_resize((40, height));
        // Four columns of indent, two eight-column buttons and a separator.
        for column in [12, 20, 30] {
            assert!(app.popover_press(column, CONTENT_START_ROW));
        }
        assert_eq!(calls.get(), 0);
        assert!(app.popover_press(21, CONTENT_START_ROW));
        assert_eq!(calls.get(), 1);
        assert!(app.close_popover());
        assert_eq!(app.app.selected_index(), 0);
    }

    #[test]
    fn nested_menu_owns_escape_and_tab_stays_in_the_panel() {
        let mut app = Mikui::new().unwrap().child(
            Popover::new("Show", "Settings")
                .child(Button::new("Unavailable").disabled(true))
                .child(Menubar::new("Commands").menu(MenubarMenu::new("File").item("Open")))
                .child(TextField::new("Width")),
        );
        app.handle_resize((80, 24));
        app.handle_enter();
        let menu = app.selected_menubar().unwrap();
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert!(app.handle_menubar_terminal_key(key(KeyCode::Enter)));
        assert_eq!(
            app.menubars.visible(menu).unwrap().model.open_menu(),
            Some(0)
        );
        assert!(app.handle_menubar_terminal_key(key(KeyCode::Esc)));
        assert!(app.popovers.open());
        assert!(app.handle_menubar_terminal_key(key(KeyCode::Tab)));
        assert!(matches!(
            app.selectables[app.app.selected_index()],
            Selectable::TextField(_)
        ));
        app.handle_resize((32, CONTENT_START_ROW + 4));
        assert!(app
            .layout
            .iter()
            .any(|row| row.any_control(|i| i == app.app.selected_index())));
        assert!(app.popover_key(key(KeyCode::Esc)));
        assert!(!app.popovers.open());
        assert_eq!(app.app.selected_index(), 0);
    }
}
