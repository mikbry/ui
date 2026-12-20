//! Process-level check (#1210): `shadcn-parity-screenshot --component`
//! fails, naming the state, on a state it cannot reach, before anything is
//! written — in every build, not only with `offscreen`.

use std::path::PathBuf;
use std::process::{Command, Output};

fn fresh_out_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    dir
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_shadcn-parity-screenshot"))
        .args(args)
        .output()
        .expect("the binary runs")
}

#[test]
fn unreachable_state_exits_non_zero_naming_the_state_and_writes_nothing() {
    let out_dir = fresh_out_dir("parity-state-exit-hover");
    let output = run(&[
        "--component",
        "input",
        "--state",
        "hover",
        "--theme",
        "light",
        "--width",
        "1280",
        "--out-dir",
        out_dir.to_str().unwrap(),
    ]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "must fail; stderr: {stderr}");
    assert!(stderr.contains("hover"), "{stderr}");
    assert!(stderr.contains("cannot reach state"), "{stderr}");
    assert!(
        !stderr.contains("requires the `offscreen` feature"),
        "{stderr}"
    );
    assert!(!out_dir.exists(), "{} was created", out_dir.display());
}

/// Control: a reachable state gets past the state check, so without
/// `offscreen` the only error left is the feature one. This shows the test
/// above fails on the state, not on the missing feature.
#[cfg(not(feature = "offscreen"))]
#[test]
fn reachable_state_without_offscreen_fails_on_the_feature_not_the_state() {
    let out_dir = fresh_out_dir("parity-state-exit-idle");
    let output = run(&[
        "--component",
        "input",
        "--state",
        "idle",
        "--out-dir",
        out_dir.to_str().unwrap(),
    ]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(
        stderr.contains("requires the `offscreen` feature"),
        "{stderr}"
    );
    assert!(!stderr.contains("cannot reach state"), "{stderr}");
    assert!(!out_dir.exists(), "{} was created", out_dir.display());
}
