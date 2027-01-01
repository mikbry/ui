//! Native #464 consumer qualification: actual Card, readable host target,
//! independent spatial probes. No renderer/token/transfer defaults change.
use super::layers::{expected_bytes, group, host_clear, quantize, source_over};
use super::*;
use crate::Primitive;

const OUTSIDE: (u32, u32) = (8, 8);
const HALO: (u32, u32) = (96, 104);
const INTERIOR: (u32, u32) = (96, 80);

fn style(css: Option<f32>) -> crate::theme::CardStyle {
    let theme = crate::WgpuTheme::dark();
    let mut style = crate::render::card_shadow_fixture::shadowed_card(&theme);
    if let Some(css) = css {
        // Consumer override on the resolved style. Preserve both layers'
        // geometry and the 92%-opaque fill; undo the analytic lane's 0.6.
        let alpha = crate::types::linear_alpha_for_srgb_blend(
            Color::rgb(1.0, 1.0, 1.0),
            theme.tokens.surface,
            css,
        ) / 0.6;
        for layer in style.shadow.as_mut().unwrap() {
            layer.color = Color::rgba(1.0, 1.0, 1.0, alpha);
        }
    }
    style
}

fn card_scene(style: crate::theme::CardStyle, opacity: Option<f32>) -> Scene {
    let mut scene = Scene::new(Size::new(W as f32, H as f32));
    if let Some(opacity) = opacity {
        // Include the complete shadow footprint, not just the Card rect.
        scene.push_layer_with_opacity(rect(32.0, 24.0, 128.0, 96.0), opacity);
    }
    crate::components::card(&mut scene, rect(48.0, 40.0, 96.0, 64.0), style);
    // Text is spatially separate from the interior/halo witnesses.
    scene.text(Text {
        rect: rect(56.0, 48.0, 80.0, 28.0),
        content: "Card".into(),
        style: crate::TextStyle {
            font_size_px: 20.0,
            line_height_px: 24.0,
            ..crate::WgpuTheme::dark().body_style()
        },
    });
    if opacity.is_some() {
        scene.pop_layer();
    }
    let shadows: Vec<_> = scene
        .primitives
        .iter()
        .filter_map(|p| {
            if let Primitive::Shadow(s) = p {
                Some(s)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(shadows.len(), if style.shadow.is_some() { 2 } else { 0 });
    for (actual, expected) in shadows.iter().zip(style.shadow.into_iter().flatten()) {
        assert_eq!(actual.rect, rect(48.0, 40.0, 96.0, 64.0));
        assert_eq!(actual.color, expected.color);
        assert_eq!(actual.blur_radius, expected.blur_radius);
        assert_eq!(actual.spread, expected.spread);
    }
    #[cfg(feature = "slug")]
    assert!(scene
        .primitives
        .iter()
        .any(|p| matches!(p, Primitive::VectorPath(_))));
    #[cfg(not(feature = "slug"))]
    assert!(scene
        .primitives
        .iter()
        .any(|p| matches!(p, Primitive::Quad(_))));
    scene
}

// Scalar oracle at straight bottom-center pixels. Pixel centers, signed spread,
// analytic ramp, per-write quantization, fill-over-shadow coupling, and optional
// CSS group interpolation are explicit; no GPU vertices/pipelines are called.
fn expected(
    style: crate::theme::CardStyle,
    y: u32,
    opacity: Option<f32>,
    format: wgpu::TextureFormat,
) -> [u8; 4] {
    let surface = crate::WgpuTheme::dark().tokens.surface;
    let bg = source_over(
        [
            f64::from(surface.r),
            f64::from(surface.g),
            f64::from(surface.b),
            1.0,
        ],
        [0.0; 4],
        format,
    );
    let mut p = if opacity.is_some() { [0.0; 4] } else { bg };
    for layer in style.shadow.into_iter().flatten() {
        let distance = f64::from(y) + 0.5 - (104.0 + f64::from(layer.offset_y));
        let coverage = if y < 104 {
            1.0
        } else {
            1.0 - ((distance - f64::from(layer.spread) + 0.5)
                / (f64::from(layer.blur_radius) * 0.7 + 1.0))
                .clamp(0.0, 1.0)
        };
        p = source_over(
            [1.0, 1.0, 1.0, f64::from(layer.color.a) * 0.6 * coverage],
            p,
            format,
        );
    }
    if y < 104 {
        let c = style.fill;
        p = source_over(
            [
                f64::from(c.r),
                f64::from(c.g),
                f64::from(c.b),
                f64::from(c.a),
            ],
            p,
            format,
        );
    }
    if let Some(opacity) = opacity {
        // The native 1x compositor discards zero stored layer alpha. RGB's
        // finer sRGB quantization cannot recover coverage rounded to zero.
        p = if p[3] == 0.0 {
            bg
        } else {
            group(p, bg, f64::from(opacity), format)
        };
    }
    expected_bytes(p, format, Some(false))
}

fn ordered(bytes: &[u8]) -> bool {
    let [outside, halo, interior] = [OUTSIDE, HALO, INTERIOR].map(|(x, y)| pixel(bytes, x, y));
    (0..3).all(|c| outside[c] < halo[c] && halo[c] < interior[c])
}

fn exterior_peak(bytes: &[u8]) -> [u8; 3] {
    (24..120)
        .flat_map(|y| (32..160).map(move |x| (x, y)))
        .filter(|&(x, y)| !(48..144).contains(&x) || !(40..104).contains(&y))
        .map(|(x, y)| pixel(bytes, x, y))
        .fold([0; 3], |mut peak, p| {
            for c in 0..3 {
                peak[c] = peak[c].max(p[c]);
            }
            peak
        })
}

#[test]
fn native_card_halo_consumer_recipe_and_tuning_limits() {
    let host = harness();
    let device = host.device();
    let theme = crate::WgpuTheme::dark();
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
    let mut records = Vec::new();
    let mut bitmap_text: std::collections::HashMap<wgpu::TextureFormat, Vec<u8>> =
        std::collections::HashMap::new();
    for font_slug in [false, true] {
        if font_slug && !cfg!(feature = "slug") {
            continue;
        }
        let text: &dyn TextSystem = &bitmap;
        #[cfg(feature = "slug")]
        let text: &dyn TextSystem = if font_slug { &fonts } else { text };
        for format in [LINEAR, SRGB] {
            // Actual destination needs only RENDER_ATTACHMENT | COPY_SRC.
            // A separate host-owned sampling copy is solely for presentation.
            let descriptor = wgpu::TextureDescriptor {
                label: Some("#464 minimal readable Card host target"),
                size: wgpu::Extent3d {
                    width: W,
                    height: H,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            };
            let target = device.create_texture(&descriptor);
            let sampled = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("#464 explicit host presentation snapshot"),
                usage: USAGE | wgpu::TextureUsages::COPY_DST,
                ..descriptor
            });
            let mut renderer = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
            #[cfg(feature = "slug")]
            if font_slug {
                renderer.set_slug_font(Some(face));
            }
            for samples in [1, 4] {
                for (name, css) in [
                    ("no_shadow", Some(0.0)),
                    ("shipped", None),
                    ("css_01", Some(0.01)),
                    ("css_02", Some(0.02)),
                    ("css_025", Some(0.025)),
                    ("css_028", Some(0.028)),
                    ("css_03", Some(0.03)),
                    ("css_04", Some(0.04)),
                    ("css_05", Some(0.05)),
                    ("css_08", Some(0.08)),
                    ("css_12", Some(0.12)),
                    ("css_20", Some(0.20)),
                ] {
                    let mut style = style(css);
                    if name == "no_shadow" {
                        style.shadow = None;
                    }
                    for opacity in [None, Some(1.0), Some(0.5), Some(0.0)] {
                        if opacity == Some(0.0) && name != "css_03" {
                            continue;
                        }
                        let scene = card_scene(style, opacity);
                        let mut previous = None;
                        let mut oracle_max_delta = 0;
                        let mut present_view_max_delta = 0;
                        for _ in 0..2 {
                            let mut encoder = device.create_command_encoder(&Default::default());
                            let bg = theme.tokens.surface.to_linear_rgba();
                            host_clear(
                                &mut encoder,
                                device,
                                &target,
                                [f64::from(bg[0]), f64::from(bg[1]), f64::from(bg[2]), 1.0],
                                samples,
                            );
                            renderer
                                .render_into_with_layers(
                                    device,
                                    host.queue(),
                                    &mut encoder,
                                    &target,
                                    &scene,
                                    text,
                                )
                                .unwrap();
                            encoder.copy_texture_to_texture(
                                target.as_image_copy(),
                                sampled.as_image_copy(),
                                target.size(),
                            );
                            // Sole host submission for clear/resolve, UI and snapshot.
                            host.queue().submit([encoder.finish()]);
                            let storage = raw(&host, &target);
                            let display = present(&host, &sampled, false, false, false);
                            assert!(display.chunks(4).all(|p| p[3] == 255));
                            let hardware = present(&host, &sampled, true, false, false);
                            present_view_max_delta =
                                present_view_max_delta.max(max_delta(&display, &hardware));
                            assert!(
                                max_delta(&display, &hardware) <= 1,
                                "both present attachment views"
                            );
                            let outside = pixel(&display, OUTSIDE.0, OUTSIDE.1);
                            let baseline = expected_bytes(
                                quantize(
                                    [
                                        reference_decode(f64::from(theme.tokens.surface.r)),
                                        reference_decode(f64::from(theme.tokens.surface.g)),
                                        reference_decode(f64::from(theme.tokens.surface.b)),
                                        1.0,
                                    ],
                                    format,
                                ),
                                format,
                                Some(false),
                            );
                            assert_eq!(outside, baseline, "independent far field");
                            assert_eq!(
                                pixel(&display, 96, 116),
                                outside,
                                "independent bottom far field"
                            );
                            if name == "no_shadow" || opacity == Some(0.0) {
                                assert_eq!(pixel(&display, HALO.0, HALO.1), outside);
                                assert!(!ordered(&display));
                            }
                            if opacity == Some(0.0) {
                                assert!(display.chunks(4).all(|p| p == outside));
                            }
                            for y in [80, 104, 105, 106, 107, 108] {
                                let actual = pixel(&display, 96, y);
                                let predicted = expected(style, y, opacity, format);
                                oracle_max_delta =
                                    oracle_max_delta.max(max_delta(&actual, &predicted));
                                assert!(max_delta(&actual,&predicted)<=3,
                                    "{name} {format:?} opacity={opacity:?} y={y}: {actual:?} vs {predicted:?}");
                            }
                            // Strict measured predicate, no tolerance on either gap.
                            if format == SRGB
                                && (if opacity.is_some() {
                                    0.028..=0.03
                                } else {
                                    0.02..=0.03
                                })
                                .contains(&css.unwrap_or(0.0))
                                && opacity != Some(0.0)
                            {
                                assert!(
                                    ordered(&display),
                                    "bounded sRGB recipe: {name} {opacity:?}"
                                );
                                assert!(
                                    exterior_peak(&display)
                                        .iter()
                                        .zip(pixel(&display, INTERIOR.0, INTERIOR.1))
                                        .all(|(p, i)| *p < i),
                                    "entire exterior below interior: {name} {opacity:?}"
                                );
                            }
                            if name == "shipped" && format == LINEAR {
                                assert!(!ordered(&display), "legacy shipped precision control");
                            }
                            if format == SRGB && name == "css_08" {
                                assert!(!ordered(&display), "overstrong consumer negative");
                            }
                            if let Some((old_raw, old_display)) = &previous {
                                assert_eq!(old_raw, &storage, "warm raw repeat");
                                assert_eq!(old_display, &display, "warm display repeat");
                            }
                            previous = Some((storage, display));
                        }
                        let (storage, display) = previous.unwrap();
                        let mut transfer_controls = Vec::new();
                        if name == "css_03" && samples == 1 && opacity.is_none() {
                            // Control the historical view-only call for an unscoped Card.
                            let mut encoder = device.create_command_encoder(&Default::default());
                            let bg = theme.tokens.surface.to_linear_rgba();
                            host_clear(
                                &mut encoder,
                                device,
                                &target,
                                [f64::from(bg[0]), f64::from(bg[1]), f64::from(bg[2]), 1.0],
                                1,
                            );
                            renderer.render_into(
                                device,
                                host.queue(),
                                &mut encoder,
                                &target.create_view(&Default::default()),
                                (W, H),
                                &scene,
                                text,
                            );
                            host.queue().submit([encoder.finish()]);
                            assert_eq!(
                                raw(&host, &target),
                                storage,
                                "unscoped legacy view equivalence"
                            );
                            let crop: Vec<u8> = (48..76)
                                .flat_map(|y| {
                                    (56..136)
                                        .flat_map(move |x| (y * W + x) * 4..(y * W + x) * 4 + 4)
                                })
                                .map(|i| display[i as usize])
                                .collect();
                            if font_slug {
                                assert!(
                                    crop.iter()
                                        .zip(bitmap_text.get(&format).unwrap())
                                        .filter(|(a, b)| a != b)
                                        .count()
                                        > 50,
                                    "registered Slug text actually executes"
                                );
                            } else {
                                bitmap_text.insert(format, crop);
                            }
                            for (name, output_srgb) in
                                [("missing_encode", false), ("double_encode", true)]
                            {
                                let wrong = present(&host, &sampled, output_srgb, false, true);
                                let delta = max_delta(&display, &wrong);
                                assert!(delta > 16, "{name} transfer negative");
                                transfer_controls.push(serde_json::json!({"case":name,"max_delta":delta,
                                    "probes":([OUTSIDE,HALO,INTERIOR].map(|(x,y)|pixel(&wrong,x,y)))}));
                            }
                        }
                        let probes = [OUTSIDE, HALO, INTERIOR].map(|(x, y)| {
                            serde_json::json!({
                            "xy":[x,y],"raw":pixel(&storage,x,y),"display":pixel(&display,x,y)})
                        });
                        let peak = exterior_peak(&display);
                        records.push(serde_json::json!({
                            "font_slug":font_slug,"format":format!("{format:?}"),"host_samples":samples,
                            "case":name,"css_per_layer":css,"resolved_alpha":style.shadow.map(|s|s[0].color.a),
                            "group_opacity":opacity,"ordered":ordered(&display),"exterior_peak":peak,
                            "bounded_ordered":ordered(&display) && peak.iter().zip(pixel(&display,INTERIOR.0,INTERIOR.1)).all(|(p,i)| *p < i),
                            "probes":probes,"oracle_max_delta":oracle_max_delta,
                            "present_view_max_delta":present_view_max_delta,"transfer_controls":transfer_controls,
                            "bottom_row":(104..113).map(|y|pixel(&display,96,y)).collect::<Vec<_>>()
                        }));
                    }
                }
            }
            renderer.release_layer_resources();
        }
    }
    eprintln!(
        "PRECISION_CARD_JSON={}",
        serde_json::json!({"adapter":format!("{:?}",host.adapter_info()),"slug_feature":cfg!(feature="slug"),"target_usage":"RENDER_ATTACHMENT | COPY_SRC","color_space":"Linear","records":records})
    );
}
