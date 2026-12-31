//! The table that `build.rs` chooses the renderer by, every row of it,
//! whatever features this test is built with.

#[path = "../renderer.rs"]
mod renderer;

use renderer::{choose, Choice};

const MANIFEST: &str = include_str!("../Cargo.toml");

#[test]
fn every_set_of_features_has_its_renderer() {
    use Choice::{Console, Graphics, None, NotOnWasm, Web, WebAndConsole};
    // web, console, wgpu, on native, on wasm32
    let rows = [
        (false, false, false, None, None),
        (false, false, true, Graphics, NotOnWasm),
        (false, true, false, Console, NotOnWasm),
        (false, true, true, Console, NotOnWasm),
        (true, false, false, Web, Web),
        (true, false, true, Web, Web),
        (true, true, false, WebAndConsole, WebAndConsole),
        (true, true, true, WebAndConsole, WebAndConsole),
    ];
    for (web, console, wgpu, native, wasm) in rows {
        let row = format!("web {web}, console {console}, wgpu {wgpu}");
        assert_eq!(choose(web, console, wgpu, false), native, "{row}");
        assert_eq!(choose(web, console, wgpu, true), wasm, "{row} on wasm32");
    }
}

#[test]
fn the_defaults_select_graphics() {
    let defaults = MANIFEST
        .lines()
        .find_map(|line| line.strip_prefix("default = "))
        .expect("a `default` line in Cargo.toml");
    assert_eq!(defaults, r#"["wgpu", "slug"]"#);
    assert_eq!(choose(false, false, true, false), Choice::Graphics);
}
