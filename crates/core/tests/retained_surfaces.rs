use mikui_core::components::{
    drawer::SnapPoint,
    overlay::{self, Bounds, Edge},
    Button, Drawer, Mikui,
};
use mikui_runtime::{AppTree, NodeId, NodeKind};

fn viewport(width: f32) -> Bounds {
    Bounds {
        x: 11.,
        y: 19.,
        width,
        height: 900.,
    }
}
fn button(tree: &AppTree, label: &str) -> NodeId {
    tree.nodes()
        .find(|node| matches!(&node.kind, NodeKind::Button(props) if props.label==label))
        .unwrap()
        .id
}

#[test]
fn nested_panels_restore_focus_and_ignore_covered_and_removed_controls() {
    let child = Drawer::new(Button::new("More"), "Details").close(Button::new("Done"));
    let parent = Drawer::new(Button::new("Open"), "First")
        .footer(child)
        .close(Button::new("Cancel"));
    let mut app = Mikui::new().child(parent);
    let tree = app.tree_mut();
    let (open, more, done, cancel) = (
        button(tree, "Open"),
        button(tree, "More"),
        button(tree, "Done"),
        button(tree, "Cancel"),
    );
    let view = viewport(400.);
    assert_eq!(overlay::activate(tree, more, view), None);
    assert_eq!(overlay::activate(tree, open, view), Some(more));
    assert_eq!(overlay::activate(tree, more, view), Some(done));
    assert_eq!(overlay::activate(tree, cancel, view), None);
    let layers = overlay::layers(tree, view);
    assert_eq!(layers.len(), 2);
    assert!(layers[0].rect.y < layers[1].rect.y);
    assert_eq!(overlay::dismiss(tree, false), Some(more));
    assert_eq!(overlay::activate(tree, more, view), Some(done));
    tree.remove_node(layers[1].root);
    assert_eq!(overlay::activate(tree, done, view), None);
    assert_eq!(overlay::layers(tree, view).len(), 1);
    assert_eq!(overlay::activate(tree, cancel, view), Some(open));
    assert!(overlay::layers(tree, view).is_empty());
}

#[test]
fn non_modal_and_responsive_placement_use_live_bounds() {
    let surface = Drawer::new(Button::new("Open"), "Details")
        .modal(false)
        .dismiss_outside(false)
        .wide_side(Edge::Right)
        .close(Button::new("Exit"));
    let mut app = Mikui::new().child(surface);
    let tree = app.tree_mut();
    let id = button(tree, "Open");
    let small = viewport(375.);
    let large = viewport(900.);
    overlay::activate(tree, id, small).unwrap();
    let layer = overlay::layers(tree, small)[0];
    assert_eq!(layer.swipe, Some(Edge::Bottom));
    assert_eq!(
        layer.rect.y + layer.rect.height,
        small.y + small.height - 8.
    );
    let wide = overlay::layers(tree, large)[0];
    assert_eq!(wide.rect.x + wide.rect.width, large.x + large.width - 8.);
    assert!(!wide.modal);
    assert_eq!(wide.scrim, mikui_style::element::Scrim::NONE);
    assert_eq!(overlay::dismiss(tree, true), None);
    assert_eq!(overlay::swipe(tree, 120., 0., large), Some(id));
}

#[test]
fn top_edge_uses_the_supplied_inset_and_closes_upward() {
    let mut recipe = mikui_style::drawer::drawer();
    recipe.geometry.inset = 13.;
    let surface = Drawer::new(Button::new("Open"), "Top")
        .side(Edge::Top)
        .recipe(recipe)
        .close(Button::new("Close"));
    let mut app = Mikui::new().child(surface);
    let tree = app.tree_mut();
    let id = button(tree, "Open");
    let view = viewport(360.);
    overlay::activate(tree, id, view).unwrap();
    let layer = overlay::layers(tree, view)[0];
    assert_eq!(layer.rect.y, view.y + 13.);
    assert_eq!(layer.rect.width, view.width - 26.);
    assert_eq!(overlay::swipe(tree, 0., -240., view), Some(id));
    assert!(overlay::layers(tree, view).is_empty());
}

#[test]
fn snap_points_are_sorted_clamped_and_reset_on_reopen() {
    let surface = Drawer::new(Button::new("Open"), "Details")
        .snap_points([
            SnapPoint::Fraction(1.),
            SnapPoint::Pixels(496.),
            SnapPoint::Pixels(-2.),
        ])
        .close(Button::new("Close"));
    let mut app = Mikui::new().child(surface);
    let tree = app.tree_mut();
    let id = button(tree, "Open");
    let view = viewport(375.);
    overlay::activate(tree, id, view).unwrap();
    assert_eq!(overlay::layers(tree, view)[0].rect.height, 496.);
    overlay::swipe(tree, 1., -120., view).unwrap();
    assert!(overlay::layers(tree, view)[0].rect.height > 496.);
    overlay::swipe(tree, 1., 180., view).unwrap();
    assert_eq!(overlay::layers(tree, view)[0].rect.height, 496.);
    overlay::swipe(tree, 1., -120., view).unwrap();
    assert_eq!(overlay::dismiss(tree, false), Some(id));
    overlay::activate(tree, id, view).unwrap();
    assert_eq!(overlay::layers(tree, view)[0].rect.height, 496.);
}

#[test]
fn choice_group_projects_one_tab_stop_and_replaces_removed_selection_without_an_action() {
    use mikui_core::components::{
        view_input::{ViewEvent, ViewInput},
        RadioCards,
    };
    use mikui_runtime::view_geometry::ElementAttributes;
    use std::{cell::RefCell, rc::Rc};
    let actions = Rc::new(RefCell::new(Vec::new()));
    let recorded = actions.clone();
    let mut app = Mikui::new().child(
        RadioCards::new("Delivery")
            .option("Today", "Afternoon")
            .option("Tomorrow", "Morning")
            .option("Friday", "Evening")
            .on_change(move |i| recorded.borrow_mut().push(i)),
    );
    let tree = app.tree_mut();
    let root = tree
        .nodes()
        .find(|node| tree.binding::<ViewInput>(node.id).is_some())
        .unwrap()
        .id;
    let controls = tree.binding::<ViewInput>(root).unwrap().interactive.clone();
    let [first, second, third] = controls[..] else {
        panic!("three delivery options")
    };
    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Activate(second),
        360.
    ));
    assert!(actions.borrow().is_empty());
    let response = tree
        .binding::<mikui_core::components::view_input::ViewResponse>(root)
        .unwrap()
        .clone();
    response.take_notification().unwrap()();
    assert_eq!(ViewInput::focus_target(tree, first), Some(second));
    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Key(second, "ArrowDown"),
        360.
    ));
    response.take_notification().unwrap()();
    assert_eq!(ViewInput::focus_target(tree, first), Some(third));
    tree.remove_node(third);
    ViewInput::resize_all(tree, 360.);
    for (id, checked, tab) in [(first, "true", "0"), (second, "false", "-1")] {
        let attrs = &tree.presentation::<ElementAttributes>(id).unwrap().0;
        assert!(attrs.contains(&("aria-checked", checked.into())));
        assert!(attrs.contains(&("tabindex", tab.into())));
    }
    assert_eq!(&*actions.borrow(), &[1, 2]);
}

#[test]
fn hidden_or_detached_modal_cannot_keep_the_input_gate_or_reappear_on_resize() {
    use mikui_core::components::View;
    let nested = Drawer::new(Button::new("More"), "Nested").close(Button::new("Done"));
    let parent = Drawer::new(Button::new("Open"), "First")
        .dismiss_outside(false)
        .footer(nested)
        .close(Button::new("Exit"));
    let mut app = Mikui::new().child(View::new().class("md:hidden").child(parent));
    let tree = app.tree_mut();
    let open = button(tree, "Open");
    let more = button(tree, "More");
    let narrow = viewport(360.);
    let wide = viewport(900.);
    overlay::activate(tree, open, narrow).unwrap();
    overlay::activate(tree, more, narrow).unwrap();
    assert_eq!(overlay::layers(tree, narrow).len(), 2);
    assert!(overlay::layers(tree, wide).is_empty());
    assert!(overlay::reconcile(tree, wide));
    assert!(overlay::modal_panel(tree).is_none());
    assert!(!overlay::reconcile(tree, wide));
    assert!(overlay::layers(tree, narrow).is_empty());
    overlay::activate(tree, open, narrow).unwrap();
    let panel = overlay::modal_panel(tree).unwrap();
    tree.remove_node(open);
    assert!(overlay::reconcile(tree, narrow));
    assert!(tree.get(panel).unwrap().resolved.hidden);
    assert!(overlay::modal_panel(tree).is_none());
}

#[test]
fn responsive_focus_skips_hidden_controls_and_a_nonmodal_child_keeps_parent_modal() {
    let child = Drawer::new(Button::new("Details"), "Extra")
        .modal(false)
        .close(Button::new("Done"));
    let parent = Drawer::new(Button::new("Show"), "Info")
        .footer(Button::new("Compact").class("md:hidden").on_press(|| {}))
        .footer(child)
        .close(Button::new("Cancel"));
    let other = Drawer::new(Button::new("Outside"), "Extra").close(Button::new("Hide"));
    let mut app = Mikui::new().child(parent).child(other);
    let tree = app.tree_mut();
    let (open, details, outside) = (
        button(tree, "Show"),
        button(tree, "Details"),
        button(tree, "Outside"),
    );
    let wide = viewport(775.);
    assert_eq!(overlay::activate(tree, open, wide), Some(details));
    overlay::activate(tree, details, wide).unwrap();
    assert_eq!(overlay::activate(tree, outside, wide), None);
    assert_eq!(overlay::layers(tree, wide).len(), 2);
}

#[test]
fn modal_focus_uses_live_access_semantics_and_skips_disabled_custom_controls() {
    use mikui_core::components::{
        alert_dialog, dialog, Checkbox, Combobox, Dialog, Textarea, Toggle,
    };
    let mut app = Mikui::new().child(
        Dialog::new("Open", "Preferences")
            .show_close_button(false)
            .child(Checkbox::new())
            .child(Checkbox::new().disabled(true))
            .child(Combobox::new("Choose").item("One"))
            .child(Textarea::new("Notes"))
            .child(Toggle::new()),
    );
    let tree = app.tree_mut();
    let trigger = tree
        .nodes()
        .find(|node| dialog::is_dialog(tree, node.id))
        .unwrap()
        .id;
    assert!(alert_dialog::open_alert_dialog(tree, trigger));
    let stops = dialog::focus_stops(tree, trigger);
    assert_eq!(stops.len(), 4);
    for id in stops {
        let access = mikui_runtime::tree_access_semantics(tree, tree.get(id).unwrap());
        assert!(access.focusable && !access.disabled);
    }
}

#[test]
fn disabled_grouped_editor_is_not_focusable() {
    use mikui_core::components::{Field, InputGroup, Textarea};
    let app = Mikui::new()
        .child(Field::new("Notes", InputGroup::textarea(Textarea::new(""))).disabled(true));
    let tree = app.tree();
    let editor = tree
        .nodes()
        .find(|node| matches!(&node.kind,NodeKind::Custom{type_name,..} if type_name=="textarea"))
        .unwrap();
    let access = mikui_runtime::tree_access_semantics(tree, editor);
    assert!(access.disabled && !access.focusable);
}

#[test]
fn a_preview_preserves_the_trigger_title_and_does_not_block_its_parent_close() {
    use mikui_core::components::Tooltip;
    use std::time::Duration;
    let hint = Tooltip::description(Button::new("Save").title("Save file"), "Preview");
    let mut app = Mikui::new().child(
        Drawer::new(Button::new("Open"), "First")
            .footer(hint)
            .close(Button::new("Exit")),
    );
    let tree = app.tree_mut();
    let (open, save, exit) = (
        button(tree, "Open"),
        button(tree, "Save"),
        button(tree, "Exit"),
    );
    assert!(tree
        .presentation::<mikui_runtime::view_geometry::ElementAttributes>(save)
        .unwrap()
        .0
        .contains(&("title", "Save file".into())));
    let view = viewport(400.);
    overlay::activate(tree, open, view);
    overlay::update_preview(tree, save, true, true, Duration::ZERO, view);
    overlay::update_preview(tree, save, true, true, Duration::from_secs(2), view);
    assert_eq!(overlay::layers(tree, view).len(), 2);
    assert_eq!(overlay::activate(tree, exit, view), Some(open));
    assert!(overlay::layers(tree, view).is_empty());
}
