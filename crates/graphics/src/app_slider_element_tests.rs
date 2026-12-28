//! The element Slider in a native window, in the reference's measured sizes.

use super::WgpuApp;
use crate::platform::{KeyCode, PhysicalKey};
use crate::{Point, Primitive, Quad, Rect, Size, WgpuRendererRegistry};
use mikui_core::components::{slider, Mikui, RangeSlider, ScrollArea, Slider, View};
use mikui_runtime::{animation::set_reduced_motion, Direction, NodeId};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

thread_local! {
    /// The time of the windows below, in milliseconds.
    static TIME: Cell<u64> = const { Cell::new(0) };
}

fn app(core: Mikui) -> WgpuApp {
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let start = Instant::now();
    app.clock = super::Clock(Some(Rc::new(move || {
        start + Duration::from_millis(TIME.get())
    })));
    app.set_surface_size(400, 400, 1.0);
    app.rebuild_scene_from_tree();
    app
}

/// A 224px wide horizontal Slider or a 160px high vertical one, in a padded box.
fn placed(slider: Slider) -> WgpuApp {
    app(Mikui::new().child(View::new().class("p-8 flex flex-col").child(slider)))
}

fn found(app: &WgpuApp, part: slider::SliderPart) -> Vec<(NodeId, Rect)> {
    let core = app.core().unwrap().borrow();
    app.layouts
        .iter()
        .filter(|l| slider::part(core.tree(), l.node) == Some(part))
        .map(|l| (l.node, l.rect))
        .collect()
}

/// The thumbs in the order of their values.
fn thumbs(app: &WgpuApp) -> Vec<(NodeId, Rect)> {
    let mut found = found(app, slider::SliderPart::Thumb);
    let core = app.core().unwrap().borrow();
    let order = slider::read(core.tree(), found[0].0).unwrap().thumbs;
    found.sort_by_key(|(id, _)| order.iter().position(|t| t == id));
    found
}

fn control(app: &WgpuApp) -> Rect {
    found(app, slider::SliderPart::Control)[0].1
}

fn values(app: &WgpuApp) -> Vec<f32> {
    let id = thumbs(app)[0].0;
    let core = app.core().unwrap().borrow();
    slider::read(core.tree(), id).unwrap().values
}

fn press(app: &mut WgpuApp, at: Point) -> bool {
    let handled = app.handle_mouse_press(at, Instant::now());
    app.rebuild_scene_from_tree();
    handled
}

fn drag(app: &mut WgpuApp, to: Point) {
    app.update_slider_drag(to);
    app.rebuild_scene_from_tree();
}

fn release(app: &mut WgpuApp, at: Point) {
    app.handle_mouse_release(at);
    app.rebuild_scene_from_tree();
}

fn click(app: &mut WgpuApp, at: Point) {
    press(app, at);
    release(app, at);
}

fn key(app: &mut WgpuApp, code: KeyCode) -> bool {
    let handled = app.apply_focused_view_input_key(PhysicalKey::Code(code), false);
    app.rebuild_scene_from_tree();
    handled
}

/// The quads that ring `thumb`: its rect grown by one width on every side.
fn rings(app: &WgpuApp, thumb: Rect) -> Vec<Quad> {
    app.scene()
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Quad(q)
                if q.stroke.is_none()
                    && q.rect.size.width > thumb.size.width
                    && q.rect.size.width <= thumb.size.width + 6.0
                    && q.rect.center() == thumb.center() =>
            {
                Some(*q)
            }
            _ => None,
        })
        .collect()
}

/// The width of a thumb's ring as the last frame shows it.
fn shown_ring_width(app: &WgpuApp, index: usize) -> f32 {
    let thumb = thumbs(app)[index].1;
    rings(app, thumb)
        .first()
        .map_or(0.0, |q| (q.rect.size.width - thumb.size.width) / 2.0)
}

/// The width of a thumb's ring once it has stopped moving.
fn ring_width(app: &mut WgpuApp, index: usize) -> f32 {
    app.rebuild_scene_from_tree();
    TIME.set(TIME.get() + 1000);
    app.rebuild_scene_from_tree();
    shown_ring_width(app, index)
}

fn hover(app: &mut WgpuApp, at: Point) {
    app.pointer.update_cursor_raw(at.x.into(), at.y.into());
    app.update_hovered_node();
    app.rebuild_scene_from_tree();
}

#[test]
fn thumbs_and_range_are_in_flow_with_the_measured_sizes() {
    let app = placed(Slider::new().max(100.0).step(1.0).values([25.0, 75.0]));
    let control = control(&app);
    assert_eq!(control.size.height, 4.0);
    let [(_, low), (_, high)] = thumbs(&app)[..] else {
        panic!("two thumbs")
    };
    for (thumb, at) in [(low, 0.25), (high, 0.75)] {
        assert_eq!(thumb.size, Size::new(12.0, 12.0));
        assert_eq!(
            thumb.center(),
            Point::new(
                control.origin.x + 6.0 + (control.size.width - 12.0) * at,
                control.origin.y + 2.0
            )
        );
    }
    let range = found(&app, slider::SliderPart::Range)[0].1;
    assert_eq!(
        (range.origin.x, range.width_end(), range.size.height),
        (low.center().x, high.center().x, 4.0)
    );
}

#[test]
fn a_thumb_takes_a_press_seven_pixels_beyond_its_edge_and_moves_nothing() {
    let mut app = placed(Slider::new().max(100.0).step(1.0).value(50.0));
    let (thumb, rect) = thumbs(&app)[0];
    let beside = Point::new(rect.center().x + 12.5, rect.center().y);
    assert!(press(&mut app, beside));
    assert_eq!(values(&app), [50.0]);
    assert_eq!(app.focused_node(), Some(thumb));
    release(&mut app, beside);
    // The hit area reaches 13px from the centre across the 4px control too.
    for dy in [-12.5, 12.5] {
        click(&mut app, Point::new(rect.center().x, rect.center().y + dy));
        assert_eq!(values(&app), [50.0]);
    }
    // A press on the track moves the nearest thumb there.
    let control = control(&app);
    click(
        &mut app,
        Point::new(control.width_end() - 6.0, control.center().y),
    );
    assert_eq!(values(&app), [100.0]);
    // At the end of the scale the outer half of the thumb is still the thumb's.
    let (_, rect) = thumbs(&app)[0];
    click(
        &mut app,
        Point::new(rect.width_end() - 0.5, rect.center().y),
    );
    assert_eq!(values(&app), [100.0]);
}

#[test]
fn a_vertical_slider_runs_from_the_bottom_and_a_right_to_left_one_from_the_right() {
    let mut vertical = placed(
        Slider::new()
            .max(100.0)
            .step(1.0)
            .orientation(slider::Orientation::Vertical)
            .value(50.0),
    );
    let rect = control(&vertical);
    assert_eq!((rect.size.width, rect.size.height), (4.0, 160.0));
    let at = |share: f32| Point::new(rect.center().x, rect.height_end() - 6.0 - 148.0 * share);
    assert!(press(&mut vertical, at(0.25)));
    assert_eq!(values(&vertical), [25.0]);
    drag(&mut vertical, at(0.75));
    assert_eq!(values(&vertical), [75.0]);
    drag(&mut vertical, Point::new(500.0, -500.0));
    assert_eq!(values(&vertical), [100.0]);
    release(&mut vertical, at(1.0));
    drag(&mut vertical, at(0.0));
    assert_eq!(values(&vertical), [100.0], "a release ends the capture");

    let mut mirrored = placed(Slider::new().max(100.0).step(1.0).value(50.0));
    let root = {
        let core = mirrored.core().unwrap().borrow();
        core.tree().get(core.tree().root()).unwrap().children[0]
    };
    mirrored
        .core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_direction(root, Some(Direction::Rtl));
    mirrored.rebuild_scene_from_tree();
    let rect = control(&mirrored);
    let at = |share: f32| {
        Point::new(
            rect.width_end() - 6.0 - (rect.size.width - 12.0) * share,
            rect.center().y,
        )
    };
    assert_eq!(thumbs(&mirrored)[0].1.center().x, at(0.5).x);
    assert!(press(&mut mirrored, at(0.25)));
    assert_eq!(values(&mirrored), [25.0]);
    drag(&mut mirrored, at(0.75));
    assert_eq!(values(&mirrored), [75.0]);
}

#[test]
fn a_pushed_thumb_stays_and_the_one_used_last_lies_on_top() {
    let mut app = placed(Slider::new().max(100.0).step(1.0).values([30.0, 70.0]));
    let control = control(&app);
    let at = |value: f32| {
        Point::new(
            control.origin.x + 6.0 + (control.size.width - 12.0) * value / 100.0,
            control.center().y,
        )
    };
    let top = |app: &WgpuApp| {
        let point = thumbs(app)[0].1.center();
        crate::pointer::hit_test(&app.hit_tests, point)
            .unwrap()
            .node
    };
    press(&mut app, at(30.0));
    drag(&mut app, at(90.0));
    drag(&mut app, at(40.0));
    release(&mut app, at(40.0));
    assert_eq!(values(&app), [40.0, 90.0]);
    press(&mut app, at(40.0));
    drag(&mut app, at(90.0));
    release(&mut app, at(90.0));
    assert_eq!(values(&app), [90.0, 90.0]);
    let first = thumbs(&app)[0].0;
    assert_eq!(top(&app), first);
    // Painted last as well: its white face comes after the other's.
    let faces: Vec<_> = app
        .layouts
        .iter()
        .map(|l| l.node)
        .filter(|&id| thumbs(&app).iter().any(|t| t.0 == id))
        .collect();
    assert_eq!(faces.last(), Some(&first));
}

#[test]
fn keys_move_by_the_step_and_the_large_step_and_each_thumb_is_a_tab_stop() {
    let mut app = placed(
        Slider::new()
            .max(100.0)
            .step(1.0)
            .values([30.0, 70.0])
            .large_step(10.0),
    );
    let order = app.focus_order();
    let ids: Vec<_> = thumbs(&app).iter().map(|t| t.0).collect();
    assert_eq!(order, ids);
    assert!(app.apply_tab_press(false));
    app.rebuild_scene_from_tree();
    assert_eq!(app.focused_node(), Some(ids[0]));
    for (code, shift, expected) in [
        (KeyCode::ArrowRight, false, 31.0),
        (KeyCode::ArrowUp, false, 32.0),
        (KeyCode::ArrowRight, true, 42.0),
        (KeyCode::ArrowDown, true, 32.0),
        (KeyCode::PageUp, false, 42.0),
        (KeyCode::PageDown, false, 32.0),
        (KeyCode::Home, false, 0.0),
        (KeyCode::End, false, 70.0),
    ] {
        app.shift_held = shift;
        assert!(key(&mut app, code));
        assert_eq!(values(&app), [expected, 70.0], "{code:?} shift {shift}");
        app.shift_held = false;
        assert_eq!(app.focused_node(), Some(ids[0]));
    }
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node(), Some(ids[1]));
    assert!(app.apply_tab_press(true));
    assert_eq!(app.focused_node(), Some(ids[0]));

    let mut disabled = placed(
        Slider::new()
            .max(100.0)
            .step(1.0)
            .values([30.0, 70.0])
            .disabled(true),
    );
    assert!(disabled.focus_order().is_empty());
    let at = thumbs(&disabled)[0].1.center();
    assert!(!press(&mut disabled, at));
    assert!(disabled.view_drag.is_none());
}

#[test]
fn the_ring_shows_for_hover_press_and_keyboard_focus_only() {
    let mut app = placed(Slider::new().max(100.0).step(1.0).value(50.0));
    assert_eq!(ring_width(&mut app, 0), 0.0);
    let on = thumbs(&app)[0].1.center();
    hover(&mut app, on);
    assert_eq!(ring_width(&mut app, 0), 3.0);
    hover(&mut app, Point::new(1.0, 1.0));
    assert_eq!(ring_width(&mut app, 0), 0.0);
    // A press focuses the thumb and shows the ring while it holds, also with
    // the pointer away, and not after.
    press(&mut app, on);
    hover(&mut app, Point::new(1.0, 1.0));
    assert_eq!(ring_width(&mut app, 0), 3.0);
    release(&mut app, Point::new(1.0, 1.0));
    assert_eq!(ring_width(&mut app, 0), 0.0);
    assert_eq!(app.focused_node(), Some(thumbs(&app)[0].0));
    assert!(key(&mut app, KeyCode::ArrowRight));
    app.note_focus_input(None);
    app.interaction.keyboard_input();
    app.rebuild_scene_from_tree();
    assert_eq!(ring_width(&mut app, 0), 3.0);

    let mut disabled = placed(
        Slider::new()
            .max(100.0)
            .step(1.0)
            .value(50.0)
            .disabled(true),
    );
    let on = thumbs(&disabled)[0].1.center();
    hover(&mut disabled, on);
    assert_eq!(
        ring_width(&mut disabled, 0),
        3.0,
        "a disabled thumb rings too"
    );
}

#[test]
fn the_ring_moves_on_the_shared_clock_and_at_once_with_reduced_motion() {
    let _lock = crate::transitions::tests::preference();
    for reduced in [false, true] {
        set_reduced_motion(reduced);
        let mut app = placed(Slider::new().max(100.0).step(1.0).value(50.0));
        let on = thumbs(&app)[0].1.center();
        let start = TIME.get();
        hover(&mut app, on);
        let mut widths = Vec::new();
        for at in [0, 75, 150] {
            TIME.set(start + at);
            app.rebuild_scene_from_tree();
            widths.push(shown_ring_width(&app, 0));
        }
        set_reduced_motion(false);
        if reduced {
            assert_eq!(widths, [3.0, 3.0, 3.0]);
        } else {
            assert_eq!(widths[0], 0.0);
            // The measured curve is past half way at half of its 150ms.
            assert!(widths[1] > 1.5 && widths[1] < 3.0, "{widths:?}");
            assert_eq!(widths[2], 3.0);
        }
    }
}

#[test]
fn a_slider_in_a_scrolled_parent_is_pressed_where_it_is_seen() {
    let mut app = app(Mikui::new().child(
        ScrollArea::new().class("h-24").child(
            View::new()
                .class("flex flex-col p-4")
                .child(View::new().class("h-32 shrink-0"))
                .child(Slider::new().max(100.0).step(1.0).value(50.0))
                .child(View::new().class("h-32 shrink-0")),
        ),
    ));
    let stop = app.focus_order()[1];
    assert!(app.focus_node(stop));
    app.rebuild_scene_from_tree();
    assert!(app.scroll_offsets.values().any(|&offset| offset > 0.0));
    let rect = control(&app);
    click(
        &mut app,
        Point::new(rect.width_end() - 1.0, rect.center().y),
    );
    assert_eq!(values(&app), [100.0]);
}

#[test]
fn a_range_slider_names_its_thumbs_and_takes_a_value_without_moving_focus() {
    let mut app = app(Mikui::new().child(RangeSlider::new("Price", [25.0, 50.0])));
    let ids: Vec<_> = thumbs(&app).iter().map(|t| t.0).collect();
    assert!(app.focus_node(ids[0]));
    assert!(app.dispatch_view_input(
        ids[1],
        mikui_core::components::view_input::ViewEvent::Value(ids[1], 80.0),
    ));
    app.rebuild_scene_from_tree();
    assert_eq!(app.focused_node(), Some(ids[0]));
    assert_eq!(values(&app), [25.0, 80.0]);
    let core = app.core().unwrap().borrow();
    let reading = slider::thumb(core.tree(), ids[0]).unwrap();
    assert_eq!(reading.name.as_deref(), Some("Price minimum"));
    assert_eq!((reading.min, reading.value, reading.max), (0.0, 25.0, 80.0));
    assert_eq!(reading.text.as_deref(), Some("25 start range"));
    assert!(!reading.vertical && !reading.disabled);
}

#[test]
fn a_vertical_slider_takes_its_parents_height_as_the_reference_does() {
    let vertical = || Slider::new().orientation(slider::Orientation::Vertical);
    let height = |parent: &str, slider: Slider, sibling: bool| {
        let mut view = View::new().class(parent).child(slider);
        if sibling {
            view = view.child(View::new().class("h-10"));
        }
        control(&app(
            Mikui::new().child(View::new().class("p-8 flex flex-col").child(view))
        ))
        .size
        .height
    };
    for parent in [
        "flex flex-row items-center h-60",
        "flex flex-row h-60",
        "flex flex-col h-60",
    ] {
        assert_eq!(height(parent, vertical(), false), 240.0, "{parent}");
    }
    // Below the content's height, and without a height to take.
    for parent in [
        "flex flex-row items-center h-20",
        "flex flex-col h-20",
        "flex flex-row",
        "flex flex-col",
    ] {
        assert_eq!(height(parent, vertical(), false), 160.0, "{parent}");
    }
    assert_eq!(height("flex flex-col h-60", vertical(), true), 200.0);
    // A height class on the Slider wins.
    assert_eq!(
        height("flex flex-row h-60", vertical().class("h-52"), false),
        208.0
    );
}

/// What Linux and Windows are given: a slider whose value they read.
#[test]
fn each_thumb_is_a_slider_with_its_value_and_limits() {
    let app = Rc::new(std::cell::RefCell::new(app(Mikui::new().child(
        View::new()
            .class("p-8 flex flex-col")
            .child(RangeSlider::new("Price", [25.0, 50.0])),
    ))));
    let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
    let walk = walk.unwrap();
    let app = app.borrow();
    let core = app.core().unwrap().borrow();
    let access = super::native_accessibility_tree(core.tree(), &walk, core.tree().root());
    let thumbs: Vec<_> = access
        .iter()
        .filter(|node| node.role == mikui_runtime::AccessRole::Slider)
        .map(|node| {
            let range = access.range(node.id).unwrap();
            (node.name.clone(), range.min, range.value, range.max)
        })
        .collect();
    assert_eq!(
        thumbs,
        [
            (Some("Price minimum".into()), 0., Some(25.), 50.),
            (Some("Price maximum".into()), 25., Some(50.), 100.),
        ]
    );
}

#[test]
fn a_horizontal_slider_is_as_wide_as_its_row_and_shares_it() {
    let row = |sibling: bool| {
        let mut row = View::new().class("flex items-center w-80");
        if sibling {
            row = row.child(View::new().class("w-40 h-4"));
        }
        let page = View::new().child(row.child(Slider::new().value(50.)));
        control(&app(Mikui::new().child(page))).size.width
    };
    assert_eq!(row(false), 320.);
    // The browser shrinks both by their bases: 320 of 480.
    assert!((row(true) - 213.33).abs() < 0.5, "{}", row(true));
}

#[test]
fn a_disabled_thumb_is_shown_held_until_the_release() {
    let mut app = placed(Slider::new().value(50.).disabled(true));
    let (thumb, rect) = thumbs(&app)[0];
    let held = |app: &WgpuApp| app.registry.as_ref().unwrap().held_thumb.get();
    press(&mut app, rect.center());
    assert_eq!(held(&app), Some(thumb));
    assert!(app.handle_mouse_release(Point::new(1., 1.)));
    assert_eq!(held(&app), None);
}

/// One and two thumbs across, upright and right to left.
fn each_direction(mut check: impl FnMut(&str, WgpuApp)) {
    for (name, values) in [("one", &[60.0][..]), ("two", &[25.0, 75.0])] {
        for upright in [false, true] {
            for rtl in [false, true] {
                let mut slider = Slider::new().max(100.0).step(1.0).values(values.to_vec());
                if upright {
                    slider = slider.orientation(slider::Orientation::Vertical);
                }
                let mut app = placed(slider);
                if rtl {
                    let root = {
                        let core = app.core().unwrap().borrow();
                        core.tree().get(core.tree().root()).unwrap().children[0]
                    };
                    app.core()
                        .unwrap()
                        .borrow_mut()
                        .tree_mut()
                        .set_direction(root, Some(Direction::Rtl));
                    app.rebuild_scene_from_tree();
                }
                check(&format!("{name} upright={upright} rtl={rtl}"), app);
            }
        }
    }
}

#[test]
fn what_lies_over_the_track_is_clipped_to_its_round_ends() {
    each_direction(|name, mut app| {
        let at = thumbs(&app)[0].1.center();
        hover(&mut app, at);
        ring_width(&mut app, 0);
        let track = found(&app, slider::SliderPart::Track)[0].1;
        let range = found(&app, slider::SliderPart::Range)[0].1;
        let rounded = (track, crate::CornerRadii::all(2.0));
        let mut clips = Vec::new();
        let (mut ranges, mut patches) = (0, 0);
        for primitive in &app.scene().primitives {
            match primitive {
                Primitive::PushClip(_) => clips.push(None),
                Primitive::PushClipRounded(rect, radii) => clips.push(Some((*rect, *radii))),
                Primitive::PopClip => {
                    clips.pop();
                }
                Primitive::Quad(q) if q.rect == range => {
                    ranges += 1;
                    assert!(clips.contains(&Some(rounded)), "{name}: {clips:?}");
                }
                // The thumb's ring again, over the track and the range.
                Primitive::Quad(q)
                    if q.rect.size.width > 12.0 && q.rect.center() == at && !clips.is_empty() =>
                {
                    patches += 1;
                    assert!(clips.contains(&Some(rounded)), "{name}: {clips:?}");
                }
                _ => {}
            }
        }
        assert_eq!((ranges, patches), (1, 2), "{name}");
        // The thumbs are beside the track, so nothing cuts what hits them.
        for (thumb, _) in thumbs(&app) {
            let hit = app.hit_tests.iter().find(|hit| hit.node == thumb).unwrap();
            assert_eq!((hit.clip_rect, &hit.rounded_clip), (None, &None), "{name}");
        }
    });
}

#[cfg(feature = "gpu-tests")]
#[test]
fn the_painted_ends_of_the_range_are_round() {
    use crate::{capture_scene_rgba_with_slug_weights, Color, OffscreenRenderer};
    use mikui_text::BitmapTextSystem;

    let backend = if cfg!(target_os = "macos") {
        wgpu::Backend::Metal
    } else {
        wgpu::Backend::Vulkan
    };
    let target = OffscreenRenderer::with_backends(backend.into(), 400, 400).expect("adapter");
    let text = BitmapTextSystem::new();
    each_direction(|name, app| {
        // The ends of two thumbs' range lie under them.
        if name.starts_with("two") {
            return;
        }
        let frame = capture_scene_rgba_with_slug_weights(
            &target,
            app.scene(),
            &text,
            None,
            None,
            None,
            Some(Color::TRANSPARENT),
        )
        .expect("readback");
        let pixel = |x: f32, y: f32| {
            let offset = (y as usize * 400 + x as usize) * 4;
            <[u8; 4]>::try_from(&frame[offset..offset + 4]).unwrap()
        };
        let range = found(&app, slider::SliderPart::Range)[0].1;
        let track = found(&app, slider::SliderPart::Track)[0].1;
        let (left, top) = (range.origin.x, range.origin.y);
        let (right, bottom) = (range.width_end() - 1.0, range.height_end() - 1.0);
        // The two corners of the end that the range shares with the track.
        let corners = if name.contains("upright=true") {
            assert_eq!(range.height_end(), track.height_end(), "{name}");
            [(left, bottom), (right, bottom)]
        } else if name.contains("rtl=true") {
            assert_eq!(range.width_end(), track.width_end(), "{name}");
            [(right, top), (right, bottom)]
        } else {
            assert_eq!(range.origin.x, track.origin.x, "{name}");
            [(left, top), (left, bottom)]
        };
        let middle = pixel(range.center().x, range.center().y);
        for (x, y) in corners {
            let corner = pixel(x, y);
            assert!(
                corner[3] < middle[3] - 64,
                "{name} ({x}, {y}): {corner:?} as the middle {middle:?}"
            );
        }
    });
}

/// The track's rule on any clipped View: inside the border, and for hits too.
#[test]
fn a_clipped_view_with_a_radius_cuts_to_the_inside_of_its_border() {
    use crate::CornerRadii;
    use mikui_core::components::Button;
    use mikui_runtime::view_geometry::ViewGeometry;
    use mikui_style::element::{Paint, Surface};

    let core = Mikui::new().child(View::new().child(Button::new("Save")));
    let outer = core.tree().get(core.tree().root()).unwrap().children[0];
    let mut app = app(core);
    {
        let mut core = app.core().unwrap().borrow_mut();
        let tree = core.tree_mut();
        tree.set_presentation(
            outer,
            ViewGeometry {
                clip: true,
                ..Default::default()
            },
        );
        tree.set_presentation(
            outer,
            Surface {
                fill: Paint::Background,
                radius: 12.0,
                stroke: Some((Paint::Border, 2.0)),
            },
        );
    }
    app.rebuild_scene_from_tree();
    let rect = app.layouts.iter().find(|l| l.node == outer).unwrap().rect;
    let inner = (rect.expand(-2.0), CornerRadii::all(10.0));
    assert!(app
        .scene()
        .primitives
        .contains(&Primitive::PushClipRounded(inner.0, inner.1)));
    let hit = &app.hit_tests[0];
    assert_eq!(hit.clip_rect, Some(inner.0));
    assert_eq!(hit.rounded_clip.as_deref(), Some(&vec![inner]));
}
