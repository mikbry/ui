use mikui_core::components::{
    toggle_disclosure, Button, Collapsible, CollapsibleContent, CollapsibleTrigger, Mikui, View,
};

#[test]
fn toggling_preserves_classes_added_after_mount() {
    let layout = View::new()
        .child(CollapsibleTrigger::new(Button::new("Open")))
        .child(CollapsibleContent::new());
    let mut app = Mikui::new().child(
        Collapsible::composed(layout)
            .highlight_open(true)
            .class("bg-transparent"),
    );
    let tree = app.tree_mut();
    let root = tree.get(tree.root()).unwrap().children[0];
    let wrapper = tree.get(root).unwrap().children[0];
    let trigger = tree.get(wrapper).unwrap().children[0];
    let live = format!("{} p-8", tree.get(root).unwrap().class.raw());
    let _ = tree.set_class(root, &live);
    for open in [true, false] {
        toggle_disclosure(tree, trigger).unwrap();
        let class = tree.get(root).unwrap().class.raw();
        assert!(class.contains("p-8"));
        assert_eq!(
            tree.get(root).unwrap().resolved.background,
            Some(mikui_runtime::ColorRole::Transparent)
        );
        assert_eq!(class.contains("bg-muted"), open);
    }
}
