use mikui_core::components::{
    overlay::{self, Bounds, Input},
    Button, DropdownMenu, MenuEntry as Entry, Mikui, View,
};
use mikui_core::layout::Direction;
use mikui_runtime::{view_geometry::ElementAttributes, AppTree, NodeId, NodeKind};
use std::{cell::Cell, rc::Rc};
fn viewport() -> Bounds {
    Bounds {
        x: 0.,
        y: 100.,
        width: 360.,
        height: 450.,
    }
}
fn find(tree: &AppTree, label: &str) -> NodeId {
    tree.nodes()
        .find(|node| {
            matches!(&node.kind,NodeKind::Button(props) if props.label==label)
                || attr(tree, node.id, "aria-label") == Some(label)
        })
        .unwrap()
        .id
}
fn attr<'a>(tree: &'a AppTree, id: NodeId, name: &str) -> Option<&'a str> {
    tree.presentation::<ElementAttributes>(id)?
        .0
        .iter()
        .find(|(k, _)| *k == name)
        .map(|p| p.1.as_str())
}
fn send(tree: &mut AppTree, label: &str, event: Input<'_>) -> Option<NodeId> {
    let id = find(tree, label);
    overlay::route(tree, id, event, viewport())
}
#[test]
fn action_menu_routes_keys_and_nested_choices_through_live_controls() {
    let calls = Rc::new(Cell::new(0));
    let selected = calls.clone();
    let changes = Rc::new(Cell::new(None));
    let changed = changes.clone();
    let panel = DropdownMenu::new(Button::new("Open")).entries([
        Entry::label("Account"),
        Entry::new("Action").on_select(move || selected.set(selected.get() + 1)),
        Entry::new("Disabled").disabled(true),
        Entry::new("Updates")
            .checkbox(false)
            .check_key("notify")
            .on_checked_change(move |c| changed.set(Some(c))),
        Entry::separator(),
        Entry::new("Settings").submenu([
            Entry::new("News").checkbox(false).check_key("notify"),
            Entry::new("Theme").submenu([
                Entry::new("Light").radio("theme", true),
                Entry::new("Dark").radio("theme", false),
            ]),
        ]),
    ]);
    let mut app = Mikui::new().child(panel);
    let tree = app.tree_mut();
    let open = find(tree, "Open");
    let action = find(tree, "Action");
    assert_eq!(overlay::activate(tree, open, viewport()), Some(action));
    assert_eq!(send(tree, "Disabled", Input::Activate), None);
    assert_eq!(
        send(tree, "Action", Input::Key("ArrowDown")),
        Some(find(tree, "Updates"))
    );
    send(tree, "Updates", Input::Key(" ")).unwrap();
    assert_eq!(changes.get(), Some(true));
    assert_eq!(attr(tree, find(tree, "News"), "aria-checked"), Some("true"));
    send(tree, "Settings", Input::Hover).unwrap();
    send(tree, "Theme", Input::Key("ArrowRight")).unwrap();
    assert_eq!(overlay::layers(tree, viewport()).len(), 3);
    send(tree, "Dark", Input::Activate).unwrap();
    assert_eq!(
        attr(tree, find(tree, "Light"), "aria-checked"),
        Some("false")
    );
    assert_eq!(attr(tree, find(tree, "Dark"), "aria-checked"), Some("true"));
    assert_eq!(
        send(tree, "Dark", Input::Key("ArrowLeft")),
        Some(find(tree, "Theme"))
    );
    assert_eq!(send(tree, "News", Input::Key("Tab")), Some(open));
    assert!(overlay::layers(tree, viewport()).is_empty());
    assert_eq!(
        send(tree, "Open", Input::Key("ArrowUp")),
        Some(find(tree, "Settings"))
    );
    assert_eq!(send(tree, "Settings", Input::Key("a")), Some(action));
    assert_eq!(send(tree, "Action", Input::Activate), Some(open));
    assert_eq!(calls.get(), 1);
    assert_eq!(send(tree, "Action", Input::Activate), None);
    assert_eq!(calls.get(), 1);
}
#[test]
fn rtl_branches_reverse_direction_and_flip_within_a_scrolled_viewport() {
    let panel = DropdownMenu::new(Button::new("Open"))
        .entries([Entry::new("More").submenu([Entry::new("Help")])]);
    let mut app = Mikui::new().child(View::new().direction(Direction::Rtl).child(panel));
    let tree = app.tree_mut();
    send(tree, "Open", Input::Activate).unwrap();
    assert_eq!(
        send(tree, "More", Input::Key("ArrowLeft")),
        Some(find(tree, "Help"))
    );
    let mut layers = overlay::layers(tree, viewport());
    let button = Bounds {
        x: 290.,
        y: 505.,
        width: 60.,
        height: 30.,
    };
    overlay::place(tree, &mut layers[0], viewport(), button);
    let r = layers[0].rect;
    assert_eq!(r.x + r.width, button.x + button.width);
    assert!(r.y + r.height < button.y);
    let left = Bounds {
        x: 6.,
        y: 101.,
        width: 110.,
        height: 28.,
    };
    overlay::place(tree, &mut layers[1], viewport(), left);
    let sub = layers[1].rect;
    assert!(sub.x >= left.x + left.width && sub.y >= viewport().y);
    assert_eq!(overlay::dismiss(tree, true), Some(find(tree, "Open")));
    assert!(overlay::layers(tree, viewport()).is_empty());
}
