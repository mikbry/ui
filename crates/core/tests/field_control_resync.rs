//! #1180: a Field re-syncs its control when the control's own invalid flag
//! drifted from the Field's stored state.

use mikui_a11y::compute_accessibility_tree;
use mikui_core::components::{
    field::{field_part, set_field_errors},
    Checkbox, Field, Mikui, TextField,
};
use mikui_layout::{compute_layout, LeafMeasure, Measured, Size};
use mikui_runtime::{
    AppTree, ButtonVariant, FieldSlot, NodeId, NodeKind, ResolvedStyle, TextVariant,
};

struct Fake;

impl LeafMeasure for Fake {
    fn measure_text(
        &self,
        content: &str,
        _: TextVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(content.chars().count() as f32 * 8.0, 20.0)
    }
    fn measure_button(
        &self,
        label: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(label.chars().count() as f32 * 8.0 + 32.0, 36.0)
    }
    fn measure_text_field(
        &self,
        value: &str,
        placeholder: &str,
        _: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        let natural = value.len().max(placeholder.len()) as f32 * 8.0;
        Measured::new(max_width_px.unwrap_or(natural), 28.0)
    }
}

fn a11y_invalid(tree: &AppTree, control: NodeId) -> bool {
    let layout = compute_layout(tree, Size::new(400.0, 300.0), &Fake);
    let access = compute_accessibility_tree(tree, &layout);
    access.field_relations(control).expect("relations").invalid
}

fn control_invalid(tree: &AppTree, control: NodeId) -> bool {
    match &tree.get(control).unwrap().kind {
        NodeKind::TextField(input) => input.invalid,
        NodeKind::Custom { props, .. } => props["invalid"] == true,
        _ => panic!("expected a control"),
    }
}

#[test]
fn text_field_is_remarked_invalid_when_same_errors_are_reapplied() {
    let mut app = Mikui::new().child(Field::new("Email", TextField::new("a@")));
    let tree = app.tree_mut();
    let field = tree.get(tree.root()).unwrap().children[0];
    let control = field_part(tree, field, FieldSlot::Control).unwrap();
    assert!(set_field_errors(tree, field, ["Missing domain"])
        .unwrap()
        .is_some());
    // Nothing is out of step: the repeated call is still a no-op.
    assert!(set_field_errors(tree, field, ["Missing domain"])
        .unwrap()
        .is_none());

    assert!(tree.set_text_field_invalid(control, false));
    assert!(!a11y_invalid(tree, control));
    let error = field_part(tree, field, FieldSlot::Error).unwrap();
    let update = set_field_errors(tree, field, ["Missing domain"])
        .unwrap()
        .expect("control was out of step");
    assert!(update.invalid);
    assert!(update.attached.is_empty() && update.removed.is_empty());
    assert_eq!(field_part(tree, field, FieldSlot::Error), Some(error));
    assert!(control_invalid(tree, control));
    assert!(a11y_invalid(tree, control));
    assert!(set_field_errors(tree, field, ["Missing domain"])
        .unwrap()
        .is_none());
}

#[test]
fn custom_control_is_remarked_invalid_when_same_errors_are_reapplied() {
    let mut app = Mikui::new().child(Field::new("Terms", Checkbox::new()));
    let tree = app.tree_mut();
    let field = tree.get(tree.root()).unwrap().children[0];
    let control = field_part(tree, field, FieldSlot::Control).unwrap();
    assert!(set_field_errors(tree, field, ["Required"])
        .unwrap()
        .is_some());
    assert!(set_field_errors(tree, field, ["Required"])
        .unwrap()
        .is_none());

    let NodeKind::Custom { mut props, .. } = tree.get(control).unwrap().kind.clone() else {
        panic!("custom control")
    };
    props["invalid"] = false.into();
    assert!(tree.set_custom_props(control, &props));
    assert!(!a11y_invalid(tree, control));
    let update = set_field_errors(tree, field, ["Required"])
        .unwrap()
        .expect("control was out of step");
    assert!(update.invalid);
    assert!(control_invalid(tree, control));
    assert!(a11y_invalid(tree, control));
    assert!(set_field_errors(tree, field, ["Required"])
        .unwrap()
        .is_none());
}

#[test]
fn custom_control_with_non_object_props_does_not_panic_on_reapply() {
    let mut app = Mikui::new().child(Field::new("Terms", Checkbox::new()));
    let tree = app.tree_mut();
    let field = tree.get(tree.root()).unwrap().children[0];
    let control = field_part(tree, field, FieldSlot::Control).unwrap();
    assert!(set_field_errors(tree, field, ["Required"])
        .unwrap()
        .is_some());
    // The public setter accepts any JSON value on an enabled control.
    assert!(tree.set_custom_props(control, &serde_json::Value::Bool(false)));
    // Props that cannot hold a flag are left alone: no panic, no update.
    assert!(set_field_errors(tree, field, ["Required"])
        .unwrap()
        .is_none());
    // Changing the messages still works and leaves the props untouched.
    assert!(
        set_field_errors(tree, field, ["Required", "Accept the terms"])
            .unwrap()
            .is_some()
    );
    let NodeKind::Custom { props, .. } = &tree.get(control).unwrap().kind else {
        panic!("custom control")
    };
    assert_eq!(props, &serde_json::Value::Bool(false));
}
