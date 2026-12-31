//! A number field refuses the characters that Chrome's number input refuses.

use mikui_core::components::{Mikui, TextField, TextFieldKind};
use mikui_runtime::{NodeId, NodeKind};

fn app(value: &str) -> (Mikui, NodeId) {
    let app = Mikui::new().child(TextField::new(value).kind(TextFieldKind::Number));
    let id = app.tree().get(app.tree().root()).unwrap().children[0];
    (app, id)
}

fn text(app: &Mikui, id: NodeId) -> (&str, usize) {
    let NodeKind::TextField(field) = &app.tree().get(id).unwrap().kind else {
        panic!("a field");
    };
    (&field.value, field.caret)
}

/// Put `typed` in place of the selection of `old`, as a host does.
fn insert(old: &str, caret: usize, anchor: Option<usize>, typed: &str) -> (String, usize) {
    let (mut app, id) = app(old);
    app.tree_mut().edit_text_field(id, old, caret, anchor);
    let from = anchor.unwrap_or(caret).min(caret);
    let to = anchor.unwrap_or(caret).max(caret);
    let new = [&old[..from], typed, &old[to..]].concat();
    app.tree_mut()
        .edit_text_field(id, &new, from + typed.len(), None);
    let (value, caret) = text(&app, id);
    (value.to_owned(), caret)
}

#[test]
fn the_builder_keeps_the_kind() {
    let (app, id) = app("12");
    let NodeKind::TextField(field) = &app.tree().get(id).unwrap().kind else {
        panic!("a field");
    };
    assert_eq!(field.kind, TextFieldKind::Number);
    assert_eq!(
        serde_json::to_value(field).unwrap()["kind"],
        serde_json::json!("number")
    );
}

#[test]
fn inserted_text_loses_what_chrome_refuses() {
    // Measured in Chrome's number input.
    for (typed, kept) in [
        ("12a", "12"),
        ("a12", "12"),
        ("abc", ""),
        ("+-.,eE0", "+-.e0"),
        ("++1", "++1"),
        ("1+1", "1+1"),
        (" 12 ", "12"),
        ("1 000", "1000"),
        ("1\t2\n", "12"),
        ("$12", "12"),
        ("1,5", "1,5"),
        ("1..2", "1.2"),
        ("1,234.5", "1,2345"),
        ("1e2e3", "1e23"),
        ("e.5", "e5"),
        ("1e.5", "1e5"),
        ("１２．－", "12.-"),
        ("−５＋ｅ١。", "5"),
    ] {
        assert_eq!(
            insert("", 0, None, typed),
            (kept.to_owned(), kept.len()),
            "{typed:?}"
        );
    }
}

#[test]
fn what_is_in_the_field_counts() {
    for (old, caret, anchor, typed, value, after) in [
        ("1.", 2, None, ".", "1.", 2),
        ("1.", 2, None, "2.3", "1.23", 4),
        ("1e", 2, None, "e", "1e", 2),
        ("1.5", 1, None, "e", "1.5", 1),
        ("1e5", 1, None, ".", "1.e5", 2),
        ("1e5", 3, None, ".", "1e5", 3),
        (".5", 0, None, "e", ".5", 0),
        ("12", 0, None, "a3b", "312", 1),
        ("1.5", 3, Some(0), ".", ".", 1),
        // Refused text takes the selection with it.
        ("12", 2, Some(0), "a", "", 0),
    ] {
        assert_eq!(
            insert(old, caret, anchor, typed),
            (value.to_owned(), after),
            "{old} {caret} {typed}"
        );
    }
}

#[test]
fn a_composition_is_filtered_at_its_end() {
    let (mut app, id) = app("1");
    let tree = app.tree_mut();
    tree.begin_text_composition(id);
    tree.edit_text_field(id, "1ni", 3, None);
    assert_eq!(text(&app, id).0, "1ni");
    app.tree_mut().edit_text_field(id, "1２", 4, None);
    app.tree_mut().end_text_composition(id);
    assert_eq!(text(&app, id), ("12", 2));
}

#[test]
fn a_program_writes_what_it_likes() {
    let (mut app, id) = app("abc");
    assert_eq!(text(&app, id).0, "abc");
    app.tree_mut().set_text_field_value(id, "n/a", 3, None);
    assert_eq!(text(&app, id).0, "n/a");
    app.tree_mut().edit_text_field(id, "n/a7", 4, None);
    assert_eq!(text(&app, id), ("n/a7", 4));
}

#[test]
fn a_moved_caret_leaves_the_text() {
    for value in ["1,234.50", "n/a"] {
        let (mut app, id) = app(value);
        let end = value.len();
        for (caret, anchor) in [(end, Some(0)), (1, Some(0)), (end, None)] {
            app.tree_mut().edit_text_field(id, value, caret, anchor);
            assert_eq!(text(&app, id), (value, caret));
        }
        app.tree_mut().edit_text_field(id, value, end, Some(0));
        app.tree_mut().begin_text_composition(id);
        app.tree_mut().end_text_composition(id);
        assert_eq!(text(&app, id).0, value);
    }
}
