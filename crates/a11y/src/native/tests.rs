use super::*;
use crate::compute_accessibility_tree;
use mikui_layout::{compute_layout, LeafMeasure, Measured, Size};
use mikui_runtime::{AppTree, ButtonVariant, NodeKind, ResolvedStyle, TextVariant};
use serde_json::json;

struct Measure;

impl LeafMeasure for Measure {
    fn measure_text(&self, _: &str, _: TextVariant, _: &ResolvedStyle, _: Option<f32>) -> Measured {
        Measured::new(40.0, 20.0)
    }

    fn measure_button(
        &self,
        _: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(80.0, 36.0)
    }

    fn measure_text_field(&self, _: &str, _: &str, _: &ResolvedStyle, _: Option<f32>) -> Measured {
        Measured::new(100.0, 28.0)
    }

    fn is_overlay(&self, name: &str, _: &serde_json::Value) -> bool {
        name == "overlay"
    }

    fn custom_container_insets(&self, node: &mikui_runtime::Node) -> Option<mikui_layout::Insets> {
        matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "named")
            .then_some(mikui_layout::Insets::default())
    }
}

fn access(tree: &AppTree, width: f32) -> AccessTree {
    compute_accessibility_tree(
        tree,
        &compute_layout(tree, Size::new(width, 300.0), &Measure),
    )
}

fn routes(_: &AccessNode) -> HostActions {
    HostActions {
        focus: true,
        press: true,
    }
}

fn native_id(snapshot: &NativeSnapshot, source: NodeId) -> NativeNodeId {
    snapshot
        .iter()
        .find(|node| node.source == Some(source))
        .unwrap()
        .id
}

fn assert_graph(snapshot: &NativeSnapshot, expected: &[Option<NodeId>]) {
    assert_eq!(
        snapshot.iter().map(|n| n.source).collect::<Vec<_>>(),
        expected
    );
    let root = snapshot.get(NativeNodeId::WINDOW).unwrap();
    assert_eq!(root.role, AccessRole::Window);
    assert_eq!(root.source, None);
    assert_eq!(root.parent, None);
    assert_eq!(root.bounds, None);
    for node in snapshot.iter().skip(1) {
        assert_ne!(node.id, NativeNodeId::WINDOW);
        let parent = snapshot.get(node.parent.unwrap()).unwrap();
        assert!(parent.children.contains(&node.id));
        for &child in &node.children {
            assert_eq!(snapshot.get(child).unwrap().parent, Some(node.id));
        }
    }
    assert!(snapshot.get(snapshot.focus).is_some());
}

#[test]
fn checkbox_value_changes_keep_identity_and_disabled_state_blocks_routes() {
    use mikui_runtime::AccessChecked;

    let mut tree = AppTree::new();
    let id = tree
        .push_custom(tree.root(), "checkbox", json!({}), "")
        .unwrap();
    let mut projection = NativeProjection::default();
    let first = projection
        .update(&access(&tree, 400.0), "", Some(id), routes)
        .unwrap();
    let target = native_id(first, id);
    assert_eq!(first.focus, target);
    for (props, state) in [
        (json!({}), AccessChecked::Unchecked),
        (json!({"checked": true}), AccessChecked::Checked),
        (json!({"indeterminate": true}), AccessChecked::Mixed),
    ] {
        tree.set_custom_props(id, &props);
        let snapshot = projection
            .update(&access(&tree, 400.0), "", Some(id), routes)
            .unwrap();
        let native = snapshot.get(target).unwrap();
        assert_eq!(native.role, AccessRole::Checkbox(state));
        assert_eq!(native.actions, [NativeAction::Focus, NativeAction::Press]);
    }

    tree.set_custom_props(id, &json!({"disabled": true, "indeterminate": true}));
    let live = access(&tree, 400.0);
    for action in [NativeAction::Focus, NativeAction::Press] {
        assert_eq!(
            projection.resolve_request(target, action, &live, routes),
            None
        );
    }
    let disabled = projection.update(&live, "", Some(id), routes).unwrap();
    assert_eq!(disabled.focus, NativeNodeId::WINDOW);
    let native = disabled.get(target).unwrap();
    assert_eq!(native.role, AccessRole::Checkbox(AccessChecked::Mixed));
    assert!(native.disabled && !native.focusable && native.actions.is_empty());
}

#[test]
fn full_snapshots_preserve_source_metadata_bounds_and_explicit_focus() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let group = tree
        .push_custom(
            root,
            "named",
            json!({"a11y": {
                "name": "Native container", "description": "Details"
            }}),
            "p-4",
        )
        .unwrap();
    let text = tree
        .push_text(group, "Read me", TextVariant::Body, "")
        .unwrap();
    let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
    let first = tree
        .push_button(group, "First", ButtonVariant::Primary, "", Some(action))
        .unwrap();
    let last = tree
        .push_button(root, "Last", ButtonVariant::Primary, "", Some(action))
        .unwrap();
    let mut projection = NativeProjection::default();
    let mut layout = compute_layout(&tree, Size::new(400.0, 300.0), &Measure);
    let original_bounds = layout.get(last).unwrap();
    layout.translate(last, mikui_layout::Point::new(-7.5, -81.0));
    let source = compute_accessibility_tree(&tree, &layout);
    assert_ne!(source.get(last).unwrap().bounds, original_bounds);
    assert_eq!(source.get(first).unwrap().focus_order, Some(0));
    let before = projection
        .update(&source, "Window", Some(last), routes)
        .unwrap()
        .clone();
    assert_graph(
        &before,
        &[None, Some(group), Some(text), Some(first), Some(last)],
    );
    let group_id = native_id(&before, group);
    let last_id = native_id(&before, last);
    assert_eq!(before.focus, last_id);
    assert_eq!(
        before.get(NativeNodeId::WINDOW).unwrap().children,
        [group_id, last_id]
    );
    for node in source.iter() {
        let native = before.get(native_id(&before, node.id)).unwrap();
        assert_eq!(native.role, node.role);
        assert_eq!(native.name, node.name);
        assert_eq!(native.description, node.description);
        assert_eq!(native.bounds, Some(node.bounds));
    }
    assert_eq!(
        before.get(group_id).unwrap().name.as_deref(),
        Some("Native container")
    );
    assert!(tree.set_button_label(last, "Updated"));
    let after = projection
        .update(&access(&tree, 600.0), "Renamed", None, routes)
        .unwrap();
    assert_eq!(native_id(after, last), last_id);
    assert_eq!(after.get(last_id).unwrap().name.as_deref(), Some("Updated"));
    assert_eq!(
        after.get(NativeNodeId::WINDOW).unwrap().name.as_deref(),
        Some("Renamed")
    );
    assert_eq!(after.focus, NativeNodeId::WINDOW);
    assert_eq!(before.get(last_id).unwrap().name.as_deref(), Some("Last"));
}

#[test]
fn removal_and_generation_reuse_retire_ids_and_replace_children() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let group = tree.push_view(root, "").unwrap();
    let old = tree.push_view(group, "").unwrap();
    let tail = tree.push_view(group, "").unwrap();
    let mut projection = NativeProjection::default();
    let before = projection
        .update(&access(&tree, 400.0), "", None, routes)
        .unwrap()
        .clone();
    let old_id = native_id(&before, old);
    tree.remove_node(old).unwrap();
    let replacement = tree.push_view(group, "").unwrap();
    assert_eq!(old.index(), replacement.index());
    assert_ne!(old.generation(), replacement.generation());
    let after = projection
        .update(&access(&tree, 400.0), "", Some(old), routes)
        .unwrap();
    assert_graph(after, &[None, Some(group), Some(tail), Some(replacement)]);
    assert!(after.get(old_id).is_none());
    assert_ne!(native_id(after, replacement), old_id);
    assert_eq!(native_id(after, tail), native_id(&before, tail));
    assert_eq!(
        after.get(native_id(after, group)).unwrap().children,
        [native_id(after, tail), native_id(after, replacement)]
    );
    assert_eq!(after.focus, NativeNodeId::WINDOW);
    assert!(before.get(old_id).is_some());
    tree.remove_node(group).unwrap();
    let empty = projection
        .update(&access(&tree, 400.0), "Empty", None, routes)
        .unwrap();
    assert_graph(empty, &[None]);
    assert!(empty.get(NativeNodeId::WINDOW).unwrap().children.is_empty());
    assert!(projection.ids.is_empty());
    let fresh = tree.push_view(root, "").unwrap();
    let reopened = projection
        .update(&access(&tree, 400.0), "", None, routes)
        .unwrap();
    assert_graph(reopened, &[None, Some(fresh)]);
    assert_ne!(native_id(reopened, fresh), old_id);
}

#[test]
fn layout_omission_retires_subtrees_and_never_resurrects_native_request_ids() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let group = tree.push_view(root, "hidden sm:block").unwrap();
    let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
    let child = tree
        .push_button(group, "Inside", ButtonVariant::Primary, "", Some(action))
        .unwrap();
    let overlay = tree.push_custom(root, "overlay", json!({}), "").unwrap();
    tree.push_view(overlay, "").unwrap();
    let mut projection = NativeProjection::default();
    let shown = projection
        .update(&access(&tree, 800.0), "", Some(child), routes)
        .unwrap();
    assert_graph(shown, &[None, Some(group), Some(child)]);
    let retired = native_id(shown, child);
    let hidden_source = access(&tree, 400.0);
    // Reject a live omission even before the next projection is published.
    assert_eq!(
        projection.resolve_request(retired, NativeAction::Press, &hidden_source, routes),
        None
    );
    let hidden = projection
        .update(&hidden_source, "", Some(child), routes)
        .unwrap();
    assert_graph(hidden, &[None]);
    assert_eq!(hidden.focus, NativeNodeId::WINDOW);
    let restored_source = access(&tree, 800.0);
    let restored = projection
        .update(&restored_source, "", Some(child), routes)
        .unwrap();
    assert_graph(restored, &[None, Some(group), Some(child)]);
    let restored_id = native_id(restored, child);
    assert_ne!(retired, restored_id);
    assert_eq!(
        projection.resolve_request(retired, NativeAction::Press, &restored_source, routes),
        None
    );
    assert_eq!(
        projection.resolve_request(restored_id, NativeAction::Press, &restored_source, routes),
        Some(child)
    );
}

#[test]
fn requests_require_advertised_actions_fresh_semantics_and_live_host_routes() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let custom = tree
        .push_custom(
            root,
            "hint_only",
            json!({"a11y": {
                "role": "button", "focusable": true, "actions": ["press"]
            }}),
            "",
        )
        .unwrap();
    let disabled = tree
        .push_custom(
            root,
            "disabled",
            json!({"a11y": {
                "disabled": true, "focusable": true, "actions": ["press"]
            }}),
            "",
        )
        .unwrap();
    let press_only = tree
        .push_custom(
            root,
            "press_only",
            json!({"a11y": {
                "actions": ["press"]
            }}),
            "",
        )
        .unwrap();
    let mut projection = NativeProjection::default();
    let source = access(&tree, 400.0);
    let snapshot = projection
        .update(&source, "", Some(custom), |_| HostActions::default())
        .unwrap();
    let id = native_id(snapshot, custom);
    assert_eq!(snapshot.focus, id); // Observed focus does not require a Focus request route.
    assert!(snapshot.get(id).unwrap().actions.is_empty());
    assert_eq!(
        projection.resolve_request(id, NativeAction::Press, &source, routes),
        None
    );
    let snapshot = projection
        .update(&source, "", Some(disabled), routes)
        .unwrap();
    assert_eq!(snapshot.focus, NativeNodeId::WINDOW);
    assert!(
        !snapshot
            .get(native_id(snapshot, disabled))
            .unwrap()
            .focusable
    );
    assert!(snapshot
        .get(native_id(snapshot, disabled))
        .unwrap()
        .actions
        .is_empty());
    assert_eq!(
        snapshot.get(id).unwrap().actions,
        [NativeAction::Focus, NativeAction::Press]
    );
    let press_id = native_id(snapshot, press_only);
    assert_eq!(
        snapshot.get(press_id).unwrap().actions,
        [NativeAction::Press]
    );
    assert_eq!(
        projection.resolve_request(id, NativeAction::Focus, &source, routes),
        Some(custom)
    );
    assert_eq!(
        projection.resolve_request(id, NativeAction::Press, &source, |_| HostActions::default()),
        None
    );
    assert_eq!(
        projection.resolve_request(press_id, NativeAction::Focus, &source, routes),
        None
    );
    assert_eq!(
        projection.resolve_request(NativeNodeId::WINDOW, NativeAction::Press, &source, routes),
        None
    );
    assert_eq!(
        projection.resolve_request(
            NativeNodeId::from_raw(u64::MAX),
            NativeAction::Press,
            &source,
            routes
        ),
        None
    );
    let NodeKind::Custom { props, .. } = &mut tree.get_mut(custom).unwrap().kind else {
        unreachable!()
    };
    props["a11y"]["disabled"] = json!(true);
    let disabled_live = access(&tree, 400.0);
    assert_eq!(
        projection.resolve_request(id, NativeAction::Focus, &disabled_live, routes),
        None
    );
    assert_eq!(
        projection.resolve_request(id, NativeAction::Press, &disabled_live, routes),
        None
    );
    let NodeKind::Custom { props, .. } = &mut tree.get_mut(custom).unwrap().kind else {
        unreachable!()
    };
    props["a11y"]["disabled"] = json!(false);
    props["a11y"]["focusable"] = json!(false);
    props["a11y"]["actions"] = json!([]);
    let no_actions_live = access(&tree, 400.0);
    assert_eq!(
        projection.resolve_request(id, NativeAction::Focus, &no_actions_live, routes),
        None
    );
    assert_eq!(
        projection.resolve_request(id, NativeAction::Press, &no_actions_live, routes),
        None
    );
    tree.remove_node(custom).unwrap();
    assert_eq!(
        projection.resolve_request(id, NativeAction::Press, &access(&tree, 400.0), routes),
        None
    );
}

#[test]
fn non_focusable_and_foreign_focus_fall_back_without_choosing_first_tab_stop() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let view = tree.push_view(root, "").unwrap();
    let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
    tree.push_button(root, "First", ButtonVariant::Primary, "", Some(action))
        .unwrap();
    let source = access(&tree, 400.0);
    let mut projection = NativeProjection::default();
    for focus in [
        None,
        Some(root),
        Some(view),
        Some(NodeId::from_raw(u32::MAX, 1)),
    ] {
        let snapshot = projection.update(&source, "", focus, routes).unwrap();
        assert_eq!(snapshot.focus, NativeNodeId::WINDOW);
    }
}

#[test]
fn exhausted_ids_fail_without_replacing_the_last_advertised_snapshot() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let original = tree.push_view(root, "").unwrap();
    let mut projection = NativeProjection::default();
    let before = projection
        .update(&access(&tree, 400.0), "Before", None, routes)
        .unwrap()
        .clone();
    projection.next_id = u64::MAX;
    tree.push_view(root, "").unwrap();
    assert_eq!(
        projection
            .update(&access(&tree, 400.0), "After", None, routes)
            .unwrap_err(),
        IdExhausted
    );
    let retained = projection.snapshot.as_ref().unwrap();
    assert_graph(retained, &[None, Some(original)]);
    assert_eq!(
        retained.get(NativeNodeId::WINDOW),
        before.get(NativeNodeId::WINDOW)
    );
    assert_eq!(projection.ids.len(), 1);
}

#[test]
fn replacing_tree_retires_ids_even_when_runtime_ids_match() {
    let mut tree = AppTree::new();
    let button = tree
        .push_button(tree.root(), "Before", ButtonVariant::Primary, "", None)
        .unwrap();
    let mut replacement = AppTree::new();
    let replacement_button = replacement
        .push_button(
            replacement.root(),
            "After",
            ButtonVariant::Primary,
            "",
            None,
        )
        .unwrap();
    assert_eq!(button, replacement_button);

    let mut projection = NativeProjection::default();
    let original = access(&tree, 400.0);
    let old = native_id(
        projection
            .update(&original, "", Some(button), routes)
            .unwrap(),
        button,
    );
    projection.retire();
    let live = access(&replacement, 400.0);
    let current = projection
        .update(&live, "", Some(replacement_button), routes)
        .unwrap();
    assert!(native_id(current, replacement_button).value() > old.value());
    assert_eq!(
        projection.resolve_request(old, NativeAction::Focus, &live, routes),
        None
    );
}

#[test]
fn progress_keeps_exact_values_without_admitting_actions_or_reviving_retired_ids() {
    let mut tree = AppTree::new();
    let props = json!({"value": 1.125, "max": 7.5, "a11y": {
        "name": "Upload", "description": "out of date", "focusable": true, "actions": ["press"]
    }});
    let source = tree
        .push_custom(tree.root(), "progress", props, "w-40 h-2")
        .unwrap();
    let unknown = tree
        .push_custom(
            tree.root(),
            "progress",
            json!({
                "max": -1, "a11y": {"name": " ", "disabled": true}
            }),
            "w-40 h-2",
        )
        .unwrap();
    let mut tree_access = access(&tree, 320.);
    let state = ProgressState::new(Some(1.125), 7.5);
    assert_eq!(tree_access.progress(source), Some(state));
    assert_eq!(tree_access.get(source).unwrap().focus_order, None);
    let mut projection = NativeProjection::default();
    let snapshot = projection
        .update(&tree_access, "", Some(source), routes)
        .unwrap();
    assert_graph(snapshot, &[None, Some(source), Some(unknown)]);
    assert_eq!(snapshot.focus, NativeNodeId::WINDOW);
    let id = native_id(snapshot, source);
    let other = native_id(snapshot, unknown);
    assert_eq!(snapshot.progress(id), Some(state));
    assert_eq!(
        snapshot.progress(other),
        Some(ProgressState::new(None, 100.))
    );
    for (id, name, status, disabled) in [
        (id, "Upload", "15%", false),
        (other, "Progress", "In progress", true),
    ] {
        let node = snapshot.get(id).unwrap();
        assert_eq!(node.role, AccessRole::ProgressBar);
        assert_eq!(node.name.as_deref(), Some(name));
        assert_eq!(node.description.as_deref(), Some(status));
        assert_eq!(node.disabled, disabled);
        assert!(!node.focusable && node.actions.is_empty());
    }
    tree_access.retain(|node| node.id != source);
    assert_eq!(tree_access.progress(source), None);
    let snapshot = projection.update(&tree_access, "", None, routes).unwrap();
    assert!(snapshot.get(id).is_none());
    assert_eq!(snapshot.progress(id), None);
    let restored = access(&tree, 320.);
    let snapshot = projection.update(&restored, "", None, routes).unwrap();
    assert_ne!(native_id(snapshot, source), id);
    assert_eq!(native_id(snapshot, unknown), other);
}
