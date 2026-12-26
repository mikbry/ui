//! Components and views while an input method composes (ADR 0026).

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::*;
use mikui_core::components::input_otp::InputOtp;
use mikui_core::components::{
    textarea, view_input::EditorInput, view_input::EditorProjection, Field, Mikui, TextField,
    Textarea, ViewUpdate,
};
use mikui_runtime::{AppTree, NodeId, NodeKind};

type Log = Rc<RefCell<Vec<String>>>;

fn editors(tree: &AppTree) -> Vec<NodeId> {
    find(tree, |kind| match kind {
        NodeKind::TextField(_) => true,
        NodeKind::Custom { type_name, .. } => type_name == "textarea",
        _ => false,
    })
}

fn text(tree: &AppTree, id: NodeId) -> String {
    match &tree.get(id).unwrap().kind {
        NodeKind::TextField(field) => field.value.clone(),
        NodeKind::Custom { props, .. } => props["value"].as_str().unwrap().to_owned(),
        _ => unreachable!(),
    }
}

fn fire(screen: &Screen) {
    loop {
        let report = screen.live.borrow_mut().take_action_report();
        let Some((action, value)) = report else { break };
        screen.live.borrow().actions().fire_with(action, value);
    }
}

fn type_area(tree: &mut AppTree, id: NodeId, typed: &str) {
    assert!(textarea::edit(tree, id, |state| {
        state.select_all();
        state.insert_str(typed);
    }));
}

#[test]
fn a_view_that_does_not_decide_keeps_another_writers_held_text() {
    let screen = Screen::new(TextField::new("Ada"));
    let id = editors(&screen.live.borrow())[0];
    screen.live.borrow_mut().begin_text_composition(id);
    screen
        .live
        .borrow_mut()
        .set_text_field_value(id, "held", 4, None);
    screen.run(TextField::new("Ada")).unwrap();
    assert_eq!(screen.live.borrow().held_text(id).unwrap().text(), "held");

    // A view that decides writes over it, and takes only its own back.
    screen.run(TextField::new("").value("view")).unwrap();
    assert_eq!(screen.live.borrow().held_text(id).unwrap().text(), "view");
    screen.run(TextField::new("Ada")).unwrap();
    assert!(screen.live.borrow().held_text(id).is_none());
    screen.live.borrow_mut().end_text_composition(id);
    assert_eq!(text(&screen.live.borrow(), id), "Ada");
}

#[test]
fn a_textarea_reports_the_users_changes_through_view_runs() {
    let log = Log::default();
    let view = |version: u8, start: &str| {
        let log = log.clone();
        Textarea::new(start)
            .on_change(move |text| log.borrow_mut().push(format!("{version}:{text}")))
    };
    let screen = Screen::new(view(1, "Ada"));
    let id = editors(&screen.live.borrow())[0];
    textarea::edit(&mut screen.live.borrow_mut(), id, |state| {
        state.move_left(false);
    });
    type_area(&mut screen.live.borrow_mut(), id, "a\nb");
    screen.run(view(2, "Ada")).unwrap();
    fire(&screen);
    assert_eq!(*log.borrow(), ["2:a\nb"]);

    // A composition survives a run and reports once, to the latest handler.
    log.borrow_mut().clear();
    screen.live.borrow_mut().begin_text_composition(id);
    type_area(&mut screen.live.borrow_mut(), id, "שלום\nabc");
    screen.run(view(3, "other")).unwrap();
    fire(&screen);
    assert!(log.borrow().is_empty() && screen.live.borrow().is_composing(id));
    assert_eq!(text(&screen.live.borrow(), id), "שלום\nabc");
    screen.live.borrow_mut().end_text_composition(id);
    fire(&screen);
    assert_eq!(*log.borrow(), ["3:שלום\nabc"]);

    // A view without a handler removes it.
    screen.run(Textarea::new("Ada")).unwrap();
    type_area(&mut screen.live.borrow_mut(), id, "quiet");
    assert!(screen.live.borrow_mut().take_action_report().is_none());
}

#[test]
fn invalidating_a_field_holds_no_text() {
    for multiline in [false, true] {
        let mut app = if multiline {
            Mikui::new().child(Field::new("Name", Textarea::new("Rocket")))
        } else {
            Mikui::new().child(Field::new("Name", TextField::new("Rocket")))
        };
        let tree = app.tree_mut();
        let id = editors(tree)[0];
        tree.begin_text_composition(id);
        if multiline {
            type_area(tree, id, "東京");
        } else {
            tree.edit_text_field(id, "東京", 6, None);
        }
        let field = tree.get(tree.root()).unwrap().children[0];
        mikui_core::components::field::set_field_errors(tree, field, ["Required"]).unwrap();
        assert!(tree.held_text(id).is_none(), "multiline: {multiline}");
        tree.cancel_text_composition(id);
        assert_eq!(text(tree, id), "Rocket");
    }
}

#[test]
fn a_one_time_code_is_left_alone_until_its_composition_ends() {
    let log = Log::default();
    let (changes, completes) = (log.clone(), log.clone());
    let mut app = Mikui::new().child(
        InputOtp::new(4)
            .value("12")
            .display_slots()
            .on_change(move |code| changes.borrow_mut().push(code.to_owned()))
            .on_complete(move || completes.borrow_mut().push("complete".into())),
    );
    let tree = app.tree_mut();
    let root = tree.get(tree.root()).unwrap().children[0];
    let editor = editors(tree)[0];
    let refresh = |tree: &mut AppTree| {
        ViewUpdate::refresh(tree, root);
        if let Some(notify) = EditorProjection::take_notification(tree, root) {
            notify();
        }
    };
    refresh(tree);
    tree.begin_text_composition(editor);
    // Not a digit: written back, it would be lost from the composing text.
    tree.edit_text_field(editor, "12にほ", 8, None);
    refresh(tree);
    assert!(EditorProjection::edit(
        tree,
        editor,
        EditorInput::Insert("9")
    ));
    refresh(tree);
    assert_eq!(text(tree, editor), "12にほ");
    assert!(tree.held_text(editor).is_none());
    assert!(log.borrow().is_empty());

    tree.edit_text_field(editor, "1234", 4, None);
    tree.end_text_composition(editor);
    refresh(tree);
    refresh(tree);
    assert_eq!(*log.borrow(), ["1234", "complete"]);
}

#[test]
fn a_held_one_time_code_shown_by_a_cancelled_composition_is_not_a_change() {
    let log = Log::default();
    let (changes, completes) = (log.clone(), log.clone());
    let mut app = Mikui::new().child(
        InputOtp::new(4)
            .value("12")
            .display_slots()
            .on_change(move |code| changes.borrow_mut().push(code.to_owned()))
            .on_complete(move || completes.borrow_mut().push("complete".into())),
    );
    let tree = app.tree_mut();
    let root = tree.get(tree.root()).unwrap().children[0];
    let editor = editors(tree)[0];
    let refresh = |tree: &mut AppTree| {
        ViewUpdate::refresh(tree, root);
        if let Some(notify) = EditorProjection::take_notification(tree, root) {
            notify();
        }
    };
    let slots = |tree: &AppTree| -> String {
        let projection = tree.binding::<EditorProjection>(root).unwrap();
        projection
            .labels
            .iter()
            .filter_map(|&slot| match &tree.get(tree.get(slot)?.children[0])?.kind {
                NodeKind::Text(text) => Some(text.content.clone()),
                _ => None,
            })
            .collect()
    };
    // Compose while the program writes `held`, then end as the text started.
    let cancelled = |tree: &mut AppTree, held: &str, explicit: bool| {
        let start = text(tree, editor);
        tree.begin_text_composition(editor);
        tree.edit_text_field(editor, "1に", 4, None);
        tree.set_text_field_value(editor, held, held.len(), None);
        if explicit {
            assert!(tree.cancel_text_composition(editor));
        } else {
            tree.edit_text_field(editor, &start, start.len(), None);
            tree.end_text_composition(editor);
        }
    };
    refresh(tree);

    for (held, explicit) in [("99", false), ("5678", false), ("34", true)] {
        cancelled(tree, held, explicit);
        refresh(tree);
        assert_eq!(slots(tree), held);
        assert!(log.borrow().is_empty(), "{held}");
    }

    // An edit before the next sync is compared with the text that was shown.
    cancelled(tree, "99", false);
    tree.edit_text_field(editor, "991", 3, None);
    refresh(tree);
    assert_eq!(*log.borrow(), ["991"]);
    cancelled(tree, "77", false);
    tree.edit_text_field(editor, "991", 3, None);
    refresh(tree);
    assert_eq!(*log.borrow(), ["991", "991"]);

    // So is a confirmed composition that follows at once.
    log.borrow_mut().clear();
    cancelled(tree, "99", false);
    tree.begin_text_composition(editor);
    tree.edit_text_field(editor, "1234", 4, None);
    tree.set_text_field_value(editor, "0", 1, None);
    tree.end_text_composition(editor);
    refresh(tree);
    refresh(tree);
    assert_eq!(*log.borrow(), ["1234", "complete"]);

    // A write outside a composition is a change, as before.
    log.borrow_mut().clear();
    tree.set_text_field_value(editor, "55", 2, None);
    refresh(tree);
    assert_eq!(*log.borrow(), ["55"]);

    // Removed with its node.
    cancelled(tree, "99", false);
    tree.remove_node(root).unwrap();
    assert!(tree.take_shown_held_text(editor).is_none());
}

#[test]
fn a_view_run_keeps_a_held_text_of_a_composing_textarea() {
    let screen = Screen::new(Textarea::new("Ada"));
    let id = editors(&screen.live.borrow())[0];
    {
        let mut tree = screen.live.borrow_mut();
        tree.begin_text_composition(id);
        type_area(&mut tree, id, "東京");
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            unreachable!()
        };
        let mut props = props.clone();
        props["value"] = "held".into();
        tree.set_custom_props(id, &props);
    }
    screen.run(Textarea::new("Ada").rows(5)).unwrap();
    let mut tree = screen.live.borrow_mut();
    assert_eq!(text(&tree, id), "東京");
    assert_eq!(tree.held_text(id).unwrap().text(), "held");
    tree.cancel_text_composition(id);
    assert_eq!(text(&tree, id), "held");
}

#[test]
fn a_textarea_disabled_meanwhile_takes_and_reports_the_text() {
    let log = Log::default();
    let view = |disabled| {
        let log = log.clone();
        Textarea::new("Ada")
            .disabled(disabled)
            .on_change(move |text| log.borrow_mut().push(text))
    };
    let screen = Screen::new(view(false));
    let id = editors(&screen.live.borrow())[0];
    screen.live.borrow_mut().begin_text_composition(id);
    screen.run(view(true)).unwrap();
    type_area(&mut screen.live.borrow_mut(), id, "東京");
    screen.live.borrow_mut().end_text_composition(id);
    fire(&screen);
    assert_eq!(*log.borrow(), ["東京"]);

    // Disabled from the start of a composition: no edit.
    let mut tree = screen.live.borrow_mut();
    tree.begin_text_composition(id);
    assert!(!textarea::edit(&mut tree, id, |_| panic!()));
}
