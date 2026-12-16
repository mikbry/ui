use super::{menubar::BarLayout, Mikui, CONTENT_START_ROW};
use crate::{
    components::{Line, Selectable},
    renderer::frame::FrameOutput,
    terminal_text::{column_width, fit_to_columns},
};
use crossterm::{
    event::{
        KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    },
    style::Stylize,
};
use mikui_core::{
    components::context_menu as menu,
    geometry::{Point, Size},
};
use mikui_runtime::NodeId;

struct Trigger {
    index: usize,
    node: NodeId,
    row: u16,
    columns: std::ops::Range<u16>,
}

#[derive(Default)]
pub(super) struct ContextMenus {
    triggers: Vec<Trigger>,
    popup: Option<(NodeId, Point)>,
    pub armed: Option<NodeId>,
}

impl ContextMenus {
    pub fn open(&self) -> bool {
        self.popup.is_some()
    }
    pub fn visible(&self) -> bool {
        !self.triggers.is_empty()
    }
}

struct Row {
    item: Option<NodeId>,
    columns: std::ops::Range<u16>,
    row: u16,
    text: String,
    focused: bool,
}

impl Mikui {
    pub(super) fn sync_context_menus(&mut self) {
        let (width, height) = self.app.last_terminal_size();
        let triggers = &mut self.context.triggers;
        triggers.clear();
        for (row, line) in (CONTENT_START_ROW..height.saturating_sub(1)).zip(&self.layout) {
            BarLayout::new(row, width).visit(line, &mut |line, layout| {
                let Line::ContextMenuTrigger(index) = *line else {
                    return;
                };
                let Some(Selectable::ContextMenuTrigger(trigger)) = self.selectables.get(index)
                else {
                    return;
                };
                let len = (column_width(&trigger.label) + 4).min(layout.width);
                if trigger.disabled || len <= 3 || layout.left + len >= usize::from(width) {
                    return;
                }
                triggers.push(Trigger {
                    index,
                    node: trigger.node,
                    row,
                    columns: layout.left as u16..(layout.left + len) as u16,
                });
            });
        }
        if let Some((id, _)) = self.context.popup {
            if !triggers
                .iter()
                .any(|t| t.node == id && t.index == self.app.selected_index())
                || !menu::is_context_menu_open(self.core.tree(), id)
            {
                self.context.popup = None;
                self.context.armed = None;
                if menu::close_context_menu(self.core.tree_mut(), id) {
                    self.build_layout_pass(None);
                }
            }
        }
    }

    fn invoke_context(&mut self, index: usize, point: Option<Point>) {
        let Some(trigger) = self.context.triggers.iter().find(|t| t.index == index) else {
            return;
        };
        let id = trigger.node;
        let anchor = point.unwrap_or_else(|| {
            Point::new(trigger.columns.start as f32, f32::from(trigger.row + 1))
        });
        if menu::open_floating(self.core.tree_mut(), id, point.is_some()) {
            self.context.popup = Some((id, anchor));
            self.app.set_selected_index(index);
            self.sync_focused_scroll_area();
            self.build_layout();
        }
    }

    pub(super) fn context_key(&mut self, key: KeyEvent) -> bool {
        if self.editing || self.toast.browsing() || self.toast.held_press() {
            return false;
        }
        let invoke = (key.code == KeyCode::F(10) && key.modifiers == KeyModifiers::SHIFT)
            || (key.code == KeyCode::Menu && key.modifiers.is_empty());
        if invoke
            && matches!(
                self.selectables.get(self.app.selected_index()),
                Some(Selectable::ContextMenuTrigger(_))
            )
        {
            if key.kind == KeyEventKind::Press && !self.context.open() {
                self.invoke_context(self.app.selected_index(), None);
            }
            return true;
        }
        let Some((id, _)) = self.context.popup else {
            return false;
        };
        if key.code == KeyCode::Esc {
            self.close_selected_context_menu();
            return true;
        }
        if !key.modifiers.is_empty() || self.context.armed.is_some() {
            return true;
        }
        match key.code {
            KeyCode::Enter | KeyCode::Char(' ') => {
                if key.kind == KeyEventKind::Press
                    && menu::highlighted_item_id(self.core.tree(), id).is_some()
                {
                    self.confirm_context_menu();
                }
            }
            _ => self.handle_context_menu_key(key.code, key.kind),
        }
        true
    }

    // One projection supplies both presenters and pointer hit testing.
    fn context_rows(&self) -> Vec<Row> {
        let Some((id, point)) = self.context.popup else {
            return Vec::new();
        };
        let Some(list) = menu::model(self.core.tree(), id) else {
            return Vec::new();
        };
        let (width, height) = self.app.last_terminal_size();
        let (width, height) = (
            usize::from(width.saturating_sub(1)),
            usize::from(height.saturating_sub(1)),
        );
        let count = list.len().max(1).min(height);
        let first = (list.selected_index().unwrap_or(0) + 1).saturating_sub(count);
        let columns = list
            .items()
            .iter()
            .map(|row| column_width(row.label()) + 2)
            .max()
            .unwrap_or(15)
            .min(width);
        let rect = menu::popup_rect(
            point,
            Size::new(columns as f32, count as f32),
            Size::new(width as f32, height as f32),
            1.,
        );
        let left = rect.origin.x as u16;
        let ids = menu::item_ids(self.core.tree(), id);
        (0..count)
            .map(|offset| {
                let index = first + offset;
                let command = list.items().get(index);
                let focused = list.is_selected(index);
                let item = ids
                    .get(index)
                    .copied()
                    .filter(|_| !list.is_item_disabled(index));
                let marker = if focused {
                    "> "
                } else if item.is_none() {
                    "- "
                } else {
                    "  "
                };
                let label = command
                    .map_or("(No commands)", |row| row.label())
                    .replace(char::is_control, " ");
                let mut text = fit_to_columns(&format!("{marker}{label}"), columns);
                text.push_str(&" ".repeat(columns.saturating_sub(column_width(&text))));
                Row {
                    item,
                    columns: left..left + columns as u16,
                    row: rect.origin.y as u16 + offset as u16,
                    text,
                    focused,
                }
            })
            .collect()
    }

    pub(super) fn paint_context_menu(
        &self,
        output: &mut impl FrameOutput,
    ) -> std::io::Result<bool> {
        for row in self.context_rows() {
            let text = if row.focused {
                row.text.black().on_white().bold()
            } else if row.item.is_none() {
                row.text.dark_grey()
            } else {
                row.text.white()
            };
            output.print_styled(row.columns.start, row.row, text)?;
        }
        Ok(self.context.open())
    }

    pub(super) fn context_mouse(&mut self, event: MouseEvent) -> bool {
        if self.editing || self.toast.browsing() || self.toast.held_press() {
            return false;
        }
        let (x, y) = (event.column, event.row);
        if let Some((id, _)) = self.context.popup {
            let rows = self.context_rows();
            let hit = rows
                .iter()
                .find(|row| row.row == y && row.columns.contains(&x));
            let item = hit.and_then(|row| row.item);
            if !event.modifiers.is_empty() {
                self.context.armed = None;
                return true;
            }
            if self.context.armed.is_some()
                && event.kind == MouseEventKind::Down(MouseButton::Right)
            {
                return true;
            }
            match event.kind {
                MouseEventKind::Down(_) if hit.is_none() => self.close_selected_context_menu(),
                MouseEventKind::Down(MouseButton::Left) => self.context.armed = item,
                MouseEventKind::Up(MouseButton::Left) => {
                    if let Some(item) = self
                        .context
                        .armed
                        .take()
                        .filter(|armed| Some(*armed) == item)
                    {
                        if menu::can_select(self.core.tree(), id, item) {
                            menu::set_highlighted(self.core.tree_mut(), id, item);
                            self.confirm_context_menu();
                        }
                    }
                }
                MouseEventKind::Drag(_) => self.context.armed = None,
                _ => {}
            }
            return true;
        }
        if event.kind != MouseEventKind::Down(MouseButton::Right) || !event.modifiers.is_empty() {
            return false;
        }
        if self
            .selected_menubar()
            .and_then(|id| self.menubars.visible(id))
            .is_some_and(|s| s.model.open_menu().is_some())
            || self.selectables.iter().any(|s| {
                matches!(s, Selectable::AlertDialogTrigger(t) if t.open)
                    || matches!(s, Selectable::ContextMenuTrigger(t) if t.open)
            })
        {
            return false;
        }
        if let Some(t) = self
            .context
            .triggers
            .iter()
            .find(|t| t.row == y && t.columns.contains(&x))
        {
            self.invoke_context(t.index, Some(Point::new(x as f32, y as f32)));
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Button, Combobox, ContextMenu};
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn secondary_press_cannot_open_a_trigger_behind_combobox_results() {
        let mut app = Mikui::new()
            .unwrap()
            .child(Combobox::new("Fruit").item("Apple").item("Pear"))
            .child(ContextMenu::new("Document").item("Copy"));
        app.handle_resize((30, 8));
        app.handle_enter();
        assert!(app.open_combobox().is_some());
        let trigger = &app.context.triggers[0];
        let press = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: trigger.columns.start,
            row: trigger.row,
            modifiers: KeyModifiers::NONE,
        };
        app.handle_mouse(press);
        assert!(app.open_combobox().is_none());
        assert!(!app.context.open());
        assert_eq!(app.app.selected_index(), 0);
        app.handle_mouse(press);
        assert!(app.context.open());
        assert_eq!(app.app.selected_index(), 1);
    }

    #[test]
    fn only_a_visible_enabled_trigger_accepts_a_fresh_unmodified_menu_key_or_shift_f10() {
        let calls = Rc::new(Cell::new(None));
        let record = calls.clone();
        let mut app = Mikui::new()
            .unwrap()
            .child(
                ContextMenu::new("Commands")
                    .item_disabled("Cut")
                    .item("Copy")
                    .on_select(move |i| record.set(Some(i))),
            )
            .child(Button::new("Outside"));
        app.handle_resize((30, 6));
        let mut key = KeyEvent::new(KeyCode::F(10), KeyModifiers::NONE);
        assert!(!app.context_key(key));
        key.modifiers = KeyModifiers::SHIFT;
        key.kind = KeyEventKind::Repeat;
        assert!(app.context_key(key));
        assert!(!app.context.open());
        key.kind = KeyEventKind::Press;
        assert!(app.context_key(key));
        assert!(app.context_rows()[1].focused);
        assert_eq!(app.layout.len(), 2);
        app.handle_resize((30, 3));
        assert!(!app.context.open());
        let menu = KeyEvent::new(KeyCode::Menu, KeyModifiers::NONE);
        app.context_key(menu);
        assert!(!app.context.open());
        app.handle_resize((30, 6));
        app.context_key(menu);
        app.context_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(calls.get(), Some(1));
        assert!(!app.context.open());
        assert_eq!(app.app.selected_index(), 0);
    }
}
