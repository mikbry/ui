//! Host adapter and optional real offscreen acceptance for the bounded journey.
use super::*;
use field_guide::{FieldGuide, ENTRIES, FOCUS_FILL};
use mikui_graphics::{types::Affine2, Primitive};

#[cfg(feature = "game")]
#[path = "gamepad_acceptance.rs"]
mod gamepad_acceptance;

fn scene(app: &HostApp) -> Scene {
    build_hud_scene(
        app.viewport,
        0.0,
        &app.hud,
        &app.theme,
        world_labels::cube_mvp(app.viewport, 0.0),
        &mut WorldAnchorLayout::default(),
    )
}

fn intent(app: &mut HostApp, intent: NavigationIntent) {
    assert!(!app.handle_intent(intent, app.tooltip_updated_at));
}

fn highlights(scene: &Scene) -> Vec<Rect> {
    scene
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::Quad(q) if q.fill == FOCUS_FILL => Some(q.rect),
            _ => None,
        })
        .collect()
}

/// Observe the emitted transform scopes, independently of the host's fit math.
fn painted_rects(scene: &Scene) -> Vec<(&Primitive, Rect)> {
    let mut stack = vec![Affine2::IDENTITY];
    let mut clips = Vec::new();
    let mut rects = Vec::new();
    for primitive in &scene.primitives {
        let transform = *stack.last().unwrap();
        let rect = match primitive {
            Primitive::PushTransform(t) => {
                stack.push(transform.compose(&Affine2::around_pivot(t.pivot, t.rotation, t.scale)));
                continue;
            }
            Primitive::PopTransform => {
                assert!(stack.len() > 1);
                stack.pop();
                continue;
            }
            Primitive::PushClip(rect) => {
                let mut clip = transform.transform_rect_bounds(*rect);
                if let Some(parent) = clips.last() {
                    clip = intersect(clip, *parent);
                }
                clips.push(clip);
                continue;
            }
            Primitive::PopClip => {
                assert!(clips.pop().is_some());
                continue;
            }
            Primitive::Quad(q) => q.rect,
            Primitive::Text(t) => t.rect,
            _ => continue,
        };
        let mut painted = transform.transform_rect_bounds(rect);
        if let Some(clip) = clips.last() {
            painted = intersect(painted, *clip);
        }
        if painted.size.width > 0.0 && painted.size.height > 0.0 {
            rects.push((primitive, painted));
        }
    }
    assert_eq!(stack.len(), 1, "balanced transform scopes");
    assert!(clips.is_empty(), "balanced clip scopes");
    rects
}

fn intersect(a: Rect, b: Rect) -> Rect {
    let origin = Point::new(a.origin.x.max(b.origin.x), a.origin.y.max(b.origin.y));
    Rect::new(
        origin,
        Size::new(
            (a.width_end().min(b.width_end()) - origin.x).max(0.0),
            (a.height_end().min(b.height_end()) - origin.y).max(0.0),
        ),
    )
}

pub(super) fn painted_highlights(scene: &Scene) -> Vec<Rect> {
    painted_rects(scene)
        .into_iter()
        .filter_map(|(p, rect)| {
            matches!(p, Primitive::Quad(q) if q.fill == FOCUS_FILL).then_some(rect)
        })
        .collect()
}

fn assert_focus(app: &HostApp, index: usize, detail: bool) -> Scene {
    assert_eq!(app.hud.overlay, OverlayState::Collection);
    assert_eq!(app.hud.field_guide.menu.selected_index(), Some(index));
    assert_eq!(app.hud.field_guide.detail, detail);
    let scene = scene(app);
    let focus = highlights(&scene);
    assert_eq!(
        focus.len(),
        1,
        "exactly one visible focus in the active scope"
    );
    assert_eq!(
        painted_highlights(&scene).len(),
        1,
        "focus survives transforms and clips"
    );
    let rect = field_guide_rect(app.viewport, &app.theme);
    let bounds = if detail {
        rect
    } else {
        FieldGuide::list_rect(rect)
    };
    assert!(focus[0].origin.x >= bounds.origin.x && focus[0].origin.y >= bounds.origin.y);
    assert!(
        focus[0].width_end() <= bounds.width_end() && focus[0].height_end() <= bounds.height_end()
    );
    let expected_label = if detail {
        "Back to field guide"
    } else {
        app.hud.field_guide.menu.items()[index].label()
    };
    assert!(scene.primitives.iter().any(|p| matches!(p, Primitive::Text(t)
        if t.content == expected_label && t.rect.origin.y >= focus[0].origin.y && t.rect.height_end() <= focus[0].height_end())));
    if detail {
        assert!(scene
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::Text(t) if t.content == ENTRIES[index].1)));
    } else {
        assert!(scene
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::PushClip(r) if *r == bounds)));
        let row_labels = scene
            .primitives
            .iter()
            .filter(|p| {
                matches!(p, Primitive::Text(t)
            if app.hud.field_guide.menu.items().iter().any(|item| item.label() == t.content))
            })
            .count();
        assert!(
            row_labels <= bounds.size.height as usize / 40 + 4,
            "bounded overscan"
        );
        assert!(
            row_labels < ENTRIES.len(),
            "collection is longer than its window"
        );
    }
    // Test actual screen bounds of the entire pause chrome, including detail
    // text and Back. Base/world HUD geometry is owned by gameplay, not this fit.
    let mut overlay = Scene::new(app.viewport);
    draw_pause_overlay(&mut overlay, app.viewport, &app.hud, &app.theme);
    for (primitive, painted) in painted_rects(&overlay) {
        if matches!(primitive, Primitive::Text(_) | Primitive::Quad(_)) {
            assert!(
                painted.origin.x >= -0.001 && painted.origin.y >= -0.001,
                "{primitive:?} -> {painted:?}"
            );
            assert!(
                painted.width_end() <= app.viewport.width + 0.001
                    && painted.height_end() <= app.viewport.height + 0.001,
                "{primitive:?} -> {painted:?} in {:?}",
                app.viewport
            );
        }
    }
    assert!(!scene
        .primitives
        .iter()
        .any(|p| matches!(p, Primitive::Text(t) if t.content == QUIT_TOOLTIP)));
    scene
}

fn enter(app: &mut HostApp, send: &mut impl FnMut(&mut HostApp, NavigationIntent)) {
    for action in [
        NavigationIntent::Back,
        NavigationIntent::Next,
        NavigationIntent::Next,
        NavigationIntent::Activate,
    ] {
        send(app, action);
    }
    assert_focus(app, 0, false);
}

fn tour(mut send: impl FnMut(&mut HostApp, NavigationIntent)) {
    let mut app = HostApp::new();
    app.viewport = Size::new(1280.0, 800.0);
    // Change the preexisting Settings through the same adapter before entering.
    for action in [
        NavigationIntent::Back,
        NavigationIntent::Next,
        NavigationIntent::Activate,
        NavigationIntent::Activate,
        NavigationIntent::Next,
        NavigationIntent::Activate,
        NavigationIntent::Back,
        NavigationIntent::Next,
        NavigationIntent::Activate,
    ] {
        send(&mut app, action);
    }
    assert_focus(&app, 0, false);
    assert!(app.hud.mute);
    assert_eq!((app.hud.volume, app.hud.quality), (0.65, 2));
    for index in 1..ENTRIES.len() {
        send(&mut app, NavigationIntent::Next);
        assert_focus(&app, index, false);
    }
    let rect = field_guide_rect(app.viewport, &app.theme);
    let offset = app.hud.field_guide.scroll_for(rect).offset();
    assert!(
        offset > FieldGuide::list_rect(rect).size.height,
        "focus crossed a whole page"
    );
    let list_focus = highlights(&scene(&app));
    send(&mut app, NavigationIntent::Activate);
    assert_focus(&app, ENTRIES.len() - 1, true);
    for action in [NavigationIntent::Next, NavigationIntent::Previous] {
        send(&mut app, action);
        assert_focus(&app, ENTRIES.len() - 1, true);
    }
    send(&mut app, NavigationIntent::Back);
    assert_eq!(
        highlights(&assert_focus(&app, ENTRIES.len() - 1, false)),
        list_focus
    );
    assert_eq!(app.hud.field_guide.scroll_for(rect).offset(), offset);
    send(&mut app, NavigationIntent::Activate);
    send(&mut app, NavigationIntent::Activate); // Focused detail Back control.
    assert_focus(&app, ENTRIES.len() - 1, false);
    send(&mut app, NavigationIntent::Back);
    assert_eq!(app.hud.overlay, OverlayState::Open);
    assert!(app.hud.menu.is_selected(COLLECTION_ROW));
    send(&mut app, NavigationIntent::Activate);
    assert_focus(&app, ENTRIES.len() - 1, false);
    assert_eq!(app.hud.field_guide.scroll_for(rect).offset(), offset);
    send(&mut app, NavigationIntent::Next); // Last list control is Back.
    assert_focus(&app, ENTRIES.len(), false);
    send(&mut app, NavigationIntent::Next); // Forward wrap reveals the top.
    assert_focus(&app, 0, false);
    assert_eq!(app.hud.field_guide.scroll_for(rect).offset(), 0.0);
    send(&mut app, NavigationIntent::Previous); // Reverse wrap reveals the bottom.
    assert_focus(&app, ENTRIES.len(), false);
    send(&mut app, NavigationIntent::Activate);
    assert_eq!(app.hud.overlay, OverlayState::Open);
    assert!(app.hud.menu.is_selected(COLLECTION_ROW));
    assert_eq!(highlights(&scene(&app)).len(), 1);
    assert!(app.hud.mute);
    assert_eq!((app.hud.volume, app.hud.quality), (0.65, 2));
    // Resume preserves settings too; a fresh pause still starts on Resume.
    for action in [NavigationIntent::Back, NavigationIntent::Back] {
        send(&mut app, action);
    }
    assert!(app.hud.menu.is_selected(0));
}

#[test]
fn collection_typed_intent_journey_at_handheld_size() {
    tour(intent);
}

#[test]
fn collection_winit_adapter_journey_at_handheld_size() {
    tour(|app, action| {
        let key = match action {
            NavigationIntent::Next => NamedKey::ArrowDown,
            NavigationIntent::Previous => NamedKey::ArrowUp,
            NavigationIntent::Activate => NamedKey::Space,
            NavigationIntent::Back => NamedKey::Escape,
        };
        assert!(!app.handle_host_key(
            &WinitKey::Named(key),
            PhysicalKey::Unidentified(winit::keyboard::NativeKeyCode::Unidentified),
            app.tooltip_updated_at
        ));
    });
}

#[cfg(feature = "game")]
#[test]
fn collection_gilrs_adapter_journey_and_stick() {
    use gilrs::Button;
    tour(|app, action| {
        let button = match action {
            NavigationIntent::Next => Button::DPadDown,
            NavigationIntent::Previous => Button::DPadUp,
            NavigationIntent::Activate => Button::South,
            NavigationIntent::Back => Button::East,
        };
        assert!(!app.handle_gamepad_button(button, app.tooltip_updated_at));
    });
    let mut app = HostApp::new();
    enter(&mut app, &mut intent);
    let mut stick = controller::VerticalStick::default();
    for index in 1..ENTRIES.len() {
        assert_eq!(stick.update(0.0), None);
        intent(&mut app, stick.update(-0.7).unwrap());
        assert_eq!(stick.update(-1.0), None);
        assert_focus(&app, index, false);
    }
    app.hud.composed.open();
    app.handle_gamepad_button(Button::South, app.tooltip_updated_at);
    assert_focus(&app, ENTRIES.len() - 1, false);
    app.on_focus_lost();
    for button in [Button::DPadDown, Button::South, Button::Start, Button::East] {
        app.handle_gamepad_button(button, app.tooltip_updated_at);
        assert_focus(&app, ENTRIES.len() - 1, false);
    }
    app.window_focused = true;
    assert!(!app.handle_gamepad_button(Button::Start, app.tooltip_updated_at));
    assert_eq!(app.hud.overlay, OverlayState::Open);
}

#[test]
fn collection_overlay_and_blur_gate_navigation_without_losing_state() {
    let mut app = HostApp::new();
    app.viewport = Size::new(1280.0, 800.0);
    enter(&mut app, &mut intent);
    assert!(!app.handle_host_key(
        &WinitKey::Character("m".into()),
        PhysicalKey::Code(KeyCode::KeyM),
        app.tooltip_updated_at
    ));
    assert!(!app.hud.mute, "collection owns its input scope");
    for _ in 0..ENTRIES.len() - 1 {
        intent(&mut app, NavigationIntent::Next);
    }
    for detail in [false, true] {
        if detail {
            intent(&mut app, NavigationIntent::Activate);
        }
        let rect = field_guide_rect(app.viewport, &app.theme);
        let offset = app.hud.field_guide.scroll_for(rect).offset();
        app.hud.composed.open();
        assert!(
            highlights(&scene(&app)).is_empty(),
            "underlying focus is suppressed"
        );
        intent(&mut app, NavigationIntent::Next);
        intent(&mut app, NavigationIntent::Activate);
        assert!(!app.hud.composed.is_open());
        assert_focus(&app, ENTRIES.len() - 1, detail);
        app.hud.composed.open();
        intent(&mut app, NavigationIntent::Back);
        assert_focus(&app, ENTRIES.len() - 1, detail);
        app.on_focus_lost();
        for action in [
            NavigationIntent::Next,
            NavigationIntent::Previous,
            NavigationIntent::Activate,
            NavigationIntent::Back,
        ] {
            intent(&mut app, action);
            assert_focus(&app, ENTRIES.len() - 1, detail);
        }
        assert!(!app.handle_host_key(
            &WinitKey::Character("m".into()),
            PhysicalKey::Code(KeyCode::KeyM),
            app.tooltip_updated_at
        ));
        assert!(!app.hud.mute);
        assert_eq!(app.hud.field_guide.scroll_for(rect).offset(), offset);
        app.window_focused = true;
        assert_focus(&app, ENTRIES.len() - 1, detail);
    }
    intent(&mut app, NavigationIntent::Back);
    // Reflow a scrolled list, then return to handheld without hiding focus.
    for size in [Size::new(960.0, 720.0), Size::new(1280.0, 800.0)] {
        app.viewport = size;
        app.hud
            .field_guide
            .sync_viewport(field_guide_rect(size, &app.theme));
        assert_focus(&app, ENTRIES.len() - 1, false);
    }
}

// Around the advertised minimum, the old zero-row/detail-Back boundaries,
// hostile host sizes, and physical sizes whose DPI makes logical space smaller.
const RESIZE_CASES: [(u32, u32, f64); 19] = [
    (1280, 800, 1.0),
    (560, 420, 1.0),
    (559, 420, 1.0),
    (560, 419, 1.0),
    (559, 419, 1.0),
    (960, 159, 1.0),
    (960, 160, 1.0),
    (960, 167, 1.0),
    (960, 168, 1.0),
    (960, 169, 1.0),
    (960, 200, 1.0),
    (960, 227, 1.0),
    (960, 228, 1.0),
    (960, 229, 1.0),
    (320, 200, 1.0),
    (1120, 840, 2.0),
    (1118, 838, 2.0),
    (1280, 800, 2.0),
    (1, 1, 1.0),
];

#[test]
fn collection_resize_boundaries_preserve_active_list_and_detail_focus() {
    let mut app = HostApp::new();
    app.resize_hud(winit::dpi::PhysicalSize::new(1280, 800), 1.0);
    enter(&mut app, &mut intent);
    for index in 0..=ENTRIES.len() {
        for (width, height, dpi) in RESIZE_CASES {
            app.resize_hud(winit::dpi::PhysicalSize::new(width, height), dpi);
            assert_focus(&app, index, false);
            let before = scene(&app);
            if index < ENTRIES.len() {
                intent(&mut app, NavigationIntent::Activate);
                assert_focus(&app, index, true);
                // Resize while the detail Back control owns focus, then return.
                app.resize_hud(winit::dpi::PhysicalSize::new(960, 200), 1.0);
                assert_focus(&app, index, true);
                app.resize_hud(winit::dpi::PhysicalSize::new(width, height), dpi);
                assert_focus(&app, index, true);
                intent(&mut app, NavigationIntent::Activate);
                assert_focus(&app, index, false);
                assert_eq!(scene(&app).primitives, before.primitives);
            }
            // Minimize reports preserve the last valid scene and selection.
            for size in [(0, height), (width, 0), (0, 0)] {
                app.resize_hud(winit::dpi::PhysicalSize::new(size.0, size.1), dpi);
                assert_eq!(scene(&app).primitives, before.primitives);
            }
        }
        intent(&mut app, NavigationIntent::Next);
    }
    assert_focus(&app, 0, false); // Wrapped focus still works after all resizes.
    app.resize_hud(winit::dpi::PhysicalSize::new(1280, 800), 1.0);
    assert_eq!(pause_overlay_scale(app.viewport), 1.0);
    assert!(!scene(&app)
        .primitives
        .iter()
        .any(|p| matches!(p, Primitive::PushTransform(_))));
    assert_focus(&app, 0, false);
    intent(&mut app, NavigationIntent::Back);
    intent(&mut app, NavigationIntent::Back);
    assert_eq!(app.hud.overlay, OverlayState::Closed);
}

#[cfg(feature = "resolution-probe")]
mod optical {
    use super::*;

    const WIDTH: u32 = 1280;
    const HEIGHT: u32 = 800;
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

    #[cfg(feature = "game")]
    #[test]
    #[ignore = "requires an offscreen WGPU adapter"]
    fn gilrs_events_offscreen_focus_and_restore() {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("gilrs journey GPU adapter; no silent skip");
        println!(
            "gilrs_optical adapter={:?} viewport=1280x800 slug={} physical_input_exercised=false",
            adapter.get_info(),
            cfg!(feature = "slug")
        );
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let mut renderer = EmbeddedRenderer::new(&device, FORMAT, EmbeddedColorSpace::Linear);
        let mut scrolled = None;
        gamepad_acceptance::journey(|app, name| {
            #[cfg(feature = "slug")]
            renderer.set_slug_font(Some(app.hud_font_id));
            let frame = scene(app);
            let focus = painted_highlights(&frame);
            assert_eq!(focus.len(), 1);
            let pixels = render(&device, &queue, &mut renderer, app, &frame, (WIDTH, HEIGHT));
            let mut plain = frame.clone();
            plain
                .primitives
                .retain(|p| !matches!(p, Primitive::Quad(q) if q.fill == FOCUS_FILL));
            let unfocused = render(&device, &queue, &mut renderer, app, &plain, (WIDTH, HEIGHT));
            let mut changed = 0;
            for (index, (a, b)) in pixels.chunks(4).zip(unfocused.chunks(4)).enumerate() {
                if a != b {
                    changed += 1;
                    let x = (index as u32 % WIDTH) as f32;
                    let y = (index as u32 / WIDTH) as f32;
                    assert!(x >= focus[0].origin.x.floor() && x < focus[0].width_end().ceil());
                    assert!(y >= focus[0].origin.y.floor() && y < focus[0].height_end().ceil());
                }
            }
            assert!(changed > 1000, "visible focus from gilrs event journey");
            match name {
                "02-scrolled" => scrolled = Some(pixels.clone()),
                "04-canceled" | "05-confirmed-back" | "06-refocused" => {
                    assert_eq!(Some(&pixels), scrolled.as_ref(), "restored frame: {name}");
                }
                _ => {}
            }
            println!("gilrs_optical frame={name} focus_pixels={changed}");
        });
    }

    #[test]
    #[ignore = "requires an offscreen WGPU adapter"]
    fn keyboard_offscreen_focus_after_success_and_cancel() {
        use crate::host_keyboard_acceptance as keyboard;
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("keyboard GPU adapter; no silent skip");
        println!("keyboard_optical adapter={:?} slug={} physical_input_exercised=false os_keyboard_exercised=false",
            adapter.get_info(), cfg!(feature = "slug"));
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let mut renderer = EmbeddedRenderer::new(&device, FORMAT, EmbeddedColorSpace::Linear);
        let mut app = HostApp::new();
        keyboard::enter(&mut app);
        #[cfg(feature = "slug")]
        renderer.set_slug_font(Some(app.hud_font_id));
        let mut capture = |app: &HostApp, name: &str| {
            let frame = keyboard::scene(app);
            let focus = keyboard::assert_focus(app);
            let pixels = render(&device, &queue, &mut renderer, app, &frame, (WIDTH, HEIGHT));
            let mut plain = frame.clone();
            plain
                .primitives
                .retain(|p| !matches!(p, Primitive::Quad(q) if q.fill == FOCUS_FILL));
            let unfocused = render(&device, &queue, &mut renderer, app, &plain, (WIDTH, HEIGHT));
            let mut changed = 0;
            for (index, (a, b)) in pixels.chunks(4).zip(unfocused.chunks(4)).enumerate() {
                if a != b {
                    changed += 1;
                    let x = (index as u32 % WIDTH) as f32;
                    let y = (index as u32 / WIDTH) as f32;
                    assert!(x >= focus.origin.x.floor() && x < focus.width_end().ceil());
                    assert!(y >= focus.origin.y.floor() && y < focus.height_end().ceil());
                }
            }
            assert!(changed > 1000, "visible focus around embedded field");
            let mut no_value = frame.clone();
            no_value.primitives.retain(|p|
                !matches!(p, Primitive::Text(t) if t.content == app.hud.call_sign.display().text()));
            let no_value = render(
                &device,
                &queue,
                &mut renderer,
                app,
                &no_value,
                (WIDTH, HEIGHT),
            );
            let label_pixels = pixels
                .chunks(4)
                .zip(no_value.chunks(4))
                .filter(|(a, b)| a != b)
                .count();
            assert!(label_pixels > 20, "field value reaches GPU pixels");
            if let Some(dir) = std::env::var_os("MIKUI_KEYBOARD_CAPTURE_DIR") {
                std::fs::create_dir_all(&dir).unwrap();
                let path = std::path::Path::new(&dir).join(format!("{name}.png"));
                let mut encoder =
                    png::Encoder::new(std::fs::File::create(path).unwrap(), WIDTH, HEIGHT);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(&pixels)
                    .unwrap();
            }
            println!(
                "keyboard_optical frame={name} focus_pixels={changed} value_pixels={label_pixels}"
            );
            pixels
        };
        let initial = capture(&app, "01-initial");
        let now = app.tooltip_updated_at;
        intent(&mut app, NavigationIntent::Activate);
        app.poll_keyboard(now + Duration::from_millis(500));
        capture(&app, "02-preedit");
        intent(&mut app, NavigationIntent::Back);
        assert_eq!(
            capture(&app, "03-canceled"),
            initial,
            "cancel restores exact field and focus pixels"
        );
        intent(&mut app, NavigationIntent::Activate);
        app.poll_keyboard(now + Duration::from_millis(500));
        app.poll_keyboard(now + Duration::from_millis(1000));
        assert_eq!(app.hud.call_sign.value.text(), "Rover");
        let success = capture(&app, "04-success");
        intent(&mut app, NavigationIntent::Activate);
        app.poll_keyboard(now + Duration::from_millis(500));
        app.on_focus_lost();
        app.window_focused = true;
        assert_eq!(
            capture(&app, "05-blur-canceled"),
            success,
            "blur cancels draft and restores focus"
        );
    }

    /// Real EmbeddedRenderer pixels, with an independent focus-removal comparison.
    /// Optional PNGs: MIKUI_COLLECTION_CAPTURE_DIR=/path/to/output.
    #[test]
    #[ignore = "requires an offscreen WGPU adapter"]
    fn collection_offscreen_focus_and_restore() {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("collection GPU adapter; no silent skip");
        let info = adapter.get_info();
        println!(
            "collection_optical adapter={} backend={:?} device_type={:?} viewport=1280x800 slug={}",
            info.name,
            info.backend,
            info.device_type,
            cfg!(feature = "slug")
        );
        #[cfg(feature = "game")]
        match gilrs::Gilrs::new() {
            Ok(input) => println!(
                "controller_inventory connected={} physical_input_exercised=false",
                input.gamepads().count()
            ),
            Err(error) => {
                println!("controller_inventory unavailable={error} physical_input_exercised=false")
            }
        }
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let mut renderer = EmbeddedRenderer::new(&device, FORMAT, EmbeddedColorSpace::Linear);
        let mut app = HostApp::new();
        app.viewport = Size::new(WIDTH as f32, HEIGHT as f32);
        #[cfg(feature = "slug")]
        renderer.set_slug_font(Some(app.hud_font_id));
        enter(&mut app, &mut intent);
        let mut capture = |app: &HostApp, name: &str, target_size: (u32, u32)| {
            let frame = scene(app);
            let focus = painted_highlights(&frame);
            assert_eq!(focus.len(), 1);
            let pixels = render(&device, &queue, &mut renderer, app, &frame, target_size);
            let mut plain = frame.clone();
            plain
                .primitives
                .retain(|p| !matches!(p, Primitive::Quad(q) if q.fill == FOCUS_FILL));
            let unfocused = render(&device, &queue, &mut renderer, app, &plain, target_size);
            let mut changed = 0;
            for (index, (a, b)) in pixels.chunks(4).zip(unfocused.chunks(4)).enumerate() {
                if a != b {
                    changed += 1;
                    let x = (index as u32 % target_size.0) as f32 * app.viewport.width
                        / target_size.0 as f32;
                    let y = (index as u32 / target_size.0) as f32 * app.viewport.height
                        / target_size.1 as f32;
                    assert!(x >= focus[0].origin.x.floor() && x < focus[0].width_end().ceil());
                    assert!(y >= focus[0].origin.y.floor() && y < focus[0].height_end().ceil());
                }
            }
            assert!(
                changed as f32
                    > focus[0].size.width * focus[0].size.height * target_size.0 as f32
                        / app.viewport.width
                        * target_size.1 as f32
                        / app.viewport.height
                        * 0.75,
                "painted focus is visible and unclipped"
            );
            // Prove the selected label reaches pixels too, including the detail
            // Back control under the fallback scale (both text/chrome lanes).
            let selected_label = if app.hud.field_guide.detail {
                "Back to field guide"
            } else {
                app.hud.field_guide.menu.items()[app.hud.field_guide.menu.selected_index().unwrap()]
                    .label()
            };
            let mut no_label = frame.clone();
            no_label
                .primitives
                .retain(|p| !matches!(p, Primitive::Text(t) if t.content == selected_label));
            let unlabelled = render(&device, &queue, &mut renderer, app, &no_label, target_size);
            let mut label_pixels = 0;
            for (index, (a, b)) in pixels.chunks(4).zip(unlabelled.chunks(4)).enumerate() {
                if a != b {
                    label_pixels += 1;
                    let x = (index as u32 % target_size.0) as f32 * app.viewport.width
                        / target_size.0 as f32;
                    let y = (index as u32 / target_size.0) as f32 * app.viewport.height
                        / target_size.1 as f32;
                    assert!(
                        x >= focus[0].origin.x.floor() && x < focus[0].width_end().ceil(),
                        "label outside focus: {name}"
                    );
                    assert!(
                        y >= focus[0].origin.y.floor() && y < focus[0].height_end().ceil(),
                        "label outside focus: {name}"
                    );
                }
            }
            assert!(
                label_pixels > 8,
                "selected label must paint visible pixels: {name}"
            );
            #[cfg(feature = "slug")]
            assert!(renderer.last_frame_slug_bytes() > 0);
            assert!(renderer.last_frame_ui_vertex_bytes() > 0);
            if let Some(output) = std::env::var_os("MIKUI_COLLECTION_CAPTURE_DIR") {
                let output = std::path::PathBuf::from(output);
                std::fs::create_dir_all(&output).unwrap();
                let file = std::fs::File::create(output.join(format!("{name}.png"))).unwrap();
                let mut png =
                    png::Encoder::new(std::io::BufWriter::new(file), target_size.0, target_size.1);
                png.set_color(png::ColorType::Rgba);
                png.set_depth(png::BitDepth::Eight);
                png.write_header()
                    .unwrap()
                    .write_image_data(&pixels)
                    .unwrap();
            }
            println!("collection_optical frame={name} target={target_size:?} logical={:?} focus_pixels={changed} label_pixels={label_pixels}", app.viewport);
            pixels
        };
        capture(&app, "01-list-top", (WIDTH, HEIGHT));
        for _ in 1..ENTRIES.len() {
            intent(&mut app, NavigationIntent::Next);
        }
        let list = capture(&app, "02-list-scrolled", (WIDTH, HEIGHT));
        intent(&mut app, NavigationIntent::Activate);
        capture(&app, "03-detail", (WIDTH, HEIGHT));
        intent(&mut app, NavigationIntent::Back);
        assert_eq!(
            capture(&app, "04-detail-back", (WIDTH, HEIGHT)),
            list,
            "restored list pixels"
        );
        app.hud.composed.open();
        assert!(highlights(&scene(&app)).is_empty());
        intent(&mut app, NavigationIntent::Back);
        assert_eq!(
            capture(&app, "05-overlay-back", (WIDTH, HEIGHT)),
            list,
            "overlay restores list pixels"
        );
        app.on_focus_lost();
        for action in [
            NavigationIntent::Next,
            NavigationIntent::Activate,
            NavigationIntent::Back,
        ] {
            intent(&mut app, action);
        }
        app.window_focused = true;
        assert_eq!(
            capture(&app, "06-refocused", (WIDTH, HEIGHT)),
            list,
            "blur preserves list pixels"
        );
        for (width, height, dpi) in RESIZE_CASES
            .into_iter()
            .filter(|(w, h, _)| *w > 1 && *h > 1)
        {
            app.resize_hud(winit::dpi::PhysicalSize::new(width, height), dpi);
            assert_focus(&app, ENTRIES.len() - 1, false);
            let name = format!("resize-{width}x{height}-dpi{dpi}");
            let list = capture(&app, &format!("{name}-list"), (width, height));
            intent(&mut app, NavigationIntent::Activate);
            assert_focus(&app, ENTRIES.len() - 1, true);
            capture(&app, &format!("{name}-detail"), (width, height));
            app.resize_hud(winit::dpi::PhysicalSize::new(WIDTH, HEIGHT), 1.0);
            assert_focus(&app, ENTRIES.len() - 1, true);
            capture(&app, &format!("{name}-detail-grown"), (WIDTH, HEIGHT));
            app.resize_hud(winit::dpi::PhysicalSize::new(width, height), dpi);
            assert_focus(&app, ENTRIES.len() - 1, true);
            // Confirming the still-focused Back must restore exact list pixels.
            intent(&mut app, NavigationIntent::Activate);
            assert_eq!(
                capture(&app, &format!("{name}-back"), (width, height)),
                list
            );
            intent(&mut app, NavigationIntent::Next);
            assert_focus(&app, ENTRIES.len(), false);
            capture(&app, &format!("{name}-list-back"), (width, height));
            intent(&mut app, NavigationIntent::Previous);
        }
    }

    #[cfg(not(feature = "slug"))]
    #[test]
    #[ignore = "requires an offscreen WGPU adapter"]
    fn bitmap_hud_reuse_matches_fresh_pixels_across_selection_and_dpi() {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("HUD pixel comparison requires a GPU");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let new_renderer = || EmbeddedRenderer::new(&device, FORMAT, EmbeddedColorSpace::Linear);
        let mut renderer = new_renderer();
        let mut app = HostApp::new();
        app.viewport = Size::new(1920.0, 1080.0);
        app.hud.overlay = OverlayState::QuitConfirm;
        app.hud.menu.select_index(QUIT_ROW);
        maybe_fire_toast(
            &mut app.hud.toasts,
            &mut app.last_toast_at,
            &mut app.toast_cycle,
            0.0,
        );
        let mut previous = Vec::new();
        for (step, size) in [(1920, 1080), (1920, 1080), (1440, 810)]
            .into_iter()
            .enumerate()
        {
            if step == 1 {
                assert!(!app.handle_navigation(Key::Down));
            }
            let hud = scene(&app);
            let fresh = render(&device, &queue, &mut new_renderer(), &app, &hud, size);
            let changed = render(&device, &queue, &mut renderer, &app, &hud, size);
            let cold = renderer.last_frame_memory();
            assert!(cold.triangle_vertex_bytes > 0);
            assert_eq!(cold.triangle_cache_bytes, cold.triangle_vertex_bytes);
            assert!(fresh == changed, "stale geometry at step {step}");
            if step == 1 {
                let different = previous
                    .chunks(4)
                    .zip(changed.chunks(4))
                    .filter(|(a, b)| a != b)
                    .count();
                assert!(different > 0);
                println!("HUD selection changed {different} pixels");
            }
            let warm = render(&device, &queue, &mut renderer, &app, &scene(&app), size);
            assert!(warm == fresh, "warm pixel mismatch at step {step}");
            let memory = renderer.last_frame_memory();
            assert_eq!(memory.triangle_vertex_bytes, 0);
            assert_eq!(memory.triangle_reused_bytes, cold.triangle_vertex_bytes);
            assert_eq!(memory.ui_gpu_mem_bytes(), cold.ui_gpu_mem_bytes());
            previous = changed;
        }
    }

    fn render(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut EmbeddedRenderer,
        app: &HostApp,
        scene: &Scene,
        (width, height): (u32, u32),
    ) -> Vec<u8> {
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Collection acceptance target"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let padded_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Collection acceptance pixels"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        }));
        renderer.render_into(
            device,
            queue,
            &mut encoder,
            &view,
            (width, height),
            scene,
            &app.text_system,
        );
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            extent,
        );
        queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                sender.send(result).unwrap();
            });
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        receiver.recv().unwrap().unwrap();
        let pixels = readback
            .slice(..)
            .get_mapped_range()
            .unwrap()
            .chunks(padded_row as usize)
            .flat_map(|row| row[..width as usize * 4].iter().copied())
            .collect();
        readback.unmap();
        pixels
    }
}
