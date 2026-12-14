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
fn combobox_is_listed_under_inputs_and_opens_headless() {
    let list = String::from_utf8(run(&["--list"]).stdout).unwrap();
    let inputs = list.split_once("Inputs\n").unwrap().1;
    assert!(inputs
        .lines()
        .take_while(|line| line.starts_with("  "))
        .any(|line| line == "  combobox"));
    let preview = run(&["--check", "combobox"]);
    assert!(
        preview.status.success() && preview.stderr.is_empty(),
        "{preview:?}"
    );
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

    for id in ["resizable", "data-table", "menubar", "progress", "toast"] {
        for args in [&[id][..], &["--check", id][..]] {
            let output = run(args);
            assert!(output.status.success(), "{output:?}");
            assert!(output.stderr.is_empty(), "{output:?}");
            assert_eq!(
                String::from_utf8_lossy(&output.stdout).trim(),
                format!("Component preview ready: {id}")
            );
        }
    }

    let output = run(&["--list"]);
    assert!(output.status.success(), "{:?}", output);
    let list = String::from_utf8(output.stdout).unwrap();
    assert!(list.contains("Data display\n  badge\n  table\n  data-table\n"));
    for (group, id) in [
        ("Actions\n", "  menubar"),
        ("Layout\n", "  resizable"),
        ("Feedback\n", "  progress"),
        ("Feedback\n", "  toast"),
    ] {
        assert!(list
            .split_once(group)
            .unwrap()
            .1
            .lines()
            .take_while(|line| line.starts_with("  "))
            .any(|line| line == id));
    }

    let output = run(&["not-a-component"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--list"));
}
