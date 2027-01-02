//! A finger on the content of a Scroll Area, through the app's window events.

use crate::platform::WindowEvent;
use mikui_core::components::{AlertDialog, Button, Mikui, ScrollArea, View};
use mikui_runtime::{Direction, NodeId, NodeKind};

use crate::app::WgpuApp;
use crate::bridge::WgpuRendererRegistry;
use crate::platform::{DeviceId, PhysicalPosition, Touch, TouchPhase};
use crate::types::{Point, Size};

/// A 190x286 viewport on 500x600, with a button in its first corner.
fn app(direction: Direction) -> (WgpuApp, NodeId) {
    let core = Mikui::new().child(
        View::new().direction(direction).child(
            ScrollArea::new()
                .class("w-48 h-72 shrink-0")
                .horizontal_scrollbar()
                .child(
                    View::new()
                        .class("w-125 h-150 shrink-0")
                        .child(Button::new("Press").on_press(|| {})),
                ),
        ),
    );
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(800.0, 600.0));
    app.rebuild_scene_from_tree();
    let id = app.scroll_area_ids()[0];
    (app, id)
}

fn touch(app: &mut WgpuApp, phase: TouchPhase, finger: u64, point: Point) {
    let scale = app.cursor_scale_factor();
    let location = PhysicalPosition::new(point.x as f64 * scale, point.y as f64 * scale);
    let event = WindowEvent::Touch(Touch {
        device_id: DeviceId::dummy(),
        phase,
        location,
        force: None,
        id: finger,
    });
    app.own_window_event(event, &mut None);
}

fn offsets(app: &WgpuApp, id: NodeId) -> (f32, f32) {
    let get = |map: &std::collections::HashMap<NodeId, f32>| map.get(&id).copied().unwrap_or(0.0);
    (
        get(&app.interaction.scroll_offsets_x),
        get(&app.interaction.scroll_offsets),
    )
}

fn moved(from: Point, x: f32, y: f32) -> Point {
    Point::new(from.x + x, from.y + y)
}

#[test]
fn a_finger_pans_both_axes_with_the_content_under_it() {
    for (direction, sign) in [(Direction::Ltr, 1.0), (Direction::Rtl, -1.0)] {
        let (mut app, id) = app(direction);
        let start = app.scroll_viewports[&id].rect.center();
        touch(&mut app, TouchPhase::Started, 1, start);
        touch(&mut app, TouchPhase::Moved, 1, moved(start, 0.0, -8.0));
        assert_eq!(offsets(&app, id), (0.0, 0.0), "a tap may tremble");
        // Towards the inline end and up.
        let to = moved(start, -30.0 * sign, -40.0);
        touch(&mut app, TouchPhase::Moved, 1, to);
        assert_eq!(offsets(&app, id), (30.0, 40.0), "{direction:?}");
        // A second finger neither pans nor ends the first one.
        touch(&mut app, TouchPhase::Started, 2, start);
        touch(&mut app, TouchPhase::Moved, 2, moved(start, 0.0, -90.0));
        assert_eq!(offsets(&app, id), (30.0, 40.0));
        touch(&mut app, TouchPhase::Moved, 1, moved(to, 0.0, -10.0));
        assert_eq!(offsets(&app, id), (30.0, 50.0));
        // A cancelled pan stays where it is, also where it was cancelled.
        touch(&mut app, TouchPhase::Cancelled, 1, moved(to, 0.0, -60.0));
        assert_eq!(offsets(&app, id), (30.0, 50.0));
        touch(&mut app, TouchPhase::Moved, 1, moved(to, 0.0, -60.0));
        assert_eq!(offsets(&app, id), (30.0, 50.0));
    }
}

#[test]
fn a_second_finger_before_the_pan_leaves_both_to_a_pinch() {
    let (mut app, id) = app(Direction::Ltr);
    let start = app.scroll_viewports[&id].rect.center();
    touch(&mut app, TouchPhase::Started, 1, start);
    touch(&mut app, TouchPhase::Started, 2, moved(start, 20.0, 0.0));
    touch(&mut app, TouchPhase::Moved, 1, moved(start, 0.0, -40.0));
    assert_eq!(offsets(&app, id), (0.0, 0.0));
}

#[test]
fn a_lost_focus_ends_the_pan() {
    let (mut app, id) = app(Direction::Ltr);
    let start = app.scroll_viewports[&id].rect.center();
    touch(&mut app, TouchPhase::Started, 1, start);
    app.own_window_event(WindowEvent::Focused(false), &mut None);
    touch(&mut app, TouchPhase::Moved, 1, moved(start, 0.0, -40.0));
    assert_eq!(offsets(&app, id), (0.0, 0.0));
}

#[test]
fn a_finger_behind_an_alert_dialog_pans_nothing() {
    let core = Mikui::new()
        .child(
            ScrollArea::new()
                .class("w-48 h-24 shrink-0")
                .child(View::new().class("h-150 shrink-0")),
        )
        .child(AlertDialog::new("Delete"));
    let trigger = core
        .tree()
        .nodes()
        .find(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
        })
        .expect("a dialog")
        .id;
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(800.0, 600.0));
    app.rebuild_scene_from_tree();
    let id = app.scroll_area_ids()[0];
    let start = app.scroll_viewports[&id].rect.center();
    assert!(app.open_alert_dialog_if_trigger(trigger));
    app.rebuild_scene_from_tree();
    touch(&mut app, TouchPhase::Started, 1, start);
    touch(&mut app, TouchPhase::Moved, 1, moved(start, 0.0, -40.0));
    assert_eq!(offsets(&app, id), (0.0, 0.0));
}
