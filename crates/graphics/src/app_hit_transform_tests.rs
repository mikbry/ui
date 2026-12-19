//! #1205: hit testing follows the node transforms paint applies.

use super::*;
use crate::pointer::hit_test;
use crate::types::{Affine2, CornerRadii, Point, Rect, Size};
use crate::walker::{HitTestEntry, WalkCache};
use mikui_core::components::{Button, Mikui, View};
use std::cell::Cell;
use std::time::Instant;

fn app_for(core: Mikui) -> WgpuApp {
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.rebuild_scene_from_tree();
    app
}

fn set_scale(app: &WgpuApp, id: NodeId, scale: f32) {
    assert!(app
        .core
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_scale(id, scale));
}

fn set_rotation(app: &WgpuApp, id: NodeId, rotation: f32) {
    assert!(app
        .core
        .as_ref()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_rotation(id, rotation));
}

fn rect_of(app: &WgpuApp, id: NodeId) -> Rect {
    app.hit_tests
        .iter()
        .find(|h| h.node == id)
        .expect("node must be hit-testable")
        .rect
}

fn layout_of(app: &WgpuApp, id: NodeId) -> Rect {
    app.layouts
        .iter()
        .find(|l| l.node == id)
        .expect("node must have a layout")
        .rect
}

fn hit_node(app: &WgpuApp, p: Point) -> Option<NodeId> {
    hit_test(&app.hit_tests, p).map(|h| h.node)
}

fn contains(r: Rect, p: Point) -> bool {
    p.x >= r.origin.x && p.x <= r.width_end() && p.y >= r.origin.y && p.y <= r.height_end()
}

fn offset(p: Point, dx: f32, dy: f32) -> Point {
    Point::new(p.x + dx, p.y + dy)
}

/// A label long enough that the button is several times wider than tall
/// under every text system (the bitmap fallback lays text out narrower than
/// slug), so the rotated-end points below clear the layout box.
const WIDE_LABEL: &str = "Delete this item permanently";

/// One button under the root, with its node id.
fn single_button() -> (WgpuApp, NodeId) {
    let core = Mikui::new().child(Button::new(WIDE_LABEL).on_press(|| {}));
    let app = app_for(core);
    let id = app.hit_tests[0].node;
    (app, id)
}

#[test]
fn scaled_down_button_is_hit_only_inside_its_painted_box() {
    let (mut app, id) = single_button();
    let r = rect_of(&app, id);
    let c = r.center();
    set_scale(&app, id, 0.5);
    app.rebuild_scene_from_tree();
    assert_eq!(hit_node(&app, c), Some(id), "centre stays painted");
    let corner = offset(r.origin, 3.0, 3.0);
    assert_eq!(
        hit_node(&app, corner),
        None,
        "the layout corner is no longer painted"
    );
    let inside_painted = offset(c, r.size.width * 0.2, 0.0);
    assert_eq!(hit_node(&app, inside_painted), Some(id));
    let outside_painted = offset(c, r.size.width * 0.3, 0.0);
    assert_eq!(hit_node(&app, outside_painted), None);
}

#[test]
fn scaled_up_button_is_hit_outside_its_layout_box() {
    let (mut app, id) = single_button();
    let r = rect_of(&app, id);
    let c = r.center();
    set_scale(&app, id, 2.0);
    app.rebuild_scene_from_tree();
    let beyond = offset(c, r.size.width * 0.75, 0.0);
    assert!(!contains(r, beyond), "precondition: outside the layout box");
    assert_eq!(hit_node(&app, beyond), Some(id));
    let too_far = offset(c, r.size.width * 1.1, 0.0);
    assert_eq!(hit_node(&app, too_far), None);
}

#[test]
fn rotated_button_is_hit_where_it_is_painted() {
    let (mut app, id) = single_button();
    let r = rect_of(&app, id);
    let c = r.center();
    let angle = std::f32::consts::FRAC_PI_3;
    set_rotation(&app, id, angle);
    app.rebuild_scene_from_tree();
    let (sin, cos) = angle.sin_cos();
    let along = r.size.width * 0.5 - 6.0;
    // Far enough along the rotated long axis to clear the layout box and
    // the sliver entries the button keeps around it.
    let painted = offset(c, along * cos, along * sin);
    assert!(
        painted.y > r.height_end() + 6.0,
        "precondition: below the layout box"
    );
    assert_eq!(hit_node(&app, painted), Some(id));
    // The same end of the layout box, unrotated: inside the layout box and
    // outside the rotated shape.
    let layout_end = offset(c, along, 0.0);
    assert!(contains(r, layout_end));
    assert_eq!(hit_node(&app, layout_end), None);
    assert_eq!(hit_node(&app, c), Some(id));
}

/// A view of two stacked buttons, transformed around its own centre, moves
/// each child away from its layout box.
fn stacked_pair() -> (WgpuApp, NodeId, NodeId, NodeId) {
    let core = Mikui::new().child(
        View::new()
            .child(Button::new("First button").on_press(|| {}))
            .child(Button::new("Second button").on_press(|| {})),
    );
    let app = app_for(core);
    let (view, first, second) = {
        let core = app.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let view = tree.get(tree.root()).unwrap().children[0];
        let kids = tree.get(view).unwrap().children.clone();
        (view, kids[0], kids[1])
    };
    (app, view, first, second)
}

fn painted_center(app: &WgpuApp, view: NodeId, child: NodeId, rotation: f32, scale: f32) -> Point {
    let pivot = layout_of(app, view).center();
    Affine2::around_pivot(pivot, rotation, scale).apply(rect_of(app, child).center())
}

#[test]
fn button_moved_by_scaled_ancestor_is_hit_at_its_painted_position() {
    let (mut app, view, first, second) = stacked_pair();
    let layout_corner = offset(rect_of(&app, first).origin, 2.0, 2.0);
    let before = rect_of(&app, first).center();
    set_scale(&app, view, 0.5);
    app.rebuild_scene_from_tree();
    let painted = painted_center(&app, view, first, 0.0, 0.5);
    assert!((painted.y - before.y).abs() > 5.0, "the child really moved");
    assert_eq!(hit_node(&app, painted), Some(first));
    assert_eq!(hit_node(&app, layout_corner), None);
    let painted_second = painted_center(&app, view, second, 0.0, 0.5);
    assert_eq!(hit_node(&app, painted_second), Some(second));
}

#[test]
fn button_moved_by_rotated_ancestor_is_hit_at_its_painted_position() {
    let (mut app, view, first, second) = stacked_pair();
    let layout_corner = offset(rect_of(&app, first).origin, 2.0, 2.0);
    let angle = std::f32::consts::FRAC_PI_2;
    set_rotation(&app, view, angle);
    app.rebuild_scene_from_tree();
    let p1 = painted_center(&app, view, first, angle, 1.0);
    let p2 = painted_center(&app, view, second, angle, 1.0);
    assert_eq!(hit_node(&app, p1), Some(first));
    assert_eq!(hit_node(&app, p2), Some(second));
    assert_ne!(hit_node(&app, layout_corner), Some(first));
}

#[test]
fn nested_ancestor_and_child_transforms_compose() {
    let (mut app, view, first, _second) = stacked_pair();
    set_scale(&app, view, 0.5);
    set_scale(&app, first, 0.5);
    app.rebuild_scene_from_tree();
    let pivot = layout_of(&app, view).center();
    let r = rect_of(&app, first);
    let inner = Affine2::around_pivot(r.center(), 0.0, 0.5);
    let outer = Affine2::around_pivot(pivot, 0.0, 0.5);
    let both = outer.compose(&inner);
    let center = both.apply(r.center());
    assert_eq!(hit_node(&app, center), Some(first));
    // The corner of the half-scaled box, painted under both scopes: just
    // inside hits, just outside does not.
    let half_w = r.size.width * 0.25 * 0.5;
    let inside = offset(center, half_w - 2.0, 0.0);
    let outside = offset(center, half_w + 6.0, 0.0);
    assert_eq!(hit_node(&app, inside), Some(first));
    assert_ne!(hit_node(&app, outside), Some(first));
    // Applying only the ancestor (what a missing child scope would give)
    // lands on the unscaled child's far edge, which is not painted.
    let ancestor_only = offset(outer.apply(r.center()), r.size.width * 0.5 * 0.5 - 2.0, 0.0);
    assert_ne!(hit_node(&app, ancestor_only), Some(first));
}

fn entry(node: u32, rect: Rect, transform: Option<Affine2>) -> HitTestEntry {
    HitTestEntry {
        node: NodeId::from_raw(node, 0),
        rect,
        action: None,
        disabled: false,
        corner_radii: CornerRadii::all(0.0),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform,
    }
}

#[test]
fn zero_scale_entry_is_never_hit_and_does_not_block_entries_beneath() {
    let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 40.0));
    let beneath = entry(1, rect, None);
    let zero = entry(
        2,
        rect,
        Some(Affine2::around_pivot(rect.center(), 0.0, 0.0)),
    );
    let hits = [beneath, zero];
    let p = Point::new(50.0, 20.0);
    assert_eq!(
        hit_test(&hits, p).map(|h| h.node),
        Some(NodeId::from_raw(1, 0))
    );
}

#[test]
fn zero_scale_ancestor_makes_every_descendant_unhittable() {
    let (mut app, view, first, second) = stacked_pair();
    let p1 = rect_of(&app, first).center();
    let p2 = rect_of(&app, second).center();
    set_scale(&app, view, 0.0);
    app.rebuild_scene_from_tree();
    assert_eq!(hit_node(&app, p1), None);
    assert_eq!(hit_node(&app, p2), None);
}

#[test]
fn affine_inverse_round_trips() {
    let t = Affine2::around_pivot(Point::new(30.0, 12.0), 0.7, 1.8);
    let inv = t.inverse().expect("invertible");
    for p in [
        Point::new(0.0, 0.0),
        Point::new(55.0, -4.0),
        Point::new(-9.0, 80.0),
    ] {
        let q = inv.apply(t.apply(p));
        assert!(
            (q.x - p.x).abs() < 1e-3 && (q.y - p.y).abs() < 1e-3,
            "{p:?} -> {q:?}"
        );
        let r = t.apply(inv.apply(p));
        assert!((r.x - p.x).abs() < 1e-3 && (r.y - p.y).abs() < 1e-3);
    }
    let composed = t.compose(&Affine2::around_pivot(Point::new(4.0, 4.0), -0.3, 0.5));
    let back = composed
        .inverse()
        .unwrap()
        .apply(composed.apply(Point::new(7.0, 9.0)));
    assert!((back.x - 7.0).abs() < 1e-3 && (back.y - 9.0).abs() < 1e-3);
}

#[test]
fn affine_inverse_of_a_singular_transform_is_none() {
    assert!(Affine2::around_pivot(Point::new(5.0, 5.0), 0.4, 0.0)
        .inverse()
        .is_none());
    let mut nan = Affine2::IDENTITY;
    nan.tx = f32::NAN;
    assert!(nan.inverse().is_none());
    let mut inf = Affine2::IDENTITY;
    inf.a = f32::INFINITY;
    assert!(inf.inverse().is_none());
    assert_eq!(Affine2::IDENTITY.inverse(), Some(Affine2::IDENTITY));
}

fn nested_tree() -> (WgpuApp, NodeId, NodeId, NodeId) {
    let (mut app, view, first, second) = stacked_pair();
    set_scale(&app, view, 0.75);
    set_rotation(&app, first, 0.3);
    app.rebuild_scene_from_tree();
    (app, view, first, second)
}

#[test]
fn warm_rebuilds_match_cold_rebuild_and_never_double_compose() {
    let (mut app, view, first, _second) = nested_tree();
    let baseline = app.hit_tests.clone();
    assert!(baseline.iter().all(|h| h.transform.is_some()));
    for _ in 0..3 {
        app.rebuild_scene_from_tree();
        assert_eq!(app.hit_tests, baseline, "warm rebuild changed the entries");
    }
    app.walk_cache = WalkCache::new();
    app.rebuild_scene_from_tree();
    assert_eq!(app.hit_tests, baseline, "cold rebuild disagrees with warm");

    // The ancestor changes while the child's subtree is unchanged.
    set_scale(&app, view, 1.25);
    app.rebuild_scene_from_tree();
    let warm = app.hit_tests.clone();
    assert_ne!(warm, baseline);
    app.walk_cache = WalkCache::new();
    app.rebuild_scene_from_tree();
    assert_eq!(app.hit_tests, warm, "warm update used a stale transform");

    let pivot = layout_of(&app, view).center();
    let r = rect_of(&app, first);
    let expected = Affine2::around_pivot(pivot, 0.0, 1.25).compose(&Affine2::around_pivot(
        r.center(),
        0.3,
        1.0,
    ));
    let got = app
        .hit_tests
        .iter()
        .find(|h| h.node == first)
        .and_then(|h| h.transform)
        .unwrap();
    for (a, b) in [
        (got.a, expected.a),
        (got.b, expected.b),
        (got.c, expected.c),
        (got.d, expected.d),
        (got.tx, expected.tx),
        (got.ty, expected.ty),
    ] {
        assert!((a - b).abs() < 1e-3, "{got:?} vs {expected:?}");
    }
}

fn pressable(scale: f32, rotation: f32) -> (WgpuApp, NodeId, Rc<Cell<u32>>) {
    let presses = Rc::new(Cell::new(0));
    let counter = Rc::clone(&presses);
    let core = Mikui::new().child(Button::new(WIDE_LABEL).on_press(move || {
        counter.set(counter.get() + 1);
    }));
    let mut app = app_for(core);
    let id = app.hit_tests[0].node;
    if scale != 1.0 {
        set_scale(&app, id, scale);
    }
    if rotation != 0.0 {
        set_rotation(&app, id, rotation);
    }
    app.rebuild_scene_from_tree();
    (app, id, presses)
}

fn click(app: &mut WgpuApp, p: Point) {
    app.handle_mouse_press(p, Instant::now());
    app.handle_mouse_release(p);
}

#[test]
fn click_outside_layout_box_but_inside_scaled_shape_presses_once() {
    let (mut app, id, presses) = pressable(2.0, 0.0);
    let r = rect_of(&app, id);
    let p = offset(r.center(), r.size.width * 0.75, 0.0);
    assert!(!contains(r, p));
    click(&mut app, p);
    assert_eq!(presses.get(), 1);
}

#[test]
fn click_on_layout_corner_outside_scaled_shape_does_not_press() {
    let (mut app, id, presses) = pressable(0.5, 0.0);
    let r = rect_of(&app, id);
    click(&mut app, offset(r.origin, 3.0, 3.0));
    assert_eq!(presses.get(), 0);
    click(&mut app, r.center());
    assert_eq!(presses.get(), 1);
}

#[test]
fn click_inside_rotated_shape_presses_and_layout_end_does_not() {
    let angle = std::f32::consts::FRAC_PI_3;
    let (mut app, id, presses) = pressable(1.0, angle);
    let r = rect_of(&app, id);
    let (sin, cos) = angle.sin_cos();
    let along = r.size.width * 0.5 - 6.0;
    let p = offset(r.center(), along * cos, along * sin);
    assert!(
        p.y > r.height_end() + 6.0,
        "precondition: below the layout box"
    );
    click(&mut app, p);
    assert_eq!(presses.get(), 1);
    click(&mut app, offset(r.center(), along, 0.0));
    assert_eq!(presses.get(), 1, "a layout point outside the shape pressed");
}

#[test]
fn hover_and_cursor_follow_the_painted_shape() {
    let (app, id, _presses) = pressable(0.5, 0.0);
    let r = rect_of(&app, id);
    let corner = offset(r.origin, 3.0, 3.0);
    let tree_cursor = |app: &WgpuApp, p| {
        let core = app.core.as_ref().unwrap().borrow();
        crate::pointer::cursor_for_hit(core.tree(), &app.hit_tests, p)
    };
    assert_eq!(
        tree_cursor(&app, corner),
        crate::pointer::PointerCursor::Default
    );
    assert_eq!(
        tree_cursor(&app, r.center()),
        crate::pointer::PointerCursor::Pointer
    );
}
