//! #1206: select-all is the logical key `a` with the host's chord — Command
//! on macOS, Control elsewhere — in the text field, textarea and command
//! query alike, whatever physical key carries the letter.

use super::*;
use crate::platform::KeyCode;
use crate::WgpuRendererRegistry;
use mikui_core::components::{Command, Mikui, TextField, Textarea};

#[derive(Clone, Copy, Debug)]
enum Editor {
    Field,
    Area,
    Query,
}

const EDITORS: [Editor; 3] = [Editor::Field, Editor::Area, Editor::Query];

/// An editor holding "hello", focused, caret at the end, nothing selected.
fn fixture(editor: Editor) -> WgpuApp {
    match editor {
        Editor::Field => {
            let core = Mikui::new().child(TextField::new("hello"));
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            let id = first_child(&app);
            app.handle_text_field_focus_click(Some(id));
            app
        }
        Editor::Area => {
            let core = Mikui::new().child(Textarea::new("hello"));
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            app.rebuild_scene_from_tree();
            let id = first_child(&app);
            app.core
                .as_ref()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .focus_text_field(id);
            app
        }
        Editor::Query => {
            let core = Mikui::new().child(Command::new().item("Apple").item("Banana"));
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            let id = {
                let core_ref = app.core.as_ref().unwrap().borrow();
                let id = core_ref
                    .tree()
                    .nodes()
                    .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "command_query"))
                    .expect("command_query node")
                    .id;
                id
            };
            app.focused_node = Some(id);
            for ch in ["h", "e", "l", "l", "o"] {
                assert!(app.apply_focused_command_key(
                    PhysicalKey::Code(KeyCode::KeyH),
                    Some(ch),
                    false
                ));
            }
            app
        }
    }
}

fn first_child(app: &WgpuApp) -> NodeId {
    let core = app.core.as_ref().unwrap().borrow();
    core.tree().get(core.tree().root()).unwrap().children[0]
}

/// The editor's `(value, caret, anchor)`.
fn state(app: &WgpuApp, editor: Editor) -> (String, usize, Option<usize>) {
    let core = app.core.as_ref().unwrap().borrow();
    let id = match editor {
        Editor::Query => app.focused_node.unwrap(),
        _ => first_child(app),
    };
    match &core.tree().get(id).unwrap().kind {
        NodeKind::TextField(f) => (f.value.clone(), f.caret, f.anchor),
        NodeKind::Custom { props, .. } => {
            let key = if matches!(editor, Editor::Query) {
                "query"
            } else {
                "value"
            };
            (
                props[key].as_str().unwrap().to_string(),
                props["caret"].as_u64().unwrap() as usize,
                props["anchor"].as_u64().map(|a| a as usize),
            )
        }
        _ => panic!("unexpected node kind"),
    }
}

fn assert_all_selected(app: &WgpuApp, editor: Editor, context: &str) {
    let (value, caret, anchor) = state(app, editor);
    assert_eq!(value, "hello", "{editor:?}: {context}: value edited");
    assert_eq!(
        (anchor, caret),
        (Some(0), value.len()),
        "{editor:?}: {context}: whole value must be selected"
    );
}

fn assert_untouched(app: &WgpuApp, editor: Editor, context: &str) {
    assert_eq!(
        state(app, editor),
        ("hello".to_string(), 5, None),
        "{editor:?}: {context}: nothing may be selected or inserted"
    );
}

fn press(app: &mut WgpuApp, editor: Editor, physical: KeyCode, logical: &str, text: &str) -> bool {
    let physical = PhysicalKey::Code(physical);
    let logical = Key::Character(logical.into());
    match editor {
        Editor::Field => {
            app.apply_focused_text_field_logical_key(physical, Some(&logical), Some(text))
        }
        Editor::Area => {
            app.apply_focused_textarea_logical_key(physical, Some(&logical), Some(text))
        }
        Editor::Query => {
            app.apply_focused_command_logical_key(physical, Some(&logical), Some(text), false)
        }
    }
}

fn hold_host_modifier(app: &mut WgpuApp) {
    #[cfg(target_os = "macos")]
    {
        app.cmd_held = true;
    }
    #[cfg(not(target_os = "macos"))]
    {
        app.ctrl_held = true;
    }
}

/// Ctrl on macOS, Super elsewhere: the modifier that is not the host's.
fn hold_other_modifier(app: &mut WgpuApp) {
    #[cfg(target_os = "macos")]
    {
        app.ctrl_held = true;
    }
    #[cfg(not(target_os = "macos"))]
    {
        app.cmd_held = true;
    }
}

#[test]
fn the_host_chord_with_logical_a_selects_the_whole_value() {
    for editor in EDITORS {
        let mut app = fixture(editor);
        assert_untouched(&app, editor, "fixture");
        hold_host_modifier(&mut app);
        assert!(
            press(&mut app, editor, KeyCode::KeyA, "a", "a"),
            "{editor:?}"
        );
        assert_all_selected(&app, editor, "host chord");
    }
}

#[test]
fn the_other_modifier_with_logical_a_neither_selects_nor_inserts() {
    for editor in EDITORS {
        let mut app = fixture(editor);
        hold_other_modifier(&mut app);
        assert!(
            !press(&mut app, editor, KeyCode::KeyA, "a", "a"),
            "{editor:?}: the unassigned chord must stay a no-op"
        );
        assert_untouched(&app, editor, "other modifier");
    }
}

#[test]
fn logical_a_on_an_azerty_q_key_with_the_host_chord_selects_the_whole_value() {
    for editor in EDITORS {
        let mut app = fixture(editor);
        hold_host_modifier(&mut app);
        assert!(
            press(&mut app, editor, KeyCode::KeyQ, "a", "a"),
            "{editor:?}"
        );
        assert_all_selected(&app, editor, "AZERTY labelled A");
    }
}

#[test]
fn the_physical_a_key_typing_q_on_azerty_with_the_host_chord_does_not_select() {
    for editor in EDITORS {
        let mut app = fixture(editor);
        hold_host_modifier(&mut app);
        let _ = press(&mut app, editor, KeyCode::KeyA, "q", "q");
        assert_untouched(&app, editor, "AZERTY physical KeyA");
    }
}

#[test]
fn shift_with_the_host_chord_and_logical_capital_a_selects_the_whole_value() {
    for editor in EDITORS {
        let mut app = fixture(editor);
        hold_host_modifier(&mut app);
        app.shift_held = true;
        assert!(
            press(&mut app, editor, KeyCode::KeyA, "A", "A"),
            "{editor:?}"
        );
        assert_all_selected(&app, editor, "shift chord");
    }
}

#[test]
fn logical_a_without_a_chord_types_the_letter() {
    for editor in EDITORS {
        let mut app = fixture(editor);
        assert!(
            press(&mut app, editor, KeyCode::KeyA, "a", "a"),
            "{editor:?}"
        );
        assert_eq!(state(&app, editor).0, "helloa", "{editor:?}");
    }
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
mod appkit {
    use super::*;

    /// Mac virtual key codes of the physical A and Q keys.
    const MAC_A: u16 = 0;
    const MAC_Q: u16 = 12;

    const COMMAND: AppKitChord = AppKitChord {
        command: true,
        control: false,
        shift: false,
        option: false,
    };

    // A snapshot cannot be built from a real NSEvent in a unit test, so these
    // drive `appkit_shortcut_key` with the code, chord and
    // `AppKitInputSnapshot::shortcut_text` that `apply_appkit_input` passes it.

    #[test]
    fn appkit_command_a_selects_the_whole_value_in_every_editor() {
        for editor in EDITORS {
            let mut app = fixture(editor);
            app.appkit_command_key(MAC_A);
            assert_all_selected(&app, editor, "AppKit Command+A, no layout character");
            let mut app = fixture(editor);
            app.appkit_shortcut_key(MAC_A, COMMAND, Some("a"));
            assert_all_selected(&app, editor, "AppKit Command+A, QWERTY");
        }
    }

    #[test]
    fn appkit_command_on_the_azerty_labelled_a_selects_the_whole_value() {
        for editor in EDITORS {
            let mut app = fixture(editor);
            app.appkit_shortcut_key(MAC_Q, COMMAND, Some("a"));
            assert_all_selected(&app, editor, "AppKit AZERTY labelled A (physical Q)");
        }
    }

    #[test]
    fn appkit_command_on_the_azerty_physical_a_key_neither_selects_nor_inserts() {
        for editor in EDITORS {
            let mut app = fixture(editor);
            app.appkit_shortcut_key(MAC_A, COMMAND, Some("q"));
            assert_untouched(&app, editor, "AppKit AZERTY physical A (types q)");
        }
    }

    #[test]
    fn appkit_command_a_on_a_non_latin_layout_falls_back_to_the_physical_key() {
        for editor in EDITORS {
            let mut app = fixture(editor);
            app.appkit_shortcut_key(MAC_A, COMMAND, Some("ф"));
            assert_all_selected(&app, editor, "AppKit Russian layout physical A");
        }
    }

    #[test]
    fn appkit_control_a_does_not_select_in_any_editor() {
        for editor in EDITORS {
            let mut app = fixture(editor);
            app.appkit_shortcut_key(
                MAC_A,
                AppKitChord {
                    control: true,
                    ..Default::default()
                },
                Some("a"),
            );
            assert_untouched(&app, editor, "AppKit Control+A");
        }
    }
}
