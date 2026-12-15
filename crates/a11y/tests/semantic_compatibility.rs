//! Exercise the public API from a downstream crate, without struct updates
//! that would silently fill in a new required field.

use mikui_a11y::native::{NativeAction, NativeNode, NativeNodeId};
use mikui_a11y::{aria_attributes, aria_attributes_for_semantics, AccessNode, AriaAttributes};
use mikui_layout::Rect;
use mikui_runtime::{AccessAction, AccessRole, AccessSemantics, AppTree, ButtonVariant};
use serde_json::json;

#[test]
fn existing_struct_literals_and_button_wire_format_still_work() {
    let semantics = AccessSemantics {
        role: AccessRole::Button,
        name: Some("Save".into()),
        description: None,
        disabled: false,
        focusable: true,
        actions: vec![AccessAction::Press],
    };
    let wire = json!({
        "role": "button", "name": "Save", "description": null,
        "disabled": false, "focusable": true, "actions": ["press"]
    });
    assert_eq!(serde_json::to_value(&semantics).unwrap(), wire);
    assert_eq!(
        serde_json::from_value::<AccessSemantics>(wire).unwrap(),
        semantics
    );

    let mut tree = AppTree::new();
    let node = AccessNode {
        id: tree
            .push_button(tree.root(), "Save", ButtonVariant::Primary, "", None)
            .unwrap(),
        parent: None,
        children: vec![],
        role: semantics.role,
        name: semantics.name.clone(),
        description: None,
        disabled: false,
        focusable: true,
        focus_order: Some(0),
        actions: semantics.actions.clone(),
        bounds: Rect::default(),
    };
    let native = NativeNode {
        id: NativeNodeId::from_raw(1),
        source: Some(node.id),
        parent: Some(NativeNodeId::WINDOW),
        children: vec![],
        role: node.role,
        name: node.name.clone(),
        description: None,
        disabled: false,
        focusable: true,
        actions: vec![NativeAction::Focus, NativeAction::Press],
        bounds: Some(node.bounds),
    };
    assert_eq!(
        aria_attributes(&node),
        aria_attributes_for_semantics(&semantics)
    );
    let aria = AriaAttributes {
        role: Some("button"),
        label: Some("Save".into()),
        disabled: None,
        tabindex: Some(0),
    };
    assert_eq!(aria_attributes(&node), aria);
    assert_eq!(
        aria.attribute_pairs_for_role(node.role),
        aria.attribute_pairs()
    );
    assert_eq!(native.role, AccessRole::Button);
}
