//! Software adapter evidence only: no physical controller or OS keyboard.
use super::*;
use host_keyboard::Reply;
use mikui_graphics::Primitive;

fn intent(app: &mut HostApp, action: NavigationIntent) {
    assert!(!app.handle_intent(action, app.tooltip_updated_at));
}

fn key(app: &mut HostApp, key: NamedKey) {
    assert!(!app.handle_host_key(
        &WinitKey::Named(key),
        PhysicalKey::Unidentified(winit::keyboard::NativeKeyCode::Unidentified),
        app.tooltip_updated_at
    ));
}

pub(super) fn enter(app: &mut HostApp) {
    app.viewport = Size::new(1280.0, 800.0);
    intent(app, NavigationIntent::Back);
    for _ in 0..CALL_SIGN_ROW {
        intent(app, NavigationIntent::Next);
    }
    intent(app, NavigationIntent::Activate);
    assert_eq!(app.hud.overlay, OverlayState::CallSign);
}

pub(super) fn scene(app: &HostApp) -> Scene {
    build_hud_scene(
        app.viewport,
        0.0,
        &app.hud,
        &app.theme,
        world_labels::cube_mvp(app.viewport, 0.0),
        &mut WorldAnchorLayout::default(),
    )
}

pub(super) fn assert_focus(app: &HostApp) -> Rect {
    assert_eq!(app.hud.overlay, OverlayState::CallSign);
    let scene = scene(app);
    let highlights: Vec<_> = scene
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::Quad(q) if q.fill == field_guide::FOCUS_FILL => Some(q.rect),
            _ => None,
        })
        .collect();
    let content = pause_panel_rect(app.viewport).inset(app.theme.glass_panel_style().padding);
    assert_eq!(highlights, [host_keyboard::focus_rect(content)]);
    for p in &scene.primitives {
        let rect = match p {
            Primitive::Quad(q) if q.fill == field_guide::FOCUS_FILL => q.rect,
            Primitive::Text(text) => text.rect,
            _ => continue,
        };
        assert!(rect.origin.x >= 0.0 && rect.origin.y >= 0.0);
        assert!(rect.width_end() <= app.viewport.width && rect.height_end() <= app.viewport.height);
    }
    assert!(scene.primitives.iter().any(
        |p| matches!(p, Primitive::Text(text) if text.content == app.hud.call_sign.display().text())
    ));
    highlights[0]
}

#[test]
fn keyboard_request_winit_tour_uses_deferred_ime_commit_and_restores_focus() {
    let mut app = HostApp::new();
    enter(&mut app);
    let original = app.hud.call_sign.value.clone();
    let target = app.hud.call_sign.target;
    let focus = assert_focus(&app);
    key(&mut app, NamedKey::Enter);
    let request = app
        .hud
        .call_sign
        .pending_id()
        .expect("activation requests host service");
    assert_eq!(
        app.hud.call_sign.value, original,
        "activation inserts no Enter"
    );
    // Repeated activation and sequential navigation cannot retarget or requeue.
    for k in [
        NamedKey::Enter,
        NamedKey::Space,
        NamedKey::ArrowDown,
        NamedKey::ArrowUp,
    ] {
        key(&mut app, k);
        assert_eq!(app.hud.call_sign.pending_id(), Some(request));
    }
    app.poll_keyboard(app.tooltip_updated_at + Duration::from_millis(499));
    assert_eq!(app.hud.call_sign.display().text(), original.text());
    assert!(!app.hud.call_sign.display().is_composing());
    app.poll_keyboard(app.tooltip_updated_at + Duration::from_millis(500));
    assert!(app.hud.call_sign.display().is_composing());
    assert_eq!(
        app.hud.call_sign.value, original,
        "preedit is transactional"
    );
    assert_eq!(assert_focus(&app), focus);
    app.resize_hud(winit::dpi::PhysicalSize::new(960, 720), 1.0);
    assert_focus(&app);
    assert_eq!(app.hud.call_sign.pending_id(), Some(request));
    app.poll_keyboard(app.tooltip_updated_at + Duration::from_millis(1000));
    app.resize_hud(winit::dpi::PhysicalSize::new(1280, 800), 1.0);
    assert_eq!(app.hud.call_sign.target, target);
    assert_eq!(app.hud.call_sign.value.text(), "Rover");
    assert!(!app.hud.call_sign.value.is_composing());
    assert_eq!(app.hud.call_sign.value.caret(), "Rover".len());
    assert!(app.hud.call_sign.pending_id().is_none());
    assert_eq!(
        app.receive_keyboard(request, Reply::Complete("duplicate".into())),
        Routed::Ignored
    );
    assert_eq!(assert_focus(&app), focus);
    key(&mut app, NamedKey::Escape);
    assert_eq!(app.hud.overlay, OverlayState::Open);
    assert!(app.hud.menu.is_selected(CALL_SIGN_ROW));
    key(&mut app, NamedKey::Enter);
    assert_eq!(app.hud.call_sign.value.text(), "Rover");
    assert_eq!(assert_focus(&app), focus);
}

#[test]
fn keyboard_cancel_and_out_of_order_replies_preserve_value_selection_and_focus() {
    let mut app = HostApp::new();
    enter(&mut app);
    app.hud.call_sign.value = mikui_core::headless::TextEditState::new("Écho猫");
    app.hud.call_sign.value.move_left(true);
    let original = app.hud.call_sign.value.clone();
    intent(&mut app, NavigationIntent::Activate);
    let old = app.hud.call_sign.pending_id().unwrap();
    assert_eq!(
        app.receive_keyboard(old, Reply::Preedit("日本".into(), Some((0, 6)))),
        Routed::Consumed
    );
    key(&mut app, NamedKey::Escape);
    assert_eq!(app.hud.call_sign.value, original);
    assert!(app.hud.call_sign.pending_id().is_none());
    let focus = assert_focus(&app);
    intent(&mut app, NavigationIntent::Activate);
    let current = app.hud.call_sign.pending_id().unwrap();
    assert_ne!(old, current);
    for reply in [
        Reply::Complete("late".into()),
        Reply::Cancel,
        Reply::Preedit("stale".into(), None),
    ] {
        assert_eq!(app.receive_keyboard(old, reply), Routed::Ignored);
        assert_eq!(app.hud.call_sign.pending_id(), Some(current));
    }
    // A provider can commit without preedit. Use the existing single-line
    // contract, including CR/LF filtering and UTF-8 selection replacement.
    assert_eq!(
        app.receive_keyboard(current, Reply::Complete("Zoë\r\n猫".into())),
        Routed::Consumed
    );
    assert_eq!(app.hud.call_sign.value.text(), "Zoë猫");
    assert_eq!(app.hud.call_sign.value.caret(), "Zoë猫".len());
    assert_eq!(assert_focus(&app), focus);
    intent(&mut app, NavigationIntent::Activate);
    let id = app.hud.call_sign.pending_id().unwrap();
    assert_eq!(app.receive_keyboard(id, Reply::Cancel), Routed::Consumed);
    assert_eq!(
        app.receive_keyboard(id, Reply::Complete("after cancel".into())),
        Routed::Ignored
    );
    assert_eq!(app.hud.call_sign.value.text(), "Zoë猫");
    assert_eq!(assert_focus(&app), focus);
}

#[test]
fn keyboard_blur_overlay_and_scope_changes_invalidate_reply_without_retargeting() {
    for loss in 0..3 {
        let mut app = HostApp::new();
        enter(&mut app);
        intent(&mut app, NavigationIntent::Activate);
        let id = app.hud.call_sign.pending_id().unwrap();
        app.receive_keyboard(id, Reply::Preedit("uncommitted".into(), None));
        match loss {
            0 => app.on_focus_lost(),
            1 => app.hud.composed.open(),
            _ => app.hud.overlay = OverlayState::Settings,
        }
        assert_eq!(
            app.receive_keyboard(id, Reply::Complete("late".into())),
            Routed::Ignored
        );
        app.poll_keyboard(app.tooltip_updated_at + Duration::from_secs(2));
        assert_eq!(app.hud.call_sign.value.text(), "Scout");
        assert!(app.hud.call_sign.pending_id().is_none());
        if loss == 1 {
            assert!(!scene(&app)
                .primitives
                .iter()
                .any(|p| matches!(p, Primitive::Quad(q) if q.fill == field_guide::FOCUS_FILL)));
            intent(&mut app, NavigationIntent::Back); // top overlay only
            assert_eq!(app.hud.overlay, OverlayState::CallSign);
        }
        app.window_focused = true;
        app.hud.overlay = OverlayState::CallSign;
        assert_focus(&app);
        assert_eq!(
            app.receive_keyboard(id, Reply::Complete("after refocus".into())),
            Routed::Ignored
        );
    }
}

#[test]
fn keyboard_dead_disabled_and_replaced_targets_reject_completion() {
    for (change, poll_first) in (0..3).flat_map(|change| [false, true].map(|poll| (change, poll))) {
        let mut app = HostApp::new();
        enter(&mut app);
        intent(&mut app, NavigationIntent::Activate);
        let id = app.hud.call_sign.pending_id().unwrap();
        match change {
            0 => app.hud.call_sign.target = None,
            1 => app.hud.call_sign.enabled = false,
            _ => {
                app.hud.call_sign.target = Some(NodeId::from_raw(901, 1));
                app.hud.call_sign.value = mikui_core::headless::TextEditState::new("New node");
            }
        }
        if poll_first {
            app.poll_keyboard(app.tooltip_updated_at + Duration::from_secs(2));
        }
        assert_eq!(
            app.receive_keyboard(id, Reply::Complete("stale target".into())),
            Routed::Ignored
        );
        assert!(app.hud.call_sign.pending_id().is_none());
        assert_eq!(
            app.hud.call_sign.value.text(),
            if change == 2 { "New node" } else { "Scout" }
        );
        if change < 2 {
            assert_eq!(app.hud.overlay, OverlayState::Open);
            assert!(app.hud.menu.is_selected(CALL_SIGN_ROW));
            assert_eq!(
                scene(&app)
                    .primitives
                    .iter()
                    .filter(
                        |p| matches!(p, Primitive::Quad(q) if q.fill == field_guide::FOCUS_FILL)
                    )
                    .count(),
                1
            );
            // Opening an unavailable field and activating cannot send a request.
            app.hud.overlay = OverlayState::CallSign;
            intent(&mut app, NavigationIntent::Activate);
            assert!(app.hud.call_sign.pending_id().is_none());
        } else {
            assert_focus(&app);
            intent(&mut app, NavigationIntent::Activate);
            let replacement = app.hud.call_sign.pending_id().unwrap();
            assert_ne!(replacement, id);
            assert_eq!(app.receive_keyboard(id, Reply::Cancel), Routed::Ignored);
            assert_eq!(
                app.receive_keyboard(replacement, Reply::Complete("replacement".into())),
                Routed::Consumed
            );
        }
    }
}

#[cfg(feature = "game")]
#[test]
fn keyboard_controller_button_and_stick_tour_requests_and_cancels_host_service() {
    let mut app = HostApp::new();
    app.viewport = Size::new(1280.0, 800.0);
    let now = app.tooltip_updated_at;
    app.handle_gamepad_button(gilrs::Button::Start, now);
    let mut stick = controller::VerticalStick::default();
    for _ in 0..CALL_SIGN_ROW {
        let action = stick.update(-0.9).unwrap();
        app.handle_intent(action, now);
        stick.update(0.0);
    }
    app.handle_gamepad_button(gilrs::Button::South, now);
    assert_focus(&app);
    app.handle_gamepad_button(gilrs::Button::South, now);
    let id = app.hud.call_sign.pending_id().unwrap();
    app.poll_keyboard(now + Duration::from_millis(500));
    app.handle_gamepad_button(gilrs::Button::East, now);
    assert_eq!(app.hud.call_sign.value.text(), "Scout");
    assert_focus(&app);
    assert_eq!(
        app.receive_keyboard(id, Reply::Complete("canceled".into())),
        Routed::Ignored
    );
    app.handle_gamepad_button(gilrs::Button::South, now);
    app.poll_keyboard(now + Duration::from_millis(500));
    app.poll_keyboard(now + Duration::from_millis(1000));
    assert_eq!(app.hud.call_sign.value.text(), "Rover");
    assert_focus(&app);
    app.handle_gamepad_button(gilrs::Button::Start, now);
    assert!(app.hud.menu.is_selected(CALL_SIGN_ROW));
}
