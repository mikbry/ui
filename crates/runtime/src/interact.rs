//! Declarative interaction driver (#577).
//!
//! Motivation: driving a real interaction (a keypress, a click) to verify a
//! component's resulting state requires either OS-level input simulation
//! (blocked by sandboxed Accessibility permissions in CI, per #567/#552's
//! own investigation) or a real display. [`ActionRegistry`][crate::actions::ActionRegistry]
//! already supports firing a registered action by [`ActionId`],
//! and every FFI binding already exposes `fire_action`/`register_callback` —
//! what's missing is a way to find "the button labeled X" or "the field
//! with this placeholder" from outside the code that built the tree.
//!
//! This module adds that lookup ([`Selector`]/[`resolve`]) plus the three
//! operations a test or CI harness needs on top of it: [`press`] a button,
//! [`set_value`] on a text field, [`set_focus`] on a text field. Each reuses
//! an existing [`AppTree`] mutator ([`ActionRegistry::fire`][crate::actions::ActionRegistry::fire],
//! [`AppTree::edit_text_field`], [`AppTree::focus_text_field`]) rather
//! than mutating node state directly, so caret/anchor clamping and the
//! single-focused-field invariant stay owned in one place.
//!
//! FFI exposure (#592): `mikui-c` exports `mikui_app_resolve`/`_press`/
//! `_set_value`/`_set_focus` over a `repr(C)` `MikuiSelector`, and
//! `mikui-py` exposes the same four operations as `App` methods taking a
//! `Selector` pyclass with one factory per variant. Neither binding can
//! fire a *locally* registered action (see [`PressOutcome`]'s own doc on
//! why `press` hands the fired [`ActionId`] back) — every button an FFI
//! binding builds registers through [`ActionRegistry::register_remote`][crate::actions::ActionRegistry::register_remote]
//! instead, and each binding's own `mikui_app_press`/`App::press` finishes
//! that dispatch through its own foreign-callback table, the same way its
//! existing `fire_action` entry point already does.

use std::fmt;

use crate::actions::{ActionId, RuntimeCtx};
use crate::tree::{AppTree, Node, NodeId, NodeKind};

/// How to find a node from outside the code that built the tree.
///
/// `Label`/`Placeholder`/`Class` do a linear scan over every node
/// ([`AppTree::nodes`]) and match exactly — no fuzzy/partial matching, so a
/// selector either names one real node unambiguously or [`resolve`] reports
/// why it didn't ([`ResolveError::NotFound`]/[`ResolveError::Ambiguous`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Selector<'a> {
    /// A `Button`'s visible label, or a `Text` node's content, matched
    /// exactly.
    Label(&'a str),
    /// A `TextField`'s placeholder, matched exactly.
    Placeholder(&'a str),
    /// One whitespace-separated token in the node's raw class string
    /// (`node.class.raw()`), matched exactly — not a substring match, so
    /// `Class("p-6")` never also matches a class string containing
    /// `"p-64"`.
    Class(&'a str),
    /// The `NodeId` handle itself, for a caller that already has one and
    /// wants to go through the same `resolve`/error-handling path as every
    /// other selector (e.g. to get a uniform "stale id" error).
    Id(NodeId),
}

/// Why [`resolve`] could not return exactly one node.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResolveError {
    /// No live node matched the selector.
    NotFound,
    /// More than one node matched — the selector must name something
    /// unique (a label/placeholder/class token shared by two nodes is not
    /// a usable selector). Carries every match so a caller can report
    /// which nodes collided.
    Ambiguous(Vec<NodeId>),
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "no live node matched the selector"),
            Self::Ambiguous(ids) => {
                write!(
                    f,
                    "selector matched {} nodes, expected exactly one: ",
                    ids.len()
                )?;
                for (i, id) in ids.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{id:?}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ResolveError {}

/// Resolve `selector` to exactly one live [`NodeId`].
///
/// [`Selector::Id`] is a pure liveness check against [`AppTree::get`] — it
/// never scans. Every other variant scans [`AppTree::nodes`] in arena order
/// (not declaration order; callers that need a *first match* semantic
/// should prefer a selector that is actually unique instead).
pub fn resolve(tree: &AppTree, selector: Selector<'_>) -> Result<NodeId, ResolveError> {
    if let Selector::Id(id) = selector {
        return if tree.get(id).is_some() {
            Ok(id)
        } else {
            Err(ResolveError::NotFound)
        };
    }
    let matches: Vec<NodeId> = tree
        .nodes()
        .filter(|node| node_matches(node, selector))
        .map(|node| node.id)
        .collect();
    match matches.len() {
        0 => Err(ResolveError::NotFound),
        1 => Ok(matches[0]),
        _ => Err(ResolveError::Ambiguous(matches)),
    }
}

fn node_matches(node: &Node, selector: Selector<'_>) -> bool {
    match selector {
        Selector::Label(text) => match &node.kind {
            NodeKind::Button(button) => button.label == text,
            NodeKind::Text(t) => t.content == text,
            _ => false,
        },
        Selector::Placeholder(text) => {
            matches!(&node.kind, NodeKind::TextField(field) if field.placeholder == text)
        }
        Selector::Class(token) => node.class.raw().split_whitespace().any(|t| t == token),
        Selector::Id(_) => false, // handled by `resolve` before the scan.
    }
}

/// Why an interaction operation ([`press`]/[`set_value`]/[`set_focus`])
/// could not complete, beyond the selector itself not resolving.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InteractError {
    /// The selector didn't resolve to exactly one node.
    Resolve(ResolveError),
    /// The resolved node exists but isn't the kind this operation needs
    /// (e.g. [`set_value`] against a selector that resolved to a `Button`).
    WrongKind { expected: &'static str },
    /// The resolved node is disabled — same precondition a real pointer/
    /// keyboard event would be blocked by.
    Disabled,
    /// [`press`] resolved a real, enabled `Button`, but it has no
    /// `on_press` registered — there is nothing to fire.
    NoAction,
}

impl fmt::Display for InteractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resolve(e) => write!(f, "{e}"),
            Self::WrongKind { expected } => write!(f, "resolved node is not a {expected}"),
            Self::Disabled => write!(f, "resolved node is disabled"),
            Self::NoAction => write!(f, "resolved button has no on_press action registered"),
        }
    }
}

impl std::error::Error for InteractError {}

impl From<ResolveError> for InteractError {
    fn from(e: ResolveError) -> Self {
        Self::Resolve(e)
    }
}

/// The outcome of a successful [`press`]: the [`ActionId`] that was
/// resolved and fired, plus the [`RuntimeCtx`] a *locally* registered
/// action (one from [`ActionRegistry::register_local`][crate::actions::ActionRegistry::register_local])
/// populated.
///
/// `action` exists for a caller whose `on_press` lives in its own,
/// out-of-crate callback table — every C/Python FFI binding, which only
/// ever registers through [`ActionRegistry::register_remote`][crate::actions::ActionRegistry::register_remote]
/// (it cannot hold a `Box<dyn Fn>` across the ABI boundary). [`ActionRegistry::fire`][crate::actions::ActionRegistry::fire]
/// — the call `press` makes below — silently no-ops for a remote slot (by
/// design: the registry is callback-source-agnostic), so `ctx` alone would
/// make `press` look like it fired when, for an FFI binding's button, it
/// did nothing. Returning `action` lets such a binding finish the dispatch
/// itself afterward, the same way its own explicit `fire_action` entry
/// point already does.
#[derive(Debug)]
pub struct PressOutcome {
    pub action: ActionId,
    pub ctx: RuntimeCtx,
}

/// Resolve `selector` to an enabled `Button` with a registered `on_press`,
/// and fire it — the same [`ActionRegistry::fire`][crate::actions::ActionRegistry::fire]
/// call site a real pointer-click hit-test already uses (see
/// `mikui-graphics`/`mikui-console`'s own click-handling, which calls
/// `tree.actions().fire(action_id)` the identical way), so this drives the
/// exact same closure a real click would, through a text-only selector
/// instead of OS-level input simulation.
///
/// See [`PressOutcome`] for why the fired `ActionId` comes back alongside
/// the `RuntimeCtx` — a remote (FFI-registered) action needs it to finish
/// dispatch through the binding's own callback table.
pub fn press(tree: &AppTree, selector: Selector<'_>) -> Result<PressOutcome, InteractError> {
    let id = resolve(tree, selector)?;
    let node = tree.get(id).expect("resolve returned a live id");
    let NodeKind::Button(button) = &node.kind else {
        return Err(InteractError::WrongKind { expected: "button" });
    };
    if button.disabled {
        return Err(InteractError::Disabled);
    }
    let action = button.on_press.ok_or(InteractError::NoAction)?;
    let ctx = tree.actions().fire(action);
    Ok(PressOutcome { action, ctx })
}

/// Resolve `selector` to an enabled `TextField` and replace its value as a
/// user would: through [`AppTree::edit_text_field`], so caret clamping stays
/// owned there, and then firing the queued reports. Places the caret at the new value's end with no selection, same
/// as [`crate::tree::TextFieldProps::new`]'s own default.
///
/// A composing field holds the value as a program's write
/// ([`AppTree::begin_text_composition`]), with no report.
pub fn set_value(
    tree: &mut AppTree,
    selector: Selector<'_>,
    value: &str,
) -> Result<(), InteractError> {
    let id = resolve(tree, selector)?;
    let node = tree.get(id).expect("resolve returned a live id");
    let NodeKind::TextField(field) = &node.kind else {
        return Err(InteractError::WrongKind {
            expected: "text_field",
        });
    };
    if field.disabled {
        return Err(InteractError::Disabled);
    }
    // Automation must not overwrite what an input method is composing.
    if tree.is_composing(id) {
        tree.set_text_field_value(id, value, value.len(), None);
    } else {
        tree.edit_text_field(id, value, value.len(), None);
    }
    while let Some((action, value)) = tree.take_action_report() {
        if tree.actions().fire_with(action, value).is_dirty() {
            tree.mark_dirty();
        }
    }
    Ok(())
}

/// Resolve `selector` to an enabled `TextField` and focus it, through
/// [`AppTree::focus_text_field`] so the single-focused-field invariant
/// stays owned there.
pub fn set_focus(tree: &mut AppTree, selector: Selector<'_>) -> Result<(), InteractError> {
    let id = resolve(tree, selector)?;
    let node = tree.get(id).expect("resolve returned a live id");
    let NodeKind::TextField(field) = &node.kind else {
        return Err(InteractError::WrongKind {
            expected: "text_field",
        });
    };
    if field.disabled {
        return Err(InteractError::Disabled);
    }
    tree.focus_text_field(id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::{ButtonVariant, TextVariant};

    fn build_tree() -> (AppTree, NodeId, NodeId, NodeId) {
        let mut tree = AppTree::new();
        let root = tree.root();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let button = tree
            .push_button(root, "Save", ButtonVariant::Primary, "", Some(action))
            .unwrap();
        let disabled_button = tree
            .push_button_with_disabled(root, "Cancel", ButtonVariant::Secondary, "", None, true)
            .unwrap();
        let field = tree
            .push_text_field(root, "", "Email", "", false, false, None)
            .unwrap();
        tree.push_text(root, "hello", TextVariant::Body, "")
            .unwrap();
        (tree, button, disabled_button, field)
    }

    #[test]
    fn resolve_by_label_finds_the_button() {
        let (tree, button, ..) = build_tree();
        assert_eq!(resolve(&tree, Selector::Label("Save")), Ok(button));
    }

    #[test]
    fn resolve_by_placeholder_finds_the_text_field() {
        let (tree, _, _, field) = build_tree();
        assert_eq!(resolve(&tree, Selector::Placeholder("Email")), Ok(field));
    }

    #[test]
    fn resolve_by_id_is_a_liveness_check() {
        let (tree, button, ..) = build_tree();
        assert_eq!(resolve(&tree, Selector::Id(button)), Ok(button));
    }

    #[test]
    fn resolve_not_found_when_nothing_matches() {
        let (tree, ..) = build_tree();
        assert_eq!(
            resolve(&tree, Selector::Label("Nope")),
            Err(ResolveError::NotFound)
        );
    }

    #[test]
    fn resolve_ambiguous_when_two_nodes_share_a_class_token() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let a = tree.push_view(root, "flex").unwrap();
        let b = tree.push_view(root, "flex").unwrap();
        let err = resolve(&tree, Selector::Class("flex")).unwrap_err();
        match err {
            ResolveError::Ambiguous(ids) => {
                assert_eq!(ids.len(), 2);
                assert!(ids.contains(&a) && ids.contains(&b));
            }
            other => panic!("expected Ambiguous, got {other:?}"),
        }
    }

    #[test]
    fn press_fires_the_registered_action() {
        let (tree, button, ..) = build_tree();
        let outcome = press(&tree, Selector::Id(button)).unwrap();
        assert!(outcome.ctx.is_dirty());
    }

    #[test]
    fn press_outcome_carries_the_fired_action_id() {
        let (tree, button, ..) = build_tree();
        let NodeKind::Button(props) = &tree.get(button).unwrap().kind else {
            panic!("expected a button");
        };
        let expected = props.on_press.unwrap();
        let outcome = press(&tree, Selector::Id(button)).unwrap();
        assert_eq!(outcome.action, expected);
    }

    #[test]
    fn press_rejects_a_disabled_button() {
        let (tree, _, disabled_button, _) = build_tree();
        assert_eq!(
            press(&tree, Selector::Id(disabled_button)).unwrap_err(),
            InteractError::Disabled
        );
    }

    #[test]
    fn press_rejects_a_button_with_no_action() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let button = tree
            .push_button(root, "Save", ButtonVariant::Primary, "", None)
            .unwrap();
        assert_eq!(
            press(&tree, Selector::Id(button)).unwrap_err(),
            InteractError::NoAction
        );
    }

    #[test]
    fn press_rejects_a_non_button_selector() {
        let (tree, _, _, field) = build_tree();
        assert_eq!(
            press(&tree, Selector::Id(field)).unwrap_err(),
            InteractError::WrongKind { expected: "button" }
        );
    }

    #[test]
    fn set_value_replaces_the_field_value_and_moves_the_caret_to_the_end() {
        let (mut tree, .., field) = build_tree();
        set_value(&mut tree, Selector::Id(field), "hello").unwrap();
        let NodeKind::TextField(props) = &tree.get(field).unwrap().kind else {
            panic!("expected a text field");
        };
        assert_eq!(props.value, "hello");
        assert_eq!(props.caret, 5);
        assert_eq!(props.anchor, None);
    }

    #[test]
    fn set_value_rejects_a_non_text_field_selector() {
        let (mut tree, button, ..) = build_tree();
        assert_eq!(
            set_value(&mut tree, Selector::Id(button), "x"),
            Err(InteractError::WrongKind {
                expected: "text_field"
            })
        );
    }

    #[test]
    fn set_focus_focuses_the_field() {
        let (mut tree, .., field) = build_tree();
        assert_eq!(tree.focused_text_field(), None);
        set_focus(&mut tree, Selector::Id(field)).unwrap();
        assert_eq!(tree.focused_text_field(), Some(field));
    }

    #[test]
    fn resolve_error_propagates_through_interact_error() {
        let (tree, ..) = build_tree();
        let err = press(&tree, Selector::Label("Nope")).unwrap_err();
        assert_eq!(err, InteractError::Resolve(ResolveError::NotFound));
    }
}
