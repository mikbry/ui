#!/usr/bin/env python3
"""Create a disposable, instrumented test workspace; never patch the checkout.

Usage: python3 prepare.py NEW_DIRECTORY
All edits are anchor checked. Only `cargo test` in the generated copy is intended.
"""

import difflib
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[5]
STAGES = ("expand", "tessellate", "pack", "triangle_buffer", "shadow_pack",
          "shadow_buffer", "pass_record")


def replace(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"expected exactly one instrumentation anchor: {old[:90]!r}")
    return source.replace(old, new)


def instrument(source):
    source = replace(source, "use wgpu::util::DeviceExt;", """use wgpu::util::DeviceExt;

// Disposable #230 test capture only; not a production feature or API.
thread_local! {
    static CPU_ATTRIBUTION: std::cell::Cell<[std::time::Duration; 7]> =
        const { std::cell::Cell::new([std::time::Duration::ZERO; 7]) };
}
pub fn cpu_attribution_take() -> [std::time::Duration; 7] {
    CPU_ATTRIBUTION.with(|value| value.replace([std::time::Duration::ZERO; 7]))
}""")
    anchor = '        // #259: when a Slug font is selected, expand every component\'s'
    declarations = "".join(
        f"        let attr_{name} = std::cell::Cell::new(std::time::Duration::ZERO);\n"
        for name in STAGES)
    source = replace(source, anchor, declarations +
                     "        let attr_start = std::time::Instant::now();\n" + anchor)
    anchor = ("        // Count storage at creation." if "let prepare_mask =" in source else
              "        // Tessellate a contiguous triangle-lane primitive range into one")
    source = replace(source, anchor,
                     "        attr_expand.set(attr_start.elapsed());\n" + anchor)
    source = replace(source, "            let triangles = tessellate_primitives_with_scale(",
                     "            let attr_start = std::time::Instant::now();\n"
                     "            let triangles = tessellate_primitives_with_scale(")
    source = replace(source, "            let vertices = gui_vertices(",
                     "            attr_tessellate.set(attr_tessellate.get() + attr_start.elapsed());\n"
                     "            let attr_start = std::time::Instant::now();\n"
                     "            let vertices = gui_vertices(")
    source = replace(source, "            if vertices.is_empty() {",
                     "            attr_pack.set(attr_pack.get() + attr_start.elapsed());\n"
                     "            if vertices.is_empty() {")
    source = replace(source, "            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {",
                     "            let attr_start = std::time::Instant::now();\n"
                     "            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {")
    # End at the buffer creation itself, before mask preparation or caching.
    anchor = "                usage: wgpu::BufferUsages::VERTEX,\n            });"
    source = replace(source, anchor, anchor +
                     "\n            attr_triangle_buffer.set(attr_triangle_buffer.get() + attr_start.elapsed());")
    source = replace(source, "                        let vertices = shadow_vertices_for_range(",
                     "                        let attr_start = std::time::Instant::now();\n"
                     "                        let vertices = shadow_vertices_for_range(")
    source = replace(source, "                        if let Some(buffer) = shadow_vertex_buffer(device, &vertices) {",
                     "                        attr_shadow_pack.set(attr_shadow_pack.get() + attr_start.elapsed());\n"
                     "                        let attr_start = std::time::Instant::now();\n"
                     "                        let buffer = shadow_vertex_buffer(device, &vertices);\n"
                     "                        attr_shadow_buffer.set(attr_shadow_buffer.get() + attr_start.elapsed());\n"
                     "                        if let Some(buffer) = buffer {")
    source = replace(source, "                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {",
                     "                let attr_start = std::time::Instant::now();\n"
                     "                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {")
    source = replace(source, "                }\n            };\n\n        if let Some(source) = backdrop_source {",
                     "                }\n                drop(pass);\n"
                     "                attr_pass_record.set(attr_pass_record.get() + attr_start.elapsed());\n"
                     "            };\n\n        if let Some(source) = backdrop_source {")
    anchor = "            composite,\n        );\n    }\n}"
    source = replace(source, anchor,
                     "            composite,\n        );\n"
                     "        CPU_ATTRIBUTION.with(|value| value.set([\n" +
                     "".join(f"            attr_{name}.get(),\n" for name in STAGES) +
                     "        ]));\n    }\n}")
    return source


def instrument_host(source):
    # Read and print only after the outer encode timer stops. The fixture's
    # unchanged frame/phase, raw GPU ticks and byte counters remain authoritative.
    anchor = "        let cpu_encode_ms = encode_start.elapsed().as_secs_f64() * 1000.0;"
    source = replace(source, anchor, anchor + """
        let attr = mikui_wgpu::render::embedded::cpu_attribution_take();""")
    anchor = "        previous_scene = Some(scene);"
    fields = " ".join(f"{name}_ms={{:.6}}" for name in STAGES)
    args = ",\n".join(f"            attr[{i}].as_secs_f64() * 1000.0"
                        for i in range(len(STAGES)))
    source = replace(source, anchor, f"""        println!(
            "hud_cpu_attribution frame={{frame}} phase={{}} {fields}",
            phase(frame),
{args},
        );
{anchor}""")
    return source


def main():
    destination = Path(sys.argv[1]).resolve()
    if destination.exists():
        raise ValueError("destination must be new (refusing to overwrite)")
    files = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT).split(b"\0")
    destination.mkdir(parents=True)
    for raw in files:
        if not raw:
            continue
        relative = Path(raw.decode())
        path = ROOT / relative
        if path.is_file():
            target = destination / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, target)
    paths = ("crates/wgpu/src/render/embedded.rs",
             "examples/host-embed-wgpu/src/profile.rs")
    manifest = {}
    patches = []
    for relative, edit in zip(paths, (instrument, instrument_host)):
        original = (ROOT / relative).read_text()
        modified = edit(original)
        (destination / relative).write_text(modified)
        manifest[relative] = dict(source_sha256=hashlib.sha256(original.encode()).hexdigest(),
                                  instrumented_sha256=hashlib.sha256(modified.encode()).hexdigest())
        patches.extend(difflib.unified_diff(original.splitlines(True), modified.splitlines(True),
                                           fromfile="a/" + relative, tofile="b/" + relative))
    for relative in ("Cargo.lock", "examples/host-embed-wgpu/src/main.rs",
                     "crates/vector2d-wgpu/src/lib.rs"):
        manifest[relative] = dict(source_sha256=hashlib.sha256((ROOT / relative).read_bytes()).hexdigest())
    (destination / "cpu-attribution-source.json").write_text(json.dumps(manifest, indent=2) + "\n")
    (destination / "cpu-attribution.patch").write_text("".join(patches))
    print("Created disposable test workspace; original sources unchanged.")


if __name__ == "__main__":
    main()
