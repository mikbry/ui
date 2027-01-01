//! Only the opt-in Linux bridge needs native headers or a C toolchain.
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // `native_shell`: the retained `WgpuApp`/`Mikui` shell exists on this
    // target, owned by winit, the macOS AppKit host (#605) or the iOS window.
    println!("cargo:rustc-check-cfg=cfg(native_shell)");
    let wasm = env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32");
    let macos = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    let winit = env::var_os("CARGO_FEATURE_WINIT").is_some();
    let appkit = env::var_os("CARGO_FEATURE_APPKIT_HOST").is_some() && macos;
    // `uikit_shell`: the application's own UIKit window. `owner_shell`: a window
    // whose loop is ours, AppKit's or UIKit's.
    println!("cargo:rustc-check-cfg=cfg(uikit_shell)");
    println!("cargo:rustc-check-cfg=cfg(owner_shell)");
    let ios = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios");
    let uikit = env::var_os("CARGO_FEATURE_UIKIT_HOST").is_some() && ios;
    if uikit {
        println!("cargo:rustc-cfg=uikit_shell");
    }
    if appkit || uikit {
        println!("cargo:rustc-cfg=owner_shell");
    }
    if !wasm && (winit || appkit || uikit) {
        println!("cargo:rustc-cfg=native_shell");
    }
    // `winit_shell`: the window is winit's. It is a non-wasm dependency, so the
    // `winit` feature alone must not select its types on wasm32, and with the
    // UIKit window nothing would use them.
    println!("cargo:rustc-check-cfg=cfg(winit_shell)");
    if !wasm && winit && !uikit {
        println!("cargo:rustc-cfg=winit_shell");
    }
    if env::var_os("CARGO_FEATURE_LINUX_ACCESSIBILITY").is_none()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux")
    {
        return;
    }
    let source = "src/app/linux_accessibility/bridge.c";
    println!("cargo:rerun-if-changed={source}");
    for name in [
        "CC",
        "AR",
        "PKG_CONFIG",
        "PKG_CONFIG_PATH",
        "PKG_CONFIG_SYSROOT_DIR",
        "PKG_CONFIG_LIBDIR",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let pkg = |args: &[&str]| {
        let output = Command::new(env::var_os("PKG_CONFIG").unwrap_or_else(|| "pkg-config".into()))
            .args(args)
            .output()
            .expect("linux-accessibility requires pkg-config");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = out.join("bridge.o");
    assert!(
        Command::new(env::var_os("CC").unwrap_or_else(|| "cc".into()))
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Wno-unused-parameter",
                "-Werror",
                "-fPIC",
                "-fvisibility=hidden",
                "-c",
                source,
                "-o"
            ])
            .arg(&object)
            .args(pkg(&["--cflags", "gio-2.0", "atspi-2"]).split_whitespace())
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(env::var_os("AR").unwrap_or_else(|| "ar".into()))
            .arg("crs")
            .arg(out.join("libmikui_atspi.a"))
            .arg(object)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=mikui_atspi");
    for flag in pkg(&["--libs", "gio-2.0"]).split_whitespace() {
        if let Some(name) = flag.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={name}");
        } else if let Some(path) = flag.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={path}");
        }
    }
}
