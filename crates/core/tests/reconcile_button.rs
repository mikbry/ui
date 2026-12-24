//! Trial of the comparison: Button.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::element_command::{self, confirm_copy, Effect};
use mikui_core::components::trial::Trial;
use mikui_core::components::{Button, ButtonIconPosition, ButtonSize, Kbd};
use mikui_runtime::{ButtonVariant, NodeKind};

#[derive(Clone)]
struct Input {
    label: &'static str,
    variant: ButtonVariant,
    disabled: bool,
    class: &'static str,
    title: Option<&'static str>,
    icon: Option<bool>,
    size: Option<ButtonSize>,
    handler: Option<usize>,
}

fn input() -> Input {
    Input {
        label: "Save",
        variant: ButtonVariant::Primary,
        disabled: false,
        class: "px-4",
        title: Some("Save the file"),
        icon: Some(false),
        size: Some(ButtonSize::Sm),
        handler: Some(1),
    }
}

fn icon(open: bool) -> mikui_vector::Document {
    mikui_core::components::icon::glyph::chevron_document(open)
}

type Log = Rc<RefCell<Vec<usize>>>;

fn view(input: &Input, log: &Log) -> Button {
    let mut button = Button::new(input.label)
        .variant(input.variant)
        .disabled(input.disabled)
        .class(input.class);
    if let Some(title) = input.title {
        button = button.title(title);
    }
    if let Some(open) = input.icon {
        button = button.icon(ButtonIconPosition::Start, icon(open));
    }
    if let Some(size) = input.size {
        button = button.size(size);
    }
    if let Some(version) = input.handler {
        let log = log.clone();
        button = button.on_press(move || log.borrow_mut().push(version));
    }
    button
}

#[test]
fn a_run_with_the_same_input_changes_nothing() {
    let log = Log::default();
    let trial = Trial::new(view(&input(), &log));
    let before = marks(&trial);
    trial.run(view(&input(), &log)).unwrap();
    assert_untouched(&trial, before);
}

#[test]
fn a_new_handler_alone_changes_no_revision_and_keeps_the_id() {
    let log = Log::default();
    let trial = Trial::new(view(&input(), &log));
    let id = buttons(&trial.live.borrow())[0];
    let action = on_press(&trial.live.borrow(), id);
    let before = marks(&trial);
    let next = Input {
        handler: Some(2),
        ..input()
    };
    trial.run(view(&next, &log)).unwrap();
    assert_untouched(&trial, before);
    assert_eq!(on_press(&trial.live.borrow(), id), action);
}

#[test]
fn every_input_change_gives_the_fresh_result_on_the_same_node() {
    let log = Log::default();
    let trial = Trial::new(view(&input(), &log));
    let id = buttons(&trial.live.borrow())[0];
    let changes: [fn(&mut Input); 10] = [
        |i| i.label = "Saved",
        |i| i.variant = ButtonVariant::Ghost,
        |i| i.disabled = true,
        |i| i.class = "px-8 text-xl",
        |i| i.title = None,
        |i| i.icon = Some(true),
        |i| i.icon = None,
        |i| i.size = None,
        |i| i.handler = None,
        |i| {
            i.title = Some("Again");
            i.handler = Some(3);
        },
    ];
    let mut next = input();
    for change in changes {
        change(&mut next);
        let before = marks(&trial);
        trial.run(view(&next, &log)).unwrap();
        assert_ne!(marks(&trial).0, before.0);
        assert_like_fresh(&trial, &trial.build(view(&next, &log)).0, &[]);
        assert_eq!(buttons(&trial.live.borrow()), [id]);
    }
}

#[test]
fn the_handler_of_the_last_applied_run_fires() {
    let log = Log::default();
    let trial = Trial::new(view(&input(), &log));
    let id = buttons(&trial.live.borrow())[0];
    press_button(&trial, id);
    for version in [2, 3] {
        let next = Input {
            handler: Some(version),
            ..input()
        };
        trial.run(view(&next, &log)).unwrap();
        press_button(&trial, id);
    }
    assert_eq!(*log.borrow(), [1, 2, 3]);
}

fn counted(drops: &Rc<Cell<usize>>) -> Button {
    let token = Token(drops.clone());
    Button::new("Go").on_press(move || {
        let _keep = &token;
    })
}

#[test]
fn ten_thousand_runs_keep_the_action_table_and_drop_each_handler_once() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::new(counted(&drops));
    let slots = trial.live.borrow().actions().len();
    for run in 1..=10_000 {
        trial.run(counted(&drops)).unwrap();
        assert_eq!(drops.get(), run);
    }
    assert_eq!(trial.live.borrow().actions().len(), slots);
    drop(trial);
    assert_eq!(drops.get(), 10_001);
}

#[test]
fn a_handler_that_comes_and_goes_does_not_grow_the_table() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::new(counted(&drops));
    for _ in 0..100 {
        trial.run(Button::new("Go")).unwrap();
        trial.run(counted(&drops)).unwrap();
    }
    assert_eq!(trial.live.borrow().actions().len(), 1);
    assert_eq!(drops.get(), 100);
}

#[test]
fn a_run_that_is_thrown_away_changes_nothing_and_drops_its_handlers() {
    let log = Log::default();
    let trial = Trial::new(view(&input(), &log));
    let id = buttons(&trial.live.borrow())[0];
    let before = marks(&trial);
    let count = |trial: &Trial| {
        let tree = trial.live.borrow();
        (tree.len(), tree.actions().len())
    };
    let size = count(&trial);
    let drops = Rc::new(Cell::new(0));
    drop(trial.build(counted(&drops)));
    assert_eq!(drops.get(), 1);
    assert_untouched(&trial, before);
    assert_eq!(count(&trial), size);
    press_button(&trial, id);
    assert_eq!(*log.borrow(), [1]);
}

#[test]
fn a_dropped_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::default();
    let button = || {
        let guard = Reenter(Rc::downgrade(&trial.live), drops.clone());
        Button::new("Go").on_press(move || {
            let _keep = &guard;
        })
    };
    trial.run(button()).unwrap();
    trial.run(button()).unwrap();
    assert_eq!(drops.get(), 1, "replaced");
    trial.run(Button::new("Go")).unwrap();
    assert_eq!(drops.get(), 2, "removed with the handler");
    trial.run(button()).unwrap();
    trial.run(mikui_core::components::View::new()).unwrap();
    assert_eq!(drops.get(), 3, "removed with the node");
}

#[test]
fn a_shortcut_keeps_pointing_at_its_own_child() {
    let shortcut = |key: &str| Button::new("Accept").shortcut(Kbd::new(key));
    let trial = Trial::new(shortcut("A"));
    let before = marks(&trial);
    trial.run(shortcut("A")).unwrap();
    assert_untouched(&trial, before);
    trial.run(shortcut("B")).unwrap();
    assert_like_fresh(&trial, &trial.build(shortcut("B")).0, &[]);
    trial.run(Button::new("Accept")).unwrap();
    assert_like_fresh(&trial, &trial.build(Button::new("Accept")).0, &[]);
}

fn pressed(trial: &Trial) -> Option<bool> {
    let tree = trial.live.borrow();
    let id = buttons(&tree)[0];
    tree.presentation::<element_command::ButtonState>(id)
        .and_then(|state| state.pressed)
}

fn dispatch(trial: &Trial) -> Option<element_command::CommandResult> {
    let id = buttons(&trial.live.borrow())[0];
    element_command::dispatch(&mut trial.live.borrow_mut(), id)
}

#[test]
fn a_toggle_button_keeps_its_pressed_state_and_takes_new_input() {
    let toggle = |label, start| Button::new(label).toggle_pressed(start);
    let trial = Trial::new(toggle("Bold", false));
    dispatch(&trial);
    assert_eq!(pressed(&trial), Some(true));
    let before = marks(&trial);
    trial.run(toggle("Bold", false)).unwrap();
    assert_untouched(&trial, before);
    trial.run(toggle("Strong", false)).unwrap();
    assert_eq!(pressed(&trial), Some(true));
    dispatch(&trial);
    assert_eq!(pressed(&trial), Some(false));
    // A plain button that becomes a toggle starts from the start value.
    trial.run(Button::new("Strong")).unwrap();
    assert_eq!(pressed(&trial), None);
    assert!(dispatch(&trial).is_none());
    trial.run(toggle("Strong", true)).unwrap();
    assert_eq!(pressed(&trial), Some(true));
}

/// The press handler takes no value, so the wanted state is not reported: the
/// application has to know what it last gave.
#[test]
fn a_decided_toggle_button_shows_only_what_it_is_given() {
    let log = Log::default();
    let toggle = |on| {
        let log = log.clone();
        Button::new("Bold")
            .toggle_pressed(on)
            .trial_decided()
            .on_press(move || log.borrow_mut().push(usize::from(on)))
    };
    let trial = Trial::new(toggle(false));
    let before = marks(&trial);
    let id = buttons(&trial.live.borrow())[0];
    press_button(&trial, id);
    assert!(dispatch(&trial).is_none());
    assert_eq!(*log.borrow(), [0], "one press, without the wanted value");
    assert_untouched(&trial, before);
    assert_eq!(pressed(&trial), Some(false));
    trial.run(toggle(true)).unwrap();
    assert_eq!(pressed(&trial), Some(true));
    assert_like_fresh(&trial, &trial.build(toggle(true)).0, &[]);
}

fn leading_icon(trial: &Trial) -> mikui_runtime::IconDocument {
    let tree = trial.live.borrow();
    match &tree.get(buttons(&tree)[0]).unwrap().kind {
        NodeKind::Button(props) => {
            let details = props.details.as_ref().unwrap();
            details.leading_icon.clone().unwrap()
        }
        _ => unreachable!(),
    }
}

fn feedback(idle: bool, active: bool) -> Button {
    Button::new("Star")
        .icon(ButtonIconPosition::Start, icon(idle))
        .feedback_icon(ButtonIconPosition::Start, icon(active))
}

#[test]
fn a_pressed_button_keeps_its_feedback_icon_and_takes_new_icons() {
    let toggle = |idle, active| feedback(idle, active).toggle_pressed(false);
    let trial = Trial::new(toggle(false, true));
    dispatch(&trial);
    assert_eq!(leading_icon(&trial), icon(true).into());
    let before = marks(&trial);
    trial.run(toggle(false, true)).unwrap();
    assert_untouched(&trial, before);
    assert_eq!(leading_icon(&trial), icon(true).into());
    // Both icons change while the button is pressed.
    trial.run(toggle(true, false)).unwrap();
    assert_eq!(pressed(&trial), Some(true));
    assert_eq!(leading_icon(&trial), icon(false).into());
    dispatch(&trial);
    assert_eq!(leading_icon(&trial), icon(true).into());
    let before = marks(&trial);
    trial.run(toggle(true, false)).unwrap();
    assert_untouched(&trial, before);
}

#[test]
fn a_copied_button_keeps_its_feedback_icon_until_the_copy_expires() {
    let copy = |idle, active| feedback(idle, active).copy_text("x");
    let trial = Trial::new(copy(false, true));
    let Some(Effect::CopyWithFeedback { request, .. }) = dispatch(&trial).map(|r| r.effect) else {
        panic!("a copy request");
    };
    assert!(confirm_copy(&mut trial.live.borrow_mut(), request));
    let before = marks(&trial);
    trial.run(copy(false, true)).unwrap();
    assert_untouched(&trial, before);
    assert_eq!(leading_icon(&trial), icon(true).into());
    trial.run(copy(true, false)).unwrap();
    assert_eq!(leading_icon(&trial), icon(false).into());
    assert!(element_command::expire_copy(
        &mut trial.live.borrow_mut(),
        request
    ));
    assert_eq!(leading_icon(&trial), icon(true).into());
    let before = marks(&trial);
    trial.run(copy(true, false)).unwrap();
    assert_untouched(&trial, before);
}

/// The pressed state is data, but the icon that shows it is written into the
/// node's input: without the hook the run puts the idle icon back.
#[test]
fn way_a_cannot_keep_the_feedback_icon_without_a_hook() {
    let toggle = || feedback(false, true).toggle_pressed(false);
    let trial = Trial::new(toggle());
    dispatch(&trial);
    let mut spare = trial.build(toggle());
    for id in below(&spare.0, spare.0.root()) {
        spare.0.clear_before_compare(id);
    }
    trial.apply(spare).unwrap();
    assert_eq!(pressed(&trial), Some(true));
    assert_eq!(
        leading_icon(&trial),
        icon(false).into(),
        "wrong: it should stay active"
    );
}

/// The text to copy is input and the running request is the button's own, so
/// they are two attachments and data is enough.
#[test]
fn a_copy_button_keeps_a_pending_copy_and_takes_new_text() {
    let copy = |text| Button::new("Copy").copy_text(text);
    let trial = Trial::new(copy("old"));
    let Some(Effect::CopyWithFeedback { request, .. }) = dispatch(&trial).map(|r| r.effect) else {
        panic!("a copy request");
    };
    let before = marks(&trial);
    trial.run(copy("old")).unwrap();
    assert_untouched(&trial, before);
    trial.run(copy("new")).unwrap();
    assert!(confirm_copy(&mut trial.live.borrow_mut(), request));
    // Success survives a run too.
    let before = marks(&trial);
    trial.run(copy("new")).unwrap();
    assert_untouched(&trial, before);
    let Some(Effect::CopyWithFeedback { text, .. }) = dispatch(&trial).map(|r| r.effect) else {
        panic!("a copy request");
    };
    assert_eq!(text, "new");
}

/// Every type the trial's buttons attach, so that a type that holds ids cannot
/// appear unnoticed.
#[test]
fn the_attached_types_are_the_reviewed_ones() {
    let trial = Trial::default();
    let trees = [
        trial.build(view(&input(), &Log::default())),
        trial.build(Button::new("A").full_width(true).submit()),
        trial.build(Button::new("A").shortcut(Kbd::new("⌘K"))),
        trial.build(Button::new("A").copy_text("x")),
        trial.build(
            Button::new("A")
                .icon(ButtonIconPosition::Start, icon(false))
                .feedback_icon(ButtonIconPosition::Start, icon(true))
                .toggle_pressed(true),
        ),
    ];
    let mut types: Vec<_> = trees
        .iter()
        .flat_map(|spare| {
            let ids = below(&spare.0, spare.0.root());
            ids.into_iter().flat_map(|id| spare.0.attachment_types(id))
        })
        .map(|name| name.rsplit("::").next().unwrap())
        .collect();
    types.sort_unstable();
    types.dedup();
    // Of these, `ButtonState`, `ElementCommand` and `InlineEndContent` hold
    // node ids and declare it.
    assert_eq!(
        types,
        [
            "AccessSemantics",
            "ButtonState",
            "ClipboardButton",
            "ClipboardText",
            "CopyState",
            "ElementAttributes",
            "ElementCommand",
            "FeedbackIcon",
            "InlineElement",
            "InlineEndContent",
            "Passive",
            "Pressed",
            "Role",
            "Surface",
            "ViewGeometry",
        ]
    );
}
