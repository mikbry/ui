use super::{EditorInput, EditorProjection, InputOtp, InputOtpPattern, ViewUpdate};
use crate::components::{view_input::editor_target, Mikui};
use mikui_runtime::{
    view_geometry::ElementAttributes, AppTree, Direction, NodeId, NodeKind, TextFieldProps,
};
use std::{cell::RefCell, rc::Rc};

fn mounted(otp: InputOtp) -> (Mikui, NodeId, EditorProjection) {
    let app = Mikui::new().child(otp);
    let tree = app.tree();
    let root = tree.get(tree.root()).unwrap().children[0];
    let projection = tree.binding::<EditorProjection>(root).unwrap().clone();
    (app, root, projection)
}

fn attribute<'a>(tree: &'a AppTree, id: NodeId, name: &str) -> Option<&'a str> {
    tree.presentation::<ElementAttributes>(id)?
        .0
        .iter()
        .find_map(|(key, value)| (*key == name).then_some(value.as_str()))
}

fn field(tree: &AppTree, id: NodeId) -> &TextFieldProps {
    let NodeKind::TextField(field) = &tree.get(id).unwrap().kind else {
        panic!("the projection must address a text field");
    };
    field
}

fn content(tree: &AppTree, id: NodeId) -> &str {
    let NodeKind::Text(text) = &tree.get(id).unwrap().kind else {
        panic!("the projection must address a text node");
    };
    &text.content
}

#[test]
fn slots_lower_to_one_editor_and_ordinary_grouped_elements() {
    let (app, root, projection) = mounted(
        InputOtp::new(4)
            .value("a1B2")
            .pattern(InputOtpPattern::Alphanumeric)
            .grouped(2)
            .id("code")
            .accessible_name("Verification code")
            .required(true)
            .rtl(true),
    );
    let tree = app.tree();
    let input = field(tree, projection.editor);
    assert_eq!(input.value, "a1B2");
    assert_eq!(input.id.as_deref(), Some("code"));
    assert!(input.required);
    assert_eq!(
        attribute(tree, projection.editor, "aria-label"),
        Some("Verification code")
    );
    assert_eq!(
        attribute(tree, projection.editor, "autocomplete"),
        Some("one-time-code")
    );
    assert_eq!(
        attribute(tree, projection.editor, "pattern"),
        Some("[a-zA-Z0-9]*")
    );
    assert_eq!(tree.direction(root), Direction::Rtl);
    assert_eq!(
        tree.nodes()
            .filter(|n| matches!(&n.kind, NodeKind::TextField(_)))
            .count(),
        1
    );
    assert!(tree
        .nodes()
        .all(|n| !matches!(&n.kind, NodeKind::Custom { .. })));

    let count = |slot| {
        tree.nodes()
            .filter(|n| attribute(tree, n.id, "data-slot") == Some(slot))
            .count()
    };
    assert_eq!(count("input-otp-group"), 2);
    assert_eq!(count("input-otp-separator"), 1);
    assert_eq!(count("input-otp-slot"), 4);
    for (&slot, expected) in projection.labels.iter().zip(["a", "1", "B", "2"]) {
        assert_eq!(editor_target(tree, slot), Some(projection.editor));
        assert_eq!(attribute(tree, slot, "data-active"), Some("false"));
        assert_eq!(content(tree, tree.get(slot).unwrap().children[0]), expected);
    }
}

#[test]
fn edits_clip_only_inserted_text_and_arrows_follow_direction() {
    let (mut app, root, projection) = mounted(InputOtp::new(4).rtl(true).value("1234"));
    let tree = app.tree_mut();
    let editor = projection.editor;
    assert_eq!(editor_target(tree, projection.surface), Some(editor));
    assert!(tree.focus_text_field(editor));
    ViewUpdate::refresh(tree, root).unwrap();
    tree.set_text_field_value(editor, "1234", 0, None);
    assert!(EditorProjection::edit(
        tree,
        editor,
        EditorInput::Insert("9")
    ));
    assert_eq!(field(tree, editor).value, "1234");
    assert!(EditorProjection::edit(
        tree,
        editor,
        EditorInput::Arrow {
            left: true,
            extend: false
        }
    ));
    ViewUpdate::refresh(tree, root).unwrap();
    assert_eq!(
        attribute(tree, projection.labels[1], "data-active"),
        Some("true")
    );
    assert!(EditorProjection::edit(
        tree,
        editor,
        EditorInput::Insert("89")
    ));
    ViewUpdate::refresh(tree, root).unwrap();
    assert_eq!(field(tree, editor).value, "1834");
    assert_eq!(field(tree, editor).caret, 2);
}

#[test]
fn focus_projects_the_insertion_slot_and_activation_selects_a_filled_slot() {
    let (mut app, root, projection) = mounted(InputOtp::new(4).display_slots().value("12"));
    let tree = app.tree_mut();
    let editor = projection.editor;
    let slots = projection.labels;
    assert!(tree.focus_text_field(editor));
    ViewUpdate::refresh(tree, root).unwrap();
    assert_eq!(attribute(tree, slots[2], "data-active"), Some("true"));
    assert_eq!(field(tree, editor).caret, 2);
    assert_eq!(field(tree, editor).anchor, None);

    EditorProjection::activate(tree, editor, slots[0]);
    ViewUpdate::refresh(tree, root).unwrap();
    assert_eq!(field(tree, editor).caret, 1);
    assert_eq!(field(tree, editor).anchor, Some(0));
    assert_eq!(attribute(tree, slots[0], "data-active"), Some("true"));
    assert_eq!(attribute(tree, slots[2], "data-active"), Some("false"));

    assert!(tree.blur_text_field());
    ViewUpdate::refresh(tree, root).unwrap();
    assert!(slots
        .iter()
        .all(|&slot| attribute(tree, slot, "data-active") == Some("false")));
}

#[test]
fn edits_update_feedback_and_queue_callbacks_without_replacing_slots() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let (mut app, root, projection) = mounted(
        InputOtp::new(3)
            .pattern(InputOtpPattern::Alphanumeric)
            .with_feedback("Enter a code", "Code: ")
            .on_change({
                let calls = calls.clone();
                move |value| calls.borrow_mut().push(value.to_owned())
            })
            .on_complete({
                let calls = calls.clone();
                move || calls.borrow_mut().push("complete".into())
            }),
    );
    let tree = app.tree_mut();
    let editor = projection.editor;
    let ids = tree.nodes().map(|n| n.id).collect::<Vec<_>>();
    let feedback = tree
        .nodes()
        .find(|n| attribute(tree, n.id, "role") == Some("status"))
        .unwrap()
        .id;
    assert_eq!(content(tree, feedback), "Enter a code");
    assert!(EditorProjection::take_notification(tree, root).is_none());

    tree.set_text_field_value(editor, "a!", 2, None);
    ViewUpdate::refresh(tree, root).unwrap();
    assert_eq!(field(tree, editor).value, "");
    assert_eq!(content(tree, feedback), "Enter a code");
    assert!(EditorProjection::take_notification(tree, root).is_none());

    for (value, caption) in [
        ("a", "Code: a"),
        ("aB9extra", "Code: aB9"),
        ("XY7", "Code: XY7"),
        ("", "Enter a code"),
    ] {
        let count = calls.borrow().len();
        tree.set_text_field_value(editor, value, value.len(), None);
        ViewUpdate::refresh(tree, root).unwrap();
        assert_eq!(content(tree, feedback), caption);
        assert_eq!(calls.borrow().len(), count);
        EditorProjection::take_notification(tree, root).unwrap()();
    }
    assert_eq!(*calls.borrow(), ["a", "aB9", "complete", "XY7", ""]);
    assert_eq!(content(tree, feedback), "Enter a code");
    assert_eq!(tree.nodes().map(|n| n.id).collect::<Vec<_>>(), ids);
    assert_eq!(
        tree.binding::<EditorProjection>(root).unwrap().labels,
        projection.labels
    );
    assert!(ViewUpdate::refresh(tree, root).is_none());
}

#[test]
fn invalid_and_disabled_editor_states_project_to_slots() {
    let (mut app, root, projection) = mounted(
        InputOtp::new(2)
            .display_slots()
            .value("71")
            .invalid(true)
            .disabled(true),
    );
    let tree = app.tree_mut();
    let editor = projection.editor;
    let slots = projection.labels;
    let group = tree.get(slots[0]).unwrap().parent.unwrap();
    assert!(field(tree, editor).disabled);
    assert!(field(tree, editor).invalid);
    assert!(tree.get(group).unwrap().transform.opacity < 1.0);
    tree.focus_text_field(editor);
    ViewUpdate::refresh(tree, root);
    assert!(slots
        .iter()
        .all(|&slot| attribute(tree, slot, "aria-invalid") == Some("true")));
    assert!(slots
        .iter()
        .all(|&slot| attribute(tree, slot, "data-active") == Some("false")));

    tree.blur_text_field();
    assert!(tree.set_text_field_invalid(editor, false));
    assert!(tree.set_text_field_state(editor, "71", 2, None, "", false));
    assert!(tree.focus_text_field(editor));
    ViewUpdate::refresh(tree, root).unwrap();
    assert_eq!(tree.get(group).unwrap().transform.opacity, 1.0);
    assert!(slots
        .iter()
        .all(|&slot| attribute(tree, slot, "aria-invalid").is_none()));
    assert_eq!(attribute(tree, slots[1], "data-active"), Some("true"));
    assert_eq!(field(tree, editor).anchor, Some(1));
}
