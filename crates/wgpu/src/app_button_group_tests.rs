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
