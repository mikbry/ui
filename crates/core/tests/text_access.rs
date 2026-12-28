//! Writes of assistive technology and automation into editors.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::input_otp::InputOtp;
use mikui_core::components::view_input::EditorProjection;
use mikui_core::components::{Mikui, TextField, Textarea, ViewUpdate};
use mikui_core::platform::{apply_composition, CompositionEvent};
use mikui_core::text_access::{
    add_selection, edit_text, editor_state, remove_selection, replace_range, select_clusters,
    select_range, ShownText, TextAccess, TextAccessOutcome as Outcome,
    TextAccessRefusal as Refusal, TextUnit,
};
use mikui_runtime::{AppTree, NodeId, NodeKind, TextFieldKind};

type Seen = Rc<RefCell<Vec<String>>>;

struct Editor {
    app: Mikui,
    id: NodeId,
    /// The one-time code's view, whose sync reports its change.
    code: Option<NodeId>,
    seen: Seen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Field,
    Area,
    Code,
}

const EDITORS: [Kind; 2] = [Kind::Field, Kind::Area];

fn editor(kind: Kind, value: &str, disabled: bool, class: &str) -> Editor {
    let seen = Seen::default();
    let log = Rc::clone(&seen);
    let on_change = move |text: String| log.borrow_mut().push(text);
    let app = match kind {
        Kind::Field => Mikui::new().child(
            TextField::new(value)
                .disabled(disabled)
                .class(class)
                .on_change(on_change),
        ),
        Kind::Area => Mikui::new().child(
            Textarea::new(value)
                .disabled(disabled)
                .class(class)
                .on_change(on_change),
        ),
        Kind::Code => Mikui::new().child(
            InputOtp::new(6)
                .value(value)
                .disabled(disabled)
                .display_slots()
                .on_change(move |text| on_change(text.to_owned())),
        ),
    };
    let root = app.tree().get(app.tree().root()).unwrap().children[0];
    let (id, code) = if kind == Kind::Code {
        let id = app
            .tree()
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::TextField(_)))
            .unwrap()
            .id;
        (id, Some(root))
    } else {
        (root, None)
    };
    let mut editor = Editor {
        app,
        id,
        code,
        seen,
    };
    editor.settle();
    editor.seen.borrow_mut().clear();
    editor
}

impl Editor {
    fn tree(&mut self) -> &mut AppTree {
        self.app.tree_mut()
    }

    /// What a host does after a change: sync views and fire the reports.
    fn settle(&mut self) {
        if let Some(root) = self.code {
            ViewUpdate::refresh(self.app.tree_mut(), root);
            if let Some(notify) = EditorProjection::take_notification(self.app.tree(), root) {
                notify();
            }
        }
        while let Some((action, value)) = self.app.tree_mut().take_action_report() {
            self.app.tree_mut().fire_action_with(action, value);
        }
    }

    fn write(&mut self, access: TextAccess<'_>) -> Result<Outcome, Refusal> {
        let outcome = edit_text(self.app.tree_mut(), self.id, access);
        self.settle();
        outcome
    }

    /// The text, caret and anchor on screen.
    fn state(&self) -> (String, usize, Option<usize>) {
        match &self.app.tree().get(self.id).unwrap().kind {
            NodeKind::TextField(field) => (field.value.clone(), field.caret, field.anchor),
            NodeKind::Custom { props, .. } => (
                props["value"].as_str().unwrap().to_owned(),
                props["caret"].as_u64().unwrap() as usize,
                props["anchor"].as_u64().map(|at| at as usize),
            ),
            _ => panic!("an editor"),
        }
    }

    /// The selected bytes.
    fn selected(&self) -> std::ops::Range<usize> {
        let (_, caret, anchor) = self.state();
        let anchor = anchor.unwrap_or(caret);
        caret.min(anchor)..caret.max(anchor)
    }

    fn text(&self) -> String {
        self.state().0
    }

    fn reports(&self) -> Vec<String> {
        self.seen.borrow().clone()
    }

    /// Open a composition that shows `text`.
    fn compose(&mut self, text: &str) {
        let id = self.id;
        self.tree().begin_text_composition(id);
        assert!(self.tree().is_composing(id));
        let kind = self.app.tree().get(id).unwrap().kind.clone();
        match kind {
            NodeKind::TextField(_) => {
                self.tree().edit_text_field(id, text, text.len(), None);
            }
            NodeKind::Custom { mut props, .. } => {
                props["value"] = text.into();
                props["caret"] = text.len().into();
                self.tree().edit_textarea(id, &props);
            }
            _ => panic!("an editor"),
        }
        self.settle();
    }

    fn end(&mut self, confirm: bool) {
        let id = self.id;
        if confirm {
            self.tree().end_text_composition(id);
        } else {
            self.tree().cancel_text_composition(id);
        }
        self.settle();
    }

    fn program(&mut self, text: &str) {
        let id = self.id;
        match self.app.tree().get(id).unwrap().kind.clone() {
            NodeKind::TextField(_) => {
                self.tree().set_text_field_value(id, text, text.len(), None);
            }
            NodeKind::Custom { mut props, .. } => {
                props["value"] = text.into();
                props["caret"] = text.len().into();
                self.tree().set_custom_props(id, &props);
            }
            _ => panic!("an editor"),
        }
        self.settle();
    }
}

#[test]
fn a_value_a_selection_and_a_replaced_selection_are_written() {
    for kind in EDITORS {
        let mut editor = editor(kind, "old", false, "");
        assert_eq!(
            editor.write(TextAccess::SetValue("héllo")),
            Ok(Outcome::Changed)
        );
        assert_eq!(editor.state(), ("héllo".into(), 6, None), "{kind:?}");
        // Offsets inside a character and past the end are clamped.
        let select = TextAccess::SetSelection {
            anchor: 2,
            caret: 99,
        };
        assert_eq!(editor.write(select), Ok(Outcome::Changed));
        assert_eq!(editor.state(), ("héllo".into(), 6, Some(1)), "{kind:?}");
        assert_eq!(editor.write(select), Ok(Outcome::Unchanged));
        assert_eq!(
            editor.write(TextAccess::ReplaceSelection("i")),
            Ok(Outcome::Changed)
        );
        assert_eq!(editor.state(), ("hi".into(), 2, None), "{kind:?}");
        assert_eq!(
            editor.write(TextAccess::SetValue("hi")),
            Ok(Outcome::Unchanged)
        );
        assert_eq!(editor.reports(), ["héllo", "hi"], "{kind:?}");
    }
}

#[test]
fn only_a_textarea_keeps_line_breaks() {
    for (kind, expected) in [(Kind::Field, "ab"), (Kind::Area, "a\nb")] {
        let mut editor = editor(kind, "", false, "");
        editor.write(TextAccess::SetValue("a\nb")).unwrap();
        assert_eq!(editor.text(), expected);
    }
}

#[test]
fn a_one_time_code_keeps_its_length_and_filter() {
    let mut code = editor(Kind::Code, "12", false, "");
    assert_eq!(
        code.write(TextAccess::SetValue("12345678")),
        Ok(Outcome::Changed)
    );
    assert_eq!(code.text(), "123456");
    assert_eq!(code.reports(), ["123456"]);
    // A full code takes nothing more at its end.
    code.write(TextAccess::SetSelection {
        anchor: 6,
        caret: 6,
    })
    .unwrap();
    let before = code.state();
    for refused in [
        TextAccess::ReplaceSelection("7"),
        TextAccess::SetValue("ab"),
    ] {
        assert_eq!(code.write(refused), Err(Refusal::Rejected));
        assert_eq!(code.state(), before);
    }
    code.write(TextAccess::SetSelection {
        anchor: 0,
        caret: 2,
    })
    .unwrap();
    assert_eq!(
        code.write(TextAccess::ReplaceSelection("")),
        Ok(Outcome::Changed)
    );
    assert_eq!(code.text(), "3456");
    assert_eq!(code.write(TextAccess::SetValue("")), Ok(Outcome::Changed));
    assert_eq!(code.text(), "");
    assert_eq!(code.reports(), ["123456", "3456", ""]);
}

#[test]
fn disabled_read_only_and_file_fields_are_left_alone() {
    let writes = [TextAccess::SetValue("x"), TextAccess::ReplaceSelection("x")];
    let select = TextAccess::SetSelection {
        anchor: 0,
        caret: 1,
    };
    for kind in [Kind::Field, Kind::Area, Kind::Code] {
        let mut disabled = editor(kind, "12", true, "");
        let before = disabled.state();
        for access in writes.into_iter().chain([select]) {
            assert_eq!(disabled.write(access), Err(Refusal::Disabled), "{kind:?}");
        }
        assert_eq!(disabled.state(), before);
        assert!(disabled.reports().is_empty());
    }
    for kind in EDITORS {
        let mut read_only = editor(kind, "12", false, "readonly");
        for access in writes {
            assert_eq!(read_only.write(access), Err(Refusal::ReadOnly), "{kind:?}");
        }
        assert_eq!(read_only.text(), "12");
        assert_eq!(read_only.write(select), Ok(Outcome::Changed));
        assert!(read_only.reports().is_empty());
    }
    let mut file = Mikui::new().child(TextField::new("").kind(TextFieldKind::File));
    let root = file.tree().root();
    let id = file.tree().get(root).unwrap().children[0];
    let write = edit_text(file.tree_mut(), id, writes[0]);
    assert_eq!(write, Err(Refusal::NotAnEditor));
    let access = TextAccess::SetValue("x");
    let write = edit_text(file.tree_mut(), root, access);
    assert_eq!(write, Err(Refusal::NotAnEditor));
}

#[test]
fn a_password_can_be_set_and_nothing_shows_it() {
    let app = Mikui::new().child(TextField::new("").kind(TextFieldKind::Password));
    let id = app.tree().get(app.tree().root()).unwrap().children[0];
    let mut password = Editor {
        app,
        id,
        code: None,
        seen: Seen::default(),
    };
    let access = TextAccess::SetValue("s3cret");
    let outcome = password.write(access);
    assert_eq!(outcome, Ok(Outcome::Changed));
    assert_eq!(password.text(), "s3cret");
    let shown = format!(
        "{access:?} {:?} {outcome:?} {}",
        TextAccess::ReplaceSelection("s3cret"),
        Refusal::Rejected
    );
    assert!(!shown.contains("s3cret"), "{shown}");
}

#[test]
fn a_write_during_a_composition_is_held() {
    for kind in EDITORS {
        for confirm in [false, true] {
            let mut editor = editor(kind, "a", false, "");
            editor.compose("aに");
            assert_eq!(
                editor.write(TextAccess::SetValue("tool")),
                Ok(Outcome::Held)
            );
            // The next write starts from the held text.
            assert_eq!(
                editor.write(TextAccess::ReplaceSelection("!")),
                Ok(Outcome::Held)
            );
            assert_eq!(
                editor.write(TextAccess::SetValue("tool!")),
                Ok(Outcome::Unchanged)
            );
            assert_eq!(editor.text(), "aに", "{kind:?}");
            assert!(editor.reports().is_empty());
            editor.end(confirm);
            let expected = if confirm { "aに" } else { "tool!" };
            assert_eq!(editor.text(), expected, "{kind:?}");
            assert_eq!(editor.reports(), [expected], "{kind:?}");
        }
        // Composing text that reads as the start: the held write shows.
        let mut editor = editor(kind, "a", false, "");
        editor.compose("a");
        editor.write(TextAccess::SetValue("tool")).unwrap();
        editor.end(true);
        assert_eq!(editor.reports(), ["tool"], "{kind:?}");
    }
}

#[test]
fn a_later_program_write_replaces_a_held_tool_write_without_a_report() {
    for kind in EDITORS {
        let mut editor = editor(kind, "a", false, "");
        editor.compose("aに");
        editor.write(TextAccess::SetValue("tool")).unwrap();
        editor.program("program");
        // A selection of the program's text does not make it the user's.
        editor
            .write(TextAccess::SetSelection {
                anchor: 0,
                caret: 1,
            })
            .unwrap();
        editor.end(false);
        assert_eq!(editor.text(), "program", "{kind:?}");
        assert!(editor.reports().is_empty(), "{kind:?}");
    }
}

#[test]
fn a_held_code_is_filtered_and_reported_once() {
    for confirm in [false, true] {
        let mut code = editor(Kind::Code, "12", false, "");
        code.compose("12に");
        assert_eq!(
            code.write(TextAccess::SetValue("ab")),
            Err(Refusal::Rejected)
        );
        assert_eq!(
            code.write(TextAccess::SetValue("98765432")),
            Ok(Outcome::Held)
        );
        assert_eq!(code.text(), "12に");
        code.end(confirm);
        // What was composed is no digit, so a confirmed one changes nothing
        // and the write shows as after a cancel.
        assert_eq!(code.text(), "987654", "{confirm}");
        assert_eq!(code.reports(), ["987654"], "{confirm}");
    }
    let mut code = editor(Kind::Code, "12", false, "");
    code.compose("123");
    code.write(TextAccess::SetValue("98")).unwrap();
    code.end(true);
    assert_eq!(code.text(), "123");
    assert_eq!(code.reports(), ["123"]);
}

/// A view can give a textarea offsets past its end or inside a character.
#[test]
fn composing_starts_from_a_clamped_selection() {
    use mikui_core::platform::{apply_composition, CompositionEvent};
    for (caret, anchor, shown) in [(99, None, "é日"), (99, Some(1), "日"), (1, Some(99), "日")]
    {
        let mut editor = editor(Kind::Area, "é", false, "");
        let id = editor.id;
        let NodeKind::Custom { props, .. } = &editor.app.tree().get(id).unwrap().kind else {
            panic!("a textarea");
        };
        let mut props = props.clone();
        props["caret"] = caret.into();
        props["anchor"] = anchor.into();
        assert!(editor.tree().set_custom_props(id, &props));
        editor.tree().focus_text_field(id);
        let commit = CompositionEvent::Commit("日".into());
        assert!(apply_composition(editor.tree(), &commit));
        assert_eq!(editor.text(), shown, "caret {caret}, anchor {anchor:?}");
    }
}

#[test]
fn a_range_is_counted_in_the_platforms_units_and_must_fit_the_text() {
    // "a😀é": 1 + 2 + 1 units of UTF-16, three chars, seven bytes.
    for kind in EDITORS {
        let mut editor = editor(kind, "a😀é", false, "");
        let id = editor.id;
        let utf16 = |editor: &mut Editor, at, length| {
            select_range(editor.tree(), id, at, length, TextUnit::Utf16)
        };
        assert_eq!(utf16(&mut editor, 1, 2), Ok(Outcome::Changed), "{kind:?}");
        assert_eq!(editor.selected(), 1..5);
        // Inside the pair, past the end, and overflowing.
        for (at, length) in [(2, 0), (1, 1), (5, 0), (0, 5), (usize::MAX, 2)] {
            assert_eq!(
                utf16(&mut editor, at, length),
                Err(Refusal::OutOfRange),
                "{kind:?} {at} {length}"
            );
        }
        assert_eq!(editor.selected(), 1..5);
        assert_eq!(utf16(&mut editor, 4, 0), Ok(Outcome::Changed));
        assert_eq!(editor.selected(), 7..7);
        let chars = select_range(editor.tree(), id, 2, 1, TextUnit::Chars);
        assert_eq!(chars, Ok(Outcome::Changed));
        assert_eq!(editor.selected(), 5..7);
        editor.settle();
        assert!(editor.seen.borrow().is_empty());
    }
}

#[test]
fn an_editor_shows_its_committed_text_and_a_password_only_its_length() {
    for kind in EDITORS {
        let mut editor = editor(kind, "né", false, "");
        let id = editor.id;
        editor.tree().focus_text_field(id);
        let update = CompositionEvent::Update {
            text: "XYZ".into(),
            selection: None,
        };
        assert!(apply_composition(editor.tree(), &update));
        let state = editor_state(editor.app.tree(), id).unwrap();
        assert!(matches!(&state.value, ShownText::Text(text) if text == "né"));
        assert_eq!(state.selection, 3..3, "{kind:?}");
        assert_eq!(state.multiline, kind == Kind::Area);
        // A range is of the text that the write will change.
        let range = select_range(editor.tree(), id, 0, 2, TextUnit::Utf16);
        assert_eq!(range, Ok(Outcome::Held));
        let long = select_range(editor.tree(), id, 0, 3, TextUnit::Utf16);
        assert_eq!(long, Err(Refusal::OutOfRange));
    }

    let mut app = Mikui::new().child(TextField::new("né😀").kind(TextFieldKind::Password));
    let id = app.tree().get(app.tree().root()).unwrap().children[0];
    app.tree_mut().set_text_field_value(id, "né😀", 7, Some(1));
    let state = editor_state(app.tree(), id).unwrap();
    assert!(matches!(state.value, ShownText::Password { characters: 3 }));
    assert_eq!(state.selection, 1..3);
    // The caret is the end that moves, also the lower one, counted alike.
    assert_eq!(state.caret, 3);
    app.tree_mut().set_text_field_value(id, "né😀", 1, Some(7));
    let state = editor_state(app.tree(), id).unwrap();
    assert_eq!((state.selection, state.caret), (1..3, 1));
    let mut app = Mikui::new().child(TextField::new("né"));
    let id = app.tree().get(app.tree().root()).unwrap().children[0];
    app.tree_mut().set_text_field_value(id, "né", 1, Some(3));
    let state = editor_state(app.tree(), id).unwrap();
    assert_eq!((state.selection, state.caret), (1..3, 1));
}

/// "e" with an acute accent, then a family: two clusters, 21 bytes, seven
/// chars and ten units of UTF-16.
const CLUSTERS: &str = "e\u{301}\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";

/// A range read from an earlier text can end inside a cluster of this one.
#[test]
fn a_range_that_splits_a_cluster_takes_the_whole_of_it() {
    for kind in EDITORS {
        let mut editor = editor(kind, "", false, "");
        editor.write(TextAccess::SetValue(CLUSTERS)).unwrap();
        let id = editor.id;
        for (unit, location, length, expected) in [
            // A caret stays one caret, at the start of its cluster.
            (TextUnit::Utf16, 1, 0, 0..0),
            (TextUnit::Chars, 4, 0, 3..3),
            // Each end moves out.
            (TextUnit::Utf16, 1, 3, 0..21),
            (TextUnit::Utf16, 4, 1, 3..21),
            (TextUnit::Chars, 1, 1, 0..3),
            (TextUnit::Chars, 0, 3, 0..21),
        ] {
            select_range(editor.tree(), id, location, length, unit).unwrap();
            assert_eq!(editor.selected(), expected, "{kind:?} {location} {length}");
        }
    }
    // A password shows a bullet for each char, so none is part of another.
    let mut app = Mikui::new().child(TextField::new(CLUSTERS).kind(TextFieldKind::Password));
    let id = app.tree().get(app.tree().root()).unwrap().children[0];
    select_range(app.tree_mut(), id, 1, 1, TextUnit::Chars).unwrap();
    assert_eq!(editor_state(app.tree(), id).unwrap().selection, 1..2);
}

fn replace(
    editor: &mut Editor,
    start: usize,
    end: usize,
    text: &str,
    unit: TextUnit,
) -> Result<Outcome, Refusal> {
    let id = editor.id;
    let outcome = replace_range(editor.tree(), id, start, end, text, unit);
    editor.settle();
    outcome
}

#[test]
fn a_range_is_replaced_as_one_write() {
    for kind in EDITORS {
        let mut editor = editor(kind, "abcd", false, "");
        let chars = TextUnit::Chars;
        assert_eq!(
            replace(&mut editor, 1, 3, "XY", chars),
            Ok(Outcome::Changed)
        );
        assert_eq!(editor.state(), ("aXYd".into(), 3, None), "{kind:?}");
        // The other way round, and past the end.
        replace(&mut editor, 3, 1, "", chars).unwrap();
        assert_eq!(editor.state(), ("ad".into(), 1, None), "{kind:?}");
        replace(&mut editor, usize::MAX, 9, "!", chars).unwrap();
        assert_eq!(editor.state(), ("ad!".into(), 3, None), "{kind:?}");
        replace(&mut editor, 2, usize::MAX, "", TextUnit::Utf16).unwrap();
        assert_eq!(editor.state(), ("ad".into(), 2, None), "{kind:?}");
        // The same text over itself moves the caret and reports nothing.
        assert_eq!(replace(&mut editor, 0, 1, "a", chars), Ok(Outcome::Changed));
        assert_eq!(editor.state(), ("ad".into(), 1, None), "{kind:?}");
        // Nothing put nowhere moves nothing.
        assert_eq!(
            replace(&mut editor, 0, 0, "", chars),
            Ok(Outcome::Unchanged)
        );
        assert_eq!(editor.state(), ("ad".into(), 1, None), "{kind:?}");
        assert_eq!(editor.reports(), ["aXYd", "ad", "ad!", "ad"], "{kind:?}");
    }
    let mut empty = editor(Kind::Field, "", false, "");
    replace(&mut empty, 0, 5, "new", TextUnit::Chars).unwrap();
    assert_eq!(empty.state(), ("new".into(), 3, None));
    let mut field = editor(Kind::Field, "ab", false, "");
    let breaks = replace(&mut field, 1, 1, "\n", TextUnit::Chars);
    assert_eq!(breaks, Ok(Outcome::Unchanged));
    let mut area = editor(Kind::Area, "one\ntwo\nthree", false, "");
    replace(&mut area, 3, 8, " ", TextUnit::Chars).unwrap();
    assert_eq!(area.state(), ("one three".into(), 4, None));
    let mut arabic = editor(Kind::Field, "مرحبا بك", false, "");
    replace(&mut arabic, 6, 8, "", TextUnit::Chars).unwrap();
    assert_eq!(arabic.text(), "مرحبا ");
}

#[test]
fn a_replaced_range_leaves_no_part_of_a_cluster() {
    for kind in EDITORS {
        for (start, end, text, expected, caret) in [
            // A deletion takes whole clusters.
            (1, 2, "", &CLUSTERS[3..], 0),
            (4, 5, "x", "e\u{301}x", 4),
            // An insertion goes to a boundary.
            (
                4,
                4,
                "x",
                "e\u{301}x\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
                4,
            ),
        ] {
            let mut editor = editor(kind, "", false, "");
            editor.write(TextAccess::SetValue(CLUSTERS)).unwrap();
            replace(&mut editor, start, end, text, TextUnit::Chars).unwrap();
            assert_eq!(editor.state(), (expected.into(), caret, None), "{kind:?}");
        }
    }
    let app = Mikui::new().child(TextField::new("").kind(TextFieldKind::Password));
    let id = app.tree().get(app.tree().root()).unwrap().children[0];
    let mut password = Editor {
        app,
        id,
        code: None,
        seen: Seen::default(),
    };
    password.write(TextAccess::SetValue(CLUSTERS)).unwrap();
    replace(&mut password, 1, 2, "", TextUnit::Utf16).unwrap();
    assert_eq!(password.text(), format!("e{}", &CLUSTERS[3..]));
}

#[test]
fn a_replaced_range_obeys_the_editors_rules() {
    let mut disabled = editor(Kind::Field, "12", true, "");
    let refused = replace(&mut disabled, 0, 1, "3", TextUnit::Chars);
    assert_eq!(refused, Err(Refusal::Disabled));
    let mut read_only = editor(Kind::Area, "12", false, "readonly");
    let refused = replace(&mut read_only, 0, 1, "3", TextUnit::Chars);
    assert_eq!(refused, Err(Refusal::ReadOnly));
    assert_eq!(
        (disabled.text(), read_only.text()),
        ("12".into(), "12".into())
    );
    // Half of a surrogate pair is no place.
    let mut pair = editor(Kind::Field, "\u{1f600}", false, "");
    let refused = replace(&mut pair, 1, 2, "x", TextUnit::Utf16);
    assert_eq!(refused, Err(Refusal::OutOfRange));

    // A one-time code keeps its filter and length, and a refused write moves
    // no selection.
    let mut code = editor(Kind::Code, "123456", false, "");
    let before = code.state();
    for (start, end, text) in [(1, 3, "ab"), (0, 0, "7")] {
        let refused = replace(&mut code, start, end, text, TextUnit::Chars);
        assert_eq!(refused, Err(Refusal::Rejected), "{text}");
        assert_eq!(code.state(), before);
    }
    let nothing = replace(&mut code, 2, 2, "", TextUnit::Chars);
    assert_eq!(nothing, Ok(Outcome::Unchanged));
    assert_eq!(code.state(), before);
    replace(&mut code, 0, 2, "99", TextUnit::Chars).unwrap();
    assert_eq!(code.text(), "993456");
    assert_eq!(code.reports(), ["993456"]);
}

#[test]
fn a_replaced_range_during_a_composition_is_held() {
    for kind in EDITORS {
        for confirm in [false, true] {
            let mut editor = editor(kind, "abc", false, "");
            editor.compose("abcに");
            let held = replace(&mut editor, 0, 1, "X", TextUnit::Chars);
            assert_eq!(held, Ok(Outcome::Held));
            // The next speaks of the held text.
            let held = replace(&mut editor, 1, 1, "Y", TextUnit::Chars);
            assert_eq!(held, Ok(Outcome::Held));
            assert!(editor.reports().is_empty());
            editor.end(confirm);
            let expected = if confirm { "abcに" } else { "XYbc" };
            assert_eq!(editor.text(), expected, "{kind:?}");
            assert_eq!(editor.reports(), [expected], "{kind:?}");
        }
    }
}

#[test]
fn a_tools_selection_in_bytes_takes_whole_clusters_and_keeps_its_direction() {
    for kind in EDITORS {
        let mut editor = editor(kind, "", false, "");
        editor.write(TextAccess::SetValue(CLUSTERS)).unwrap();
        let id = editor.id;
        // Backwards, from inside the family to inside the first cluster.
        select_clusters(editor.tree(), id, 7, 1).unwrap();
        let (_, caret, anchor) = editor.state();
        assert_eq!((caret, anchor), (0, Some(21)), "{kind:?}");
        select_clusters(editor.tree(), id, 7, 7).unwrap();
        assert_eq!(editor.selected(), 3..3, "{kind:?}");
        // As the user's own edit leaves it, a caret is kept where it is.
        editor
            .write(TextAccess::SetSelection {
                anchor: 1,
                caret: 1,
            })
            .unwrap();
        assert_eq!(editor.selected(), 1..1, "{kind:?}");
    }
}

#[test]
fn a_selection_is_added_only_where_there_is_none_and_removed_to_the_caret() {
    for kind in EDITORS {
        for composing in [false, true] {
            let mut editor = editor(kind, "abcd", false, "");
            if composing {
                editor.compose("abcdに");
            }
            let made = if composing {
                Outcome::Held
            } else {
                Outcome::Changed
            };
            let id = editor.id;
            let add = |editor: &mut Editor, at, length| {
                add_selection(editor.app.tree_mut(), id, at, length, TextUnit::Chars)
            };
            assert_eq!(add(&mut editor, 1, 2), Ok(made), "{kind:?} {composing}");
            // There is one selection only.
            assert_eq!(add(&mut editor, 0, 4), Ok(Outcome::Unchanged));
            assert_eq!(remove_selection(editor.app.tree_mut(), id), Ok(made));
            assert_eq!(
                remove_selection(editor.app.tree_mut(), id),
                Ok(Outcome::Unchanged)
            );
            // The caret stayed at the end of the selection.
            editor.write(TextAccess::ReplaceSelection("!")).unwrap();
            if composing {
                editor.end(false);
            }
            assert_eq!(editor.text(), "abc!d", "{kind:?} {composing}");
        }
    }
}
