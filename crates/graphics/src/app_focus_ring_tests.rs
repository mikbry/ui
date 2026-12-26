//! The focus ring follows the input that moved the focus, across an Alert
//! Dialog. `focused_node` itself is the same however it is opened.

use super::*;
use mikui_core::components::{
    alert_dialog, AlertDialog, Checkbox, Command, Dialog, InputOtp, Mikui, Popover, RadioGroup,
    Select, Slider, Tabs, TextField, Textarea,
};

fn ringed(app: &WgpuApp) -> Option<NodeId> {
    let core = app.core.as_ref().unwrap().borrow();
    app.interaction.ring_focus(core.tree())
}

fn fixture() -> (WgpuApp, NodeId) {
    let core = Mikui::new().child(AlertDialog::new("Delete"));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.rebuild_scene_from_tree();
    let trigger = {
        let core = app.core.as_ref().unwrap().borrow();
        let id = core
            .tree()
            .nodes()
            .find(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
            })
            .unwrap()
            .id;
        id
    };
    (app, trigger)
}

fn cancel(app: &WgpuApp, trigger: NodeId) -> NodeId {
    let core = app.core.as_ref().unwrap().borrow();
    alert_dialog::cancel_button_id(core.tree(), trigger).unwrap()
}

fn click(app: &mut WgpuApp, node: NodeId) {
    let rect = app
        .hit_tests
        .iter()
        .find(|hit| hit.node == node)
        .expect("a hit rect")
        .rect;
    let point = crate::types::Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    );
    app.handle_mouse_press(point, std::time::Instant::now());
    app.handle_mouse_release(point);
    app.rebuild_scene_from_tree();
}

#[test]
fn opened_by_mouse_cancel_is_focused_without_a_ring_until_tab() {
    let (mut app, trigger) = fixture();
    click(&mut app, trigger);
    let cancel = cancel(&app, trigger);
    assert_eq!(app.focused_node, Some(cancel));
    assert_eq!(ringed(&app), None);
    let quiet = app.scene.primitives.clone();

    assert!(app.apply_tab_press(false));
    assert!(app.apply_tab_press(true));
    app.rebuild_scene_from_tree();
    assert_eq!(app.focused_node, Some(cancel));
    assert_eq!(ringed(&app), Some(cancel));
    assert_ne!(app.scene.primitives, quiet, "the ring is painted");
}

#[test]
fn opened_by_mouse_escape_returns_to_a_trigger_without_a_ring() {
    let (mut app, trigger) = fixture();
    click(&mut app, trigger);
    app.apply_escape_press();
    app.rebuild_scene_from_tree();
    assert_eq!(app.focused_node, Some(trigger));
    assert_eq!(ringed(&app), None);
}

#[test]
fn opened_by_keyboard_cancel_shows_its_ring() {
    let (mut app, trigger) = fixture();
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node, Some(trigger));
    assert!(app.apply_focused_alert_dialog_key(PhysicalKey::Code(KeyCode::Enter)));
    app.rebuild_scene_from_tree();
    let cancel = cancel(&app, trigger);
    assert_eq!(app.focused_node, Some(cancel));
    assert_eq!(ringed(&app), Some(cancel));
}

// As the browser has it: the click leaves the focus on a control that shows
// its ring, so what the application focuses next shows one too.
#[test]
fn a_ringed_trigger_keeps_the_ring_through_a_click_and_escape() {
    let (mut app, trigger) = fixture();
    assert!(app.apply_tab_press(false));
    app.rebuild_scene_from_tree();
    assert_eq!(ringed(&app), Some(trigger));
    click(&mut app, trigger);
    assert_eq!(ringed(&app), Some(cancel(&app, trigger)));
    app.apply_escape_press();
    app.rebuild_scene_from_tree();
    assert_eq!(ringed(&app), Some(trigger));
}

#[test]
fn a_click_rings_a_text_editor_and_no_other_control() {
    fn check(name: &str, editor: bool, core: Mikui) {
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.rebuild_scene_from_tree();
        // A control under the pointer takes the focus or keeps none.
        let point = {
            // A command's query field comes before its rows.
            let core = app.core.as_ref().unwrap().borrow();
            let query = app.hit_tests.iter().find(|hit| {
                matches!(core.tree().get(hit.node).map(|node| &node.kind),
                    Some(NodeKind::Custom { type_name, .. }) if type_name == "command_query")
            });
            let rect = query.or(app.hit_tests.last()).expect(name).rect;
            crate::types::Point::new(
                rect.origin.x + rect.size.width.min(20.0) / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            )
        };
        app.handle_mouse_press(point, std::time::Instant::now());
        app.handle_mouse_release(point);
        app.rebuild_scene_from_tree();
        let focused = app.focused_node.or_else(|| {
            let core = app.core.as_ref().unwrap().borrow();
            core.tree().focused_text_field()
        });
        assert!(focused.is_some(), "{name}: the click focuses it");
        assert_eq!(ringed(&app).is_some(), editor, "{name}");
    }

    check("checkbox", false, Mikui::new().child(Checkbox::new()));
    check(
        "radio group",
        false,
        Mikui::new().child(RadioGroup::new().option("One")),
    );
    check(
        "tabs",
        false,
        Mikui::new().child(Tabs::new().tab("One", mikui_core::components::View::new())),
    );
    check(
        "select",
        false,
        Mikui::new().child(Select::new().option("One")),
    );
    check("slider", false, Mikui::new().child(Slider::new()));
    check("text field", true, Mikui::new().child(TextField::new("")));
    check("textarea", true, Mikui::new().child(Textarea::new("")));
    check(
        "command",
        true,
        Mikui::new().child(Command::new().item("One")),
    );
    check("one-time code", true, Mikui::new().child(InputOtp::new(4)));
}

#[test]
fn accessibility_keeps_the_focus_that_shows_no_ring() {
    let (app, trigger) = fixture();
    let app = std::rc::Rc::new(std::cell::RefCell::new(app));
    let (_, snapshot) =
        WgpuApp::update_owner_frame(&app, || {}, || click(&mut app.borrow_mut(), trigger));
    let cancel = cancel(&app.borrow(), trigger);
    assert_eq!(ringed(&app.borrow()), None);
    assert_eq!(
        snapshot.expect("a changed frame").focused_node,
        Some(cancel)
    );
}

#[cfg(winit_shell)]
#[test]
fn a_shortcut_chord_does_not_turn_the_ring_on() {
    use crate::platform::{Key, NamedKey};
    let (mut app, trigger) = fixture();
    click(&mut app, trigger);
    let chords: [fn(&mut WgpuApp, bool); 2] = [
        |app, held| app.ctrl_held = held,
        |app, held| app.cmd_held = held,
    ];
    for hold in chords {
        hold(&mut app, true);
        app.note_focus_key(&Key::Character("c".into()));
        hold(&mut app, false);
        assert_eq!(ringed(&app), None);
    }
    app.note_focus_key(&Key::Named(NamedKey::Shift));
    assert_eq!(ringed(&app), None);
    app.note_focus_key(&Key::Character("c".into()));
    assert_eq!(ringed(&app), Some(cancel(&app, trigger)));
}

// The ring follows the same rule for a popover inside an open modal.
#[test]
fn a_popover_in_an_open_dialog_is_ringed_by_keyboard_only() {
    fn open_dialog() -> (WgpuApp, NodeId) {
        let core = Mikui::new().child(
            Dialog::new("Edit", "Edit profile")
                .child(Popover::new("More", "Details").child(Checkbox::new())),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.rebuild_scene_from_tree();
        let dialog = {
            let core = app.core.as_ref().unwrap().borrow();
            let id = core
                .tree()
                .nodes()
                .find(|node| {
                    node.class
                        .raw()
                        .split_whitespace()
                        .any(|c| c == "dialog-trigger")
                })
                .expect("the dialog's trigger")
                .id;
            id
        };
        click(&mut app, dialog);
        let popover = {
            let core = app.core.as_ref().unwrap().borrow();
            let id = core
                .tree()
                .nodes()
                .find(
                    |node| matches!(&node.kind, NodeKind::Button(button) if button.label == "More"),
                )
                .expect("the popover's trigger")
                .id;
            id
        };
        (app, popover)
    }

    let (mut app, popover) = open_dialog();
    click(&mut app, popover);
    assert!(app.focused_node.is_some(), "the click focuses something");
    assert_eq!(ringed(&app), None, "opened by mouse");

    let (mut app, popover) = open_dialog();
    // Away from the trigger and back, so that the keyboard moved the focus.
    assert!(app.apply_tab_press(false));
    assert!(app.apply_tab_press(true));
    app.rebuild_scene_from_tree();
    assert_eq!(app.focused_node, Some(popover));
    assert_eq!(ringed(&app), Some(popover));
    for pressed in [true, false] {
        app.handle_activation_key(PhysicalKey::Code(KeyCode::Enter), "Enter", pressed, false);
    }
    app.rebuild_scene_from_tree();
    assert!(app.focused_node.is_some());
    assert_eq!(ringed(&app), app.focused_node, "opened by keyboard");
}

#[path = "app_focus_redraw_tests.rs"]
mod redraw;
