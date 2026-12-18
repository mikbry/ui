//! Bounded #464 layer integration through the public host-texture seam.
use super::*;
use crate::EmbeddedLayerError as E;

pub(super) fn quantize(mut p: [f64; 4], format: wgpu::TextureFormat) -> [f64; 4] {
    for c in &mut p[..3] {
        *c = reference_load(reference_store(*c, format), format);
    }
    p[3] = (p[3] * 255.0).round() / 255.0;
    p
}

pub(super) fn source_over(
    color: [f64; 4],
    background: [f64; 4],
    format: wgpu::TextureFormat,
) -> [f64; 4] {
    let mut p = [0.0; 4];
    for i in 0..3 {
        p[i] = reference_decode(color[i]) * color[3] + background[i] * (1.0 - color[3]);
    }
    p[3] = color[3] + background[3] * (1.0 - color[3]);
    quantize(p, format)
}

// Independent premultiplied CSS endpoint interpolation, expressed as weighted
// endpoint colors/alphas rather than calling shader/present/Color helpers.
pub(super) fn group(
    layer: [f64; 4],
    bg: [f64; 4],
    opacity: f64,
    format: wgpu::TextureFormat,
) -> [f64; 4] {
    let enabled_alpha = layer[3] + bg[3] * (1.0 - layer[3]);
    let alpha = (1.0 - opacity) * bg[3] + opacity * enabled_alpha;
    let mut p = [0.0; 4];
    if alpha > 0.0 {
        for i in 0..3 {
            let enabled = layer[i] + bg[i] * (1.0 - layer[3]);
            let a = if bg[3] > 0.0 {
                reference_encode(bg[i] / bg[3]) * bg[3]
            } else {
                0.0
            };
            let b = if enabled_alpha > 0.0 {
                reference_encode(enabled / enabled_alpha) * enabled_alpha
            } else {
                0.0
            };
            p[i] = reference_decode(((1.0 - opacity) * a + opacity * b) / alpha) * alpha;
        }
    }
    p[3] = alpha;
    quantize(p, format)
}

pub(super) fn expected_bytes(
    p: [f64; 4],
    format: wgpu::TextureFormat,
    present_alpha: Option<bool>,
) -> [u8; 4] {
    let mut bytes = [0; 4];
    bytes[3] = (p[3] * 255.0).round() as u8;
    for i in 0..3 {
        bytes[i] = if let Some(transparent) = present_alpha {
            let c = if transparent {
                if p[3] > 0.0 {
                    reference_encode(p[i] / p[3]) * p[3]
                } else {
                    0.0
                }
            } else {
                reference_encode(p[i])
            };
            reference_store(c, LINEAR)
        } else {
            reference_store(p[i], format)
        };
    }
    bytes
}

pub(super) fn host_clear(
    encoder: &mut wgpu::CommandEncoder,
    device: &wgpu::Device,
    target: &wgpu::Texture,
    color: [f64; 4],
    samples: u32,
) {
    let view = target.create_view(&Default::default());
    let color = wgpu::Color {
        r: color[0],
        g: color[1],
        b: color[2],
        a: color[3],
    };
    if samples == 1 {
        clear(encoder, &view, color);
        return;
    }
    let msaa = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("#464 host-owned MSAA before embedded layers"),
        size: target.size(),
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format: target.format(),
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let msaa_view = msaa.create_view(&Default::default());
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &msaa_view,
            depth_slice: None,
            resolve_target: Some(&view),
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(color),
                store: wgpu::StoreOp::Discard,
            },
        })],
        ..Default::default()
    }));
}

#[test]
fn linear_layers_match_css_alpha_and_live_backdrop_after_host_resolve() {
    let host = harness();
    let mut records = Vec::new();
    for format in [LINEAR, SRGB] {
        let target = texture(host.device(), format);
        let mut renderer = EmbeddedRenderer::new(host.device(), format, EmbeddedColorSpace::Linear);
        for samples in [1, 4] {
            for alpha in [0.0, 0.5, 1.0] {
                for opacity in [0.0, 0.5, 1.0] {
                    let background = [
                        reference_decode(0.2) * alpha,
                        reference_decode(0.4) * alpha,
                        reference_decode(0.7) * alpha,
                        alpha,
                    ];
                    let mut scene = Scene::new(Size::new(W as f32, H as f32));
                    // This earlier translucent UI is part of the live backdrop.
                    let bounds = rect(96.0, 24.0, 64.0, 96.0);
                    quad(&mut scene, bounds, Color::rgba(0.7, 0.2, 0.3, 0.5));
                    scene.push_layer_with_opacity(bounds, opacity as f32);
                    quad(&mut scene, bounds, Color::rgba(0.25, 0.5, 0.75, 0.5));
                    quad(
                        &mut scene,
                        rect(120.0, 48.0, 24.0, 24.0),
                        Color::rgba(0.8, 0.3, 0.1, 0.4),
                    );
                    scene.pop_layer();
                    // A second group must use the first group's result.
                    scene.push_layer_with_opacity(rect(120.0, 48.0, 24.0, 24.0), 0.5);
                    quad(
                        &mut scene,
                        rect(120.0, 48.0, 24.0, 24.0),
                        Color::rgba(0.1, 0.8, 0.4, 0.5),
                    );
                    scene.pop_layer();
                    quad(
                        &mut scene,
                        rect(140.0, 96.0, 8.0, 8.0),
                        Color::rgb(0.0, 1.0, 0.0),
                    );
                    let mut previous = None;
                    for _ in 0..2 {
                        let mut encoder = host.device().create_command_encoder(&Default::default());
                        host_clear(&mut encoder, host.device(), &target, background, samples);
                        renderer
                            .render_into_with_layers(
                                host.device(),
                                host.queue(),
                                &mut encoder,
                                &target,
                                &scene,
                                &BitmapTextSystem::new(),
                            )
                            .unwrap();
                        host.queue().submit([encoder.finish()]);
                        let bytes = raw(&host, &target);
                        if let Some(previous) = &previous {
                            assert_eq!(previous, &bytes, "warm repeat");
                        }
                        previous = Some(bytes);
                    }
                    let bytes = previous.unwrap();
                    let background = quantize(background, format);
                    let live = source_over([0.7, 0.2, 0.3, 0.5], background, format);
                    let layer = source_over([0.25, 0.5, 0.75, 0.5], [0.0; 4], format);
                    let overlap = source_over([0.8, 0.3, 0.1, 0.4], layer, format);
                    let first = group(overlap, live, opacity, format);
                    let second = group(
                        source_over([0.1, 0.8, 0.4, 0.5], [0.0; 4], format),
                        first,
                        0.5,
                        format,
                    );
                    let expected = [background, group(layer, live, opacity, format), second];
                    let positions = [(8, 8), (104, 32), (128, 56)];
                    let mut probes = Vec::new();
                    let mut raw_error = 0;
                    let mut alpha_error = 0;
                    for (p, (x, y)) in expected.into_iter().zip(positions) {
                        let actual = pixel(&bytes, x, y);
                        let predicted = expected_bytes(p, format, None);
                        assert!(max_delta(&actual,&predicted)<=2,"{format:?} {samples}x a={alpha} o={opacity}: {actual:?} expected {predicted:?}");
                        assert!(actual[3].abs_diff(predicted[3]) <= 1);
                        raw_error = raw_error.max(max_delta(&actual, &predicted));
                        alpha_error = alpha_error.max(actual[3].abs_diff(predicted[3]));
                        probes.push(actual);
                    }
                    assert_eq!(pixel(&bytes, 144, 100), [0, 255, 0, 255]);
                    let transparent = alpha < 1.0;
                    let display = present(&host, &target, false, transparent, false);
                    let display_srgb = present(&host, &target, true, transparent, false);
                    assert!(max_delta(&display, &display_srgb) <= 1);
                    if transparent {
                        assert!(display.chunks(4).all(|p| p[..3].iter().all(|c| *c <= p[3])));
                    }
                    let mut display_error = 0;
                    for (p, (x, y)) in expected.into_iter().zip(positions) {
                        let predicted = expected_bytes(p, format, Some(transparent));
                        display_error =
                            display_error.max(max_delta(&pixel(&display, x, y), &predicted));
                        assert!(
                            max_delta(&pixel(&display, x, y), &predicted) <= 3,
                            "display {format:?} {alpha} {opacity}: {:?} expected {predicted:?}",
                            pixel(&display, x, y)
                        );
                    }
                    // Faults must fail the same measured positive predicate.
                    let wrong_bg = expected_bytes(
                        group(layer, background, opacity, format),
                        format,
                        Some(transparent),
                    );
                    let mut double_actual = None;
                    let mut opaque_actual = None;
                    if opacity == 0.5 {
                        assert!(
                            max_delta(&pixel(&display, 104, 32), &wrong_bg) > 8,
                            "stale/clear backdrop negative must separate"
                        );
                        let double = present(&host, &target, true, transparent, true);
                        double_actual = Some(pixel(&double, 104, 32));
                        assert!(
                            max_delta(&pixel(&double, 104, 32), &pixel(&display, 104, 32)) > 16
                        );
                        if alpha == 0.0 {
                            let opaque = present(&host, &target, true, false, false);
                            opaque_actual = Some(pixel(&opaque, 104, 32));
                            assert!(
                                max_delta(&pixel(&opaque, 104, 32), &pixel(&display, 104, 32)) > 8,
                                "opaque negative {format:?}: {:?} vs {:?}",
                                pixel(&opaque, 104, 32),
                                pixel(&display, 104, 32)
                            );
                        }
                    }
                    let mut wrong_actual = None;
                    if opacity == 0.5 {
                        // Deliberately omit the preceding destination draw:
                        // this composites over the stale host clear instead.
                        let wrong_target = texture(host.device(), format);
                        let mut wrong_scene = scene.clone();
                        wrong_scene.primitives.remove(0);
                        let mut encoder = host.device().create_command_encoder(&Default::default());
                        host_clear(
                            &mut encoder,
                            host.device(),
                            &wrong_target,
                            background,
                            samples,
                        );
                        renderer
                            .render_into_with_layers(
                                host.device(),
                                host.queue(),
                                &mut encoder,
                                &wrong_target,
                                &wrong_scene,
                                &BitmapTextSystem::new(),
                            )
                            .unwrap();
                        host.queue().submit([encoder.finish()]);
                        let wrong = present(&host, &wrong_target, false, transparent, false);
                        let actual = pixel(&wrong, 104, 32);
                        assert!(max_delta(&actual, &wrong_bg) <= 3);
                        assert!(max_delta(&actual, &pixel(&display, 104, 32)) > 8);
                        wrong_actual = Some(actual);
                    }
                    records.push(serde_json::json!({"format":format!("{format:?}"),"host_samples":samples,"backdrop_alpha":alpha,"opacity":opacity,"raw":probes,"raw_expected":expected.map(|p|expected_bytes(p,format,None)),"display_expected":expected.map(|p|expected_bytes(p,format,Some(transparent))),"raw_oracle_max_error":raw_error,"alpha_oracle_max_error":alpha_error,"display_oracle_max_error":display_error,"display":positions.map(|(x,y)|pixel(&display,x,y)),"double_transfer_actual":double_actual,"opaque_present_actual":opaque_actual,"wrong_background_expected":wrong_bg,"wrong_background_actual":wrong_actual}));
                }
            }
        }
        renderer.release_layer_resources();
    }
    eprintln!(
        "PRECISION_EMBEDDED_SCOPE_JSON={}",
        serde_json::json!({"adapter":format!("{:?}",host.adapter_info()),"slug_feature":cfg!(feature="slug"),"cases":records})
    );
}

#[test]
fn checked_layer_seams_refuse_before_recording_or_allocating() {
    let host = harness();
    let target = texture(host.device(), SRGB);
    let view = target.create_view(&Default::default());
    let mut renderer = EmbeddedRenderer::new(host.device(), SRGB, EmbeddedColorSpace::Linear);
    let mut encoder = host.device().create_command_encoder(&Default::default());
    clear(&mut encoder, &view, wgpu::Color::BLUE);
    let bounds = rect(16.0, 16.0, 32.0, 32.0);
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    scene.push_layer_with_opacity(bounds, 0.0);
    quad(&mut scene, bounds, Color::rgb(1.0, 1.0, 1.0));
    scene.pop_layer();
    assert_eq!(
        renderer.try_render_into(
            host.device(),
            host.queue(),
            &mut encoder,
            &view,
            (W, H),
            &scene,
            &BitmapTextSystem::new()
        ),
        Err(E::ReadableTargetRequired)
    );
    for invalid in [
        vec![crate::Primitive::PopLayer],
        vec![
            scene.primitives[0].clone(),
            scene.primitives[0].clone(),
            crate::Primitive::PopLayer,
            crate::Primitive::PopLayer,
        ],
        vec![scene.primitives[0].clone()],
    ] {
        let mut bad = Scene::new(scene.viewport);
        bad.primitives = invalid;
        assert_eq!(
            renderer.render_into_with_layers(
                host.device(),
                host.queue(),
                &mut encoder,
                &target,
                &bad,
                &BitmapTextSystem::new()
            ),
            Err(E::InvalidLayerScopes)
        );
    }
    let bad_texture = |samples, usage| {
        host.device().create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: target.size(),
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: SRGB,
            usage,
            view_formats: &[],
        })
    };
    for (bad, error) in [
        (
            bad_texture(1, wgpu::TextureUsages::RENDER_ATTACHMENT),
            E::MissingUsage,
        ),
        (
            bad_texture(4, wgpu::TextureUsages::RENDER_ATTACHMENT),
            E::UnsupportedShape,
        ),
        (texture(host.device(), LINEAR), E::DestinationFormatMismatch),
    ] {
        assert_eq!(
            renderer.render_into_with_layers(
                host.device(),
                host.queue(),
                &mut encoder,
                &bad,
                &scene,
                &BitmapTextSystem::new()
            ),
            Err(error)
        );
    }
    assert_eq!(renderer.last_frame_ui_vertex_bytes(), 0);

    host.queue().submit([encoder.finish()]);
    assert!(raw(&host, &target).chunks(4).all(|p| p == [0, 0, 255, 255]));
    // Plain drawing through the texture seam must match the legacy dispatcher.
    let mut plain = Scene::new(scene.viewport);
    quad(&mut plain, bounds, Color::rgba(0.25, 0.5, 0.75, 0.5));
    let control = texture(host.device(), SRGB);
    let mut encoder = host.device().create_command_encoder(&Default::default());
    clear(
        &mut encoder,
        &control.create_view(&Default::default()),
        wgpu::Color::BLUE,
    );
    renderer.render_into(
        host.device(),
        host.queue(),
        &mut encoder,
        &control.create_view(&Default::default()),
        (W, H),
        &plain,
        &BitmapTextSystem::new(),
    );
    renderer
        .render_into_with_layers(
            host.device(),
            host.queue(),
            &mut encoder,
            &target,
            &plain,
            &BitmapTextSystem::new(),
        )
        .unwrap();
    host.queue().submit([encoder.finish()]);
    assert_eq!(raw(&host, &target), raw(&host, &control));
    // Correct zero-opacity white over blue through the readable seam.
    let mut encoder = host.device().create_command_encoder(&Default::default());
    clear(&mut encoder, &view, wgpu::Color::BLUE);
    renderer
        .render_into_with_layers(
            host.device(),
            host.queue(),
            &mut encoder,
            &target,
            &scene,
            &BitmapTextSystem::new(),
        )
        .unwrap();
    host.queue().submit([encoder.finish()]);
    assert!(raw(&host, &target).chunks(4).all(|p| p == [0, 0, 255, 255]));
}

#[test]
fn walked_disabled_button_inside_container_and_clip_uses_actual_host_background() {
    use crate::bridge::WgpuRendererRegistry;
    use crate::walker::{walk_app_tree_cached_with_capabilities, WalkCache, WalkOptions};
    use mikui_core::components::{Button, Mikui, View};
    use mikui_runtime::ButtonVariant;
    use std::collections::HashMap;
    let host = harness();
    let bitmap = BitmapTextSystem::new();
    #[cfg(feature = "slug")]
    let mut fonts = mikui_text::CompositeTextSystem::new();
    #[cfg(feature = "slug")]
    let face = fonts
        .register_sfnt_face(
            std::sync::Arc::from(
                include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf").as_slice(),
            ),
            0,
        )
        .unwrap();
    let mut lane_frames = Vec::new();
    for font_slug in [false, true] {
        if font_slug && !cfg!(feature = "slug") {
            continue;
        }
        let text: &dyn TextSystem = &bitmap;
        #[cfg(feature = "slug")]
        let text: &dyn TextSystem = if font_slug { &fonts } else { text };
        let mut lane_frame = Vec::new();
        for variant in [ButtonVariant::Primary, ButtonVariant::Outline] {
            let app = Mikui::new().child(
                View::new().child(
                    Button::new("Save changes")
                        .variant(variant)
                        .on_press(|| {})
                        .disabled(true),
                ),
            );
            let options = WalkOptions {
                viewport: Size::new(W as f32, H as f32),
                theme: crate::WgpuTheme::dark(),
                text_system: text,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &HashMap::new(),
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                // Deliberately wrong: the live GPU background is colored.
                root_backdrop: Some(Color::rgb(1.0, 1.0, 1.0)),
                blend_space: crate::components::BlendSpace::Linear,
            };
            let (walk, _) = walk_app_tree_cached_with_capabilities(
                app.tree(),
                &WgpuRendererRegistry::with_defaults(),
                &options,
                &mut WalkCache::new(),
                true,
            )
            .unwrap();
            assert!(walk
                .scene
                .primitives
                .iter()
                .any(|p| matches!(p, crate::Primitive::PushLayer(_))));
            let mut scene = Scene::new(options.viewport);
            scene.push_clip(rect(0.0, 0.0, 140.0, 32.0));
            scene.primitives.extend(walk.scene.primitives);
            scene.pop_clip();
            let mut children = scene.clone();
            children.primitives.retain(|p| {
                !matches!(
                    p,
                    crate::Primitive::PushLayer(_) | crate::Primitive::PopLayer
                )
            });
            for format in [LINEAR, SRGB] {
                let target = texture(host.device(), format);
                let scratch = texture(host.device(), format);
                let mut renderer =
                    EmbeddedRenderer::new(host.device(), format, EmbeddedColorSpace::Linear);
                #[cfg(feature = "slug")]
                if font_slug {
                    renderer.set_slug_font(Some(face));
                }
                let bg = [
                    reference_decode(0.2),
                    reference_decode(0.4),
                    reference_decode(0.7),
                    1.0,
                ];
                let mut encoder = host.device().create_command_encoder(&Default::default());
                host_clear(&mut encoder, host.device(), &target, bg, 4);
                host_clear(&mut encoder, host.device(), &scratch, [0.0; 4], 1);
                // Same enabled appearance, isolated to model the group equation
                // per pixel for glyph coverage, rather than a fixed screenshot.
                renderer
                    .try_render_into(
                        host.device(),
                        host.queue(),
                        &mut encoder,
                        &scratch.create_view(&Default::default()),
                        (W, H),
                        &children,
                        text,
                    )
                    .unwrap();
                renderer
                    .render_into_with_layers(
                        host.device(),
                        host.queue(),
                        &mut encoder,
                        &target,
                        &scene,
                        text,
                    )
                    .unwrap();
                host.queue().submit([encoder.finish()]);
                let layer = raw(&host, &scratch);
                let result = raw(&host, &target);
                let bg = quantize(bg, format);
                let mut ink = 0;
                for (p, l) in result.chunks(4).zip(layer.chunks(4)) {
                    let layer = [
                        reference_load(l[0], format),
                        reference_load(l[1], format),
                        reference_load(l[2], format),
                        f64::from(l[3]) / 255.0,
                    ];
                    let expected = expected_bytes(group(layer, bg, 0.5, format), format, None);
                    assert!(
                        max_delta(p, &expected) <= 2,
                        "walk {variant:?} slug={font_slug} {format:?}: {p:?} expected {expected:?}"
                    );
                    ink += usize::from(l[3] > 0);
                }
                assert!(ink > 100);
                assert!(
                    max_delta(&pixel(&result, 150, 16), &expected_bytes(bg, format, None)) <= 1
                );
                lane_frame.extend(result);
            }
        }
        lane_frames.push(lane_frame);
    }
    if lane_frames.len() == 2 {
        assert!(
            lane_frames[0]
                .iter()
                .zip(&lane_frames[1])
                .filter(|(a, b)| a != b)
                .count()
                > 50,
            "actual Slug and bitmap text must differ"
        );
    }
}

#[test]
fn group_preserves_ordered_image_shadow_and_vector_lanes() {
    let host = harness();
    for format in [LINEAR, SRGB] {
        let target = texture(host.device(), format);
        let scratch = texture(host.device(), format);
        let mut renderer = EmbeddedRenderer::new(host.device(), format, EmbeddedColorSpace::Linear);
        let image = super::super::image::upload_rgba8_srgb(
            host.device(),
            host.queue(),
            1,
            1,
            &[64, 128, 192, 128],
        );
        let image = renderer.register_texture(host.device(), &image);
        let mut children = scene(&crate::WgpuTheme::dark(), image.0);
        // Independent, readily quantized analytic witness; theme shadows stay
        // at their shipped values, including the linear8 precision limitation.
        children.shadow(crate::Shadow {
            rect: rect(144.0, 132.0, 32.0, 32.0),
            blur_radius: 2.0,
            spread: 0.0,
            color: Color::rgba(0.0, 0.0, 0.0, 0.5),
            corner_radii: CornerRadii::all(4.0),
            offset_x: 0.0,
            offset_y: 0.0,
        });
        let mut grouped = Scene::new(children.viewport);
        grouped.push_layer_with_opacity(rect(0.0, 0.0, W as f32, H as f32), 0.5);
        grouped.primitives.extend(children.primitives.clone());
        grouped.pop_layer();
        let bg = [
            reference_decode(0.3),
            reference_decode(0.5),
            reference_decode(0.7),
            1.0,
        ];
        let mut encoder = host.device().create_command_encoder(&Default::default());
        host_clear(&mut encoder, host.device(), &target, bg, 1);
        host_clear(&mut encoder, host.device(), &scratch, [0.0; 4], 1);
        renderer.render_into(
            host.device(),
            host.queue(),
            &mut encoder,
            &scratch.create_view(&Default::default()),
            (W, H),
            &children,
            &BitmapTextSystem::new(),
        );
        renderer
            .render_into_with_layers(
                host.device(),
                host.queue(),
                &mut encoder,
                &target,
                &grouped,
                &BitmapTextSystem::new(),
            )
            .unwrap();
        host.queue().submit([encoder.finish()]);
        let children = raw(&host, &scratch);
        let result = raw(&host, &target);
        for (p, l) in result.chunks(4).zip(children.chunks(4)) {
            let layer = [
                reference_load(l[0], format),
                reference_load(l[1], format),
                reference_load(l[2], format),
                f64::from(l[3]) / 255.0,
            ];
            let expected = expected_bytes(
                group(layer, quantize(bg, format), 0.5, format),
                format,
                None,
            );
            assert!(
                max_delta(p, &expected) <= 2,
                "mixed lanes {format:?}: {p:?} expected {expected:?}"
            );
        }
        assert_eq!(
            pixel(&children, 156, 28),
            [0, 255, 0, 255],
            "foreground after image"
        );
        assert_eq!(pixel(&children, 144, 16)[3], 0, "rounded image corner");
        assert!(
            pixel(&children, 156, 144)[3].abs_diff(77) <= 1,
            "analytic shadow alpha includes the existing 0.6 calibration"
        );
    }
}
