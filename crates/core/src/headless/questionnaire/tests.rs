use super::*;

fn required(name: &str) -> Item {
    Item::new(name)
        .required(true)
        .choice(Choice::new("first"))
        .choice(Choice::new("second"))
}

#[test]
fn validation_distinguishes_unanswered_and_intentionally_skipped() {
    let mut model = Questionnaire::new(vec![
        required("goal"),
        Item::new("notes").input(""),
        required("output"),
    ]);
    assert_eq!(model.progress().label().as_deref(), Some("Question 1 of 3"));
    assert_eq!(
        model.next_item().focus,
        Some(Focus::Choice { item: 0, choice: 0 })
    );
    assert!(model.error(0).is_some());
    assert!(!model.skip().handled);
    model.select(1);
    assert_eq!(model.error(0), None);
    assert_eq!(model.next_item().focus, Some(Focus::Item(1)));
    assert_eq!(model.next_item().focus, Some(Focus::Input(1)));
    assert_eq!(
        model.error(1),
        Some("Choose an answer or skip this question.")
    );
    model.edit("  ");
    assert_eq!(model.status(1), Status::Unanswered);
    assert_eq!(model.skip().focus, Some(Focus::Item(2)));
    assert_eq!(model.error(1), None);
    model.select(0);
    let submitted = model.submit().submission.unwrap();
    assert_eq!(submitted.get("goal").unwrap().values, ["second"]);
    assert_eq!(submitted.get("notes").unwrap().status, Status::Skipped);
    assert!(submitted.get("notes").unwrap().values.is_empty());
    assert_eq!(submitted.get("output").unwrap().values, ["first"]);
}

#[test]
fn skipping_the_last_item_submits_but_only_after_other_items_are_valid() {
    let mut model = Questionnaire::new(vec![required("before"), Item::new("optional")]);
    model.set_active("optional");
    let blocked = model.skip();
    assert!(blocked.submission.is_none());
    assert_eq!(blocked.focus, Some(Focus::Choice { item: 0, choice: 0 }));
    model.select(0);
    model.next_item();
    assert!(model.skip().submission.is_some());
}

#[test]
fn freeform_and_fixed_answers_share_single_selection_and_preserve_the_draft() {
    let mut model = Questionnaire::new(vec![required("answer").input("")]);
    model.select(0);
    model.edit("   ");
    assert!(model.checked(0, 0));
    model.edit("  A custom answer  ");
    assert!(!model.checked(0, 0));
    assert!(model.input_selected(0));
    assert_eq!(
        model.submit().submission.unwrap().answers[0].values,
        ["  A custom answer  "]
    );
    model.select(1);
    assert_eq!(model.input(0), Some("  A custom answer  "));
    assert!(!model.input_selected(0));
    assert_eq!(
        model.submit().submission.unwrap().answers[0].values,
        ["second"]
    );
}

#[test]
fn multiple_selection_is_ordered_and_reset_restores_the_saved_step() {
    let mut model = Questionnaire::new(vec![
        Item::new("kind")
            .required(true)
            .choice(Choice::new("upgrade").default_checked(true)),
        Item::new("checks")
            .multiple(true)
            .required(true)
            .choice(Choice::new("tests").default_checked(true))
            .choice(Choice::new("types").default_checked(true))
            .choice(Choice::new("manual"))
            .input("saved draft"),
    ])
    .default_item("checks");
    assert_eq!(model.active(), Some(1));
    model.select(2);
    model.select(1);
    model.edit("new draft");
    assert_eq!(
        model.submit().submission.unwrap().answers[1].values,
        ["tests", "manual", "new draft"]
    );
    model.previous();
    assert_eq!(model.reset().focus, Some(Focus::Item(1)));
    assert_eq!(
        model.submit().submission.unwrap().answers[1].values,
        ["tests", "types", "saved draft"]
    );
}

#[test]
fn disabled_and_conditional_steps_are_excluded_from_progress_and_submission() {
    let mut model = Questionnaire::new(vec![
        Item::new("runtime")
            .required(true)
            .choice(Choice::new("local"))
            .choice(Choice::new("cloud")),
        required("environment").enabled_if("runtime", "cloud"),
        required("unavailable").disabled(true),
        required("approval"),
    ]);
    assert_eq!(model.progress().total, 2);
    model.select(1);
    assert_eq!(model.progress().total, 3);
    model.next_item();
    assert_eq!(model.active(), Some(1));
    model.select(0);
    model.previous();
    model.select(0);
    assert_eq!(model.next_item().focus, Some(Focus::Item(3)));
    model.select(0);
    let submission = model.submit().submission.unwrap();
    assert!(submission.get("environment").is_none());
    assert!(submission.get("unavailable").is_none());
    model.set_disabled("approval", true);
    assert_eq!(model.active(), Some(0));
    assert!(model.progress().first && model.progress().last);
    model.select(1);
    assert!(model.checked(1, 0));
}

#[test]
fn controlled_navigation_and_schema_errors_wait_for_acknowledgement() {
    let mut model = Questionnaire::new(vec![required("detail"), required("audience")])
        .controlled(true)
        .require_answer_to_navigate(true);
    assert!(model.navigation().next_disabled);
    assert!(!model.next_item().handled);
    assert_eq!(
        model.key("Control+Enter", None, false, false).focus,
        Some(Focus::Choice { item: 0, choice: 0 })
    );
    model.select(0);
    let next = model.next_item();
    assert_eq!(next.requested_item.as_deref(), Some("audience"));
    assert_eq!(next.focus, None);
    assert_eq!(model.active(), Some(0));
    assert_eq!(model.set_active("audience").focus, Some(Focus::Item(1)));
    assert!(model.navigation().submit_disabled);
    model.select(1);
    assert!(model.submit().submission.is_some());

    let error = model.set_errors([("detail", "Public answers need enough context.")]);
    assert_eq!(error.requested_item.as_deref(), Some("detail"));
    let accepted = model.set_active("detail");
    assert_eq!(accepted.focus, Some(Focus::Choice { item: 0, choice: 0 }));
    assert_eq!(model.status(0), Status::Answered);
    assert_eq!(model.error(0), Some("Public answers need enough context."));
    assert!(!model.select(0).changed);
    assert_eq!(model.error(0), Some("Public answers need enough context."));
    model.select(1);
    assert_eq!(model.error(0), None);
}

#[test]
fn choice_shortcuts_and_arrow_focus_skip_disabled_choices_and_protect_editing() {
    let mut model = Questionnaire::new(vec![Item::new("choice")
        .required(true)
        .choice(Choice::new("withheld").disabled(true))
        .choice(Choice::new("one"))
        .choice(Choice::new("two"))
        .input("")])
    .shortcuts(Shortcuts::Letters);
    assert_eq!(model.shortcut(0, 0), None);
    assert_eq!(model.shortcut(0, 1), Some('A'));
    assert_eq!(
        model.key("b", None, false, false).focus,
        Some(Focus::Choice { item: 0, choice: 2 })
    );
    assert!(model.checked(0, 2));
    assert_eq!(
        model.key("ArrowDown", Some(2), false, false).focus,
        Some(Focus::Input(0))
    );
    assert_eq!(
        model.key("ArrowDown", None, true, false).focus,
        Some(Focus::Choice { item: 0, choice: 1 })
    );
    assert!(model.checked(0, 1));
    assert_eq!(
        model.key("ArrowRight", Some(1), false, true).focus,
        Some(Focus::Choice { item: 0, choice: 2 })
    );
    model.edit("typing");
    assert!(!model.key("ArrowDown", None, true, false).handled);
    assert!(!model.key("a", None, true, false).handled);
    assert!(!model.key("Enter", Some(1), false, false).changed);
    assert!(model.key("Enter", None, true, false).submission.is_some());
    model.set_shortcuts(Shortcuts::Numbers);
    assert_eq!(model.shortcut(0, 2), Some('2'));
    assert!(!model.key("b", None, false, false).handled);
    assert!(model.key("2", None, false, false).handled);
    model.set_shortcuts(Shortcuts::None);
    assert!(!model.key("2", None, false, false).handled);
}

#[test]
fn checkbox_arrows_move_focus_without_toggling_an_answer() {
    let mut model = Questionnaire::new(vec![required("checks").multiple(true)]);
    let target = model.key("ArrowDown", Some(0), false, false);
    assert_eq!(target.focus, Some(Focus::Choice { item: 0, choice: 1 }));
    assert_eq!(model.status(0), Status::Unanswered);
    model.key(" ", Some(1), false, false);
    assert!(model.checked(0, 1));
}

#[test]
fn all_modified_enter_spellings_consume_repeats() {
    for key in ["Control+Enter", "Ctrl+Enter", "Meta+Enter"] {
        let mut model = Questionnaire::new(vec![required("confirmation").input("answer")]);
        assert!(model.consume_repeat(key, false, true));
        assert!(model.key(key, None, true, false).submission.is_some());
    }
}

#[test]
fn semantics_keep_radio_groups_to_one_tab_stop_and_checkboxes_independent() {
    use mikui_runtime::{AccessAction, AccessChecked, AccessRole};

    let mut model = Questionnaire::new(vec![
        Item::new("radio")
            .choice(Choice::new("disabled").disabled(true))
            .choice(Choice::new("one").label("One").description("One option"))
            .choice(Choice::new("two")),
        required("checks").multiple(true),
    ]);
    assert!(!model.tab_stop(0, 0));
    assert!(model.tab_stop(0, 1));
    assert!(!model.tab_stop(0, 2));
    assert!(!model.tab_stop(1, 0));
    let radio = model.choice_semantics(0, 1);
    assert_eq!(radio.role, AccessRole::Radio(false));
    assert_eq!(radio.name.as_deref(), Some("One"));
    assert_eq!(radio.description.as_deref(), Some("One option"));
    assert_eq!(radio.actions, [AccessAction::Press]);
    assert!(model.choice_semantics(0, 0).disabled);
    assert!(model.choice_semantics(0, 0).actions.is_empty());
    model.select(2);
    assert!(model.tab_stop(0, 2));
    assert_eq!(model.choice_semantics(0, 2).role, AccessRole::Radio(true));
    model.next_item();
    assert!(!model.choice_semantics(0, 2).focusable);
    assert!(model.tab_stop(1, 0) && model.tab_stop(1, 1));
    model.select(1);
    assert_eq!(
        model.choice_semantics(1, 1).role,
        AccessRole::Checkbox(AccessChecked::Checked)
    );
    assert_eq!(
        model.progress_semantics().description.as_deref(),
        Some("Question 2 of 2")
    );
    assert!(!model.progress_semantics().focusable);
}
