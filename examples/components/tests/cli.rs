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

    for args in [&["resizable"][..], &["--check", "resizable"][..]] {
        let output = run(args);
        assert!(output.status.success(), "{:?}", output);
        assert!(output.stderr.is_empty(), "{:?}", output);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "Component preview ready: resizable"
        );
    }

    for args in [&["empty"][..], &["--check", "empty"][..]] {
        let output = run(args);
        assert!(output.status.success(), "{:?}", output);
        assert!(output.stderr.is_empty(), "{:?}", output);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "Component preview ready: empty"
        );
    }

    let output = run(&["--check", "toast"]);
    assert!(output.status.success(), "{:?}", output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "Component preview ready: toast"
    );

    let output = run(&["--list"]);
    assert!(output.status.success(), "{:?}", output);
    let list = String::from_utf8(output.stdout).unwrap();
    assert!(list
        .split_once("Feedback\n")
        .unwrap()
        .1
        .lines()
        .take_while(|line| line.starts_with("  "))
        .any(|line| line == "  toast"));
    assert!(list.lines().any(|line| line == "  empty"));
    let layout = list.split_once("Layout\n").unwrap().1;
    assert!(layout
        .lines()
        .take_while(|line| line.starts_with("  "))
        .any(|line| line == "  resizable"));

    let output = run(&["not-a-component"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--list"));
}
