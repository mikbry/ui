#![cfg(not(target_arch = "wasm32"))]

use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_components"))
        .args(args)
        .env("HEADLESS", "1")
        .output()
        .unwrap()
}

#[test]
fn command_line_selects_a_component_and_rejects_unknown_ids() {
    let output = run(&["button"]);
    assert!(output.status.success(), "{:?}", output);
    assert!(output.stderr.is_empty(), "{:?}", output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "Component preview ready: button"
    );

    let output = run(&["--check", "checkbox"]);
    assert!(output.status.success(), "{:?}", output);
    assert!(output.stderr.is_empty(), "{:?}", output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "Component preview ready: checkbox"
    );

    let output = run(&["not-a-component"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--list"));
}
