//! Wheel and bars of the Scroll Area on both axes, through the app.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use mikui_core::components::{dialog, overlay};
use mikui_core::components::{
    Button, Dialog, Drawer, Mikui, Popover, ScrollArea, Text, TextField, View,
};
use mikui_runtime::view_geometry::Frameless;
use mikui_runtime::{Direction, NodeId, NodeKind};

use crate::app::{ScrollDrag, WgpuApp};
use crate::bridge::WgpuRendererRegistry;
use crate::components::{painted_scroll_bars, ScrollAreaRegions};
use crate::platform::{MouseScrollDelta, PhysicalPosition};
use crate::pointer::PointerCursor;
use crate::scroll_input::BarAxis;
use crate::types::{Point, Size};

fn app(core: Mikui) -> WgpuApp {
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(800.0, 600.0));
    app.rebuild_scene_from_tree();
    app
}

fn block(class: &str) -> View {
    View::new().class(format!("{class} shrink-0"))
}

fn area(class: &str) -> ScrollArea {
    ScrollArea::new()
        .class(format!("{class} shrink-0"))
        .horizontal_scrollbar()
}

/// The reference's area with both bars: a 190x286 viewport on 500x600.
fn both(direction: Direction) -> Mikui {
    Mikui::new().child(
        View::new()
            .direction(direction)
            .child(area("w-48 h-72").child(block("w-125 h-150"))),
    )
}

/// An outer area (190x286) that holds an inner one (126x94 on 256x192) over
/// a tall, wide block.
fn nested() -> Mikui {
    Mikui::new().child(
        area("w-48 h-72").child(
            View::new()
                .child(area("w-32 h-24").child(block("w-64 h-48")))
                .child(block("w-125 h-150")),
        ),
    )
}

/// Makes the `nth` area, in document order, a built-in panel's.
fn frameless(app: &mut WgpuApp, nth: usize) {
    let id = app.scroll_area_ids()[nth];
    let core = app.core.clone().unwrap();
    core.borrow_mut().tree_mut().set_presentation(id, Frameless);
    app.rebuild_scene_from_tree();
}

fn offsets(app: &WgpuApp, id: NodeId) -> (f32, f32) {
    let get = |map: &std::collections::HashMap<NodeId, f32>| map.get(&id).copied().unwrap_or(0.0);
    (
        get(&app.interaction.scroll_offsets_x),
        get(&app.interaction.scroll_offsets),
    )
}

fn max(app: &WgpuApp, id: NodeId) -> (f32, f32) {
    let size = app.scroll_viewports[&id].rect.size;
    (
        app.scroll_content_widths.get(&id).copied().unwrap_or(0.0) - size.width,
        app.scroll_content_lens[&id] - size.height,
    )
}

fn scroll(app: &mut WgpuApp, id: NodeId, x: f32, y: f32) {
    app.interaction.scroll_offsets_x.insert(id, x);
    app.interaction.scroll_offsets.insert(id, y);
    app.rebuild_scene_from_tree();
}

fn at(app: &mut WgpuApp, point: Point) -> Point {
    let scale = app.cursor_scale_factor();
    app.pointer
        .update_cursor_raw(point.x as f64 * scale, point.y as f64 * scale);
    app.pointer.cursor_logical(scale).unwrap()
}

fn send(app: &mut WgpuApp, point: Point, delta: MouseScrollDelta) -> bool {
    at(app, point);
    let changed = app.apply_wheel_to_scroll_area(delta);
    if changed {
        app.rebuild_scene_from_tree();
    }
    changed
}

/// A wheel that moves the view by `x` right and `y` down.
fn wheel(app: &mut WgpuApp, point: Point, x: f32, y: f32) -> bool {
    let scale = app.cursor_scale_factor();
    let delta = PhysicalPosition::new(-x as f64 * scale, -y as f64 * scale);
    send(app, point, MouseScrollDelta::PixelDelta(delta))
}

/// The painted bar of one axis, of the area painted first.
fn bar(app: &mut WgpuApp, axis: BarAxis) -> ScrollAreaRegions {
    painted_scroll_bars(|| app.rebuild_scene_from_tree())
        .into_iter()
        .find(|&(across, _)| across == (axis == BarAxis::Horizontal))
        .expect("the bar is painted")
        .1
}

fn center(app: &WgpuApp, id: NodeId) -> Point {
    app.scroll_viewports[&id].rect.center()
}

#[track_caller]
fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.6, "{actual} != {expected}");
}

#[test]
fn a_wheel_goes_up_from_the_innermost_area_that_can_still_move() {
    let mut app = app(nested());
    let [outer, inner] = app.scroll_area_ids()[..] else {
        panic!("two areas")
    };
    let point = center(&app, inner);
    let (inner_x, inner_y) = max(&app, inner);

    assert!(wheel(&mut app, point, 0.0, 10.0));
    assert_eq!(offsets(&app, inner), (0.0, 10.0));
    assert_eq!(offsets(&app, outer), (0.0, 0.0));

    // The inner area takes the whole delta, the last of it too.
    assert!(wheel(&mut app, point, 0.0, 500.0));
    assert_eq!(offsets(&app, inner).1, inner_y);
    assert_eq!(offsets(&app, outer), (0.0, 0.0));

    // Each axis on its own: `y` is at the edge, `x` is not.
    assert!(wheel(&mut app, point, 5.0, 10.0));
    assert_eq!(offsets(&app, inner), (5.0, inner_y));
    assert_eq!(offsets(&app, outer), (0.0, 10.0));

    // Less than half a pixel left is the edge.
    scroll(&mut app, outer, 0.0, 0.0);
    scroll(&mut app, inner, inner_x - 0.4, inner_y - 0.4);
    assert!(wheel(&mut app, point, 8.0, 8.0));
    assert_eq!(offsets(&app, outer), (8.0, 8.0));

    // Nobody left to move towards the start of the outer area.
    scroll(&mut app, outer, 0.0, 0.0);
    scroll(&mut app, inner, 0.0, 0.0);
    assert!(!wheel(&mut app, point, -8.0, -8.0));
}

#[test]
fn a_wheel_that_nobody_takes_on_its_larger_axis_drops_the_smaller_one() {
    let core = Mikui::new().child(area("w-48 h-72").child(block("w-125 h-12")));
    let mut app = app(core);
    let id = app.scroll_area_ids()[0];
    let point = center(&app, id);
    assert!(!wheel(&mut app, point, 1.0, 30.0));
    assert_eq!(offsets(&app, id), (0.0, 0.0));
    assert!(wheel(&mut app, point, 30.0, 1.0));
    assert_eq!(offsets(&app, id), (30.0, 0.0));
}

#[test]
fn an_area_scrolled_out_of_sight_takes_no_wheel_and_no_press() {
    // In a user's area, and in a scrolled built-in panel.
    for panel in [false, true] {
        let core = Mikui::new().child(
            View::new().child(block("h-24 w-48")).child(
                area("w-48 h-48").child(
                    View::new()
                        .child(area("w-32 h-24").child(block("w-64 h-48")))
                        .child(block("w-125 h-150")),
                ),
            ),
        );
        let mut app = app(core);
        if panel {
            frameless(&mut app, 0);
        }
        let [outer, inner] = app.scroll_area_ids()[..] else {
            panic!("two areas")
        };
        let track = bar(&mut app, BarAxis::Vertical).track_rect;
        let seen = app.scroll_viewports[&inner].rect;
        scroll(&mut app, outer, 0.0, 80.0);
        // The inner area's top, and its bar, are above the outer viewport now.
        let hidden = Point::new(track.center().x, seen.origin.y - 20.0);
        assert!(
            hidden.y > seen.origin.y - 80.0
                && hidden.y < app.scroll_viewports[&outer].rect.origin.y
        );
        assert!(!wheel(&mut app, hidden, 0.0, 10.0));
        let hidden = at(&mut app, hidden);
        assert!(!app.begin_scroll_thumb_drag(hidden));
        assert_eq!(offsets(&app, inner), (0.0, 0.0));
        assert_eq!(offsets(&app, outer), (0.0, 80.0));
    }
}

#[test]
fn a_built_in_panel_keeps_its_wheel_and_does_not_chain_out() {
    let mut app = app(nested());
    frameless(&mut app, 1);
    let [outer, inner] = app.scroll_area_ids()[..] else {
        panic!("two areas")
    };
    let point = center(&app, inner);
    let end = max(&app, inner).1;
    assert!(wheel(&mut app, point, 0.0, 500.0));
    wheel(&mut app, point, 0.0, 10.0);
    assert_eq!(offsets(&app, inner).1, end);
    assert_eq!(offsets(&app, outer), (0.0, 0.0));

    // No `x` reaches the area around it, and a mostly sideways wheel still
    // moves the panel.
    assert!(!wheel(&mut app, point, 40.0, 0.0));
    scroll(&mut app, inner, 0.0, 0.0);
    assert!(wheel(&mut app, point, 40.0, 10.0));
    assert_eq!(offsets(&app, inner), (0.0, 10.0));
    assert_eq!(offsets(&app, outer), (0.0, 0.0));

    // Shift leaves its `y` wheel alone.
    scroll(&mut app, inner, 0.0, 0.0);
    app.shift_held = true;
    assert!(wheel(&mut app, point, 0.0, 10.0));
    assert_eq!(offsets(&app, inner), (0.0, 10.0));
    assert_eq!(offsets(&app, outer), (0.0, 0.0));
}

#[test]
fn a_wheel_does_not_chain_out_of_a_popover() {
    let core = Mikui::new().child(
        area("w-96 h-72").child(
            View::new()
                .child(
                    Popover::new("Show", "Settings").child(area("w-32 h-24").child(block("h-48"))),
                )
                .child(block("w-125 h-150")),
        ),
    );
    let mut app = app(core);
    let page = app.scroll_area_ids()[0];
    let trigger = app.focus_order()[1];
    assert!(app.activate_popover(trigger));
    app.rebuild_scene_from_tree();
    // The panel is laid out while painting, so its area does not scroll. The
    // page behind must not take its wheel.
    let (_, rect) = *app
        .scroll_areas
        .iter()
        .find(|&&(id, _)| id != page)
        .expect("the panel's area");
    assert!(!wheel(&mut app, rect.center(), 0.0, 10.0));
    assert!(!wheel(&mut app, rect.center(), 40.0, 0.0));
    assert_eq!(offsets(&app, page), (0.0, 0.0));
}

#[test]
fn a_wheel_over_a_bar_scrolls_that_axis_only() {
    let mut app = app(both(Direction::Ltr));
    let id = app.scroll_area_ids()[0];
    let across = bar(&mut app, BarAxis::Horizontal).track_rect.center();
    let down = bar(&mut app, BarAxis::Vertical).track_rect.center();
    assert!(!wheel(&mut app, across, 0.0, 10.0));
    assert!(wheel(&mut app, across, 10.0, 0.0));
    assert_eq!(offsets(&app, id), (10.0, 0.0));
    assert!(!wheel(&mut app, down, 10.0, 0.0));
    assert!(wheel(&mut app, down, 0.0, 10.0));
    assert_eq!(offsets(&app, id), (10.0, 10.0));
}

#[test]
fn a_sideways_wheel_moves_as_the_screen_does() {
    for (direction, sign) in [(Direction::Ltr, 1.0), (Direction::Rtl, -1.0)] {
        let mut app = app(both(direction));
        app.ui_scale = 2.0;
        let id = app.scroll_area_ids()[0];
        let point = center(&app, id);
        scroll(&mut app, id, 100.0, 0.0);
        // winit's negative `x` shows what is further right.
        assert!(send(
            &mut app,
            point,
            MouseScrollDelta::LineDelta(-1.0, 0.0)
        ));
        assert_eq!(
            offsets(&app, id),
            (100.0 + sign * 20.0, 0.0),
            "{direction:?}"
        );
        let pixels = PhysicalPosition::new(-30.0, 0.0);
        assert!(send(&mut app, point, MouseScrollDelta::PixelDelta(pixels)));
        assert_eq!(
            offsets(&app, id),
            (100.0 + sign * 35.0, 0.0),
            "{direction:?}"
        );
        app.shift_held = true;
        assert!(send(
            &mut app,
            point,
            MouseScrollDelta::LineDelta(0.0, -1.0)
        ));
        assert_eq!(
            offsets(&app, id),
            (100.0 + sign * 55.0, 0.0),
            "{direction:?}"
        );
    }
}

#[test]
fn a_press_on_the_horizontal_thumb_does_not_drag_the_vertical_one() {
    let mut app = app(both(Direction::Ltr));
    let id = app.scroll_area_ids()[0];
    let thumb = bar(&mut app, BarAxis::Horizontal).thumb_rect.center();
    let press = at(&mut app, thumb);
    assert!(app.begin_scroll_thumb_drag(press));
    let to = at(&mut app, Point::new(thumb.x + 20.0, thumb.y + 20.0));
    assert!(app.update_scroll_thumb_drag(to));
    let (x, y) = offsets(&app, id);
    assert!(x > 0.0);
    assert_eq!(y, 0.0);
}

#[test]
fn with_a_popover_open_the_page_bar_takes_no_wheel_and_no_hover() {
    let content = (0..15)
        .fold(
            View::new().child(
                Popover::new("Show", "Settings")
                    .child(Button::new("Apply all pending changes to document").on_press(|| {})),
            ),
            |content, _| content.child(Text::new("Page content")),
        )
        .child(block("w-125 h-1"));
    let mut app = app(Mikui::new().child(ScrollArea::new().class("w-48 h-64").child(content)));
    let page = app.scroll_area_ids()[0];
    let track = bar(&mut app, BarAxis::Vertical).track_rect;
    let trigger = app.focus_order()[1];
    assert!(app.activate_popover(trigger));
    app.rebuild_scene_from_tree();
    let button = app.focused_node().unwrap();
    let panel = app
        .hit_tests
        .iter()
        .find(|hit| hit.node == button)
        .unwrap()
        .rect;
    let point = Point::new(track.center().x, panel.center().y);
    assert!(crate::types::rect_contains(panel, point), "{panel:?}");
    let cursor = at(&mut app, point);
    assert!(!app.bar_allowed(page, cursor));
    assert!(!app.on_scroll_bar(app.cursor_scale_factor()));

    // Beside the panel the bar takes nothing either, so a sideways wheel
    // there is the page's, not the bar's parent's.
    let beside = Point::new(track.center().x, track.height_end() - 4.0);
    assert!(!crate::types::rect_contains(panel, beside), "{panel:?}");
    assert!(wheel(&mut app, beside, 10.0, 0.0));
    assert_eq!(offsets(&app, page), (10.0, 0.0));
}

#[test]
fn a_press_on_a_bar_keeps_the_text_selection() {
    let core = Mikui::new()
        .child(
            View::new()
                .class("flex flex-col")
                .selectable(true)
                .child(Text::new("one two three")),
        )
        .child(area("w-48 h-72").child(block("w-125 h-150")));
    let mut app = app(core);
    let id = app
        .core
        .as_ref()
        .unwrap()
        .borrow()
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::Text(_)))
        .expect("a text")
        .id;
    let text = app.layouts.iter().find(|l| l.node == id).unwrap().rect;
    let from = at(&mut app, Point::new(text.origin.x + 1.0, text.center().y));
    app.handle_mouse_press(from, Instant::now());
    let to = at(&mut app, Point::new(text.origin.x + 40.0, text.center().y));
    app.drag_selectable_text(to);
    app.handle_mouse_release(to);
    let selected = |app: &WgpuApp| {
        let core = app.core.as_ref().unwrap().borrow();
        app.interaction.copied_text(core.tree())
    };
    let before = selected(&app);
    assert!(before.is_some(), "nothing was selected");

    let track = bar(&mut app, BarAxis::Vertical).track_rect.center();
    let press = at(&mut app, track);
    app.handle_mouse_press(press, Instant::now());
    let moved = at(&mut app, Point::new(track.x, track.y + 30.0));
    assert!(app.move_held_bar(moved));
    app.drag_selectable_text(moved);
    app.handle_mouse_release(moved);
    assert_eq!(selected(&app), before);
}

#[test]
fn a_bar_is_let_go_by_a_release_outside_a_dialog() {
    let core = Mikui::new()
        .child(Dialog::new("Open", "Edit").child(area("w-32 h-24").child(block("h-48"))));
    let trigger = core
        .tree()
        .nodes()
        .find(|node| dialog::is_dialog(core.tree(), node.id))
        .expect("a dialog")
        .id;
    let mut app = app(core);
    assert!(app.open_alert_dialog_if_trigger(trigger));
    app.rebuild_scene_from_tree();
    let thumb = bar(&mut app, BarAxis::Vertical).thumb_rect.center();
    let press = at(&mut app, thumb);
    app.handle_mouse_press(press, Instant::now());
    assert!(app.scroll_drag.is_some());
    let outside = at(&mut app, Point::new(2.0, 2.0));
    assert!(!app.mouse_input_allowed_given_open_alert_dialog(outside));
    app.handle_mouse_release(outside);
    assert!(app.scroll_drag.is_none());
}

#[test]
fn a_bar_that_a_drawer_has_scrolled_out_of_sight_takes_no_press() {
    let content = View::new()
        .child(area("w-32 h-24").child(block("h-48")))
        .child(block("h-150"));
    let core = Mikui::new().child(Drawer::new(Button::new("Open"), "Edit").child(content));
    let root = core.tree().get(core.tree().root()).unwrap().children[0];
    let (trigger, _) = overlay::parts(core.tree(), root).unwrap();
    let mut app = app(core);
    app.resize_scene_viewport(Size::new(800.0, 300.0));
    assert!(app.activate_overlay(trigger));
    app.rebuild_scene_from_tree();
    let ids = app.scroll_area_ids();
    let built_in = |app: &WgpuApp, id| {
        let core = app.core.as_ref().unwrap().borrow();
        core.tree().presentation::<Frameless>(id).is_some()
    };
    let panel = *ids
        .iter()
        .find(|&&id| {
            built_in(&app, id) && app.scroll_viewports.contains_key(&id) && max(&app, id).1 > 0.0
        })
        .unwrap_or_else(|| panic!("a panel that scrolls: {:?}", app.scroll_viewports));
    let inner = *ids
        .iter()
        .find(|&&id| !built_in(&app, id))
        .expect("the user's area");
    let track = bar(&mut app, BarAxis::Vertical).track_rect;
    let point = Point::new(track.center().x, track.origin.y + 4.0);
    let press = at(&mut app, point);
    assert!(app.begin_scroll_thumb_drag(press), "seen at first");
    app.end_scroll_thumb_drag();

    scroll(&mut app, inner, 0.0, 0.0);
    let top = app.scroll_viewports[&panel].rect.origin.y;
    scroll(&mut app, panel, 0.0, track.origin.y - top + 20.0);
    let moved = offsets(&app, panel).1;
    assert!(point.y - moved < top, "still in sight: {moved}");
    let hidden = at(&mut app, Point::new(point.x, point.y - moved));
    app.begin_scroll_thumb_drag(hidden);
    assert!(app.scroll_drag.as_ref().is_none_or(|(id, _)| *id != inner));
    assert_eq!(offsets(&app, inner), (0.0, 0.0));
}

#[test]
fn a_press_on_a_track_brings_the_thumb_there_and_drags_it() {
    for direction in [Direction::Ltr, Direction::Rtl] {
        for axis in [BarAxis::Vertical, BarAxis::Horizontal] {
            let case = format!("{direction:?} {axis:?}");
            let mut app = app(both(direction));
            let id = app.scroll_area_ids()[0];
            let (max_x, max_y) = max(&app, id);
            near(max_x, 310.0);
            near(max_y, 314.0);
            let mut drawn = bar(&mut app, axis);
            // The vertical thumb's size does not change once scrolled.
            let down = axis == BarAxis::Vertical;
            // The offset grows towards the screen's end, but for a
            // horizontal bar right to left.
            let sign = if !down && direction == Direction::Rtl {
                -1.0
            } else {
                1.0
            };
            let largest = if down { max_y } else { max_x };
            let offset = |app: &WgpuApp| {
                let (x, y) = offsets(app, id);
                if down {
                    y
                } else {
                    x
                }
            };
            let shifted = |point: Point, by: f32| {
                if down {
                    Point::new(point.x, point.y + by)
                } else {
                    Point::new(point.x + by, point.y)
                }
            };

            let middle = drawn.track_rect.center();
            let press = at(&mut app, middle);
            assert!(app.handle_mouse_press(press, Instant::now()), "{case}");
            near(offset(&app), largest * 0.5);
            let (x, y) = offsets(&app, id);
            assert_eq!(
                if down { x } else { y },
                0.0,
                "{case}: the other axis moved"
            );
            app.rebuild_scene_from_tree();
            drawn = bar(&mut app, axis);
            near(
                drawn.thumb_rect.center().x,
                if down {
                    drawn.thumb_rect.center().x
                } else {
                    middle.x
                },
            );
            near(
                drawn.thumb_rect.center().y,
                if down {
                    middle.y
                } else {
                    drawn.thumb_rect.center().y
                },
            );

            // The thumb stays under the pointer.
            let to = at(&mut app, shifted(middle, 20.0));
            assert!(app.move_held_bar(to), "{case}");
            let moved = bar(&mut app, axis).thumb_rect.center();
            near(moved.x, if down { moved.x } else { middle.x + 20.0 });
            near(moved.y, if down { middle.y + 20.0 } else { moved.y });
            assert!(sign * (offset(&app) - largest * 0.5) > 0.0, "{case}");

            for (by, end) in [(1000.0, largest), (-1000.0, 0.0)] {
                let to = at(&mut app, shifted(middle, sign * by));
                assert!(app.move_held_bar(to), "{case}");
                near(offset(&app), end);
            }
            app.handle_mouse_release(press);
            assert!(app.scroll_drag.is_none(), "{case}");
            app.rebuild_scene_from_tree();

            // A press on the thumb moves nothing until the pointer does.
            let thumb = bar(&mut app, axis).thumb_rect.center();
            let press = at(&mut app, thumb);
            let before = offset(&app);
            assert!(!app.handle_mouse_press(press, Instant::now()), "{case}");
            assert_eq!(offset(&app), before, "{case}");
            app.handle_mouse_release(press);
        }
    }
}

#[test]
fn of_two_bars_in_one_place_the_outer_one_takes_the_press() {
    let core = Mikui::new().child(
        area("w-48 h-24").child(
            View::new().child(
                ScrollArea::new()
                    .class("h-48 shrink-0")
                    .child(block("h-96")),
            ),
        ),
    );
    let mut app = app(core);
    let [outer, inner] = app.scroll_area_ids()[..] else {
        panic!("two areas")
    };
    let painted = painted_scroll_bars(|| app.rebuild_scene_from_tree());
    let [(_, under), (_, over)] = painted[..] else {
        panic!("two bars: {painted:?}")
    };
    let shared = Point::new(
        over.track_rect.center().x,
        over.track_rect.height_end() - 5.0,
    );
    assert!(
        crate::types::rect_contains(under.track_rect, shared),
        "{under:?}"
    );
    let press = at(&mut app, shared);
    assert!(app.handle_mouse_press(press, Instant::now()));
    assert!(offsets(&app, outer).1 > 0.0);
    assert_eq!(offsets(&app, inner), (0.0, 0.0));
}

/// A button as wide as the area, which its vertical bar lies over.
fn over_a_button(clicks: &Rc<Cell<usize>>) -> Mikui {
    let clicked = clicks.clone();
    Mikui::new().child(TextField::new("abc")).child(
        ScrollArea::new().class("w-48 h-24").child(
            View::new()
                .child(
                    Button::new("Apply")
                        .class("w-full h-20")
                        .on_press(move || clicked.set(clicked.get() + 1)),
                )
                .child(block("h-96")),
        ),
    )
}

#[test]
fn a_press_on_a_bar_reaches_nothing_below_it() {
    let clicks = Rc::new(Cell::new(0));
    let mut app = app(over_a_button(&clicks));
    let field = app.focus_order()[0];
    app.set_focused_node(Some(field));
    app.rebuild_scene_from_tree();
    let track = bar(&mut app, BarAxis::Vertical).track_rect;
    let on_bar = Point::new(track.center().x, track.origin.y + 8.0);
    let beside = Point::new(track.origin.x - 8.0, on_bar.y);

    at(&mut app, beside);
    assert!(app.update_hovered_node(), "the button hovers");
    let press = at(&mut app, on_bar);
    assert!(app.update_hovered_node());
    assert_eq!(app.interaction.hovered_node, None);
    app.update_cursor_icon();
    assert_eq!(app.current_cursor, PointerCursor::Default);

    app.handle_mouse_press(press, Instant::now());
    assert_eq!(app.focused_node(), Some(field));
    assert_eq!(app.pointer.armed(), None);
    // Nothing is hovered while the bar is held, wherever the pointer is.
    let away = at(&mut app, beside);
    assert!(app.move_held_bar(away));
    assert_eq!(app.interaction.hovered_node, None);
    app.handle_mouse_release(away);
    assert_eq!(clicks.get(), 0);
    assert_eq!(app.focused_node(), Some(field));
    assert!(app.interaction.hovered_node.is_some());
}

#[test]
fn a_held_bar_is_let_go_when_it_or_the_gesture_goes() {
    let held = |app: &mut WgpuApp| {
        let thumb = bar(app, BarAxis::Horizontal).thumb_rect.center();
        let press = at(app, thumb);
        app.handle_mouse_press(press, Instant::now());
        assert!(matches!(app.scroll_drag, Some((_, ScrollDrag::Bar { .. }))));
        press
    };
    type End = fn(&mut WgpuApp, NodeId);
    let ends: [(&str, End); 4] = [
        ("the area goes", |app, id| {
            app.core
                .clone()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .remove_node(id);
        }),
        ("its overflow goes", |app, id| {
            let core = app.core.clone().unwrap();
            let child = core.borrow().tree().get(id).unwrap().children[0];
            core.borrow_mut().tree_mut().remove_node(child);
        }),
        ("its bar goes", |app, id| {
            let core = app.core.clone().unwrap();
            core.borrow_mut().tree_mut().set_presentation(id, Frameless);
        }),
        ("the window loses the focus", |app, _| {
            app.cancel_window_input();
        }),
    ];
    for (case, end) in ends {
        let mut app = app(both(Direction::Ltr));
        let id = app.scroll_area_ids()[0];
        let press = held(&mut app);
        end(&mut app, id);
        app.rebuild_scene_from_tree();
        assert!(app.scroll_drag.is_none(), "{case}");
        assert!(!app.update_scroll_thumb_drag(press), "{case}");
        app.handle_mouse_release(press);
    }
    // A cancelled gesture leaves the bar held until the release.
    let mut app = app(both(Direction::Ltr));
    let press = held(&mut app);
    app.cancel_gestures_except_scroll_drag();
    assert!(app.scroll_drag.is_some());
    app.handle_mouse_release(press);
    assert!(app.scroll_drag.is_none());
}

#[test]
fn a_disabled_slider_thumb_under_a_bar_shows_neither_hover_nor_press() {
    let slider = mikui_core::components::Slider::new()
        .value(100.0)
        .disabled(true);
    let core = Mikui::new().child(
        area("w-48 h-24").child(
            View::new()
                .class("w-full")
                .child(slider)
                .child(block("w-4 h-150")),
        ),
    );
    let mut app = app(core);
    let track = bar(&mut app, BarAxis::Vertical).track_rect;
    let thumb = {
        let core = app.core.clone().unwrap();
        let core = core.borrow();
        app.layouts
            .iter()
            .find(|layout| crate::slider_input::is_thumb(core.tree(), layout.node))
            .map(|layout| (layout.node, layout.rect))
            .expect("the thumb")
    };
    let under = Point::new(track.center().x, thumb.1.center().y);
    let shown = |app: &WgpuApp, point| {
        let core = app.core.clone().unwrap();
        let core = core.borrow();
        crate::slider_input::disabled_thumb_at(core.tree(), &app.hit_tests, point)
    };
    let held = |app: &WgpuApp| app.registry.as_ref().unwrap().held_thumb.get();
    assert_eq!(shown(&app, under), Some(thumb.0), "the thumb is there");

    let point = at(&mut app, under);
    app.update_hovered_node();
    assert_eq!(app.interaction.hovered_node, None);
    app.handle_mouse_press(point, Instant::now());
    assert!(app.holds_bar());
    assert_eq!(held(&app), None);
    app.handle_mouse_release(point);

    // Beside the bar it shows both.
    let beside = Point::new(track.origin.x - 1.0, thumb.1.center().y);
    let point = at(&mut app, beside);
    app.update_hovered_node();
    assert_eq!(app.interaction.hovered_node, Some(thumb.0));
    app.handle_mouse_press(point, Instant::now());
    assert_eq!(held(&app), Some(thumb.0));
}
