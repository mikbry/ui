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
        // A closing activation restores the cursor to the trigger while
        // the terminal may still be repeating the very same key press.
        if key.kind == KeyEventKind::Repeat
            && matches!(key.code, KeyCode::Enter | KeyCode::Char(' '))
        {
            return true;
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
        self.build_layout_following(Some(target));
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
    fn named_popup_exposes_its_actions_without_a_duplicate_trigger() {
        use super::super::{KeyCode, KeyEvent, KeyModifiers};
        use mikui_core::components::{MenuEntry, Menubar, MenubarPanel};
        let called = Rc::new(Cell::new(false));
        let flag = called.clone();
        let mut app = Mikui::new()
            .unwrap()
            .child(
                Menubar::new("Commands").dropdown(MenubarPanel::new("File").entries([
                    MenuEntry::new("Save"),
                    MenuEntry::new("Print").on_select(move || flag.set(true)),
                ])),
            );
        app.handle_resize((80, 24));
        let trigger = app.selectables[0].id();
        app.activate_selected();
        // The navigation layout starts at the panel's children. Also walk
        // the named container itself, as a child in a popup projection.
        let tree = app.core.tree();
        let panel = overlay::navigation_panel(tree).unwrap();
        let mut controls = Vec::new();
        crate::components::popover_rows(tree, panel, 80, &mut controls);
        let labels = controls
            .iter()
            .filter_map(|row| match row {
                crate::components::Selectable::Button(button) => Some(button.label.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(labels, ["Save", "Print"]);
        assert!(app.route_surface_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)));
        app.activate_selected();
        assert!(called.get());
        assert_eq!(app.selectables[app.app.selected_index()].id(), trigger);
    }

    #[test]
    fn end_reveals_the_final_action_before_enter_activates_it() {
        use super::super::{KeyCode, KeyEvent, KeyModifiers};
        use mikui_core::components::{DropdownMenu, MenuEntry};
        let activated = Rc::new(Cell::new(None));
        let mut app = Mikui::new()
            .unwrap()
            .child(
                DropdownMenu::new(Button::new("Open")).entries((1..=15).map(|i| {
                    let activated = activated.clone();
                    MenuEntry::new(format!("Action {i}")).on_select(move || activated.set(Some(i)))
                })),
            );
        app.handle_resize((80, 12));
        app.handle_enter();
        let selected = |app: &Mikui| {
            app.selectables[app.app.selected_index()]
                .label()
                .to_string()
        };
        assert_eq!(selected(&app), "Action 1");
        assert!(app.selectables.iter().all(|row| row.label() != "Action 15"));

        assert!(app.route_surface_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)));
        assert_eq!(selected(&app), "Action 15");
        assert!(app.route_surface_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE)));
        assert_eq!(selected(&app), "Action 1");
        assert!(app.route_surface_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)));
        assert!(app.route_surface_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));
        assert_eq!(activated.get(), Some(15));
        assert_eq!(selected(&app), "Open");
    }

    #[test]
    fn repeated_activation_does_not_reopen_the_menu() {
        use super::super::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
        use mikui_core::components::{DropdownMenu, MenuEntry};

        for code in [KeyCode::Enter, KeyCode::Char(' ')] {
            let calls = Rc::new(Cell::new(0));
            let counter = calls.clone();
            let mut app =
                Mikui::new()
                    .unwrap()
                    .child(DropdownMenu::new(Button::new("Open")).entries([
                        MenuEntry::new("Action").on_select(move || counter.set(counter.get() + 1)),
                    ]));
            app.handle_resize((80, 24));
            app.handle_enter();
            assert!(app.route_surface_key(KeyEvent::new(code, KeyModifiers::NONE)));
            assert!(app.route_surface_key(KeyEvent::new_with_kind(
                code,
                KeyModifiers::NONE,
                KeyEventKind::Repeat,
            )));
            assert_eq!(calls.get(), 1);
            assert!(overlay::navigation_panel(app.core.tree()).is_none());
            app.handle_enter();
            assert!(overlay::navigation_panel(app.core.tree()).is_some());
        }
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

    /// A terminal is wider than any breakpoint, so only the wide edge's close
    /// button is a control.
    #[test]
    fn a_drawers_close_button_is_a_control_only_where_it_is_shown() {
        use mikui_core::components::drawer::Edge;
        for (side, wide, controls) in [
            (Edge::Bottom, Edge::Bottom, 0),
            (Edge::Center, Edge::Bottom, 0),
            (Edge::Bottom, Edge::Center, 1),
        ] {
            let drawer = Drawer::new(Button::new("Open"), "Title")
                .side(side)
                .wide_side(wide);
            let mut app = Mikui::new().unwrap().child(drawer);
            app.handle_resize((80, 24));
            app.handle_enter();
            assert_eq!(app.selectables.len(), controls, "{side:?} to {wide:?}");
        }
    }
}
