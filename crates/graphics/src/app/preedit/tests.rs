//! The winit path: marked text stays out of the value, and a program's write
//! waits for the composition to end.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::input_otp::InputOtp;
use mikui_core::components::view_input::EditorProjection;
use mikui_core::components::{Combobox, Mikui, TextField, Textarea, ViewUpdate};
use mikui_runtime::{AppTree, NodeId, NodeKind};

use super::super::*;
use crate::platform::NamedKey;
use crate::types::Point;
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
            NodeKind::Custom { props, .. } => props["value"].as_str().unwrap().to_owned(),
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
fn a_lost_graphics_device_keeps_the_composition() {
    let mut host = host("R");
    host.preedit("kyo");
    let now = std::time::Instant::now();
    host.app
        .record_render_outcome(crate::render::RenderOutcome::DeviceLost, now);
    // Input goes on while nothing is drawn.
    host.app.rebuild_scene_from_tree();
    host.preedit("kyoto");
    assert!(host.composing());
    host.app
        .record_render_outcome(crate::render::RenderOutcome::Drawn, now);
    host.app.rebuild_scene_from_tree();
    assert!(host.composing());
    assert_eq!(host.value(host.field), "R");
    host.commit("kyoto");
    assert_eq!(host.value(host.field), "Rkyoto");
    assert_eq!(host.reports(), ["Rkyoto"]);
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
    assert!(!app.ime(Ime::Preedit("東京".into(), Some((6, 6)))));
    assert!(app.app.preedit.is_none() && !app.composing());
    assert!(!app.ime(Ime::Commit("東京".into())));
    assert_eq!(app.value(app.field), "Rocket");
    assert!(app.reports().is_empty());

    let mut app = host("Rocket");
    app.preedit("東京");
    app.tree(|tree| tree.set_class(app.field, "readonly").unwrap());
    app.commit("東京");
    assert_eq!(app.value(app.field), "Rocket東京");
    assert_eq!(app.reports(), ["Rocket東京"]);
}

/// The window's input method is for an editor that can start a composition.
#[test]
fn a_read_only_editor_has_no_input_method_but_finishes_its_composition() {
    for multiline in [false, true] {
        let mut app = if multiline {
            area("a", "")
        } else {
            host("Rocket")
        };
        let read_only = |app: &mut Host, on: bool| {
            let class = if on { "readonly" } else { "" };
            app.tree(|tree| tree.set_class(app.field, class).unwrap());
            app.app.sync_native_text_field_ime();
            app.app.flush_native_text_field_ime();
        };
        assert_eq!(app.app.ime_target, Some(app.field));
        read_only(&mut app, true);
        assert_eq!(app.app.ime_target, None, "multiline {multiline}");
        assert!(!app.app.takes_composition(app.field));
        read_only(&mut app, false);
        assert!(app.app.takes_composition(app.field));
        // With no window, only a focus asks for the target again.
        app.focus(app.field);
        app.preedit("東京");
        read_only(&mut app, true);
        assert_eq!(app.app.ime_target, Some(app.field), "it composes");
        app.commit("東京");
        assert!(app.value(app.field).ends_with("東京"));
        app.app.sync_native_text_field_ime();
        app.app.flush_native_text_field_ime();
        assert_eq!(app.app.ime_target, None);
    }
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

/// As [`host`], with a textarea as the first editor and its caret after `head`.
fn area(head: &str, tail: &str) -> Host {
    let seen = Seen::default();
    let log = Rc::clone(&seen);
    let core = Mikui::new()
        .child(
            Textarea::new(format!("{head}{tail}"))
                .on_change(move |text| log.borrow_mut().push(text)),
        )
        .child(TextField::new("other"));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(480, 320, 1.);
    app.rebuild_scene_from_tree();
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
    host.select(head.len(), None);
    host.focus(host.field);
    host
}

impl Host {
    fn select(&self, caret: usize, anchor: Option<usize>) {
        self.tree(|tree| {
            mikui_core::components::textarea::edit(tree, self.field, |state| {
                *state = mikui_core::headless::TextareaEditState::from_parts(
                    state.text(),
                    caret,
                    anchor,
                );
            })
        });
    }

    fn selection(&self) -> (u64, Option<u64>) {
        self.tree(|tree| match &tree.get(self.field).unwrap().kind {
            NodeKind::Custom { props, .. } => {
                (props["caret"].as_u64().unwrap(), props["anchor"].as_u64())
            }
            _ => panic!("a textarea"),
        })
    }

    fn key(&mut self, code: KeyCode) -> bool {
        self.app
            .apply_focused_textarea_key(PhysicalKey::Code(code), None)
    }
}

#[test]
fn the_shared_text_input_cases_hold_between_the_lines_of_a_textarea() {
    use mikui_core::text_input_cases::{cases, Step};

    for case in cases() {
        let wrap = |text: &str| format!("0\n{text}\nz");
        let mut app = area(&format!("0\n{}", case.start), "\nz");
        let mut texts = Vec::new();
        for step in &case.steps {
            match step {
                Step::Compose { text, cursor } => {
                    assert!(app.ime(Ime::Preedit(text.clone(), Some((*cursor, *cursor)))));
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
                    assert!(app.key(code));
                }
            }
            texts.push(app.value(app.field));
        }
        let expected: Vec<_> = case.texts.iter().map(|text| wrap(text)).collect();
        assert_eq!(texts, expected, "{}", case.name);
        let expected: Vec<_> = case.reports.iter().map(|text| wrap(text)).collect();
        assert_eq!(app.reports(), expected, "{}", case.name);
        assert!(!app.composing(), "{}", case.name);
    }
}

#[test]
fn a_return_confirms_marked_text_and_then_breaks_the_line() {
    let mut app = area("a\n", "\nz");
    app.preedit("東京");
    // The input method owns the Return that confirms.
    app.key(KeyCode::Enter);
    assert_eq!(app.value(app.field), "a\n東京\nz");
    app.commit("東京");
    assert_eq!(app.value(app.field), "a\n東京\nz");
    assert!(app.key(KeyCode::Enter));
    assert_eq!(app.value(app.field), "a\n東京\n\nz");
}

#[test]
fn escape_restores_the_text_and_selection_of_a_composing_textarea() {
    let mut app = area("a\nbc", "\nz");
    app.select(2, Some(4));
    app.preedit("東京");
    assert_eq!(app.value(app.field), "a\n東京\nz");
    assert!(app.app.apply_escape_press());
    assert_eq!(app.value(app.field), "a\nbc\nz");
    assert_eq!(app.selection(), (2, Some(4)));
    assert!(!app.composing() && app.app.preedit.is_none());
    assert!(app.reports().is_empty());
}

#[test]
fn leaving_a_composing_textarea_cancels_and_keeps_nothing() {
    type Leave = fn(&mut Host);
    let cases: [Leave; 7] = [
        |app| {
            app.app.handle_text_field_focus_click(Some(app.other));
        },
        |app| {
            let now = std::time::Instant::now();
            app.app.handle_mouse_press(Point::new(470.0, 310.0), now);
        },
        // What a window that loses the focus does.
        |app| app.app.reset_native_text_field_ime(None),
        |app| {
            assert!(app.ime(Ime::Disabled));
        },
        |app| {
            app.tree(|tree| tree.set_class(app.field, "hidden").unwrap());
        },
        |app| {
            app.tree(|tree| {
                let NodeKind::Custom { props, .. } = &tree.get(app.field).unwrap().kind else {
                    panic!("a textarea")
                };
                let mut props = props.clone();
                // Not a write of the text, which would be held and shown.
                props.as_object_mut().unwrap().remove("value");
                props["disabled"] = true.into();
                tree.set_custom_props(app.field, &props);
            });
        },
        // An empty preedit with no commit after it.
        |app| app.drop_marked(),
    ];
    for (index, leave) in cases.into_iter().enumerate() {
        let mut app = area("a\nb", "\nz");
        app.preedit("東京");
        leave(&mut app);
        app.app.rebuild_scene_from_tree();
        assert!(app.app.preedit.is_none() && !app.composing(), "{index}");
        assert_eq!(app.value(app.field), "a\nb\nz", "{index}");
        assert!(app.reports().is_empty(), "{index}");
    }

    let mut app = area("a\nb", "\nz");
    app.preedit("東京");
    app.tree(|tree| tree.remove_node(app.field));
    app.app.rebuild_scene_from_tree();
    assert!(app.app.preedit.is_none() && !app.composing());
    assert!(app.reports().is_empty());
}

#[test]
fn a_replaced_tree_cancels_its_textareas_composition_when_it_comes_back() {
    let mut app = area("a\nb", "");
    let other = area("a\nb", "");
    app.preedit("東京");
    let core = Rc::clone(app.app.core.as_ref().unwrap());
    let far = Rc::clone(other.app.core.as_ref().unwrap());
    let swap = || std::mem::swap(core.borrow_mut().tree_mut(), far.borrow_mut().tree_mut());
    swap();
    app.app.bind_interaction();
    assert!(app.app.preedit.is_none());
    swap();
    app.app.bind_interaction();
    assert!(!app.composing());
    assert_eq!(app.value(app.field), "a\nb");
    assert!(app.reports().is_empty());
}

#[test]
fn a_write_during_a_textareas_composition_waits_for_its_end() {
    use mikui_core::text_access::{edit_text, TextAccess};

    for by_client in [false, true] {
        let mut app = area("a\nb", "");
        app.preedit("東京");
        app.tree(|tree| {
            if by_client {
                edit_text(tree, app.field, TextAccess::SetValue("x\ny")).unwrap();
            } else {
                mikui_core::components::textarea::edit(tree, app.field, |_| {});
                let NodeKind::Custom { props, .. } = &tree.get(app.field).unwrap().kind else {
                    panic!("a textarea")
                };
                let mut props = props.clone();
                props["value"] = "x\ny".into();
                tree.set_custom_props(app.field, &props);
            }
        });
        assert_eq!(app.value(app.field), "a\nb東京", "held");
        app.drop_marked();
        assert_eq!(app.value(app.field), "x\ny", "{by_client}");
        let reports: &[&str] = if by_client { &["x\ny"] } else { &[] };
        assert_eq!(app.reports(), reports);
    }
}

#[test]
fn a_program_ends_a_textareas_native_composition_too() {
    for confirm in [true, false] {
        for noticed_by_the_tick in [true, false] {
            let mut app = area("a\n", "\nz");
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
            assert!(app.app.preedit.is_none() && !app.composing());
            let expected = if confirm { "a\n東京\nz" } else { "a\n\nz" };
            assert_eq!(app.value(app.field), expected);
        }
    }
}

#[test]
fn a_read_only_textarea_takes_no_typed_text_by_keys_or_the_input_method() {
    let mut app = area("a\nb", "\nz");
    app.tree(|tree| tree.set_class(app.field, "readonly").unwrap());
    app.app.rebuild_scene_from_tree();

    assert!(!app.ime(Ime::Preedit("東京".into(), Some((6, 6)))));
    assert!(!app.composing());
    app.app.rebuild_scene_from_tree();
    assert_eq!(underlines(&app.app), 0);
    app.ime(Ime::Commit("東京".into()));
    assert_eq!(app.value(app.field), "a\nb\nz");

    for code in [KeyCode::Enter, KeyCode::Backspace, KeyCode::Delete] {
        app.key(code);
    }
    app.app
        .apply_focused_textarea_key(PhysicalKey::Code(KeyCode::KeyA), Some("a"));
    let snapshot = focused_editable_snapshot(app.app.core.as_ref().unwrap()).unwrap();
    apply_clipboard_paste_to_core(app.app.core.as_ref().unwrap(), &snapshot, "pasted");
    // Cut of a selection.
    app.select(0, Some(3));
    let core = app.app.core.clone().unwrap();
    let selected = focused_editable_snapshot(&core).unwrap();
    assert!(selected.cut_text().is_some());
    delete_focused_editable_selection_if_unchanged(&core, &selected);
    app.select(3, None);
    assert_eq!(app.value(app.field), "a\nb\nz");
    assert!(app.reports().is_empty());

    // The caret and the selection still move.
    app.key(KeyCode::ArrowLeft);
    assert_eq!(app.selection(), (2, None));

    // A program's write still works.
    app.tree(|tree| {
        let NodeKind::Custom { props, .. } = &tree.get(app.field).unwrap().kind else {
            panic!("a textarea")
        };
        let mut props = props.clone();
        props["value"] = "program".into();
        tree.set_custom_props(app.field, &props);
    });
    assert_eq!(app.value(app.field), "program");
}

#[test]
fn a_textarea_made_read_only_while_composing_takes_the_text() {
    let mut app = area("a\n", "");
    app.preedit("東京");
    app.tree(|tree| tree.set_class(app.field, "readonly").unwrap());
    app.commit("東京");
    assert_eq!(app.value(app.field), "a\n東京");
    assert_eq!(app.reports(), ["a\n東京"]);
}

/// The underlines that the desktop walk painted.
fn underlines(app: &WgpuApp) -> usize {
    use crate::types::Primitive;

    let color = app.theme.input(true).caret_color;
    app.scene()
        .primitives
        .iter()
        .filter(|primitive| {
            matches!(primitive, Primitive::Quad(q) if q.fill == color && q.rect.size.height == 1.0)
        })
        .count()
}

#[test]
fn a_textareas_marked_text_is_underlined_until_it_is_committed() {
    let mut app = area("a\n", "\nz");
    assert_eq!(underlines(&app.app), 0);
    app.preedit("東京");
    app.app.rebuild_scene_from_tree();
    assert_eq!(underlines(&app.app), 1);
    // The same text stays on screen.
    app.commit("東京");
    app.app.rebuild_scene_from_tree();
    assert_eq!(underlines(&app.app), 0);
}

#[test]
fn a_textareas_candidate_window_follows_the_painted_caret_of_a_scrolled_line() {
    use crate::types::Primitive;
    use mikui_core::components::{ScrollArea, View};

    let core = Mikui::new().child(
        ScrollArea::new()
            .class("h-48")
            .child(View::new().class("h-24"))
            .child(Textarea::new("one\n"))
            .child(View::new().class("h-96")),
    );
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_ui_scale(1.5);
    app.set_surface_size(720, 480, 1.);
    app.outbox = Some(Default::default());
    app.rebuild_scene_from_tree();
    let (area, editor) = {
        let core = app.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let area = tree.get(tree.root()).unwrap().children[0];
        (area, tree.get(area).unwrap().children[1])
    };
    app.handle_text_field_focus_click(Some(editor));
    app.sync_native_text_field_ime();
    app.flush_native_text_field_ime();
    app.ime_target = Some(editor);
    app.apply_text_field_ime(Ime::Enabled);
    app.rebuild_scene_from_tree();
    let caret = app.caret_rect.expect("a painted caret");

    app.interaction.scroll_offsets.insert(area, 30.0);
    app.rebuild_scene_from_tree();
    let scrolled = app.caret_rect.expect("still on screen");
    assert!((caret.origin.y - scrolled.origin.y - 30.0).abs() < 0.01);

    assert!(app.apply_text_field_ime(Ime::Preedit("にほ".into(), Some((6, 6)))));
    app.rebuild_scene_from_tree();
    let caret = app.caret_rect.expect("the composing caret");
    assert!(caret.origin.x > scrolled.origin.x);
    assert_eq!(caret.origin.y, scrolled.origin.y, "on the second line");
    let color = app.theme.input(true).caret_color;
    assert!(app.scene().primitives.iter().any(|primitive| {
        // Painted in the scrolled content's own coordinates.
        matches!(primitive, Primitive::Quad(q) if q.fill == color
            && q.rect.size.height == caret.size.height
            && q.rect.origin.x == caret.origin.x)
    }));
    let outbox = app.outbox.clone().unwrap();
    // A key moves the caret, and the next frame tells the input method.
    assert!(app.apply_text_field_ime(Ime::Commit("にほ".into())));
    assert!(app.apply_focused_textarea_key(PhysicalKey::Code(KeyCode::ArrowUp), None));
    while outbox.pop().is_some() {}
    app.own_window_event(WindowEvent::RedrawRequested, &mut None);
    let above = app.caret_rect.expect("a painted caret");
    assert!(above.origin.y < caret.origin.y, "on the first line");
    let mut given = None;
    while let Some(effect) = outbox.pop() {
        if let effects::Effect::CaretArea(area) = effect {
            given = Some(area);
        }
    }
    let (caret, given) = (above, given.expect("a caret area"));
    assert_eq!(
        (given.origin.x, given.origin.y, given.size.height),
        (
            caret.origin.x * 1.5,
            caret.origin.y * 1.5,
            caret.size.height * 1.5
        )
    );
}

#[test]
fn a_live_window_turns_its_input_method_on_on_desktop_systems() {
    let editor = host("").field;
    for (platform, on) in [
        ("macos", true),
        ("windows", true),
        ("linux", true),
        ("freebsd", false),
    ] {
        let expected = on.then_some(editor);
        assert_eq!(
            live_ime_target(platform, true, Some(editor)),
            expected,
            "{platform}"
        );
        assert_eq!(live_ime_target(platform, false, Some(editor)), None);
        assert_eq!(live_ime_target(platform, true, None), None);
    }
}

#[test]
fn only_a_press_the_input_method_took_is_left_alone() {
    let taken = Key::Named(NamedKey::Process);
    assert!(taken_by_input_method(&taken, ElementState::Pressed));
    assert!(!taken_by_input_method(&taken, ElementState::Released));
    let enter = Key::Named(NamedKey::Enter);
    assert!(!taken_by_input_method(&enter, ElementState::Pressed));
}

/// As [`host`], with a textarea first.
fn area_host(text: &str) -> Host {
    let seen = Seen::default();
    let log = Rc::clone(&seen);
    let core = Mikui::new()
        .child(Textarea::new(text).on_change(move |text| log.borrow_mut().push(text)))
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

/// What one Windows message of the input method gives, as winit 0.30.13
/// reports it, and what must be true after the turn that follows it.
struct Message {
    events: Vec<Ime>,
    /// The committed text and what is marked after it.
    committed: &'static str,
    marked: &'static str,
    reports: &'static [&'static str],
    composing: bool,
}

fn message(
    events: Vec<Ime>,
    committed: &'static str,
    marked: &'static str,
    reports: &'static [&'static str],
    composing: bool,
) -> Message {
    Message {
        events,
        committed,
        marked,
        reports,
        composing,
    }
}

fn marked(text: &str) -> Ime {
    Ime::Preedit(text.into(), Some((text.len(), text.len())))
}

/// `WM_IME_COMPOSITION` with a result, and the end of `WM_IME_ENDCOMPOSITION`
/// when it brings the result: an empty preedit, then the commit.
fn result(text: &str) -> [Ime; 2] {
    [Ime::Preedit(String::new(), None), Ime::Commit(text.into())]
}

/// Two compositions, each between its own `Enabled` and `Disabled`.
fn twice() -> Vec<Message> {
    vec![
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(result("に").to_vec(), "Rに", "", &["Rに"], false),
        message(vec![Ime::Disabled], "Rに", "", &["Rに"], false),
        message(vec![Ime::Enabled], "Rに", "", &["Rに"], false),
        message(vec![marked("ほ")], "Rに", "ほ", &["Rに"], true),
        message(result("ほ").to_vec(), "Rにほ", "", &["Rに", "Rにほ"], false),
        message(vec![Ime::Disabled], "Rにほ", "", &["Rに", "Rにほ"], false),
    ]
}

/// One message commits and marks the next text, with no `Enabled` between.
fn commit_then_next() -> Vec<Message> {
    let mut both = result("に").to_vec();
    both.push(marked("ほ"));
    vec![
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(both, "Rに", "ほ", &["Rに"], true),
        message(result("ほ").to_vec(), "Rにほ", "", &["Rに", "Rにほ"], false),
        message(vec![Ime::Disabled], "Rにほ", "", &["Rに", "Rにほ"], false),
    ]
}

/// The Korean input method: the composition ends with its result still to be
/// read, and winit reads it in that message. The `WM_IME_COMPOSITION` that
/// follows finds the composition ended, so winit drops it: nothing arrives.
fn korean() -> Vec<Message> {
    let mut end = result("한").to_vec();
    end.push(Ime::Disabled);
    vec![
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![marked("한")], "R", "한", &[], true),
        message(end, "R한", "", &["R한"], false),
        // Were it sent after all, it would not be taken twice.
        message(result("한").to_vec(), "R한", "", &["R한"], false),
    ]
}

/// A cancel. winit sends the empty preedit, and at the end of the composition
/// either nothing more or the empty result that it reads there.
fn cancel() -> Vec<Message> {
    let empty = Ime::Preedit(String::new(), None);
    let mut end = result("").to_vec();
    end.push(Ime::Disabled);
    vec![
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(vec![empty.clone()], "R", "", &[], false),
        message(vec![Ime::Disabled], "R", "", &[], false),
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(vec![empty], "R", "", &[], false),
        message(end, "R", "", &[], false),
    ]
}

impl Host {
    /// Through the window's own event path, one message and then the turn.
    fn message(&mut self, events: Vec<Ime>) {
        for event in events {
            self.app
                .own_window_event(WindowEvent::Ime(event), &mut None);
        }
        self.app.flush_native_text_field_ime();
    }
}

#[test]
fn the_windows_sequences_write_and_report_each_commit_once() {
    assert_scripts(
        "windows",
        &[
            ("twice", twice),
            ("commit then next", commit_then_next),
            ("korean", korean),
            ("cancel", cancel),
        ],
    );
}

type Script = fn() -> Vec<Message>;

/// Run the scripts on a field and on a textarea that hold "R".
fn assert_scripts(system: &'static str, scripts: &[(&str, Script)]) {
    for (name, script) in scripts {
        for multiline in [false, true] {
            let mut app = if multiline { area_host("R") } else { host("R") };
            app.app.ime_platform = system;
            for (step, expected) in script().into_iter().enumerate() {
                let at = format!("{name}, multiline {multiline}, step {step}");
                app.message(expected.events);
                // A textarea holds its marked text in the tree.
                let marked = if multiline { expected.marked } else { "" };
                let value = format!("{}{marked}", expected.committed);
                assert_eq!(app.value(app.field), value, "{at}");
                assert_eq!(app.reports(), expected.reports, "{at}");
                assert_eq!(app.composing(), expected.composing, "{at}");
                let shown = app.app.preedit.as_ref().is_some_and(|p| p.visible);
                assert_eq!(shown, !expected.marked.is_empty(), "{at}");
            }
        }
    }
}

/// An empty preedit: the start and the end of an X11 composition, and what
/// Wayland clears with.
fn empty() -> Ime {
    Ime::Preedit(String::new(), None)
}

/// X11: one `Enabled` for the session. A commit comes from its key event, and
/// the end of the composition in that turn or a later one.
fn x11_twice() -> Vec<Message> {
    let mut with_end = result("ほ").to_vec();
    with_end.push(empty());
    vec![
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![empty()], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(result("に").to_vec(), "Rに", "", &["Rに"], false),
        message(vec![empty()], "Rに", "", &["Rに"], false),
        message(vec![empty()], "Rに", "", &["Rに"], false),
        message(vec![marked("ほ")], "Rに", "ほ", &["Rに"], true),
        message(with_end, "Rにほ", "", &["Rに", "Rにほ"], false),
    ]
}

/// X11, with the end before the commit's own turn. The turn between cancels,
/// and the commit writes once all the same.
fn x11_end_first() -> Vec<Message> {
    vec![
        message(vec![Ime::Enabled, empty()], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(vec![empty()], "R", "", &[], false),
        message(result("に").to_vec(), "Rに", "", &["Rに"], false),
    ]
}

/// An update to no marked text, as winit gives it on X11 and Wayland.
fn nothing() -> Ime {
    Ime::Preedit(String::new(), Some((0, 0)))
}

/// X11: all marked text is deleted and typed again, then given up.
fn x11_emptied() -> Vec<Message> {
    vec![
        message(vec![Ime::Enabled, empty()], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(vec![nothing()], "R", "", &[], true),
        message(vec![marked("ほ")], "R", "ほ", &[], true),
        message(vec![nothing()], "R", "", &[], true),
        message(vec![empty()], "R", "", &[], false),
    ]
}

#[test]
fn the_x11_sequences_write_and_report_each_commit_once() {
    assert_scripts(
        "x11",
        &[
            ("twice", x11_twice),
            ("end first", x11_end_first),
            ("emptied", x11_emptied),
        ],
    );
}

/// Wayland: `Enabled` on `Enter` and again when the window allows it. Each
/// `Done` gives the empty preedit, the commit and the next preedit, and only
/// the preedit when nothing else changes.
fn wayland_twice() -> Vec<Message> {
    let mut both = result("に").to_vec();
    both.push(marked("ほ"));
    vec![
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(vec![Ime::Enabled], "R", "に", &[], true),
        message(vec![Ime::Preedit("に".into(), None)], "R", "に", &[], true),
        message(both, "Rに", "ほ", &["Rに"], true),
        message(result("ほ").to_vec(), "Rにほ", "", &["Rに", "Rにほ"], false),
    ]
}

/// Wayland: a bare clear cancels, and `Leave` ends the session until the next
/// `Enter`.
fn wayland_cancel_and_leave() -> Vec<Message> {
    vec![
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(vec![empty()], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(vec![Ime::Disabled], "R", "", &[], false),
        message(result("に").to_vec(), "R", "", &[], false),
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![marked("ほ")], "R", "ほ", &[], true),
        message(result("ほ").to_vec(), "Rほ", "", &["Rほ"], false),
    ]
}

/// Wayland: a `Done` with an empty preedit and a cursor. An input method cancels
/// this way too, and nothing else says so.
fn wayland_cleared() -> Vec<Message> {
    vec![
        message(vec![Ime::Enabled], "R", "", &[], false),
        message(vec![marked("に")], "R", "に", &[], true),
        message(vec![nothing()], "R", "", &[], false),
        message(vec![marked("ほ")], "R", "ほ", &[], true),
        message(result("ほ").to_vec(), "Rほ", "", &["Rほ"], false),
    ]
}

#[test]
fn the_wayland_sequences_write_and_report_each_commit_once() {
    assert_scripts(
        "wayland",
        &[
            ("twice", wayland_twice),
            ("cancel and leave", wayland_cancel_and_leave),
            ("cleared", wayland_cleared),
        ],
    );
}

#[test]
fn a_commit_with_no_marked_text_writes_once() {
    // A dead key or Compose on X11, and an on-screen keyboard on Wayland.
    for mut app in [host("R"), area_host("R")] {
        app.message(vec![Ime::Enabled]);
        app.message(result("é").to_vec());
        assert_eq!(app.value(app.field), "Ré");
        assert_eq!(app.reports(), ["Ré"]);
        assert!(!app.composing());
    }
}

#[test]
fn a_commit_replaces_the_selection_after_the_composition_ended_first() {
    for mut app in [host("Rocket"), area_host("Rocket")] {
        if app.app.is_textarea(app.field) {
            app.tree(|tree| {
                mikui_core::components::textarea::edit(tree, app.field, |state| {
                    *state =
                        mikui_core::headless::TextareaEditState::from_parts("Rocket", 6, Some(0));
                });
            });
        } else {
            assert!(app.app.select_all_text_field());
        }
        app.message(vec![Ime::Enabled, empty()]);
        app.message(vec![marked("に")]);
        app.message(vec![empty()]);
        app.message(result("に").to_vec());
        assert_eq!(app.value(app.field), "に");
        assert_eq!(app.reports(), ["に"]);
    }
}

#[test]
fn a_control_character_from_a_key_is_not_committed() {
    // X11 commits what a key gives that reaches the program while composing.
    for key in ["\r", "\u{8}", "\u{1b}", "\u{7f}", "\t"] {
        for mut app in [host("R"), area_host("R")] {
            app.message(vec![Ime::Enabled, empty()]);
            app.message(vec![marked("に")]);
            app.message(result(key).to_vec());
            assert_eq!(app.value(app.field), "R", "{key:?}");
            assert!(app.reports().is_empty() && !app.composing(), "{key:?}");
        }
    }
    // A committed line break stays one.
    let mut app = area_host("R");
    app.message(vec![Ime::Enabled]);
    app.message(result("\n").to_vec());
    assert_eq!(app.value(app.field), "R\n");
}

#[test]
fn without_a_text_input_keys_still_write() {
    // Wayland with no text input, and X11 with no input method: no `Enabled`.
    for mut app in [host("R"), area_host("R")] {
        app.app.ime_session_active = false;
        let multiline = app.app.is_textarea(app.field);
        let typed = if multiline {
            app.app
                .apply_focused_textarea_key(PhysicalKey::Code(KeyCode::KeyA), Some("a"))
        } else {
            app.app
                .apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyA), Some("a"))
        };
        assert!(typed);
        assert_eq!(app.value(app.field), "Ra");
        assert!(!app.ime(Ime::Commit("b".into())));
        // A late one opens the session.
        app.message(vec![Ime::Enabled]);
        app.message(result("b").to_vec());
        assert_eq!(app.value(app.field), "Rab");
    }
}

#[test]
fn a_preedit_with_no_range_hides_the_caret_of_a_field() {
    let mut app = host("R");
    assert!(app.ime(Ime::Preedit("に".into(), None)));
    assert!(!app.app.preedit.as_ref().unwrap().show_caret);
    assert!(app.ime(Ime::Preedit("に".into(), Some((0, 0)))));
    assert!(app.app.preedit.as_ref().unwrap().show_caret);
}

/// The carets that the desktop walk painted: the thin upright quads.
fn carets(app: &WgpuApp) -> usize {
    use crate::types::Primitive;

    let color = app.theme.input(true).caret_color;
    app.scene()
        .primitives
        .iter()
        .filter(|primitive| {
            matches!(primitive, Primitive::Quad(q) if q.fill == color && q.rect.size.width == 1.5)
        })
        .count()
}

#[test]
fn a_preedit_with_no_range_hides_the_caret_of_a_textarea() {
    let mut app = area_host("R");
    app.app.rebuild_scene_from_tree();
    assert_eq!(carets(&app.app), 1);
    assert!(app.ime(Ime::Preedit("に".into(), None)));
    app.app.rebuild_scene_from_tree();
    assert_eq!(carets(&app.app), 0);
    // The candidate window still has a place to follow.
    assert!(app.app.caret_rect.is_some());
    assert!(app.ime(Ime::Preedit("に".into(), Some((3, 3)))));
    app.app.rebuild_scene_from_tree();
    assert_eq!(carets(&app.app), 1);
}

#[test]
fn a_reversed_preedit_range_commits_once() {
    for mut app in [host("R"), area_host("R")] {
        app.message(vec![Ime::Enabled]);
        app.message(vec![Ime::Preedit("にほ".into(), Some((6, 0)))]);
        app.app.rebuild_scene_from_tree();
        app.message(result("にほ").to_vec());
        assert_eq!(app.value(app.field), "Rにほ");
        assert_eq!(app.reports(), ["Rにほ"]);
    }
}

#[test]
fn the_window_losing_focus_on_linux_leaves_nothing_behind() {
    // Wayland's `Leave` can come before or after the window's own event.
    for leave_first in [true, false] {
        for mut app in [host("R"), area_host("R")] {
            app.message(vec![Ime::Enabled, marked("に")]);
            let blur = |app: &mut Host| {
                app.app
                    .own_window_event(WindowEvent::Focused(false), &mut None);
            };
            if leave_first {
                app.message(vec![Ime::Disabled]);
                blur(&mut app);
            } else {
                blur(&mut app);
                app.message(vec![Ime::Disabled]);
            }
            late(&mut app);
            assert_eq!(app.value(app.field), "R", "{leave_first}");
            assert!(app.reports().is_empty() && !app.composing());

            app.app.reset_native_text_field_ime(Some(app.field));
            app.app.flush_native_text_field_ime();
            // What X11 and Wayland send after off and on.
            app.message(vec![Ime::Disabled, Ime::Enabled]);
            app.message(vec![marked("ほ")]);
            app.message(result("ほ").to_vec());
            assert_eq!(app.value(app.field), "Rほ");
            assert_eq!(app.reports(), ["Rほ"]);
        }
    }
}

#[test]
fn a_key_right_after_the_marked_text_was_cleared_reaches_the_editor() {
    for mut app in [host("R"), area_host("R")] {
        app.message(vec![Ime::Enabled, marked("に")]);
        let multiline = app.app.is_textarea(app.field);
        // The same turn: nothing was flushed yet.
        assert!(app.ime(empty()));
        app.app.end_cleared_preedit("linux");
        assert!(app.app.preedit.is_none() && !app.composing(), "{multiline}");
        let key = PhysicalKey::Code(KeyCode::Backspace);
        assert!(if multiline {
            app.app.apply_focused_textarea_key(key, None)
        } else {
            app.app.apply_focused_text_field_key(key, None)
        });
        app.app.flush_native_text_field_ime();
        assert_eq!(app.value(app.field), "", "{multiline}");
        assert_eq!(app.reports(), [""], "{multiline}");
    }

    // macOS can forward the key that cleared the text: it stays held.
    let mut app = area_host("R");
    app.message(vec![Ime::Enabled, marked("に")]);
    assert!(app.ime(empty()));
    app.app.end_cleared_preedit("macos");
    assert!(app.app.preedit.is_some());
    // Marked text on screen is left to its input method.
    let mut app = host("R");
    app.message(vec![Ime::Enabled, marked("に")]);
    app.app.end_cleared_preedit("linux");
    assert!(app.app.preedit.is_some() && app.composing());
}

#[test]
fn a_key_that_arrives_while_composing() {
    // A textarea leaves it to the input method.
    let mut app = area_host("R");
    app.message(vec![Ime::Enabled, marked("に")]);
    assert!(app
        .app
        .apply_focused_textarea_key(PhysicalKey::Code(KeyCode::Backspace), None));
    assert_eq!(app.value(app.field), "Rに");
    assert!(app.composing());

    // In a field it is a user's edit, which drops the marked text.
    let mut app = host("Ra");
    app.message(vec![Ime::Enabled, marked("に")]);
    assert!(app
        .app
        .apply_focused_text_field_key(PhysicalKey::Code(KeyCode::Backspace), None));
    app.app.rebuild_scene_from_tree();
    assert!(app.app.preedit.is_none() && !app.composing());
    assert_eq!(app.value(app.field), "R");
    assert_eq!(app.reports(), ["R"]);
}

/// What the window was told of its input method, in order.
fn switches(app: &WgpuApp) -> Vec<bool> {
    let outbox = app.outbox.clone().expect("an outbox");
    std::iter::from_fn(|| outbox.pop())
        .filter_map(|effect| match effect {
            effects::Effect::Ime(on) => Some(on),
            _ => None,
        })
        .collect()
}

/// What an ended composition can still deliver.
fn late(app: &mut Host) {
    let mut events = result("に").to_vec();
    events.push(Ime::Disabled);
    app.message(events);
}

#[test]
fn a_move_of_focus_ends_the_session_and_nothing_of_it_reaches_the_next_field() {
    for mut app in [host("R"), area_host("R")] {
        app.app.outbox = Some(Default::default());
        app.message(vec![Ime::Enabled, marked("に")]);
        app.app.handle_text_field_focus_click(Some(app.other));
        // A live window hands the input method over to the new field here.
        app.app.reset_native_text_field_ime(Some(app.other));
        assert!(app.app.preedit.is_none() && !app.composing());
        // Before the turn, and after it.
        app.app
            .own_window_event(WindowEvent::Ime(marked("に")), &mut None);
        app.app.flush_native_text_field_ime();
        assert_eq!(switches(&app.app), [false, true]);
        late(&mut app);
        assert_eq!(app.value(app.field), "R");
        assert_eq!(app.value(app.other), "other");
        assert!(app.reports().is_empty());

        app.message(vec![Ime::Enabled]);
        app.message(vec![marked("ほ")]);
        app.message(result("ほ").to_vec());
        assert_eq!(app.value(app.other), "otherほ");
        assert_eq!(app.value(app.field), "R");

        // X11 and Wayland send both after off and on.
        app.app.reset_native_text_field_ime(Some(app.other));
        app.app.flush_native_text_field_ime();
        app.message(vec![Ime::Disabled, Ime::Enabled]);
        app.message(vec![marked("に")]);
        app.message(result("に").to_vec());
        assert_eq!(app.value(app.other), "otherほに");
    }
}

/// One turn of winit's loop on Wayland: first what the window itself says of
/// the switches made in the turn before, then what the compositor sent. Gives
/// the switches of this turn.
fn wayland_turn(app: &mut Host, before: &[bool], compositor: Vec<Ime>) -> Vec<bool> {
    let own = |&on: &bool| if on { Ime::Enabled } else { Ime::Disabled };
    app.message(before.iter().map(own).chain(compositor).collect());
    switches(&app.app)
}

#[test]
fn a_late_commit_on_wayland_never_reaches_the_next_field() {
    for mut app in [host("R"), area_host("R")] {
        app.app.outbox = Some(Default::default());
        app.app.ime_events_trail = true;
        app.message(vec![Ime::Enabled, marked("に")]);
        app.app.handle_text_field_focus_click(Some(app.other));
        app.app.reset_native_text_field_ime(Some(app.other));
        app.app.redraw_requested = false;

        let off = wayland_turn(&mut app, &[], vec![]);
        // The old editor's commit comes after the window's own events.
        let on = wayland_turn(&mut app, &off, result("に").to_vec());
        assert_eq!(app.value(app.other), "other");
        assert_eq!(app.value(app.field), "R");
        assert!(app.reports().is_empty() && !app.composing());
        // Off alone first, and a turn was asked for to go on again.
        assert_eq!((off, on.clone()), (vec![false], vec![true]));
        assert!(app.app.redraw_requested);

        // The new session starts with its `Enabled`, and a commit that nothing
        // was marked for is its own.
        let none = wayland_turn(&mut app, &on, result("ほ").to_vec());
        assert!(none.is_empty());
        assert_eq!(app.value(app.other), "otherほ");
        assert_eq!(app.value(app.field), "R");

        // The focus moves on while the window waits: only the last one counts.
        app.app.reset_native_text_field_ime(Some(app.field));
        let off = wayland_turn(&mut app, &[], vec![]);
        assert_eq!(off, [false]);
        app.app.reset_native_text_field_ime(None);
        let none = wayland_turn(&mut app, &off, result("に").to_vec());
        assert!(none.is_empty() && app.app.ime_target.is_none());
        assert_eq!(app.value(app.other), "otherほ");
    }
}

#[test]
fn a_window_that_loses_focus_turns_the_input_method_off_and_on_again() {
    for mut app in [host("R"), area_host("R")] {
        app.app.outbox = Some(Default::default());
        app.message(vec![Ime::Enabled, marked("に")]);
        app.app
            .own_window_event(WindowEvent::Focused(false), &mut None);
        assert!(app.app.preedit.is_none() && !app.composing());
        app.app.flush_native_text_field_ime();
        assert_eq!(switches(&app.app), [false]);
        late(&mut app);
        assert_eq!(app.value(app.field), "R");
        assert!(app.reports().is_empty());

        // A live window asks for the field again when it has focus.
        app.app.reset_native_text_field_ime(Some(app.field));
        app.app.flush_native_text_field_ime();
        assert_eq!(switches(&app.app), [true]);
        app.message(vec![Ime::Enabled]);
        app.message(vec![marked("ほ")]);
        app.message(result("ほ").to_vec());
        assert_eq!(app.value(app.field), "Rほ");
        assert_eq!(app.reports(), ["Rほ"]);
    }
}

#[test]
fn the_first_enabled_counts_only_after_the_turn_that_turned_the_input_method_on() {
    for before in [true, false] {
        for mut app in [host("R"), area_host("R")] {
            app.app.ime_target = None;
            app.app.ime_session_active = false;
            app.app.reset_native_text_field_ime(Some(app.field));
            if before {
                app.app
                    .own_window_event(WindowEvent::Ime(Ime::Enabled), &mut None);
            }
            app.app.flush_native_text_field_ime();
            if !before {
                app.message(vec![Ime::Enabled]);
            }
            app.message(vec![marked("に")]);
            app.message(result("に").to_vec());
            app.message(vec![Ime::Disabled]);
            // One that came too early leaves its composition out, whole.
            let value = if before { "R" } else { "Rに" };
            assert_eq!(app.value(app.field), value);
            assert_eq!(app.reports().len(), usize::from(!before));
            assert!(!app.composing());

            app.message(vec![Ime::Enabled]);
            app.message(vec![marked("ほ")]);
            app.message(result("ほ").to_vec());
            assert_eq!(app.value(app.field), format!("{value}ほ"));
        }
    }
}

/// As [`host`], with the editor of a `Combobox` first.
fn combo_host() -> Host {
    let core = Mikui::new()
        .child(Combobox::new("Fruit").item("Apple"))
        .child(TextField::new("other"));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(480, 320, 1.);
    app.rebuild_scene_from_tree();
    let order = app.focus_order();
    let mut host = Host {
        app,
        field: order[0],
        other: order[1],
        seen: Seen::default(),
    };
    host.focus(host.field);
    host
}

impl Host {
    /// A program's write of the first editor, a field or a textarea.
    fn write(&self, text: &str) {
        if !self.app.is_textarea(self.field) {
            return self.program(text);
        }
        self.tree(|tree| {
            let NodeKind::Custom { props, .. } = &tree.get(self.field).unwrap().kind else {
                panic!("a textarea")
            };
            let mut props = props.clone();
            props["value"] = text.into();
            tree.set_custom_props(self.field, &props);
        });
    }
}

/// Each kind of editor with the text it starts with.
type Editors = [(fn() -> Host, &'static str); 3];

fn editors() -> Editors {
    [
        (|| host("R"), "R"),
        (|| area_host("R"), "R"),
        (combo_host, ""),
    ]
}

#[test]
fn an_emptied_composition_on_x11_holds_a_write_until_its_end() {
    for (editor, start) in editors() {
        for commits in [true, false] {
            let mut app = editor();
            app.app.ime_platform = "x11";
            app.message(vec![Ime::Enabled, marked("に")]);
            app.message(vec![nothing()]);
            app.write("Tokyo");
            app.message(Vec::new());
            assert!(app.composing(), "{start:?} {commits}");
            assert_eq!(app.value(app.field), start, "held");
            assert!(!app.app.preedit.as_ref().unwrap().visible);

            // A commit wins over the held write; the real end lets it show.
            app.message(if commits {
                result("に").to_vec()
            } else {
                vec![empty()]
            });
            let expected = if commits {
                format!("{start}に")
            } else {
                "Tokyo".to_owned()
            };
            assert_eq!(app.value(app.field), expected);
            assert!(app.app.preedit.is_none() && !app.composing());
        }
    }
}

#[test]
fn what_else_ends_an_emptied_composition() {
    for (editor, start) in editors() {
        // The session ends, or the focus moves.
        for moves in [false, true] {
            let mut app = editor();
            app.app.ime_platform = "x11";
            app.message(vec![Ime::Enabled, marked("に"), nothing()]);
            assert!(app.composing());
            if moves {
                app.app.reset_native_text_field_ime(Some(app.other));
                app.message(Vec::new());
            } else {
                app.message(vec![Ime::Disabled]);
            }
            assert!(app.app.preedit.is_none() && !app.composing());
            assert_eq!(app.value(app.field), start);
        }
        // A key that reaches the editor, in a later turn.
        let mut app = editor();
        app.app.ime_platform = "x11";
        app.message(vec![Ime::Enabled, marked("に"), nothing()]);
        assert!(app.composing());
        app.app.end_cleared_preedit("linux");
        assert!(app.app.preedit.is_none() && !app.composing());
    }
}

#[test]
fn an_emptied_composition_ends_with_the_turn_outside_x11() {
    for system in ["macos", "windows", "wayland"] {
        for (editor, start) in editors() {
            let mut app = editor();
            app.app.ime_platform = system;
            app.message(vec![Ime::Enabled, marked("に")]);
            app.message(vec![nothing()]);
            assert!(app.app.preedit.is_none() && !app.composing(), "{system}");
            assert_eq!(app.value(app.field), start);
        }
    }
}
