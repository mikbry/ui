//! Terminal navigation for retained floating surfaces. Core owns the stack.
use super::Mikui;
use crate::components::SelectableId;
use mikui_core::components::overlay::{self, Bounds};
use mikui_runtime::NodeId;

impl Mikui {
    pub(super) fn surface_bounds(&self) -> Bounds {
        // Match walk_children's responsive visibility probe. Terminal columns
        // are not CSS pixels. The console uses a page instead of the pixel rect.
        Bounds {
            x: 0.,
            y: 0.,
            width: f32::MAX,
            height: f32::from(self.app.last_terminal_size().1),
        }
    }

    pub(super) fn route_surface_key(&mut self, key: super::KeyEvent) -> bool {
        use super::{KeyCode, KeyEventKind};
        let Some(crate::components::Selectable::Button(button)) =
            self.selectables.get(self.app.selected_index())
        else {
            return false;
        };
        let node = button.node;
        if !overlay::routed(self.core.tree(), node) || button.disabled {
            return false;
        }
        let is_row = matches!(
            self.core.tree().get(node).map(|n| &n.kind),
            Some(mikui_runtime::NodeKind::View(_))
        );
        let mut buf = [0; 4];
        let name = match key.code {
            KeyCode::Up => "ArrowUp",
            KeyCode::Down => "ArrowDown",
            _ if !is_row => return false,
            KeyCode::Left => "ArrowLeft",
            KeyCode::Right => "ArrowRight",
            KeyCode::Home => "Home",
            KeyCode::End => "End",
            KeyCode::Tab | KeyCode::BackTab => "Tab",
            KeyCode::Enter => "Enter",
            KeyCode::Char(c) => c.encode_utf8(&mut buf),
            _ => return false,
        };
        if key.kind == KeyEventKind::Repeat && matches!(name, "Enter" | " ") {
            return true;
        }
        let bounds = self.surface_bounds();
        if let Some(target) = overlay::route(
            self.core.tree_mut(),
            node,
            overlay::Input::Key(name),
            bounds,
        ) {
            self.project_surface(target);
            return true;
        }
        is_row
    }

    pub(super) fn activate_surface(&mut self, button: NodeId) -> bool {
        let bounds = self.surface_bounds();
        let Some(target) = overlay::activate(self.core.tree_mut(), button, bounds) else {
            return false;
        };
        self.project_surface(target);
        true
    }

    pub(super) fn dismiss_surface(&mut self) -> bool {
        let Some(target) = overlay::dismiss(self.core.tree_mut(), false) else {
            return false;
        };
        self.project_surface(target);
        true
    }

    fn project_surface(&mut self, target: NodeId) {
        self.stop_editing();
        self.build_layout();
        if let Some(index) = self
            .selectables
            .iter()
            .position(|item| item.id() == SelectableId::Node(target))
        {
            self.focus_control(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Button, Drawer};
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn anchored_views_are_selectable_and_route_keys_to_core() {
        use super::super::{KeyCode, KeyEvent, KeyModifiers};
        use mikui_core::components::{DropdownMenu, MenuEntry};
        let calls = Rc::new(Cell::new(0));
        let counter = calls.clone();
        let mut app = Mikui::new()
            .unwrap()
            .child(DropdownMenu::new(Button::new("Open")).entries([
                MenuEntry::new("Choice").checkbox(false),
                MenuEntry::new("Disabled").disabled(true),
                MenuEntry::new("More").submenu([
                    MenuEntry::new("Action").on_select(move || counter.set(counter.get() + 1)),
                ]),
            ]));
        app.handle_resize((80, 24));
        let trigger = app.selectables[0].id();
        app.activate_selected();
        assert_eq!(app.selectables.len(), 3);
        app.activate_selected();
        assert!(
            matches!(&app.selectables[0],crate::components::Selectable::Button(b) if b.label=="[x] Choice")
        );
        for code in [KeyCode::Down, KeyCode::Right] {
            assert!(app.route_surface_key(KeyEvent::new(code, KeyModifiers::NONE)));
        }
        assert_eq!(app.selectables.len(), 1);
        app.activate_selected();
        assert_eq!(calls.get(), 1);
        assert_eq!(app.selectables[app.app.selected_index()].id(), trigger);
    }

    #[test]
    fn modal_page_confines_the_cursor_and_restores_each_trigger() {
        let saved = Rc::new(Cell::new(0));
        let calls = saved.clone();
        let child = Drawer::new(Button::new("More"), "Nested")
            .close(Button::new("Done").on_press(move || calls.set(calls.get() + 1)));
        let mut app = Mikui::new()
            .unwrap()
            .child(Button::new("Outside").on_press(|| {}))
            .child(
                Drawer::new(Button::new("Open"), "First")
                    .footer(child)
                    .close(Button::new("Cancel")),
            );
        app.handle_resize((80, 24));
        app.focus_control(1);
        let trigger = app.selectables[1].id();
        app.activate_selected();
        assert_eq!(app.selectables.len(), 2);
        assert!(app.selectables.iter().all(|c| c.id() != trigger));
        let nested = app.selectables[app.app.selected_index()].id();
        app.activate_selected();
        assert_eq!(app.selectables.len(), 1);
        app.activate_selected();
        assert_eq!(saved.get(), 1);
        assert_eq!(app.selectables[app.app.selected_index()].id(), nested);
        assert!(app.dismiss_surface());
        assert_eq!(app.selectables[app.app.selected_index()].id(), trigger);
        assert!(!app.dismiss_surface());
    }
}
