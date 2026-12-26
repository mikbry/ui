//! A key that only turns the focus ring on has to ask for a frame: the focus
//! does not move, so nothing else does.

use super::*;

/// An open Alert Dialog whose Cancel button the pointer focused, so it shows
/// no ring, with no frame left to draw.
fn focused_by_pointer() -> (WgpuApp, NodeId) {
    let (mut app, trigger) = fixture();
    click(&mut app, trigger);
    let cancel = cancel(&app, trigger);
    assert_eq!(app.focused_node, Some(cancel));
    assert_eq!(ringed(&app), None);
    app.take_scheduled_redraw(std::time::Instant::now());
    assert!(!app.take_scheduled_redraw(std::time::Instant::now()));
    (app, cancel)
}

/// The steps of the window's `KeyboardInput` arm for a pressed key that no
/// control takes. A real `KeyEvent` cannot be made outside winit.
#[cfg(winit_shell)]
#[test]
fn a_key_that_only_reveals_the_ring_asks_the_window_for_a_frame() {
    use crate::platform::{Key, KeyCode, NamedKey, PhysicalKey};
    let (mut app, cancel) = focused_by_pointer();
    let logical = Key::Named(NamedKey::F1);
    let key = PhysicalKey::Code(KeyCode::F1);

    app.note_focus_key(&logical);
    let changed = app.apply_sidebar_shortcut(&logical, false, false)
        || app.route_anchored_key(key, None, false)
        || app.route_activation_key(key, true, false, false).is_some()
        || app.try_clipboard_shortcut(&logical).is_some()
        || app.apply_focused_input_otp_key(key, None)
        || app.apply_focused_command_logical_key(key, Some(&logical), None, false)
        || app.apply_focused_context_menu_key(key, false)
        || app.apply_focused_alert_dialog_key(key)
        || app.combobox_key(key, false, false)
        || app.apply_navigation_key(key)
        || app.apply_focused_disclosure_key(key, false)
        || app.apply_focused_text_field_logical_key(key, Some(&logical), None)
        || app.apply_focused_textarea_logical_key(key, Some(&logical), None)
        || app.apply_slider_key(key)
        || app.apply_focused_view_input_key(key, false)
        || app.apply_custom_control_key_down(key, false)
        || app.apply_key_to_scroll_area(key);

    assert!(
        !changed,
        "no handler takes the key, so the arm asks for nothing"
    );
    assert_eq!(ringed(&app), Some(cancel), "the key turns the ring on");
    assert!(
        app.take_scheduled_redraw(std::time::Instant::now()),
        "the ring is visible in the state, but no frame was asked for"
    );

    app.note_focus_key(&logical);
    assert!(
        !app.take_scheduled_redraw(std::time::Instant::now()),
        "the ring was already visible, so nothing is left to draw"
    );
}

/// The control: Tab, which moves the focus, asks for its frame by returning
/// that something changed.
#[test]
fn a_key_that_moves_the_focus_reports_a_change() {
    let (mut app, cancel) = focused_by_pointer();
    assert!(app.apply_tab_press(false));
    assert_ne!(app.focused_node, Some(cancel));
}
