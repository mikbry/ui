//! The window's interaction state across rebuilds and tree replacement.

use super::*;
use crate::platform::{KeyCode, PhysicalKey};
use crate::scene::Primitive;
use crate::types::Point;
use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea, Text as CoreText, View};

const ENTER: PhysicalKey = PhysicalKey::Code(KeyCode::Enter);

struct Fixture {
    core: CoreMikui,
    presses: Rc<Cell<u32>>,
}

/// Two calls give trees with equal ids and revisions that differ in one text.
fn fixture(tag: &str, area_class: &str) -> Fixture {
    let presses = Rc::new(Cell::new(0));
    let count = presses.clone();
    let mut rows = View::new();
    for row in 0..8 {
        rows = rows.child(CoreText::new(format!("row {row}")));
    }
    let core = CoreMikui::new().child(
        View::new()
            .child(CoreText::new(tag))
            .child(Button::new("Go").on_press(move || count.set(count.get() + 1)))
            .child(ScrollArea::new().class(area_class).child(rows)),
    );
    Fixture { core, presses }
}

struct Ids {
    button: NodeId,
    area: NodeId,
}

fn mounted(core: CoreMikui) -> (WgpuApp, Ids) {
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    let ids = Ids {
        button: app.hit_tests[0].node,
        area: app.scroll_areas[0].0,
    };
    (app, ids)
}

fn replace(app: &WgpuApp, mut next: CoreMikui) {
    let core = app.core().unwrap();
    // Focus changes bump the old tree's epoch; match it.
    while next.tree().epoch() < core.borrow().tree().epoch() {
        next.tree_mut().mark_dirty();
    }
    {
        let old = core.borrow();
        let (old, new) = (old.tree(), next.tree());
        let ids = |tree: &mikui_runtime::AppTree| tree.nodes().map(|n| n.id).collect::<Vec<_>>();
        assert_eq!(ids(old), ids(new));
        assert_eq!(
            old.subtree_revision(old.root()),
            new.subtree_revision(new.root())
        );
        assert_eq!(old.epoch(), new.epoch());
    }
    *core.borrow_mut() = next;
}

fn button_center(app: &WgpuApp, id: NodeId) -> Point {
    let rect = app.hit_tests.iter().find(|h| h.node == id).unwrap().rect;
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

fn point_at(app: &mut WgpuApp, point: Point) {
    let scale = app.cursor_scale_factor();
    app.pointer
        .update_cursor_raw(point.x as f64 * scale, point.y as f64 * scale);
}

fn painted_text(app: &WgpuApp) -> Vec<String> {
    app.scene()
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::Text(text) => Some(text.content.to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_rebuild_keeps_live_state_and_drops_it_with_the_node() {
    let (mut app, ids) = mounted(fixture("old", "h-16").core);
    assert!(app.focus_node(ids.button));
    assert!(app.scroll_area_by(ids.area, 30.0));
    app.core().unwrap().borrow_mut().tree_mut().mark_dirty();
    assert!(app.update_frame());
    assert_eq!(app.interaction.focused_node, Some(ids.button));
    assert_eq!(app.interaction.scroll_offsets[&ids.area], 30.0);

    {
        let core = app.core().unwrap();
        let mut core = core.borrow_mut();
        core.tree_mut().remove_node(ids.button).unwrap();
        core.tree_mut().remove_node(ids.area).unwrap();
    }
    assert!(app.update_frame());
    assert_eq!(app.interaction.focused_node, None);
    assert!(app.interaction.scroll_offsets.is_empty());
}

#[test]
fn a_replaced_tree_takes_no_state_from_the_old_one() {
    let (mut app, ids) = mounted(fixture("old", "h-16").core);
    assert!(app.focus_node(ids.button));
    assert!(app.scroll_area_by(ids.area, 30.0));
    app.rebuild_scene_from_tree();
    let center = button_center(&app, ids.button);
    point_at(&mut app, center);
    app.update_hovered_node();
    app.interaction.hovered_node = Some(ids.button);
    app.handle_mouse_press(center, std::time::Instant::now());
    app.route_activation_key(ENTER, true, false, false);
    assert_eq!(app.pointer.armed(), Some(ids.button));
    assert!(app.key_pressed_button.is_some());
    point_at(&mut app, Point::new(1000.0, 700.0));

    replace(&app, fixture("new", "h-16").core);
    app.rebuild_scene_from_tree();

    assert_eq!(app.interaction.focused_node, None);
    assert_eq!(app.interaction.hovered_node, None);
    assert_eq!(app.interaction.scroll_offsets.get(&ids.area), Some(&0.0));
    assert_eq!(app.pointer.armed(), None);
    assert_eq!(app.armed_node, None);
    assert!(app.key_pressed_button.is_none());
}

#[test]
fn a_replaced_tree_is_painted_and_not_replayed_from_the_cache() {
    // Nothing focused or hovered: that would flush the cache by itself.
    let (mut app, _) = mounted(fixture("old", "h-16").core);
    assert!(painted_text(&app).contains(&"old".to_owned()));

    replace(&app, fixture("new", "h-16").core);
    app.rebuild_scene_from_tree();

    let text = painted_text(&app);
    assert!(text.contains(&"new".to_owned()), "{text:?}");
    assert!(!text.contains(&"old".to_owned()), "{text:?}");
}

#[test]
fn input_before_the_rebuild_does_not_act_on_an_old_id() {
    // A pointer press held across the replacement.
    let (mut app, ids) = mounted(fixture("old", "h-16").core);
    let center = button_center(&app, ids.button);
    point_at(&mut app, center);
    app.handle_mouse_press(center, std::time::Instant::now());
    let next = fixture("new", "h-16");
    replace(&app, next.core);
    app.handle_mouse_release(center);
    assert_eq!(next.presses.get(), 0);

    // A whole click at the old rect.
    let (mut app, ids) = mounted(fixture("old", "h-16").core);
    let center = button_center(&app, ids.button);
    point_at(&mut app, center);
    let next = fixture("new", "h-16");
    replace(&app, next.core);
    app.handle_mouse_press(center, std::time::Instant::now());
    app.handle_mouse_release(center);
    assert_eq!(next.presses.get(), 0);
    assert_eq!(app.interaction.focused_node, None);

    // A key held across the replacement.
    let (mut app, ids) = mounted(fixture("old", "h-16").core);
    assert!(app.focus_node(ids.button));
    app.route_activation_key(ENTER, true, false, false);
    assert!(app.key_pressed_button.is_some());
    let next = fixture("new", "h-16");
    replace(&app, next.core);
    app.route_activation_key(ENTER, false, false, false);
    assert_eq!(next.presses.get(), 0);

    // A frame is due although nothing else asked for one.
    assert!(app.redraw_requested);
    assert!(app.update_frame());
}

#[test]
fn focused_node_answers_nothing_for_a_replaced_tree() {
    let (mut app, ids) = mounted(fixture("old", "h-16").core);
    assert!(app.focus_node(ids.button));
    replace(&app, fixture("new", "h-16").core);
    assert_eq!(app.focused_node(), None);
}

#[test]
fn two_windows_hold_independent_focus_and_scroll() {
    let (mut first, ids) = mounted(fixture("one", "h-16").core);
    let (mut second, other) = mounted(fixture("two", "h-16").core);
    assert_eq!(ids.button, other.button);
    assert_eq!(ids.area, other.area);

    assert!(first.focus_node(ids.button));
    assert!(first.scroll_area_by(ids.area, 30.0));
    second.rebuild_scene_from_tree();
    assert_eq!(second.focused_node(), None);
    assert_eq!(second.interaction.scroll_offsets[&other.area], 0.0);

    assert!(second.scroll_area_by(other.area, 10.0));
    first.rebuild_scene_from_tree();
    assert_eq!(first.focused_node(), Some(ids.button));
    assert_eq!(first.interaction.scroll_offsets[&ids.area], 30.0);
    assert_eq!(second.interaction.scroll_offsets[&other.area], 10.0);
}

#[test]
fn an_area_hidden_by_a_breakpoint_keeps_its_offset() {
    let (mut app, ids) = mounted(fixture("old", "hidden md:flex h-16").core);
    assert!(app.scroll_area_by(ids.area, 30.0));
    app.rebuild_scene_from_tree();

    app.set_surface_size(400, 600, 1.0);
    assert!(app.update_frame());
    assert_eq!(app.interaction.scroll_offsets[&ids.area], 30.0);

    app.set_surface_size(1280, 720, 1.0);
    assert!(app.update_frame());
    assert_eq!(app.interaction.scroll_offsets[&ids.area], 30.0);
}
