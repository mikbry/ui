use super::Questionnaire;
use crate::{
    components::{
        overlay,
        view_input::{ViewEvent, ViewInput, ViewResponse},
        Mikui, ViewUpdate,
    },
    headless::questionnaire::{Choice, Item, Shortcuts, Status, Submission},
};
use mikui_runtime::{
    tree_access_semantics, view_geometry::ElementAttributes, AccessRole, AppTree, NodeId, NodeKind,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const WIDTH: f32 = 840.;

fn attribute<'a>(tree: &'a AppTree, id: NodeId, name: &str) -> Option<&'a str> {
    tree.presentation::<ElementAttributes>(id)?
        .0
        .iter()
        .find_map(|(key, value)| (*key == name).then_some(value.as_str()))
}

fn parts(tree: &AppTree, slot: &str) -> Vec<NodeId> {
    tree.nodes()
        .filter_map(|node| (attribute(tree, node.id, "data-slot") == Some(slot)).then_some(node.id))
        .collect()
}

fn only(tree: &AppTree, slot: &str) -> NodeId {
    let [id] = parts(tree, slot)[..] else {
        panic!("expected one {slot}");
    };
    id
}

fn selected(tree: &AppTree, id: NodeId) -> bool {
    attribute(tree, id, "aria-checked") == Some("true")
}

fn visible(tree: &AppTree, id: NodeId) -> bool {
    !tree.is_hidden_at_viewport(id, WIDTH)
}

fn button_disabled(tree: &AppTree, id: NodeId) -> bool {
    let NodeKind::Button(button) = &tree.get(id).unwrap().kind else {
        panic!("expected a button");
    };
    button.disabled
}

fn content(tree: &AppTree, id: NodeId) -> &str {
    let NodeKind::Text(text) = &tree.get(id).unwrap().kind else {
        panic!("expected text");
    };
    &text.content
}

fn editor_value(tree: &AppTree, id: NodeId) -> &str {
    let NodeKind::TextField(editor) = &tree.get(id).unwrap().kind else {
        panic!("expected a text field");
    };
    &editor.value
}

fn press(tree: &mut AppTree, root: NodeId, control: NodeId) -> bool {
    ViewInput::dispatch(tree, root, ViewEvent::Activate(control), WIDTH)
}

fn key(tree: &mut AppTree, root: NodeId, control: NodeId, key: &str) -> bool {
    ViewInput::dispatch(tree, root, ViewEvent::Key(control, key), WIDTH)
}

fn mount(questionnaire: Questionnaire) -> (Mikui, NodeId, ViewResponse) {
    let mut app = Mikui::new().child(questionnaire);
    let tree = app.tree_mut();
    let root = tree.get(tree.root()).unwrap().children[0];
    let response = tree.binding::<ViewResponse>(root).unwrap().clone();
    (app, root, response)
}

#[test]
fn controlled_navigation_projects_validation_progress_and_focus_on_live_parts() {
    let (mut app, root, response) = mount(
        Questionnaire::new(vec![
            Item::new("goal")
                .label("Goal")
                .required(true)
                .description("Choose a goal.")
                .choice(Choice::new("build"))
                .choice(Choice::new("review").description("Inspect the draft.")),
            Item::new("delivery")
                .required(true)
                .choice(Choice::new("brief")),
        ])
        .controlled(true)
        .shortcuts(Shortcuts::Letters),
    );
    let tree = app.tree_mut();
    assert!(tree
        .nodes()
        .all(|node| !matches!(node.kind, NodeKind::Custom { .. })));
    let [first, second] = parts(tree, "questionnaire-item")[..] else {
        panic!("expected two items");
    };
    let [build, review, brief] = parts(tree, "questionnaire-choice")[..] else {
        panic!("expected three choices");
    };
    let [first_error, _] = parts(tree, "questionnaire-error")[..] else {
        panic!("expected two errors");
    };
    let progress = only(tree, "questionnaire-progress");
    let next = only(tree, "questionnaire-next");
    let previous = only(tree, "questionnaire-previous");
    assert!(visible(tree, first));
    assert!(!visible(tree, second));
    assert!(!visible(tree, previous));
    assert_eq!(attribute(tree, second, "inert"), Some(""));
    assert_eq!(attribute(tree, progress, "aria-valuenow"), Some("1"));
    assert_eq!(attribute(tree, build, "tabindex"), Some("0"));
    assert!(!press(tree, root, brief));

    assert!(press(tree, root, next));
    assert_eq!(response.take_focus(), Some(build));
    assert_eq!(attribute(tree, first, "aria-invalid"), Some("true"));
    assert_eq!(attribute(tree, build, "aria-invalid"), Some("true"));
    assert_eq!(content(tree, first_error), "Choose an answer to continue.");
    let error_id = attribute(tree, first_error, "id").unwrap();
    assert!(attribute(tree, first, "aria-describedby")
        .unwrap()
        .split_whitespace()
        .any(|id| id == error_id));

    assert!(key(tree, root, first, "b"));
    assert_eq!(response.take_focus(), Some(review));
    assert!(selected(tree, review));
    assert_eq!(attribute(tree, review, "tabindex"), Some("0"));
    assert_eq!(attribute(tree, build, "tabindex"), Some("-1"));
    assert!(!visible(tree, first_error));
    let radio = tree_access_semantics(tree, tree.get(review).unwrap());
    assert_eq!(radio.role, AccessRole::Radio(true));
    assert_eq!(radio.description.as_deref(), Some("Inspect the draft."));

    assert!(key(tree, root, review, "Enter"));
    assert_eq!(response.take_focus(), Some(second));
    assert!(!visible(tree, first));
    assert!(visible(tree, second));
    assert_eq!(attribute(tree, second, "inert"), None);
    assert_eq!(attribute(tree, progress, "aria-valuenow"), Some("2"));
    assert_eq!(content(tree, progress), "Question 2 of 2");
    assert!(press(tree, root, previous));
    assert_eq!(response.take_focus(), Some(first));
    assert!(selected(tree, review));
    assert!(visible(tree, next));
}

#[test]
fn gated_actions_disabled_choices_and_outdated_targets_do_not_advance_the_form() {
    let (mut app, root, response) = mount(
        Questionnaire::new(vec![
            Item::new("permission")
                .required(true)
                .choice(Choice::new("blocked").disabled(true))
                .choice(Choice::new("allowed")),
            Item::new("verification")
                .required(true)
                .choice(Choice::new("tests")),
        ])
        .require_answer_to_navigate(true)
        .shortcuts(Shortcuts::Numbers),
    );
    let tree = app.tree_mut();
    let [first, second] = parts(tree, "questionnaire-item")[..] else {
        panic!("expected two items");
    };
    let [blocked, allowed, tests] = parts(tree, "questionnaire-choice")[..] else {
        panic!("expected three choices");
    };
    let next = only(tree, "questionnaire-next");
    let submit = only(tree, "questionnaire-submit");
    assert_eq!(attribute(tree, blocked, "aria-disabled"), Some("true"));
    assert_eq!(attribute(tree, blocked, "aria-keyshortcuts"), None);
    assert!(button_disabled(tree, next));
    assert!(!press(tree, root, blocked));
    assert!(!press(tree, root, next));
    assert!(!selected(tree, blocked));
    assert!(response.take_focus().is_none());

    assert!(press(tree, root, allowed));
    assert_eq!(response.take_focus(), Some(allowed));
    assert!(!button_disabled(tree, next));
    assert!(press(tree, root, next));
    assert_eq!(response.take_focus(), Some(second));
    assert!(visible(tree, submit));
    assert!(button_disabled(tree, submit));
    assert!(!press(tree, root, submit));
    assert!(!key(tree, root, first, "1"));
    assert!(!selected(tree, tests));
    assert!(response.take_focus().is_none());
    assert_eq!(attribute(tree, second, "aria-invalid"), Some("false"));
}

#[test]
fn refresh_reads_freeform_and_skip_and_reset_restore_the_saved_checkpoint() {
    let submissions = Rc::new(RefCell::new(Vec::<Submission>::new()));
    let resets = Rc::new(Cell::new(0));
    let (mut app, root, response) = mount(
        Questionnaire::new(vec![
            Item::new("goal")
                .required(true)
                .choice(Choice::new("ship").default_checked(true)),
            Item::new("notes")
                .choice(Choice::new("none"))
                .input("saved")
                .input_label("Additional notes"),
        ])
        .default_item("notes")
        .skip_action(true)
        .reset_label("Restore draft")
        .on_submit({
            let submissions = submissions.clone();
            move |submission, _| submissions.borrow_mut().push(submission.clone())
        })
        .on_reset({
            let resets = resets.clone();
            move || resets.set(resets.get() + 1)
        }),
    );
    let tree = app.tree_mut();
    let editor = only(tree, "questionnaire-input");
    let progress = only(tree, "questionnaire-progress");
    let skip = only(tree, "questionnaire-skip");
    let reset = only(tree, "questionnaire-reset");
    let previous = only(tree, "questionnaire-previous");
    let notes = tree
        .get(editor)
        .unwrap()
        .parent
        .and_then(|id| tree.get(id)?.parent)
        .unwrap();
    assert_eq!(attribute(tree, progress, "aria-valuenow"), Some("2"));
    assert_eq!(
        attribute(tree, editor, "aria-label"),
        Some("Additional notes")
    );
    assert_eq!(editor_value(tree, editor), "saved");

    assert!(tree.set_text_field_value(editor, "updated draft", 7, None));
    assert!(ViewUpdate::refresh(tree, root).is_some());
    assert!(key(tree, root, editor, "Enter"));
    assert!(submissions.borrow().is_empty());
    response.take_notification().unwrap()();
    assert_eq!(
        submissions.borrow()[0].get("notes").unwrap().values,
        ["updated draft"]
    );
    assert!(response.take_notification().is_none());

    assert!(press(tree, root, skip));
    response.take_notification().unwrap()();
    assert_eq!(
        submissions.borrow()[1].get("notes").unwrap().status,
        Status::Skipped
    );
    assert!(submissions.borrow()[1]
        .get("notes")
        .unwrap()
        .values
        .is_empty());
    assert_eq!(editor_value(tree, editor), "updated draft");

    assert!(press(tree, root, previous));
    assert!(press(tree, root, reset));
    assert_eq!(response.take_focus(), Some(notes));
    assert_eq!(only(tree, "questionnaire-input"), editor);
    assert_eq!(editor_value(tree, editor), "saved");
    assert_eq!(attribute(tree, progress, "aria-valuenow"), Some("2"));
    assert_eq!(resets.get(), 0);
    response.take_notification().unwrap()();
    assert_eq!(resets.get(), 1);
}

#[test]
fn custom_validation_redirects_without_submitting_and_dialog_success_returns_focus() {
    let submissions = Rc::new(Cell::new(0));
    let (mut app, root, response) = mount(
        Questionnaire::new(vec![
            Item::new("detail")
                .required(true)
                .choice(Choice::new("brief"))
                .choice(Choice::new("complete")),
            Item::new("audience")
                .required(true)
                .choice(Choice::new("public")),
        ])
        .layout(super::QuestionnaireLayout::Dialog)
        .controlled(true)
        .validate(|answers| {
            (answers.get("detail").unwrap().values == ["brief"]).then(|| {
                (
                    "detail".into(),
                    "Public answers need enough context.".into(),
                )
            })
        })
        .on_submit({
            let submissions = submissions.clone();
            move |_, _| submissions.set(submissions.get() + 1)
        }),
    );
    let tree = app.tree_mut();
    let (trigger, panel) = overlay::parts(tree, root).unwrap();
    let bounds = overlay::Bounds {
        x: 0.,
        y: 0.,
        width: WIDTH,
        height: 640.,
    };
    assert!(overlay::activate(tree, trigger, bounds).is_some());
    assert_eq!(overlay::modal_panel(tree), Some(panel));
    let [brief, complete, public] = parts(tree, "questionnaire-choice")[..] else {
        panic!("expected three choices");
    };
    let [error, _] = parts(tree, "questionnaire-error")[..] else {
        panic!("expected two errors");
    };
    let next = only(tree, "questionnaire-next");
    let submit = only(tree, "questionnaire-submit");
    assert!(press(tree, root, brief));
    assert!(press(tree, root, next));
    assert_eq!(overlay::dismiss(tree, false), Some(trigger));
    assert!(overlay::activate(tree, trigger, bounds).is_some());
    assert!(visible(tree, brief));
    assert!(!selected(tree, brief));
    assert!(press(tree, root, brief));
    assert!(press(tree, root, next));
    assert!(press(tree, root, public));
    assert!(press(tree, root, submit));
    assert_eq!(response.take_focus(), Some(brief));
    assert!(response.take_notification().is_none());
    assert!(!response.take_overlay_change());
    assert_eq!(overlay::modal_panel(tree), Some(panel));
    assert_eq!(content(tree, error), "Public answers need enough context.");

    assert!(press(tree, root, complete));
    assert!(!visible(tree, error));
    assert!(press(tree, root, next));
    assert!(selected(tree, public));
    assert!(press(tree, root, submit));
    assert_eq!(overlay::modal_panel(tree), None);
    assert!(response.take_overlay_change());
    assert_eq!(response.take_focus(), Some(trigger));
    assert_eq!(submissions.get(), 0);
    response.take_notification().unwrap()();
    assert_eq!(submissions.get(), 1);
}

#[test]
fn controlled_owner_can_veto_navigation_or_change_the_active_item() {
    let owner = Rc::new(RefCell::new("one".to_owned()));
    let read = owner.clone();
    let requested = Rc::new(RefCell::new(String::new()));
    let record = requested.clone();
    let (mut app, root, response) = mount(
        Questionnaire::new(vec![
            Item::new("one").choice(Choice::new("first")),
            Item::new("two").choice(Choice::new("second")),
        ])
        .controlled_item(
            move || read.borrow().clone(),
            move |next| *record.borrow_mut() = next.to_owned(),
        ),
    );
    let tree = app.tree_mut();
    let next = only(tree, "questionnaire-next");
    let submit = only(tree, "questionnaire-submit");
    let first = parts(tree, "questionnaire-choice")[0];
    assert!(press(tree, root, first));
    response.take_focus();
    assert!(press(tree, root, next));
    assert_eq!(&*requested.borrow(), "two");
    assert!(visible(tree, next));
    assert!(!visible(tree, submit));
    assert!(response.take_focus().is_none());
    *owner.borrow_mut() = "two".into();
    assert!(ViewUpdate::refresh(tree, root).is_some());
    assert!(visible(tree, submit));
    assert!(!visible(tree, next));
}
#[test]
fn footer_shortcuts_focus_choices_and_held_keys_leave_text_input_alone() {
    let (mut app, root, response) = mount(
        Questionnaire::new(vec![Item::new("context")
            .multiple(true)
            .choice(Choice::new("files"))
            .choice(Choice::new("tests"))
            .input("")])
        .shortcuts(Shortcuts::Letters),
    );
    let tree = app.tree_mut();
    let submit = only(tree, "questionnaire-submit");
    let editor = only(tree, "questionnaire-input");
    let choices = parts(tree, "questionnaire-choice");
    assert!(key(tree, root, submit, "b"));
    assert!(selected(tree, choices[1]));
    assert_eq!(response.take_focus(), Some(choices[1]));
    assert!(ViewInput::consume_repeat(tree, choices[1], "B"));
    assert!(ViewInput::consume_repeat(tree, submit, "b"));
    assert!(!ViewInput::consume_repeat(tree, submit, "z"));
    assert!(!ViewInput::consume_repeat(tree, editor, "b"));
    assert!(!key(tree, root, editor, "b"));
    assert!(ViewInput::consume_repeat(tree, editor, "Enter"));
    assert!(selected(tree, choices[1]));
}
