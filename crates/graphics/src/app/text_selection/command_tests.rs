//! The platform's Copy and Select all, and whether each would do something.

use std::num::NonZeroU32;

use mikui_core::components::{
    Command, InputOtp, Mikui, ScrollArea, Table, TableCell, TableRow, Text, TextField, Textarea,
    View,
};
use mikui_native::appkit::AppKitCommand;
use mikui_runtime::TextFieldKind;

use super::*;

impl Window {
    /// What the copy command writes.
    fn command_copy(&mut self) -> Option<String> {
        let before = self.clipboard.0.borrow().len();
        self.app.run_command(AppKitCommand::Copy);
        let written = self.clipboard.0.borrow();
        assert!(written.len() <= before + 1, "written more than once");
        written.get(before).cloned()
    }

    fn command_select_all(&mut self) {
        self.app.run_command(AppKitCommand::SelectAll);
        self.app.update_frame();
    }

    /// Whether Copy and Select all are enabled.
    fn available(&mut self) -> (bool, bool) {
        self.app.update_frame();
        self.app.command_availability()
    }

    fn focus_field(&mut self, value: &str) -> NodeId {
        let id = self.node(value);
        assert!(self.app.focus_node(id));
        self.app.update_frame();
        id
    }

    fn set_range(&mut self, field: NodeId, value: &str, caret: usize, anchor: Option<usize>) {
        self.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_text_field_value(field, value, caret, anchor);
    }
}

fn form() -> Window {
    window(
        Mikui::new()
            .child(column().child(Text::new("one two")))
            .child(TextField::new("field value"))
            .child(TextField::new("secret").kind(TextFieldKind::Password)),
    )
}

#[test]
fn the_copy_command_writes_what_the_shortcut_does() {
    let mut w = three();
    assert_eq!(w.command_copy(), None);
    let (from, to) = (w.start("one two"), w.end("three four"));
    w.drag(from, to);
    let shortcut = w.copy();
    assert_eq!(shortcut.as_deref(), Some("one two\nthree four"));
    assert_eq!(w.command_copy(), shortcut);
}

#[test]
fn a_field_range_comes_first_and_a_password_is_never_copied() {
    let mut w = form();
    let (from, to) = (w.start("one two"), w.end("one two"));
    w.drag(from, to);
    let field = w.focus_field("field value");
    w.set_range(field, "field value", 5, Some(0));
    assert!(w.available().0);
    let shortcut = w.copy();
    assert_eq!(shortcut.as_deref(), Some("field"));
    assert_eq!(w.command_copy(), shortcut);

    let mut w = form();
    let password = w.focus_field("secret");
    w.set_range(password, "secret", 6, Some(0));
    assert_eq!(w.available(), (false, true));
    assert_eq!(w.copy(), None);
    assert_eq!(w.command_copy(), None);
}

#[test]
fn select_all_takes_the_focused_field_else_the_container() {
    let mut w = form();
    let field = w.focus_field("field value");
    assert_eq!(w.available(), (false, true));
    w.command_select_all();
    assert_eq!(w.available(), (true, true));
    assert_eq!(w.command_copy().as_deref(), Some("field value"));
    assert_eq!(w.selected(), None);
    w.set_range(field, "", 0, None);
    assert_eq!(w.available(), (false, false), "an empty field");

    let mut w = three();
    w.command_select_all();
    assert_eq!(w.selected(), None, "no container is known");
    let at = w.start("one two");
    w.click(at);
    assert_eq!(w.available(), (false, true), "a click");
    w.command_select_all();
    assert_eq!(w.selected().as_deref(), Some("one two\nthree four\nfive"));
    assert_eq!(w.available(), (true, true));
}

#[test]
fn the_answers_follow_a_drag_and_a_changed_text() {
    let mut w = window(Mikui::new().child(Text::new("plain")));
    let at = w.start("plain");
    w.click(at);
    assert_eq!(w.available(), (false, false), "nothing is selectable");

    let mut w = three();
    assert_eq!(w.available(), (false, false));
    let (from, to) = (w.start("one two"), w.end("three four"));
    w.drag(from, to);
    assert_eq!(w.available(), (true, true));
    let node = w.node("one two");
    w.core
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_text(node, "changed");
    assert!(!w.available().0, "the text changed");
    assert_eq!(w.command_copy(), None);
}

/// Of 200 rows, a few are mounted.
fn long_table() -> Window {
    window(
        Mikui::new().child(
            View::new().class("flex flex-col").selectable(true).child(
                ScrollArea::windowed(200, NonZeroU32::new(24).unwrap(), |index| {
                    Table::new().row(TableRow::new().cell(TableCell::text(format!("row {index}"))))
                })
                .class("h-96"),
            ),
        ),
    )
}

#[test]
fn every_selected_row_is_copied_mounted_or_not() {
    let mut w = long_table();
    let at = w.start("row 0");
    w.click(at);
    w.command_select_all();
    let all: Vec<_> = (0..200).map(|index| format!("row {index}")).collect();
    let all = all.join("\n");
    assert_eq!(w.available(), (true, true));
    assert_eq!(w.command_copy().as_deref(), Some(&*all));
    assert_eq!(w.copy().as_deref(), Some(&*all));
}

#[test]
fn copy_stays_enabled_when_every_selected_row_is_out_of_view() {
    let mut w = long_table();
    let (from, to) = (w.start("row 0"), w.end("row 2"));
    w.drag(from, to);
    let area = {
        let core = w.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let area = tree
            .nodes()
            .map(|node| node.id)
            .find(|&id| tree.windowed_rows(id).is_some())
            .unwrap();
        area
    };
    w.interaction.scroll_offsets.insert(area, 2400.0);
    w.app.rebuild_scene_from_tree();
    let mounted = w.core.as_ref().unwrap().borrow().tree().nodes().count();
    assert!(w.available().0);
    assert_eq!(
        w.core.as_ref().unwrap().borrow().tree().nodes().count(),
        mounted,
        "no row was built to answer"
    );
    assert_eq!(w.command_copy().as_deref(), Some("row 0\nrow 1\nrow 2"));
}

#[test]
fn select_all_and_copy_reach_a_textarea() {
    let mut w = window(
        Mikui::new()
            .child(column().child(Text::new("ordinary")))
            .child(Textarea::new("in an area")),
    );
    let area = {
        let core = w.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        tree.get(tree.root()).unwrap().children[1]
    };
    w.core
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .focus_text_field(area);
    assert_eq!(w.available(), (false, true));
    w.command_select_all();
    assert_eq!(w.available(), (true, true));
    assert_eq!(w.command_copy().as_deref(), Some("in an area"));
}

#[test]
fn select_all_reaches_a_command_query_and_leaves_a_code_input_alone() {
    let mut w = window(
        Mikui::new()
            .child(column().child(Text::new("ordinary")))
            .child(Command::new().item("Apple"))
            .child(InputOtp::new(4)),
    );
    let node = |w: &Window, name: &str| {
        let core = w.core.as_ref().unwrap().borrow();
        let id = core
            .tree()
            .nodes()
            .find(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == name)
            })
            .unwrap()
            .id;
        id
    };
    let query = node(&w, "command_query");
    w.app.focused_node = Some(query);
    assert_eq!(w.available(), (false, false), "an empty query");
    for letter in ["a", "b"] {
        assert!(w.app.apply_focused_command_key(
            PhysicalKey::Code(KeyCode::KeyA),
            Some(letter),
            false
        ));
    }
    assert_eq!(w.available(), (false, true));
    w.command_select_all();
    let range = {
        let core = w.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core.tree().get(query).unwrap().kind else {
            panic!()
        };
        (props["anchor"].as_u64(), props["caret"].as_u64())
    };
    assert_eq!(range, (Some(0), Some(2)));

    let code = node(&w, "input_otp");
    w.app.focused_node = Some(code);
    assert_eq!(w.available(), (false, false));
    w.command_select_all();
    assert_eq!(w.selected(), None);
}
