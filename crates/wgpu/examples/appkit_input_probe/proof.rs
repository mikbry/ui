use super::events;
use mikui_core::input::Routed;
use mikui_core::overlay::DismissOn;
use mikui_native::appkit::{AppKitInput, AppKitInputSnapshot, AppKitScrollDelta, AppKitWindow};
use mikui_runtime::NodeId;
use mikui_wgpu::input_router::appkit::{router_key_from_appkit, AppKitInputRouter};
use mikui_wgpu::input_router::{router_key_from_winit, InputRouter, RouteOutcome, RouterKey};
use mikui_wgpu::types::{CornerRadii, Point, Rect, Size};
use mikui_wgpu::walker::HitTestEntry;
use winit::dpi::PhysicalPosition;
use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

const SHIFT: usize = 1 << 17;
const COMMAND: usize = 1 << 20;

fn button(index: u32, x: f32) -> HitTestEntry {
    HitTestEntry {
        node: NodeId::from_raw(index, 0),
        rect: Rect::new(Point::new(x, 20.0), Size::new(30.0, 25.0)),
        action: None,
        disabled: false,
        corner_radii: CornerRadii::all(0.0),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
    }
}

// The reference host uses ordinary WindowEvent routing for pointer/focus,
// and the existing typed physical-key adapter for keys. No fake KeyEvent
// with private platform fields and no string-to-text interpretation.
fn check_outcome(
    actual: RouteOutcome,
    expected: RouteOutcome,
    verdict: Routed,
    click: Option<NodeId>,
) {
    assert_eq!(actual.routed, expected.routed);
    assert_eq!(
        actual.click.map(|hit| hit.node),
        expected.click.map(|hit| hit.node)
    );
    assert_eq!(actual.routed, verdict);
    assert_eq!(actual.click.map(|hit| hit.node), click);
}

fn check_window(window: &AppKitWindow) -> AppKitInputSnapshot {
    let hits = [button(1, 10.0), button(2, 60.0), button(3, 110.0)];
    let mut bridge = AppKitInputRouter::new(window);
    let mut host = InputRouter::new();
    let scale = window.content_view().metrics().scale_factor;
    let device_id = DeviceId::dummy();
    let other = AppKitWindow::new("Foreign input", [120.0; 2], [513.0, 317.0]);
    let _numbers = events::assign_numbers_if_unavailable(window, &other);
    let number = events::number(window);
    let node = hits[0].node;

    // At 513x317 this is top-left (12.5,31.25).
    // Deliberately fractional and asymmetric to catch Y/scale mistakes.
    let inside = [12.5, 285.75];
    let outside = [450.25, 17.5];
    let pointer = |bridge: &AppKitInputRouter<'_>, kind, point| {
        events::pointer(bridge, point, kind, 0, number).unwrap()
    };
    let key = |bridge: &AppKitInputRouter<'_>, code, kind, repeat, modifiers| {
        events::key(bridge, code, kind, repeat, modifiers, number).unwrap()
    };

    let first = pointer(&bridge, 5, inside);
    let AppKitInput::PointerMoved { position } = first.input() else {
        panic!("expected motion");
    };
    assert_eq!(position.logical, [12.5, 31.25]);
    assert_eq!(position.scale_factor, scale);
    assert_eq!(position.backing(), [12.5 * scale, 31.25 * scale]);
    assert!(unsafe { bridge.session().snapshot(std::ptr::null_mut()) }.is_none());

    let other_number = events::number(&other);
    assert_ne!(other_number, number);
    assert!(events::key(&bridge, 0, 10, false, 0, other_number).is_none());
    assert!(events::pointer(&bridge, inside, 1, 0, other_number).is_none());
    let mut other_bridge = AppKitInputRouter::new(&other);
    let foreign = events::pointer(&other_bridge, inside, 1, 0, other_number).unwrap();
    assert_ne!(foreign.window_id(), first.window_id());
    assert!(bridge.route(&foreign, &hits).is_none());
    assert!(other_bridge.route(&first, &hits).is_none());

    for (precise, expected) in [
        (false, AppKitScrollDelta::Lines([5.0, -3.0])),
        (true, AppKitScrollDelta::Points([5.0, -3.0])),
    ] {
        let scroll = events::scroll(&bridge, precise, number);
        assert_eq!(
            scroll.input(),
            AppKitInput::Scroll {
                position,
                delta: expected
            }
        );
        assert_eq!(
            bridge.route(&scroll, &hits).unwrap().routed,
            Routed::Ignored
        );
        assert_eq!(bridge.router().hovered_node(&hits, scale), Some(node));
    }

    let right_click = pointer(&bridge, 3, inside);
    assert!(matches!(
        right_click.input(),
        AppKitInput::PointerButton {
            button: 1,
            pressed: true,
            ..
        }
    ));
    assert_eq!(
        bridge.route(&right_click, &hits).unwrap().routed,
        Routed::Ignored
    );
    assert!(bridge.router().armed().is_none());

    // Click, drag capture outside the hit, outside miss, then cancellation.
    for (kind, point, verdict, click) in [
        (5, inside, Routed::Ignored, None),
        (1, inside, Routed::Consumed, None),
        (2, inside, Routed::Consumed, Some(node)),
        (1, inside, Routed::Consumed, None),
        (6, outside, Routed::Consumed, None),
        (2, outside, Routed::Consumed, None),
        (1, outside, Routed::Ignored, None),
        (2, outside, Routed::Ignored, None),
        (1, inside, Routed::Consumed, None),
    ] {
        let event = pointer(&bridge, kind, point);
        let [x, from_bottom] = point;
        let y = 317.0 - from_bottom;
        let movement = WindowEvent::CursorMoved {
            device_id,
            position: PhysicalPosition::new(x * scale, y * scale),
        };
        let expected = if kind == 5 || kind == 6 {
            host.route(&movement, &hits, scale)
        } else {
            host.route(&movement, &hits, scale);
            host.route(
                &WindowEvent::MouseInput {
                    device_id,
                    state: if kind == 1 {
                        ElementState::Pressed
                    } else {
                        ElementState::Released
                    },
                    button: MouseButton::Left,
                },
                &hits,
                scale,
            )
        };
        check_outcome(
            bridge.route(&event, &hits).unwrap(),
            expected,
            verdict,
            click,
        );
        assert_eq!(bridge.router().armed(), host.armed());
        assert_eq!(
            bridge.router().hovered_node(&hits, scale),
            host.hovered_node(&hits, scale)
        );
    }
    let release = pointer(&bridge, 2, inside);
    check_outcome(
        bridge.focus_lost(),
        host.route(&WindowEvent::Focused(false), &hits, scale),
        Routed::Ignored,
        None,
    );
    assert!(bridge.router().armed().is_none());
    assert!(bridge.router().hovered_node(&hits, scale).is_none());
    assert!(!bridge.router().gesture_owned());
    assert!(bridge.route(&release, &hits).is_none());
    assert!(events::pointer(&bridge, inside, 1, 0, number).is_none());
    bridge.focus_gained();
    bridge.focus_gained();
    assert!(bridge.route(&release, &hits).is_none());
    let fresh_release = pointer(&bridge, 2, inside);
    assert_eq!(fresh_release.window_id(), release.window_id());
    assert_ne!(fresh_release.session_id(), release.session_id());
    assert_eq!(
        bridge.route(&fresh_release, &hits).unwrap().routed,
        Routed::Ignored
    );

    // Host-owned A remains host-owned across focus gain; UI-owned W remains
    // consumed across blur, repeat and release. Separate codes cannot alias.
    for (code, host_code, initially_focused, verdict) in [
        (0, KeyCode::KeyA, false, Routed::Ignored),
        (13, KeyCode::KeyW, true, Routed::Consumed),
    ] {
        for router in [bridge.router_mut(), &mut host] {
            if initially_focused {
                router.focus_text(node);
            } else {
                router.blur_text();
            }
        }
        for (kind, repeat) in [(10, false), (10, true), (11, false)] {
            if repeat {
                for router in [bridge.router_mut(), &mut host] {
                    if initially_focused {
                        router.blur_text();
                    } else {
                        router.focus_text(node);
                    }
                }
            }
            let event = key(&bridge, code, kind, repeat, COMMAND);
            assert!(event.modifiers().command());
            assert_eq!(event.modifiers().bits() & COMMAND, COMMAND);
            assert_eq!(
                event.input(),
                AppKitInput::Key {
                    code,
                    pressed: kind == 10,
                    repeat
                }
            );
            check_outcome(
                bridge.route(&event, &hits).unwrap(),
                host.route_keyboard(
                    router_key_from_winit(PhysicalKey::Code(host_code)),
                    kind == 10,
                    repeat,
                    &hits,
                ),
                verdict,
                None,
            );
        }
    }
    assert_ne!(router_key_from_appkit(0), router_key_from_appkit(13));
    assert_ne!(router_key_from_appkit(13), router_key_from_appkit(u16::MAX));

    // Modifiers arrive through a real flagsChanged object and key snapshots.
    // Shift+Tab walks backwards; repeat cannot traverse a second time.
    for router in [bridge.router_mut(), &mut host] {
        router.blur_text();
        router.push_modal(
            NodeId::from_raw(4, 0),
            Rect::new(Point::new(0.0, 0.0), Size::new(160.0, 70.0)),
            hits.iter().map(|hit| hit.node).collect(),
        );
    }
    for (flags, latched_target, key_target) in [
        (SHIFT | COMMAND, hits[2].node, hits[1].node),
        (0, hits[2].node, hits[0].node),
    ] {
        let modifiers = key(&bridge, 56, 12, false, flags);
        assert_eq!(modifiers.input(), AppKitInput::ModifiersChanged);
        assert_eq!(modifiers.modifiers().shift(), flags & SHIFT != 0);
        check_outcome(
            bridge.route(&modifiers, &hits).unwrap(),
            host.route_modifiers_changed(flags & SHIFT != 0),
            Routed::Ignored,
            None,
        );
        // Observe the separately latched flags before any key snapshot can
        // refresh them. This catches a broken flagsChanged adapter itself.
        for router in [bridge.router_mut(), &mut host] {
            router.route_keyboard(RouterKey::Tab, true, false, &hits);
            assert_eq!(router.trapped_focus_node(), Some(latched_target));
            router.route_keyboard(RouterKey::Tab, false, false, &hits);
        }
        for (kind, repeat) in [(10, false), (10, true), (11, false)] {
            let event = key(&bridge, 48, kind, repeat, flags);
            check_outcome(
                bridge.route(&event, &hits).unwrap(),
                host.route_keyboard(
                    router_key_from_winit(PhysicalKey::Code(KeyCode::Tab)),
                    kind == 10,
                    repeat,
                    &hits,
                ),
                Routed::Consumed,
                None,
            );
            assert_eq!(bridge.router().trapped_focus_node(), Some(key_target));
        }
    }
    // Escape closes once and keeps its consumed repeat/up after the pop.
    for (kind, repeat) in [(10, false), (10, true), (11, false)] {
        let event = key(&bridge, 53, kind, repeat, 0);
        check_outcome(
            bridge.route(&event, &hits).unwrap(),
            host.route_keyboard(
                router_key_from_winit(PhysicalKey::Code(KeyCode::Escape)),
                kind == 10,
                repeat,
                &hits,
            ),
            Routed::Consumed,
            None,
        );
        assert!(bridge.router().top_modal().is_none());
    }

    // A held key cannot inherit ownership or retrigger a modal after a
    // focus transition, even if AppKit produces a new repeat in that session.
    bridge.router_mut().focus_text(node);
    let held = key(&bridge, 13, 10, false, SHIFT);
    assert_eq!(bridge.route(&held, &hits).unwrap().routed, Routed::Consumed);
    let queued_release = key(&bridge, 13, 11, false, 0);
    let popover = NodeId::from_raw(5, 0);
    bridge.router_mut().push_overlay(
        popover,
        Rect::new(Point::new(0.0, 0.0), Size::new(160.0, 70.0)),
        vec![node],
        DismissOn::popover(),
    );
    bridge.focus_lost();
    bridge.focus_lost();
    assert_eq!(
        bridge.router_mut().take_dismissed().map(|(node, _)| node),
        Some(popover)
    );
    assert!(!bridge.router().is_text_focused());
    bridge.focus_gained();
    assert!(bridge.route(&queued_release, &hits).is_none());
    let fresh_release = key(&bridge, 13, 11, false, 0);
    assert_eq!(
        bridge.route(&fresh_release, &hits).unwrap().routed,
        Routed::Ignored
    );

    bridge.router_mut().push_modal(
        NodeId::from_raw(4, 0),
        Rect::new(Point::new(0.0, 0.0), Size::new(160.0, 70.0)),
        hits.iter().map(|hit| hit.node).collect(),
    );
    let repeat = key(&bridge, 53, 10, true, 0);
    assert_eq!(
        bridge.route(&repeat, &hits).unwrap().routed,
        Routed::Ignored
    );
    assert!(bridge.router().top_modal().is_some());

    // Capture freezes geometry, even if the native event and its pool are
    // already gone and the window resizes before delivery.
    let queued = pointer(&bridge, 5, inside);
    window.set_content_size([400.0, 240.0]);
    let next = pointer(&bridge, 5, inside);
    assert!(
        matches!(queued.input(), AppKitInput::PointerMoved { position } if position.logical == [12.5, 31.25])
    );
    assert!(
        matches!(next.input(), AppKitInput::PointerMoved { position } if position.logical == [12.5, -45.75])
    );
    drop(bridge);

    let mut replacement = AppKitInputRouter::new(window);
    assert!(replacement.route(&queued, &hits).is_none());
    let captured = pointer(&replacement, 5, inside);
    assert_eq!(captured.window_id(), queued.window_id());
    assert_ne!(captured.session_id(), queued.session_id());
    assert!(replacement.route(&captured, &hits).is_some());
    window.close();
    replacement.focus_gained();
    assert!(replacement.route(&captured, &hits).is_none());
    assert!(events::pointer(&replacement, inside, 5, 0, number).is_none());
    captured
}

pub(super) fn run() {
    let mut previous = Vec::new();
    for _ in 0..3 {
        let window = AppKitWindow::new("Owned input fixture", [120.0; 2], [513.0, 317.0]);
        let mut router = AppKitInputRouter::new(&window);
        for snapshot in &previous {
            assert!(router.route(snapshot, &[]).is_none());
        }
        drop(router);
        previous.push(check_window(&window));
    }
    println!(
        "appkit_input_probe: native pointer, scroll, key, modifiers and session checks passed"
    );
}
