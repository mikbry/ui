use mikui_core::components::{
    dropdown_menu::MenuEntry,
    overlay::{self, Bounds, Input},
    view_input::ViewInput,
    Avatar, AvatarGroup, AvatarGroupCount, Button, DropdownMenu, Item, Mikui,
};
use mikui_runtime::NodeKind;
use std::{cell::Cell, rc::Rc};

#[test]
fn compact_group_restores_the_same_portraits_and_leaves_the_count_visible() {
    let mut app = Mikui::new().child(
        AvatarGroup::new()
            .compact_limit(1)
            .avatar(Avatar::new("A"))
            .avatar(Avatar::new("B"))
            .avatar(Avatar::new("C"))
            .count(AvatarGroupCount::new("+3")),
    );
    let tree = app.tree_mut();
    let group = tree.get(tree.root()).unwrap().children[0];
    let ids = tree.get(group).unwrap().children.clone();
    for width in [320.0, 320.0, 840.0, 320.0] {
        ViewInput::resize_all(tree, width);
        let hidden = ids
            .iter()
            .map(|&id| tree.get(id).unwrap().resolved.hidden)
            .collect::<Vec<_>>();
        let compact = width == 320.0;
        assert_eq!(hidden, [compact, compact, false, false]);
    }
}

#[test]
fn composed_menu_keeps_one_focus_target_and_dispatches_selection_once() {
    let selected = Rc::new(Cell::new(0));
    let calls = selected.clone();
    let mut app = Mikui::new().child(
        DropdownMenu::new(Button::new("Choose")).entries([
            MenuEntry::new("Alice").content(Button::new("Nested").on_press(|| panic!())),
            MenuEntry::new("Bob")
                .content(Item::new("Bob").description("b@example.com"))
                .on_select(move || calls.set(calls.get() + 1)),
        ]),
    );
    let tree = app.tree_mut();
    let root = tree.get(tree.root()).unwrap().children[0];
    let (trigger, _) = overlay::parts(tree, root).unwrap();
    assert_eq!(
        tree.nodes()
            .filter(|n| matches!(n.kind, NodeKind::Button(_)))
            .count(),
        1
    );
    for expected in ["Alice", "b@example.com"] {
        assert!(tree
            .nodes()
            .any(|n| matches!(&n.kind, NodeKind::Text(t) if t.content == expected)));
    }
    let viewport = Bounds {
        x: 0.,
        y: 0.,
        width: 400.,
        height: 500.,
    };
    let first = overlay::route(tree, trigger, Input::Activate, viewport).unwrap();
    let second = overlay::route(tree, first, Input::Key("ArrowDown"), viewport).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        overlay::route(tree, second, Input::Key("Enter"), viewport),
        Some(trigger)
    );
    assert_eq!(selected.get(), 1);
}
