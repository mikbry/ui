//! Pins every WGSL copy of the sRGB transfer to `mikui_color`.
//!
//! The shaders cannot call Rust, so each carries its own copy of the
//! transfer functions (no WGSL `#include` exists in this build). Two tests
//! keep the copies honest:
//!
//! - [`wgsl_transfer_copies_match_mikui_color`] (runs everywhere, no GPU)
//!   extracts every copy from the real `.wgsl` source and compares it, with
//!   whitespace ignored, to the WGSL text built from the `mikui_color`
//!   constants. A changed cutoff, exponent or constant fails it.
//! - [`every_wgsl_transfer_constant_lives_in_a_listed_copy`] fails when a
//!   `.wgsl` file under `crates/` carries the transfer constants anywhere
//!   that is not a listed copy, so a new copy cannot appear unpinned.
//! - [`gpu::wgsl_transfer_copies_agree_with_mikui_color_on_the_gpu`] (the
//!   `gpu-tests` feature) compiles each extracted copy into a compute shader
//!   and compares the GPU's results with `mikui_color` over every byte.

use mikui_color::{
    SRGB_DECODE_THRESHOLD, SRGB_ENCODE_THRESHOLD, SRGB_GAMMA, SRGB_LINEAR_SLOPE, SRGB_OFFSET,
    SRGB_SCALE,
};

/// The shape of a copy, which fixes its canonical WGSL text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// `fn linear_to_srgb(c: vec3<f32>) -> vec3<f32>` in the graphics style.
    LinearToSrgb,
    /// `fn srgb_to_linear(c: vec3<f32>) -> vec3<f32>` in the graphics style.
    SrgbToLinear,
    /// `slug.wgsl`'s one-line `srgb_to_linear`.
    SlugSrgbToLinear,
    /// `quadratic_stroke.wgsl`'s inline encode inside `fs_stroke_srgb`.
    StrokeInlineEncode,
}

/// One WGSL copy: the file (by its text and name), the function holding it
/// (`None` for the inline encode, found inside `fs_stroke_srgb`) and the
/// Rust function it mirrors.
struct Copy {
    file: &'static str,
    source: &'static str,
    function: Option<&'static str>,
    shape: Shape,
}

/// Every copy of the transfer in `crates/`. Adding a copy means adding it
/// here, which is what the scan test enforces.
const COPIES: &[Copy] = &[
    Copy {
        file: "crates/graphics/src/render/scrim.wgsl",
        source: include_str!("scrim.wgsl"),
        function: Some("linear_to_srgb"),
        shape: Shape::LinearToSrgb,
    },
    Copy {
        file: "crates/graphics/src/render/scrim.wgsl",
        source: include_str!("scrim.wgsl"),
        function: Some("srgb_to_linear"),
        shape: Shape::SrgbToLinear,
    },
    Copy {
        file: "crates/graphics/src/render/present.wgsl",
        source: include_str!("present.wgsl"),
        function: Some("linear_to_srgb"),
        shape: Shape::LinearToSrgb,
    },
    Copy {
        file: "crates/graphics/src/render/present.wgsl",
        source: include_str!("present.wgsl"),
        function: Some("srgb_to_linear"),
        shape: Shape::SrgbToLinear,
    },
    Copy {
        file: "crates/graphics/src/render/disabled_layer_1x.wgsl",
        source: include_str!("disabled_layer_1x.wgsl"),
        function: Some("linear_to_srgb"),
        shape: Shape::LinearToSrgb,
    },
    Copy {
        file: "crates/graphics/src/render/disabled_layer_1x.wgsl",
        source: include_str!("disabled_layer_1x.wgsl"),
        function: Some("srgb_to_linear"),
        shape: Shape::SrgbToLinear,
    },
    Copy {
        file: "crates/graphics/src/render/disabled_layer_msaa.wgsl",
        source: include_str!("disabled_layer_msaa.wgsl"),
        function: Some("linear_to_srgb"),
        shape: Shape::LinearToSrgb,
    },
    Copy {
        file: "crates/graphics/src/render/disabled_layer_msaa.wgsl",
        source: include_str!("disabled_layer_msaa.wgsl"),
        function: Some("srgb_to_linear"),
        shape: Shape::SrgbToLinear,
    },
    Copy {
        file: "crates/graphics/src/render/shadow.wgsl",
        source: include_str!("shadow.wgsl"),
        function: Some("linear_to_srgb"),
        shape: Shape::LinearToSrgb,
    },
    Copy {
        file: "crates/graphics/src/render/ui_triangles.wgsl",
        source: include_str!("ui_triangles.wgsl"),
        function: Some("linear_to_srgb"),
        shape: Shape::LinearToSrgb,
    },
    Copy {
        file: "crates/graphics/src/render/image.wgsl",
        source: include_str!("image.wgsl"),
        function: Some("linear_to_srgb"),
        shape: Shape::LinearToSrgb,
    },
    // `mikui-vector2d-wgpu`'s shaders, read by path so the GPU test below
    // can compile them without that crate's `slug` feature.
    Copy {
        file: "crates/vector2d-wgpu/src/slug.wgsl",
        source: include_str!("../../../vector2d-wgpu/src/slug.wgsl"),
        function: Some("srgb_to_linear"),
        shape: Shape::SlugSrgbToLinear,
    },
    Copy {
        file: "crates/vector2d-wgpu/src/slug.wgsl",
        source: include_str!("../../../vector2d-wgpu/src/slug.wgsl"),
        function: Some("linear_to_srgb"),
        shape: Shape::LinearToSrgb,
    },
    Copy {
        file: "crates/vector2d-wgpu/src/quadratic_stroke.wgsl",
        source: include_str!("../../../vector2d-wgpu/src/quadratic_stroke.wgsl"),
        function: None,
        shape: Shape::StrokeInlineEncode,
    },
];

fn lit(value: f32) -> String {
    format!("{value:?}")
}

/// The canonical WGSL text of a copy, built from the `mikui_color` constants.
fn canonical(shape: Shape) -> String {
    let (dec, enc) = (lit(SRGB_DECODE_THRESHOLD), lit(SRGB_ENCODE_THRESHOLD));
    let (slope, off, scale, gamma) = (
        lit(SRGB_LINEAR_SLOPE),
        lit(SRGB_OFFSET),
        lit(SRGB_SCALE),
        lit(SRGB_GAMMA),
    );
    match shape {
        Shape::LinearToSrgb => format!(
            "fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {{
                let cutoff = c <= vec3<f32>({enc});
                let lo = c * {slope};
                let hi = {scale} * pow(c, vec3<f32>(1.0 / {gamma})) - {off};
                return select(hi, lo, cutoff);
            }}"
        ),
        Shape::SrgbToLinear => format!(
            "fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {{
                let cutoff = c <= vec3<f32>({dec});
                let lo = c / {slope};
                let hi = pow((c + {off}) / {scale}, vec3<f32>({gamma}));
                return select(hi, lo, cutoff);
            }}"
        ),
        Shape::SlugSrgbToLinear => format!(
            "fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {{
                return select(pow((c + {off}) / {scale}, vec3<f32>({gamma})), c / {slope}, c <= vec3<f32>({dec}));
            }}"
        ),
        Shape::StrokeInlineEncode => format!(
            "let rgb = select({scale} * pow(c, vec3f(1.0 / {gamma})) - {off}, c * {slope}, c <= vec3f({enc}));"
        ),
    }
}

fn strip_whitespace(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// `fn name(` through its matching closing brace.
fn extract_fn<'a>(source: &'a str, name: &str) -> &'a str {
    let needle = format!("fn {name}(");
    let start = source
        .find(&needle)
        .unwrap_or_else(|| panic!("no `{needle}` in the shader"));
    assert_eq!(
        source.matches(&needle).count(),
        1,
        "more than one `{needle}`"
    );
    let open = start + source[start..].find('{').expect("function body");
    let mut depth = 0usize;
    for (i, ch) in source[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &source[start..open + i + 1];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced braces in `{name}`");
}

/// The `let rgb = select(...);` statement of `fs_stroke_srgb`.
fn extract_stroke_inline(source: &str) -> &str {
    let function = extract_fn(source, "fs_stroke_srgb");
    let start = function.find("let rgb =").expect("inline encode");
    let end = start + function[start..].find(';').expect("statement end") + 1;
    &function[start..end]
}

/// The text of a copy extracted from its real source.
fn extract(copy: &Copy) -> &str {
    match copy.function {
        Some(name) => extract_fn(copy.source, name),
        None => extract_stroke_inline(copy.source),
    }
}

#[test]
fn wgsl_transfer_copies_match_mikui_color() {
    for copy in COPIES {
        assert_eq!(
            strip_whitespace(extract(copy)),
            strip_whitespace(&canonical(copy.shape)),
            "{} {:?} no longer matches the mikui-color constants",
            copy.file,
            copy.function.unwrap_or("fs_stroke_srgb (inline)"),
        );
    }
}

/// The literals that only a transfer function carries.
const TELLTALES: [&str; 4] = ["0.04045", "0.0031308", "12.92", "1.055"];

fn wgsl_files_under(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable directory") {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            wgsl_files_under(&path, out);
        } else if path.extension().is_some_and(|e| e == "wgsl") {
            out.push(path);
        }
    }
}

#[test]
fn every_wgsl_transfer_constant_lives_in_a_listed_copy() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    wgsl_files_under(&crates, &mut files);
    assert!(files.len() > 5, "found only {files:?}");
    let mut seen_files = 0;
    for path in files {
        let text = std::fs::read_to_string(&path).expect("readable shader");
        let carried: usize = TELLTALES.iter().map(|t| text.matches(t).count()).sum();
        let relative = path
            .canonicalize()
            .expect("canonical path")
            .strip_prefix(crates.canonicalize().expect("crates dir"))
            .expect("under crates")
            .to_string_lossy()
            .replace('\\', "/");
        let listed: Vec<&Copy> = COPIES
            .iter()
            .filter(|c| c.file == format!("crates/{relative}"))
            .collect();
        if listed.is_empty() {
            assert_eq!(
                carried, 0,
                "crates/{relative} carries sRGB transfer constants but no copy of it is listed in COPIES"
            );
            continue;
        }
        seen_files += 1;
        let in_copies: usize = listed
            .iter()
            .map(|c| {
                let body = extract(c);
                TELLTALES
                    .iter()
                    .map(|t| body.matches(t).count())
                    .sum::<usize>()
            })
            .sum();
        assert_eq!(
            carried, in_copies,
            "crates/{relative} carries transfer constants outside its listed copies"
        );
    }
    let listed_files: std::collections::BTreeSet<_> = COPIES.iter().map(|c| c.file).collect();
    assert_eq!(
        seen_files,
        listed_files.len(),
        "a listed file was not found on disk"
    );
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
mod gpu {
    use super::*;
    use crate::render::offscreen::OffscreenRenderer;

    /// A compute shader that applies one extracted copy to each input value
    /// (broadcast over `vec3`, `.x` read back).
    fn compute_source(copy: &Copy) -> String {
        let (definition, call) = match copy.shape {
            Shape::StrokeInlineEncode => (
                format!(
                    "fn stroke_copy(c: vec3f) -> vec3f {{ {} return rgb; }}",
                    extract(copy)
                ),
                "stroke_copy",
            ),
            _ => (
                extract(copy).to_string(),
                copy.function.expect("a named function"),
            ),
        };
        format!(
            "{definition}
@group(0) @binding(0) var<storage, read> inp: array<f32>;
@group(0) @binding(1) var<storage, read_write> outp: array<f32>;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
    let i = id.x;
    if (i < arrayLength(&inp)) {{
        outp[i] = {call}(vec3<f32>(inp[i])).x;
    }}
}}"
        )
    }

    fn run(host: &OffscreenRenderer, copy: &Copy, inputs: &[f32]) -> Vec<f32> {
        let device = host.device();
        let queue = host.queue();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("colour transfer pin"),
            source: wgpu::ShaderSource::Wgsl(compute_source(copy).into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("colour transfer pin"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let bytes = (inputs.len() * 4) as u64;
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes,
                usage,
                mapped_at_creation: false,
            })
        };
        let input = buffer(
            "input",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let output = buffer(
            "output",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let readback = buffer(
            "readback",
            wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        );
        queue.write_buffer(
            &input,
            0,
            &inputs
                .iter()
                .flat_map(|v| v.to_ne_bytes())
                .collect::<Vec<u8>>(),
        );
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(inputs.len().div_ceil(64) as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, bytes);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let out = readback
            .slice(..)
            .get_mapped_range()
            .unwrap()
            .chunks_exact(4)
            .map(|b| f32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        readback.unmap();
        out
    }

    /// Equal within [`ULPS`] ULP or [`ABSOLUTE`], whichever is larger. GPU
    /// `pow` is `exp2(y * log2(x))` and is not correctly rounded, so the
    /// power segment can be a few ULP off the CPU's `powf`; the linear
    /// segment is a single IEEE multiply or divide and is expected exact.
    const ULPS: i64 = 2;
    const ABSOLUTE: f32 = 1e-6;

    fn within_tolerance(gpu: f32, cpu: f32) -> bool {
        if (gpu - cpu).abs() <= ABSOLUTE {
            return true;
        }
        if gpu.is_sign_negative() != cpu.is_sign_negative() {
            return false;
        }
        (i64::from(gpu.to_bits()) - i64::from(cpu.to_bits())).abs() <= ULPS
    }

    #[test]
    fn wgsl_transfer_copies_agree_with_mikui_color_on_the_gpu() {
        let backend = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        // Same provisioning contract as every other GPU test in this crate
        // (#106): the `gpu-tests` feature is the opt-in, and a missing
        // adapter then fails rather than silently skipping.
        let host = OffscreenRenderer::with_backends(backend, 1, 1)
            .expect("the colour transfer GPU test requires an adapter");
        let bytes: Vec<f32> = (0..=255u8).map(|b| f32::from(b) / 255.0).collect();
        let linears: Vec<f32> = bytes
            .iter()
            .map(|&c| mikui_color::srgb_to_linear(c))
            .chain([0.0, 1.0])
            .collect();
        let mut worst_ulps = 0i64;
        let mut worst_abs = 0.0f32;
        for copy in COPIES {
            let (inputs, cpu): (&[f32], fn(f32) -> f32) = match copy.shape {
                Shape::SrgbToLinear | Shape::SlugSrgbToLinear => {
                    (&bytes, mikui_color::srgb_to_linear)
                }
                Shape::LinearToSrgb | Shape::StrokeInlineEncode => {
                    (&linears, mikui_color::linear_to_srgb)
                }
            };
            let gpu = run(&host, copy, inputs);
            assert_eq!(gpu.len(), inputs.len());
            for (&input, &got) in inputs.iter().zip(&gpu) {
                let want = cpu(input);
                worst_abs = worst_abs.max((got - want).abs());
                worst_ulps =
                    worst_ulps.max((i64::from(got.to_bits()) - i64::from(want.to_bits())).abs());
                assert!(
                    within_tolerance(got, want),
                    "{} {:?}: input {input:e}: gpu {got:e} vs cpu {want:e}",
                    copy.file,
                    copy.function,
                );
            }
        }
        eprintln!(
            "colour transfer GPU agreement on {:?}: worst {worst_ulps} ULP, {worst_abs:e} absolute",
            host.adapter_info().name
        );
    }
}
