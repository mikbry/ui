use super::super::retained_accessibility::tests::{
    avatar_fixture, find, fixture, heading_fixture, SIZE,
};
use super::super::retained_accessibility::writes::{MAX_TEXT, MAX_WRITES};
use super::*;
use mikui_core::components::{Mikui, TextField, TextFieldKind, Textarea};

#[test]
fn avatar_alternatives_are_passive_labels() {
    let mut owner = avatar_fixture();
    let frame = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| {
                nodes(snapshot, walk, providers, SIZE, "Title", true, None)
            },
        )
        .unwrap();
    for (name, role) in [("CN", Role::Image), ("JD", Role::Label)] {
        let leaf = frame.iter().find(|node| node.name == name).unwrap();
        assert_eq!(leaf.role, role);
        assert!(!leaf.live && !leaf.focusable && !leaf.focused && !leaf.press);
    }
}

#[test]
fn headings_remain_readable_live_text_without_button_actions() {
    let (mut owner, title) = heading_fixture();
    let frame = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| {
                nodes(snapshot, walk, providers, SIZE, "Title", true, Some(title))
            },
        )
        .unwrap();
    let heading = frame.iter().find(|node| node.name == "Été").unwrap();
    assert_eq!((heading.role, heading.level), (Role::Heading, 4));
    assert!(heading.live && !heading.press && !heading.focusable);
}

#[test]
fn presented_nodes_match_zoomed_bounds_routes_and_window_focus() {
    let (mut owner, source, _) = fixture();
    let mut project = |active| {
        owner
            .turn(
                SIZE,
                || {},
                |app| {
                    app.set_focused_node(Some(source));
                },
                |_| true,
                |snapshot, walk, _, providers| {
                    let live = snapshot.get(find(snapshot, "Status")).unwrap().source;
                    nodes(snapshot, walk, providers, SIZE, "Title", active, live)
                },
            )
            .unwrap()
    };
    let frame = project(true);
    let [root, group, label, button, disabled] = frame.as_slice() else {
        panic!("missing projected nodes");
    };
    assert_eq!(
        (root.id, root.role, root.name.as_str()),
        (0, Role::Frame, "Title")
    );
    assert_eq!(root.bounds, [0, 0, 800, 480]);
    assert_eq!((group.parent, group.role), (root.id, Role::Panel));
    assert_eq!((label.parent, label.role), (group.id, Role::Label));
    assert!(label.live && !label.press && !label.focusable);
    assert_eq!((button.parent, button.role), (group.id, Role::Button));
    assert_eq!(button.bounds, [0, 60, 400, 90]);
    assert!(button.focused && button.focusable && button.press && !button.disabled);
    assert!(disabled.disabled && !disabled.press && !disabled.focusable);
    // The window stays active while a button inside it holds focus.
    assert!(root.active && !root.focused);
    assert!(frame.iter().skip(1).all(|node| !node.active));
    let inactive = project(false);
    assert!(inactive.iter().all(|node| !node.focused && !node.active));
    assert_eq!(button.id, inactive[3].id);
}

#[test]
fn progress_exports_the_live_status_without_button_actions() {
    use crate::WgpuRendererRegistry;
    use mikui_core::components::{Mikui, Progress};

    let core = Mikui::new().child(Progress::new("Upload").max(4.).value(1.));
    let source = core.tree().get(core.tree().root()).unwrap().children[0];
    let mut owner = Owner::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    ))
    .unwrap();
    let project = |owner: &mut Owner| {
        owner
            .turn(
                SIZE,
                || {},
                |_| {},
                |_| true,
                |snapshot, walk, _, providers| {
                    nodes(snapshot, walk, providers, SIZE, "", true, Some(source))
                        .into_iter()
                        .find(|node| node.name == "Upload")
                        .unwrap()
                },
            )
            .unwrap()
    };
    let upload = project(&mut owner);
    assert_eq!(upload.role, Role::ProgressBar);
    assert_eq!(upload.description, "25%");
    assert!(!upload.focusable && !upload.focused && !upload.press && !upload.live);

    owner.change(|app| {
        app.core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_custom_props(source, &serde_json::json!({"a11y": {"name": "Upload"}}));
    });
    let pending = project(&mut owner);
    assert_eq!(pending.id, upload.id);
    assert_eq!(pending.role, Role::ProgressBar);
    assert_eq!(pending.description, "In progress");
}

#[test]
fn rebinding_and_successful_omission_retire_exported_paths() {
    let (mut owner, source, _) = fixture();
    let mut frame = |change: fn(&mut WgpuApp, NodeId), presented| {
        owner.turn(
            SIZE,
            || {},
            |app| change(app, source),
            |_| presented,
            |snapshot, walk, _, providers| {
                nodes(snapshot, walk, providers, SIZE, "", true, None)
                    .into_iter()
                    .find(|node| node.name == "Run")
                    .map(|node| node.id)
            },
        )
    };
    let unchanged = |_: &mut WgpuApp, _: NodeId| {};
    let initial = frame(unchanged, true).unwrap().unwrap();
    assert_eq!(frame(unchanged, false), None);
    assert_eq!(frame(unchanged, true), Some(Some(initial)));
    let replaced = frame(
        |app, source| {
            let mut core = app.core().unwrap().borrow_mut();
            let tree = core.tree_mut();
            let action = tree.actions_mut().register_local(|_| {});
            tree.set_button_props(
                source,
                "Run",
                mikui_runtime::ButtonVariant::Primary,
                Some(action),
            );
        },
        true,
    )
    .unwrap()
    .unwrap();
    assert_ne!(initial, replaced);
    assert_eq!(
        frame(
            |app, source| {
                app.core()
                    .unwrap()
                    .borrow_mut()
                    .tree_mut()
                    .set_class(source, "hidden")
                    .unwrap();
            },
            true
        ),
        Some(None)
    );
    let restored = frame(
        |app, source| {
            app.core()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .set_class(source, "")
                .unwrap();
        },
        true,
    )
    .unwrap()
    .unwrap();
    assert!(restored > replaced);
}

/// A presented frame, after what its window was told before.
fn told(owner: &mut Owner, clients: &mut Told) -> Vec<Node> {
    let (mut frame, shown) = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| {
                let frame = nodes(snapshot, walk, providers, SIZE, "Title", true, None);
                (frame, elements::shown(snapshot, &providers.details))
            },
        )
        .unwrap();
    clients.apply(&mut frame, shown);
    let providers = &owner.published.as_ref().unwrap().providers;
    owner.inbox.lock().unwrap().publish(providers);
    frame
}

fn editors(core: Mikui) -> Owner {
    let registry = crate::WgpuRendererRegistry::with_defaults();
    Owner::new(WgpuApp::with_app_tree(core, registry)).unwrap()
}

fn editor<'a>(frame: &'a [Node], name: &str) -> (&'a Node, &'a Text) {
    let node = frame.iter().find(|node| node.name == name).unwrap();
    (node, node.text.as_ref().unwrap())
}

/// Ask as a client of the last presented frame does.
fn ask(owner: &Owner, id: u64, asked: Asked<'_>) -> bool {
    let providers = &owner.published.as_ref().unwrap().providers;
    let generation = providers.admissions.clone();
    let mut inbox = owner.inbox.lock().unwrap();
    admit(&mut inbox, None, Some(&generation), id, asked)
}

fn changed(text: &Text) -> (u32, u32, u32) {
    (text.at, text.deleted, text.inserted)
}

#[test]
fn text_offsets_are_counted_in_code_points() {
    let shown = "e\u{301} 👨‍👩‍👧\nمرحبا بك";
    let mut owner = editors(
        Mikui::new()
            .child(Textarea::new(shown).accessible_name("Area"))
            .child(TextField::new("").accessible_name("Empty")),
    );
    let mut clients = Told::default();
    let frame = told(&mut owner, &mut clients);
    let (area, text) = editor(&frame, "Area");
    assert_eq!(&*text.shown, shown);
    // The accent is one code point and the family five.
    assert_eq!(&*text.words, [0, 3, 8, 9, 15]);
    assert_eq!(&*text.paragraphs, [0, 9]);
    let states = flag::EDITABLE | flag::MULTI_LINE | flag::SELECTABLE_TEXT;
    assert_eq!(area.flags, states);
    assert_eq!(changed(text), (0, 0, 0));
    assert!(!text.selection_moved && !text.caret_moved);
    let (_, empty) = editor(&frame, "Empty");
    assert_eq!((&*empty.words, &*empty.paragraphs), (&[0][..], &[0][..]));
    assert_eq!((empty.selection, empty.caret), ((0, 0), 0));

    let id = area.id;
    assert!(ask(&owner, id, Asked::Select { start: 8, end: 3 }));
    let frame = told(&mut owner, &mut clients);
    let (_, text) = editor(&frame, "Area");
    assert_eq!((text.selection, text.caret), ((3, 8), 8));
    assert!(text.selection_moved);
    assert_eq!(changed(text), (0, 0, 0));

    // Two bytes of the text are its first character. The caret ends after it,
    // as after typing.
    let insert = Asked::Insert {
        position: 9,
        text: "é!",
        length: 2,
    };
    assert!(ask(&owner, id, insert));
    let frame = told(&mut owner, &mut clients);
    let (_, text) = editor(&frame, "Area");
    assert_eq!(changed(text), (9, 0, 1));
    assert_eq!((text.selection, text.caret), ((10, 10), 10));
    // The selection went, and the caret moved.
    assert!(text.selection_moved && text.caret_moved);
    assert_eq!(&*text.words, [0, 3, 8, 9, 16]);

    // The same frame again says nothing.
    let frame = told(&mut owner, &mut clients);
    let (_, text) = editor(&frame, "Area");
    assert_eq!(changed(text), (0, 0, 0));
    assert!(!text.selection_moved && !text.caret_moved);
}

#[test]
fn a_password_is_bullets_and_a_new_one_of_the_same_length_is_a_change() {
    let mut owner = editors(
        Mikui::new().child(
            TextField::new("hush")
                .kind(TextFieldKind::Password)
                .accessible_name("Secret"),
        ),
    );
    let mut clients = Told::default();
    let frame = told(&mut owner, &mut clients);
    let (secret, text) = editor(&frame, "Secret");
    assert_eq!((&*text.shown, secret.role), ("••••", Role::PasswordText));
    assert_eq!(secret.value, None);
    assert!(secret.flags & flag::SINGLE_LINE != 0);
    assert!(ask(&owner, secret.id, Asked::SetValue("calm")));
    let frame = told(&mut owner, &mut clients);
    let (_, text) = editor(&frame, "Secret");
    assert_eq!(&*text.shown, "••••");
    assert_eq!(changed(text), (0, 4, 4));
}

#[test]
fn a_write_held_by_a_composition_is_said_once_at_its_end() {
    use crate::platform::Ime;

    let mut owner = editors(Mikui::new().child(TextField::new("one").accessible_name("Field")));
    let mut clients = Told::default();
    let id = editor(&told(&mut owner, &mut clients), "Field").0.id;
    let field = {
        let core = Mikui::new().child(TextField::new("one"));
        core.tree().get(core.tree().root()).unwrap().children[0]
    };
    owner.change(|app| {
        app.handle_text_field_focus_click(Some(field));
        app.set_focused_node(Some(field));
        app.sync_native_text_field_ime();
        app.flush_native_text_field_ime();
        app.ime_target = Some(field);
        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("ka".into(), Some((2, 2)))));
    });
    let said = |owner: &mut Owner, clients: &mut Told| {
        let frame = told(owner, clients);
        let text = editor(&frame, "Field").1;
        (text.shown.to_string(), changed(text), text.caret_moved)
    };
    // The focus moved the caret, perhaps; what is composing is not said.
    said(&mut owner, &mut clients);
    let quiet = |text: &str| (text.to_owned(), (0, 0, 0), false);
    assert_eq!(said(&mut owner, &mut clients), quiet("one"));
    assert!(ask(&owner, id, Asked::SetValue("one!")));
    assert_eq!(said(&mut owner, &mut clients), quiet("one"));
    // It ends with no change of its own, so the held write is shown.
    owner.change(|app| {
        let core = app.core().unwrap().clone();
        core.borrow_mut().tree_mut().cancel_text_composition(field);
    });
    let at_the_end = ("one!".to_owned(), (3, 0, 1), true);
    assert_eq!(said(&mut owner, &mut clients), at_the_end);
    assert_eq!(said(&mut owner, &mut clients), quiet("one!"));
}

#[test]
fn the_changed_span_is_the_smallest_one() {
    let text = |shown: &str, caret, selection| Text {
        shown: shown.into(),
        caret,
        selection,
        ..Text::default()
    };
    let after = |before: &Text, mut now: Text| {
        now.compare(before);
        (changed(&now), now.selection_moved, now.caret_moved)
    };
    let before = text("aa", 2, (2, 2));
    // Repeated characters are counted once, not as a start and as an end.
    let now = text("aaa", 3, (3, 3));
    assert_eq!(after(&before, now), ((2, 0, 1), false, true));
    let now = text("a", 1, (1, 1));
    assert_eq!(after(&before, now), ((1, 1, 0), false, true));
    let now = text("éa", 2, (0, 2));
    assert_eq!(after(&before, now), ((0, 1, 1), true, false));
    let selected = text("aa", 2, (0, 2));
    assert_eq!(after(&selected, before.clone()), ((0, 0, 0), true, false));
}

#[test]
fn a_call_becomes_the_write_it_asks_for() {
    let replaced = |asked| match written(&asked) {
        Some(Write::ReplaceRange {
            start,
            end,
            text,
            unit: TextUnit::Chars,
        }) => Some((start, end, text)),
        None => None,
        _ => panic!("another write"),
    };
    let insert = |position, length| {
        replaced(Asked::Insert {
            position,
            text: "aé",
            length,
        })
    };
    let at_two = |text: &str| Some((2, 2, text.to_owned()));
    // The length counts bytes, and no character is cut.
    assert_eq!(insert(2, 3), at_two("aé"));
    assert_eq!(insert(2, 100), at_two("aé"));
    assert_eq!(insert(2, -1), at_two("aé"));
    assert_eq!(insert(2, 2), at_two("a"));
    assert_eq!(insert(2, 0), at_two(""));
    assert_eq!(insert(-1, 3), None);
    let delete = |start, end| replaced(Asked::Delete { start, end });
    assert_eq!(delete(1, -1), Some((1, usize::MAX, String::new())));
    assert_eq!(delete(-1, 2), None);
    assert_eq!(delete(1, -2), None);
    let max = i32::MAX as usize;
    assert_eq!(delete(0, i32::MAX), Some((0, max, String::new())));

    let selected = |start, end| match written(&Asked::Select { start, end }) {
        Some(Write::Select {
            location,
            length,
            unit: TextUnit::Chars,
        }) => Some((location, length)),
        None => None,
        _ => panic!("another write"),
    };
    assert_eq!(selected(5, 2), Some((2, 3)));
    assert_eq!(selected(0, -1), Some((0, usize::MAX)));
    assert_eq!(selected(-1, -1), None);
}

#[test]
fn writes_name_the_last_frame_and_actions_the_one_in_place() {
    let mut owner = editors(
        Mikui::new().child(
            TextField::new("kept")
                .read_only(true)
                .accessible_name("Kept"),
        ),
    );
    let frame = told(&mut owner, &mut Told::default());
    let (kept, _) = editor(&frame, "Kept");
    assert!(kept.flags & flag::READ_ONLY != 0 && kept.flags & flag::EDITABLE == 0);
    let providers = &owner.published.as_ref().unwrap().providers;
    let generation = providers.admissions.clone();
    let mut inbox = owner.inbox.lock().unwrap();
    // An action goes to the frame in place, and a field has no press.
    let acting = Some(&generation);
    assert!(!admit(&mut inbox, acting, None, kept.id, Asked::Press));
    assert!(admit(&mut inbox, acting, None, kept.id, Asked::Focus));
    // A key or an event takes the frame back from actions, not from writes.
    inbox.fence();
    let writing = Some(&generation);
    let select = || Asked::Select { start: 0, end: 1 };
    assert!(admit(&mut inbox, None, writing, kept.id, select()));
    assert!(!admit(
        &mut inbox,
        None,
        writing,
        kept.id,
        Asked::SetValue("x")
    ));
    assert!(!admit(&mut inbox, None, writing, kept.id, Asked::Focus));
    assert!(!admit(&mut inbox, None, None, kept.id, select()));
    inbox.invalidate();
    assert!(!admit(&mut inbox, None, writing, kept.id, select()));
}

/// The bridge refuses what the queue would, before it copies it.
#[test]
fn the_bridge_has_the_limits_of_the_queue() {
    let bridge = include_str!("bridge.c");
    for line in [
        format!("#define MAX_REQUESTS {MAX_WRITES}\n"),
        format!("#define MAX_TEXT {MAX_TEXT}\n"),
    ] {
        assert!(bridge.contains(&line), "{line}");
    }
}

/// An editor has one selection, and both calls see what the writes queued
/// before them leave.
#[test]
fn a_selection_is_added_and_removed_in_the_order_of_the_queue() {
    let mut owner = editors(Mikui::new().child(TextField::new("abcd").accessible_name("Name")));
    let mut clients = Told::default();
    let id = editor(&told(&mut owner, &mut clients), "Name").0.id;
    let mut shown = |owner: &mut Owner| {
        let frame = told(owner, &mut clients);
        let (_, text) = editor(&frame, "Name");
        (text.selection, text.caret)
    };
    let select = |start, end| Asked::Select { start, end };
    let add = |start, end, selected| Asked::AddSelection {
        start,
        end,
        selected,
    };
    let remove = |selected| Asked::RemoveSelection { selected };

    // Nothing is selected and nothing waits: the frame answers.
    assert!(!ask(&owner, id, remove(false)));
    // The caret is the one the editor has when the request runs.
    assert!(ask(&owner, id, select(0, 2)));
    assert!(ask(&owner, id, remove(false)));
    assert_eq!(shown(&mut owner), ((2, 2), 2));

    // Queued, and nothing to do by then: there is a selection.
    assert!(ask(&owner, id, select(1, 3)));
    assert!(ask(&owner, id, add(0, 4, false)));
    assert_eq!(shown(&mut owner), ((1, 3), 3));
    assert!(!ask(&owner, id, add(0, 4, true)));

    assert!(ask(&owner, id, remove(true)));
    assert!(ask(&owner, id, add(0, 1, true)));
    assert_eq!(shown(&mut owner), ((0, 1), 1));
    assert!(ask(&owner, id, remove(true)));
    assert_eq!(shown(&mut owner), ((1, 1), 1));

    // A write that is made and not yet shown leaves the frame out of date too.
    assert!(ask(&owner, id, select(0, 3)));
    owner.change(|_| {});
    assert!(ask(&owner, id, remove(false)));
    assert_eq!(shown(&mut owner), ((3, 3), 3));
}
