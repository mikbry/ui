//! The platform's Copy and Select all, and whether each would do something.

use std::num::NonZeroU32;

use mikui_core::components::{
    Button, Command, InputOtp, Mikui, Popover, ScrollArea, Table, TableCell, TableRow, Text,
    TextField, Textarea, View,
};
use mikui_core::text_selection::selection_container;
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

/// A container whose only texts are in a popover.
fn only_a_popover() -> (Window, NodeId) {
    let mut w = window(
        Mikui::new()
            .child(column().child(Popover::new("Show", "popover title").child(Text::new("body")))),
    );
    let trigger = w.node("Show");
    assert!(w.app.focus_node(trigger));
    w.app.update_frame();
    (w, trigger)
}

fn popover_parts(w: &Window) -> mikui_core::components::popover::Parts {
    let core = w.core.as_ref().unwrap().borrow();
    let tree = core.tree();
    let parts = tree
        .nodes()
        .find_map(|node| mikui_core::components::popover::Parts::for_trigger(tree, node.id));
    parts.unwrap()
}

#[test]
fn select_all_is_enabled_for_a_popover_as_it_is_now() {
    let (mut w, _) = only_a_popover();
    assert_eq!(w.app.command_availability(), (false, false), "closed");
    let parts = popover_parts(&w);
    let core = w.core.clone().unwrap();
    // No frame after either change.
    w.app.popovers.open(core.borrow().tree(), parts);
    assert!(w.app.command_availability().1, "just opened");
    w.app.update_frame();
    assert!(w.app.command_availability().1, "open");
    assert!(w.app.popovers.close().is_some());
    assert!(!w.app.command_availability().1, "just closed");
}

#[test]
fn both_copies_agree_about_a_closed_popover() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("before"))
                .child(Popover::new("Show", "popover title").child(Text::new("body")))
                .child(Text::new("after")),
        ),
    );
    let parts = popover_parts(&w);
    let core = w.core.clone().unwrap();
    let at = w.start("before");
    w.click(at);
    // After the press, which would close it.
    w.app.popovers.open(core.borrow().tree(), parts);
    w.app.update_frame();
    w.command_select_all();
    let open = "before\npopover title\nbody\nafter";
    assert_eq!(w.command_copy().as_deref(), Some(open));
    assert!(w.app.popovers.close().is_some());
    // At once, and after a frame.
    for _ in 0..2 {
        assert_eq!(w.command_copy().as_deref(), Some("before\nafter"));
        let whole = {
            let tree = core.borrow();
            let copy = w.app.interaction.complete_copy(tree.tree());
            drop(tree);
            let mut copy = copy.unwrap();
            while copy.step(core.borrow_mut().tree_mut()).unwrap() {}
            copy.finish()
        };
        assert_eq!(whole.as_deref(), Some("before\nafter"));
        w.app.update_frame();
    }
}

/// The platform's command and the shortcut choose the container alike.
#[test]
fn the_select_all_command_takes_the_press_that_kept_the_focus() {
    let navigation = View::new()
        .class("flex flex-col")
        .child(
            column()
                .child(Button::new("act").on_press(|| {}))
                .child(Text::new("a one")),
        )
        .child(column().child(Text::new("b one")));
    let mut app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(crate::sidebar::WgpuSidebar::new(
            "Navigation",
            navigation,
            View::new(),
        ))
        .into_app();
    let clipboard = Rc::new(Clipboard::default());
    app.set_platform_host(clipboard.clone());
    app.resize_scene_viewport(crate::types::Size::new(500.0, 600.0));
    let mut w = Window {
        app,
        actions: Vec::new(),
        clipboard,
        now: Instant::now(),
    };
    let trigger = w.sidebar.as_ref().unwrap().trigger;
    let at = w.rect(trigger).center();
    w.click(at);
    let act = w.node("act");
    assert!(w.app.focus_node(act));
    let at = w.start("b one");
    w.click(at);
    assert_eq!(w.focused_node, Some(act), "the focus is kept");
    w.command_select_all();
    assert_eq!(w.command_copy().as_deref(), Some("b one"));
}

impl Window {
    /// Select from byte `from.1` of the text `from.0` to byte `to.1` of `to.0`.
    fn select(&mut self, from: (&str, usize), to: (&str, usize)) {
        let core = self.core.clone().unwrap();
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let text = |content: &str| {
            tree.nodes()
                .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == content))
                .unwrap()
                .id
        };
        let (first, last) = (text(from.0), text(to.0));
        let container = selection_container(tree, first).unwrap();
        let anchor = TextPosition::at(tree, container, first, from.1).unwrap();
        let focus = TextPosition::at(tree, container, last, to.1).unwrap();
        assert!(self
            .app
            .interaction
            .set_text_selection(tree, container, anchor, focus));
    }
}

/// Copy is enabled exactly when the copy writes something, and `built` says
/// that no row was built to answer. Returns what is written.
fn answers_as_the_copy(w: &mut Window, case: &str, built: &dyn Fn() -> usize) -> Option<String> {
    let before = built();
    let can = w.app.command_availability().0;
    assert_eq!(built(), before, "{case}: a row was built");
    let written = w.command_copy();
    assert_ne!(written.as_deref(), Some(""), "{case}: nothing was written");
    assert_eq!(can, written.is_some(), "{case}: {written:?}");
    written
}

#[test]
fn copy_is_enabled_exactly_when_a_copy_writes_something() {
    let row = |cells: &[&str]| {
        cells.iter().fold(TableRow::new(), |row, &cell| {
            row.cell(TableCell::text(cell))
        })
    };
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("one"))
                .child(Text::new("two"))
                .child(Text::new("unseen").class("hidden"))
                .child(
                    Table::new()
                        .row(row(&["a", "b", ""]))
                        .row(row(&["", ""]))
                        .row(row(&["c", "d"])),
                ),
        ),
    );
    let none = || 0;
    for (case, from, to, expected) in [
        ("a caret", ("one", 1), ("one", 1), None),
        ("within a text", ("one", 0), ("one", 2), Some("on")),
        ("only a line break", ("one", 3), ("two", 0), Some("\n")),
        ("backwards", ("two", 0), ("one", 3), Some("\n")),
        ("only a tab", ("a", 1), ("b", 0), Some("\t")),
        (
            "only empty cells and rows",
            ("b", 1),
            ("c", 0),
            Some("\t\n\t\n"),
        ),
        ("up to a hidden text", ("two", 3), ("unseen", 0), None),
    ] {
        w.select(from, to);
        let written = answers_as_the_copy(&mut w, case, &none);
        assert_eq!(written.as_deref(), expected, "{case}");
    }

    // Of 200 rows, a few are mounted.
    let builds = Rc::new(std::cell::Cell::new(0));
    let count = builds.clone();
    let mut w = window(
        Mikui::new().child(
            View::new().class("flex flex-col").selectable(true).child(
                ScrollArea::windowed(200, NonZeroU32::new(24).unwrap(), move |index| {
                    count.set(count.get() + 1);
                    Table::new().row(
                        TableRow::new()
                            .cell(TableCell::text(format!("row {index}")))
                            .cell(TableCell::text(format!("end {index}"))),
                    )
                })
                .class("h-96"),
            ),
        ),
    );
    let built = || builds.get();
    for (case, from, to, expected) in [
        ("a caret in a row", ("row 0", 1), ("row 0", 1), None),
        ("a tab in a row", ("row 0", 5), ("end 0", 0), Some("\t")),
        ("between rows", ("end 0", 5), ("row 1", 0), Some("\n")),
    ] {
        w.select(from, to);
        let written = answers_as_the_copy(&mut w, case, &built);
        assert_eq!(written.as_deref(), expected, "{case}");
    }
    let at = w.start("row 0");
    w.click(at);
    w.command_select_all();
    let all = answers_as_the_copy(&mut w, "every row", &built).unwrap();
    assert!(all.ends_with("row 199\tend 199"));
}
