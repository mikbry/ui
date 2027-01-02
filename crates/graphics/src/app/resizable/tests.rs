#[cfg(winit_shell)]
use mikui_core::platform::window_event::{KeyCode, Touch};
use mikui_core::{
    components::{Button, LowerToTree, Mikui},
    headless::{PanelLimits, ResizableOrientation},
};

use super::*;
use crate::{components::label, Color, CornerRadii, Quad, WgpuRendererRegistry};

fn mount(app: &mut WgpuApp, parent: NodeId, axis: ResizableOrientation, rtl: bool) -> NodeId {
    let limits = PanelLimits {
        min: 20.0,
        max: 75.0,
    };
    app.mount_resizable(
        parent,
        "h-24",
        Resizable::new(axis, 40.0, limits, limits).unwrap(),
        rtl,
        |scene, theme, index, panel| {
            scene.quad(Quad {
                rect: panel.expand(12.0),
                fill: [Color::rgb(0.82, 0.90, 0.97), Color::rgb(0.91, 0.84, 0.97)][index],
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            label(
                scene,
                panel,
                ["Primary", "Secondary"][index],
                theme.body_style(),
            );
        },
    )
    .unwrap()
}

fn fixture(rtl: bool) -> (WgpuApp, NodeId, NodeId, [NodeId; 2]) {
    let mut core = Mikui::new();
    let registry = core.registry().clone();
    let tree = core.tree_mut();
    let parent = tree
        .push_view(tree.root(), "flex flex-col gap-4 p-4")
        .unwrap();
    let button = Button::new("Before split")
        .on_press(|| {})
        .lower_to_tree(tree, parent, &registry)
        .unwrap();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let first = mount(&mut app, parent, ResizableOrientation::Horizontal, rtl);
    let second = mount(&mut app, parent, ResizableOrientation::Vertical, false);
    (app, parent, button, [first, second])
}

fn scroll_fixture(viewport_class: &str) -> (WgpuApp, NodeId, NodeId) {
    let mut core = Mikui::new();
    let tree = core.tree_mut();
    let scroll = tree.push_scroll_area(tree.root(), viewport_class).unwrap();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let split = mount(&mut app, scroll, ResizableOrientation::Vertical, false);
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_class(split, "h-32 shrink-0")
        .unwrap();
    assert!(app.update_frame());
    (app, scroll, split)
}

fn divider(app: &WgpuApp, node: NodeId) -> Rect {
    app.hit_test_entries()
        .iter()
        .find(|hit| hit.node == node)
        .unwrap()
        .rect
}

fn key(
    app: &mut WgpuApp,
    code: KeyCode,
    logical: NamedKey,
    state: ElementState,
    repeat: bool,
) -> bool {
    app.resizable_key(PhysicalKey::Code(code), &Key::Named(logical), state, repeat)
}

fn touch(app: &mut WgpuApp, id: u64, phase: TouchPhase, point: Point) -> bool {
    let scale = app.cursor_scale_factor();
    app.route_resizable(&WindowEvent::Touch(Touch {
        device_id: DeviceId::dummy(),
        phase,
        location: PhysicalPosition::new(f64::from(point.x) * scale, f64::from(point.y) * scale),
        force: None,
        id,
    }))
}

#[test]
fn resizable_retained_drag_continues_and_commits_after_divider_is_clipped() {
    let (mut app, _, split) = scroll_fixture("h-16");
    let start = divider(&app, split).center();
    let beyond_clip = Point::new(start.x, start.y + 100.0);
    assert!(touch(&mut app, 1, TouchPhase::Started, start));
    assert!(touch(&mut app, 1, TouchPhase::Moved, beyond_clip));
    assert_eq!(app.resizable_sizes(split), Some([75.0, 25.0]));
    assert!(app.hit_test_entries().iter().all(|hit| hit.node != split));

    // The same pointer can bring the divider back through the clip.
    assert!(touch(&mut app, 1, TouchPhase::Moved, start));
    assert_eq!(app.resizable_sizes(split), Some([40.0, 60.0]));
    assert_eq!(divider(&app, split).center(), start);

    assert!(touch(&mut app, 1, TouchPhase::Moved, beyond_clip));
    assert!(touch(&mut app, 1, TouchPhase::Ended, beyond_clip));
    assert_eq!(app.resizable_sizes(split), Some([75.0, 25.0]));
    assert!(!touch(&mut app, 2, TouchPhase::Started, start));
}

#[test]
fn resizable_retained_tab_reveals_the_divider_and_enables_its_keys() {
    let (mut app, scroll, split) = scroll_fixture("h-10");
    let viewport = app.scroll_viewports[&scroll].rect;
    let divider_before = app
        .registry()
        .unwrap()
        .resizable
        .divider_rect(split)
        .unwrap();
    assert!(divider_before.origin.y >= viewport.height_end());
    assert!(app.hit_test_entries().iter().all(|hit| hit.node != split));

    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node, Some(scroll));
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node, Some(split));
    let expected = divider_before.height_end() - viewport.height_end();
    assert!((app.scroll_offsets[&scroll] - expected).abs() < 0.01);
    app.rebuild_scene_from_tree();
    let visible = divider(&app, split);
    assert_eq!(visible.size, divider_before.size);
    assert!((visible.height_end() - viewport.height_end()).abs() < 0.01);

    assert!(key(
        &mut app,
        KeyCode::ArrowUp,
        NamedKey::ArrowUp,
        ElementState::Pressed,
        false,
    ));
    assert_eq!(app.resizable_sizes(split), Some([35.0, 65.0]));
}

#[test]
fn resizable_retained_keys_follow_a_drag_that_shows_no_ring() {
    let (mut app, _, _, [horizontal, _]) = fixture(false);
    assert!(app.update_frame());
    let start = divider(&app, horizontal).center();
    assert!(touch(&mut app, 1, TouchPhase::Started, start));
    assert!(touch(&mut app, 1, TouchPhase::Ended, start));
    let core = app.core().unwrap();
    assert_eq!(app.focused_node, Some(horizontal));
    assert_eq!(app.interaction.ring_focus(core.borrow().tree()), None);
    let before = app.resizable_sizes(horizontal).unwrap();
    assert!(key(
        &mut app,
        KeyCode::ArrowRight,
        NamedKey::ArrowRight,
        ElementState::Pressed,
        false,
    ));
    assert!(app.resizable_sizes(horizontal).unwrap()[0] > before[0]);
    // The key brings the ring.
    let core = app.core().unwrap();
    let ring = app.interaction.ring_focus(core.borrow().tree());
    assert_eq!(ring, Some(horizontal));
}

#[test]
fn resizable_retained_focus_uses_document_order_and_owns_key_releases() {
    let (mut app, _, button, [horizontal, vertical]) = fixture(true);
    assert!(app.update_frame());
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node, Some(button));
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node, Some(horizontal));
    assert!(app.update_frame());
    let left = |app: &mut WgpuApp, repeat| {
        key(
            app,
            KeyCode::ArrowLeft,
            NamedKey::ArrowLeft,
            ElementState::Pressed,
            repeat,
        )
    };
    app.resizable_input.modifiers = ModifiersState::ALT;
    assert!(!left(&mut app, false));
    app.resizable_input.modifiers = ModifiersState::empty();
    assert!(left(&mut app, false));
    assert!(left(&mut app, true));
    assert_eq!(app.resizable_sizes(horizontal), Some([50.0, 50.0]));

    let home =
        |app: &mut WgpuApp, state, repeat| key(app, KeyCode::Home, NamedKey::Home, state, repeat);
    assert!(home(&mut app, ElementState::Pressed, false));
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node, Some(vertical));
    assert!(home(&mut app, ElementState::Pressed, true));
    assert_eq!(app.resizable_sizes(vertical), Some([40.0, 60.0]));
    assert!(home(&mut app, ElementState::Released, false));
    assert!(app.apply_tab_press(true));
    assert_eq!(app.focused_node, Some(horizontal));
}

#[test]
fn resizable_retained_touch_keeps_ownership_across_resize_and_unmount() {
    let (mut app, parent, _, [horizontal, vertical]) = fixture(false);
    app.set_ui_scale(1.25);
    app.set_surface_size(1000, 800, 2.0);
    assert!(app.update_frame());
    let start = divider(&app, horizontal).center();
    let outside = Point::new(700.0, 500.0);
    assert!(touch(&mut app, 1, TouchPhase::Started, start));
    assert!(touch(&mut app, 2, TouchPhase::Moved, outside));
    assert!(touch(&mut app, 2, TouchPhase::Ended, outside));
    assert_eq!(app.resizable_sizes(horizontal), Some([40.0, 60.0]));
    assert!(touch(&mut app, 1, TouchPhase::Moved, outside));
    assert_eq!(app.resizable_sizes(horizontal), Some([75.0, 25.0]));
    assert!(touch(&mut app, 1, TouchPhase::Cancelled, outside));
    assert_eq!(app.resizable_sizes(horizontal), Some([40.0, 60.0]));

    assert!(touch(&mut app, 3, TouchPhase::Started, start));
    assert!(touch(&mut app, 3, TouchPhase::Moved, outside));
    app.set_surface_size(800, 700, 2.0);
    assert!(app.update_frame());
    assert_eq!(app.resizable_sizes(horizontal), Some([40.0, 60.0]));
    assert!(touch(&mut app, 3, TouchPhase::Ended, outside));

    let start = divider(&app, horizontal).center();
    assert!(touch(&mut app, 4, TouchPhase::Started, start));
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .remove_node(horizontal);
    assert!(app.update_frame());
    assert!(app
        .registry()
        .unwrap()
        .resizable
        .sizes(horizontal)
        .is_none());
    assert!(touch(&mut app, 4, TouchPhase::Ended, outside));
    assert_eq!(app.resizable_sizes(vertical), Some([40.0, 60.0]));
    let remounted = mount(&mut app, parent, ResizableOrientation::Horizontal, false);
    assert!(app.update_frame());
    let start = divider(&app, remounted).center();
    assert!(touch(&mut app, 5, TouchPhase::Started, start));
    assert!(touch(&mut app, 5, TouchPhase::Ended, outside));
    assert_eq!(app.resizable_sizes(remounted), Some([75.0, 25.0]));
}

#[test]
fn resizable_retained_touch_does_not_take_an_armed_button_press() {
    let (mut app, _, button, [horizontal, _]) = fixture(false);
    assert!(app.update_frame());
    let button_center = divider(&app, button).center();
    app.handle_mouse_press(button_center, std::time::Instant::now());
    assert_eq!(app.pointer.armed(), Some(button));
    let divider_center = divider(&app, horizontal).center();
    assert!(!touch(&mut app, 1, TouchPhase::Started, divider_center));
    assert_eq!(app.pointer.armed(), Some(button));
    assert!(app.handle_mouse_release(button_center));
    assert!(touch(&mut app, 2, TouchPhase::Started, divider_center));
}

#[test]
fn resizable_retained_mouse_routes_to_the_visible_divider_and_cancels_on_focus_loss() {
    let (mut app, _, _, [horizontal, _]) = fixture(false);
    assert!(app.update_frame());
    let device_id = DeviceId::dummy();
    let mouse = |state| WindowEvent::MouseInput {
        device_id,
        button: MouseButton::Left,
        state,
    };
    let cursor = |point: Point| WindowEvent::CursorMoved {
        device_id,
        position: PhysicalPosition::new(f64::from(point.x), f64::from(point.y)),
    };
    let start = divider(&app, horizontal).center();
    assert!(!app.route_resizable(&cursor(start)));
    // An unowned CursorMoved proceeds through the normal app pointer path.
    app.pointer.update_cursor(PhysicalPosition::new(
        f64::from(start.x),
        f64::from(start.y),
    ));
    assert!(app.route_resizable(&mouse(ElementState::Pressed)));
    assert!(app.route_resizable(&cursor(Point::new(1500.0, start.y))));
    assert_eq!(app.resizable_sizes(horizontal), Some([75.0, 25.0]));
    assert!(!app.route_resizable(&WindowEvent::Focused(false)));
    assert_eq!(app.resizable_sizes(horizontal), Some([40.0, 60.0]));
    assert!(!app.route_resizable(&mouse(ElementState::Released)));
}

#[cfg(feature = "offscreen")]
#[test]
#[ignore = "requires a real Metal or Vulkan adapter"]
fn resizable_retained_real_adapter_readback() -> Result<(), Box<dyn std::error::Error>> {
    use crate::{capture_scene_rgba, OffscreenRenderer};

    let (backend, expected) = if cfg!(target_os = "macos") {
        (wgpu::Backends::METAL, wgpu::Backend::Metal)
    } else {
        (wgpu::Backends::VULKAN, wgpu::Backend::Vulkan)
    };
    let (width, height) = (1000, 800);
    let gpu = OffscreenRenderer::with_backends(backend, width, height)?;
    assert_eq!(gpu.adapter_info().backend, expected);
    let (mut app, _, _, nodes) = fixture(false);
    #[cfg(feature = "slug")]
    let font = {
        use std::sync::Arc;
        let mut text = mikui_text::CompositeTextSystem::new();
        let face = text.register_sfnt_face(
            Arc::from(
                include_bytes!("../../../../text/tests/fixtures/lato/Lato-Regular.ttf").as_slice(),
            ),
            0,
        )?;
        app.set_text_system(Arc::new(text));
        app.set_slug_font_id(Some(face));
        Some(face)
    };
    #[cfg(not(feature = "slug"))]
    let font = None;
    app.set_ui_scale(1.25);
    app.set_surface_size(width, height, 2.0);
    assert!(app.update_frame());

    let capture = |app: &WgpuApp, font| {
        capture_scene_rgba(&gpu, app.scene(), app.text_system().as_ref(), font)
    };
    let initial = nodes.map(|node| divider(&app, node));
    let before = capture(&app, font)?;
    #[cfg(feature = "slug")]
    assert_ne!(
        before,
        capture(&app, None)?,
        "registered Slug text should change the readback"
    );

    for node in nodes {
        let start = divider(&app, node).center();
        let outside = Point::new(700.0, 500.0);
        assert!(touch(&mut app, 1, TouchPhase::Started, start));
        assert!(touch(&mut app, 1, TouchPhase::Ended, outside));
        assert_eq!(app.resizable_sizes(node), Some([75.0, 25.0]));
        for (code, named, sizes) in [
            (KeyCode::Home, NamedKey::Home, [25.0, 75.0]),
            (KeyCode::End, NamedKey::End, [75.0, 25.0]),
        ] {
            assert!(key(&mut app, code, named, ElementState::Pressed, false));
            assert_eq!(app.resizable_sizes(node), Some(sizes));
            assert!(key(&mut app, code, named, ElementState::Released, false));
        }
    }
    let after = capture(&app, font)?;
    let pixel = |rgba: &[u8], x: f32, y: f32| -> [u8; 4] {
        let index = ((y * 2.5) as usize * width as usize + (x * 2.5) as usize) * 4;
        rgba[index..index + 4].try_into().unwrap()
    };
    let background = pixel(&after, 2.0, 2.0);
    for (axis, node) in nodes.into_iter().enumerate() {
        let Point { x, y } = divider(&app, node).origin;
        assert_eq!(
            pixel(&after, x + 3.0, y + 3.0),
            background,
            "panel leaked under divider"
        );
        assert_eq!(
            pixel(&after, 10.0, y + 3.0),
            background,
            "panel overflow escaped its clip"
        );
        let (changed, secondary, primary) = if axis == 0 {
            ((x - 3.0, y + 3.0), (x + 28.0, y + 3.0), (20.0, y + 3.0))
        } else {
            (
                (x + 3.0, (initial[axis].height_end() + y) / 2.0),
                (x + 3.0, y + 28.0),
                (x + 3.0, y - 25.0),
            )
        };
        let primary = pixel(&after, primary.0, primary.1);
        let secondary = pixel(&after, secondary.0, secondary.1);
        assert_ne!(primary, secondary);
        assert_eq!(pixel(&after, changed.0, changed.1), primary);
        assert_eq!(pixel(&before, changed.0, changed.1), secondary);
    }
    Ok(())
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
fn appkit_at(point: Point) -> mikui_native::appkit::AppKitPointerPosition {
    mikui_native::appkit::AppKitPointerPosition {
        logical: [f64::from(point.x), f64::from(point.y)],
        scale_factor: 1.0,
    }
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
#[test]
fn appkit_pointer_drags_a_divider_past_its_clip_and_commits() {
    use mikui_native::appkit::AppKitInput;

    let (mut app, _, split) = scroll_fixture("h-16");
    let start = divider(&app, split).center();
    let beyond_clip = Point::new(start.x, start.y + 100.0);
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved {
        position: appkit_at(start),
    });
    app.dispatch_appkit_pointer(AppKitInput::PointerButton {
        position: appkit_at(start),
        button: 0,
        pressed: true,
    });
    assert!(
        app.resizable_input.press.is_some(),
        "the divider owns the press"
    );
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved {
        position: appkit_at(beyond_clip),
    });
    assert_eq!(app.resizable_sizes(split), Some([75.0, 25.0]));
    app.dispatch_appkit_pointer(AppKitInput::PointerButton {
        position: appkit_at(beyond_clip),
        button: 0,
        pressed: false,
    });
    assert!(app.resizable_input.press.is_none(), "release ends the drag");
    assert_eq!(app.resizable_sizes(split), Some([75.0, 25.0]));
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
#[test]
fn losing_the_key_window_cancels_an_appkit_divider_drag() {
    use mikui_native::appkit::AppKitInput;

    let (mut app, _, split) = scroll_fixture("h-16");
    let start = divider(&app, split).center();
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved {
        position: appkit_at(start),
    });
    app.dispatch_appkit_pointer(AppKitInput::PointerButton {
        position: appkit_at(start),
        button: 0,
        pressed: true,
    });
    assert!(app.resizable_input.press.is_some());
    app.reset_resizable_input();
    assert!(app.resizable_input.press.is_none());
}

/// #1240: the public `WgpuResizable::paint` draws the raw `--border` token
/// for an embedder's own target. The walker's call site knows its target: it
/// keeps the token on `SrgbDirect` and solves it on `Linear`.
#[test]
fn divider_is_the_raw_token_on_srgb_direct_and_solved_on_linear() {
    use crate::components::BlendSpace;
    use crate::scene::Primitive;

    let theme = WgpuTheme::dark();
    let token = theme.tokens.border;
    assert!(token.a < 1.0, "the dark divider token is translucent");
    let dividers = |scene: &Scene| -> Vec<Color> {
        scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) if q.stroke.is_none() && q.fill.with_alpha(token.a) == token => {
                    Some(q.fill)
                }
                _ => None,
            })
            .collect()
    };

    let limits = PanelLimits {
        min: 20.0,
        max: 75.0,
    };
    let mut split = crate::components::WgpuResizable::<u8>::new(
        Resizable::new(ResizableOrientation::Horizontal, 40.0, limits, limits).unwrap(),
        false,
    );
    let bounds = Rect::new(Point::new(0.0, 0.0), crate::types::Size::new(224.0, 100.0));
    split.set_bounds(bounds, bounds);
    let mut scene = Scene::new(bounds.size);
    split.paint(&mut scene, &theme, |_, _, _| {});
    assert_eq!(dividers(&scene), [token], "public paint keeps the token");

    let (mut app, _, _, [first, _]) = fixture(false);
    app.apply_theme(theme);
    assert!(app.update_frame());
    let walk = |space: BlendSpace| -> Vec<Color> {
        let core = app.core().unwrap().borrow();
        let options = crate::walker::WalkOptions {
            viewport: app.scene.viewport,
            theme,
            text_system: app.text_system.as_ref(),
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: space,
        };
        let out =
            crate::walk_app_tree(core.tree(), app.registry.as_ref().unwrap(), &options).unwrap();
        assert!(out.layouts.iter().any(|layout| layout.node == first));
        dividers(&out.scene)
    };

    let srgb = walk(BlendSpace::SrgbDirect);
    assert_eq!(srgb, [token, token], "SrgbDirect keeps the CSS alpha");

    let solved = crate::theme::stroke_for_blend_space(
        token,
        Color::TRANSPARENT,
        crate::walker::seed_ambient_background(&theme, None),
        BlendSpace::Linear,
    );
    assert!(solved.a < token.a, "Linear solves the 10% border down");
    assert_eq!(walk(BlendSpace::Linear), [solved, solved]);
}

/// #1236: a replaced tree takes its dividers with it, not what the mouse and
/// the keyboard are doing. The next press needs no mouse move first.
#[cfg(winit_shell)]
#[test]
fn a_replaced_tree_keeps_the_mouse_and_the_modifiers() {
    let (mut app, _, split) = scroll_fixture("h-16");
    let start = divider(&app, split).center();
    let device_id = DeviceId::dummy();
    let scale = app.cursor_scale_factor();
    let position = PhysicalPosition::new(f64::from(start.x) * scale, f64::from(start.y) * scale);
    let mouse = |state| WindowEvent::MouseInput {
        device_id,
        button: MouseButton::Left,
        state,
    };
    app.route_resizable(&WindowEvent::CursorMoved {
        device_id,
        position,
    });
    app.pointer.update_cursor(position);
    assert!(app.route_resizable(&mouse(ElementState::Pressed)));
    app.resizable_input.modifiers = ModifiersState::ALT;
    app.menubars.escape_held = true;

    let mut next = Mikui::new();
    let tree = next.tree_mut();
    let scroll = tree.push_scroll_area(tree.root(), "h-16").unwrap();
    *app.core().unwrap().borrow_mut() = next;
    let split = mount(&mut app, scroll, ResizableOrientation::Vertical, false);
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_class(split, "h-32 shrink-0")
        .unwrap();
    assert!(app.update_frame());

    assert!(app.resizable_input.press.is_none());
    assert_eq!(app.resizable_input.modifiers, ModifiersState::ALT);
    assert!(app.menubars.escape_held);
    assert_eq!(divider(&app, split).center(), start);
    assert!(app.route_resizable(&mouse(ElementState::Pressed)));
}
