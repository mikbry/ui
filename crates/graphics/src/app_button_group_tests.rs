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
            // Only the physical right button clips its leading outline.
            assert!(app.scene.primitives.iter().any(|primitive| {
                let crate::Primitive::Quad(quad) = primitive else {
                    return false;
                };
                let Some(stroke) = &quad.stroke else {
                    return false;
                };
                let offset = if id == right { stroke.width } else { 0.0 };
                stroke.width > 0.0
                    && quad.corner_radii == corners
                    && quad.rect.origin.x == rect.origin.x - offset
                    && quad.rect.width_end() == rect.width_end()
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
