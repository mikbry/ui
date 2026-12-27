//! What a Combobox chose and highlighted stays with its option when a view
//! runs again with other options.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::*;
use mikui_core::components::combobox::{
    follow_saved_choices, interact, options as options_of, ComboboxAppearance, Interaction,
    Snapshot,
};
use mikui_core::components::Combobox;
use mikui_runtime::{NodeId, NodeKind};

type Log = Rc<RefCell<Vec<usize>>>;

#[derive(Clone, Copy, Debug)]
enum Form {
    Plain,
    Nova,
    AutoHighlight,
    Multiple,
}

const FORMS: [Form; 3] = [Form::Plain, Form::Nova, Form::AutoHighlight];

/// A label that starts with `-` is a disabled option.
fn fruit(form: Form, options: &[&str], log: &Log) -> Combobox {
    let log = log.clone();
    let start = Combobox::new("Fruit").appearance(ComboboxAppearance {
        nova: !matches!(form, Form::Plain),
        auto_highlight: matches!(form, Form::AutoHighlight),
        multiple: matches!(form, Form::Multiple),
        ..Default::default()
    });
    options
        .iter()
        .fold(start, |combo, option| match option.strip_prefix('-') {
            Some(label) => combo.item_disabled(label),
            None => combo.item(*option),
        })
        .on_select(move |at| log.borrow_mut().push(at))
}

fn owner(screen: &Screen) -> NodeId {
    screen.live.borrow().get(screen.root()).unwrap().children[0]
}

fn state(screen: &Screen) -> Snapshot {
    let tree = screen.live.borrow();
    let NodeKind::Custom { props, .. } = &tree.get(owner(screen)).unwrap().kind else {
        panic!("a Combobox");
    };
    Snapshot::from_props(props).unwrap()
}

/// Do something to the Combobox and run the handler it returns.
fn act(screen: &Screen, interaction: Interaction<'_>) {
    let id = owner(screen);
    let (_, action) = interact(&mut screen.live.borrow_mut(), id, interaction).unwrap();
    if let Some(action) = action {
        screen.live.borrow_mut().fire_action(action);
    }
}

fn label(state: &Snapshot, at: Option<usize>) -> Option<String> {
    at.map(|at| state.model.items()[at].label().to_owned())
}

fn chosen(state: &Snapshot) -> (Option<String>, Vec<String>) {
    let values = state.values.iter();
    (
        label(state, state.model.value()),
        values.filter_map(|&at| label(state, Some(at))).collect(),
    )
}

/// An open list with `Banana` highlighted.
fn open_on_banana(form: Form, log: &Log) -> Screen {
    let screen = Screen::new(fruit(form, &["Apple", "Banana", "Cherry"], log));
    act(&screen, Interaction::Open);
    act(&screen, Interaction::Highlight(1));
    screen
}

#[test]
fn the_highlighted_option_is_followed_and_enter_chooses_it() {
    for form in FORMS {
        for next in [
            &["Date", "Apple", "Banana", "Cherry"][..],
            &["Cherry", "Apple", "Banana"],
            &["Banana"],
        ] {
            let log = Log::default();
            let screen = open_on_banana(form, &log);
            screen.run(fruit(form, next, &log)).unwrap();
            let state = state(&screen);
            let highlighted = state.model.selected_index();
            assert_eq!(label(&state, highlighted).as_deref(), Some("Banana"));
            act(&screen, Interaction::Confirm);
            assert_eq!(*log.borrow(), [highlighted.unwrap()], "{form:?} {next:?}");
        }
    }
}

#[test]
fn a_highlighted_option_that_is_gone_or_disabled_gives_no_choice() {
    for form in FORMS {
        for next in [
            &["Apple", "Cherry"][..],
            &["Apple", "Date", "Cherry"],
            &["Apple", "-Banana", "Cherry"],
        ] {
            let log = Log::default();
            let screen = open_on_banana(form, &log);
            screen.run(fruit(form, next, &log)).unwrap();
            assert!(state(&screen).model.is_open());
            assert_eq!(state(&screen).model.selected_index(), None, "{form:?}");
            act(&screen, Interaction::Confirm);
            assert!(log.borrow().is_empty(), "{form:?} {next:?}");
            assert_eq!(state(&screen).model.value(), None);
            // The arrows start again from the first option.
            act(&screen, Interaction::Next);
            assert_eq!(state(&screen).model.selected_index(), Some(0));
        }
    }
}

#[test]
fn a_value_follows_its_option_and_is_forgotten_with_it() {
    for form in FORMS {
        let log = Log::default();
        let screen = open_on_banana(form, &log);
        act(&screen, Interaction::Confirm);
        screen
            .run(fruit(form, &["Date", "Apple", "Banana"], &log))
            .unwrap();
        assert_eq!(chosen(&state(&screen)).0.as_deref(), Some("Banana"));
        screen.run(fruit(form, &["Banana", "Apple"], &log)).unwrap();
        assert_eq!(chosen(&state(&screen)).0.as_deref(), Some("Banana"));
        screen.run(fruit(form, &["Apple", "Cherry"], &log)).unwrap();
        assert_eq!(chosen(&state(&screen)).0, None, "{form:?}");
        // It does not come back with another option at its place.
        screen.run(fruit(form, &["Apple", "Banana"], &log)).unwrap();
        assert_eq!(chosen(&state(&screen)).0, None);
    }
}

#[test]
fn chosen_values_follow_their_options() {
    let log = Log::default();
    let screen = Screen::new(fruit(Form::Multiple, &["Apple", "Banana", "Cherry"], &log));
    act(&screen, Interaction::Open);
    act(&screen, Interaction::Choose(1));
    act(&screen, Interaction::Choose(2));
    for (next, kept) in [
        (
            &["Date", "Apple", "Banana", "Cherry"][..],
            &["Banana", "Cherry"][..],
        ),
        (&["Cherry", "Banana", "Apple"], &["Banana", "Cherry"]),
        (&["-Cherry", "Banana"], &["Banana", "Cherry"]),
        (&["Cherry"], &["Cherry"]),
        (&["Apple", "Banana"], &[]),
    ] {
        screen.run(fruit(Form::Multiple, next, &log)).unwrap();
        assert_eq!(chosen(&state(&screen)).1, kept, "{next:?}");
    }
}

#[test]
fn options_of_one_label_are_told_apart_by_their_group() {
    let grouped = |groups: &[&str]| {
        groups.iter().fold(Combobox::new("Size"), |combo, &group| {
            combo.grouped_item(group, "Large")
        })
    };
    let screen = Screen::new(grouped(&["Shirts", "Shoes"]));
    act(&screen, Interaction::Open);
    act(&screen, Interaction::Choose(1));
    screen.run(grouped(&["Hats", "Shirts", "Shoes"])).unwrap();
    assert_eq!(state(&screen).model.value(), Some(2));
}

#[test]
fn a_list_that_was_empty_takes_the_views_choice_and_an_equal_run_is_no_change() {
    let log = Log::default();
    let screen = Screen::new(fruit(Form::Plain, &[], &log).value(1));
    screen
        .run(fruit(Form::Plain, &["Apple", "Banana"], &log).value(1))
        .unwrap();
    assert_eq!(state(&screen).model.value(), Some(1));
    act(&screen, Interaction::Open);
    let outcome = screen
        .run(fruit(Form::Plain, &["Apple", "Banana"], &log).value(1))
        .unwrap();
    assert!(!outcome.changed);
}

#[test]
fn options_that_arrive_under_a_typed_filter_get_the_usual_highlight() {
    for (form, highlighted) in [
        (Form::Plain, Some(1)),
        (Form::AutoHighlight, Some(1)),
        (Form::Nova, None),
    ] {
        let log = Log::default();
        let screen = Screen::new(fruit(form, &[], &log));
        act(&screen, Interaction::Filter("Ast"));
        screen
            .run(fruit(form, &["Angular", "Astro"], &log))
            .unwrap();
        assert!(state(&screen).model.is_open());
        assert_eq!(
            state(&screen).model.selected_index(),
            highlighted,
            "{form:?}"
        );
    }
}

#[test]
fn a_chosen_option_that_becomes_disabled_is_not_chosen_again() {
    for form in FORMS {
        let log = Log::default();
        let screen = open_on_banana(form, &log);
        act(&screen, Interaction::Confirm);
        log.borrow_mut().clear();
        screen
            .run(fruit(form, &["Apple", "-Banana", "Cherry"], &log))
            .unwrap();
        // As a disabled start value: it is not the value while it is disabled.
        assert_eq!(state(&screen).model.value(), None, "{form:?}");
        screen
            .run(fruit(form, &["Apple", "Banana", "Cherry"], &log))
            .unwrap();
        assert_eq!(chosen(&state(&screen)).0.as_deref(), Some("Banana"));
        screen
            .run(fruit(form, &["Apple", "-Banana", "Cherry"], &log))
            .unwrap();
        act(&screen, Interaction::Open);
        act(&screen, Interaction::Confirm);
        assert!(!log.borrow().contains(&1), "{form:?}");
    }
}

#[test]
fn options_renamed_in_place_stay_chosen_but_not_highlighted() {
    let log = Log::default();
    let screen = open_on_banana(Form::Plain, &log);
    act(&screen, Interaction::Confirm);
    act(&screen, Interaction::Open);
    screen
        .run(fruit(Form::Plain, &["Pomme", "Banane", "Cerise"], &log))
        .unwrap();
    let shown = state(&screen);
    assert_eq!(chosen(&shown).0.as_deref(), Some("Banane"));
    assert_eq!(shown.model.selected_index(), None);
    act(&screen, Interaction::Confirm);
    assert_eq!(*log.borrow(), [1], "Enter chose nothing");

    let screen = Screen::new(fruit(Form::Multiple, &["Apple", "Banana"], &log).values([1]));
    screen
        .run(fruit(Form::Multiple, &["Pomme", "Banane"], &log))
        .unwrap();
    assert_eq!(chosen(&state(&screen)).1, ["Banane"]);
}

fn described(options: &[(&str, &str)]) -> Combobox {
    options.iter().fold(
        Combobox::new("City").appearance(ComboboxAppearance {
            multiple: true,
            ..Default::default()
        }),
        |combo, &(label, description)| combo.described_item(label, description),
    )
}

/// The descriptions of the chosen and of the highlighted option.
fn picked(screen: &Screen) -> (Vec<String>, Option<String>) {
    let state = state(screen);
    let text = |at: usize| state.description(at).unwrap_or_default().to_owned();
    (
        state.values.iter().map(|&at| text(at)).collect(),
        state.model.selected_index().map(text),
    )
}

/// The second of `options` chosen and highlighted, then the view runs with `next`.
fn run_described(options: &[(&str, &str)], next: &[(&str, &str)]) -> (Screen, Vec<String>) {
    let screen = Screen::new(described(options));
    act(&screen, Interaction::Open);
    act(&screen, Interaction::Choose(1));
    act(&screen, Interaction::Highlight(1));
    let id = owner(&screen);
    let mut saved = match &screen.live.borrow().get(id).unwrap().kind {
        NodeKind::Custom { props, .. } => props.clone(),
        _ => panic!("a Combobox"),
    };
    let before = options_of(&screen.live.borrow(), id).unwrap();
    screen.run(described(next)).unwrap();
    let after = options_of(&screen.live.borrow(), id).unwrap();
    follow_saved_choices(&mut saved, &before, &after);
    let saved = Snapshot::from_props(&saved).unwrap();
    let saved = saved.values.iter();
    let saved = saved
        .map(|&at| next.get(at).map_or("", |option| option.1).to_owned())
        .collect();
    (screen, saved)
}

#[test]
fn options_of_one_label_are_followed_by_their_description() {
    let (il, ma) = (("Springfield", "IL"), ("Springfield", "MA"));
    let (screen, saved) = run_described(&[il, ma], &[ma, il]);
    assert_eq!(picked(&screen), (vec!["MA".into()], Some("MA".into())));
    assert_eq!(saved, ["MA"]);
    // Another one of that label does not disturb it.
    let (screen, _) = run_described(&[il, ma], &[("Springfield", "OR"), il, ma]);
    assert_eq!(picked(&screen), (vec!["MA".into()], Some("MA".into())));
}

#[test]
fn a_new_description_of_the_only_option_of_a_label_keeps_it() {
    let (screen, saved) = run_described(
        &[("Salem", "MA"), ("Springfield", "IL")],
        &[("Springfield", "Illinois"), ("Salem", "MA")],
    );
    let kept = "Illinois".to_owned();
    assert_eq!(picked(&screen), (vec![kept.clone()], Some(kept)));
    assert_eq!(saved, ["Illinois"]);
}

#[test]
fn an_option_that_cannot_be_told_apart_gives_no_choice() {
    let (il, ma) = (("Springfield", "IL"), ("Springfield", "MA"));
    let cases: [(&[_], &[_]); 4] = [
        // The description changed, and the label is not the option's alone.
        (&[il, ma], &[il, ("Springfield", "OH")]),
        (&[il, ma], &[il]),
        // Twins, whose count changed.
        (&[ma, ma], &[ma, ma, ma]),
        (&[ma, ma], &[il, ma]),
    ];
    for (options, next) in cases {
        let (screen, saved) = run_described(options, next);
        assert_eq!(picked(&screen), (vec![], None), "{options:?} {next:?}");
        assert!(saved.is_empty(), "{options:?} {next:?}");
    }
    // Gone while the others moved and got new descriptions: not a rename.
    let (screen, saved) = run_described(
        &[("Banana", "3 left"), ("Apple", "5 left")],
        &[("Cherry", "1 left"), ("Banana", "2 left")],
    );
    assert_eq!(picked(&screen), (vec![], None));
    assert!(saved.is_empty());
    // Twins that are all still there go by their order.
    let (screen, _) = run_described(&[ma, ma], &[il, ma, ma]);
    assert_eq!(state(&screen).values, [2]);
}
