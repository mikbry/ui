use super::*;
use crate::{pointer::hit_test, types::CornerRadii, Point};
use mikui_core::components::{Button, ButtonGroup, ButtonGroupOrientation, Mikui};
use mikui_core::headless::ButtonVariant;
use std::cell::Cell;

#[test]
fn button_group_keeps_button_focus_actions_and_disabled_hit_blockers() {
    let calls = Rc::new(Cell::new(0));
    let action = |n| {
        let calls = calls.clone();
        Button::new(format!("Item {n}"))
            .variant(ButtonVariant::Outline)
            .on_press(move || calls.set(calls.get() + n))
    };
    let core = Mikui::new().child(
        ButtonGroup::new()
            .child(action(1))
            .child(action(2).disabled(true))
            .child(action(4)),
    );
    let group = core.tree().get(core.tree().root()).unwrap().children[0];
    let ids = core.tree().get(group).unwrap().children.clone();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    assert_eq!(app.focus_order(), [ids[0], ids[2]]);
    let [a, b, c] = [0, 1, 2].map(|i| {
        app.hit_test_entries()
            .iter()
            .find(|h| h.node == ids[i])
            .unwrap()
    });
    assert!(a.corner_radii.top_left > 0.0 && c.corner_radii.bottom_right > 0.0);
    assert_eq!(a.corner_radii.top_right, 0.0);
    assert_eq!(c.corner_radii.bottom_left, 0.0);
    assert_eq!(b.corner_radii, CornerRadii::all(0.0));
    assert_eq!(a.rect.width_end(), b.rect.origin.x);
    assert_eq!(b.rect.width_end(), c.rect.origin.x);
    assert!(hit_test(app.hit_test_entries(), b.rect.center()).is_none());
    for (id, key, total) in [(ids[0], KeyCode::Space, 1), (ids[2], KeyCode::Enter, 5)] {
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(id));
        app.update_frame();
        let physical = PhysicalKey::Code(key);
        app.route_activation_key(physical, true, false, false);
        app.route_activation_key(physical, false, false, false);
        assert_eq!(calls.get(), total);
    }
    assert!(app.apply_tab_press(true));
    assert_eq!(app.focused_node, Some(ids[0]));
    app.core
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .remove_node(ids[2]);
    assert!(app.update_frame());
    let last = app
        .hit_test_entries()
        .iter()
        .find(|h| h.node == ids[1])
        .unwrap();
    assert!(last.corner_radii.top_right > 0.0);
}

#[test]
fn button_group_stretches_cross_axis_without_overlapping_neighbour_hits() {
    for axis in [
        ButtonGroupOrientation::Horizontal,
        ButtonGroupOrientation::Vertical,
    ] {
        let core = Mikui::new().child(
            ButtonGroup::new()
                .orientation(axis)
                .child(Button::new("A").on_press(|| {}))
                .separator()
                .child(Button::new("Long label").on_press(|| {})),
        );
        let group = core.tree().get(core.tree().root()).unwrap().children[0];
        let ids = core.tree().get(group).unwrap().children.clone();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let [a, divider, b] =
            [0, 1, 2].map(|i| app.layouts.iter().find(|l| l.node == ids[i]).unwrap().rect);
        let hits = app.hit_test_entries();
        assert!(hit_test(hits, divider.center()).is_none());
        let (start, end) = if axis == ButtonGroupOrientation::Vertical {
            assert_eq!(a.size.width, b.size.width);
            assert_eq!(divider.size, Size::new(a.size.width, 1.0));
            assert_eq!(a.height_end(), divider.origin.y);
            assert_eq!(divider.height_end(), b.origin.y);
            (
                Point::new(a.origin.x + 0.5, a.height_end() - 0.5),
                Point::new(b.origin.x + 0.5, b.origin.y + 0.5),
            )
        } else {
            assert_eq!(divider.size, Size::new(1.0, a.size.height));
            assert_eq!(a.width_end(), divider.origin.x);
            assert_eq!(divider.width_end(), b.origin.x);
            (
                Point::new(a.width_end() - 0.5, a.origin.y + 0.5),
                Point::new(b.origin.x + 0.5, b.origin.y + 0.5),
            )
        };
        assert_eq!(hit_test(hits, start).unwrap().node, ids[0]);
        assert_eq!(hit_test(hits, end).unwrap().node, ids[2]);
    }
}

#[test]
fn a_sized_member_keeps_its_height_at_the_top_of_a_group_of_mixed_sizes() {
    use mikui_core::components::{overlay, ButtonSize, DropdownMenu};

    let button = |size| {
        Button::new("Go")
            .size(size)
            .variant(ButtonVariant::Outline)
            .on_press(|| {})
    };
    // The reference's group: each Button has its own `h-6` or `h-9`.
    for (sizes, heights) in [
        (
            [ButtonSize::Xs, ButtonSize::Lg, ButtonSize::Xs],
            [24.0, 36.0, 24.0],
        ),
        (
            [ButtonSize::Xs, ButtonSize::Xs, ButtonSize::Lg],
            [24.0, 24.0, 36.0],
        ),
    ] {
        let core = Mikui::new().child(
            ButtonGroup::new()
                .child(button(sizes[0]))
                .child(button(sizes[1]))
                .child(DropdownMenu::new(button(sizes[2]))),
        );
        let tree = core.tree();
        let group = tree.get(tree.root()).unwrap().children[0];
        let mut ids = tree.get(group).unwrap().children.clone();
        ids[2] = overlay::parts(tree, ids[2]).unwrap().0;
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let rect = |id| app.layouts.iter().find(|l| l.node == id).unwrap().rect;
        let whole = rect(group);
        assert_eq!(whole.size.height, 36.0);
        let members = [ids[0], ids[1], ids[2]].map(rect);
        assert_eq!(members.map(|r| r.size.height), heights, "{sizes:?}");
        assert_eq!(members.map(|r| r.origin.y - whole.origin.y), [0.0; 3]);
        for pair in members.windows(2) {
            assert_eq!(pair[0].width_end(), pair[1].origin.x, "{sizes:?}");
        }
        for (rect, id) in members.into_iter().zip(ids) {
            // A Button's first hit entry is its painted box. The entries
            // after it, up to the touch target, are as for a lone Button.
            let hit = app.hit_test_entries().iter().find(|h| h.node == id);
            assert_eq!(hit.unwrap().rect, rect, "{sizes:?}");
            assert!(app.scene.primitives.iter().any(|primitive| matches!(
                primitive,
                crate::Primitive::Quad(quad) if quad.rect.origin.y == rect.origin.y
                    && quad.rect.size.height == rect.size.height
                    && quad.rect.width_end() == rect.width_end()
            )));
        }
    }
}

#[test]
fn button_group_mirrors_physical_edges_and_hits_on_inherited_direction_change() {
    use mikui_core::components::View;
    use mikui_runtime::Direction::{Ltr, Rtl};

    let button = |label| {
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .on_press(|| {})
    };
    let core = Mikui::new().child(
        View::new().direction(Rtl).child(
            ButtonGroup::new()
                .child(button("A"))
                .separator()
                .child(button("B")),
        ),
    );
    let tree = core.tree();
    let scope = tree.get(tree.root()).unwrap().children[0];
    let group = tree.get(scope).unwrap().children[0];
    let [first, divider, last] = tree.get(group).unwrap().children[..] else {
        panic!()
    };
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    for direction in [Rtl, Ltr, Rtl] {
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_direction(scope, Some(direction));
        assert!(app.update_frame());
        assert_eq!(app.focus_order(), [first, last]);
        let (left, right) = if direction == Rtl {
            (last, first)
        } else {
            (first, last)
        };
        let [a, seam, b] = [left, divider, right]
            .map(|id| app.layouts.iter().find(|l| l.node == id).unwrap().rect);
        assert_eq!(a.width_end(), seam.origin.x);
        assert_eq!(seam.width_end(), b.origin.x);
        let hits = app.hit_test_entries();
        assert!(hit_test(hits, seam.center()).is_none());
        for (rect, id, x) in [(a, left, a.width_end() - 0.5), (b, right, b.origin.x + 0.5)] {
            assert_eq!(hit_test(hits, rect.center()).unwrap().node, id);
            for y in [
                rect.origin.y + 0.5,
                rect.center().y,
                rect.height_end() - 0.5,
            ] {
                assert_eq!(hit_test(hits, Point::new(x, y)).unwrap().node, id);
            }
            let corners = hits
                .iter()
                .find(|h| h.node == id && h.rect == rect)
                .unwrap()
                .corner_radii;
            assert_eq!(corners.top_left > 0.0, id == left);
            assert_eq!(corners.top_right > 0.0, id == right);
            assert_eq!(corners.top_left, corners.bottom_left);
            assert_eq!(corners.top_right, corners.bottom_right);
            // Only the second button of the tree has no border on the joined
            // side: it is drawn past its box there and clipped.
            let past = |physical| {
                if id == last && direction == physical {
                    1.0
                } else {
                    0.0
                }
            };
            let (before, after) = (past(Ltr), past(Rtl));
            assert!(app.scene.primitives.iter().any(|primitive| {
                let crate::Primitive::Quad(quad) = primitive else {
                    return false;
                };
                let Some(stroke) = &quad.stroke else {
                    return false;
                };
                stroke.width > 0.0
                    && quad.corner_radii == corners
                    && quad.rect.origin.x == rect.origin.x - before * stroke.width
                    && quad.rect.width_end() == rect.width_end() + after * stroke.width
            }));
        }
    }
}

#[test]
fn button_group_joins_the_input_and_action_without_crossing_the_seam() {
    use mikui_core::components::{TextField, View};
    use mikui_runtime::Direction::{Ltr, Rtl};

    for direction in [Ltr, Rtl] {
        let core = Mikui::new().child(
            View::new().direction(direction).child(
                ButtonGroup::new().input(TextField::new("query")).child(
                    Button::new("Search")
                        .variant(ButtonVariant::Outline)
                        .on_press(|| {}),
                ),
            ),
        );
        let tree = core.tree();
        let scope = tree.get(tree.root()).unwrap().children[0];
        let group = tree.get(scope).unwrap().children[0];
        let [input, action] = tree.get(group).unwrap().children[..] else {
            panic!()
        };
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        assert_eq!(app.focus_order(), [input, action]);
        let hits = app.hit_test_entries();
        let physical = if direction == Rtl {
            [action, input]
        } else {
            [input, action]
        };
        let [left, right] = physical.map(|id| hits.iter().find(|h| h.node == id).unwrap());
        assert_eq!(left.rect.width_end(), right.rect.origin.x);
        assert!(left.corner_radii.top_left > 0.0 && right.corner_radii.top_right > 0.0);
        assert_eq!(left.corner_radii.top_right, 0.0);
        assert_eq!(right.corner_radii.top_left, 0.0);
        for (entry, dx) in [(left, -0.5), (right, 0.5)] {
            let at = Point::new(right.rect.origin.x + dx, entry.rect.origin.y + 0.5);
            assert_eq!(hit_test(hits, at).unwrap().node, entry.node);
        }
    }
}

#[test]
fn a_group_of_groups_joins_inner_edges_only_and_keeps_each_hit_area() {
    use mikui_core::components::{ButtonSize, View};
    use mikui_runtime::Direction::{Ltr, Rtl};

    let button = |label: &str| {
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::IconXs)
            .on_press(|| {})
    };
    for direction in [Ltr, Rtl] {
        let core = Mikui::new().child(
            View::new().direction(direction).child(
                ButtonGroup::new()
                    .child(ButtonGroup::new().child(button("a")))
                    .child(ButtonGroup::new().child(button("b")).child(button("c")))
                    .child(ButtonGroup::new().child(button("d"))),
            ),
        );
        let tree = core.tree();
        let scope = tree.get(tree.root()).unwrap().children[0];
        let outer = tree.get(scope).unwrap().children[0];
        let groups = tree.get(outer).unwrap().children.clone();
        let ids: Vec<_> = groups
            .iter()
            .flat_map(|&group| tree.get(group).unwrap().children.clone())
            .collect();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        assert_eq!(app.focus_order(), ids);

        let rect = |app: &WgpuApp, id| app.layouts.iter().find(|l| l.node == id).unwrap().rect;
        let mut order = ids.clone();
        if direction == Rtl {
            order.reverse();
        }
        let gaps: Vec<_> = order
            .windows(2)
            .map(|pair| rect(&app, pair[1]).origin.x - rect(&app, pair[0]).width_end())
            .collect();
        assert_eq!(gaps, [8.0, 0.0, 8.0], "{direction:?}");

        let hits = app.hit_test_entries();
        for (at, &id) in order.iter().enumerate() {
            let own = rect(&app, id);
            for x in [own.origin.x + 0.5, own.center().x, own.width_end() - 0.5] {
                let hit = hit_test(hits, Point::new(x, own.center().y)).unwrap();
                assert_eq!(hit.node, id, "{direction:?} {at} {x}");
            }
            let corners = hits
                .iter()
                .find(|h| h.node == id && h.rect == own)
                .unwrap()
                .corner_radii;
            // Only the two middle controls share an edge.
            assert_eq!(corners.top_left > 0.0, at != 2, "{direction:?} {at}");
            assert_eq!(corners.top_right > 0.0, at != 1, "{direction:?} {at}");
        }

        // The focused control's group is painted over the later ones.
        let painted = |app: &WgpuApp, id| {
            let own = rect(app, id);
            app.scene
                .primitives
                .iter()
                .rposition(|primitive| {
                    matches!(primitive, crate::Primitive::Quad(quad)
                        if quad.rect.width_end() == own.width_end()
                            && quad.rect.origin.y == own.origin.y)
                })
                .unwrap()
        };
        assert!(painted(&app, ids[0]) < painted(&app, ids[3]));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(ids[0]));
        app.update_frame();
        assert!(painted(&app, ids[0]) > painted(&app, ids[3]));
    }
}

#[test]
fn only_an_outer_group_limits_a_touch_target_and_only_along_its_axis() {
    use mikui_core::components::{ButtonSize, View};
    use mikui_runtime::view_geometry::ViewGeometry;

    let button = || Button::new("a").size(ButtonSize::IconXs).on_press(|| {});
    // The bounds of everything that hits the first Button.
    let reach = |ui: View, gap: Option<u32>, wrap: bool| {
        let core = Mikui::new().child(ui);
        let tree = core.tree();
        let outer = tree.get(tree.root()).unwrap().children[0];
        let mut id = outer;
        while let Some(&child) = tree.get(id).unwrap().children.first() {
            id = child;
        }
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        if wrap {
            let geometry = ViewGeometry {
                gap,
                ..Default::default()
            };
            app.core
                .as_ref()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .set_presentation(outer, geometry);
        }
        assert!(app.update_frame());
        let rects: Vec<_> = app
            .hit_test_entries()
            .iter()
            .filter(|h| h.node == id)
            .map(|h| h.rect)
            .collect();
        let edge = |of: fn(&crate::Rect) -> f32, pick: fn(f32, f32) -> f32| {
            rects.iter().map(of).reduce(pick).unwrap()
        };
        [
            edge(|r| r.width_end(), f32::max) - edge(|r| r.origin.x, f32::min),
            edge(|r| r.height_end(), f32::max) - edge(|r| r.origin.y, f32::min),
        ]
    };
    let flat = || View::new().child(ButtonGroup::new().child(button()));
    assert_eq!(reach(flat(), Some(0), true), reach(flat(), None, false));

    let nested = |axis| {
        View::new().child(
            ButtonGroup::new()
                .orientation(axis)
                .child(ButtonGroup::new().child(button()))
                .child(ButtonGroup::new().child(button())),
        )
    };
    let free = reach(flat(), None, false);
    let across = reach(nested(ButtonGroupOrientation::Horizontal), None, false);
    let down = reach(nested(ButtonGroupOrientation::Vertical), None, false);
    assert_eq!(across, [40.0, free[1]]);
    assert_eq!(down, [free[0], 40.0]);
}

#[test]
fn a_vertical_group_of_groups_joins_and_hits_inside_each_group() {
    let button = |label: &str| {
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .on_press(|| {})
    };
    let core = Mikui::new().child(
        ButtonGroup::new()
            .orientation(ButtonGroupOrientation::Vertical)
            .child(ButtonGroup::new().child(button("a")))
            .child(
                ButtonGroup::new()
                    .orientation(ButtonGroupOrientation::Vertical)
                    .child(button("b"))
                    .child(button("c")),
            ),
    );
    let tree = core.tree();
    let outer = tree.get(tree.root()).unwrap().children[0];
    let ids: Vec<_> = tree
        .get(outer)
        .unwrap()
        .children
        .iter()
        .flat_map(|&group| tree.get(group).unwrap().children.clone())
        .collect();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    assert_eq!(app.focus_order(), ids);
    let rects: Vec<_> = ids
        .iter()
        .map(|&id| app.layouts.iter().find(|l| l.node == id).unwrap().rect)
        .collect();
    assert_eq!(rects[1].origin.y - rects[0].height_end(), 8.0);
    assert_eq!(rects[2].origin.y, rects[1].height_end());
    for (at, (&id, rect)) in ids.iter().zip(&rects).enumerate() {
        let hits = app.hit_test_entries();
        for y in [
            rect.origin.y + 0.5,
            rect.center().y,
            rect.height_end() - 0.5,
        ] {
            let hit = hit_test(hits, Point::new(rect.center().x, y)).unwrap();
            assert_eq!(hit.node, id, "{at} {y}");
        }
        let corners = hits
            .iter()
            .find(|h| h.node == id && h.rect == *rect)
            .unwrap()
            .corner_radii;
        assert_eq!(corners.top_left > 0.0, at != 2, "{at}");
        assert_eq!(corners.bottom_left > 0.0, at != 1, "{at}");
    }
}

/// The boxes of the Buttons of a group and where their labels start in them.
fn segments(
    group: ButtonGroup,
    direction: mikui_runtime::Direction,
) -> Vec<(crate::Rect, Option<f32>)> {
    let core = Mikui::new().child(
        mikui_core::components::View::new()
            .direction(direction)
            .class("flex")
            .child(group),
    );
    let ids: Vec<_> = core
        .tree()
        .nodes()
        .filter(|node| matches!(node.kind, NodeKind::Button(_)))
        .map(|node| node.id)
        .collect();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    let mut found: Vec<_> = ids
        .iter()
        .filter_map(|&id| app.layouts.iter().find(|l| l.node == id))
        .map(|layout| (layout.rect, None))
        .collect();
    for (rect, label) in &mut found {
        *label = app.scene.primitives.iter().find_map(|primitive| {
            let crate::Primitive::Text(text) = primitive else {
                return None;
            };
            let (at, end) = (text.rect.center(), (rect.width_end(), rect.height_end()));
            (at.x > rect.origin.x && at.x < end.0 && at.y > rect.origin.y && at.y < end.1)
                .then(|| text.rect.center().x - rect.center().x)
        });
    }
    found
}

#[test]
fn a_segment_gives_up_the_width_of_the_border_it_does_not_have() {
    use mikui_core::components::ButtonSize;
    use mikui_runtime::Direction::{Ltr, Rtl};

    let text = || {
        Button::new("Same")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Default)
    };
    let icon = || Button::new("i").size(ButtonSize::Icon);
    let group = || ButtonGroup::new().child(text()).child(text()).child(icon());
    for (direction, side) in [(Ltr, -1.0), (Rtl, 1.0)] {
        let found = segments(group(), direction);
        let [(first, a), (second, b), (third, c)] = found[..] else {
            panic!("{found:?}")
        };
        assert_eq!(second.size.width, first.size.width - 1.0);
        assert_eq!(third.size.width, third.size.height);
        // The content sits half a border toward the side without one.
        assert_eq!(a.unwrap(), 0.0);
        assert!(
            (b.unwrap() - side * 0.5).abs() < 1e-3,
            "{direction:?} {b:?}"
        );
        assert!(
            (c.unwrap() - side * 0.5).abs() < 1e-3,
            "{direction:?} {c:?}"
        );
    }
    // Which one is first follows what is shown.
    let found = segments(
        ButtonGroup::new()
            .child(text().class("hidden"))
            .child(text())
            .child(text()),
        Ltr,
    );
    let shown: Vec<_> = found.iter().filter(|(r, _)| r.size.width > 0.0).collect();
    assert_eq!(shown[1].0.size.width, shown[0].0.size.width - 1.0);
}

#[test]
fn a_vertical_group_moves_the_content_and_keeps_the_heights() {
    use mikui_core::components::ButtonSize;

    let button = || Button::new("Same").size(ButtonSize::Default);
    let found = segments(
        ButtonGroup::new()
            .orientation(ButtonGroupOrientation::Vertical)
            .child(button())
            .child(button()),
        mikui_runtime::Direction::Ltr,
    );
    assert_eq!(found[0].0.size, found[1].0.size);
    assert_eq!(found[1].1.unwrap(), 0.0);
}

#[test]
fn a_text_input_and_a_popups_trigger_join_as_buttons_do() {
    use mikui_core::components::{ButtonSize, DropdownMenu, TextField};

    let button = || Button::new("Go").size(ButtonSize::Default);
    let alone = width_of(ButtonGroup::new().child(button()));
    let popup = width_of(
        ButtonGroup::new()
            .child(button())
            .child(DropdownMenu::new(button())),
    );
    assert_eq!(popup, 2.0 * alone - 1.0);
    let search = || TextField::new("query");
    let field = width_of(ButtonGroup::new().input(search()));
    let joined = width_of(ButtonGroup::new().child(button()).input(search()));
    assert_eq!(joined, alone + field - 1.0);
}

/// The natural width of a group.
fn width_of(group: impl mikui_core::components::Component + 'static) -> f32 {
    let core = Mikui::new().child(
        mikui_core::components::View::new()
            .class("flex")
            .child(group),
    );
    let row = core.tree().get(core.tree().root()).unwrap().children[0];
    let outer = core.tree().get(row).unwrap().children[0];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    let found = app.layouts.iter().find(|l| l.node == outer).unwrap();
    found.rect.size.width
}

/// What is painted for a group of three whose member `at` is a menu's trigger
/// or, without `menu`, the same Button. `focus` is the member the Tab key
/// reaches.
fn painted(
    case: (
        ButtonGroupOrientation,
        mikui_runtime::Direction,
        Option<mikui_core::components::ButtonSize>,
        usize,
    ),
    menu: bool,
    at: usize,
    focus: Option<usize>,
) -> Vec<String> {
    use mikui_core::components::{DropdownMenu, View};

    let (orientation, direction, size, _) = case;
    let mut group = ButtonGroup::new().orientation(orientation);
    for i in 0..3 {
        // The other members are wider than the trigger.
        let label = if i == at { "Go" } else { "A longer label" };
        let mut button = Button::new(label).variant(ButtonVariant::Outline);
        if let Some(size) = size {
            button = button.size(size);
        }
        group = if menu && i == at {
            group.child(DropdownMenu::new(button))
        } else {
            group.child(button.on_press(|| {}))
        };
    }
    let core = Mikui::new().child(
        View::new()
            .direction(direction)
            .class("flex flex-col items-start")
            .child(group),
    );
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    for _ in 0..focus.map_or(0, |i| i + 1) {
        assert!(app.apply_tab_press(false));
    }
    app.update_frame();
    let hits = app.hit_test_entries().iter();
    hits.map(|hit| format!("{:?} {:?}", hit.rect, hit.corner_radii))
        .chain(
            app.scene
                .primitives
                .iter()
                .filter(|primitive| matches!(primitive, crate::Primitive::Quad(_)))
                .map(|primitive| format!("{primitive:?}")),
        )
        .collect()
}

#[test]
fn a_menus_trigger_is_painted_and_hit_as_a_button_in_every_place() {
    use mikui_runtime::Direction::{Ltr, Rtl};

    for orientation in [
        ButtonGroupOrientation::Horizontal,
        ButtonGroupOrientation::Vertical,
    ] {
        for direction in [Ltr, Rtl] {
            use mikui_core::components::ButtonSize::{Default, Icon};
            for size in [None, Some(Default), Some(Icon)] {
                for at in 0..3 {
                    let case = (orientation, direction, size, at);
                    // Focus on the trigger raises it, on a neighbour that one.
                    for focus in [None, Some(at), Some((at + 1) % 3)] {
                        assert_eq!(
                            painted(case, true, at, focus),
                            painted(case, false, at, focus),
                            "{orientation:?} {direction:?} {size:?} at={at} focus={focus:?}"
                        );
                    }
                }
            }
        }
    }
}
