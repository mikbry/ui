#![cfg(not(target_arch = "wasm32"))]

use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_components"))
        .args(args)
        .env("HEADLESS", "1")
        .output()
        .unwrap()
}

/// What the preview of `id` writes to stderr. Where no font of the system is
/// attached, a development build names each character that no font has. On
/// Windows and Linux it names those that the installed fonts lack, so any of
/// these lines can be absent there.
fn expected_stderr(id: &str) -> &'static str {
    if cfg!(target_os = "macos") || !cfg!(debug_assertions) {
        return "";
    }
    match id {
        "conversation" => "no font for U+6771\nno font for U+4EAC\n",
        "direction" => "no font for U+0637\nno font for U+0644\nno font for U+0628\n",
        _ => "",
    }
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
        "avatar",
        "button-group",
        "chart",
        "context-menu",
        "input-group",
        "combobox",
        "slider",
        "resizable",
        "conversation",
        "data-table",
        "direction",
        "empty",
        "kbd",
        "item",
        "toggle",
        "toggle-group",
        "hover-card",
        "menubar",
        "native-select",
        "popover",
        "progress",
        "typography",
        "toast",
        "field",
        "spinner",
    ] {
        for args in [&[id][..], &["--check", id][..]] {
            let output = run(args);
            assert!(output.status.success(), "{output:?}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            let expected = expected_stderr(id);
            if cfg!(any(target_os = "windows", target_os = "linux")) {
                let known = |line| expected.lines().any(|expected| expected == line);
                assert!(stderr.lines().all(known), "{id}: {stderr}");
            } else {
                assert_eq!(stderr, expected, "{id}");
            }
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
    assert!(list.contains(
        "Data display\n  badge\n  conversation\n  table\n  data-table\n  kbd\n  item\n  hover-card\n  typography\n  avatar\n"
    ));
    assert!(
        list.contains("Feedback\n  alert\n  empty\n  progress\n  skeleton\n  spinner\n  toast\n")
    );
    for (group, id) in [
        ("Actions", "toggle"),
        ("Actions", "toggle-group"),
        ("Actions", "context-menu"),
        ("Actions", "menubar"),
        ("Actions", "popover"),
        ("Inputs", "field"),
        ("Inputs", "input-group"),
        ("Inputs", "native-select"),
        ("Inputs", "combobox"),
        ("Inputs", "slider"),
        ("Layout", "resizable"),
        ("Layout", "direction"),
        ("Data display", "chart"),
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

#[cfg(target_os = "macos")]
#[test]
fn headless_takes_precedence_over_the_appkit_opt_in() {
    for (args, preview) in [(&[][..], "button"), (&["typography"][..], "typography")] {
        let output = Command::new(env!("CARGO_BIN_EXE_components"))
            .args(args)
            .env("HEADLESS", "1")
            .env("MIKUI_APPKIT", "smoke")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            format!("Component preview ready: {preview}")
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a foreground macOS desktop with Metal"]
fn appkit_catalogue_reads_typography_edits_combobox_and_adjusts_slider() {
    for (args, route) in [
        (&[][..], "grouped"),
        (&["typography"][..], "direct"),
        (&["combobox"][..], "Combobox"),
        (&["slider"][..], "Slider"),
        (&["popover"][..], "Popover"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_components"))
            .args(args)
            .env_remove("HEADLESS")
            .env("MIKUI_APPKIT", "smoke")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        println!("{stdout}{stderr}");
        assert!(
            output.status.success() && stdout.contains(&format!("Components AppKit {route} ")),
            "{output:?}"
        );
    }
}
