use mikui_console::components::{walk_tree, ScrollWindow};
use mikui_core::components::{Mikui, RadioGroup, RadioItem};

#[test]
fn radio_fields_have_a_console_target() {
    let app = Mikui::new().child(
        RadioGroup::fields("Days")
            .item(RadioItem::new("a", "A"))
            .item(RadioItem::new("b", "B"))
            .item(RadioItem::new("c", "C"))
            .default_value("b"),
    );
    let mut lines = vec![];
    let mut controls = vec![];
    walk_tree(
        app.tree(),
        &mut lines,
        &mut controls,
        ScrollWindow::default(),
    );
    assert!(
        !controls.is_empty(),
        "{} lines, {} selectables",
        lines.len(),
        controls.len()
    );
    assert_eq!(controls.len(), 1);
    assert_eq!(controls[0].label(), "[x] B");
}
