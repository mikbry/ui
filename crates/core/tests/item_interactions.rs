use mikui_core::components::{
    dropdown_menu::MenuEntry,
    overlay::{self, Bounds, Input},
    view_input::ViewInput,
    Avatar, AvatarGroup, AvatarGroupCount, Badge, Breadcrumb, Button, DropdownMenu, Item, Mikui,
};
use mikui_core::headless::link::Link;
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

#[test]
fn item_link_yields_to_legacy_child_anchors() {
    let app = Mikui::new()
        .child(
            Item::new("Badge link")
                .link("#item")
                .action_content(Badge::new("Details").link("#details")),
        )
        .child(
            Item::new("Breadcrumb links")
                .link("#item")
                .header_content(Breadcrumb::new().item("Home").item("Current")),
        )
        .child(
            Item::new("Passive Badge")
                .link("#item")
                .action_content(Badge::new("Status")),
        )
        .child(
            Item::new("Current page only")
                .link("#item")
                .header_content(Breadcrumb::new().item("Current")),
        );
    let tree = app.tree();
    let roots = &tree.get(tree.root()).unwrap().children;
    assert_eq!(roots.len(), 4);
    assert!(tree.binding::<Link>(roots[0]).is_none());
    assert!(tree.binding::<Link>(roots[1]).is_none());
    assert_eq!(tree.binding::<Link>(roots[2]).unwrap().href, "#item");
    assert_eq!(tree.binding::<Link>(roots[3]).unwrap().href, "#item");
    assert!(tree.nodes().any(|node| matches!(
        &node.kind,
        NodeKind::Custom { props, .. } if props["href"] == "#details"
    )));
}

#[test]
fn composed_menu_falls_back_to_labels_for_legacy_child_anchors() {
    let app = Mikui::new().child(DropdownMenu::new(Button::new("Choose")).entries([
        MenuEntry::new("Details").content(Badge::new("Nested badge").link("#details")),
        MenuEntry::new("Navigation").content(Breadcrumb::new().item("Home").item("Current")),
        MenuEntry::new("Available").content(Badge::new("Passive badge")),
    ]));
    let custom = app
        .tree()
        .nodes()
        .filter_map(|node| match &node.kind {
            NodeKind::Custom { props, .. } => {
                props["label"].as_str().or(props["items"][0].as_str())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(custom, ["Passive badge"]);
    for fallback in ["Details", "Navigation"] {
        assert!(app.tree().nodes().any(|node| matches!(
            &node.kind,
            NodeKind::Text(text) if text.content == fallback
        )));
    }
}
