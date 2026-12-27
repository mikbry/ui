//! What the shared owner publishes of text editors, and what a write into one
//! does, on every platform.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_a11y::native::{NativeAction, NativeSnapshot};
use mikui_core::components::input_otp::InputOtp;
use mikui_core::components::view_input::EditorProjection;
use mikui_core::components::{
    alert_dialog, AlertDialog, Button, Combobox, Component, Dialog, Mikui, TextField,
    TextFieldKind, Textarea, View,
};
use mikui_core::text_access::TextUnit;
use mikui_runtime::reconcile::reconcile;
use mikui_runtime::tree::Retired;
use mikui_runtime::{AccessRole, NodeId, NodeKind};

use super::elements::{element, Control, EditorText, Element};
use super::writes::{Write, WriteRefusal, MAX_TEXT, MAX_WRITES};
use super::*;
use crate::platform::{Ime, KeyCode, PhysicalKey};
use crate::WgpuRendererRegistry;

const SIZE: Surface = Surface {
    width: 480,
    height: 1200,
    dpi_scale: 1.0,
};

type Seen = Rc<RefCell<Vec<String>>>;

fn log(seen: &Seen) -> impl Fn(String) + 'static {
    let seen = seen.clone();
    move |text| seen.borrow_mut().push(text)
}

fn owner(core: Mikui) -> Owner {
    let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let mut owner = Owner::new(app).expect("an owner");
    frame(&mut owner);
    owner
}

/// One presented frame, admitted to the providers.
fn frame(owner: &mut Owner) -> NativeSnapshot {
    let snapshot = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, _, _, _| snapshot.clone(),
        )
        .expect("the frame is published");
    let providers = &owner.published.as_ref().unwrap().providers;
    owner.inbox.lock().unwrap().publish(providers);
    snapshot
}

/// The provider ID and the element of the one editor called `name`, as the
/// last frame published it.
fn published(owner: &mut Owner, name: &str) -> (u64, Element) {
    let snapshot = frame(owner);
    let providers = &owner.published.as_ref().unwrap().providers;
    let found: Vec<_> = snapshot
        .iter()
        .filter(|node| node.name.as_deref() == Some(name))
        .filter(|node| providers.details.editors.contains_key(&node.id))
        .collect();
    assert_eq!(found.len(), 1, "one editor called {name}");
    (
        providers.ids[&found[0].id],
        element(&snapshot, &providers.details, found[0]),
    )
}

fn shown(owner: &mut Owner, name: &str) -> EditorText {
    published(owner, name).1.editor.expect("an editor")
}

fn generation(owner: &Owner) -> Arc<Admissions> {
    let published = owner.published.as_ref().unwrap();
    published.providers.admissions.clone()
}

/// Admit a write against the last frame, without a turn.
fn admit(owner: &Owner, id: u64, write: Write) -> Result<(), WriteRefusal> {
    let generation = generation(owner);
    let mut inbox = owner.inbox.lock().unwrap();
    inbox.write(&generation, id, write, || true)
}

fn write(owner: &mut Owner, name: &str, write: Write) -> Result<(), WriteRefusal> {
    let id = published(owner, name).0;
    let admitted = admit(owner, id, write);
    frame(owner);
    admitted
}

fn set(text: &str) -> Write {
    Write::SetValue(text.into())
}

fn select(location: usize, length: usize) -> Write {
    Write::Select {
        location,
        length,
        unit: TextUnit::Utf16,
    }
}

/// Counted in chars, as AT-SPI does.
fn replace(start: usize, end: usize, text: &str) -> Write {
    Write::ReplaceRange {
        start,
        end,
        text: text.into(),
        unit: TextUnit::Chars,
    }
}

fn waiting(owner: &Owner) -> usize {
    owner.inbox.lock().unwrap().writes.len()
}

fn core(owner: &Owner) -> Rc<RefCell<Mikui>> {
    owner.app.borrow().core().unwrap().clone()
}

/// The text of the first editor of the kind that `name` is.
fn held(owner: &mut Owner, name: &str) -> String {
    shown(owner, name).text
}

fn find(owner: &Owner, wanted: impl Fn(&NodeKind) -> bool) -> NodeId {
    let core = core(owner);
    let core = core.borrow();
    let mut nodes = core.tree().nodes();
    nodes.find(|node| wanted(&node.kind)).expect("a node").id
}

/// The value of the field whose id is `html`, straight from the tree.
fn field_value(owner: &Owner, html: &str) -> String {
    let core = core(owner);
    let core = core.borrow();
    let mut nodes = core.tree().nodes();
    let value = nodes.find_map(|node| match &node.kind {
        NodeKind::TextField(field) if field.id.as_deref() == Some(html) => {
            Some(field.value.clone())
        }
        _ => None,
    });
    value.expect("a field")
}

struct Editors {
    owner: Owner,
    seen: Seen,
}

fn every_editor() -> Editors {
    let seen = Seen::default();
    let code = log(&seen);
    let owner = owner(
        Mikui::new()
            .child(
                TextField::new("one")
                    .accessible_name("Field")
                    .on_change(log(&seen)),
            )
            .child(
                Textarea::new("two\nlines")
                    .accessible_name("Area")
                    .on_change(log(&seen)),
            )
            .child(Combobox::new("Fruit").item("Apple").item("Banana"))
            .child(
                InputOtp::new(4)
                    .display_slots()
                    .accessible_name("Code")
                    .on_change(move |text| code(text.to_owned())),
            )
            .child(
                TextField::new("hush")
                    .kind(TextFieldKind::Password)
                    .accessible_name("Secret")
                    .on_change(log(&seen)),
            )
            .child(
                TextField::new("kept")
                    .read_only(true)
                    .accessible_name("Kept")
                    .on_change(log(&seen)),
            )
            .child(
                Textarea::new("kept\ntoo")
                    .class("readonly")
                    .accessible_name("Kept area")
                    .on_change(log(&seen)),
            )
            .child(
                TextField::new("off")
                    .disabled(true)
                    .accessible_name("Off")
                    .on_change(log(&seen)),
            )
            .child(
                Textarea::new("off")
                    .disabled(true)
                    .accessible_name("Off area")
                    .on_change(log(&seen)),
            )
            .child(
                TextField::new("hid")
                    .kind(TextFieldKind::Password)
                    .read_only(true)
                    .accessible_name("Kept secret")
                    .on_change(log(&seen)),
            )
            .child(
                TextField::new("hid")
                    .kind(TextFieldKind::Password)
                    .disabled(true)
                    .accessible_name("Off secret")
                    .on_change(log(&seen)),
            )
            .child(Combobox::new("Off fruit").item("Apple").disabled(true))
            .child(
                InputOtp::new(4)
                    .display_slots()
                    .value("12")
                    .disabled(true)
                    .accessible_name("Off code"),
            )
            .child(
                TextField::new("")
                    .kind(TextFieldKind::File)
                    .accessible_name("File"),
            ),
    );
    Editors { owner, seen }
}

#[test]
fn every_text_editor_is_published_with_what_it_holds() {
    let Editors { mut owner, .. } = every_editor();
    let snapshot = frame(&mut owner);
    for (name, control, multiline, writable, text, disabled) in [
        ("Field", Control::Edit, false, true, "one", false),
        ("Area", Control::Edit, true, true, "two\nlines", false),
        ("Fruit", Control::ComboBox, false, true, "", false),
        ("Code", Control::Edit, false, true, "", false),
        ("Secret", Control::Edit, false, true, "••••", false),
        ("Kept", Control::Edit, false, false, "kept", false),
        ("Kept area", Control::Edit, true, false, "kept\ntoo", false),
        ("Off", Control::Edit, false, false, "off", true),
        ("Off area", Control::Edit, true, false, "off", true),
        ("Kept secret", Control::Edit, false, false, "•••", false),
        ("Off secret", Control::Edit, false, false, "•••", true),
        ("Off fruit", Control::ComboBox, false, false, "", true),
        ("Off code", Control::Edit, false, false, "12", true),
    ] {
        let said = published(&mut owner, name).1;
        assert_eq!(said.control, control, "{name}");
        let editor = said.editor.expect("an editor");
        assert_eq!(
            (editor.multiline, editor.writable, editor.text.as_str()),
            (multiline, writable, text),
            "{name}"
        );
        assert_eq!(editor.password, name.ends_with("ecret"), "{name}");
        // Only a Combobox says its value as a combo box does.
        assert_eq!(
            said.value.as_deref(),
            (control == Control::ComboBox).then_some(text),
            "{name}"
        );
        let node = snapshot
            .iter()
            .find(|node| {
                node.name.as_deref() == Some(name)
                    && matches!(
                        node.role,
                        AccessRole::TextField | AccessRole::Textarea | AccessRole::ComboBox
                    )
            })
            .expect("a node");
        assert_eq!(node.disabled, disabled, "{name}");
        let actions: &[NativeAction] = if disabled {
            &[]
        } else {
            &[NativeAction::Focus]
        };
        assert_eq!(node.actions, actions, "{name}");
    }
    let name = |name| snapshot.iter().any(|n| n.name.as_deref() == Some(name));
    assert!(!name("File"), "a picker owns a file input");
    // The code is one field, painted where its slots are.
    let code = snapshot
        .iter()
        .find(|node| node.name.as_deref() == Some("Code"))
        .unwrap();
    let bounds = code.bounds.expect("painted");
    assert!(bounds.size.width > 100. && bounds.size.height > 10.);
}

#[test]
fn a_value_and_a_selection_are_written_to_each() {
    let Editors { mut owner, seen } = every_editor();
    for (name, text, reports) in [
        ("Field", "a😀b", 1),
        ("Area", "a\n😀b", 1),
        // A Combobox editor has no report of its text.
        ("Fruit", "an", 0),
        ("Code", "1234", 1),
        ("Secret", "newpass", 1),
    ] {
        seen.borrow_mut().clear();
        assert_eq!(write(&mut owner, name, set(text)), Ok(()));
        assert_eq!(write(&mut owner, name, set(text)), Ok(()), "equal");
        assert_eq!(write(&mut owner, name, select(0, 1)), Ok(()));
        let editor = shown(&mut owner, name);
        let secret = editor.password;
        let expected = if secret {
            "•••••••"
        } else {
            text
        };
        assert_eq!(editor.text, expected, "{name}");
        let first = editor.text.chars().next().unwrap().len_utf8();
        assert_eq!(editor.selection, 0..first, "{name}");
        assert_eq!(seen.borrow().len(), reports, "{name}: {:?}", seen.borrow());
        if reports == 1 {
            assert_eq!(seen.borrow()[0], text, "{name}");
        }
    }
    assert_eq!(
        published(&mut owner, "Fruit").1.value.as_deref(),
        Some("an")
    );
    assert_eq!(published(&mut owner, "Fruit").1.expanded, Some(true));
    seen.borrow_mut().clear();
    for (name, text) in [
        ("Kept", "kept"),
        ("Kept area", "kept\ntoo"),
        ("Kept secret", "•••"),
    ] {
        assert_eq!(
            write(&mut owner, name, set("new")),
            Err(WriteRefusal::ReadOnly)
        );
        assert_eq!(
            write(&mut owner, name, Write::ReplaceSelection("new".into())),
            Err(WriteRefusal::ReadOnly)
        );
        assert_eq!(write(&mut owner, name, select(0, 2)), Ok(()));
        let editor = shown(&mut owner, name);
        let end = if editor.password { 2 * "•".len() } else { 2 };
        assert_eq!((editor.text.as_str(), editor.selection), (text, 0..end));
    }
    for (name, text) in [
        ("Off", "off"),
        ("Off area", "off"),
        ("Off secret", "•••"),
        ("Off fruit", ""),
        ("Off code", "12"),
    ] {
        for refused in [set("new"), select(0, 1)] {
            assert_eq!(
                write(&mut owner, name, refused),
                Err(WriteRefusal::Disabled)
            );
        }
        assert_eq!(held(&mut owner, name), text);
    }
    assert!(seen.borrow().is_empty());
}

#[test]
fn line_breaks_and_ranges_follow_the_shared_rule() {
    let Editors { mut owner, seen } = every_editor();
    // A textarea keeps what it is given; a field takes no line break.
    assert_eq!(write(&mut owner, "Area", set("a\r\nb")), Ok(()));
    assert_eq!(held(&mut owner, "Area"), "a\r\nb");
    assert_eq!(write(&mut owner, "Field", set("a\r\nb")), Ok(()));
    assert_eq!(held(&mut owner, "Field"), "ab");
    assert_eq!(*seen.borrow(), ["a\r\nb", "ab"]);
    assert_eq!(write(&mut owner, "Field", set("a😀b")), Ok(()));
    assert_eq!(write(&mut owner, "Field", select(1, 2)), Ok(()));
    assert_eq!(shown(&mut owner, "Field").selection, 1..5);
    assert_eq!(shown(&mut owner, "Field").caret, 5);
    // Inside a surrogate pair, and one past the end: nothing moves.
    for (location, length) in [(2, 0), (1, 1), (4, 1), (5, 0)] {
        assert_eq!(write(&mut owner, "Field", select(location, length)), Ok(()));
        assert_eq!(shown(&mut owner, "Field").selection, 1..5);
    }
    assert_eq!(seen.borrow().len(), 3);
}

#[test]
fn a_code_keeps_its_filter_and_length() {
    let Editors { mut owner, seen } = every_editor();
    // Cut to the length, and a text with anything but digits is not taken.
    assert_eq!(write(&mut owner, "Code", set("123456")), Ok(()));
    assert_eq!(held(&mut owner, "Code"), "1234");
    for filtered in ["ab", "5 6"] {
        assert_eq!(write(&mut owner, "Code", set(filtered)), Ok(()));
        assert_eq!(held(&mut owner, "Code"), "1234", "{filtered}");
    }
    assert_eq!(*seen.borrow(), ["1234"]);
}

#[test]
fn a_password_stays_where_it_is() {
    let Editors { mut owner, .. } = every_editor();
    assert_eq!(write(&mut owner, "Secret", set("q😀é1")), Ok(()));
    let before = published(&mut owner, "Secret").1;
    assert_eq!(before.editor.as_ref().unwrap().text, "••••");
    // A client of UTF-16 counts bullets, not the units of the secret.
    assert_eq!(write(&mut owner, "Secret", select(2, 1)), Ok(()));
    assert_eq!(shown(&mut owner, "Secret").selection, 6..9);
    assert_eq!(write(&mut owner, "Secret", set("w😀é2")), Ok(()));
    let after = published(&mut owner, "Secret").1;
    let text = |element: &Element| element.editor.as_ref().unwrap().text.clone();
    assert_eq!(text(&before), text(&after));
    assert_ne!(before, after, "a new password of equal length is seen");
    let snapshot = frame(&mut owner);
    let providers = &owner.published.as_ref().unwrap().providers;
    let said = format!(
        "{:?}{:?}{:?}{:?}",
        providers.details.editors,
        snapshot.iter().collect::<Vec<_>>(),
        snapshot
            .iter()
            .map(|node| element(&snapshot, &providers.details, node))
            .collect::<Vec<_>>(),
        snapshot
            .iter()
            .map(|n| snapshot.value(n.id))
            .collect::<Vec<_>>(),
    );
    for secret in ["w😀é2", "q😀é1", "hush", "😀"] {
        assert!(!said.contains(secret), "{secret}");
    }
}

#[test]
fn linux_gets_the_roles_of_the_editors_and_no_value() {
    use crate::app::atspi_mapping::{nodes, Role};
    let Editors { mut owner, .. } = every_editor();
    let found = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| {
                nodes(snapshot, walk, providers, SIZE, "Title", true, None)
                    .into_iter()
                    .filter(|node| !node.name.is_empty())
                    .map(|node| (node.name, node.role, node.value))
                    .collect::<Vec<_>>()
            },
        )
        .unwrap();
    for (name, role) in [
        ("Field", Role::Entry),
        ("Area", Role::Entry),
        ("Code", Role::Entry),
        ("Secret", Role::PasswordText),
        ("Fruit", Role::ComboBox),
    ] {
        let value = (name == "Fruit").then(String::new);
        assert!(
            found.contains(&(name.to_owned(), role, value)),
            "{name}: {found:?}"
        );
    }
}

#[test]
fn a_value_and_a_range_of_it_can_be_queued_together() {
    let Editors { mut owner, seen } = every_editor();
    for (name, text) in [
        ("Field", "abcdefghij"),
        ("Area", "abcdefghij"),
        ("Secret", "abcdefghij"),
        ("Fruit", "abcdefghij"),
        ("Code", "1234"),
    ] {
        let id = published(&mut owner, name).0;
        let end = text.len();
        assert_eq!(admit(&owner, id, set(text)), Ok(()));
        assert_eq!(admit(&owner, id, select(end - 3, 2)), Ok(()));
        frame(&mut owner);
        let editor = shown(&mut owner, name);
        let unit = if editor.password { "•".len() } else { 1 };
        let expected = (end - 3) * unit..(end - 1) * unit;
        assert_eq!(editor.selection, expected, "{name}");
    }
    // A Combobox editor reports no text.
    assert_eq!(seen.borrow().len(), 4);
}

/// Each range is of the text that the write finds, which an earlier one in
/// the queue may have made.
#[test]
fn a_range_is_resolved_when_its_write_runs() {
    let Editors { mut owner, seen } = every_editor();
    for name in ["Field", "Area", "Secret"] {
        seen.borrow_mut().clear();
        let id = published(&mut owner, name).0;
        for queued in [
            set(""),
            // Both find the end of what is there.
            replace(usize::MAX, usize::MAX, "e\u{301}"),
            replace(2, 2, "مرحبا"),
            replace(7, 7, "!"),
        ] {
            assert_eq!(admit(&owner, id, queued), Ok(()), "{name}");
        }
        frame(&mut owner);
        assert_eq!(seen.borrow().last().unwrap(), "e\u{301}مرحبا!", "{name}");
        assert_eq!(seen.borrow().len(), 4, "{name}");
        // The caret is after what was inserted, as after typing.
        assert_eq!(admit(&owner, id, replace(2, 7, "?")), Ok(()));
        frame(&mut owner);
        let editor = shown(&mut owner, name);
        let at = if editor.password {
            "•••".len()
        } else {
            "e\u{301}?".len()
        };
        assert_eq!(editor.selection, at..at, "{name}");
        assert_eq!(seen.borrow().last().unwrap(), "e\u{301}?!", "{name}");
    }
    let id = published(&mut owner, "Area").0;
    assert_eq!(admit(&owner, id, set("one\ntwo")), Ok(()));
    let chars = |location, length| Write::Select {
        location,
        length,
        unit: TextUnit::Chars,
    };
    assert_eq!(admit(&owner, id, chars(4, 99)), Ok(()));
    frame(&mut owner);
    assert_eq!(shown(&mut owner, "Area").selection, 4..7);
}

#[test]
fn a_queued_range_keeps_clusters_and_the_editors_rules() {
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
    let clusters = format!("e\u{301}{family}");
    let Editors { mut owner, seen } = every_editor();
    for name in ["Field", "Area"] {
        seen.borrow_mut().clear();
        let id = published(&mut owner, name).0;
        // Read from an earlier text: it ends inside both clusters.
        for queued in [set(&clusters), replace(1, 3, "")] {
            assert_eq!(admit(&owner, id, queued), Ok(()));
        }
        frame(&mut owner);
        assert_eq!(*seen.borrow(), [clusters.as_str(), ""], "{name}");
    }
    seen.borrow_mut().clear();
    let id = published(&mut owner, "Code").0;
    for queued in [
        replace(0, 0, "123456"),
        // Full, and not digits.
        replace(0, 0, "7"),
        replace(1, 3, "ab"),
        replace(1, 3, "99"),
    ] {
        assert_eq!(admit(&owner, id, queued), Ok(()));
    }
    frame(&mut owner);
    assert_eq!(*seen.borrow(), ["1234", "1994"]);
}

/// A queued write is made before the next window event, so one that waits while
/// the editor composes is held, and the commit drops it. A composition that a
/// program confirms first leaves the write the committed text.
#[test]
fn a_range_queued_during_a_composition_follows_the_rule_of_held_writes() {
    for by_the_method in [true, false] {
        let Editors { mut owner, seen } = every_editor();
        let node = find(
            &owner,
            |kind| matches!(kind, NodeKind::TextField(field) if field.value == "one"),
        );
        owner.change(|app| {
            app.handle_text_field_focus_click(Some(node));
            app.set_focused_node(Some(node));
            app.sync_native_text_field_ime();
            app.flush_native_text_field_ime();
            app.ime_target = Some(node);
            app.apply_text_field_ime(Ime::Enabled);
            assert!(app.apply_text_field_ime(Ime::Preedit("ka".into(), Some((2, 2)))));
        });
        let id = published(&mut owner, "Field").0;
        let queued = replace(usize::MAX, usize::MAX, "!");
        assert_eq!(admit(&owner, id, queued), Ok(()));
        if by_the_method {
            owner.change(|app| {
                app.apply_text_field_ime(Ime::Preedit(String::new(), None));
                app.apply_text_field_ime(Ime::Commit("か".into()));
            });
        } else {
            let core = core(&owner);
            core.borrow_mut().tree_mut().confirm_text_composition(node);
        }
        frame(&mut owner);
        let expected: &[&str] = if by_the_method {
            &["oneか"]
        } else {
            &["oneka", "oneka!"]
        };
        assert_eq!(*seen.borrow(), expected);
    }
}

#[test]
fn a_key_after_a_write_does_not_overtake_it() {
    let seen = Seen::default();
    let pressed = Seen::default();
    let presses = pressed.clone();
    let typed = seen.clone();
    let mut owner = owner(
        Mikui::new()
            .child(
                TextField::new("")
                    .id("first")
                    .accessible_name("First")
                    .on_change(log(&seen)),
            )
            .child(TextField::new("").id("second").accessible_name("Second"))
            .child(Button::new("Send").on_press(move || {
                let text = typed.borrow().last().cloned().unwrap_or_default();
                presses.borrow_mut().push(text);
            })),
    );
    let first = find(&owner, |kind| matches!(kind, NodeKind::TextField(_)));
    owner.change(|app| {
        app.focus_node(first);
    });
    frame(&mut owner);
    let id = published(&mut owner, "First").0;
    assert_eq!(admit(&owner, id, set("abc")), Ok(()));
    owner.change(|app| {
        app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyX), Some("x"));
    });
    assert_eq!(field_value(&owner, "first"), "abcx");

    frame(&mut owner);
    let id = published(&mut owner, "First").0;
    assert_eq!(admit(&owner, id, set("tab")), Ok(()));
    owner.change(|app| {
        app.apply_tab_press(false);
    });
    owner.change(|app| {
        app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyX), Some("x"));
    });
    assert_eq!(field_value(&owner, "first"), "tab");
    assert_eq!(field_value(&owner, "second"), "x");

    let button = find(&owner, |kind| matches!(kind, NodeKind::Button(_)));
    owner.change(|app| {
        app.focus_node(button);
    });
    frame(&mut owner);
    let id = published(&mut owner, "First").0;
    assert_eq!(admit(&owner, id, set("sent")), Ok(()));
    owner.change(|app| {
        let enter = PhysicalKey::Code(KeyCode::Enter);
        app.route_activation_key(enter, true, false, false);
        app.route_activation_key(enter, false, false, false);
    });
    assert_eq!(*pressed.borrow(), ["sent"]);
}

#[test]
fn writes_and_a_press_run_in_the_order_they_came() {
    for press_first in [false, true] {
        let seen = Seen::default();
        let pressed = Seen::default();
        let presses = pressed.clone();
        let typed = seen.clone();
        let mut owner = owner(
            Mikui::new()
                .child(
                    TextField::new("old")
                        .accessible_name("Field")
                        .on_change(log(&seen)),
                )
                .child(Button::new("Send").on_press(move || {
                    let text = typed.borrow().last().cloned();
                    presses
                        .borrow_mut()
                        .push(text.unwrap_or_else(|| "old".into()));
                })),
        );
        let snapshot = frame(&mut owner);
        let send = snapshot
            .iter()
            .find(|node| node.name.as_deref() == Some("Send"))
            .unwrap();
        let providers = &owner.published.as_ref().unwrap().providers;
        let send = providers.ids[&send.id];
        let field = published(&mut owner, "Field").0;
        let press = |owner: &Owner| {
            let generation = generation(owner);
            let mut inbox = owner.inbox.lock().unwrap();
            assert!(inbox.enqueue(&generation, send, NativeAction::Press));
        };
        if press_first {
            press(&owner);
        }
        assert_eq!(admit(&owner, field, set("new")), Ok(()));
        if !press_first {
            press(&owner);
        }
        frame(&mut owner);
        let expected = if press_first { "old" } else { "new" };
        assert_eq!(*pressed.borrow(), [expected]);
        assert_eq!(*seen.borrow(), ["new"]);
    }
}

#[test]
fn an_admitted_write_outlives_its_frame_and_an_empty_surface() {
    let Editors { mut owner, seen } = every_editor();
    let id = published(&mut owner, "Field").0;
    let old = generation(&owner);
    assert_eq!(admit(&owner, id, set("first")), Ok(()));
    owner.inbox.lock().unwrap().invalidate();
    // No new write on a frame that is gone.
    assert_eq!(
        owner
            .inbox
            .lock()
            .unwrap()
            .write(&old, id, set("late"), || true),
        Err(WriteRefusal::Stale)
    );
    frame(&mut owner);
    assert_eq!(*seen.borrow(), ["first"]);
    let id = published(&mut owner, "Field").0;
    assert_eq!(admit(&owner, id, set("minimised")), Ok(()));
    let empty = Surface { width: 0, ..SIZE };
    assert!(owner
        .turn(empty, || {}, |_| {}, |_| true, |_, _, _, _| ())
        .is_none());
    assert_eq!(*seen.borrow(), ["first", "minimised"]);
    assert_eq!(waiting(&owner), 0);
}

#[test]
fn a_write_finds_no_other_editor() {
    // The tree is replaced, with the same IDs in the new one.
    let seen = Seen::default();
    let field = |text: &str| {
        Mikui::new().child(
            TextField::new(text)
                .id("field")
                .accessible_name("Field")
                .on_change(log(&seen)),
        )
    };
    let mut replaced = owner(field("old"));
    let id = published(&mut replaced, "Field").0;
    assert_eq!(admit(&replaced, id, set("late")), Ok(()));
    *core(&replaced).borrow_mut() = field("new");
    frame(&mut replaced);
    assert_eq!(field_value(&replaced, "field"), "new");

    // The node is removed.
    let mut removed = owner(field("old"));
    let id = published(&mut removed, "Field").0;
    assert_eq!(admit(&removed, id, set("late")), Ok(()));
    let node = find(&removed, |kind| matches!(kind, NodeKind::TextField(_)));
    core(&removed).borrow_mut().tree_mut().remove_node(node);
    frame(&mut removed);

    // A modal opens after the client read the field.
    let mut modal = owner(field("old").child(AlertDialog::new("Open").description("It asks.")));
    let id = published(&mut modal, "Field").0;
    assert_eq!(admit(&modal, id, set("late")), Ok(()));
    let trigger = find(&modal, |kind| {
        matches!(kind, NodeKind::Custom { type_name, .. }
            if type_name == "alert_dialog_trigger")
    });
    assert!(modal.app.borrow_mut().open_alert_dialog_if_trigger(trigger));
    frame(&mut modal);
    assert_eq!(field_value(&modal, "field"), "old");
    assert!(seen.borrow().is_empty());
}

#[test]
fn a_handler_that_replaces_the_tree_ends_the_writes() {
    let slot = Rc::new(RefCell::new(None::<Rc<RefCell<Mikui>>>));
    let held = slot.clone();
    let view = move || {
        let held = held.clone();
        TextField::new("new")
            .id("field")
            .accessible_name("Field")
            .on_change(move |_| {
                let core = held.borrow().clone().unwrap();
                *core.borrow_mut() = Mikui::new().child(TextField::new("other").id("field"));
            })
    };
    let mut owner = owner(Mikui::new().child(view()));
    *slot.borrow_mut() = Some(core(&owner));
    let id = published(&mut owner, "Field").0;
    assert_eq!(admit(&owner, id, set("first")), Ok(()));
    assert_eq!(admit(&owner, id, set("second")), Ok(()));
    frame(&mut owner);
    assert_eq!(field_value(&owner, "field"), "other");
}

#[test]
fn a_refused_write_is_not_queued() {
    let Editors { mut owner, seen } = every_editor();
    let id = published(&mut owner, "Field").0;
    let long = "a".repeat(MAX_TEXT + 1);
    for refused in [
        set(&long),
        Write::ReplaceSelection(long.clone()),
        replace(0, 0, &long),
    ] {
        assert_eq!(admit(&owner, id, refused), Err(WriteRefusal::TooLong));
    }
    let kept = published(&mut owner, "Kept").0;
    let refused = admit(&owner, kept, replace(0, 1, "x"));
    assert_eq!(refused, Err(WriteRefusal::ReadOnly));
    let off = published(&mut owner, "Off").0;
    let refused = admit(&owner, off, replace(0, 1, "x"));
    assert_eq!(refused, Err(WriteRefusal::Disabled));
    let id = published(&mut owner, "Field").0;
    let current = generation(&owner);
    assert_eq!(admit(&owner, u64::MAX, set("x")), Err(WriteRefusal::Stale));
    assert_eq!(
        owner
            .inbox
            .lock()
            .unwrap()
            .write(&current, id, set("x"), || false),
        Err(WriteRefusal::WakeFailed)
    );
    assert_eq!(waiting(&owner), 0);
    frame(&mut owner);
    // The frame it was read from is gone.
    assert_eq!(
        owner
            .inbox
            .lock()
            .unwrap()
            .write(&current, id, set("x"), || true),
        Err(WriteRefusal::Stale)
    );
    assert_eq!(waiting(&owner), 0);
    let id = published(&mut owner, "Field").0;
    for at in 0..MAX_WRITES {
        assert_eq!(admit(&owner, id, set(&at.to_string())), Ok(()));
    }
    assert_eq!(admit(&owner, id, set("over")), Err(WriteRefusal::Full));
    assert_eq!(waiting(&owner), MAX_WRITES);
    assert!(seen.borrow().is_empty());
    frame(&mut owner);
    assert_eq!(seen.borrow().len(), MAX_WRITES, "in order, each once");
    assert_eq!(seen.borrow().last().unwrap(), &(MAX_WRITES - 1).to_string());
    let id = published(&mut owner, "Field").0;
    assert_eq!(admit(&owner, id, set(&"a".repeat(MAX_TEXT))), Ok(()));
    owner.inbox.lock().unwrap().close();
    assert_eq!(waiting(&owner), 0, "closing empties the queue");
    assert_eq!(admit(&owner, id, set("x")), Err(WriteRefusal::Closed));
    assert_eq!(waiting(&owner), 0);
}

/// Run the view again, as a change of state does: every handler is new.
fn run_again(owner: &Owner, view: impl Component + 'static) {
    let spare = Mikui::new().child(view).into_parts().0;
    let core = core(owner);
    let mut core = core.borrow_mut();
    let tree = core.tree_mut();
    let (root, spare_root) = (tree.root(), spare.root());
    let mut retired = Retired::default();
    reconcile(tree, root, spare, spare_root, &mut retired).expect("applied");
}

#[test]
fn an_editor_keeps_its_element_when_its_write_runs_the_view_again() {
    let seen = Seen::default();
    for multiline in [false, true] {
        let view = |text: &str| -> Box<dyn FnOnce(&Owner)> {
            let (text, changed) = (text.to_owned(), log(&seen));
            Box::new(move |owner| {
                if multiline {
                    let area = Textarea::new(text).accessible_name("Editor");
                    run_again(owner, area.on_change(changed));
                } else {
                    let field = TextField::new("").value(text).accessible_name("Editor");
                    run_again(owner, field.on_change(changed));
                }
            })
        };
        let core = if multiline {
            Mikui::new().child(
                Textarea::new("")
                    .accessible_name("Editor")
                    .on_change(log(&seen)),
            )
        } else {
            Mikui::new().child(
                TextField::new("")
                    .value("")
                    .accessible_name("Editor")
                    .on_change(log(&seen)),
            )
        };
        let mut owner = owner(core);
        let first = published(&mut owner, "Editor").0;
        for text in ["a", "ab"] {
            assert_eq!(write(&mut owner, "Editor", set(text)), Ok(()));
            view(text)(&owner);
            let (id, said) = published(&mut owner, "Editor");
            assert_eq!(id, first, "multiline {multiline}");
            assert_eq!(said.editor.unwrap().text, text);
            // The ID a client holds still takes its writes.
            assert_eq!(admit(&owner, first, select(0, 1)), Ok(()));
        }
    }
    assert_eq!(*seen.borrow(), ["a", "ab", "a", "ab"]);
}

#[test]
fn a_write_during_a_composition_is_held_and_reported_once() {
    let Editors { mut owner, seen } = every_editor();
    for (name, multiline) in [("Field", false), ("Area", true)] {
        seen.borrow_mut().clear();
        let before = held(&mut owner, name);
        let node = find(&owner, |kind| match kind {
            NodeKind::TextField(field) => !multiline && field.value == "one",
            NodeKind::Custom { props, .. } => multiline && props["value"] == "two\nlines",
            _ => false,
        });
        owner.change(|app| {
            app.handle_text_field_focus_click(Some(node));
            app.set_focused_node(Some(node));
            app.sync_native_text_field_ime();
            app.flush_native_text_field_ime();
            app.ime_target = Some(node);
            app.apply_text_field_ime(Ime::Enabled);
            assert!(app.apply_text_field_ime(Ime::Preedit("ka".into(), Some((2, 2)))));
        });
        frame(&mut owner);
        assert_eq!(write(&mut owner, name, set("tool")), Ok(()));
        assert_eq!(held(&mut owner, name), before, "the committed text");
        assert!(seen.borrow().is_empty());
        owner.change(|app| {
            app.apply_text_field_ime(Ime::Preedit(String::new(), None));
            app.apply_text_field_ime(Ime::Commit(String::new()));
        });
        frame(&mut owner);
        assert_eq!(*seen.borrow(), ["tool"], "{name}");
        assert_eq!(held(&mut owner, name), "tool");
    }
}

#[test]
fn a_press_is_dropped_when_an_earlier_write_withdraws_it() {
    for modal in [false, true] {
        let presses = Rc::new(RefCell::new(0));
        let pressed = presses.clone();
        let slot = Rc::new(RefCell::new(None::<(Rc<RefCell<Mikui>>, NodeId)>));
        let held = slot.clone();
        let mut owner = owner(
            Mikui::new()
                .child(
                    TextField::new("")
                        .accessible_name("Field")
                        .on_change(move |_| {
                            let (core, node) = held.borrow().clone().unwrap();
                            let mut core = core.borrow_mut();
                            let tree = core.tree_mut();
                            if modal {
                                assert!(alert_dialog::open_alert_dialog(tree, node));
                            } else {
                                tree.set_button_state(node, "Send", true);
                            }
                        }),
                )
                .child(Button::new("Send").on_press(move || *pressed.borrow_mut() += 1))
                .child(AlertDialog::new("Open").description("It asks.")),
        );
        let node = find(&owner, |kind| match kind {
            NodeKind::Button(button) => !modal && button.label == "Send",
            NodeKind::Custom { type_name, .. } => modal && type_name == "alert_dialog_trigger",
            _ => false,
        });
        *slot.borrow_mut() = Some((core(&owner), node));
        let field = published(&mut owner, "Field").0;
        let snapshot = frame(&mut owner);
        let send = snapshot
            .iter()
            .find(|node| node.name.as_deref() == Some("Send"))
            .unwrap();
        let providers = &owner.published.as_ref().unwrap().providers;
        let send = providers.ids[&send.id];
        assert_eq!(admit(&owner, field, set("new")), Ok(()));
        assert!(owner.inbox.lock().unwrap().enqueue(
            &generation(&owner),
            send,
            NativeAction::Press
        ));
        frame(&mut owner);
        frame(&mut owner);
        assert_eq!(*presses.borrow(), 0, "modal {modal}");
    }
}

/// The view of a one-time code, and the frame it is painted in.
fn code_frame(owner: &Owner) -> [f32; 4] {
    let core = core(owner);
    let core = core.borrow();
    let tree = core.tree();
    let mut nodes = tree.nodes();
    let root = nodes
        .find(|node| {
            tree.binding::<EditorProjection>(node.id)
                .is_some_and(|projection| projection.root() == node.id)
        })
        .expect("a code")
        .id;
    let walk = &owner.published.as_ref().unwrap().walk;
    let frame = walk.frames.get(root).expect("painted");
    [
        frame.origin.x,
        frame.origin.y,
        frame.size.width,
        frame.size.height,
    ]
}

#[test]
fn a_code_is_one_field_in_the_frame_of_its_slots() {
    for in_dialog in [false, true] {
        let code = InputOtp::new(4)
            .display_slots()
            .value("1234")
            .accessible_name("Code");
        let mut owner = if in_dialog {
            let mut owner = owner(Mikui::new().child(Dialog::new("Open", "Sign in").child(code)));
            let trigger = find(&owner, |kind| {
                matches!(kind, NodeKind::Custom { type_name, .. }
                    if type_name == "alert_dialog_trigger")
            });
            assert!(owner.app.borrow_mut().open_alert_dialog_if_trigger(trigger));
            frame(&mut owner);
            owner
        } else {
            owner(Mikui::new().child(code))
        };
        assert_eq!(held(&mut owner, "Code"), "1234");
        let snapshot = frame(&mut owner);
        // The slots say no text of their own beside the field.
        for slot in ["1", "2", "3", "4", "1234"] {
            assert!(
                !snapshot
                    .iter()
                    .any(|node| node.name.as_deref() == Some(slot)),
                "{slot}, in a dialog {in_dialog}"
            );
        }
        let field = snapshot
            .iter()
            .find(|node| node.name.as_deref() == Some("Code"))
            .unwrap();
        let bounds = field.bounds.expect("painted");
        let bounds = [
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        ];
        assert_eq!(bounds, code_frame(&owner), "in a dialog {in_dialog}");
        assert!(bounds[2] > 100. && bounds[3] > 10.);
    }
}

#[test]
fn a_selection_after_a_focus_stays() {
    let Editors { mut owner, .. } = every_editor();
    assert_eq!(write(&mut owner, "Code", set("1234")), Ok(()));
    let id = published(&mut owner, "Code").0;
    assert!(owner
        .inbox
        .lock()
        .unwrap()
        .enqueue(&generation(&owner), id, NativeAction::Focus));
    assert_eq!(admit(&owner, id, select(1, 2)), Ok(()));
    frame(&mut owner);
    frame(&mut owner);
    assert_eq!(shown(&mut owner, "Code").selection, 1..3);
}

#[test]
fn a_combobox_and_a_code_keep_their_elements_when_the_view_runs_again() {
    let seen = Seen::default();
    let view = || {
        let code = log(&seen);
        View::new()
            .child(Combobox::new("Fruit").item("Apple").item("Banana"))
            .child(
                InputOtp::new(4)
                    .display_slots()
                    .accessible_name("Code")
                    .on_change(move |text| code(text.to_owned())),
            )
    };
    let mut owner = owner(Mikui::new().child(view()));
    for (name, text) in [("Fruit", "an"), ("Code", "12")] {
        let first = published(&mut owner, name).0;
        assert_eq!(write(&mut owner, name, set(text)), Ok(()));
        run_again(&owner, view());
        let (id, said) = published(&mut owner, name);
        assert_eq!(id, first, "{name}");
        assert_eq!(said.editor.unwrap().text, text, "{name}");
        assert_eq!(admit(&owner, first, select(0, 1)), Ok(()));
        frame(&mut owner);
    }
}

#[test]
fn a_write_between_a_key_and_the_next_frame_is_taken() {
    let seen = Seen::default();
    let field = || {
        Mikui::new().child(
            TextField::new("old")
                .id("field")
                .accessible_name("Field")
                .on_change(log(&seen)),
        )
    };
    let mut owner = owner(field().child(Button::new("Send").on_press(|| {})));
    let id = published(&mut owner, "Field").0;
    let read = generation(&owner);
    let write = |owner: &Owner, text: &str| {
        let mut inbox = owner.inbox.lock().unwrap();
        inbox.write(&read, id, set(text), || true)
    };
    owner.change(|app| {
        app.apply_tab_press(false);
    });
    assert_eq!(write(&owner, "kept"), Ok(()));
    // An action stays fenced until the next frame.
    assert!(!owner
        .inbox
        .lock()
        .unwrap()
        .enqueue(&read, id, NativeAction::Focus));
    frame(&mut owner);
    assert_eq!(field_value(&owner, "field"), "kept");

    // The empty tree has no element to write.
    let read = generation(&owner);
    let write = |owner: &Owner| {
        let mut inbox = owner.inbox.lock().unwrap();
        inbox.write(&read, id, set("late"), || true)
    };
    owner
        .inbox
        .lock()
        .unwrap()
        .publish(&owner.published.as_ref().unwrap().providers);
    owner.inbox.lock().unwrap().invalidate();
    assert_eq!(write(&owner), Err(WriteRefusal::Stale));
    // Nor has a replaced tree, before a frame says so.
    frame(&mut owner);
    let read = generation(&owner);
    *core(&owner).borrow_mut() = field();
    let mut inbox = owner.inbox.lock().unwrap();
    assert_eq!(
        inbox.write(&read, id, set("late"), || true),
        Err(WriteRefusal::Stale)
    );
}

#[test]
fn a_change_of_the_text_or_the_selection_of_an_editor_is_seen() {
    let Editors { mut owner, .. } = every_editor();
    for (name, first, second) in [
        ("Field", "abcd", "abce"),
        // Bullets of equal length compare equal.
        ("Secret", "abcd", "abce"),
    ] {
        assert_eq!(write(&mut owner, name, set(first)), Ok(()));
        let before = shown(&mut owner, name);
        let same = shown(&mut owner, name).change_since(&before);
        assert_eq!((same.text, same.selection), (false, false), "{name}");
        assert_eq!(write(&mut owner, name, select(0, 1)), Ok(()));
        let selected = shown(&mut owner, name).change_since(&before);
        assert_eq!((selected.text, selected.selection), (false, true), "{name}");
        assert_eq!(write(&mut owner, name, set(second)), Ok(()));
        let written = shown(&mut owner, name).change_since(&before);
        assert!(written.text, "{name}");
    }
}

#[test]
fn the_keyboard_follows_a_textarea_that_the_program_focuses() {
    let pressed = Seen::default();
    let send = log(&pressed);
    let mut owner = owner(
        Mikui::new()
            .child(Textarea::new("text"))
            .child(Button::new("Send").on_press(move || send("sent".into()))),
    );
    let area = find(
        &owner,
        |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "textarea"),
    );
    let button = find(&owner, |kind| matches!(kind, NodeKind::Button(_)));
    owner.change(|app| {
        app.focus_node(button);
    });
    frame(&mut owner);
    core(&owner).borrow_mut().tree_mut().focus_text_field(area);
    frame(&mut owner);
    assert_eq!(owner.app.borrow().interaction.focused_node, Some(area));
    owner.change(|app| {
        let enter = PhysicalKey::Code(KeyCode::Enter);
        app.route_activation_key(enter, true, false, false);
        app.route_activation_key(enter, false, false, false);
    });
    assert!(pressed.borrow().is_empty());

    core(&owner).borrow_mut().tree_mut().blur_text_field();
    frame(&mut owner);
    assert_eq!(owner.app.borrow().interaction.focused_node, None);
}

#[test]
fn enter_in_a_window_leaves_a_button_once_the_program_focuses_an_editor() {
    let editors = [
        || Mikui::new().child(TextField::new("text")),
        || Mikui::new().child(Textarea::new("text")),
    ];
    for editor in editors {
        let pressed = Seen::default();
        let send = log(&pressed);
        let core = editor().child(Button::new("Send").on_press(move || send("sent".into())));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let core = app.core().unwrap().clone();
        let (editor, button) = {
            let core = core.borrow();
            let children = &core.tree().get(core.tree().root()).unwrap().children;
            (children[0], children[1])
        };
        app.focus_node(button);
        core.borrow_mut().tree_mut().focus_text_field(editor);
        app.update_frame();
        // The window asks this first of every Enter.
        let enter = PhysicalKey::Code(KeyCode::Enter);
        assert_eq!(app.route_activation_key(enter, true, false, false), None);
        app.route_activation_key(enter, false, false, false);
        assert!(pressed.borrow().is_empty());
    }
}

#[test]
fn a_dialog_that_opens_on_a_textarea_gives_it_the_text_focus() {
    let mut owner =
        owner(Mikui::new().child(
            Dialog::new("Open", "Note").child(Textarea::new("").accessible_name("Note text")),
        ));
    let trigger = find(&owner, |kind| {
        matches!(kind, NodeKind::Custom { type_name, .. }
            if type_name == "alert_dialog_trigger")
    });
    let area = find(
        &owner,
        |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "textarea"),
    );
    assert!(owner.app.borrow_mut().open_alert_dialog_if_trigger(trigger));
    frame(&mut owner);
    assert_eq!(owner.app.borrow().interaction.focused_node, Some(area));
    assert_eq!(
        core(&owner).borrow().tree().focused_text_field(),
        Some(area)
    );
}
