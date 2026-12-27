//! The shared text input cases, through the test platform.

use std::cell::RefCell;
use std::ops::ControlFlow;
use std::rc::Rc;

use mikui_core::application::{Application, Window};
use mikui_core::components::combobox::Combobox;
use mikui_core::components::{textarea, TextField, Textarea};
use mikui_core::headless::{KeyboardInteractable, TextEditState};
use mikui_core::input::{InputEvent, Key};
use mikui_core::platform::{
    apply_composition, ApplicationState, CompositionEvent, Platform, PlatformEvent, TestPlatform,
    WindowId,
};
use mikui_core::text_input_cases::{cases, Case, Step};
use mikui_runtime::{ActionValue, AppTree, NodeId, NodeKind};

#[derive(Clone, Copy, Debug)]
enum Editor {
    Field,
    Area,
    /// The text field that a host gives a combobox.
    Combobox,
}

type Seen = Rc<RefCell<Vec<String>>>;

/// Focus the window's editor, adding the one of a combobox.
fn focus(tree: &mut AppTree, kind: Editor, start: &str, reports: &Seen) -> NodeId {
    let mut id = tree.get(tree.root()).unwrap().children[0];
    if let Editor::Combobox = kind {
        id = tree
            .push_text_field(id, "", "", "", false, false, None)
            .unwrap();
        tree.set_text_field_value(id, start, start.len(), None);
        let log = Rc::clone(reports);
        let action = tree.actions_mut().register_local(move |ctx| {
            if let Some(ActionValue::Text(text)) = ctx.take_value() {
                log.borrow_mut().push(text);
            }
        });
        tree.set_text_change_action(id, action);
    }
    assert!(tree.focus_text_field(id));
    id
}

fn text(tree: &AppTree, id: NodeId) -> String {
    match &tree.get(id).unwrap().kind {
        NodeKind::TextField(field) => field.value.clone(),
        NodeKind::Custom { props, .. } => props["value"].as_str().unwrap().to_owned(),
        _ => panic!("an editor"),
    }
}

/// What a host does with a key in an editor.
fn press(tree: &mut AppTree, id: NodeId, key: &Key) {
    let name = match key {
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Left => "ArrowLeft",
        Key::Right => "ArrowRight",
        _ => panic!("not in the cases"),
    };
    match &tree.get(id).unwrap().kind {
        NodeKind::TextField(field) => {
            let mut state = TextEditState::from_parts(&field.value, field.caret, field.anchor);
            state.handle_key_down(name);
            tree.edit_text_field(id, state.text(), state.caret(), state.anchor());
        }
        _ => {
            textarea::edit(tree, id, |state| state.handle_key_down(name));
        }
    }
}

fn event(window: WindowId, step: &Step) -> PlatformEvent {
    let composition = match step {
        Step::Compose { text, cursor } => CompositionEvent::Update {
            text: text.clone(),
            selection: Some((*cursor, *cursor)),
        },
        Step::Commit(text) => CompositionEvent::Commit(text.clone()),
        Step::Cancel => CompositionEvent::Cancel,
        Step::Key(name) => {
            let key = match name.as_str() {
                "Backspace" => Key::Backspace,
                "Delete" => Key::Delete,
                "ArrowLeft" => Key::Left,
                "ArrowRight" => Key::Right,
                _ => panic!("unknown key {name}"),
            };
            return PlatformEvent::Input {
                window,
                event: InputEvent::KeyDown(key),
            };
        }
    };
    PlatformEvent::Composition {
        window,
        event: composition,
    }
}

fn run(kind: Editor, case: &Case) {
    let reports = Seen::default();
    let log = Rc::clone(&reports);
    let on_change = move |text: String| log.borrow_mut().push(text);
    let window = match kind {
        Editor::Field => Window::new().child(TextField::new(&case.start).on_change(on_change)),
        Editor::Area => Window::new().child(Textarea::new(&case.start).on_change(on_change)),
        Editor::Combobox => Window::new().child(Combobox::new("Search")),
    };
    let mut platform = TestPlatform::new();
    let first = WindowId::new(1);
    let closed = WindowId::new(99);
    // Dropped: that window is not open.
    platform.push_event(event(closed, &Step::Commit("no".into())));
    for step in &case.steps {
        platform.push_event(event(first, step));
    }
    let texts = Seen::default();
    let (seen, log, start) = (Rc::clone(&texts), Rc::clone(&reports), case.start.clone());
    let mut editor = None;
    Application::new()
        .window(window)
        .run_on(&mut platform, move |mut context| {
            if *context.event == PlatformEvent::Started {
                let window = context.windows.get_mut(first).unwrap();
                editor = Some(focus(&mut window.tree, kind, &start, &log));
                return;
            }
            let (Some(window), Some(id)) = (context.windows.current(), editor) else {
                return;
            };
            match context.event {
                PlatformEvent::Composition { event, .. } => {
                    assert!(apply_composition(&mut window.tree, event));
                }
                PlatformEvent::Input {
                    event: InputEvent::KeyDown(key),
                    ..
                } => press(&mut window.tree, id, key),
                _ => return,
            }
            while let Some((action, value)) = window.tree.take_action_report() {
                window.tree.fire_action_with(action, value);
            }
            seen.borrow_mut().push(text(&window.tree, id));
        })
        .unwrap();
    assert_eq!(*texts.borrow(), case.texts, "{kind:?}: {}", case.name);
    assert_eq!(*reports.borrow(), case.reports, "{kind:?}: {}", case.name);
}

#[test]
fn the_cases_hold_in_every_editor() {
    let cases = cases();
    assert!(!cases.is_empty());
    for case in &cases {
        for kind in [Editor::Field, Editor::Area, Editor::Combobox] {
            run(kind, case);
        }
    }
}

#[test]
fn a_composition_needs_an_editor_that_takes_input() {
    let update = CompositionEvent::Update {
        text: "に".into(),
        selection: None,
    };
    for field in [
        TextField::new("a").read_only(true),
        TextField::new("a").disabled(true),
    ] {
        let mut app = mikui_core::components::Mikui::new().child(field);
        let tree = app.tree_mut();
        assert!(!apply_composition(tree, &update), "nothing is focused");
        let id = tree.get(tree.root()).unwrap().children[0];
        tree.focus_text_field(id);
        assert!(!apply_composition(tree, &update));
        assert_eq!(text(tree, id), "a");
    }
    assert!(!format!("{update:?}").contains('に'));

    let mut app = mikui_core::components::Mikui::new().child(Textarea::new("a").class("readonly"));
    let tree = app.tree_mut();
    let id = tree.get(tree.root()).unwrap().children[0];
    tree.focus_text_field(id);
    assert!(!apply_composition(tree, &update));
    assert_eq!(text(tree, id), "a");
}

#[test]
fn the_platform_drops_a_composition_for_a_window_that_is_not_open() {
    let mut platform = TestPlatform::new();
    platform.push_event(event(WindowId::new(99), &Step::Cancel));
    let delivered = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&delivered);
    platform
        .run(ApplicationState::new(move |_, event| {
            seen.borrow_mut().push(event);
            ControlFlow::Continue(())
        }))
        .unwrap();
    assert_eq!(*delivered.borrow(), [PlatformEvent::Started]);
}
