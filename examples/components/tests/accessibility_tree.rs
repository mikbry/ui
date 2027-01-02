//! What the live NSAccessibility elements answer for each component at rest,
//! compared with `accessibility_tree/stored/<case>.txt`. Each case is the
//! Components application itself, in a process of its own. `HOSTED` are the
//! cases of other applications, which this program runs itself, in a process
//! of its own too: see `accessibility_tree/host.rs`. Where nothing is
//! drawn the case is skipped, and `MIKUI_REQUIRE_DISPLAY=1` makes that a
//! failure. `MIKUI_ACCESSIBILITY_TREE_REQUIRE_DISPLAY=1` does so for this
//! test alone, which CI sets on macOS.
//!
//! `CASES` are the openings and actions: `stored/<component>.<case>.txt`
//! holds what each step returned and the tree afterwards.
//!
//! First, on the main thread, `accessibility_tree/format.rs` checks how the
//! reader writes elements made there. The name `format` runs that alone.
//!
//! Last, `accessibility_tree/complete.rs` reads the stored files and demands
//! what the bridge can publish. The name `completeness` runs that alone, with
//! no display.
//!
//! `MIKUI_UPDATE_ACCESSIBILITY_TREE=1` writes the stored files, not under
//! `CI`. `MIKUI_ACCESSIBILITY_TREE_OUT=<dir>` writes what was seen there.

#[cfg(target_os = "macos")]
fn main() {
    cases::main();
}

#[cfg(target_os = "macos")]
#[path = "accessibility_tree/complete.rs"]
mod complete;
#[cfg(target_os = "macos")]
#[path = "accessibility_tree/extra.rs"]
mod extra;
#[cfg(target_os = "macos")]
#[path = "accessibility_tree/format.rs"]
mod format;
#[cfg(target_os = "macos")]
#[path = "accessibility_tree/host.rs"]
mod host;
#[cfg(target_os = "macos")]
#[path = "../../../crates/mikui/examples/live_table.rs"]
#[allow(dead_code)]
mod live_table;
#[cfg(target_os = "macos")]
#[path = "accessibility_tree/reader.rs"]
mod reader;
#[cfg(target_os = "macos")]
#[path = "accessibility_tree/rest.rs"]
mod rest;
#[cfg(target_os = "macos")]
#[path = "accessibility_tree/steps.rs"]
mod steps;
// A test helper: not all of it is used here, and its `objc` declarations
// differ from those beside it in the constness of a pointer.
#[cfg(target_os = "macos")]
#[allow(dead_code, clashing_extern_declarations)]
#[path = "../../../crates/graphics/tests/common/visible.rs"]
mod visible;

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("accessibility_tree: unsupported platform; nothing was checked");
}

#[cfg(target_os = "macos")]
mod cases {
    use super::{complete, extra, format, host};
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::thread;
    use std::time::{Duration, Instant};

    const BINARY: &str = env!("CARGO_BIN_EXE_components");
    /// How long a case may take before it fails.
    const DEADLINE: Duration = Duration::from_secs(90);
    /// The exit code of a case whose window drew nothing.
    const SKIPPED: i32 = 3;
    const SIDE_BY_SIDE: usize = 4;
    /// The navigation of the application is the same beside every component,
    /// so it is stored once and a case names it. One that differs is written
    /// out in its case.
    const NAVIGATION: &str = "navigation";
    const AS_STORED: &str = "  (as in navigation.txt)\n";
    /// The case whose navigation is the one stored.
    const NAVIGATION_FROM: &str = "button";
    /// Components of which only the heading of the catalogue is published
    /// today, each with the reason.
    const REFUSED_TODAY: &[(&str, &str)] = &[
        ("alert", "no title and no description is published"),
        ("badge", "no badge text is published"),
        ("kbd", "no key cap is published"),
        ("radio-group", "no group and no radio is published"),
        ("resizable", "no splitter and no panel label is published"),
        ("separator", "a decorative line"),
        ("skeleton", "decorative placeholders"),
    ];
    /// A component with a part that does not rest: how long to wait until it
    /// has gone, in milliseconds, and the head of its stored file.
    const LEAVES: &[(&str, &str, &str)] = &[(
        "toast",
        "6000",
        "# Not stored: the toast \"Changes saved\" (Success), which leaves by itself\n\
         # 4 s after the preview opens. Read after it has gone.\n",
    )];

    /// Steps done once on the tree of a component at rest.
    struct Case {
        id: &'static str,
        /// As `MIKUI_APPKIT_TREE_STEPS` takes them, see `steps.rs`.
        steps: &'static [&'static str],
        /// What the tree after the last step must hold before it is read,
        /// for what a step opens later than it returns.
        until: Option<&'static str>,
        /// The head of the stored file.
        note: &'static str,
    }

    const fn case(id: &'static str, steps: &'static [&'static str]) -> Case {
        Case {
            id,
            steps,
            until: None,
            note: "",
        }
    }

    const CASES: &[Case] = &[
        // What only shows when open.
        case("select.open", &["press|AXPopUpButton|#1"]),
        case("native-select.open", &["press|AXPopUpButton|Fruit"]),
        case("combobox.press", &["press|AXComboBox|Project framework"]),
        case(
            "combobox.open",
            &["set-value|AXComboBox|Project framework|e"],
        ),
        case("popover.open", &["press|AXButton|Open popover"]),
        case("menubar.open", &["press|AXMenuBarItem|File"]),
        Case {
            id: "toast.show",
            steps: &["press|AXButton|Show toast"],
            until: Some(r#"label="Changes saved""#),
            note: "# Read after the toast of the preview itself has left, so the \"Changes\n\
                   # saved\" here is the one the press adds.\n",
        },
        Case {
            id: "hover-card.focus",
            steps: &["focus|AXButton|@nextjs"],
            // The card opens 700 ms after the focus.
            until: Some("maintained by @vercel."),
            note: "",
        },
        case(
            "context-menu.refused",
            &["press|AXGroup|Document", "show-menu|AXGroup|Document"],
        ),
        case("context-menu.focus", &["focus|AXGroup|Document"]),
        case(
            "context-menu.open",
            &["focus|AXGroup|Document", "key|shift+f10"],
        ),
        // Actions.
        case("data-table.press", &["press|AXButton|Next >"]),
        case("checkbox.press", &["press|AXCheckBox|#1"]),
        case("toggle-group.radio", &["press|AXRadioButton|Align right"]),
        case("toggle.disabled", &["press|AXButton|Italic"]),
        case("slider.increment", &["increment|AXSlider|#1"]),
        case("slider.decrement", &["decrement|AXSlider|#1"]),
        case("button.focus", &["focus|AXButton|Keyboard focus"]),
        case(
            "field.value",
            &["set-value|AXTextField|Display name|Ada Lovelace"],
        ),
        case("field.area-value", &["set-value|AXTextArea|Bio|Two words"]),
        case("field.disabled-value", &["set-value|AXTextField|Plan|Team"]),
        case(
            "textarea.selection",
            &[
                "set-range|AXTextArea|#1|0+4",
                "set-selection|AXTextArea|#1|Send",
            ],
        ),
        // The first static text of the preview; the navigation has five.
        case("typography.selection", &["selection|AXStaticText|#6"]),
    ];

    /// Cases of an application that `host.rs` runs, named as `CASES` are, or
    /// by the application alone for its tree at rest.
    const HOSTED: &[Case] = &[
        case("live-table", &[]),
        case("live-table.change", &["host|change"]),
        // The change first, so the rows that stay show changed texts.
        case(
            "live-table.filter",
            &["host|change", "set-value|AXTextField|Filter|77"],
        ),
        case("extra-tabs", &[]),
        case("extra-tabs.second", &["press|AXRadioButton|Billing"]),
        case("extra-tabs.disabled", &["press|AXRadioButton|Team"]),
        case("extra-dialog", &[]),
        case("extra-dialog.open", &["press|AXButton|Edit profile"]),
        case(
            "extra-dialog.close",
            &["press|AXButton|Edit profile", "press|AXButton|Discard"],
        ),
        case("extra-alert-dialog", &[]),
        case("extra-alert-dialog.open", &["press|AXButton|Delete file"]),
        case(
            "extra-alert-dialog.close",
            &["press|AXButton|Delete file", "press|AXButton|Keep"],
        ),
        case("extra-tooltip", &[]),
        Case {
            id: "extra-tooltip.focus",
            steps: &["focus|AXButton|Save"],
            // The description shows later than the tree comes to rest.
            until: Some("AXHelpTag"),
            note: "",
        },
        case("extra-links", &[]),
        case("extra-headings", &[]),
        case("extra-progress", &[]),
        case("extra-checkbox", &[]),
        case("extra-checkbox.press", &["press|AXCheckBox|Select all"]),
        case("extra-password", &[]),
        case(
            "extra-password.value",
            &["set-value|AXTextField|Password|Zq7#vK9!pX2w"],
        ),
        case(
            "extra-password.selection",
            &[
                "set-value|AXTextField|Password|Zq7#vK9!pX2w",
                "set-range|AXTextField|Password|0+4",
                "selection|AXTextField|Password",
            ],
        ),
        case("extra-menu", &[]),
        case("extra-menu.open", &["press|AXButton|Actions"]),
        case(
            "extra-menu.submenu",
            &["press|AXButton|Actions", "press|AXMenuItem|Share"],
        ),
        case("extra-radios", &[]),
        case("extra-range", &[]),
        case("extra-image", &[]),
    ];

    /// Every password of the cases: what the field starts with, and what a
    /// step writes to it.
    fn passwords() -> Vec<&'static str> {
        let written = HOSTED
            .iter()
            .flat_map(|case| case.steps)
            .filter_map(|step| step.strip_prefix("set-value|AXTextField|Password|"));
        [extra::PASSWORD_AT_START]
            .into_iter()
            .chain(written)
            .collect()
    }

    enum Seen {
        Tree(String),
        Nothing,
        Failed(String),
    }

    fn stored() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/accessibility_tree/stored")
    }

    fn catalogue() -> Vec<String> {
        let output = Command::new(BINARY).arg("--list").output().expect("--list");
        assert!(output.status.success(), "{output:?}");
        let ids: Vec<_> = String::from_utf8(output.stdout)
            .expect("UTF-8")
            .lines()
            .filter_map(|line| line.strip_prefix("  ").map(str::to_owned))
            .collect();
        assert!(!ids.is_empty(), "--list names no component");
        ids
    }

    fn run(id: &str, folder: &Path) -> Seen {
        let path = folder.join(format!("{id}.txt"));
        let component = id.split_once('.').map_or(id, |(component, _)| component);
        let hosted = HOSTED.iter().find(|case| case.id == id);
        let mut command = match hosted {
            Some(_) => {
                let mut command = Command::new(std::env::current_exe().expect("this program"));
                command.env(host::CASE, component);
                command
            }
            None => {
                let mut command = Command::new(BINARY);
                command.arg(component).env("MIKUI_APPKIT", "tree");
                command
            }
        };
        if let Some((_, after, _)) = LEAVES.iter().find(|(name, ..)| *name == component) {
            command.env("MIKUI_APPKIT_TREE_AFTER_MS", after);
        }
        command
            .env_remove("MIKUI_APPKIT_TREE_STEPS")
            .env_remove("MIKUI_APPKIT_TREE_UNTIL");
        if let Some(case) = hosted.or_else(|| CASES.iter().find(|case| case.id == id)) {
            command.env("MIKUI_APPKIT_TREE_STEPS", case.steps.join("\n"));
            if let Some(until) = case.until {
                command.env("MIKUI_APPKIT_TREE_UNTIL", until);
            }
        }
        if hosted.is_some() {
            // The window the application itself would open.
            command.env_remove("MIKUI_APPKIT");
        }
        let mut child = command
            .env("MIKUI_APPKIT_TREE_PATH", &path)
            .env_remove("HEADLESS")
            .spawn()
            .expect("a child process");
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(status) = child.try_wait().expect("the child's status") {
                if status.code() == Some(SKIPPED) {
                    return Seen::Nothing;
                }
                if !status.success() {
                    return Seen::Failed(status.to_string());
                }
                return match std::fs::read_to_string(&path) {
                    Ok(tree) => Seen::Tree(tree),
                    Err(error) => Seen::Failed(format!("no tree: {error}")),
                };
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Seen::Failed(format!("not done after {DEADLINE:?}"));
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn depth(line: &str) -> usize {
        (line.len() - line.trim_start_matches(' ').len()) / 2
    }

    /// Splits a tree of the application into the lines below the navigation
    /// pane and the rest. The one element of the window holds the two panes,
    /// the navigation first.
    fn split(tree: &str) -> (String, String, String) {
        let lines: Vec<&str> = tree.split_inclusive('\n').collect();
        let pane = lines
            .iter()
            .position(|line| depth(line) == 1)
            .expect("the navigation pane");
        let end = lines[pane + 1..]
            .iter()
            .position(|line| depth(line) <= 1)
            .map_or(lines.len(), |at| pane + 1 + at);
        (
            lines[..=pane].concat(),
            lines[pane + 1..end].concat(),
            lines[end..].concat(),
        )
    }

    /// Whether the preview pane, which starts `rest`, holds no more than the
    /// heading the catalogue gives it.
    fn empty(rest: &str) -> bool {
        let pane = rest.lines().skip(1).take_while(|line| depth(line) > 1);
        pane.count() <= 1
    }

    /// Prints the lines that differ, each with its number, 40 at most.
    fn difference(id: &str, stored: &str, seen: &str) {
        let (stored, seen): (Vec<_>, Vec<_>) = (stored.lines().collect(), seen.lines().collect());
        let differing: Vec<usize> = (0..stored.len().max(seen.len()))
            .filter(|&at| stored.get(at) != seen.get(at))
            .collect();
        println!("{id}: {} lines differ", differing.len());
        for &at in differing.iter().take(40) {
            if let Some(line) = stored.get(at) {
                println!("  {} stored: {line}", at + 1);
            }
            if let Some(line) = seen.get(at) {
                println!("  {} seen:   {line}", at + 1);
            }
        }
        println!("  {} lines stored, {} seen", stored.len(), seen.len());
    }

    /// Writes or compares one file. Returns whether the case passed.
    fn check(id: &str, seen: &str, update: bool, out: Option<&Path>) -> bool {
        let file = format!("{id}.txt");
        if let Some(out) = out {
            std::fs::write(out.join(&file), seen).expect("write what was seen");
        }
        if update {
            std::fs::write(stored().join(&file), seen).expect("write a stored tree");
            return true;
        }
        match std::fs::read_to_string(stored().join(&file)) {
            Ok(stored) if stored == seen => true,
            Ok(stored) => {
                difference(id, &stored, seen);
                false
            }
            Err(error) => {
                println!("{id}: no stored tree: {error}");
                false
            }
        }
    }

    pub fn main() {
        if let Ok(case) = std::env::var(host::CASE) {
            if let Err(error) = host::run(&case) {
                eprintln!("{case}: {error}");
                std::process::exit(1);
            }
            return;
        }
        let update = std::env::var("MIKUI_UPDATE_ACCESSIBILITY_TREE").as_deref() == Ok("1");
        if update && std::env::var_os("CI").is_some() {
            println!("the stored trees are not written under CI");
            std::process::exit(1);
        }
        let out = std::env::var_os("MIKUI_ACCESSIBILITY_TREE_OUT").map(PathBuf::from);
        if let Some(out) = &out {
            std::fs::create_dir_all(out).expect("the folder for what was seen");
        }
        let filter = std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
        if filter.as_deref() == Some(complete::NAME) {
            std::process::exit(i32::from(!complete::check(&stored(), &passwords())));
        }
        if filter.as_deref() == Some(format::NAME) {
            let (ran, failed) = format::check();
            println!("accessibility_tree: {ran} format checks ran, {failed} failures");
            std::process::exit(i32::from(failed > 0));
        }
        let (checks, mut failed) = match filter {
            None => format::check(),
            Some(_) => (0, 0),
        };
        let all = catalogue();

        let files: BTreeSet<String> = std::fs::read_dir(stored())
            .map(|folder| {
                folder
                    .map(|entry| entry.expect("a stored file").file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let known: BTreeSet<String> = all
            .iter()
            .map(String::as_str)
            .chain([NAVIGATION])
            .chain(CASES.iter().chain(HOSTED).map(|case| case.id))
            .map(|id| format!("{id}.txt"))
            .collect();
        for file in files.difference(&known) {
            println!("{file}: stored, and no component or case has this name");
            failed += 1;
        }
        if update {
            std::fs::create_dir_all(stored()).expect("the stored folder");
        }

        let ids: Vec<&str> = all
            .iter()
            .map(String::as_str)
            .chain(CASES.iter().chain(HOSTED).map(|case| case.id))
            .filter(|id| filter.as_deref().is_none_or(|filter| id.contains(filter)))
            .collect();
        if ids.is_empty() {
            println!("no case has this name");
            std::process::exit(1);
        }

        let folder = std::env::temp_dir().join(format!("mikui-ax-tree-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder for the cases");
        let next = AtomicUsize::new(0);
        let results = Mutex::new(Vec::new());
        thread::scope(|scope| {
            for _ in 0..SIDE_BY_SIDE {
                scope.spawn(|| loop {
                    let at = next.fetch_add(1, Ordering::SeqCst);
                    let Some(id) = ids.get(at) else { break };
                    let started = Instant::now();
                    let seen = run(id, &folder);
                    println!("test {id} ... {:.1}s", started.elapsed().as_secs_f32());
                    results.lock().expect("not poisoned").push((at, seen));
                });
            }
        });
        let _ = std::fs::remove_dir_all(&folder);
        let mut results = results.into_inner().expect("not poisoned");
        results.sort_by_key(|(at, _)| *at);

        // The navigation to compare with: the stored one, or when writing, the
        // one just seen.
        let mut navigation = std::fs::read_to_string(stored().join("navigation.txt")).ok();
        let from = results.iter().find_map(|(at, seen)| match seen {
            Seen::Tree(tree) if ids[*at] == NAVIGATION_FROM => Some(split(tree).1),
            _ => None,
        });
        if let Some(from) = from {
            failed += usize::from(!check(NAVIGATION, &from, update, out.as_deref()));
            if update {
                navigation = Some(from);
            }
        }

        let mut compared = 0;
        let mut skipped = 0;
        for (at, seen) in &results {
            let id = ids[*at];
            match seen {
                Seen::Tree(tree) => {
                    // Before anything of it can be written.
                    if complete::holds_a_password(tree, &passwords()) {
                        println!("{id}: a password or a part of it was read");
                        failed += 1;
                        continue;
                    }
                    // The record of the steps, then the tree.
                    let at = tree
                        .split_inclusive('\n')
                        .take_while(|line| line.starts_with('>'))
                        .map(str::len)
                        .sum();
                    let (record, tree) = tree.split_at(at);
                    if HOSTED.iter().any(|case| case.id == id) {
                        if tree.is_empty() {
                            println!("{id}: the tree is empty");
                            failed += 1;
                            continue;
                        }
                        compared += 1;
                        let seen = [record, tree].concat();
                        failed += usize::from(!check(id, &seen, update, out.as_deref()));
                        continue;
                    }
                    let (head, pane, rest) = split(tree);
                    let case = CASES.iter().find(|case| case.id == id);
                    let refused = REFUSED_TODAY.iter().any(|(name, _)| *name == id);
                    if case.is_none() && empty(&rest) != refused {
                        println!("{id}: empty preview: {}, expected: {refused}", empty(&rest));
                        failed += 1;
                        continue;
                    }
                    let pane = if navigation.as_deref() == Some(pane.as_str()) {
                        AS_STORED.to_owned()
                    } else {
                        pane
                    };
                    let note = case.map_or_else(
                        || {
                            LEAVES
                                .iter()
                                .find(|(name, ..)| *name == id)
                                .map_or("", |(.., note)| note)
                        },
                        |case| case.note,
                    );
                    compared += 1;
                    failed += usize::from(!check(
                        id,
                        &[note, record, &head, &pane, &rest].concat(),
                        update,
                        out.as_deref(),
                    ));
                }
                Seen::Nothing => {
                    println!("test {id} ... skipped, the window draws nothing");
                    skipped += 1;
                }
                Seen::Failed(why) => {
                    println!("test {id} ... FAILED: {why}");
                    failed += 1;
                }
            }
        }

        if filter.is_none() && !complete::check(&stored(), &passwords()) {
            failed += 1;
        }

        if results.len() != ids.len() {
            println!("a case did not run");
            failed += 1;
        }
        let verb = if update { "written" } else { "compared" };
        println!(
            "accessibility_tree: {compared} of {} cases {verb}, {skipped} skipped, \
             {checks} format checks ran, {failed} failures",
            ids.len()
        );
        let display = [
            "MIKUI_REQUIRE_DISPLAY",
            "MIKUI_ACCESSIBILITY_TREE_REQUIRE_DISPLAY",
        ]
        .iter()
        .any(|name| std::env::var(name).as_deref() == Ok("1"));
        if failed > 0 || (display && skipped > 0) {
            std::process::exit(1);
        }
    }
}
