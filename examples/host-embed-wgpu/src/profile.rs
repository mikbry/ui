//! Bounded #230 stage attribution using #266/#745's public counters and queries.
//! This module is test-only; the live host and renderer are unchanged.

use super::*;

pub(super) const TEXT_LANE: &str = if cfg!(feature = "slug") {
    "slug"
} else {
    "bitmap"
};

pub(super) fn slug_cache_fields(embedded: &EmbeddedRenderer) -> String {
    #[cfg(feature = "slug")]
    let (allocated, used, paths) = {
        let cache = embedded.slug_geometry_cache_stats();
        (
            cache.gpu_allocated_bytes,
            cache.gpu_used_bytes,
            cache.cpu_path_bytes,
        )
    };
    #[cfg(not(feature = "slug"))]
    let (allocated, used, paths) = {
        let _ = embedded;
        (0, 0, 0)
    };
    format!(
        "slug_cache_allocated_bytes={allocated} slug_cache_used_bytes={used} slug_cpu_path_bytes={paths}"
    )
}

const WARM_FRAMES: usize = 60;
const MUTATION_FRAME: usize = WARM_FRAMES + 1;
const FRAME_COUNT: usize = 2 * WARM_FRAMES + 2;

fn phase(frame: usize) -> &'static str {
    match frame {
        0 => "cold",
        1..MUTATION_FRAME => "warm_before",
        MUTATION_FRAME => "mutation",
        _ => "warm_after",
    }
}

/// Run alone in a locked release build with WGPU_BACKEND=metal. Both the
/// default Slug feature and --no-default-features (bitmap) exercise this test.
#[test]
#[ignore = "requires a hardware GPU with timestamp queries; run alone in release"]
fn profile_embedded_hud_stages() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("stage profiling requires a hardware GPU");
    let info = adapter.get_info();
    assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: wgpu::Features::TIMESTAMP_QUERY,
        ..Default::default()
    }))
    .expect("stage profiling requires actual timestamp queries");
    let (width, height) = (1920, 1080);
    let viewport = Size::new(width as f32, height as f32);
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("HUD stage profile target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let (queries, resolve, readback) = make_gpu_timing_slot(&device);
    let period_ns = queue.get_timestamp_period();
    assert!(period_ns.is_finite() && period_ns > 0.0);
    let text_lane = TEXT_LANE;
    println!(
        "hud_stage_profile schema=4 mode=offscreen backend={:?} adapter={:?} text_lane={text_lane} target_px={width}x{height} scene_size={width}x{height} format={format:?} timestamp_period_ns={period_ns} cold_frames=1 warm_before_frames={WARM_FRAMES} mutation_frames=1 warm_after_frames={WARM_FRAMES} mutation=quit_selection_cancel_to_quit cpu_tessellate_ms=unavailable cpu_pack_ms=unavailable cpu_buffer_create_ms=unavailable cpu_pass_encode_ms=unavailable gpu_cube_ms=unavailable gpu_frame_ms=unavailable",
        info.backend, info.name
    );

    let mut host = HostApp::new();
    host.viewport = viewport;
    host.hud.overlay = OverlayState::QuitConfirm;
    host.hud.menu.select_index(QUIT_ROW);
    maybe_fire_toast(
        &mut host.hud.toasts,
        &mut host.last_toast_at,
        &mut host.toast_cycle,
        0.0,
    );
    let fixed_now = host.tooltip_updated_at;
    let mut embedded = EmbeddedRenderer::new(&device, format, EmbeddedColorSpace::Linear);
    #[cfg(feature = "slug")]
    embedded.set_slug_font(Some(host.hud_font_id));

    let mut previous_scene: Option<Scene> = None;
    let mut previous_end_tick = 0;
    for frame in 0..FRAME_COUNT {
        // Same maintenance calls and frozen clock every frame. Only frame 61
        // injects a real host navigation action; no activation/exit occurs.
        let update_start = Instant::now();
        if frame == MUTATION_FRAME {
            assert!(!host.handle_navigation(Key::Down));
        }
        maybe_fire_toast(
            &mut host.hud.toasts,
            &mut host.last_toast_at,
            &mut host.toast_cycle,
            0.0,
        );
        host.update_tooltip(fixed_now);
        let mvp = world_labels::cube_mvp(viewport, 0.0);
        let cpu_update_ms = update_start.elapsed().as_secs_f64() * 1000.0;

        let build_start = Instant::now();
        let scene = build_hud_scene(
            viewport,
            0.0,
            &host.hud,
            &host.theme,
            mvp,
            &mut host.world_anchor_layout,
        );
        let cpu_build_ms = build_start.elapsed().as_secs_f64() * 1000.0;

        // Verify the actual renderer input, rather than relying on a phase
        // label or on equal allocation sizes to prove unchanged geometry.
        if let Some(previous) = &previous_scene {
            assert_eq!(scene.viewport, previous.viewport);
            if frame == MUTATION_FRAME {
                assert_ne!(scene.primitives, previous.primitives);
            } else {
                assert_eq!(scene.primitives, previous.primitives);
            }
        }
        assert_eq!(host.hud.overlay, OverlayState::QuitConfirm);
        assert!(host
            .hud
            .quit_menu
            .is_selected(usize::from(frame >= MUTATION_FRAME)));

        let render_start = Instant::now();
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
        let encode_start = Instant::now();
        embedded.render_into_timed(
            &device,
            &queue,
            &mut encoder,
            &view,
            (width, height),
            &scene,
            &host.text_system,
            Some(wgpu::RenderPassTimestampWrites {
                query_set: &queries,
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: Some(1),
            }),
        );
        let cpu_encode_ms = encode_start.elapsed().as_secs_f64() * 1000.0;
        queue.submit([encoder.finish()]);
        let cpu_render_ms = render_start.elapsed().as_secs_f64() * 1000.0;

        // #266's Metal stale-query fix: resolve in a LATER submission. All
        // polling/mapping and logging are outside the measured CPU intervals.
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.resolve_query_set(&queries, 0..2, &resolve, 0);
        encoder.copy_buffer_to_buffer(&resolve, 0, &readback, 0, 16);
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..16);
        slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let mapped = slice.get_mapped_range().unwrap();
        let ticks: &[u64] = bytemuck::cast_slice(&mapped);
        let (begin_tick, end_tick) = (ticks[0], ticks[1]);
        drop(mapped);
        readback.unmap();
        assert!(begin_tick > previous_end_tick && end_tick > begin_tick);
        previous_end_tick = end_tick;
        let gpu_hud_ms = (end_tick - begin_tick) as f64 * f64::from(period_ns) / 1e6;

        let stats = FrameStats::new(
            &embedded,
            0.0,
            cpu_render_ms,
            cpu_encode_ms,
            GpuTimingStatus::Pending,
            u64::from(width * height) * 4,
        );
        let memory = stats.memory;
        let triangle_bytes = memory.triangle_vertex_bytes;
        let shadow_bytes = memory.shadow_vertex_bytes;
        let image_bytes = memory.image_vertex_bytes;
        let draw_bytes = memory.slug_draw_bytes;
        let geometry_upload = memory.slug_geometry_uploaded_bytes;
        let resident_bytes = memory.slug_geometry_resident_bytes;
        #[cfg(feature = "slug")]
        let slug_ms = stats.slug_prepare_ms;
        #[cfg(not(feature = "slug"))]
        let slug_ms = 0.0;
        #[cfg(feature = "slug")]
        let slug_fields = format!(
            "slug_prepare_ms={slug_ms:.6} {}",
            slug_cache_fields(&embedded)
        );
        #[cfg(not(feature = "slug"))]
        let slug_fields = format!(
            "slug_prepare_ms=unavailable {}",
            slug_cache_fields(&embedded)
        );
        // This selection mutation changes colors/vertices, not the glyph set.
        #[cfg(feature = "slug")]
        assert_eq!(geometry_upload > 0, frame == 0);

        // Geometry initialization excludes mask storage, texture uploads
        // and reserved capacities. The fixed HUD only uses the shared mask.
        let geometry_payload = triangle_bytes + shadow_bytes + image_bytes + geometry_upload;
        assert_eq!(
            memory.ui_gpu_mem_bytes(),
            triangle_bytes
                + memory.triangle_reused_bytes
                + shadow_bytes
                + draw_bytes
                + resident_bytes
                + memory.noop_clip_mask_bytes
        );
        assert!(cpu_encode_ms >= slug_ms);
        println!(
            "hud_stage_frame frame={frame} phase={} cpu_update_ms={cpu_update_ms:.6} cpu_build_ms={cpu_build_ms:.6} cpu_encode_ms={cpu_encode_ms:.6} ui_cpu_ms={:.6} cpu_render_ms={cpu_render_ms:.6} {slug_fields} cpu_encode_other_ms={:.6} gpu_hud_begin_tick={begin_tick} gpu_hud_end_tick={end_tick} gpu_hud_ms={gpu_hud_ms:.6} triangle_buffer_allocation_bytes={triangle_bytes} shadow_buffer_allocation_bytes={shadow_bytes} slug_draw_buffer_allocation_bytes={draw_bytes} triangle_geometry_init_bytes={triangle_bytes} shadow_geometry_init_bytes={shadow_bytes} image_geometry_init_bytes={image_bytes} slug_geometry_upload_bytes={geometry_upload} geometry_upload_bytes={geometry_payload} slug_geometry_resident_bytes={resident_bytes} {}",
            phase(frame),
            cpu_update_ms + cpu_build_ms + cpu_encode_ms,
            cpu_encode_ms - slug_ms,
            format_memory(&stats),
        );
        previous_scene = Some(scene);
    }
}
