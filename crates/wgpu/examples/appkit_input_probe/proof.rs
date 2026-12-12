use super::appkit::{self, Input, Point as NativePoint, Window};
use mikui_core::input::Routed;
use mikui_runtime::NodeId;
use mikui_wgpu::input_router::{router_key_from_winit, InputRouter, RouteOutcome, RouterKey};
use mikui_wgpu::types::{CornerRadii, Point, Rect, Size};
use mikui_wgpu::walker::HitTestEntry;
use winit::dpi::PhysicalPosition;
use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

const SHIFT: usize = 1 << 17;
const COMMAND: usize = 1 << 20;

// AppKit virtual key codes identify physical keys, never characters. The
// router only distinguishes Escape/Tab; keep every other code distinct.
fn physical_key(code: u16) -> RouterKey {
    match code {
        53 => RouterKey::Escape,
        48 => RouterKey::Tab,
        other => RouterKey::Other(format!("appkit:{other}")),
    }
}

#[derive(Clone)]
enum Event {
    Native(Input),
    FocusLost, // Explicit synthetic lifecycle transition, not an OS notification.
}

struct Bridge {
    window_number: isize,
    router: Option<InputRouter>,
}

impl Bridge {
    fn new(window_number: isize) -> Self {
        Self {
            window_number,
            router: Some(InputRouter::new()),
        }
    }

    fn route(
        &mut self,
        window: &Window<'_>,
        event: &Event,
        hits: &[HitTestEntry],
    ) -> Option<RouteOutcome> {
        if window.number() != self.window_number {
            return None;
        }
        let router = self.router.as_mut()?;
        Some(match event {
            Event::FocusLost => router.route_focus_lost(),
            Event::Native(input) => match input {
                Input::Key {
                    code,
                    down,
                    repeat,
                    modifiers,
                } => {
                    router.route_modifiers_changed(modifiers & SHIFT != 0);
                    router.route_keyboard(physical_key(*code), *down, *repeat, hits)
                }
                Input::Pointer {
                    position,
                    down,
                    modifiers,
                } => {
                    router.route_modifiers_changed(modifiers & SHIFT != 0);
                    let (x, y) = window.logical_position(*position);
                    let scale = window.scale();
                    router.route_cursor_moved(x * scale, y * scale);
                    router.route_pointer_input(*down, hits, scale)
                }
                Input::Motion {
                    position,
                    modifiers,
                } => {
                    router.route_modifiers_changed(modifiers & SHIFT != 0);
                    let (x, y) = window.logical_position(*position);
                    let scale = window.scale();
                    router.route_cursor_moved(x * scale, y * scale)
                }
                Input::Modifiers { modifiers } => {
                    router.route_modifiers_changed(modifiers & SHIFT != 0)
                }
            },
        })
    }

    fn dispose(&mut self) {
        if let Some(mut router) = self.router.take() {
            router.route_focus_lost();
            // Drop all press ownership, modal/focus and modifier state with
            // this attachment. A queued snapshot must not reach a new router.
        }
    }
}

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

fn check_window(window: &Window<'_>) -> Bridge {
    let hits = [button(1, 10.0), button(2, 60.0), button(3, 110.0)];
    let mut bridge = Bridge::new(window.number());
    let mut host = InputRouter::new();
    let scale = window.scale();
    let device_id = DeviceId::dummy();
    let number = window.number();
    let node = hits[0].node;

    // At the final fixture size 513x317, this is top-left (12.5,31.25).
    // Deliberately fractional and asymmetric to catch Y/scale mistakes.
    let inside = NativePoint { x: 12.5, y: 285.75 };
    assert_eq!(window.logical_position(inside), (12.5, 31.25));
    let outside = NativePoint { x: 450.25, y: 17.5 };
    let pointer =
        |kind, point| Event::Native(window.pointer_input(point, kind, 0, number).unwrap());
    let key = |code, kind, repeat, modifiers| {
        Event::Native(
            window
                .key_input(code, kind, repeat, modifiers, number)
                .unwrap(),
        )
    };

    // Nil/foreign events are rejected by the shared decoder, before routing.
    assert!(window.key_input(0, 10, false, 0, number + 1).is_none());
    assert!(window.pointer_input(inside, 1, 0, number + 1).is_none());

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
        let event = pointer(kind, point);
        let (x, y) = window.logical_position(point);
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
            bridge.route(window, &event, &hits).unwrap(),
            expected,
            verdict,
            click,
        );
        assert_eq!(bridge.router.as_ref().unwrap().armed(), host.armed());
        assert_eq!(
            bridge.router.as_ref().unwrap().hovered_node(&hits, scale),
            host.hovered_node(&hits, scale)
        );
    }
    check_outcome(
        bridge.route(window, &Event::FocusLost, &hits).unwrap(),
        host.route(&WindowEvent::Focused(false), &hits, scale),
        Routed::Ignored,
        None,
    );
    assert!(bridge.router.as_ref().unwrap().armed().is_none());
    assert!(!bridge.router.as_ref().unwrap().gesture_owned());
    let release = pointer(2, inside);
    host.route_cursor_moved(12.5 * scale, 31.25 * scale);
    check_outcome(
        bridge.route(window, &release, &hits).unwrap(),
        host.route_pointer_input(false, &hits, scale),
        Routed::Ignored,
        None,
    );

    // Host-owned A remains host-owned across focus gain; UI-owned W remains
    // consumed across blur, repeat and release. Separate codes cannot alias.
    for (code, host_code, initially_focused, verdict) in [
        (0, KeyCode::KeyA, false, Routed::Ignored),
        (13, KeyCode::KeyW, true, Routed::Consumed),
    ] {
        for router in [bridge.router.as_mut().unwrap(), &mut host] {
            if initially_focused {
                router.focus_text(node);
            } else {
                router.blur_text();
            }
        }
        for (kind, repeat) in [(10, false), (10, true), (11, false)] {
            if repeat {
                for router in [bridge.router.as_mut().unwrap(), &mut host] {
                    if initially_focused {
                        router.blur_text();
                    } else {
                        router.focus_text(node);
                    }
                }
            }
            check_outcome(
                bridge
                    .route(window, &key(code, kind, repeat, COMMAND), &hits)
                    .unwrap(),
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
    assert_ne!(physical_key(0), physical_key(13));
    assert_ne!(physical_key(13), physical_key(u16::MAX));

    // Modifiers arrive through a real flagsChanged object and key snapshots.
    // Shift+Tab walks backwards; repeat cannot traverse a second time.
    for router in [bridge.router.as_mut().unwrap(), &mut host] {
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
        let modifiers = key(56, 12, false, flags);
        check_outcome(
            bridge.route(window, &modifiers, &hits).unwrap(),
            host.route_modifiers_changed(flags & SHIFT != 0),
            Routed::Ignored,
            None,
        );
        // Observe the separately latched flags before any key snapshot can
        // refresh them. This catches a broken flagsChanged adapter itself.
        for router in [bridge.router.as_mut().unwrap(), &mut host] {
            router.route_keyboard(RouterKey::Tab, true, false, &hits);
            assert_eq!(router.trapped_focus_node(), Some(latched_target));
            router.route_keyboard(RouterKey::Tab, false, false, &hits);
        }
        for (kind, repeat) in [(10, false), (10, true), (11, false)] {
            check_outcome(
                bridge
                    .route(window, &key(48, kind, repeat, flags), &hits)
                    .unwrap(),
                host.route_keyboard(
                    router_key_from_winit(PhysicalKey::Code(KeyCode::Tab)),
                    kind == 10,
                    repeat,
                    &hits,
                ),
                Routed::Consumed,
                None,
            );
            assert_eq!(
                bridge.router.as_ref().unwrap().trapped_focus_node(),
                Some(key_target)
            );
        }
    }
    // Escape closes once and keeps its consumed repeat/up after the pop.
    for (kind, repeat) in [(10, false), (10, true), (11, false)] {
        check_outcome(
            bridge
                .route(window, &key(53, kind, repeat, 0), &hits)
                .unwrap(),
            host.route_keyboard(
                router_key_from_winit(PhysicalKey::Code(KeyCode::Escape)),
                kind == 10,
                repeat,
                &hits,
            ),
            Routed::Consumed,
            None,
        );
        assert!(bridge.router.as_ref().unwrap().top_modal().is_none());
    }

    // Normal focus-loss semantics preserve key press ownership and text
    // focus; cancellation is for the pointer. Disposal ends the whole router.
    bridge.router.as_mut().unwrap().focus_text(node);
    host.focus_text(node);
    for event in [
        key(13, 10, false, SHIFT),
        Event::FocusLost,
        key(13, 10, true, SHIFT),
        key(13, 11, false, 0),
    ] {
        let expected = match &event {
            Event::FocusLost => host.route_focus_lost(),
            Event::Native(Input::Key { down, repeat, .. }) => host.route_keyboard(
                router_key_from_winit(PhysicalKey::Code(KeyCode::KeyW)),
                *down,
                *repeat,
                &hits,
            ),
            _ => unreachable!(),
        };
        let verdict = if matches!(event, Event::FocusLost) {
            Routed::Ignored
        } else {
            Routed::Consumed
        };
        check_outcome(
            bridge.route(window, &event, &hits).unwrap(),
            expected,
            verdict,
            None,
        );
    }
    bridge.route(window, &pointer(1, inside), &hits).unwrap();
    bridge
        .route(window, &key(0, 10, false, SHIFT), &hits)
        .unwrap();
    assert!(bridge.router.as_ref().unwrap().gesture_owned());
    let queued = [pointer(2, inside), key(0, 11, false, 0), Event::FocusLost];
    bridge.dispose();
    bridge.dispose();
    for event in queued {
        assert!(bridge.route(window, &event, &hits).is_none());
    }
    println!("appkit_input_probe: window={number} scale={scale} native-object pointer/key/modifiers + synthetic focus/disposal passed; no events dispatched");
    bridge
}

pub(super) fn run() {
    let mut disposed = Vec::new();
    appkit::run_with_input(false, |window| {
        for old in &mut disposed {
            // Closed attachments reject even when a fresh owned window exists.
            let old: &mut Bridge = old;
            assert!(old.route(window, &Event::FocusLost, &[]).is_none());
        }
        disposed.push(check_window(window));
    });
    assert_eq!(disposed.len(), 3);
    assert!(disposed.iter().all(|bridge| bridge.router.is_none()));
    println!("appkit_input_probe: three owned windows destroyed; disposed routers retain no state");
}
