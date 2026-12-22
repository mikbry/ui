//! The canvas focus repairs against the window's interaction state. A
//! `CanvasApp` needs a GPU device, so these drive the functions it calls.

use super::*;
use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn hidden_focus_is_cleared_while_its_scroll_offset_is_kept() {
    let mut tree = AppTree::new();
    let area = tree
        .push_scroll_area(tree.root(), "hidden md:flex")
        .unwrap();
    let button = tree
        .push_button(area, "Go", mikui_runtime::ButtonVariant::Primary, "", None)
        .unwrap();
    let mut state = InteractionState::default();
    state.bind(&tree);
    state.focused_node = Some(button);
    state.scroll_offsets.insert(area, 12.0);

    assert!(clear_focused_node_if_hidden_at_viewport(
        &mut tree,
        &mut state.focused_node,
        400.0
    ));
    state.prune(&tree);

    assert_eq!(state.focused(&tree), None);
    assert_eq!(state.scroll_offset(&tree, area), Some(12.0));
    tree.remove_node(area).unwrap();
    assert_eq!(state.scroll_offset(&tree, area), None);
}
