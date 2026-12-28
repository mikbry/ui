//! Translate terminal input for controls that share a Core ViewInput binding.
use super::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, Mikui, Selectable};
use crate::components::SelectableId;
use mikui_core::components::slider;
use mikui_core::components::view_input::{shifted_key, ViewEvent, ViewInput, ViewResponse};
use mikui_runtime::{AppTree, NodeId};

// Terminal columns do not represent CSS pixels. Match the walker's visibility probe.
const VIEWPORT: f32 = f32::INFINITY;

pub(super) fn resize(tree: &mut AppTree) {
    ViewInput::resize_all(tree, VIEWPORT);
}

impl Mikui {
    fn selected_view_input(&self) -> Option<(NodeId, NodeId)> {
        let tree = self.core.tree();
        let selected = self.selectables.get(self.app.selected_index())?;
        let SelectableId::Node(id) = selected.id() else {
            return None;
        };
        let node = tree.get(id)?;
        if tree.is_hidden_at_viewport(id, VIEWPORT)
            || mikui_runtime::tree_access_semantics(tree, node).disabled
            || matches!(selected, Selectable::Button(button) if button.disabled)
        {
            return None;
        }
        Some((id, ViewInput::owner(tree, id, false)?))
    }

    /// Send `key` to the owner of `id`, if it has one that takes it.
    pub(super) fn press_on_owner(&mut self, id: NodeId, key: &str) -> bool {
        let Some(root) = ViewInput::owner(self.core.tree(), id, false) else {
            return false;
        };
        self.dispatch_view_input(id, root, ViewEvent::Key(id, key))
    }

    pub(super) fn handle_view_input_key(&mut self, event: KeyEvent) -> bool {
        let Some((id, root)) = self.selected_view_input() else {
            return false;
        };
        if event.kind == KeyEventKind::Release {
            return false;
        }
        // The row of a slider's only thumb keeps the keys of any slider row;
        // among several, the plain arrows adjust or move the cursor too. A
        // composition that owns a thumb takes its keys as any control does.
        if let Some(Selectable::Slider(row)) = self.selectables.get(self.app.selected_index()) {
            let tree = self.core.tree();
            let arrow = matches!(
                event.code,
                KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right
            );
            let above = |id| tree.get(id).and_then(|node| node.parent);
            let plain = above(row.node).and_then(above) == Some(root);
            let keeps = slider::read(tree, row.node).is_some_and(|read| {
                if read.thumbs.len() == 1 {
                    plain
                } else {
                    arrow && event.modifiers.is_empty()
                }
            });
            if keeps {
                return false;
            }
        }
        let mut character = [0; 4];
        let key = match (event.code, event.modifiers) {
            (KeyCode::Tab | KeyCode::BackTab, KeyModifiers::NONE | KeyModifiers::SHIFT)
                if self.selectables.len() > 1 =>
            {
                self.step_cursor(
                    event.code == KeyCode::BackTab || event.modifiers == KeyModifiers::SHIFT,
                );
                return true;
            }
            (KeyCode::Enter, KeyModifiers::CONTROL) => "Control+Enter",
            (_, modifiers) if !modifiers.difference(KeyModifiers::SHIFT).is_empty() => {
                return false
            }
            (KeyCode::Up, _) => "ArrowUp",
            (KeyCode::Down, _) => "ArrowDown",
            (KeyCode::Left, _) => "ArrowLeft",
            (KeyCode::Right, _) => "ArrowRight",
            (KeyCode::Home, _) => "Home",
            (KeyCode::End, _) => "End",
            (KeyCode::Enter, _) => "Enter",
            (KeyCode::Esc, _) => "Escape",
            (KeyCode::Char(c), _) => c.encode_utf8(&mut character),
            _ => return false,
        };
        if event.kind == KeyEventKind::Repeat
            && (matches!(key, " " | "Enter")
                || ViewInput::consume_repeat(self.core.tree(), id, key))
        {
            return true;
        }
        let shifted = (event.modifiers == KeyModifiers::SHIFT)
            .then(|| shifted_key(key))
            .flatten();
        shifted.is_some_and(|key| self.dispatch_view_input(id, root, ViewEvent::Key(id, key)))
            || self.dispatch_view_input(id, root, ViewEvent::Key(id, key))
    }

    pub(super) fn activate_view_input(&mut self) -> bool {
        self.selected_view_input()
            .is_some_and(|(id, root)| self.dispatch_view_input(id, root, ViewEvent::Activate(id)))
    }

    fn dispatch_view_input(&mut self, id: NodeId, root: NodeId, event: ViewEvent<'_>) -> bool {
        let (focus, notify) = {
            let tree = self.core.tree_mut();
            let response = tree.binding::<ViewResponse>(root).cloned();
            if !ViewInput::dispatch(tree, root, event, VIEWPORT) {
                return false;
            }
            if let Some(response) = &response {
                response.take_overlay_change();
            }
            (
                response
                    .as_ref()
                    .and_then(ViewResponse::take_focus)
                    .or_else(|| ViewInput::focus_target(tree, id)),
                response.and_then(|response| response.take_notification()),
            )
        };
        if let Some(notify) = notify {
            notify();
        }
        self.build_layout_following(focus);
        if let Some(target) = focus {
            let tree = self.core.tree();
            if let Some(index) = self.selectables.iter().position(|item| {
                matches!(item.id(), SelectableId::Node(id) if mikui_core::components::overlay::contains(tree, target, id))
            }) {
                self.focus_control(index);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Button, RadioGroup, RadioItem, View};
    use mikui_runtime::Direction;
    use std::{cell::RefCell, rc::Rc};

    fn selected(app: &Mikui) -> &str {
        app.selectables[app.app.selected_index()].label()
    }

    #[test]
    fn terminal_arrows_move_the_roving_cursor_and_defer_the_callback() {
        let changes = Rc::new(RefCell::new(Vec::new()));
        let observed = changes.clone();
        let mut app = Mikui::new().unwrap().child(
            View::new().direction(Direction::Rtl).child(
                RadioGroup::fields("Days")
                    .item(RadioItem::new("a", "A"))
                    .item(RadioItem::new("b", "B").disabled(true))
                    .item(RadioItem::new("c", "C"))
                    .item(RadioItem::new("d", "D"))
                    .default_value("a")
                    .on_change(move |value| observed.borrow_mut().push(value.to_owned())),
            ),
        );
        app.handle_resize((80, 24));
        assert_eq!(selected(&app), "[x] A");
        assert!(app.handle_view_input_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE)));
        assert_eq!(selected(&app), "[x] D");
        assert!(app.handle_view_input_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        assert_eq!(selected(&app), "[x] C");
        assert!(app.handle_view_input_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        assert_eq!(selected(&app), "[x] A");
        assert_eq!(&*changes.borrow(), &["d", "c", "a"]);
    }

    #[test]
    fn terminal_activation_and_tab_use_the_live_control() {
        let changes = Rc::new(RefCell::new(Vec::new()));
        let observed = changes.clone();
        let mut app = Mikui::new()
            .unwrap()
            .child(Button::new("Before").on_press(|| {}))
            .child(
                RadioGroup::fields("Days")
                    .item(RadioItem::new("a", "A"))
                    .item(RadioItem::new("b", "B"))
                    .on_change(move |value| observed.borrow_mut().push(value.to_owned())),
            )
            .child(Button::new("After").on_press(|| {}));
        app.handle_resize((80, 24));
        app.step_cursor(false);
        assert_eq!(selected(&app), "[ ] A");
        app.activate_selected();
        assert_eq!(selected(&app), "[x] A");
        assert!(app.handle_view_input_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
        assert_eq!(selected(&app), "[x] B");
        assert!(app.handle_view_input_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        assert_eq!(selected(&app), "After");
        app.step_cursor(true);
        assert_eq!(selected(&app), "[x] B");
        assert!(app.handle_view_input_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)));
        assert_eq!(selected(&app), "Before");
        assert_eq!(&*changes.borrow(), &["a", "b"]);
    }

    #[test]
    fn every_thumb_of_a_slider_has_a_row_that_keys_move() {
        use mikui_core::components::{slider, Slider};
        let mut app = Mikui::new().unwrap().child(
            Slider::new()
                .max(100.0)
                .step(1.0)
                .values([20.0, 50.0, 80.0]),
        );
        app.handle_resize((80, 24));
        let ids: Vec<_> = app
            .selectables
            .iter()
            .filter_map(|item| match item {
                Selectable::Slider(slider) => Some(slider.node),
                _ => None,
            })
            .collect();
        assert_eq!(ids.len(), 3);
        let values = |app: &Mikui| slider::read(app.core.tree(), ids[0]).unwrap().values;
        let press = |app: &mut Mikui, code, modifiers| {
            app.handle_view_input_key(KeyEvent::new(code, modifiers))
        };
        // Plain Up and Down stay with the cursor.
        assert!(!press(&mut app, KeyCode::Down, KeyModifiers::NONE));
        assert!(press(&mut app, KeyCode::Tab, KeyModifiers::NONE));
        assert!(press(&mut app, KeyCode::Right, KeyModifiers::SHIFT));
        assert_eq!(values(&app), [20.0, 60.0, 80.0]);
        assert!(press(&mut app, KeyCode::End, KeyModifiers::NONE));
        assert_eq!(values(&app), [20.0, 80.0, 80.0]);
        app.adjust_selected(false);
        assert_eq!(values(&app), [20.0, 79.0, 80.0]);
        let rows = app.selectables.iter().filter_map(|item| match item {
            Selectable::Slider(slider) => Some(slider.value),
            _ => None,
        });
        assert_eq!(rows.collect::<Vec<_>>(), [20.0, 79.0, 80.0]);
    }

    #[test]
    fn a_controlled_progress_follows_its_slider_row() {
        use mikui_core::components::{ControlledProgress, Progress, Slider};
        let mut app = Mikui::new().unwrap().child(ControlledProgress::new(
            Progress::new("Upload").show_value(true),
            Slider::new().max(100.0).step(1.0).value(20.0),
        ));
        app.handle_resize((80, 24));
        // The progress owns the thumb, so every arrow still moves it.
        assert!(app.handle_view_input_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
        app.adjust_selected(false);
        app.adjust_selected(true);
        let tree = app.core.tree();
        let shows = tree.nodes().any(|node| {
            matches!(&node.kind, mikui_runtime::NodeKind::Text(text) if text.content.contains("21"))
        });
        assert!(shows, "the progress follows");
    }

    #[test]
    fn a_single_thumbs_row_leaves_every_key_to_the_screen() {
        use mikui_core::components::Slider;
        let mut app = Mikui::new().unwrap().child(Slider::new().value(0.5));
        app.handle_resize((80, 24));
        for (code, modifiers) in [
            (KeyCode::Tab, KeyModifiers::NONE),
            (KeyCode::Home, KeyModifiers::NONE),
            (KeyCode::Up, KeyModifiers::SHIFT),
            (KeyCode::Right, KeyModifiers::SHIFT),
            (KeyCode::Down, KeyModifiers::NONE),
        ] {
            assert!(!app.handle_view_input_key(KeyEvent::new(code, modifiers)));
        }
    }
}
