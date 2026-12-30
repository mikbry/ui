//! #1427: Left and Right in a right-to-left editor. The expected offsets are
//! those of Chrome's own `dir="rtl"` input and textarea.

use super::*;
use crate::platform::KeyCode;
use crate::WgpuRendererRegistry;
use mikui_core::components::input_otp::InputOtp;
use mikui_core::components::{
    Command, InputGroup, InputGroupAlign, Mikui, TextField, Textarea, View,
};
use mikui_runtime::{Direction, TextFieldKind};

const LEFT: KeyCode = KeyCode::ArrowLeft;
const RIGHT: KeyCode = KeyCode::ArrowRight;
const VALUES: [&str; 3] = ["abc", "שלום", "ab שלום"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Editor {
    Field,
    Area,
    Grouped,
    Telephone,
    Password,
}

struct Page {
    app: WgpuApp,
    id: NodeId,
    area: bool,
}

impl Page {
    fn new(editor: Editor, direction: Direction) -> Self {
        let child = View::new().direction(direction);
        let child = match editor {
            Editor::Field => child.child(TextField::new("")),
            Editor::Area => child.child(Textarea::new("")),
            Editor::Grouped => child.child(
                InputGroup::new(TextField::new("")).addon(InputGroupAlign::InlineStart, "https://"),
            ),
            Editor::Telephone => child.child(TextField::new("").kind(TextFieldKind::Tel)),
            Editor::Password => child.child(TextField::new("").kind(TextFieldKind::Password)),
        };
        let mut app = WgpuApp::with_app_tree(
            Mikui::new().child(child),
            WgpuRendererRegistry::with_defaults(),
        );
        app.rebuild_scene_from_tree();
        let area = editor == Editor::Area;
        let id = {
            let core = app.core.as_ref().unwrap().borrow();
            let tree = core.tree();
            let found = tree.nodes().find(|n| match &n.kind {
                NodeKind::TextField(_) => !area,
                NodeKind::Custom { type_name, .. } => area && type_name == "textarea",
                _ => false,
            });
            found.expect("editor").id
        };
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .focus_text_field(id);
        Self { app, id, area }
    }

    fn set(&mut self, value: &str, caret: usize, anchor: Option<usize>) {
        let mut core = self.app.core.as_ref().unwrap().borrow_mut();
        if self.area {
            mikui_core::components::textarea::edit(core.tree_mut(), self.id, |state| {
                *state = mikui_core::headless::TextareaEditState::from_parts(value, caret, anchor);
            });
        } else {
            core.tree_mut()
                .edit_text_field(self.id, value, caret, anchor);
        }
    }

    fn press(&mut self, key: KeyCode, shift: bool) -> (usize, Option<usize>) {
        self.app.shift_held = shift;
        let key = PhysicalKey::Code(key);
        assert!(if self.area {
            self.app.apply_focused_textarea_key(key, None)
        } else {
            self.app.apply_focused_text_field_key(key, None)
        });
        let core = self.app.core.as_ref().unwrap().borrow();
        match &core.tree().get(self.id).unwrap().kind {
            NodeKind::TextField(f) => (f.caret, f.anchor),
            NodeKind::Custom { props, .. } => (
                props["caret"].as_u64().unwrap() as usize,
                props["anchor"].as_u64().map(|a| a as usize),
            ),
            _ => unreachable!(),
        }
    }

    /// Where `key` leaves a selection of `from..to`, made in either direction.
    fn collapse(&mut self, value: &str, from: usize, to: usize, key: KeyCode) -> usize {
        let mut ends = [(to, from), (from, to)].map(|(caret, anchor)| {
            self.set(value, caret, Some(anchor));
            let (caret, anchor) = self.press(key, false);
            assert_eq!(anchor, None);
            caret
        });
        ends.sort_unstable();
        assert_eq!(ends[0], ends[1], "{value} {from}..{to} {key:?}");
        ends[0]
    }
}

/// The offset after the first character, the next one and the last.
fn steps(value: &str) -> (usize, usize, usize) {
    let mut offsets = value.char_indices().map(|(at, _)| at).skip(1);
    (
        offsets.next().unwrap(),
        offsets.next().unwrap(),
        value.len(),
    )
}

#[test]
fn left_moves_forward_through_a_right_to_left_editor() {
    for editor in [Editor::Field, Editor::Area, Editor::Grouped] {
        let mut page = Page::new(editor, Direction::Rtl);
        for value in VALUES {
            let (first, second, end) = steps(value);
            let case = format!("{editor:?} {value}");
            page.set(value, first, None);
            assert_eq!(page.press(LEFT, false), (second, None), "{case}");
            assert_eq!(page.press(RIGHT, false), (first, None), "{case}");
            assert_eq!(page.press(LEFT, true), (second, Some(first)), "{case}");
            page.set(value, first, None);
            assert_eq!(page.press(RIGHT, true), (0, Some(first)), "{case}");
            page.set(value, 0, None);
            assert_eq!(page.press(RIGHT, false), (0, None), "{case}");
            assert_eq!(page.press(LEFT, false), (first, None), "{case}");
            page.set(value, end, None);
            assert_eq!(page.press(LEFT, false), (end, None), "{case}");
        }
    }
}

#[test]
fn a_selection_collapses_to_the_side_of_the_key_right_to_left() {
    for editor in [Editor::Field, Editor::Area, Editor::Grouped] {
        let mut page = Page::new(editor, Direction::Rtl);
        // Left-to-right letters keep their own left and right.
        assert_eq!(page.collapse("abc", 0, 3, LEFT), 0, "{editor:?}");
        assert_eq!(page.collapse("abc", 0, 3, RIGHT), 3, "{editor:?}");
        for value in ["שלום", "ab שלום"] {
            assert_eq!(page.collapse(value, 0, value.len(), LEFT), value.len());
            assert_eq!(page.collapse(value, 0, value.len(), RIGHT), 0);
        }
        // The space after "ab" belongs to the right-to-left line.
        assert_eq!(page.collapse("ab שלום", 0, 2, LEFT), 2);
        assert_eq!(page.collapse("ab שלום", 0, 2, RIGHT), 0);
        assert_eq!(page.collapse("sk-.", 0, 4, LEFT), 4);
        assert_eq!(page.collapse("ab 12", 0, 5, LEFT), 0);
    }
    // Each line of a textarea by itself.
    let mut page = Page::new(Editor::Area, Direction::Rtl);
    let value = "abc\nשלו";
    assert_eq!(page.collapse(value, 0, 3, LEFT), 0);
    assert_eq!(page.collapse(value, 4, value.len(), LEFT), value.len());
    assert_eq!(page.collapse(value, 1, 8, LEFT), 8);
    // A password shows bullets, which follow the line.
    let mut page = Page::new(Editor::Password, Direction::Rtl);
    assert_eq!(page.collapse("abc", 0, 3, LEFT), 3);
}

#[test]
fn the_arrows_are_as_before_left_to_right_and_in_a_telephone_field() {
    for (editor, direction) in [
        (Editor::Field, Direction::Ltr),
        (Editor::Area, Direction::Ltr),
        (Editor::Grouped, Direction::Ltr),
        (Editor::Telephone, Direction::Ltr),
        (Editor::Telephone, Direction::Rtl),
    ] {
        let mut page = Page::new(editor, direction);
        for value in VALUES {
            let (first, second, end) = steps(value);
            let case = format!("{editor:?} {direction:?} {value}");
            page.set(value, first, None);
            assert_eq!(page.press(LEFT, false), (0, None), "{case}");
            page.set(value, first, None);
            assert_eq!(page.press(RIGHT, true), (second, Some(first)), "{case}");
            assert_eq!(page.collapse(value, 0, end, LEFT), 0, "{case}");
        }
    }
}

/// The query of a command palette is not laid out right to left.
#[test]
fn a_command_query_keeps_its_arrows() {
    for value in VALUES {
        let core = Mikui::new().child(
            View::new()
                .direction(Direction::Rtl)
                .child(Command::new().item("Apple")),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let id = {
            let core = app.core.as_ref().unwrap().borrow();
            let found = core.tree().nodes().find(|n| {
                matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "command_query")
            });
            found.expect("command_query").id
        };
        app.focused_node = Some(id);
        let mut press = |key, text: Option<&str>| {
            assert!(app.apply_focused_command_key(PhysicalKey::Code(key), text, false));
            let core = app.core.as_ref().unwrap().borrow();
            let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
                unreachable!()
            };
            props["caret"].as_u64().unwrap() as usize
        };
        let mut end = 0;
        for ch in value.chars() {
            end = press(KeyCode::KeyA, Some(&ch.to_string()));
        }
        let last = value.chars().next_back().unwrap().len_utf8();
        assert_eq!(press(LEFT, None), end - last, "{value}");
    }
}

/// A one-time code goes from slot to slot, by the side on the screen.
#[test]
fn the_arrows_go_from_slot_to_slot_in_a_one_time_code() {
    for direction in [Direction::Ltr, Direction::Rtl] {
        let core = Mikui::new().child(
            View::new()
                .direction(direction)
                .child(InputOtp::new(4).value("123").display_slots()),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.rebuild_scene_from_tree();
        let id = {
            let mut core = app.core.as_ref().unwrap().borrow_mut();
            let tree = core.tree_mut();
            let found = tree
                .nodes()
                .find(|n| matches!(n.kind, NodeKind::TextField(_)));
            let id = found.expect("editor").id;
            tree.focus_text_field(id);
            tree.edit_text_field(id, "123", 3, None);
            id
        };
        app.rebuild_scene_from_tree();
        let mut page = Page {
            app,
            id,
            area: false,
        };
        let (back, forward) = match direction {
            Direction::Ltr => (LEFT, RIGHT),
            Direction::Rtl => (RIGHT, LEFT),
        };
        let mut slot = |key| {
            let (caret, anchor) = page.press(key, false);
            caret.min(anchor.unwrap_or(caret))
        };
        let slots = [back, back, back, back, forward, forward, forward].map(&mut slot);
        assert_eq!(slots, [2, 1, 0, 0, 1, 2, 3], "{direction:?}");
    }
}
