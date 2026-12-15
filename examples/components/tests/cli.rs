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

    for id in [
        "button-group",
        "input-group",
        "combobox",
        "resizable",
        "data-table",
        "empty",
        "kbd",
        "item",
        "menubar",
        "progress",
        "toast",
        "spinner",
    ] {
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
    assert!(list.contains("Actions\n  button\n  button-group\n"));
    assert!(list.contains("Data display\n  badge\n  table\n  data-table\n  kbd\n  item\n"));
    assert!(
        list.contains("Feedback\n  alert\n  empty\n  progress\n  skeleton\n  spinner\n  toast\n")
    );
    for (group, id) in [
        ("Actions", "menubar"),
        ("Inputs", "input-group"),
        ("Inputs", "combobox"),
        ("Layout", "resizable"),
        ("Feedback", "progress"),
        ("Feedback", "toast"),
        ("Feedback", "spinner"),
    ] {
        let mut lines = list.lines().skip_while(|line| *line != group);
        assert_eq!(lines.next(), Some(group));
        assert!(
            lines
                .take_while(|line| line.starts_with("  "))
                .any(|line| line.strip_prefix("  ") == Some(id)),
            "missing {id} under {group}"
        );
    }

    let output = run(&["not-a-component"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--list"));
}
