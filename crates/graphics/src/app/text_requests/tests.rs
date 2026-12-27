use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::input_otp::InputOtp;
use mikui_core::components::view_input::EditorProjection;
use mikui_core::components::{AlertDialog, Combobox, Mikui, TextField, TextFieldKind, Textarea};
use mikui_core::text_access::TextUnit;
use mikui_runtime::{NodeId, NodeKind};

use super::TextWrite;
use crate::platform::{KeyCode, PhysicalKey};
use crate::{WgpuApp, WgpuRendererRegistry};

type Seen = Rc<RefCell<Vec<String>>>;

fn log(seen: &Seen) -> impl Fn(String) + 'static {
    let seen = seen.clone();
    move |text| seen.borrow_mut().push(text)
}

fn app(core: Mikui) -> Rc<RefCell<WgpuApp>> {
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(480, 640, 1.0);
    let app = Rc::new(RefCell::new(app));
    frame(&app);
    app
}

fn frame(app: &Rc<RefCell<WgpuApp>>) {
    WgpuApp::update_owner_frame(app, || {}, || {});
}

/// The node at `id` under the root.
fn child(app: &Rc<RefCell<WgpuApp>>, id: usize) -> NodeId {
    let core = app.borrow().core().unwrap().clone();
    let core = core.borrow();
    core.tree().get(core.tree().root()).unwrap().children[id]
}

fn write(app: &Rc<RefCell<WgpuApp>>, node: NodeId, write: TextWrite<'_>) -> bool {
    let made = app.borrow_mut().write_editor_text(node, write);
    frame(app);
    made
}

/// The text and the selected bytes.
fn state(app: &Rc<RefCell<WgpuApp>>, node: NodeId) -> (String, std::ops::Range<usize>) {
    let core = app.borrow().core().unwrap().clone();
    let core = core.borrow();
    let (text, caret, anchor) = match &core.tree().get(node).unwrap().kind {
        NodeKind::TextField(field) => (field.value.clone(), field.caret, field.anchor),
        NodeKind::Custom { props, .. } => (
            props["value"].as_str().unwrap().to_owned(),
            props["caret"].as_u64().unwrap() as usize,
            props["anchor"].as_u64().map(|at| at as usize),
        ),
        _ => panic!("an editor"),
    };
    let anchor = anchor.unwrap_or(caret);
    (text, caret.min(anchor)..caret.max(anchor))
}

fn select(location: usize, length: usize) -> TextWrite<'static> {
    TextWrite::Select {
        location,
        length,
        unit: TextUnit::Utf16,
    }
}

#[test]
fn a_write_is_reported_once_and_the_focus_stays() {
    let seen = Seen::default();
    let app = app(Mikui::new()
        .child(TextField::new("one").on_change(log(&seen)))
        .child(Textarea::new("two").on_change(log(&seen)))
        .child(TextField::new("here")));
    let (field, area, other) = (child(&app, 0), child(&app, 1), child(&app, 2));
    assert!(app.borrow_mut().focus_node(other));
    for (node, text) in [(field, "a😀b"), (area, "a\n😀b")] {
        seen.borrow_mut().clear();
        assert!(write(&app, node, TextWrite::SetValue(text)));
        assert!(write(&app, node, TextWrite::SetValue(text)), "equal text");
        assert!(write(&app, node, select(0, 1)));
        assert_eq!(*seen.borrow(), [text]);
        assert_eq!(state(&app, node), (text.to_owned(), 0..1));
        assert!(write(&app, node, TextWrite::ReplaceSelection("Z")));
        assert_eq!(state(&app, node).0, text.replacen('a', "Z", 1));
        assert_eq!(seen.borrow().len(), 2);
        assert!(!write(&app, node, select(99, 0)), "past the end");
    }
    assert_eq!(app.borrow().focused_node(), Some(other));
}

#[test]
fn an_editor_that_may_not_take_a_write_is_left_alone() {
    let seen = Seen::default();
    let app = app(Mikui::new()
        .child(TextField::new("off").disabled(true).on_change(log(&seen)))
        .child(
            TextField::new("kept")
                .class("readonly")
                .on_change(log(&seen)),
        )
        .child(Textarea::new("area").disabled(true).on_change(log(&seen))));
    for id in 0..3 {
        let node = child(&app, id);
        let before = state(&app, node);
        assert!(!write(&app, node, TextWrite::SetValue("new")));
        assert!(!write(&app, node, TextWrite::ReplaceSelection("new")));
        assert_eq!(state(&app, node), before);
    }
    let read_only = child(&app, 1);
    assert!(write(&app, read_only, select(0, 2)));
    assert_eq!(state(&app, read_only).1, 0..2);
    assert!(seen.borrow().is_empty());
}

#[test]
fn nothing_is_written_behind_a_modal_dialog() {
    let app = app(Mikui::new()
        .child(TextField::new("behind"))
        .child(AlertDialog::new("Open").description("It asks.")));
    let field = child(&app, 0);
    let trigger = {
        let core = app.borrow().core().unwrap().clone();
        let core = core.borrow();
        let trigger = core.tree().nodes().find(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. }
                if type_name == "alert_dialog_trigger")
        });
        trigger.unwrap().id
    };
    assert!(app.borrow_mut().open_alert_dialog_if_trigger(trigger));
    // No frame between: the route is of the tree as it is now.
    assert!(!app
        .borrow_mut()
        .write_editor_text(field, TextWrite::SetValue("new")));
    assert_eq!(state(&app, field).0, "behind");
}

#[test]
fn a_password_range_counts_chars() {
    let app = app(Mikui::new().child(TextField::new("é😀z").kind(TextFieldKind::Password)));
    let field = child(&app, 0);
    let range = TextWrite::Select {
        location: 1,
        length: 1,
        unit: TextUnit::Chars,
    };
    assert!(write(&app, field, range));
    assert_eq!(state(&app, field).1, 2..6);
}

#[test]
fn a_one_time_code_keeps_its_rules_and_reports() {
    let seen = Seen::default();
    let changed = log(&seen);
    let app = app(Mikui::new().child(
        InputOtp::new(4)
            .display_slots()
            .on_change(move |code| changed(code.to_owned())),
    ));
    let editor = {
        let core = app.borrow().core().unwrap().clone();
        let core = core.borrow();
        let tree = core.tree();
        tree.binding::<EditorProjection>(child(&app, 0))
            .unwrap()
            .editor
    };
    assert!(write(&app, editor, TextWrite::SetValue("123456")));
    assert_eq!(state(&app, editor).0, "1234");
    assert!(!write(&app, editor, TextWrite::SetValue("ab")));
    assert!(write(&app, editor, TextWrite::SetValue("1234")));
    assert_eq!(*seen.borrow(), ["1234"]);
}

fn combobox() -> Mikui {
    Mikui::new()
        .child(
            Combobox::new("Fruit")
                .item("Apple")
                .item("Banana")
                .item("Cherry"),
        )
        .child(TextField::new("here"))
}

/// The editor of the Combobox, and whether its list is open and painted.
fn list(app: &Rc<RefCell<WgpuApp>>) -> (NodeId, bool) {
    let core = app.borrow().core().unwrap().clone();
    let root = child(app, 0);
    let core = core.borrow();
    let node = core.tree().get(root).unwrap();
    let open = crate::app::combobox::snapshot(node)
        .unwrap()
        .model
        .is_open();
    assert_eq!(open, app.borrow().comboboxes.painted_list().is_some());
    (node.children[0], open)
}

#[test]
fn a_write_opens_and_filters_a_closed_combobox_that_has_no_focus() {
    let app = app(combobox());
    let other = child(&app, 1);
    assert!(app.borrow_mut().focus_node(other));
    frame(&app);
    let (editor, open) = list(&app);
    assert!(!open);
    assert!(write(&app, editor, TextWrite::SetValue("an")));
    frame(&app);
    assert!(list(&app).1);
    assert_eq!(state(&app, editor).0, "an");
    assert_eq!(app.borrow().focused_node(), Some(other));
    // The keys stay with the focused control.
    assert!(!app
        .borrow_mut()
        .combobox_key(PhysicalKey::Code(KeyCode::ArrowDown), false, false));
    // Escape closes it, and so does the focus moving on.
    assert!(app.borrow_mut().apply_escape_press());
    frame(&app);
    assert!(!list(&app).1);
    assert!(write(&app, editor, TextWrite::SetValue("ch")));
    assert!(list(&app).1);
    app.borrow_mut().set_focused_node(None);
    frame(&app);
    frame(&app);
    assert!(!list(&app).1);
}

#[test]
fn a_write_filters_the_open_list_of_the_focused_combobox() {
    let app = app(combobox());
    let (editor, _) = list(&app);
    assert!(app.borrow_mut().focus_node(editor));
    frame(&app);
    assert!(write(&app, editor, TextWrite::SetValue("ban")));
    frame(&app);
    assert!(list(&app).1);
    assert_eq!(state(&app, editor).0, "ban");
}

fn fruit(label: &str) -> Combobox {
    Combobox::new(label)
        .item("Apple")
        .item("Banana")
        .item("Cherry")
}

/// Whether the list of each Combobox is open, and whose list is painted.
fn lists(app: &Rc<RefCell<WgpuApp>>) -> ([bool; 2], Option<NodeId>) {
    let open = [0, 1].map(|at| {
        let root = child(app, at);
        let core = app.borrow().core().unwrap().clone();
        let core = core.borrow();
        let node = core.tree().get(root).unwrap();
        crate::app::combobox::snapshot(node)
            .unwrap()
            .model
            .is_open()
    });
    let app = app.borrow();
    (open, app.comboboxes.painted_list().map(|list| list.0))
}

fn editor_of(app: &Rc<RefCell<WgpuApp>>, at: usize) -> NodeId {
    let root = child(app, at);
    let core = app.borrow().core().unwrap().clone();
    let core = core.borrow();
    core.tree().get(root).unwrap().children[0]
}

fn key(app: &Rc<RefCell<WgpuApp>>, code: KeyCode) -> bool {
    let taken = app
        .borrow_mut()
        .combobox_key(PhysicalKey::Code(code), false, false);
    frame(app);
    taken
}

#[test]
fn only_one_list_is_open_when_another_combobox_has_the_focus() {
    for open_first in [false, true] {
        let app = app(Mikui::new().child(fruit("A")).child(fruit("B")));
        let (a, b) = (editor_of(&app, 0), editor_of(&app, 1));
        assert!(app.borrow_mut().focus_node(a));
        frame(&app);
        if open_first {
            assert!(key(&app, KeyCode::Enter));
            assert_eq!(lists(&app), ([true, false], Some(a)));
        }
        assert!(write(&app, b, TextWrite::SetValue("an")));
        frame(&app);
        assert_eq!(lists(&app), ([false, true], Some(b)), "{open_first}");
        assert!(app.borrow_mut().apply_escape_press());
        frame(&app);
        assert_eq!(lists(&app), ([false, false], None));

        // A key opens the focused one, and the other closes.
        assert!(write(&app, b, TextWrite::SetValue("ch")));
        assert!(key(&app, KeyCode::Enter));
        frame(&app);
        assert_eq!(lists(&app), ([true, false], Some(a)), "{open_first}");
    }
}

#[test]
fn a_window_blur_closes_a_list_that_a_write_opened() {
    let app = app(combobox());
    let (editor, _) = list(&app);
    assert!(write(&app, editor, TextWrite::SetValue("an")));
    assert!(list(&app).1);
    app.borrow_mut().cancel_window_input();
    frame(&app);
    assert!(!list(&app).1);
}

#[test]
fn a_row_of_a_list_without_focus_can_be_chosen() {
    for pointer in [true, false] {
        let seen = Seen::default();
        let chosen = log(&seen);
        let app = app(Mikui::new()
            .child(fruit("A").on_select(move |at| chosen(at.to_string())))
            .child(TextField::new("here")));
        let other = child(&app, 1);
        assert!(app.borrow_mut().focus_node(other));
        frame(&app);
        let (editor, _) = list(&app);
        assert!(write(&app, editor, TextWrite::SetValue("ban")));
        if pointer {
            let row = {
                let app = app.borrow();
                let (.., rows) = app.comboboxes.painted_list().unwrap();
                rows.iter().find(|row| row.0 == Some(1)).unwrap().1.center()
            };
            assert!(app.borrow_mut().combobox_press(row, false));
            assert!(app.borrow_mut().combobox_release(row));
        } else {
            assert!(app.borrow_mut().choose_combobox_option(editor, 1, true));
        }
        frame(&app);
        assert_eq!(*seen.borrow(), ["1"], "pointer {pointer}");
        assert_eq!(state(&app, editor).0, "Banana");
        assert!(!list(&app).1);
    }
}
