//! Program writes while an input method composes (ADR 0026), on single-line
//! and multi-line editors.

use mikui_runtime::interact::{self, Selector};
use mikui_runtime::{ActionValue, AppTree, NodeId, NodeKind};
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

type Seen = Rc<RefCell<Vec<String>>>;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Line,
    Area,
}

const KINDS: [Kind; 2] = [Kind::Line, Kind::Area];

/// What an editor shows: text, caret, anchor.
type Shown = (String, usize, Option<usize>);

fn at(text: &str, caret: usize, anchor: Option<usize>) -> Shown {
    (text.to_owned(), caret, anchor)
}

fn end_of(text: &str) -> Shown {
    at(text, text.len(), None)
}

impl Kind {
    fn add(self, tree: &mut AppTree, value: &str) -> (NodeId, Seen) {
        let root = tree.root();
        let id = match self {
            Self::Line => tree
                .push_text_field(root, value, "Name", "", false, false, None)
                .unwrap(),
            Self::Area => {
                let props = json!({"value": value, "caret": value.len(), "anchor": null});
                tree.push_custom(root, "textarea", props, "").unwrap()
            }
        };
        let seen = Seen::default();
        let log = seen.clone();
        let action = tree.actions_mut().register_local(move |ctx| {
            if let Some(ActionValue::Text(text)) = ctx.take_value() {
                log.borrow_mut().push(text);
            }
        });
        assert!(tree.set_text_change_action(id, action));
        (id, seen)
    }

    fn user(self, tree: &mut AppTree, id: NodeId, text: &str) {
        self.select(tree, id, text, text.len(), None);
    }

    fn select(
        self,
        tree: &mut AppTree,
        id: NodeId,
        text: &str,
        caret: usize,
        anchor: Option<usize>,
    ) {
        match self {
            Self::Line => {
                tree.edit_text_field(id, text, caret, anchor);
            }
            Self::Area => {
                tree.edit_textarea(id, &area_props(tree, id, text, caret, anchor));
            }
        }
    }

    fn program(self, tree: &mut AppTree, id: NodeId, text: &str) -> bool {
        self.program_at(tree, id, text, text.len(), None)
    }

    fn program_at(
        self,
        tree: &mut AppTree,
        id: NodeId,
        text: &str,
        caret: usize,
        anchor: Option<usize>,
    ) -> bool {
        match self {
            Self::Line => tree.set_text_field_value(id, text, caret, anchor),
            Self::Area => {
                let props = area_props(tree, id, text, caret, anchor);
                tree.set_custom_props(id, &props)
            }
        }
    }

    fn disable(self, tree: &mut AppTree, id: NodeId) {
        match self {
            Self::Line => {
                tree.set_text_field_presentation(id, "Name", true);
            }
            Self::Area => {
                let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                    panic!("a textarea");
                };
                let mut props = props.clone();
                props["disabled"] = json!(true);
                // Leaving the text out is how to write something else only.
                if tree.is_composing(id) {
                    for key in ["value", "caret", "anchor"] {
                        props.as_object_mut().unwrap().remove(key);
                    }
                }
                tree.set_custom_props(id, &props);
            }
        }
    }
}

fn area_props(
    tree: &AppTree,
    id: NodeId,
    text: &str,
    caret: usize,
    anchor: Option<usize>,
) -> serde_json::Value {
    let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
        panic!("a textarea");
    };
    let mut props = props.clone();
    props["value"] = json!(text);
    props["caret"] = json!(caret);
    props["anchor"] = json!(anchor);
    props
}

fn shown(tree: &AppTree, id: NodeId) -> Shown {
    match &tree.get(id).unwrap().kind {
        NodeKind::TextField(field) => (field.value.clone(), field.caret, field.anchor),
        NodeKind::Custom { props, .. } => (
            props["value"].as_str().unwrap().to_owned(),
            props["caret"].as_u64().unwrap() as usize,
            props["anchor"].as_u64().map(|at| at as usize),
        ),
        _ => panic!("an editor"),
    }
}

fn fire(tree: &mut AppTree) {
    while let Some((action, value)) = tree.take_action_report() {
        tree.fire_action_with(action, value);
    }
}

/// A field that holds `Rocket` and shows `東京` in a composition.
fn composing(kind: Kind) -> (AppTree, NodeId, Seen) {
    let mut tree = AppTree::new();
    let (id, seen) = kind.add(&mut tree, "Rocket");
    tree.begin_text_composition(id);
    kind.user(&mut tree, id, "東京");
    (tree, id, seen)
}

fn end(tree: &mut AppTree, id: NodeId) {
    tree.end_text_composition(id);
    fire(tree);
}

#[test]
fn a_held_write_moves_nothing_and_the_last_one_wins() {
    for kind in KINDS {
        let (mut tree, id, seen) = composing(kind);
        tree.clear_dirty();
        let revision = tree.subtree_revision(id);
        // Another text, the one on screen, and the one from the start.
        for text in ["Gemini", "東京", "Rocket", "Apollo"] {
            assert!(
                !kind.program_at(&mut tree, id, text, 1, Some(0)),
                "{kind:?}"
            );
            assert_eq!(shown(&tree, id), end_of("東京"), "{kind:?}");
            assert_eq!(tree.held_text(id).unwrap().text(), text);
        }
        assert_eq!(tree.subtree_revision(id), revision);
        assert!(!tree.is_dirty());
        // Cancelled by the input method: the held text shows, unreported.
        kind.user(&mut tree, id, "Rocket");
        end(&mut tree, id);
        assert_eq!(shown(&tree, id), at("Apollo", 1, Some(0)), "{kind:?}");
        assert!(seen.borrow().is_empty());
        assert!(!tree.is_composing(id) && tree.held_text(id).is_none());
    }
}

#[test]
fn a_held_write_of_the_shown_or_start_text_counts() {
    for kind in KINDS {
        for text in ["東京", "Rocket"] {
            let (mut tree, id, seen) = composing(kind);
            kind.program(&mut tree, id, "Gemini");
            kind.program(&mut tree, id, text);
            kind.user(&mut tree, id, "Rocket");
            end(&mut tree, id);
            assert_eq!(shown(&tree, id), end_of(text), "{kind:?}");
            assert!(seen.borrow().is_empty());
        }
    }
}

#[test]
fn a_confirmed_composition_reports_the_typed_text_and_drops_the_held_one() {
    for kind in KINDS {
        for (typed, held) in [("東京", "Gemini"), ("", "東京"), ("שלום abc", "مرحبا 123")]
        {
            let (mut tree, id, seen) = composing(kind);
            kind.user(&mut tree, id, typed);
            kind.program(&mut tree, id, held);
            end(&mut tree, id);
            assert_eq!(*seen.borrow(), [typed], "{kind:?}");
            assert_eq!(shown(&tree, id), end_of(typed));
        }
    }
}

#[test]
fn a_withdrawn_write_leaves_no_trace_and_a_writer_can_put_one_back() {
    for kind in KINDS {
        for (last, reports) in [("Rocket", vec![]), ("", vec![String::new()])] {
            let (mut tree, id, seen) = composing(kind);
            kind.program(&mut tree, id, "");
            assert!(tree.withdraw_held_text(id).is_some());
            assert!(tree.held_text(id).is_none());
            kind.user(&mut tree, id, last);
            end(&mut tree, id);
            assert_eq!(shown(&tree, id), end_of(last), "{kind:?}");
            assert_eq!(*seen.borrow(), reports);
        }

        // A second writer takes back its own write only.
        let (mut tree, id, _seen) = composing(kind);
        kind.program(&mut tree, id, "first");
        let previous = tree.held_text(id);
        kind.program(&mut tree, id, "second");
        assert!(tree.restore_held_text(id, previous));
        tree.cancel_text_composition(id);
        assert_eq!(shown(&tree, id), end_of("first"));
    }
}

#[test]
fn a_program_that_writes_at_once_confirms_or_cancels_first() {
    for kind in KINDS {
        // Confirm: one report with the composing text, the held one is gone.
        let (mut tree, id, seen) = composing(kind);
        kind.program(&mut tree, id, "held");
        assert!(tree.confirm_text_composition(id));
        fire(&mut tree);
        assert_eq!(*seen.borrow(), ["東京"], "{kind:?}");
        assert!(kind.program(&mut tree, id, "now"));
        assert_eq!(shown(&tree, id), end_of("now"));

        // Cancel: text, caret and selection of the start, then the held text.
        let mut tree = AppTree::new();
        let (id, seen) = kind.add(&mut tree, "Rocket");
        kind.select(&mut tree, id, "Rocket", 4, Some(1));
        tree.begin_text_composition(id);
        kind.user(&mut tree, id, "東京");
        assert!(tree.cancel_text_composition(id));
        assert_eq!(shown(&tree, id), at("Rocket", 4, Some(1)), "{kind:?}");
        tree.begin_text_composition(id);
        kind.user(&mut tree, id, "東京");
        kind.program(&mut tree, id, "held");
        assert!(tree.cancel_text_composition(id));
        fire(&mut tree);
        assert_eq!(shown(&tree, id), end_of("held"), "{kind:?}");
        assert!(seen.borrow().is_empty());
        assert!(!tree.confirm_text_composition(id));
        assert!(!tree.cancel_text_composition(id));
    }
}

#[test]
fn a_remembered_preedit_is_committed_by_confirm_only() {
    for kind in KINDS {
        let compose = |preedit: &str| {
            let mut tree = AppTree::new();
            let (id, seen) = kind.add(&mut tree, "a שלום z");
            // The two middle characters of the Hebrew word are selected.
            kind.select(&mut tree, id, "a שלום z", 8, Some(4));
            tree.begin_text_composition(id);
            // What the host shows: the selection replaced, the caret after it.
            let shown_edit = format!("a ש{preedit}ם z");
            let caret = 4 + preedit.len();
            assert!(tree.set_text_composition_preedit(id, Some((&shown_edit, caret, None))));
            assert_eq!(shown(&tree, id), at("a שלום z", 8, Some(4)));
            (tree, id, seen)
        };
        let (mut tree, id, seen) = compose("東京");
        assert!(tree.confirm_text_composition(id));
        fire(&mut tree);
        assert_eq!(shown(&tree, id), at("a ש東京ם z", 10, None), "{kind:?}");
        assert_eq!(*seen.borrow(), ["a ש東京ם z"]);

        for confirm in [false, true] {
            let (mut tree, id, seen) = compose("東京");
            if confirm {
                // The user's edit committed it already.
                kind.user(&mut tree, id, "typed");
                tree.confirm_text_composition(id);
                fire(&mut tree);
                assert_eq!(*seen.borrow(), ["typed"], "{kind:?}");
            } else {
                end(&mut tree, id);
                assert!(seen.borrow().is_empty());
                assert_eq!(shown(&tree, id).0, "a שלום z");
            }
        }
        let (mut tree, id, seen) = compose("東京");
        tree.cancel_text_composition(id);
        fire(&mut tree);
        assert!(seen.borrow().is_empty() && shown(&tree, id).0 == "a שלום z");
        assert!(!tree.set_text_composition_preedit(id, None));
    }
}

#[test]
fn a_held_caret_is_moved_to_a_character_boundary() {
    for kind in KINDS {
        let (mut tree, id, _seen) = composing(kind);
        kind.program_at(&mut tree, id, "é日", 4, Some(1));
        tree.cancel_text_composition(id);
        assert_eq!(shown(&tree, id), at("é日", 2, Some(0)), "{kind:?}");
    }
}

#[test]
fn no_other_call_ends_a_composition() {
    for kind in KINDS {
        let (mut tree, id, seen) = composing(kind);
        let (other, _) = kind.add(&mut tree, "");
        tree.focus_text_field(id);
        tree.blur_text_field();
        tree.begin_text_composition(id);
        tree.end_text_composition(other);
        tree.set_class(id, "w-full").unwrap();
        kind.program(&mut tree, id, "x");
        kind.disable(&mut tree, id);
        tree.mark_dirty();
        tree.remove_node(other);
        fire(&mut tree);
        assert!(tree.is_composing(id), "{kind:?}");
        assert!(seen.borrow().is_empty());
    }
}

#[test]
fn a_field_disabled_or_read_only_meanwhile_still_takes_and_reports_the_text() {
    for kind in KINDS {
        let (mut tree, id, seen) = composing(kind);
        kind.disable(&mut tree, id);
        assert_eq!(shown(&tree, id), end_of("東京"), "{kind:?}");
        kind.user(&mut tree, id, "東京都");
        end(&mut tree, id);
        assert_eq!(*seen.borrow(), ["東京都"]);
    }

    for kind in KINDS {
        let (mut tree, id, seen) = composing(kind);
        tree.set_class(id, "readonly").unwrap();
        kind.user(&mut tree, id, "東京都");
        assert_eq!(shown(&tree, id), end_of("東京都"), "{kind:?}");
        end(&mut tree, id);
        assert_eq!(*seen.borrow(), ["東京都"]);

        // Read-only from the start: it takes no edit, composing or not.
        kind.user(&mut tree, id, "more");
        tree.begin_text_composition(id);
        assert!(!tree.is_composing(id), "{kind:?}");
        kind.user(&mut tree, id, "more");
        assert_eq!(shown(&tree, id), end_of("東京都"), "{kind:?}");
    }
}

#[test]
fn a_read_only_editor_takes_a_selection_and_a_programs_write_but_no_edit() {
    for kind in KINDS {
        let mut tree = AppTree::new();
        let (id, seen) = kind.add(&mut tree, "Rocket");
        tree.set_class(id, "readonly").unwrap();
        kind.user(&mut tree, id, "Rockets");
        assert_eq!(shown(&tree, id), end_of("Rocket"), "{kind:?}");
        kind.select(&mut tree, id, "Rocket", 1, Some(3));
        assert_eq!(shown(&tree, id), at("Rocket", 1, Some(3)), "{kind:?}");
        fire(&mut tree);
        assert!(seen.borrow().is_empty());
        // A field's program writes its whole state: the value alone is
        // refused, as before.
        let written = match kind {
            Kind::Line => tree.set_text_field_state(id, "Tokyo", 5, None, "Name", false),
            Kind::Area => kind.program(&mut tree, id, "Tokyo"),
        };
        assert!(written, "{kind:?}");
        assert_eq!(shown(&tree, id), end_of("Tokyo"), "{kind:?}");
    }
}

#[test]
fn a_field_that_takes_no_input_opens_no_composition() {
    for (kind, read_only) in [
        (Kind::Line, false),
        (Kind::Line, true),
        (Kind::Area, false),
        (Kind::Area, true),
    ] {
        let mut tree = AppTree::new();
        let (id, seen) = kind.add(&mut tree, "Rocket");
        if read_only {
            tree.set_class(id, "readonly").unwrap();
        } else {
            kind.disable(&mut tree, id);
        }
        tree.begin_text_composition(id);
        assert!(!tree.is_composing(id), "{kind:?}");
        assert!(!tree.set_text_composition_preedit(id, Some(("東京", 6, None))));
        assert!(!tree.confirm_text_composition(id));
        fire(&mut tree);
        assert_eq!(shown(&tree, id), end_of("Rocket"));
        assert!(seen.borrow().is_empty());
    }
}

#[test]
fn removing_a_composing_field_drops_its_report_and_held_text() {
    for kind in KINDS {
        let (mut tree, id, seen) = composing(kind);
        kind.program(&mut tree, id, "held");
        tree.remove_node(id);
        assert!(!tree.is_composing(id), "{kind:?}");
        assert!(tree.held_text(id).is_none());
        tree.end_text_composition(id);
        assert!(!tree.confirm_text_composition(id));
        assert!(!tree.cancel_text_composition(id));
        fire(&mut tree);
        assert!(seen.borrow().is_empty());
    }
}

#[test]
fn a_staged_edit_keeps_or_discards_held_writes_with_its_result() {
    for kind in KINDS {
        for succeeds in [true, false] {
            let (mut tree, id, _seen) = composing(kind);
            kind.program(&mut tree, id, "before");
            let (_, retired) = tree.edit_nodes(|draft| {
                kind.program(draft, id, "staged");
                succeeds.then_some(()).ok_or(())
            });
            drop(retired);
            let (_, retired) = tree.edit_nodes(|draft| {
                draft.cancel_text_composition(id);
                Err::<(), _>(())
            });
            drop(retired);
            assert!(tree.is_composing(id), "{kind:?}");
            tree.cancel_text_composition(id);
            let expected = if succeeds { "staged" } else { "before" };
            assert_eq!(shown(&tree, id), end_of(expected), "{kind:?}");
        }
    }
}

#[test]
fn each_field_and_each_window_has_its_own_composition() {
    for kind in KINDS {
        let (mut tree, first, first_seen) = composing(kind);
        let (second, second_seen) = kind.add(&mut tree, "two");
        tree.begin_text_composition(second);
        kind.program(&mut tree, first, "held one");
        kind.program(&mut tree, second, "held two");
        // A second window, whose ids repeat those of the first.
        let (mut window, id, window_seen) = composing(kind);
        assert_eq!(id, first);
        kind.program(&mut window, id, "held three");

        end(&mut tree, first);
        assert!(tree.is_composing(second) && window.is_composing(id));
        end(&mut tree, second);
        window.cancel_text_composition(id);
        fire(&mut window);
        assert_eq!(*first_seen.borrow(), ["東京"], "{kind:?}");
        assert!(second_seen.borrow().is_empty() && window_seen.borrow().is_empty());
        assert_eq!(shown(&tree, second), end_of("held two"));
        assert_eq!(shown(&window, id), end_of("held three"));
    }
}

#[test]
fn a_handler_writes_the_field_at_once_during_its_report() {
    for kind in KINDS {
        let tree = Rc::new(RefCell::new(AppTree::new()));
        let id = kind.add(&mut tree.borrow_mut(), "Rocket").0;
        let shared = tree.clone();
        let action = tree.borrow_mut().actions_mut().register_local(move |_| {
            let mut tree = shared.borrow_mut();
            assert!(!tree.is_composing(id));
            assert!(kind.program(&mut tree, id, "normalised"));
        });
        tree.borrow_mut().set_text_change_action(id, action);
        {
            let mut tree = tree.borrow_mut();
            tree.begin_text_composition(id);
            kind.user(&mut tree, id, "東京");
            kind.program(&mut tree, id, "held");
            tree.end_text_composition(id);
        }
        let (action, _) = tree.borrow_mut().take_action_report().unwrap();
        let handler = tree.borrow().actions().get(action).cloned().unwrap();
        handler.borrow_mut()(&mut Default::default());
        assert_eq!(shown(&tree.borrow(), id), end_of("normalised"), "{kind:?}");
    }
}

#[test]
fn automation_is_a_program_write_while_composing() {
    let (mut tree, id, seen) = composing(Kind::Line);
    interact::set_value(&mut tree, Selector::Id(id), "robot").unwrap();
    assert_eq!(shown(&tree, id), end_of("東京"));
    assert!(seen.borrow().is_empty());
    tree.cancel_text_composition(id);
    assert_eq!(shown(&tree, id), end_of("robot"));
}

#[test]
fn state_writes_apply_the_presentation_and_hold_the_text() {
    let (mut tree, id, _seen) = composing(Kind::Line);
    assert!(tree.set_text_field_state(id, "held", 4, None, "Other", false));
    tree.set_text_field_invalid(id, true);
    let NodeKind::TextField(field) = &tree.get(id).unwrap().kind else {
        unreachable!()
    };
    assert_eq!((field.placeholder.as_str(), field.invalid), ("Other", true));
    assert_eq!(field.value, "東京");
    assert_eq!(tree.held_text(id).unwrap().text(), "held");
}

#[test]
fn a_composing_textarea_applies_every_other_prop_at_once() {
    let (mut tree, id, _seen) = composing(Kind::Area);
    let mut props = area_props(&tree, id, "held", 4, None);
    props["rows"] = json!(9);
    assert!(tree.set_custom_props(id, &props));
    assert!(!tree.set_custom_props(id, &json!(null)));
    let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
        unreachable!()
    };
    assert_eq!(
        (props["rows"].as_u64(), props["value"].as_str()),
        (Some(9), Some("東京"))
    );
    assert_eq!(tree.held_text(id).unwrap().text(), "held");
}

#[test]
fn debug_output_shows_no_text_of_a_composition() {
    for kind in KINDS {
        let mut tree = AppTree::new();
        let (id, _seen) = kind.add(&mut tree, "secret-start");
        tree.begin_text_composition(id);
        kind.user(&mut tree, id, "secret-composing");
        tree.set_text_composition_preedit(id, Some(("secret-preedit", 6, None)));
        kind.program(&mut tree, id, "secret-held");
        let held = tree.held_text(id);
        let debug = format!("{tree:#?} {held:?}");
        assert!(!debug.contains("secret"), "{kind:?}: {debug}");
    }
}

#[test]
fn a_dropped_held_text_shows_only_on_request_and_only_once() {
    let (mut tree, id, seen) = composing(Kind::Line);
    Kind::Line.program(&mut tree, id, "held");
    tree.end_text_composition(id);
    // The ordinary rule: the user's text wins, with one report.
    fire(&mut tree);
    assert_eq!(*seen.borrow(), ["東京"]);
    assert_eq!(shown(&tree, id), end_of("東京"));
    let printed = format!("{tree:?}");
    assert!(!printed.contains("held\"") && !printed.contains("東京"));

    // A draft that fails leaves it.
    let (_, retired) = tree.edit_nodes(|draft| {
        assert!(draft.show_dropped_held_text(id, |_, _| true));
        Err::<(), _>(())
    });
    drop(retired);
    assert_eq!(shown(&tree, id), end_of("東京"));
    let asked = |start: &str, ended: &str| (start, ended) == ("Rocket", "東京");
    assert!(tree.show_dropped_held_text(id, asked));
    assert_eq!(shown(&tree, id), end_of("held"));
    assert_eq!(tree.take_shown_held_text(id).as_deref(), Some("held"));
    assert!(!tree.show_dropped_held_text(id, |_, _| true));
    fire(&mut tree);
    assert_eq!(*seen.borrow(), ["東京"]);
}
