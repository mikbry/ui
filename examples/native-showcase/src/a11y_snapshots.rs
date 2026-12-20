//! Accessibility-tree snapshot tests for the native showcase pages.
//!
//! Each page is built offscreen (no window, no GPU), laid out at a fixed
//! 1280x720 viewport at scale 1.0, projected through `mikui-a11y`, and
//! rendered as stable text: one line per node, pre-order, two spaces of
//! indent per depth. The text is compared with a file under
//! `snapshots/a11y/`. A change of role, name, state or action fails the
//! test with a line diff.
//!
//! # Updating a snapshot on purpose
//!
//! After an intended change, rewrite the files and review the diff in git:
//!
//! ```text
//! UPDATE_A11Y_SNAPSHOTS=1 cargo test -p native-showcase a11y
//! ```
//!
//! On macOS add `--features macos-winit`: the navigation-menu route, and so
//! its snapshot test, is only built with winit.
//!
//! A missing snapshot file fails the test; it is only created by that command.
//!
//! # Text format
//!
//! The first line is `# <page> <width>x<height>@<scale>`. Each node line is
//! `<role> "<name>"` (`<role> -` when the node has no name at all, `""` when
//! the name is present but empty) followed by optional fields, in this order:
//! `desc="..."`, `disabled`, `focus=<n>` (focus order), `labelled-by=#<i>`,
//! `described-by=#<i>,#<j>`, `invalid`, `required`, `range=<min>..<max>@<value>`
//! (`@-` when indeterminate), `actions=[press]`. `#<i>` is the pre-order index
//! (0-based) of the referenced node. A role carries its own checked, pressed
//! or heading-level state, e.g. `Checkbox(Checked)`, `ToggleButton(true)`.
//! Quotes, backslashes and newlines in strings are escaped. Bounds and node
//! ids are never printed, so the output is the same on every host and font lane.

use mikui_a11y::{AccessNode, AccessTree};
use mikui_core::components::Mikui as CoreMikui;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const UPDATE_VAR: &str = "UPDATE_A11Y_SNAPSHOTS";

fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

fn number(value: f32) -> String {
    format!("{value}")
}

/// Render the whole tree as the stable text form described in the module docs.
fn render(page: &str, access: &AccessTree) -> String {
    let index: HashMap<_, _> = access.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let mut out = format!("# {page} {WIDTH}x{HEIGHT}@1\n");
    for node in access.iter() {
        let mut depth = 0;
        let mut parent = node.parent;
        while let Some(id) = parent {
            depth += 1;
            parent = access.get(id).and_then(|p| p.parent);
        }
        out.push_str(&"  ".repeat(depth));
        out.push_str(&line(access, &index, node));
        out.push('\n');
    }
    out
}

fn line(
    access: &AccessTree,
    index: &HashMap<mikui_runtime::NodeId, usize>,
    node: &AccessNode,
) -> String {
    let mut s = format!("{:?}", node.role);
    match node.name.as_deref() {
        Some(name) => {
            let _ = write!(s, " \"{}\"", escape(name));
        }
        None => s.push_str(" -"),
    }
    if let Some(description) = &node.description {
        let _ = write!(s, " desc=\"{}\"", escape(description));
    }
    if node.disabled {
        s.push_str(" disabled");
    }
    if let (true, Some(order)) = (node.focusable, node.focus_order) {
        let _ = write!(s, " focus={order}");
    } else if node.focusable {
        s.push_str(" focus=?");
    }
    if let Some(fields) = access.field_relations(node.id) {
        if let Some(label) = fields.labelled_by {
            let _ = write!(s, " labelled-by=#{}", index[&label]);
        }
        if !fields.described_by.is_empty() {
            let ids: Vec<_> = fields
                .described_by
                .iter()
                .map(|id| format!("#{}", index[id]))
                .collect();
            let _ = write!(s, " described-by={}", ids.join(","));
        }
        if fields.invalid {
            s.push_str(" invalid");
        }
        if fields.required {
            s.push_str(" required");
        }
    }
    if let Some(range) = access.range(node.id) {
        let value = range.value.map_or("-".to_owned(), number);
        let _ = write!(
            s,
            " range={}..{}@{value}",
            number(range.min),
            number(range.max)
        );
    }
    if !node.actions.is_empty() {
        let actions: Vec<_> = node
            .actions
            .iter()
            .map(|a| format!("{a:?}").to_lowercase())
            .collect();
        let _ = write!(s, " actions=[{}]", actions.join(","));
    }
    s
}

/// Lay out `app` offscreen at the fixed viewport and project its tree.
fn app_tree(app: mikui_graphics::WgpuApp) -> AccessTree {
    app_tree_with(app, |_| {})
}

/// [`app_tree`], after `change` has edited the page's tree.
fn app_tree_with(
    app: mikui_graphics::WgpuApp,
    change: impl FnOnce(&mut mikui_runtime::AppTree),
) -> AccessTree {
    change(app.core().unwrap().borrow_mut().tree_mut());
    let app = Rc::new(RefCell::new(app));
    let (_, snapshot) = mikui_graphics::WgpuApp::update_owner_frame(
        &app,
        || {},
        || app.borrow_mut().set_surface_size(WIDTH, HEIGHT, 1.0),
    );
    let app = app.borrow();
    let core: &Rc<RefCell<CoreMikui>> = app.core().unwrap();
    let core = core.borrow();
    mikui_a11y::compute_accessibility_tree(core.tree(), &snapshot.unwrap().layout)
}

/// The page as `main` builds it: the page inside the sidebar app.
fn page_tree(args: &[&str]) -> AccessTree {
    app_tree(page_app(args))
}

/// The app `main` builds for the page selected by `args`.
fn page_app(args: &[&str]) -> mikui_graphics::WgpuApp {
    let page = super::showcase_page(args.iter().map(|a| (*a).to_owned()));
    let showcase = mikui_graphics::Mikui::new().unwrap();
    let sidebar = super::showcase_sidebar(showcase.theme_toggle_flag(), page);
    let showcase = showcase.with_sidebar(sidebar);
    #[cfg(feature = "slug")]
    let showcase = {
        let (text, [regular, bold, medium]) = super::showcase_fonts();
        showcase
            .with_slug_font_weights(text, regular, Some(bold), Some(medium))
            .unwrap()
    };
    showcase.into_app()
}

fn snapshot_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("snapshots/a11y")
        .join(format!("{name}.txt"))
}

/// Line diff with `-` (expected) and `+` (actual), three lines of context and
/// 1-based line numbers. `None` when the texts are equal.
fn diff(expected: &str, actual: &str) -> Option<String> {
    if expected == actual {
        return None;
    }
    let a: Vec<&str> = expected.lines().collect();
    let b: Vec<&str> = actual.lines().collect();
    // Longest common subsequence table.
    let mut lcs = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] = if a[i] == b[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    // (marker, old line number, new line number, text)
    let mut ops: Vec<(char, usize, usize, &str)> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            ops.push((' ', i + 1, j + 1, a[i]));
            i += 1;
            j += 1;
        } else if j < b.len() && (i == a.len() || lcs[i][j + 1] >= lcs[i + 1][j]) {
            ops.push(('+', 0, j + 1, b[j]));
            j += 1;
        } else {
            ops.push(('-', i + 1, 0, a[i]));
            i += 1;
        }
    }
    const CONTEXT: usize = 3;
    let mut keep = vec![false; ops.len()];
    for (k, op) in ops.iter().enumerate() {
        if op.0 != ' ' {
            for slot in &mut keep[k.saturating_sub(CONTEXT)..(k + CONTEXT + 1).min(ops.len())] {
                *slot = true;
            }
        }
    }
    let mut out = String::new();
    let mut skipped = false;
    for (k, (mark, old, new, text)) in ops.iter().enumerate() {
        if !keep[k] {
            skipped = true;
            continue;
        }
        if skipped {
            out.push_str("   ...\n");
            skipped = false;
        }
        let number = if *mark == '+' { *new } else { *old };
        let _ = writeln!(out, "{mark}{number:>5} | {text}");
    }
    if skipped {
        out.push_str("   ...\n");
    }
    Some(out)
}

/// Compare `actual` with the stored snapshot `name`. The error is the full
/// failure message. Never writes a file.
fn compare(name: &str, expected: Option<&str>, actual: &str) -> Result<(), String> {
    let update = "UPDATE_A11Y_SNAPSHOTS=1 cargo test -p native-showcase a11y \
                  (on macOS add --features macos-winit)";
    let Some(expected) = expected else {
        return Err(format!(
            "accessibility snapshot `{name}` is missing ({}).\nCreate it with: {update}",
            snapshot_path(name).display()
        ));
    };
    match diff(expected, actual) {
        None => Ok(()),
        Some(diff) => Err(format!(
            "accessibility snapshot `{name}` changed (`-` snapshot, `+` current):\n{diff}\n\
             If the change is intended, update the snapshot with: {update}"
        )),
    }
}

fn check(name: &str, args: &[&str]) {
    check_tree(name, &page_tree(args));
}

fn check_tree(name: &str, tree: &AccessTree) {
    let actual = render(name, tree);
    let path = snapshot_path(name);
    if std::env::var_os(UPDATE_VAR).is_some_and(|v| v == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    // A checkout with CRLF line endings must compare equal.
    let expected = std::fs::read_to_string(&path)
        .ok()
        .map(|text| text.replace("\r\n", "\n"));
    if let Err(message) = compare(name, expected.as_deref(), &actual) {
        panic!("{message}");
    }
}

#[test]
fn default_page_matches_snapshot() {
    check("default", &[]);
}

#[test]
fn popover_page_matches_snapshot() {
    check("popover", &["--popover"]);
}

#[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
#[test]
fn navigation_menu_page_matches_snapshot() {
    let app = super::navigation_menu::preview_app().unwrap();
    check_tree("navigation-menu", &app_tree(app));
}

#[test]
fn render_is_deterministic_and_escapes_one_line_per_node() {
    let access = page_tree(&["--popover"]);
    let text = render("popover", &access);
    assert_eq!(text, render("popover", &page_tree(&["--popover"])));
    assert_eq!(text.lines().count(), access.len() + 1);
    assert_eq!(escape("a\"b\nc\\"), "a\\\"b\\nc\\\\");
}

#[test]
fn a_changed_role_or_name_is_reported_as_a_readable_diff() {
    let text = "# page 1280x720@1\nGeneric \"\"\n  Button \"Open\" focus=0 actions=[press]\n  Label \"Done\"\n";

    let renamed = text.replace("\"Open\"", "\"Opened\"");
    let message = compare("page", Some(text), &renamed).unwrap_err();
    let minus = message.lines().find(|l| l.starts_with('-')).unwrap();
    let plus = message.lines().find(|l| l.starts_with('+')).unwrap();
    assert!(
        minus.ends_with("Button \"Open\" focus=0 actions=[press]"),
        "{message}"
    );
    assert!(
        plus.ends_with("Button \"Opened\" focus=0 actions=[press]"),
        "{message}"
    );
    assert!(message.contains(UPDATE_VAR));

    let rerole = text.replace("Button", "Link");
    let message = compare("page", Some(text), &rerole).unwrap_err();
    let minus = message.lines().find(|l| l.starts_with('-')).unwrap();
    let plus = message.lines().find(|l| l.starts_with('+')).unwrap();
    assert!(minus.contains("Button \"Open\""), "{message}");
    assert!(plus.contains("Link \"Open\""), "{message}");
}

#[test]
fn missing_snapshot_and_identical_text_are_distinguished() {
    assert!(compare("x", Some("a\n"), "a\n").is_ok());
    assert!(compare("x", None, "a\n").unwrap_err().contains("missing"));
}

#[test]
fn a_changed_role_or_name_in_a_page_fails_its_snapshot() {
    use mikui_runtime::{NodeKind, TextVariant};
    // The unchanged page, rendered fresh: the snapshot file is left to the
    // page's own test, which may rewrite it under UPDATE_A11Y_SNAPSHOTS.
    let baseline = render("popover", &page_tree(&["--popover"]));
    // A shown button renamed in the page (some buttons sit in closed
    // overlays), then a shown heading of any level made body text.
    let rename = |tree: &mut mikui_runtime::AppTree| {
        let id = tree
            .nodes()
            .find(|node| match &node.kind {
                NodeKind::Button(button) => {
                    baseline.contains(&format!("Button \"{}\"", escape(&button.label)))
                }
                _ => false,
            })
            .map(|node| node.id)
            .expect("the page shows a button");
        assert!(tree.set_button_label(id, "Renamed button"));
    };
    let rerole = |tree: &mut mikui_runtime::AppTree| {
        let id = tree
            .nodes()
            .find(|node| match &node.kind {
                NodeKind::Text(text) => text.variant.heading_level().is_some_and(|level| {
                    baseline.contains(&format!("Heading({level}) \"{}\"", escape(&text.content)))
                }),
                _ => false,
            })
            .map(|node| node.id)
            .expect("the page shows a heading");
        let Some(NodeKind::Text(text)) = tree.get_mut(id).map(|node| &mut node.kind) else {
            unreachable!()
        };
        text.variant = TextVariant::Body;
        tree.mark_dirty();
    };
    let renamed = render("popover", &app_tree_with(page_app(&["--popover"]), rename));
    let message = compare("popover", Some(&baseline), &renamed).unwrap_err();
    assert!(
        message
            .lines()
            .any(|l| l.starts_with('-') && l.contains("Button \"")),
        "{message}"
    );
    assert!(
        message
            .lines()
            .any(|l| l.starts_with('+') && l.contains("Button \"Renamed button\"")),
        "{message}"
    );
    let reroled = render("popover", &app_tree_with(page_app(&["--popover"]), rerole));
    let message = compare("popover", Some(&baseline), &reroled).unwrap_err();
    assert!(
        message
            .lines()
            .any(|l| l.starts_with('-') && l.contains("Heading(")),
        "{message}"
    );
    assert!(
        message
            .lines()
            .any(|l| l.starts_with('+') && l.contains("StaticText \"")),
        "{message}"
    );
}
