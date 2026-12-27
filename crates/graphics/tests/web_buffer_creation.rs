//! No code that is built for the web creates a mapped buffer: on a lost
//! device that throws in the browser and the canvas panics (#1409).

use std::path::Path;

/// Sources that only tests compile.
fn test_only(name: &str) -> bool {
    name.ends_with("_gpu.rs")
        || name.ends_with("_tests.rs")
        || [
            "downsample_study.rs",
            "host_glass_probe.rs",
            "host_half_resolution.rs",
            "host_region_study.rs",
        ]
        .contains(&name)
}

fn check(directory: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(directory).expect("source directory") {
        let path = entry.expect("source entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            check(&path, found);
            continue;
        }
        // The helpers hold the one native use of each.
        if !name.ends_with(".rs") || name == "buffer_init.rs" || test_only(&name) {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("source file");
        for (number, line) in source.lines().enumerate() {
            // wgpu's `DeviceExt` helper maps the buffer it creates, however
            // it is imported or named.
            let code = line.split("//").next().unwrap_or_default();
            if code.contains("mapped_at_creation: true") || code.contains("DeviceExt") {
                found.push(format!("{}:{}", path.display(), number + 1));
            }
        }
    }
}

#[test]
fn no_code_built_for_the_web_creates_a_mapped_buffer() {
    let graphics = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    check(&graphics.join("src"), &mut found);
    check(&graphics.join("../vector2d-wgpu/src"), &mut found);
    check(&graphics.join("../web/src"), &mut found);
    assert!(found.is_empty(), "use `BufferInit` instead: {found:?}");
}
