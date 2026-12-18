//! Real public opt-in output and test-only software replay of #807's 4K subset.
use super::*;
use crate::EmbeddedBackdropPolicy;

const ID: &str = "host-metal-m4-max-4k-regions-v1";
const FORMATS: [wgpu::TextureFormat; 4] = [
    wgpu::TextureFormat::Rgba8Unorm,
    wgpu::TextureFormat::Rgba8UnormSrgb,
    wgpu::TextureFormat::Bgra8Unorm,
    wgpu::TextureFormat::Bgra8UnormSrgb,
];

#[derive(Clone, Copy)]
struct Case {
    size: (u32, u32),
    dpr: f32,
    radius: f32,
    content: &'static str,
    layout: &'static str,
    source: wgpu::TextureFormat,
    output: wgpu::TextureFormat,
    nonuniform: bool,
    draws: u32,
}

fn cases() -> Vec<Case> {
    let base = Case {
        size: (3840, 2160),
        dpr: 1.0,
        radius: 128.0,
        content: "alpha",
        layout: "mixed",
        source: FORMATS[0],
        output: FORMATS[0],
        nonuniform: false,
        draws: 2,
    };
    let mut cases = Vec::new();
    for dpr in [1.0, 4.0] {
        for (radius, content) in [(64.0, "scene"), (128.0, "alpha")] {
            for (layout, draws) in [("quarter", 1), ("grouped", 3), ("mixed", 2)] {
                cases.push(Case {
                    dpr,
                    radius,
                    content,
                    layout,
                    draws,
                    ..base
                });
            }
        }
    }
    // Both axes independently bounded; reuse renderers across shrink/grow.
    for size in [
        (1920, 1080),
        (1921, 1081),
        (640, 360),
        (3839, 2160),
        (3841, 2160),
        (3840, 2159),
        (3840, 2161),
        (3841, 2161),
    ] {
        cases.push(Case {
            size,
            draws: 0,
            ..base
        });
    }
    cases.push(base); // Select again after all negative resize controls.
    for (layout, draws) in [
        ("full", 0),
        ("solid", 0),
        ("empty", 0),
        ("edge", 1),
        ("adjacent", 2),
    ] {
        cases.push(Case {
            layout,
            draws,
            ..base
        });
    }
    for dpr in [1.5, 2.0] {
        cases.push(Case {
            dpr,
            draws: 0,
            ..base
        });
    }
    cases.push(Case {
        nonuniform: true,
        draws: 0,
        ..base
    });
    for radius in [16.0, 63.0, 129.0] {
        cases.push(Case {
            radius,
            draws: 0,
            ..base
        });
    }
    // All supported public format pairs remain accepted, but only linear
    // RGBA8/RGBA8 may select. Includes equal sRGB and equal BGRA controls.
    for source in FORMATS {
        for output in FORMATS {
            cases.push(Case {
                source,
                output,
                draws: if source == FORMATS[0] && output == FORMATS[0] {
                    2
                } else {
                    0
                },
                ..base
            });
        }
    }
    cases.push(base);
    cases
}

// Diagnostic fingerprint only; exactness is asserted over every readback byte.
fn fingerprint(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf29ce484222325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    });
    format!("{hash:016x}")
}

fn save_output(bytes: &[u8], lane: &str, route: &str) {
    if let Some(directory) = std::env::var_os("MIKUI_4K_OUTPUT_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        let file = std::fs::File::create(directory.join(format!("{lane}-{route}.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, 3840, 2160);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(bytes)
            .unwrap();
    }
}

#[test]
#[ignore = "explicit exact 4K before/after output and fallback qualification"]
fn qualify_host_exact_4k_output() {
    let host =
        crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 64, 64).unwrap();
    let info = host.adapter_info();
    if cfg!(target_os = "macos") {
        assert_eq!(info.backend, wgpu::Backend::Metal);
        assert_eq!(
            info.name, "Apple M4 Max",
            "new hardware needs separate timing evidence"
        );
    } else {
        assert_eq!(info.backend, wgpu::Backend::Vulkan);
        assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
        assert!(info.name.to_lowercase().contains("llvmpipe"));
    }
    let matrix = cases();
    eprintln!(
        "qualification_json {}",
        serde_json::json!({
            "type":"header", "candidate":ID, "adapter":format!("{info:?}"),
            "slug":cfg!(feature="slug"), "cases":matrix.len(),
            "purpose":if cfg!(target_os="macos") {"measured-hardware output"} else {"correctness replay only"}
        })
    );
    let (text, font) = text_system();
    let mut format = FORMATS[0];
    let make = |format| {
        [
            renderer_with_format(host.device(), false, font, format),
            renderer_with_format(host.device(), false, font, format),
        ]
    };
    let mut renderers = make(format);
    let mut saved = false;
    for (index, case) in matrix.iter().enumerate() {
        if case.output != format {
            format = case.output;
            renderers = make(format);
        }
        assert!(!renderers[0].study_host_regions && !renderers[1].study_host_regions);
        let source = texture(
            host.device(),
            case.size,
            case.source,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        upload(host.queue(), &source, &content(case.size, case.content));
        let target = texture(
            host.device(),
            case.size,
            case.output,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let view = target.create_view(&Default::default());
        let mut scene = scene(case.size, case.dpr, case.radius, case.layout);
        if case.nonuniform {
            scene.viewport.height += 0.25;
        }
        let mut results = Vec::new();
        let mut memories = Vec::new();
        for (route, renderer) in renderers.iter_mut().enumerate() {
            let mut encoder = host.device().create_command_encoder(&Default::default());
            clear(
                &mut encoder,
                &view,
                wgpu::Color {
                    r: 0.03,
                    g: 0.07,
                    b: 0.11,
                    a: 0.4,
                },
            );
            let policy = if route == 0 {
                EmbeddedBackdropPolicy::FullFrame
            } else {
                EmbeddedBackdropPolicy::MetalM4Max4kRegions
            };
            renderer
                .render_into_with_backdrop_policy(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    EmbeddedBackdropTarget {
                        source: &source,
                        destination: &target,
                    },
                    &scene,
                    &text,
                    policy,
                )
                .unwrap();
            host.queue().submit([encoder.finish()]);
            results.push(read(host.device(), host.queue(), &target));
            assert_eq!(
                renderer.study_region_draws(),
                if route == 0 || !cfg!(target_os = "macos") {
                    0
                } else {
                    case.draws
                },
                "actual draw selection, case {index}"
            );
            memories.push(memory(renderer, case.size));
        }
        let public_draws = renderers[1].study_region_draws();
        let mut replay_draws = public_draws;
        if !cfg!(target_os = "macos") {
            // Public policy must reject software Vulkan. Separately replay
            // only its adapter gate so correctness still exercises the draw.
            renderers[1].study_host_4k_replay = true;
            let mut encoder = host.device().create_command_encoder(&Default::default());
            clear(
                &mut encoder,
                &view,
                wgpu::Color {
                    r: 0.03,
                    g: 0.07,
                    b: 0.11,
                    a: 0.4,
                },
            );
            renderers[1]
                .render_into_with_backdrop_policy(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    EmbeddedBackdropTarget {
                        source: &source,
                        destination: &target,
                    },
                    &scene,
                    &text,
                    EmbeddedBackdropPolicy::MetalM4Max4kRegions,
                )
                .unwrap();
            host.queue().submit([encoder.finish()]);
            results.push(read(host.device(), host.queue(), &target));
            replay_draws = renderers[1].study_region_draws();
            assert_eq!(
                replay_draws, case.draws,
                "software replay draw selection, case {index}"
            );
            renderers[1].study_host_4k_replay = false;
        }
        for result in &results[1..] {
            assert_eq!(results[0].len(), result.len());
            assert_eq!(
                results[0]
                    .iter()
                    .zip(result)
                    .filter(|(a, b)| a != b)
                    .count(),
                0,
                "whole-frame exact output, case {index}"
            );
        }
        assert_eq!(
            memories[0], memories[1],
            "no allocation savings, case {index}"
        );
        if !saved && case.layout == "mixed" && case.radius == 128.0 {
            let lane = if cfg!(feature = "slug") {
                "slug"
            } else {
                "bitmap"
            };
            save_output(&results[0], lane, "before-full");
            save_output(&results[1], lane, "after-bounded");
            // An opt-in call must not change the default on this same renderer.
            let mut encoder = host.device().create_command_encoder(&Default::default());
            clear(
                &mut encoder,
                &view,
                wgpu::Color {
                    r: 0.03,
                    g: 0.07,
                    b: 0.11,
                    a: 0.4,
                },
            );
            renderers[1]
                .render_into_with_backdrop(
                    host.device(),
                    host.queue(),
                    &mut encoder,
                    EmbeddedBackdropTarget {
                        source: &source,
                        destination: &target,
                    },
                    &scene,
                    &text,
                )
                .unwrap();
            host.queue().submit([encoder.finish()]);
            assert_eq!(renderers[1].study_region_draws(), 0, "default after opt-in");
            let reset = read(host.device(), host.queue(), &target);
            assert!(reset == results[0], "default output after opt-in");
            saved = true;
        }
        eprintln!(
            "qualification_json {}",
            serde_json::json!({
                "type":"output", "case":index, "width":case.size.0, "height":case.size.1,
                "dpr":case.dpr, "radius":case.radius, "content":case.content, "layout":case.layout,
                "source":format!("{:?}",case.source), "output":format!("{:?}",case.output),
            "nonuniform":case.nonuniform, "selected_draws":replay_draws,
            "public_selected_draws":public_draws,
                "compared_bytes":results[0].len(), "mismatched_bytes":0,
                "before_fnv1a64":fingerprint(&results[0]), "after_fnv1a64":fingerprint(&results[1]),
                "memory":memories[1]
            })
        );
    }
    for renderer in &mut renderers {
        renderer.release_backdrop_resources();
        assert_eq!(renderer.backdrop_scratch_bytes(), 0);
    }
}
