// Which renderer a set of features gives. `build.rs` decides with it and a test
// reads the whole table.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Graphics,
    Web,
    Console,
    /// No renderer: `Application::new` returns an error.
    None,
    /// `web` and `console` together.
    WebAndConsole,
    /// Only renderers that do not run on wasm32.
    NotOnWasm,
}

/// `web` and `console` each win over `wgpu`, which is on by default.
pub fn choose(web: bool, console: bool, wgpu: bool, wasm32: bool) -> Choice {
    match (web, console) {
        (true, true) => Choice::WebAndConsole,
        (true, false) => Choice::Web,
        _ if wasm32 && (console || wgpu) => Choice::NotOnWasm,
        (false, true) => Choice::Console,
        (false, false) if wgpu => Choice::Graphics,
        (false, false) => Choice::None,
    }
}
