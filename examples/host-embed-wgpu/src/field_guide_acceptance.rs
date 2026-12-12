//! Host adapter and optional real offscreen acceptance for the bounded journey.
use super::*;
use field_guide::{FieldGuide, ENTRIES, FOCUS_FILL};
use mikui_wgpu::Primitive;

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
    for primitive in &scene.primitives {
        if let Primitive::Text(t) = primitive {
            assert!(
                t.rect.origin.x >= 0.0 && t.rect.origin.y >= 0.0,
                "{}",
                t.content
            );
            assert!(
                t.rect.width_end() <= app.viewport.width
                    && t.rect.height_end() <= app.viewport.height,
                "{}",
                t.content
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

#[cfg(feature = "resolution-probe")]
mod optical {
    use super::*;

    const WIDTH: u32 = 1280;
    const HEIGHT: u32 = 800;
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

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
        let mut capture = |app: &HostApp, name: &str| {
            let frame = scene(app);
            let focus = highlights(&frame);
            assert_eq!(focus.len(), 1);
            let pixels = render(&device, &queue, &mut renderer, app, &frame);
            let mut plain = frame.clone();
            plain
                .primitives
                .retain(|p| !matches!(p, Primitive::Quad(q) if q.fill == FOCUS_FILL));
            let unfocused = render(&device, &queue, &mut renderer, app, &plain);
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
            assert!(
                changed as f32 > focus[0].size.width * focus[0].size.height * 0.75,
                "painted focus is visible and unclipped"
            );
            #[cfg(feature = "slug")]
            assert!(renderer.last_frame_slug_bytes() > 0);
            assert!(renderer.last_frame_ui_vertex_bytes() > 0);
            if let Some(output) = std::env::var_os("MIKUI_COLLECTION_CAPTURE_DIR") {
                let output = std::path::PathBuf::from(output);
                std::fs::create_dir_all(&output).unwrap();
                let file = std::fs::File::create(output.join(format!("{name}.png"))).unwrap();
                let mut png = png::Encoder::new(std::io::BufWriter::new(file), WIDTH, HEIGHT);
                png.set_color(png::ColorType::Rgba);
                png.set_depth(png::BitDepth::Eight);
                png.write_header()
                    .unwrap()
                    .write_image_data(&pixels)
                    .unwrap();
            }
            println!("collection_optical frame={name} focus_pixels={changed}");
            pixels
        };
        capture(&app, "01-list-top");
        for _ in 1..ENTRIES.len() {
            intent(&mut app, NavigationIntent::Next);
        }
        let list = capture(&app, "02-list-scrolled");
        intent(&mut app, NavigationIntent::Activate);
        capture(&app, "03-detail");
        intent(&mut app, NavigationIntent::Back);
        assert_eq!(
            capture(&app, "04-detail-back"),
            list,
            "restored list pixels"
        );
        app.hud.composed.open();
        assert!(highlights(&scene(&app)).is_empty());
        intent(&mut app, NavigationIntent::Back);
        assert_eq!(
            capture(&app, "05-overlay-back"),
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
            capture(&app, "06-refocused"),
            list,
            "blur preserves list pixels"
        );
    }

    fn render(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut EmbeddedRenderer,
        app: &HostApp,
        scene: &Scene,
    ) -> Vec<u8> {
        let extent = wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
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
        // 1280 * 4 is already aligned to COPY_BYTES_PER_ROW_ALIGNMENT.
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Collection acceptance pixels"),
            size: u64::from(WIDTH * HEIGHT * 4),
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
            (WIDTH, HEIGHT),
            scene,
            &app.text_system,
        );
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(WIDTH * 4),
                    rows_per_image: Some(HEIGHT),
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
        let pixels = readback.slice(..).get_mapped_range().unwrap().to_vec();
        readback.unmap();
        pixels
    }
}
