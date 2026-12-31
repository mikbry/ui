//! Sets `mikui_renderer`, the one place that says which renderer runs.

mod renderer;

use renderer::{choose, Choice};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=renderer.rs");
    println!(
        "cargo::rustc-check-cfg=cfg(mikui_renderer, values(\"graphics\", \"web\", \"console\", \"none\"))"
    );
    println!(
        "cargo::rustc-check-cfg=cfg(mikui_refused, values(\"web_and_console\", \"not_on_wasm\"))"
    );

    let feature = |name| std::env::var_os(format!("CARGO_FEATURE_{name}")).is_some();
    let wasm32 = std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32");
    let choice = choose(feature("WEB"), feature("CONSOLE"), feature("WGPU"), wasm32);
    // A refused set builds as one without a renderer, so that the only error is
    // the one that says what to write.
    let (renderer, refused) = match choice {
        Choice::Graphics => ("graphics", None),
        Choice::Web => ("web", None),
        Choice::Console => ("console", None),
        Choice::None => ("none", None),
        Choice::WebAndConsole => ("none", Some("web_and_console")),
        Choice::NotOnWasm => ("none", Some("not_on_wasm")),
    };
    println!("cargo::rustc-cfg=mikui_renderer=\"{renderer}\"");
    if let Some(refused) = refused {
        println!("cargo::rustc-cfg=mikui_refused=\"{refused}\"");
    }
}
