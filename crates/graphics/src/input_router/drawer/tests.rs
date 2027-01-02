use std::time::Duration;

#[cfg(winit_shell)]
use mikui_core::platform::window_event::{
    DeviceId, ElementState, MouseButton, PhysicalPosition, PhysicalSize, WindowEvent,
};
use mikui_core::{
    headless::DialogCloseReason,
    overlay::{DismissOn, Side},
};
use winit::event::DeviceEvent;

use super::*;
use crate::{
    drawer::paint_drawer,
    input_router::{RouterKey, WgpuDialogCloseRequest},
    sheet::WgpuSheet,
    CornerRadii, Scene, Size, WgpuTheme,
};

const PANEL: u32 = 1;
const TRIGGER: u32 = 2;
const FIRST: u32 = 3;
const SECOND: u32 = 4;
const OTHER: u32 = 5;
const SCALE: f64 = 2.0;

fn node(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn viewport() -> Rect {
    rect(10.0, 20.0, 400.0, 300.0)
}

fn hit(node: NodeId, rect: Rect) -> HitTestEntry {
    HitTestEntry {
        node,
        rect,
        action: None,
        disabled: false,
        corner_radii: CornerRadii::all(0.0),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    }
}

fn mount(side: Side) -> (InputRouter, WgpuDrawer, Vec<HitTestEntry>) {
    let mut router = InputRouter::new();
    let config = WgpuDrawer {
        side,
        extent: 100.0,
    };
    let panel = config.panel_rect(viewport()).unwrap();
    let hits = vec![
        hit(node(TRIGGER), rect(205.0, 145.0, 20.0, 20.0)),
        hit(
            node(FIRST),
            rect(panel.origin.x + 20.0, panel.origin.y + 20.0, 14.0, 14.0),
        ),
        hit(
            node(SECOND),
            rect(panel.origin.x + 40.0, panel.origin.y + 20.0, 14.0, 14.0),
        ),
    ];
    let opened = router
        .open_drawer(
            node(PANEL),
            DialogOpenReason::Trigger(node(TRIGGER)),
            viewport(),
            config,
            vec![node(FIRST), node(SECOND)],
            &hits,
        )
        .unwrap();
    assert_eq!(opened.focus, node(FIRST));
    (router, config, hits)
}

fn move_to(router: &mut InputRouter, point: Point, hits: &[HitTestEntry]) {
    move_at(router, point, hits, SCALE, DeviceId::dummy());
}

fn move_at(
    router: &mut InputRouter,
    point: Point,
    hits: &[HitTestEntry],
    scale: f64,
    device_id: DeviceId,
) {
    router.route(
        &WindowEvent::CursorMoved {
            device_id,
            position: PhysicalPosition::new(f64::from(point.x) * scale, f64::from(point.y) * scale),
        },
        hits,
        scale,
    );
}

fn pointer(
    router: &mut InputRouter,
    state: ElementState,
    hits: &[HitTestEntry],
) -> super::super::RouteOutcome {
    pointer_from(router, state, hits, DeviceId::dummy())
}

fn pointer_from(
    router: &mut InputRouter,
    state: ElementState,
    hits: &[HitTestEntry],
    device_id: DeviceId,
) -> super::super::RouteOutcome {
    router.route(
        &WindowEvent::MouseInput {
            device_id,
            button: MouseButton::Left,
            state,
        },
        hits,
        SCALE,
    )
}

fn key(router: &mut InputRouter, key: RouterKey, hits: &[HitTestEntry]) {
    for pressed in [true, false] {
        assert!(router
            .route_keyboard(key.clone(), pressed, false, hits)
            .routed
            .is_consumed());
        if pressed && matches!(key, RouterKey::Escape) {
            // Dismissals belong to the press event.
            return;
        }
    }
}

fn start_drag(
    router: &mut InputRouter,
    config: WgpuDrawer,
    hits: &[HitTestEntry],
    duration: Duration,
) -> Point {
    let origin = grip_center(config);
    move_to(router, origin, hits);
    assert!(pointer(router, ElementState::Pressed, hits)
        .routed
        .is_consumed());
    router
        .drawer_press
        .as_mut()
        .unwrap()
        .drag
        .as_mut()
        .unwrap()
        .start -= duration;
    origin
}

fn grip_center(config: WgpuDrawer) -> Point {
    let grip = config.grip_rect(config.panel_rect(viewport()).unwrap());
    Point::new(
        grip.origin.x + grip.size.width / 2.0,
        grip.origin.y + grip.size.height / 2.0,
    )
}

fn painted_body(router: &InputRouter) -> Rect {
    paint_drawer(
        router,
        node(PANEL),
        &mut Scene::new(Size::new(420.0, 340.0)),
        "Drawer",
        &WgpuTheme::default(),
    )
    .unwrap()
}

fn travel(side: Side, start: Point, outward: f32) -> Point {
    match side {
        Side::Top => Point::new(start.x, start.y - outward),
        Side::Bottom => Point::new(start.x, start.y + outward),
        Side::Left => Point::new(start.x - outward, start.y),
        Side::Right => Point::new(start.x + outward, start.y),
    }
}

#[test]
fn all_edges_settle_in_logical_pixels_and_move_paint_without_advancing_focus() {
    for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
        let (mut router, config, hits) = mount(side);
        let theme = WgpuTheme::default();
        let body = config.body_rect(viewport(), &theme).unwrap();
        let start = start_drag(&mut router, config, &hits, Duration::from_secs(1));
        move_to(&mut router, travel(side, start, 24.0), &hits);
        let mut scene = Scene::new(Size::new(420.0, 340.0));
        let shifted = paint_drawer(&router, node(PANEL), &mut scene, "Drawer", &theme).unwrap();
        assert_eq!(shifted.origin, travel(side, body.origin, 24.0));
        let release = pointer(&mut router, ElementState::Released, &hits);
        assert!(release.routed.is_consumed() && release.click.is_none());
        assert_eq!(router.take_drawer_dismissed(), None);
        assert_eq!(router.dialog_focus(&hits), Some(node(FIRST)));
        assert_eq!(
            paint_drawer(&router, node(PANEL), &mut scene, "Drawer", &theme),
            Some(body)
        );

        let start = start_drag(&mut router, config, &hits, Duration::from_secs(1));
        move_to(&mut router, travel(side, start, 25.0), &hits);
        let release = pointer(&mut router, ElementState::Released, &hits);
        assert!(release.routed.is_consumed() && release.click.is_none());
        assert_eq!(
            router.take_drawer_dismissed(),
            Some((
                node(PANEL),
                WgpuDrawerDismissal::Drag {
                    refocus: Some(node(TRIGGER))
                }
            ))
        );
        assert_eq!(router.take_drawer_dismissed(), None);
        assert!(paint_drawer(&router, node(PANEL), &mut scene, "Drawer", &theme).is_none());
    }
}

#[test]
fn native_scale_round_trip_cancels_paint_immediately_and_cannot_settle() {
    let (mut router, config, hits) = mount(Side::Bottom);
    let resting = painted_body(&router);
    let start = grip_center(config);
    let moved = travel(config.side, start, 40.0);
    move_to(&mut router, start, &hits);
    pointer(&mut router, ElementState::Pressed, &hits);
    move_to(&mut router, moved, &hits);
    assert_eq!(
        painted_body(&router).origin,
        travel(config.side, resting.origin, 40.0)
    );

    move_at(&mut router, moved, &hits, SCALE * 1.5, DeviceId::dummy());
    assert_eq!(painted_body(&router), resting);
    move_to(&mut router, moved, &hits);
    assert_eq!(painted_body(&router), resting);
    let release = pointer(&mut router, ElementState::Released, &hits);
    assert!(release.routed.is_consumed() && release.click.is_none());
    assert_eq!(router.take_drawer_dismissed(), None);
    assert_eq!(router.dialog_focus(&hits), Some(node(FIRST)));

    move_to(&mut router, start, &hits);
    pointer(&mut router, ElementState::Pressed, &hits);
    move_to(&mut router, moved, &hits);
    pointer(&mut router, ElementState::Released, &hits);
    assert_eq!(
        router.take_drawer_dismissed(),
        Some((
            node(PANEL),
            WgpuDrawerDismissal::Drag {
                refocus: Some(node(TRIGGER))
            }
        ))
    );
}

#[test]
fn removing_the_drag_device_cancels_paint_and_releases_ownership() {
    let (mut router, config, hits) = mount(Side::Bottom);
    let resting = painted_body(&router);
    let start = grip_center(config);
    move_to(&mut router, start, &hits);
    pointer(&mut router, ElementState::Pressed, &hits);
    move_to(&mut router, travel(config.side, start, 40.0), &hits);
    assert_ne!(painted_body(&router), resting);

    assert!(router.route_device_event(DeviceId::dummy(), &DeviceEvent::Removed));
    assert_eq!(painted_body(&router), resting);
    assert!(!pointer(&mut router, ElementState::Released, &hits)
        .routed
        .is_consumed());
    assert_eq!(router.take_drawer_dismissed(), None);
    assert_eq!(router.dialog_focus(&hits), Some(node(FIRST)));
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires an X11 display, for example xvfb-run"]
fn native_grip_only_moves_settles_and_cancels_for_its_device() {
    let owner = x11_pointer_device();
    let other = DeviceId::dummy();
    assert_ne!(owner, other);

    let (mut router, config, hits) = mount(Side::Bottom);
    let resting = painted_body(&router);
    let start = grip_center(config);
    let end = travel(config.side, start, 40.0);
    move_at(&mut router, start, &hits, SCALE, owner);
    pointer_from(&mut router, ElementState::Pressed, &hits, owner);
    move_at(&mut router, end, &hits, SCALE, other);
    assert_eq!(painted_body(&router), resting);

    move_at(&mut router, end, &hits, SCALE, owner);
    let shifted = painted_body(&router);
    assert_ne!(shifted, resting);
    move_at(&mut router, start, &hits, SCALE, other);
    router.route(&WindowEvent::CursorLeft { device_id: other }, &hits, SCALE);
    assert!(!router.route_device_event(other, &DeviceEvent::Removed));
    let release = pointer_from(&mut router, ElementState::Released, &hits, other);
    assert!(release.routed.is_consumed() && release.click.is_none());
    assert_eq!(router.take_drawer_dismissed(), None);
    assert_eq!(painted_body(&router), shifted);

    router.route(&WindowEvent::CursorLeft { device_id: owner }, &hits, SCALE);
    assert_eq!(painted_body(&router), resting);
    pointer_from(&mut router, ElementState::Released, &hits, other);
    let release = pointer_from(&mut router, ElementState::Released, &hits, owner);
    assert!(release.routed.is_consumed() && release.click.is_none());
    assert_eq!(router.take_drawer_dismissed(), None);

    move_at(&mut router, start, &hits, SCALE, owner);
    pointer_from(&mut router, ElementState::Pressed, &hits, owner);
    move_at(&mut router, end, &hits, SCALE, owner);
    pointer_from(&mut router, ElementState::Released, &hits, owner);
    assert_eq!(
        router.take_drawer_dismissed(),
        Some((
            node(PANEL),
            WgpuDrawerDismissal::Drag {
                refocus: Some(node(TRIGGER))
            }
        ))
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires an X11 display, for example xvfb-run"]
fn foreign_press_after_scale_cancellation_cannot_dismiss_drawer_backdrop() {
    let owner = x11_pointer_device();
    let other = DeviceId::dummy();
    assert_ne!(owner, other);

    let (mut router, config, hits) = mount(Side::Bottom);
    let resting = painted_body(&router);
    let start = grip_center(config);
    let end = travel(config.side, start, 40.0);
    move_at(&mut router, start, &hits, SCALE, owner);
    pointer_from(&mut router, ElementState::Pressed, &hits, owner);
    move_at(&mut router, end, &hits, SCALE, owner);
    assert_ne!(painted_body(&router), resting);

    let backdrop = Point::new(210.0, 150.0);
    move_at(&mut router, backdrop, &hits, SCALE * 1.5, owner);
    assert_eq!(painted_body(&router), resting);
    move_at(&mut router, backdrop, &hits, SCALE, other);
    for (state, device) in [
        (ElementState::Pressed, other),
        (ElementState::Released, other),
        (ElementState::Released, owner),
    ] {
        let outcome = pointer_from(&mut router, state, &hits, device);
        assert!(outcome.routed.is_consumed() && outcome.click.is_none());
        assert_eq!(router.top_modal(), Some(node(PANEL)));
        assert_eq!(router.take_drawer_dismissed(), None);
    }

    pointer_from(&mut router, ElementState::Pressed, &hits, other);
    assert!(matches!(
        router.take_drawer_dismissed(),
        Some((panel, WgpuDrawerDismissal::Modal(closed)))
            if panel == node(PANEL) && closed.refocus == Some(node(TRIGGER))
    ));
    let release = pointer_from(&mut router, ElementState::Released, &hits, other);
    assert!(release.routed.is_consumed() && release.click.is_none());
    assert_eq!(router.take_drawer_dismissed(), None);
}

#[cfg(target_os = "linux")]
pub(in crate::input_router) fn x11_pointer_device() -> DeviceId {
    static DEVICE: std::sync::OnceLock<DeviceId> = std::sync::OnceLock::new();
    *DEVICE.get_or_init(probe_x11_pointer_device)
}

#[cfg(target_os = "linux")]
fn probe_x11_pointer_device() -> DeviceId {
    use winit::{
        application::ApplicationHandler,
        event_loop::{ActiveEventLoop, EventLoop},
        platform::{
            pump_events::EventLoopExtPumpEvents,
            x11::{EventLoopBuilderExtX11, WindowAttributesExtX11},
        },
        window::{Window, WindowId},
    };

    // winit exposes only one dummy ID. Get a distinct ID from an actual X11 event.
    #[derive(Default)]
    struct Probe {
        window: Option<Window>,
        device: Option<DeviceId>,
    }

    impl ApplicationHandler for Probe {
        #[cfg(winit_shell)]
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            let attrs = Window::default_attributes()
                .with_override_redirect(true)
                .with_inner_size(winit::dpi::PhysicalSize::new(120, 100));
            self.window = Some(event_loop.create_window(attrs).unwrap());
        }

        #[cfg(winit_shell)]
        fn window_event(
            &mut self,
            _: &ActiveEventLoop,
            _: WindowId,
            event: winit::event::WindowEvent,
        ) {
            match event {
                winit::event::WindowEvent::RedrawRequested => self
                    .window
                    .as_ref()
                    .unwrap()
                    .set_cursor_position(winit::dpi::PhysicalPosition::new(20, 20))
                    .unwrap(),
                winit::event::WindowEvent::CursorMoved { device_id, .. } => {
                    self.device = Some(mikui_native::winit_events::device_id(device_id));
                }
                _ => {}
            }
        }
    }

    let mut event_loop = EventLoop::builder()
        .with_x11()
        .with_any_thread(true)
        .build()
        .unwrap();
    let mut probe = Probe::default();
    for _ in 0..20 {
        event_loop.pump_app_events(Some(Duration::from_millis(100)), &mut probe);
        if let Some(device) = probe.device {
            return device;
        }
    }
    panic!("expected an X11 cursor event");
}

#[test]
fn manual_grip_motion_and_release_still_settle_without_a_device() {
    let (mut router, config, hits) = mount(Side::Bottom);
    let resting = painted_body(&router);
    let start = grip_center(config);
    router.route_cursor_moved(f64::from(start.x) * SCALE, f64::from(start.y) * SCALE);
    assert!(router
        .route_pointer_input(true, &hits, SCALE)
        .routed
        .is_consumed());
    let end = travel(config.side, start, 40.0);
    router.route_cursor_moved(f64::from(end.x) * SCALE, f64::from(end.y) * SCALE);
    assert_ne!(painted_body(&router), resting);
    assert!(router
        .route_pointer_input(false, &hits, SCALE)
        .routed
        .is_consumed());
    assert_eq!(
        router.take_drawer_dismissed(),
        Some((
            node(PANEL),
            WgpuDrawerDismissal::Drag {
                refocus: Some(node(TRIGGER))
            }
        ))
    );
}

#[test]
fn only_fresh_grip_presses_lock_the_axis_and_ordinary_controls_still_click() {
    let (mut router, config, hits) = mount(Side::Bottom);
    for (across, outward) in [(0.0, -40.0), (12.0, 2.0)] {
        let start = start_drag(&mut router, config, &hits, Duration::from_secs(1));
        move_to(
            &mut router,
            Point::new(start.x + across, start.y + outward),
            &hits,
        );
        if across > 0.0 {
            move_to(&mut router, travel(config.side, start, 70.0), &hits);
        }
        let release = pointer(&mut router, ElementState::Released, &hits);
        assert!(release.routed.is_consumed() && release.click.is_none());
        assert_eq!(router.top_modal(), Some(node(PANEL)));
    }
    let control = hits[1].rect.origin;
    move_to(
        &mut router,
        Point::new(control.x + 5.0, control.y + 5.0),
        &hits,
    );
    pointer(&mut router, ElementState::Pressed, &hits);
    assert!(router.drawer_press.is_none());
    assert_eq!(
        pointer(&mut router, ElementState::Released, &hits)
            .click
            .unwrap()
            .node,
        node(FIRST)
    );

    let start = start_drag(&mut router, config, &hits, Duration::from_millis(1));
    move_to(&mut router, travel(config.side, start, 20.0), &hits);
    pointer(&mut router, ElementState::Released, &hits);
    assert!(matches!(
        router.take_drawer_dismissed(),
        Some((id, WgpuDrawerDismissal::Drag { .. })) if id == node(PANEL)
    ));
}

#[test]
fn live_modal_focus_and_dismissal_use_dialog_policy() {
    let (mut router, config, mut hits) = mount(Side::Right);
    key(&mut router, RouterKey::Tab, &hits);
    assert_eq!(router.dialog_focus(&hits), Some(node(SECOND)));
    assert!(router.refresh_drawer(
        node(PANEL),
        viewport(),
        vec![node(FIRST), node(SECOND)],
        &hits
    ));
    assert_eq!(router.dialog_focus(&hits), Some(node(SECOND)));
    router.route_modifiers_changed(true);
    key(&mut router, RouterKey::Tab, &hits);
    assert_eq!(router.dialog_focus(&hits), Some(node(FIRST)));
    hits[0].disabled = true;
    key(&mut router, RouterKey::Escape, &hits);
    assert_eq!(
        router.take_drawer_dismissed(),
        Some((
            node(PANEL),
            WgpuDrawerDismissal::Modal(mikui_core::headless::DialogClosed {
                reason: DialogCloseReason::Escape,
                refocus: None
            })
        ))
    );
    assert!(router
        .route_keyboard(RouterKey::Escape, false, false, &hits)
        .routed
        .is_consumed());
    assert!(router
        .open_drawer(
            node(PANEL),
            DialogOpenReason::Trigger(node(TRIGGER)),
            viewport(),
            config,
            vec![],
            &hits
        )
        .is_none());
    hits[0].disabled = false;
    router
        .open_drawer(
            node(PANEL),
            DialogOpenReason::Trigger(node(TRIGGER)),
            viewport(),
            config,
            vec![],
            &hits,
        )
        .unwrap();
    assert_eq!(router.dialog_focus(&hits), Some(node(PANEL)));
    let target = hits[0].rect.origin;
    move_to(
        &mut router,
        Point::new(target.x + 5.0, target.y + 5.0),
        &hits,
    );
    pointer(&mut router, ElementState::Pressed, &hits);
    assert_eq!(
        router.take_drawer_dismissed().unwrap().1.refocus(),
        Some(node(TRIGGER))
    );
    assert!(router.take_dialog_dismissed().is_none());
    let release = pointer(&mut router, ElementState::Released, &hits);
    assert!(release.routed.is_consumed() && release.click.is_none());
}

#[test]
fn stale_drags_cannot_resume_after_coverage_resize_focus_loss_or_reopening() {
    let (mut router, config, hits) = mount(Side::Bottom);
    for boundary in 0..7 {
        let start = start_drag(&mut router, config, &hits, Duration::from_secs(1));
        move_to(&mut router, travel(config.side, start, 40.0), &hits);
        match boundary {
            0 => {
                let mut sheet = WgpuSheet::new(node(OTHER), mikui_core::headless::Sheet::new());
                assert!(sheet.open(&mut router, viewport(), Some(node(FIRST)), vec![]));
                assert!(router.refresh_drawer(
                    node(PANEL),
                    viewport(),
                    vec![node(FIRST), node(SECOND)],
                    &hits
                ));
                assert_eq!(router.top_modal(), Some(node(OTHER)));
                sheet.close(&mut router).unwrap();
                assert_eq!(router.dialog_focus(&hits), Some(node(FIRST)));
            }
            1 => {
                router
                    .open_dialog(
                        node(OTHER),
                        DialogOpenReason::Trigger(node(FIRST)),
                        viewport(),
                        vec![],
                        &hits,
                    )
                    .unwrap();
                let life = router.dialog_generation(node(OTHER)).unwrap();
                router
                    .close_dialog(&life, WgpuDialogCloseRequest::Unmount, &hits)
                    .unwrap();
            }
            2 => {
                let life = router.dialog_generation(node(PANEL)).unwrap();
                router
                    .close_dialog(&life, WgpuDialogCloseRequest::Unmount, &hits)
                    .unwrap();
                router
                    .open_drawer(
                        node(PANEL),
                        DialogOpenReason::Trigger(node(TRIGGER)),
                        viewport(),
                        config,
                        vec![node(FIRST), node(SECOND)],
                        &hits,
                    )
                    .unwrap();
                assert!(router
                    .close_dialog(&life, WgpuDialogCloseRequest::Programmatic, &hits)
                    .is_none());
            }
            3 => {
                let size = viewport().size;
                router.route(
                    &WindowEvent::Resized(PhysicalSize::new(size.width as u32, size.height as u32)),
                    &hits,
                    SCALE,
                );
            }
            4 => {
                router.route_cursor_left();
            }
            5 => {
                router.route_focus_lost();
            }
            _ => {
                assert!(router.refresh_drawer(
                    node(PANEL),
                    rect(10.0, 20.0, 350.0, 250.0),
                    vec![node(FIRST), node(SECOND)],
                    &hits
                ));
                assert!(router.refresh_drawer(
                    node(PANEL),
                    viewport(),
                    vec![node(FIRST), node(SECOND)],
                    &hits
                ));
            }
        }
        move_to(&mut router, travel(config.side, start, 50.0), &hits);
        assert!(pointer(&mut router, ElementState::Released, &hits)
            .click
            .is_none());
        assert_eq!(router.top_modal(), Some(node(PANEL)));
        assert_eq!(router.take_drawer_dismissed(), None);
    }
}

#[test]
fn popover_outside_press_cannot_cascade_into_drawer_and_covered_unmount_preserves_top_focus() {
    let (mut router, _, hits) = mount(Side::Bottom);
    router.push_overlay_with_trigger(
        node(OTHER),
        rect(50.0, 50.0, 30.0, 30.0),
        vec![],
        DismissOn::popover(),
        node(FIRST),
    );
    move_to(&mut router, Point::new(210.0, 150.0), &hits);
    pointer(&mut router, ElementState::Pressed, &hits);
    assert_eq!(
        router.take_dismissed_for(node(OTHER)),
        Some(Some(node(FIRST)))
    );
    assert_eq!(router.top_modal(), Some(node(PANEL)));
    assert!(pointer(&mut router, ElementState::Released, &hits)
        .click
        .is_none());

    router
        .open_dialog(
            node(OTHER),
            DialogOpenReason::Trigger(node(FIRST)),
            viewport(),
            vec![],
            &hits,
        )
        .unwrap();
    let drawer = router.dialog_generation(node(PANEL)).unwrap();
    let dialog = router.dialog_generation(node(OTHER)).unwrap();
    assert!(router.remove_overlay_with_trigger(node(PANEL)).is_none());
    assert_eq!(
        router
            .close_dialog(&drawer, WgpuDialogCloseRequest::Unmount, &hits)
            .unwrap()
            .refocus,
        None
    );
    assert_eq!(router.dialog_focus(&hits), Some(node(OTHER)));
    assert_eq!(
        router
            .close_dialog(&dialog, WgpuDialogCloseRequest::Programmatic, &hits)
            .unwrap()
            .refocus,
        None
    );
}

#[test]
fn nested_drawer_close_restores_its_parent_control_and_invalid_geometry_cannot_remount() {
    let (mut router, config, hits) = mount(Side::Right);
    let drawer = router.dialog_generation(node(PANEL)).unwrap();
    router
        .close_dialog(&drawer, WgpuDialogCloseRequest::Unmount, &hits)
        .unwrap();
    router
        .open_dialog(
            node(OTHER),
            DialogOpenReason::Trigger(node(TRIGGER)),
            viewport(),
            vec![node(FIRST)],
            &hits,
        )
        .unwrap();

    let trigger = DialogOpenReason::Trigger(node(FIRST));
    let invalid = rect(0.0, 0.0, 0.0, 0.0);
    assert!(router
        .open_drawer(node(PANEL), trigger, invalid, config, vec![], &hits)
        .is_none());
    assert_eq!(router.dialog_focus(&hits), Some(node(FIRST)));

    router
        .open_drawer(
            node(PANEL),
            trigger,
            viewport(),
            config,
            vec![node(SECOND)],
            &hits,
        )
        .unwrap();
    assert!(router
        .open_drawer(node(PANEL), trigger, viewport(), config, vec![], &hits)
        .is_none());
    assert!(!router.refresh_drawer(node(PANEL), invalid, vec![], &hits));
    assert_eq!(router.dialog_focus(&hits), Some(node(SECOND)));

    let drawer = router.dialog_generation(node(PANEL)).unwrap();
    let closed = router
        .close_dialog(
            &drawer,
            WgpuDialogCloseRequest::CloseControl(node(SECOND)),
            &hits,
        )
        .unwrap();
    assert_eq!(closed.reason, DialogCloseReason::CloseControl(node(SECOND)));
    assert_eq!(closed.refocus, Some(node(FIRST)));
    assert_eq!(router.top_modal(), Some(node(OTHER)));
    assert_eq!(router.dialog_focus(&hits), Some(node(FIRST)));
}
