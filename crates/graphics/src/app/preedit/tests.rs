//! The winit path: marked text stays out of the value, and a program's write
//! waits for the composition to end.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::input_otp::InputOtp;
use mikui_core::components::view_input::EditorProjection;
use mikui_core::components::{Mikui, TextField, Textarea, ViewUpdate};
use mikui_runtime::{AppTree, NodeId, NodeKind};

use super::super::*;
use crate::WgpuRendererRegistry;

type Seen = Rc<RefCell<Vec<String>>>;

struct Host {
    app: WgpuApp,
    field: NodeId,
    other: NodeId,
    seen: Seen,
}

/// Two fields; the first holds `text`, is focused and hears its input method.
fn host(text: &str) -> Host {
    let seen = Seen::default();
    let log = Rc::clone(&seen);
    let core = Mikui::new()
        .child(TextField::new(text).on_change(move |text| log.borrow_mut().push(text)))
        .child(TextField::new("other"));
    let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let children = {
        let core = app.core.as_ref().unwrap().borrow();
        core.tree()
            .get(core.tree().root())
            .unwrap()
            .children
            .clone()
    };
    let mut host = Host {
        app,
        field: children[0],
        other: children[1],
        seen,
    };
    host.focus(host.field);
    host
}

impl Host {
    fn tree<R>(&self, run: impl FnOnce(&mut AppTree) -> R) -> R {
        run(self.app.core.as_ref().unwrap().borrow_mut().tree_mut())
    }

    fn focus(&mut self, field: NodeId) {
        self.app.handle_text_field_focus_click(Some(field));
        self.app.sync_native_text_field_ime();
        self.app.flush_native_text_field_ime();
        self.app.ime_target = Some(field);
        self.app.apply_text_field_ime(Ime::Enabled);
    }

    fn value(&self, field: NodeId) -> String {
        self.tree(|tree| match &tree.get(field).unwrap().kind {
            NodeKind::TextField(field) => field.value.clone(),
            _ => panic!("an editor"),
        })
    }

    fn composing(&self) -> bool {
        self.tree(|tree| tree.is_composing(self.field))
    }

    fn program(&self, text: &str) {
        self.tree(|tree| tree.set_text_field_value(self.field, text, text.len(), None));
    }

    fn ime(&mut self, event: Ime) -> bool {
        self.app.apply_text_field_ime(event)
    }

    fn preedit(&mut self, text: &str) {
        assert!(self.ime(Ime::Preedit(text.into(), Some((text.len(), text.len())))));
    }

    fn commit(&mut self, text: &str) {
        assert!(self.ime(Ime::Preedit(String::new(), None)));
        assert!(self.ime(Ime::Commit(text.into())));
    }

    /// The input method drops the marked text: no commit follows.
    fn drop_marked(&mut self) {
        assert!(self.ime(Ime::Preedit(String::new(), None)));
        self.app.flush_native_text_field_ime();
    }

    fn reports(&self) -> Vec<String> {
        self.seen.borrow().clone()
    }
}

#[test]
fn a_write_taken_back_leaves_no_trace_in_either_row() {
    // The user returns to the start text: no report.
    let mut app = host("Rocket");
    assert!(app.app.select_all_text_field());
    app.preedit("東京");
    assert!(app.composing(), "the public question says so");
    assert_eq!(app.value(app.field), "Rocket");
    app.program("");
    assert_eq!(app.value(app.field), "Rocket");
    app.tree(|tree| tree.withdraw_held_text(app.field));
    assert!(app.ime(Ime::Preedit(String::new(), None)));
    assert!(app.composing(), "an empty preedit ends nothing");
    assert!(app.ime(Ime::Commit("Rocket".into())));
    assert_eq!(app.value(app.field), "Rocket");
    assert!(app.reports().is_empty());
    assert!(!app.composing());

    // The user empties the field: one report. A commit of nothing is a cancel
    // here, so the text is deleted afterwards.
    let mut app = host("Rocket");
    assert!(app.app.select_all_text_field());
    app.preedit("東京");
    app.program("");
    app.tree(|tree| tree.withdraw_held_text(app.field));
    assert!(app.ime(Ime::Commit(String::new())));
    assert!(app.reports().is_empty());
    assert!(app
        .app
        .apply_focused_text_field_key(PhysicalKey::Code(KeyCode::Backspace), None));
    assert_eq!(app.reports(), [""]);
}

#[test]
fn a_held_write_shows_after_a_cancel_and_the_next_commit_reports_once() {
    let mut app = host("Rocket");
    app.preedit("東京");
    app.program("Tokyo");
    app.preedit("東京都");
    assert_eq!(app.value(app.field), "Rocket", "held, and still composing");
    app.drop_marked();
    assert_eq!(app.value(app.field), "Tokyo");
    assert!(!app.composing());
    assert!(app.reports().is_empty());

    app.preedit("東京");
    app.commit("東京");
    assert_eq!(app.reports(), ["Tokyo東京"]);

    // A confirmed composition drops what a program wrote during it.
    app.preedit("に");
    app.program("Apollo");
    app.commit("に");
    assert_eq!(app.value(app.field), "Tokyo東京に");
    assert_eq!(app.reports(), ["Tokyo東京", "Tokyo東京に"]);
}

#[test]
fn an_explicit_confirm_or_cancel_ends_the_native_composition_too() {
    for confirm in [true, false] {
        for noticed_by_the_tick in [true, false] {
            let mut app = host("Rocket");
            app.preedit("東京");
            assert!(app.tree(|tree| if confirm {
                tree.confirm_text_composition(app.field)
            } else {
                tree.cancel_text_composition(app.field)
            }));
            if noticed_by_the_tick {
                app.app.flush_native_text_field_ime();
                assert!(app.app.preedit.is_none());
            }
            app.ime(Ime::Commit("late".into()));
            app.app.flush_native_text_field_ime();
            assert!(app.app.preedit.is_none());
            let expected = if confirm { "Rocket東京" } else { "Rocket" };
            assert_eq!(app.value(app.field), expected);
            let reports: &[&str] = if confirm { &["Rocket東京"] } else { &[] };
            assert_eq!(app.reports(), reports);
            assert!(!app.composing());

            app.ime(Ime::Enabled);
            app.preedit("に");
            app.commit("に");
            assert_eq!(app.value(app.field), format!("{expected}に"));
        }
    }

    // Nothing is marked after an empty preedit, so nothing is committed.
    let mut app = host("Rocket");
    app.preedit("東京");
    assert!(app.ime(Ime::Preedit(String::new(), None)));
    app.tree(|tree| tree.confirm_text_composition(app.field));
    assert_eq!(app.value(app.field), "Rocket");
}

#[test]
fn a_change_of_look_keeps_the_composition() {
    let mut app = host("Rocket");
    app.preedit("東京");
    app.tree(|tree| {
        tree.set_text_field_presentation(app.field, "Another", false);
        tree.set_text_field_invalid(app.field, true);
        tree.set_class(app.field, "w-64").unwrap();
    });
    app.app.rebuild_scene_from_tree();
    assert!(app.app.preedit.is_some() && app.composing());
    app.preedit("東京都");
    app.commit("東京都");
    assert_eq!(app.value(app.field), "Rocket東京都");
    assert_eq!(app.reports(), ["Rocket東京都"]);
}

#[test]
fn leaving_the_field_ends_the_composition_and_shows_the_held_text() {
    type Leave = fn(&mut Host);
    let cases: [Leave; 4] = [
        |app| {
            app.app.handle_text_field_focus_click(Some(app.other));
        },
        |app| {
            app.tree(|tree| tree.set_text_field_presentation(app.field, "", true));
        },
        |app| {
            app.tree(|tree| tree.set_class(app.field, "hidden").unwrap());
        },
        |app| {
            assert!(app.app.apply_escape_press());
        },
    ];
    for leave in cases {
        let mut app = host("Rocket");
        app.preedit("東京");
        app.program("Tokyo");
        leave(&mut app);
        app.app.rebuild_scene_from_tree();
        assert!(app.app.preedit.is_none() && !app.composing());
        assert_eq!(app.value(app.field), "Tokyo");
        assert!(app.reports().is_empty());
        assert!(!app.ime(Ime::Commit("old".into())));
    }

    // A removed field takes its composition with it.
    let mut app = host("Rocket");
    app.preedit("東京");
    app.program("Tokyo");
    app.tree(|tree| tree.remove_node(app.field));
    app.app.rebuild_scene_from_tree();
    assert!(app.app.preedit.is_none() && !app.composing());
    assert!(app.reports().is_empty());
}

#[test]
fn a_read_only_field_takes_a_composition_only_if_it_began_before() {
    let mut app = host("Rocket");
    app.tree(|tree| tree.set_class(app.field, "readonly").unwrap());
    app.preedit("東京");
    assert!(!app.composing());
    app.commit("東京");
    assert_eq!(app.value(app.field), "Rocket");
    assert!(app.reports().is_empty());

    let mut app = host("Rocket");
    app.preedit("東京");
    app.tree(|tree| tree.set_class(app.field, "readonly").unwrap());
    app.commit("東京");
    assert_eq!(app.value(app.field), "Rocket東京");
    assert_eq!(app.reports(), ["Rocket東京"]);
}

#[test]
fn a_users_edit_under_the_marked_text_is_not_overwritten() {
    let mut app = host("Rocket");
    app.preedit("東京");
    app.tree(|tree| tree.edit_text_field(app.field, "typed", 5, None));
    assert!(app.ime(Ime::Commit("東京".into())));
    assert_eq!(app.value(app.field), "typed");
    assert!(app.app.preedit.is_none() && !app.composing());
    assert_eq!(app.reports(), ["typed"]);
}

#[test]
fn a_second_field_is_written_at_once_and_composes_on_its_own() {
    let mut app = host("Rocket");
    app.preedit("東京");
    app.tree(|tree| tree.set_text_field_value(app.other, "now", 3, None));
    assert_eq!(app.value(app.other), "now");
    app.focus(app.other);
    assert!(!app.composing());
    app.preedit("に");
    assert!(app.tree(|tree| tree.is_composing(app.other)));
    app.commit("に");
    assert_eq!(app.value(app.other), "nowに");
    assert_eq!(app.value(app.field), "Rocket");
}

#[test]
fn two_windows_compose_apart_in_either_direction_of_text() {
    let mut first = host("שלום ");
    let mut second = host("مرحبا ");
    first.preedit("עולם");
    second.preedit("عالم");
    second.program("جديد");
    first.commit("עולם");
    assert_eq!(first.reports(), ["שלום עולם"]);
    assert!(second.composing());
    second.drop_marked();
    assert_eq!(second.value(second.field), "جديد");
    assert!(second.reports().is_empty());
}

#[test]
fn a_swapped_out_tree_ends_its_composition_when_it_comes_back() {
    let mut app = host("Rocket");
    let mut other = host("Rocket");
    assert_eq!(app.field, other.field, "the ids repeat");
    other.preedit("他");
    app.preedit("東京");
    app.program("Tokyo");
    let core = Rc::clone(app.app.core.as_ref().unwrap());
    let far = Rc::clone(other.app.core.as_ref().unwrap());
    let swap = || std::mem::swap(core.borrow_mut().tree_mut(), far.borrow_mut().tree_mut());

    swap();
    app.app.bind_interaction();
    assert!(app.app.preedit.is_none());
    assert!(app.composing(), "not the composition of the new tree");

    swap();
    app.app.bind_interaction();
    assert!(!app.composing());
    assert_eq!(app.value(app.field), "Tokyo");
}

#[test]
fn a_one_time_code_is_written_after_its_composition() {
    let seen = Seen::default();
    let log = Rc::clone(&seen);
    let core = Mikui::new().child(
        InputOtp::new(4)
            .value("12")
            .display_slots()
            .on_change(move |code| log.borrow_mut().push(code.to_owned())),
    );
    let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let (root, editor) = {
        let core = app.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let root = tree.get(tree.root()).unwrap().children[0];
        let editor = tree.binding::<EditorProjection>(root).unwrap().editor;
        (root, editor)
    };
    let mut app = Host {
        app,
        field: editor,
        other: editor,
        seen,
    };
    let refresh = |app: &Host| {
        app.tree(|tree| ViewUpdate::refresh(tree, root));
        let notify = app.tree(|tree| EditorProjection::take_notification(tree, root));
        if let Some(notify) = notify {
            notify();
        }
    };
    refresh(&app);
    app.focus(editor);
    app.preedit("3");
    refresh(&app);
    assert!(app.reports().is_empty());
    app.commit("3");
    refresh(&app);
    assert_eq!(app.value(editor), "123");
    assert_eq!(app.reports(), ["123"]);
}

#[test]
fn a_textareas_edits_reach_its_change_handler() {
    let seen = Seen::default();
    let log = Rc::clone(&seen);
    let core =
        Mikui::new().child(Textarea::new("").on_change(move |text| log.borrow_mut().push(text)));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    assert!(app.apply_tab_press(false));
    assert!(app.apply_focused_textarea_key(PhysicalKey::Code(KeyCode::KeyA), Some("a")));
    assert_eq!(*seen.borrow(), ["a"]);
}

#[test]
fn the_shared_text_input_cases_hold() {
    use mikui_core::text_input_cases::{cases, Step};

    for case in cases() {
        let mut app = host(&case.start);
        let mut texts = Vec::new();
        for step in &case.steps {
            match step {
                Step::Compose { text, cursor } => {
                    let cursor = Some((*cursor, *cursor));
                    assert!(app.ime(Ime::Preedit(text.clone(), cursor)));
                }
                Step::Commit(text) if app.composing() => app.commit(text),
                Step::Commit(text) => assert!(app.ime(Ime::Commit(text.clone()))),
                Step::Cancel => app.drop_marked(),
                Step::Key(name) => {
                    let code = match name.as_str() {
                        "Backspace" => KeyCode::Backspace,
                        "Delete" => KeyCode::Delete,
                        "ArrowLeft" => KeyCode::ArrowLeft,
                        "ArrowRight" => KeyCode::ArrowRight,
                        _ => panic!("unknown key {name}"),
                    };
                    let code = PhysicalKey::Code(code);
                    assert!(app.app.apply_focused_text_field_key(code, None));
                }
            }
            // Marked text stays out of the value; the field shows it.
            let shown = app.app.preedit.as_ref().filter(|marked| marked.visible);
            texts.push(shown.map_or_else(
                || app.value(app.field),
                |marked| marked.state.text().to_owned(),
            ));
        }
        assert_eq!(texts, case.texts, "{}", case.name);
        assert_eq!(app.reports(), case.reports, "{}", case.name);
    }
}
