use super::WgpuApp;
use crate::theme::{SliderStyle, WgpuTheme};
use crate::{CornerRadii, Point, Primitive, Quad, Rect, Scene, Size, Stroke, WgpuRendererRegistry};
use mikui_core::components::{Mikui, View};
use mikui_runtime::NodeId;

/// The node at `path` of child indices below the root.
fn at(core: &Mikui, path: &[usize]) -> NodeId {
    path.iter().fold(core.tree().root(), |id, &index| {
        core.tree().get(id).unwrap().children[index]
    })
}

/// Push the `"slider"` custom node, whose paint and input these tests are
/// about, below the node at `path`.
fn slider(core: &mut Mikui, path: &[usize], props: serde_json::Value, class: &str) -> NodeId {
    let parent = at(core, path);
    crate::slider_input::push_custom_slider(core, Some(parent), props, class)
}

fn legacy_quads(track: Rect, fraction: f32, style: SliderStyle) -> [Quad; 3] {
    let fraction = fraction.clamp(0.0, 1.0);
    let diameter = style.thumb_diameter;
    let thumb = Rect::new(
        Point::new(
            track.origin.x + track.size.width * fraction - diameter / 2.0,
            track.origin.y + (track.size.height - diameter) / 2.0,
        ),
        Size::new(diameter, diameter),
    );
    let radii = CornerRadii::all(style.track_corner_radius);
    [
        Quad {
            rect: track,
            fill: style.track_fill,
            corner_radii: radii,
            stroke: Some(Stroke {
                color: style.track_stroke,
                width: style.track_stroke_width,
            }),
        },
        Quad {
            rect: Rect::new(
                track.origin,
                Size::new(track.size.width * fraction, track.size.height),
            ),
            fill: style.filled_fill,
            corner_radii: radii,
            stroke: None,
        },
        Quad {
            rect: thumb,
            fill: style.thumb_fill,
            corner_radii: CornerRadii::all(diameter / 2.0),
            stroke: Some(Stroke {
                color: style.thumb_stroke,
                width: 1.0,
            }),
        },
    ]
}

fn legacy_scene(viewport: Size, quads: [Quad; 3]) -> Scene {
    let mut scene = Scene::new(viewport);
    for quad in quads {
        scene.quad(quad);
    }
    scene
}

fn assert_chrome(actual: &Scene, quads: [Quad; 3], vector: [bool; 3]) {
    assert_eq!(actual.primitives.len(), quads.len());
    for ((primitive, quad), vector) in actual.primitives.iter().zip(quads).zip(vector) {
        #[cfg(feature = "slug")]
        if vector {
            let path = match (primitive, quad.stroke) {
                (
                    Primitive::VectorPathWithBorder {
                        fill, border_color, ..
                    },
                    Some(stroke),
                ) => {
                    assert_eq!(*border_color, stroke.color);
                    fill
                }
                (Primitive::VectorPath(path), None) => path,
                _ => panic!("expected matching Slug chrome, got {primitive:?}"),
            };
            assert_eq!(path.origin_px, [quad.rect.origin.x, quad.rect.origin.y]);
            assert_eq!(path.fill_color, Some(quad.fill));
            assert_eq!(path.scale_px_per_unit, 1.0);
            continue;
        }
        let _ = vector;
        assert_eq!(*primitive, Primitive::Quad(quad));
    }
}

#[test]
fn slider_retains_quad_fallback_per_shape() {
    let viewport = Size::new(192.0, 64.0);
    let track = Rect::new(Point::new(16.25, 28.5), Size::new(160.0, 8.0));
    let style = WgpuTheme::light().slider();
    let square = SliderStyle {
        track_corner_radius: 0.0,
        ..style
    };
    let invalid_stroke = SliderStyle {
        track_stroke_width: f32::INFINITY,
        ..style
    };
    let degenerate = Rect::new(track.origin, Size::new(0.0, 8.0));
    for (track, fraction, style, vector) in [
        (track, -0.5, style, [true, false, true]),
        (track, 0.003125, style, [true, false, true]),
        (track, 0.375, style, [true, true, true]),
        (track, 1.5, style, [true, true, true]),
        (track, 0.5, square, [true, false, true]),
        (track, 0.5, invalid_stroke, [false, true, true]),
        (degenerate, 0.5, style, [false, false, true]),
    ] {
        let quads = legacy_quads(track, fraction, style);
        let mut actual = Scene::new(viewport);
        let regions = crate::components::slider(&mut actual, track, fraction, &style);
        assert_eq!(regions.track_rect, track);
        assert_eq!(regions.thumb_rect, quads[2].rect);
        assert_eq!(
            regions.hit_rect,
            Rect::new(
                Point::new(track.origin.x, track.origin.y - style.hit_padding),
                Size::new(
                    track.size.width,
                    track.size.height + 2.0 * style.hit_padding
                ),
            )
        );
        assert_chrome(&actual, quads, vector);
        #[cfg(not(feature = "slug"))]
        assert_eq!(
            crate::tessellate_scene(&actual),
            crate::tessellate_scene(&legacy_scene(viewport, quads))
        );
    }
}

#[cfg(feature = "slug")]
#[test]
fn slider_drops_nonfinite_shapes_instead_of_falling_back_to_quads() {
    let mut scene = Scene::new(Size::new(192.0, 64.0));
    let track = Rect::new(Point::new(16.25, 28.5), Size::new(160.0, 8.0));
    let style = WgpuTheme::light().slider();

    crate::components::slider(&mut scene, track, f32::NAN, &style);

    assert!(matches!(
        scene.primitives.as_slice(),
        [Primitive::VectorPathWithBorder { .. }]
    ));
}

fn native_frames(theme: WgpuTheme, mut check: impl FnMut(&str, &Scene, &Scene)) {
    for disabled in [false, true] {
        let mut core = Mikui::new().child(View::new().class("p-4"));
        slider(
            &mut core,
            &[0],
            serde_json::json!({"step": 0.25, "value": 0.25, "disabled": disabled}),
            "w-40",
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_theme(theme);
        app.set_surface_size(192, 64, 1.0);
        app.rebuild_scene_from_tree();

        let hit = app.hit_tests[0].clone();
        let style = app.theme().retained_slider();
        let style = if disabled {
            let backdrop = theme.tokens.surface.with_alpha(1.0);
            let dim = |color, over| {
                crate::components::disabled_dim(
                    color,
                    over,
                    backdrop,
                    crate::components::BlendSpace::Linear,
                )
            };
            SliderStyle {
                track_fill: dim(style.track_fill, backdrop),
                track_stroke: dim(style.track_stroke, style.track_fill),
                filled_fill: dim(style.filled_fill, style.track_fill),
                thumb_fill: dim(style.thumb_fill, backdrop),
                thumb_stroke: dim(style.thumb_stroke, style.thumb_fill),
                ..style
            }
        } else {
            style
        };
        let track = Rect::new(Point::new(19.0, 25.0), Size::new(154.0, 6.0));
        let travel = Rect::new(Point::new(27.0, 25.0), Size::new(138.0, 6.0));
        assert_eq!(hit.value_rect, Some(travel));
        assert_eq!(
            hit.rect,
            Rect::new(Point::new(16.0, 16.0), Size::new(160.0, 24.0))
        );
        assert_eq!(hit.disabled, disabled);
        let mut frame = |name, app: &WgpuApp, fraction| {
            assert_eq!(app.hit_tests, std::slice::from_ref(&hit));
            let scene = app.scene();
            let mut quads = legacy_quads(track, fraction, style);
            quads[2].rect.origin.x = 19.0 + 138.0 * fraction;
            let mut expected = legacy_scene(scene.viewport, quads);
            if app.focused_node == Some(hit.node) {
                // The thumb ring is `ring/50`, which CSS mixes in sRGB over
                // the page: half the ring plus half the page per channel. A
                // linear target takes the alpha that shows the same pixel.
                let ring = crate::components::halo_color(
                    theme.tokens.primary_ring.multiply_alpha(0.5),
                    crate::walker::seed_ambient_background(&theme, None),
                    crate::components::BlendSpace::Linear,
                );
                crate::widgets::emit_focus_ring(&mut expected, quads[2].rect, 8.0, ring);
            }
            assert_eq!(scene.primitives[3..], expected.primitives[3..]);
            let mut chrome = scene.clone();
            chrome.primitives.truncate(3);
            assert_chrome(&chrome, quads, [true; 3]);
            check(name, scene, &expected);
        };

        let press = Point::new(136.0, 28.0);
        if disabled {
            frame("disabled", &app, 0.25);
            app.handle_mouse_press(press, std::time::Instant::now());
            assert!(app.slider_drag.is_none());
            app.rebuild_scene_from_tree();
            frame("disabled after press", &app, 0.25);
        } else {
            frame("default", &app, 0.25);
            let default = app.scene().primitives.clone();
            assert!(app.apply_tab_press(false));
            app.rebuild_scene_from_tree();
            assert_eq!(app.focused_node, Some(hit.node));
            assert_ne!(app.scene().primitives, default);
            frame("focused", &app, 0.25);

            assert!(app.handle_mouse_press(press, std::time::Instant::now()));
            assert_eq!(app.slider_drag, Some((hit.node, 0.0)));
            app.rebuild_scene_from_tree();
            frame("pressed", &app, 0.75);
        }
    }
}

#[test]
fn slider_native_chrome_and_hit_geometry() {
    for theme in [
        WgpuTheme::light(),
        WgpuTheme::dark(),
        WgpuTheme::light().with_high_contrast(),
    ] {
        // The two scenes are compared only on the tessellated lane.
        #[cfg_attr(feature = "slug", allow(unused_variables))]
        native_frames(theme, |_state, actual, legacy| {
            #[cfg(not(feature = "slug"))]
            assert_eq!(
                crate::tessellate_scene(actual),
                crate::tessellate_scene(legacy)
            );
        });
    }
}

#[cfg(feature = "gpu-tests")]
#[test]
fn slider_native_chrome_offscreen_matches_legacy() {
    use crate::{capture_scene_rgba_with_slug_weights, Color, OffscreenRenderer};
    use mikui_text::BitmapTextSystem;

    let backend = if cfg!(target_os = "macos") {
        wgpu::Backend::Metal
    } else {
        wgpu::Backend::Vulkan
    };
    let target = OffscreenRenderer::with_backends(backend.into(), 192, 64)
        .expect("native slider offscreen adapter");
    eprintln!("Slider chrome adapter: {:?}", target.adapter_info());
    assert_eq!(target.adapter_info().backend, backend);
    if backend == wgpu::Backend::Vulkan {
        assert_eq!(target.adapter_info().device_type, wgpu::DeviceType::Cpu);
    }
    let text = BitmapTextSystem::new();
    let render = |scene: &Scene| {
        capture_scene_rgba_with_slug_weights(
            &target,
            scene,
            &text,
            None,
            None,
            None,
            Some(Color::TRANSPARENT),
        )
        .expect("slider readback")
    };

    for theme in [
        WgpuTheme::light(),
        WgpuTheme::dark(),
        WgpuTheme::light().with_high_contrast(),
    ] {
        native_frames(theme, |state, actual, legacy| {
            let actual = render(actual);
            let legacy = render(legacy);
            #[cfg(not(feature = "slug"))]
            assert_eq!(actual, legacy, "{state}: exact no-Slug frame");

            let pixel = |frame: &[u8], x: usize, y: usize| {
                let offset = (y * 192 + x) * 4;
                <[u8; 4]>::try_from(&frame[offset..offset + 4]).unwrap()
            };
            let thumb_x = if state == "pressed" { 130 } else { 61 };
            for (x, y) in [(24, 28), (162, 28), (162, 25), (thumb_x, 28), (thumb_x, 22)] {
                let a = pixel(&actual, x, y);
                let b = pixel(&legacy, x, y);
                assert!(a[3] > 0 && b[3] > 0, "{state} ({x}, {y}): missing paint");
                assert!(
                    a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2),
                    "{state} ({x}, {y}): {a:?} vs {b:?}"
                );
            }
            // The stroke and outer halo have separate coverage. Sample
            // their centers independently from the solid thumb face.
            assert!(
                pixel(&actual, thumb_x, 20)[3] > 0,
                "{state}: missing thumb border"
            );
            assert_eq!(
                pixel(&actual, thumb_x, 18)[3] > 0,
                matches!(state, "pressed" | "focused")
            );
            assert_eq!(
                pixel(&actual, thumb_x, 16),
                [0; 4],
                "{state}: outside thumb"
            );
            assert_eq!(pixel(&actual, 162, 23), [0; 4], "{state}: outside track");
            let coverage = |frame: &[u8]| {
                frame
                    .iter()
                    .skip(3)
                    .step_by(4)
                    .copied()
                    .map(f32::from)
                    .sum::<f32>()
            };
            let ratio = coverage(&actual) / coverage(&legacy);
            assert!(
                (0.95..=1.05).contains(&ratio),
                "{state}: coverage ratio {ratio}"
            );
        });
    }

    let style = SliderStyle {
        track_fill: Color::TRANSPARENT,
        track_stroke: Color::TRANSPARENT,
        thumb_fill: Color::TRANSPARENT,
        thumb_stroke: Color::TRANSPARENT,
        ..WgpuTheme::dark().slider()
    };
    let track = Rect::new(Point::new(16.25, 28.5), Size::new(160.0, 8.0));
    let viewport = Size::new(192.0, 64.0);
    for (fraction, radius) in [(0.003125, 4.0), (0.25, 0.0)] {
        let style = SliderStyle {
            track_corner_radius: radius,
            ..style
        };
        let mut actual = Scene::new(viewport);
        crate::components::slider(&mut actual, track, fraction, &style);
        let actual = render(&actual);
        let legacy = render(&legacy_scene(
            viewport,
            legacy_quads(track, fraction, style),
        ));
        assert!(legacy.iter().skip(3).step_by(4).any(|&alpha| alpha > 0));
        assert_eq!(
            actual, legacy,
            "exact fallback frame at fraction {fraction}"
        );
    }
}

fn slider_props(app: &WgpuApp, id: mikui_runtime::NodeId) -> serde_json::Value {
    let core = app.core().unwrap().borrow();
    let mikui_runtime::NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
        panic!("expected slider")
    };
    props.clone()
}

#[test]
fn combobox_popup_owns_presses_over_a_slider_until_dismissed() {
    use crate::platform::{KeyCode, PhysicalKey};
    use mikui_core::components::Combobox;
    use std::time::Instant;

    let mut core = Mikui::new().child(
        View::new()
            .class("flex flex-col gap-4")
            .child(Combobox::new("Fruit").item("Apple").item("Pear")),
    );
    slider(
        &mut core,
        &[0],
        serde_json::json!({"max": 100.0, "step": 1.0}),
        "",
    );
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(360, 240, 1.0);
    app.rebuild_scene_from_tree();
    let order = app.focus_order();
    let [editor, slider] = order[..] else {
        panic!("expected an editor followed by a slider")
    };
    let point = app
        .hit_tests
        .iter()
        .find(|h| h.node == slider)
        .unwrap()
        .rect
        .center();
    assert!(app.focus_node(editor));
    assert!(app.open_combobox(editor));
    app.rebuild_scene_from_tree();

    assert!(app.handle_mouse_press(point, Instant::now()));
    assert!(app.slider_drag.is_none());
    assert!(app.handle_mouse_release(point));
    app.rebuild_scene_from_tree();
    assert!(app.comboboxes.overlay.is_empty());
    assert_eq!(app.focused_node(), Some(editor));
    assert_eq!(slider_props(&app, slider)["value"], 0.0);

    // At the same point the next press now belongs to the underlying track.
    assert!(app.handle_mouse_press(point, Instant::now()));
    assert_eq!(app.slider_drag, Some((slider, 0.0)));
    app.handle_mouse_release(point);
    app.rebuild_scene_from_tree();
    assert_eq!(app.focused_node(), Some(slider));
    let key = PhysicalKey::Code(KeyCode::ArrowDown);
    assert!(!app.combobox_key(key, false, false));
    assert!(app.apply_slider_key(key));
    assert_eq!(slider_props(&app, slider)["value"], 49.0);
}

#[test]
#[cfg(all(target_os = "macos", feature = "appkit-accessibility"))]
fn appkit_adjusts_only_the_focused_slider_on_key_down() {
    use mikui_core::platform::window_event::KeyCode::*;

    let mut core = Mikui::new()
        .child(View::new())
        .child(View::new())
        .child(mikui_core::components::TextField::new("next"));
    slider(
        &mut core,
        &[0],
        serde_json::json!({"max": 100.0, "step": 1.0, "value": 60.0}),
        "",
    );
    slider(&mut core, &[1], serde_json::json!({"disabled": true}), "");
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    app.appkit_key(Tab.into(), true, false, false);
    let id = app.focused_node().unwrap();
    for (key, value) in [
        (ArrowRight, 61.0),
        (PageUp, 71.0),
        (End, 100.0),
        (Home, 0.0),
    ] {
        app.appkit_key(key.into(), true, false, false);
        app.appkit_key(key.into(), false, false, false);
        assert_eq!(slider_props(&app, id)["value"], value);
    }
    app.appkit_key(Tab.into(), true, false, false);
    assert!(app.text_field_ime_target().is_some());
    app.appkit_key(ArrowRight.into(), true, false, false);
    assert_eq!(slider_props(&app, id)["value"], 0.0);
}

#[test]
fn slider_tab_skips_empty_allocations_but_reveals_clipped_tracks() {
    use mikui_core::components::ScrollArea;
    let mut core = Mikui::new().child(
        ScrollArea::new().class("h-12").child(
            View::new()
                .class("flex flex-col")
                .child(View::new())
                .child(View::new())
                .child(View::new().class("h-32 shrink-0"))
                .child(View::new()),
        ),
    );
    for (index, class) in [(0, "w-0"), (1, "h-0"), (3, "w-32")] {
        slider(&mut core, &[0, 0, index], serde_json::json!({}), class);
    }
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    let order = app.focus_order();
    let [area, slider] = order[..] else {
        panic!("unexpected stops {order:?}")
    };
    assert!(!app.hit_tests.iter().any(|hit| hit.node == slider));
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node(), Some(area));
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node(), Some(slider));
    app.rebuild_scene_from_tree();
    assert!(app.scroll_offsets[&area] > 0.);
    assert!(app.hit_tests.iter().any(|hit| hit.node == slider));
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_class(slider, "w-0")
        .unwrap();
    assert!(app.update_frame());
    assert_eq!(app.focused_node(), None);
    assert_eq!(app.focus_order(), [area]);
}

#[test]
fn slider_navigation_consumes_repeats_and_endpoints_without_activating_or_scrolling() {
    use crate::platform::{KeyCode::*, PhysicalKey::Code};
    use mikui_core::components::{ScrollArea, TextField};

    let mut core = Mikui::new().child(
        ScrollArea::new().class("h-12").child(
            View::new()
                .class("flex flex-col")
                .child(View::new())
                .child(View::new())
                .child(TextField::new("next")),
        ),
    );
    slider(
        &mut core,
        &[0, 0, 0],
        serde_json::json!({"max": 31.0, "step": 3.0, "value": 6.0}),
        "",
    );
    slider(
        &mut core,
        &[0, 0, 1],
        serde_json::json!({"disabled": true}),
        "",
    );
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    let order = app.focus_order();
    assert_eq!(order.len(), 3);
    let id = order[1];
    assert!(app.focus_node(id));
    let scroll = app.scroll_offsets.clone();
    for (key, value) in [
        (ArrowRight, 9.0),
        (ArrowRight, 12.0),
        (ArrowUp, 15.0),
        (ArrowLeft, 12.0),
        (ArrowDown, 9.0),
        (Home, 0.0),
        (PageUp, 30.0),
        (PageDown, 0.0),
        (End, 31.0),
        (ArrowUp, 31.0),
        (ArrowLeft, 30.0),
        (ArrowLeft, 27.0),
    ] {
        assert!(app.apply_slider_key(Code(key)));
        assert_eq!(slider_props(&app, id)["value"], value);
        app.rebuild_scene_from_tree();
        assert_eq!(app.scroll_offsets, scroll);
    }
    for key in [Enter, Space, KeyA] {
        assert!(!app.apply_slider_key(Code(key)));
        assert_eq!(
            app.route_activation_key(Code(key), true, false, false),
            None
        );
    }
    app.ctrl_held = true;
    assert!(!app.apply_slider_key(Code(Home)));
    app.ctrl_held = false;
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node(), Some(order[2]));
    assert!(app.apply_tab_press(true));
    assert_eq!(app.focused_node(), Some(id));
}

#[test]
fn slider_raw_props_grab_offset_and_disabled_capture_use_live_state() {
    use crate::platform::{KeyCode, PhysicalKey};
    use serde_json::json;

    let mut core = Mikui::new();
    let tree = core.tree_mut();
    let mut props = json!({"min": -50, "max": 50, "step": 1, "value": 0,
        "x": 12, "y": 8, "width": 122, "height": 24, "extra": ["keep"]});
    let id = tree
        .push_custom(tree.root(), "slider", props.clone(), "")
        .unwrap();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    assert_eq!(
        app.hit_tests[0].rect,
        Rect::new(Point::new(12.0, 8.0), Size::new(122.0, 24.0))
    );
    let press = Point::new(78.0, 20.0);
    app.pointer.update_cursor_raw(78.0, 20.0);
    assert!(app.update_hovered_node());
    assert_eq!(app.hovered_node, Some(id));
    app.pointer.update_cursor_raw(20.0, 20.0);
    assert!(app.update_hovered_node());
    assert_eq!(app.hovered_node, None);
    assert!(app.handle_mouse_press(press, std::time::Instant::now()));
    assert_eq!(slider_props(&app, id), props);
    assert!(app.update_slider_drag(Point::new(88.0, 20.0)));
    props["value"] = json!(10.0);
    assert_eq!(slider_props(&app, id), props);
    assert!(!app.handle_mouse_release(Point::new(200.0, 40.0)));
    assert_eq!(app.focused_node(), Some(id));
    assert!(app.apply_slider_key(PhysicalKey::Code(KeyCode::ArrowRight)));
    props["value"] = json!(11.0);
    assert_eq!(slider_props(&app, id), props);
    assert!(app.handle_mouse_press(Point::new(84.0, 20.0), std::time::Instant::now()));
    props["disabled"] = json!(true);
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_custom_props(id, &props);
    assert!(!app.apply_slider_key(PhysicalKey::Code(KeyCode::End)));
    assert!(!app.update_slider_drag(press));
    assert!(app.update_frame());
    assert_eq!(app.focused_node(), None);
    assert!(app.slider_drag.is_none());
    assert!(!app.focus_node(id));
    assert_eq!(slider_props(&app, id), props);
    assert!(!app.handle_mouse_release(press));
    props["disabled"] = json!(false);
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_custom_props(id, &props);
    assert!(app.update_frame());
    assert_eq!(app.focused_node(), None);
    assert!(app.handle_mouse_press(press, std::time::Instant::now()));
    app.core().unwrap().borrow_mut().tree_mut().remove_node(id);
    assert!(app.update_frame());
    assert!(app.slider_drag.is_none());
    assert_eq!(app.focused_node(), None);
}

#[test]
fn slider_tiny_allocations_and_high_contrast_stay_inside_the_hit_box() {
    let theme = WgpuTheme::dark().with_high_contrast();
    let style = theme.retained_slider();
    assert_eq!(style.track_stroke, theme.tokens.border);
    assert_eq!(style.filled_fill, theme.tokens.primary);
    assert_ne!(style.thumb_fill, style.thumb_stroke);
    for class in ["w-1 h-1", "w-12 h-2", "w-80"] {
        for value in [0.0, 1.0] {
            let mut core = Mikui::new();
            crate::slider_input::push_custom_slider(
                &mut core,
                None,
                serde_json::json!({"value": value}),
                class,
            );
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            app.set_theme(theme);
            app.set_surface_size(80, 48, 1.0);
            assert!(app.update_frame());
            let hit = app.hit_tests[0].clone();
            assert!(hit.rect.width_end() <= 80.0);
            let travel = hit.value_rect.unwrap();
            assert!(travel.size.width > 0.0);
            assert!(app.focus_node(hit.node));
            assert!(app.update_frame());
            assert_eq!(app.hit_tests, std::slice::from_ref(&hit));
            let scene = &app.scene().primitives;
            let ring = match &scene[3..] {
                [Primitive::Quad(q)] => q.rect,
                [Primitive::PushClip(clip), Primitive::Quad(q), Primitive::PopClip] => {
                    assert_eq!(*clip, hit.rect);
                    q.rect.intersect(*clip)
                }
                _ => panic!("missing slider focus ring"),
            };
            assert_eq!(ring, ring.intersect(hit.rect));
            let center = travel.origin.x + value * travel.size.width;
            assert_eq!(crate::components::slider_fraction_at(travel, center), value);
        }
    }
}
