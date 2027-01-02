use crate::platform::{KeyCode, PhysicalKey};
use mikui_core::components::{AlertDialog, LowerToTree, Mikui, TextField, ToastViewport};
use mikui_core::headless::toast::ToastTarget;
#[cfg(winit_shell)]
use mikui_core::platform::window_event::ElementState::{Pressed, Released};

use super::*;
use crate::{render::RenderOutcome, Primitive, Rect, WgpuRendererRegistry};

fn escape(app: &mut WgpuApp) {
    let code = PhysicalKey::Code(KeyCode::Escape);
    assert_eq!(app.route_overlay_key(code, true, false, false), Some(true));
    assert_eq!(
        app.route_overlay_key(code, false, false, false),
        Some(false)
    );
}

fn mount(core: &mut Mikui) -> NodeId {
    let registry = core.registry().clone();
    let tree = core.tree_mut();
    ToastViewport::default()
        .lower_to_tree(tree, tree.root(), &registry)
        .unwrap()
}

fn fixture() -> (WgpuApp, NodeId, NodeId) {
    let mut core = Mikui::new().child(TextField::new("Draft"));
    let field = core.tree().get(core.tree().root()).unwrap().children[0];
    let id = mount(&mut core);
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    rebuild_and_present(&mut app);
    (app, id, field)
}

fn present(app: &mut WgpuApp) {
    app.handle_render_outcome_for_redraw(RenderOutcome::Drawn);
}

fn rebuild_and_present(app: &mut WgpuApp) {
    assert!(app.update_frame());
    present(app);
}

fn rect(app: &WgpuApp, mount: NodeId, target: ToastTarget) -> Rect {
    app.toast_stack(mount)
        .unwrap()
        .layout()
        .hit_regions
        .iter()
        .find(|hit| hit.target == target)
        .unwrap()
        .rect
}

fn pointer(app: &mut WgpuApp, point: Point, state: ElementState) -> bool {
    let scale = app.cursor_scale_factor();
    app.pointer
        .update_cursor_raw(f64::from(point.x) * scale, f64::from(point.y) * scale);
    app.route_toast(&WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        button: MouseButton::Left,
        state,
    })
}

#[cfg(winit_shell)]
fn touch(app: &WgpuApp, id: u64, phase: TouchPhase, point: Point) -> WindowEvent {
    let scale = app.cursor_scale_factor();
    WindowEvent::Touch(Touch {
        device_id: DeviceId::dummy(),
        phase,
        location: crate::platform::PhysicalPosition::new(
            f64::from(point.x) * scale,
            f64::from(point.y) * scale,
        ),
        force: None,
        id,
    })
}

fn click(app: &mut WgpuApp, mount: NodeId, target: ToastTarget) {
    let point = rect(app, mount, target).center();
    assert!(pointer(app, point, Pressed));
    assert!(pointer(app, point, Released));
    rebuild_and_present(app);
}

#[test]
fn retained_toast_uses_live_placement_and_preserves_focus_for_all_actions() {
    let (mut app, mount, field) = fixture();
    let core = app.core().unwrap().clone();
    app.set_ui_scale(1.5);
    app.set_surface_size(900, 600, 1.0);
    app.handle_text_field_focus_click(Some(field));
    app.set_focused_node(Some(field));
    let order = app.focus_order();
    assert!(app
        .push_toast(field, ToastVariant::Info, "invalid", None)
        .is_none());
    let id = app
        .push_toast(mount, ToastVariant::Info, "Saved", None)
        .unwrap();
    rebuild_and_present(&mut app);
    assert!(!app.update_frame());
    assert_eq!(app.focus_order(), order);
    assert!(!app.hit_test_entries().iter().any(|hit| hit.node == mount));
    let body = ToastTarget::MarkRead(id);
    assert_eq!(rect(&app, mount, body).origin.y, 12.0);
    assert_eq!(rect(&app, mount, body).width_end(), 588.0);
    core.borrow_mut()
        .tree_mut()
        .set_custom_props(mount, &serde_json::json!({"placement":"bottom-right"}));
    rebuild_and_present(&mut app);
    let full = rect(&app, mount, body);
    assert_eq!(full.height_end(), 388.0);
    assert!(pointer(&mut app, full.center(), Pressed));
    escape(&mut app);
    assert!(pointer(&mut app, full.center(), Released));
    assert!(!app.toast_stack(mount).unwrap().stack().active()[0].read);
    click(&mut app, mount, body);
    assert!(app.toast_stack(mount).unwrap().stack().active()[0].read);
    click(&mut app, mount, ToastTarget::ToggleMinimise(id));
    assert!(rect(&app, mount, body).size.height < full.size.height);
    click(&mut app, mount, ToastTarget::ToggleMinimise(id));
    assert_eq!(rect(&app, mount, body), full);
    let dismiss = app
        .toast_stack(mount)
        .unwrap()
        .action(ToastTarget::Dismiss(id));
    click(&mut app, mount, ToastTarget::Dismiss(id));
    assert_eq!(app.focused_node, Some(field));
    assert_eq!(core.borrow().tree().focused_text_field(), Some(field));
    assert!(!app.apply_toast(dismiss));
    assert!(!app.update_frame());
    assert!(!pointer(&mut app, full.center(), Pressed));
}

#[test]
fn retained_toast_deadlines_merge_with_blink_then_go_idle() {
    let (mut app, mount, field) = fixture();
    let later = Instant::now() + Duration::from_secs(60);
    let sooner = later - Duration::from_secs(30);
    let first = app
        .push_toast(mount, ToastVariant::Info, "First", Some(later))
        .unwrap();
    let second = app
        .push_toast(mount, ToastVariant::Info, "Second", Some(sooner))
        .unwrap();
    rebuild_and_present(&mut app);
    assert_eq!(app.on_about_to_wait_tick(), Some(sooner));
    app.handle_text_field_focus_click(Some(field));
    assert!(app.on_about_to_wait_tick().unwrap() < sooner);
    app.blur_focused_text_field();
    assert!(app.apply_toast(
        app.toast_stack(mount)
            .unwrap()
            .action(ToastTarget::Dismiss(second))
    ));
    assert_eq!(app.on_about_to_wait_tick(), Some(later));
    let due = app
        .push_toast(mount, ToastVariant::Success, "Due", Some(Instant::now()))
        .unwrap();
    assert_eq!(app.on_about_to_wait_tick(), Some(later));
    assert_eq!(app.toast_stack(mount).unwrap().stack().history()[0].id, due);
    assert!(!app.update_frame());
    assert!(app.apply_toast(
        app.toast_stack(mount)
            .unwrap()
            .action(ToastTarget::Dismiss(first))
    ));
    rebuild_and_present(&mut app);
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert!(!app.redraw_requested);
}

#[test]
fn retained_toast_removal_and_tree_replacement_drop_timers_and_capture() {
    let (mut app, id, _) = fixture();
    let core = app.core().unwrap().clone();
    let later = Instant::now() + Duration::from_secs(120);
    let old = app
        .push_toast(id, ToastVariant::Info, "Old", Some(later))
        .unwrap();
    rebuild_and_present(&mut app);
    let queued = app
        .toast_stack(id)
        .unwrap()
        .action(ToastTarget::Dismiss(old));
    let point = rect(&app, id, ToastTarget::Dismiss(old)).center();
    assert!(pointer(&mut app, point, Pressed));
    let mut next = Mikui::new().child(TextField::new("Another draft"));
    assert_eq!(mount(&mut next), id);
    *core.borrow_mut() = next;
    assert!(app.toast_stack(id).is_none());
    assert_eq!(
        app.push_toast(id, ToastVariant::Info, "New", None),
        Some(old)
    );
    assert!(pointer(&mut app, point, Released));
    assert_eq!(app.toast_stack(id).unwrap().stack().active().len(), 1);
    assert_eq!(app.on_about_to_wait_tick(), None);
    app.push_toast(id, ToastVariant::Info, "Timed", Some(later));
    rebuild_and_present(&mut app);
    assert!(pointer(&mut app, point, Pressed));
    core.borrow_mut().tree_mut().remove_node(id).unwrap();
    let replacement = mount(&mut core.borrow_mut());
    assert_eq!(id.index(), replacement.index());
    assert_ne!(id, replacement);
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert!(app.toasts.stacks.is_empty());
    assert!(pointer(&mut app, point, Released));
    assert!(pointer(&mut app, point, Pressed));
    present(&mut app);
    assert!(pointer(&mut app, point, Released));
    assert!(!pointer(&mut app, point, Pressed));
    assert!(!app.apply_toast(queued));
    assert!(!app
        .scene()
        .primitives
        .iter()
        .any(|p| matches!(p, Primitive::Text(t) if t.content == "New" || t.content == "Timed")));
}

#[test]
fn retained_toast_obeys_modal_capture_and_visibility() {
    let (mut app, mount, field) = fixture();
    let core = app.core().unwrap().clone();
    let trigger = {
        let mut core = core.borrow_mut();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let wrapper = AlertDialog::new("Delete")
            .lower_to_tree(tree, tree.root(), &registry)
            .unwrap();
        tree.get(wrapper).unwrap().children[0]
    };
    let id = app
        .push_toast(mount, ToastVariant::Info, "Notice", None)
        .unwrap();
    rebuild_and_present(&mut app);
    let point = rect(&app, mount, ToastTarget::Dismiss(id)).center();
    app.text_field_click_gesture = Some(field);
    assert!(!pointer(&mut app, point, Released));
    app.text_field_click_gesture = None;
    assert!(pointer(&mut app, point, Pressed));
    assert!(app.open_alert_dialog_if_trigger(trigger));
    // Escape before any rebuild must still dismiss the newly live modal.
    escape(&mut app);
    assert!(alert_dialog::open_trigger_ids(core.borrow().tree()).is_empty());
    assert_eq!(app.focused_node, Some(trigger));
    assert!(pointer(&mut app, point, Released));
    assert_eq!(app.toast_stack(mount).unwrap().stack().active().len(), 1);

    assert!(pointer(&mut app, point, Pressed));
    assert!(app.open_alert_dialog_if_trigger(trigger));
    let focus = app.focused_node;
    assert!(pointer(&mut app, point, Released));
    assert_eq!(app.focused_node, focus);
    assert!(app
        .toast_stack(mount)
        .unwrap()
        .layout()
        .hit_regions
        .is_empty());
    assert!(!pointer(&mut app, point, Pressed));
    escape(&mut app);
    rebuild_and_present(&mut app);

    assert!(pointer(&mut app, point, Pressed));
    core.borrow_mut()
        .tree_mut()
        .set_class(mount, "hidden")
        .unwrap();
    rebuild_and_present(&mut app);
    assert!(app
        .toast_stack(mount)
        .unwrap()
        .layout()
        .hit_regions
        .is_empty());
    core.borrow_mut().tree_mut().set_class(mount, "").unwrap();
    rebuild_and_present(&mut app);
    assert!(pointer(&mut app, point, Released));
    assert!(pointer(&mut app, point, Pressed));
    app.route_toast(&WindowEvent::Focused(false));
    assert!(pointer(&mut app, point, Released));
    assert_eq!(app.toast_stack(mount).unwrap().stack().active().len(), 1);
}

#[test]
fn retained_toast_hits_only_the_top_owner_and_never_retargets_expired_presses() {
    let (mut app, first, field) = fixture();
    let second = mount(&mut app.core().unwrap().borrow_mut());
    let id = app
        .push_toast(first, ToastVariant::Info, "Under", None)
        .unwrap();
    let later = Instant::now() + Duration::from_secs(30);
    assert_eq!(
        app.push_toast(second, ToastVariant::Info, "Over", Some(later)),
        Some(id)
    );
    app.handle_text_field_focus_click(Some(field));
    rebuild_and_present(&mut app);
    let body = ToastTarget::MarkRead(id);
    assert_eq!(rect(&app, first, body), rect(&app, second, body));
    click(&mut app, second, body);
    assert!(!app.toast_stack(first).unwrap().stack().active()[0].read);
    assert!(app.toast_stack(second).unwrap().stack().active()[0].read);
    let point = rect(&app, second, ToastTarget::Dismiss(id)).center();
    assert!(pointer(&mut app, point, Pressed));
    assert!(app.refresh_toasts(later));
    assert!(pointer(&mut app, point, Released));
    assert_eq!(app.toast_stack(first).unwrap().stack().active().len(), 1);
    assert_eq!(app.toast_stack(second).unwrap().stack().history()[0].id, id);
    assert_eq!(
        app.core().unwrap().borrow().tree().focused_text_field(),
        Some(field)
    );
    // The top owner has expired but its frame still hides the lower row.
    assert!(pointer(&mut app, point, Pressed));
    present(&mut app);
    assert!(pointer(&mut app, point, Released));
    assert_eq!(app.toast_stack(first).unwrap().stack().active().len(), 1);
    click(&mut app, first, ToastTarget::Dismiss(id));
}

#[test]
fn retained_toast_masks_a_covered_page_button_but_keeps_existing_drags() {
    use mikui_core::components::Button;
    let mut core = Mikui::new().child(Button::new("Page").class("w-64 h-16").on_press(|| {}));
    let mount = mount(&mut core);
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(320, 200, 1.0);
    rebuild_and_present(&mut app);
    let button = app.hit_test_entries()[0].node;
    let point = app.hit_test_entries()[0].rect.center();
    assert!(!pointer(&mut app, point, Pressed));
    app.handle_mouse_press(point, Instant::now());
    assert_eq!(app.pointer.armed(), Some(button));
    app.push_toast(mount, ToastVariant::Success, "New", None);
    rebuild_and_present(&mut app);
    assert!(pointer(&mut app, point, Released));
    assert_eq!(app.pointer.armed(), None);
    assert_eq!(app.hovered_node, None);
    app.slider_drag = Some((button, 0.0));
    assert!(!pointer(&mut app, point, Released));
    assert_eq!(app.slider_drag, Some((button, 0.0)));
    app.slider_drag = None;
    assert!(pointer(&mut app, point, Pressed));
    app.set_surface_size(325, 210, 1.0);
    assert!(pointer(&mut app, point, Released));
    assert!(!app.toast_stack(mount).unwrap().stack().active()[0].read);
}

#[test]
fn retained_toast_expiry_masks_the_page_until_a_successful_replacement() {
    use mikui_core::components::Button;

    let mut core = Mikui::new().child(Button::new("Page").class("w-64 h-16").on_press(|| {}));
    let mount = mount(&mut core);
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(320, 200, 1.0);
    let deadline = Instant::now() + Duration::from_secs(60);
    let id = app
        .push_toast(mount, ToastVariant::Info, "Timed", Some(deadline))
        .unwrap();
    assert!(app.update_frame());
    let button = app.hit_test_entries()[0].node;
    let point = app.hit_test_entries()[0].rect.center();
    assert!(rect_contains(
        rect(&app, mount, ToastTarget::MarkRead(id)),
        point
    ));
    app.handle_render_outcome_for_redraw(RenderOutcome::Skipped);
    assert!(!pointer(&mut app, point, Pressed));
    present(&mut app);
    assert_eq!(app.on_about_to_wait_tick(), Some(deadline));
    assert!(app.refresh_toasts(deadline));
    assert!(app.update_frame());
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert!(!app.update_frame());
    for outcome in [RenderOutcome::Skipped, RenderOutcome::NeedsReconfigure] {
        app.handle_render_outcome_for_redraw(outcome);
        assert!(pointer(&mut app, point, Pressed));
        assert!(pointer(&mut app, point, Released));
        assert_eq!(app.page_hover(1.0), None);
        assert!(app.pointer.armed().is_none());
    }
    assert!(pointer(&mut app, point, Pressed));
    present(&mut app);
    assert!(pointer(&mut app, point, Released));
    assert_eq!(app.page_hover(1.0), Some(button));
    assert!(!pointer(&mut app, point, Pressed));
    app.handle_mouse_press(point, Instant::now());
    assert_eq!(app.pointer.armed(), Some(button));
}

#[test]
fn retained_toast_last_expiry_retries_skips_without_polling() {
    let (mut app, mount, _) = fixture();
    let deadline = Instant::now() + Duration::from_secs(60);
    let id = app
        .push_toast(mount, ToastVariant::Info, "Timed", Some(deadline))
        .unwrap();
    rebuild_and_present(&mut app);
    let point = rect(&app, mount, ToastTarget::Dismiss(id)).center();
    assert_eq!(app.on_about_to_wait_tick(), Some(deadline));
    assert!(app.refresh_toasts(deadline));
    assert!(app.update_frame());
    assert!(app.toasts.deadline().is_none());
    for _ in 0..3 {
        let before = Instant::now();
        assert!(!app.handle_render_outcome_for_redraw(RenderOutcome::Skipped));
        let wake = app
            .on_about_to_wait_tick()
            .expect("retry with no live rows");
        assert!(wake > before);
        assert!(!app.take_scheduled_redraw(before));
        assert!(app.route_toast(&touch(&app, 1, TouchPhase::Started, point)));
        assert!(app.route_toast(&touch(&app, 1, TouchPhase::Ended, point)));
        assert!(app.take_scheduled_redraw(wake));
        assert!(!app.take_scheduled_redraw(wake));
    }
    assert_eq!(app.toast_stack(mount).unwrap().stack().history().len(), 1);
    assert!(!app.handle_render_outcome_for_redraw(RenderOutcome::Skipped));
    assert!(app.on_about_to_wait_tick().is_some());
    present(&mut app);
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert!(!app.route_toast(&touch(&app, 2, TouchPhase::Started, point)));
    assert!(!app.handle_render_outcome_for_redraw(RenderOutcome::Skipped));
    assert_eq!(app.on_about_to_wait_tick(), None);
}

#[test]
fn retained_toast_unmount_retries_pause_with_the_surface() {
    let (mut app, mount, _) = fixture();
    let id = app
        .push_toast(mount, ToastVariant::Info, "Old", None)
        .unwrap();
    rebuild_and_present(&mut app);
    let point = rect(&app, mount, ToastTarget::Dismiss(id)).center();
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .remove_node(mount)
        .unwrap();
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert!(app.toasts.stacks.is_empty());
    app.arm_resize_redraw_pump();
    assert!(!app.handle_render_outcome_for_redraw(RenderOutcome::Skipped));
    let wake = app.on_about_to_wait_tick().unwrap();
    assert!(!app.take_scheduled_redraw(wake - RETRY_DELAY));
    app.surface_occluded = true;
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert!(!app.take_scheduled_redraw(wake));
    app.surface_occluded = false;
    app.surface_zero_sized = true;
    assert_eq!(app.on_about_to_wait_tick(), None);
    app.surface_zero_sized = false;
    assert!(app.take_scheduled_redraw(wake));
    assert!(!app.handle_render_outcome_for_redraw(RenderOutcome::Skipped));
    app.set_surface_suspended(true);
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert!(app.toasts.retry_at.is_none());
    app.set_surface_suspended(false);
    assert!(app.redraw_requested);
    assert!(pointer(&mut app, point, Pressed));
    present(&mut app);
    assert!(pointer(&mut app, point, Released));
    assert!(!pointer(&mut app, point, Pressed));
    assert_eq!(app.on_about_to_wait_tick(), None);
}

#[test]
fn retained_toast_window_teardown_stops_retry_but_preserves_history() {
    let (mut app, mount, _) = fixture();
    let deadline = Instant::now() + Duration::from_secs(60);
    let id = app
        .push_toast(mount, ToastVariant::Info, "Timed", Some(deadline))
        .unwrap();
    rebuild_and_present(&mut app);
    let point = rect(&app, mount, ToastTarget::Dismiss(id)).center();
    assert!(app.route_toast(&touch(&app, 1, TouchPhase::Started, point)));
    assert!(pointer(&mut app, point, Pressed));
    assert!(app.refresh_toasts(deadline));
    assert!(app.update_frame());
    assert!(!app.handle_render_outcome_for_redraw(RenderOutcome::Skipped));
    assert!(app.toasts.retry_at.is_some());
    app.set_surface_suspended(true);
    app.toasts.clear_presentation();
    assert!(app.toasts.retry_at.is_none());
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert!(!pointer(&mut app, point, Released));
    assert!(!app.route_toast(&touch(&app, 1, TouchPhase::Ended, point)));
    assert_eq!(app.toast_stack(mount).unwrap().stack().history()[0].id, id);
}

#[test]
fn retained_toast_owns_mouse_and_touch_above_a_divider_but_keeps_other_drags() {
    use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};
    use mikui_core::platform::window_event::TouchPhase::{Cancelled, Ended, Moved, Started};

    let mut core = Mikui::new();
    let root = core.tree().root();
    let mount = mount(&mut core);
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let limits = PanelLimits {
        min: 20.0,
        max: 80.0,
    };
    let split = app
        .mount_resizable(
            root,
            "h-40",
            Resizable::new(ResizableOrientation::Horizontal, 50.0, limits, limits).unwrap(),
            false,
            |_, _, _, _| {},
        )
        .unwrap();
    app.set_ui_scale(2.0);
    app.set_surface_size(640, 480, 1.0);
    let id = app
        .push_toast(mount, ToastVariant::Info, "Saved", None)
        .unwrap();
    rebuild_and_present(&mut app);
    let divider = app
        .hit_test_entries()
        .iter()
        .find(|hit| hit.node == split)
        .unwrap()
        .rect;
    let body = rect(&app, mount, ToastTarget::MarkRead(id));
    let covered = Point::new(divider.center().x, body.center().y);
    let exposed = Point::new(covered.x, divider.height_end() - 5.0);
    assert!(rect_contains(body, covered) && rect_contains(divider, covered));
    assert!(!rect_contains(body, exposed));
    assert!(pointer(&mut app, covered, Pressed));
    assert!(pointer(&mut app, exposed, Released));
    assert!(!app.toast_stack(mount).unwrap().stack().active()[0].read);
    for (phase, point) in [(Started, covered), (Moved, exposed), (Cancelled, exposed)] {
        assert!(app.route_toast(&touch(&app, 1, phase, point)));
        assert!(app.resizable_input.press.is_none());
    }
    assert_eq!(app.resizable_sizes(split), Some([50.0, 50.0]));
    assert_eq!(app.pointer.cursor_logical(2.0), Some(exposed));
    assert!(app.route_toast(&touch(&app, 2, Started, covered)));
    // A different contact can still drag the exposed divider through the row.
    let start = touch(&app, 3, Started, exposed);
    assert!(!app.route_toast(&start));
    assert!(app.route_resizable(&start));
    assert!(app.route_toast(&touch(&app, 2, Ended, covered)));
    assert!(app.toast_stack(mount).unwrap().stack().active()[0].read);
    let moved = Point::new(covered.x + 30.0, covered.y);
    for phase in [Moved, Ended] {
        let event = touch(&app, 3, phase, moved);
        assert!(!app.route_toast(&event));
        assert!(app.route_resizable(&event));
    }
    assert!(app.resizable_input.press.is_none());
    assert!(app.resizable_sizes(split).unwrap()[0] > 50.0);
    let start = touch(&app, 4, Started, moved);
    assert!(app.route_toast(&start));
    assert!(app.route_toast(&touch(&app, 4, Cancelled, moved)));
    // Prove the same location actually reaches Resizable once uncovered.
    click(&mut app, mount, ToastTarget::Dismiss(id));
    assert!(!app.route_toast(&start));
    assert!(app.route_resizable(&start));
}

#[test]
fn retained_toast_touch_preserves_editing_and_cannot_retarget_after_resize() {
    use crate::platform::{KeyCode, PhysicalKey};
    use mikui_core::platform::window_event::TouchPhase::{Ended, Started};

    let (mut app, mount, field) = fixture();
    app.set_surface_size(640, 360, 1.0);
    app.handle_text_field_focus_click(Some(field));
    let id = app
        .push_toast(mount, ToastVariant::Info, "Notice", None)
        .unwrap();
    rebuild_and_present(&mut app);
    let target = ToastTarget::Dismiss(id);
    let point = rect(&app, mount, target).center();
    assert!(app.route_toast(&touch(&app, 1, Started, point)));
    assert!(!app.route_toast(&touch(&app, 2, Ended, point)));
    let old_start = touch(&app, 2, Started, point);
    app.set_ui_scale(2.0);
    assert!(app.update_frame());
    assert!(app.route_toast(&old_start));
    present(&mut app);
    let moved = rect(&app, mount, target).center();
    for contact in [1, 2] {
        assert!(app.route_toast(&touch(&app, contact, Ended, moved)));
    }
    assert_eq!(app.toast_stack(mount).unwrap().stack().active().len(), 1);
    assert!(app.route_toast(&touch(&app, 3, Started, moved)));
    assert!(app.route_toast(&touch(&app, 3, Ended, moved)));
    assert!(app.toast_stack(mount).unwrap().stack().active().is_empty());
    assert_eq!(
        app.core().unwrap().borrow().tree().focused_text_field(),
        Some(field)
    );
    assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyX), Some("x")));
}

#[test]
fn retained_toast_resize_keeps_old_physical_coverage_until_present() {
    use crate::platform::MouseScrollDelta;

    let (mut app, mount, _) = fixture();
    app.set_surface_size(640, 360, 1.0);
    let id = app
        .push_toast(mount, ToastVariant::Info, "Resize", None)
        .unwrap();
    rebuild_and_present(&mut app);
    let target = ToastTarget::MarkRead(id);
    let point = rect(&app, mount, target).center();
    assert!(pointer(&mut app, point, Pressed));
    app.set_surface_size(1400, 720, 1.0);
    app.set_ui_scale(2.0);
    assert!(app.update_frame());
    let wheel = WindowEvent::MouseWheel {
        device_id: DeviceId::dummy(),
        delta: MouseScrollDelta::LineDelta(0.0, 1.0),
        phase: TouchPhase::Moved,
    };
    assert!(app.route_toast(&wheel));
    present(&mut app);
    assert!(!app.route_toast(&wheel));
    let moved = rect(&app, mount, target).center();
    assert!(pointer(&mut app, moved, Released));
    assert!(!app.toast_stack(mount).unwrap().stack().active()[0].read);
    click(&mut app, mount, target);
}

#[test]
fn retained_toast_corner_change_cancels_even_overlapping_or_identical_hits() {
    for height in [88, 80] {
        let (mut app, mount, _) = fixture();
        app.set_surface_size(360, height, 1.0);
        let id = app
            .push_toast(mount, ToastVariant::Info, "Notice", None)
            .unwrap();
        rebuild_and_present(&mut app);
        let target = ToastTarget::Dismiss(id);
        let point = rect(&app, mount, target).center();
        assert!(pointer(&mut app, point, Pressed));
        app.core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_custom_props(mount, &serde_json::json!({"placement":"bottom-right"}));
        assert!(app.update_frame());
        assert!(rect_contains(rect(&app, mount, target), point));
        present(&mut app);
        assert!(pointer(&mut app, point, Released));
        assert_eq!(app.toast_stack(mount).unwrap().stack().active().len(), 1);
        click(&mut app, mount, target);
    }
}

#[test]
fn retained_toast_minimising_during_a_body_press_invalidates_its_bounds() {
    let (mut app, mount, _) = fixture();
    let id = app
        .push_toast(mount, ToastVariant::Info, "Notice", None)
        .unwrap();
    rebuild_and_present(&mut app);
    let target = ToastTarget::MarkRead(id);
    let full = rect(&app, mount, target);
    let point = Point::new(full.center().x, full.origin.y + 10.0);
    assert!(pointer(&mut app, point, Pressed));
    let minimise = app
        .toast_stack(mount)
        .unwrap()
        .action(ToastTarget::ToggleMinimise(id));
    assert!(app.apply_toast(minimise));
    rebuild_and_present(&mut app);
    assert!(rect_contains(rect(&app, mount, target), point));
    assert!(pointer(&mut app, point, Released));
    assert!(!app.toast_stack(mount).unwrap().stack().active()[0].read);
    click(&mut app, mount, target);
}

#[test]
fn retained_toast_queued_actions_cannot_cross_owner_generations() {
    let (mut app, node, _) = fixture();
    let id = app
        .push_toast(node, ToastVariant::Info, "Original", None)
        .unwrap();
    let targets = [
        ToastTarget::MarkRead(id),
        ToastTarget::ToggleMinimise(id),
        ToastTarget::Dismiss(id),
    ];
    let queued = targets.map(|target| app.toast_stack(node).unwrap().action(target));
    let mut replacement = Mikui::new().child(TextField::new("Replacement"));
    assert_eq!(mount(&mut replacement), node);
    *app.core().unwrap().borrow_mut() = replacement;
    assert!(!app.apply_toast(queued[0].clone()));
    let deadline = Instant::now() + Duration::from_secs(60);
    assert_eq!(
        app.push_toast(node, ToastVariant::Info, "Replacement", Some(deadline)),
        Some(id)
    );
    rebuild_and_present(&mut app);
    for action in queued {
        assert!(!app.apply_toast(action));
    }
    assert!(!app.update_frame());
    assert_eq!(app.on_about_to_wait_tick(), Some(deadline));
    let fresh = targets.map(|target| app.toast_stack(node).unwrap().action(target));
    for action in fresh {
        assert!(app.apply_toast(action));
    }
    assert_eq!(app.on_about_to_wait_tick(), None);
}

#[cfg(feature = "offscreen")]
#[test]
#[ignore = "requires a real Metal or Vulkan adapter"]
fn retained_toast_real_adapter_readback() -> Result<(), Box<dyn std::error::Error>> {
    use crate::{capture_scene_rgba, OffscreenRenderer};
    let (backend, expected) = if cfg!(target_os = "macos") {
        (wgpu::Backends::METAL, wgpu::Backend::Metal)
    } else {
        (wgpu::Backends::VULKAN, wgpu::Backend::Vulkan)
    };
    let gpu = OffscreenRenderer::with_backends(backend, 640, 360)?;
    assert_eq!(gpu.adapter_info().backend, expected);
    eprintln!("{:?}, slug={}", gpu.adapter_info(), cfg!(feature = "slug"));
    let (mut app, mount, field) = fixture();
    #[cfg(feature = "slug")]
    let font = {
        use std::sync::Arc;
        let mut text = mikui_text::CompositeTextSystem::new();
        let face = text.register_sfnt_face(
            Arc::from(
                include_bytes!("../../../../text/tests/fixtures/lato/Lato-Regular.ttf").as_slice(),
            ),
            0,
        )?;
        app.set_text_system(Arc::new(text));
        app.set_slug_font_id(Some(face));
        Some(face)
    };
    #[cfg(not(feature = "slug"))]
    let font = None;
    app.set_surface_size(640, 360, 1.0);
    app.handle_text_field_focus_click(Some(field));
    rebuild_and_present(&mut app);
    let capture = |app: &WgpuApp, font| {
        capture_scene_rgba(&gpu, app.scene(), app.text_system().as_ref(), font)
    };
    let before = capture(&app, font)?;
    let until = Instant::now() + Duration::from_secs(60);
    let id = app
        .push_toast(mount, ToastVariant::Success, "Changes saved", Some(until))
        .unwrap();
    assert!(app.update_frame());
    let shown = capture(&app, font)?;
    present(&mut app);
    let message_diff = |other: &[u8]| {
        (28..52).any(|y| {
            let row = (y * 640 + 324) * 4;
            shown[row..row + 160 * 4] != other[row..row + 160 * 4]
        })
    };
    assert!(message_diff(&before));
    // Compare against the very same chrome with an empty message to
    // verify glyph pixels in the bitmap lane as well as Slug.
    let mut blank = app.scene().clone();
    for primitive in &mut blank.primitives {
        if let Primitive::Text(text) = primitive {
            if text.content == "Changes saved" {
                text.content.clear();
            }
        }
    }
    assert!(message_diff(&capture_scene_rgba(
        &gpu,
        &blank,
        app.text_system().as_ref(),
        font
    )?));
    #[cfg(feature = "slug")]
    assert!(message_diff(&capture(&app, None)?));
    click(&mut app, mount, ToastTarget::Dismiss(id));
    assert_eq!(
        app.core().unwrap().borrow().tree().focused_text_field(),
        Some(field)
    );
    assert_eq!(before, capture(&app, font)?);
    let timed = app
        .push_toast(mount, ToastVariant::Success, "Changes saved", Some(until))
        .unwrap();
    assert!(app.update_frame());
    assert_eq!(shown, capture(&app, font)?);
    present(&mut app);
    let point = rect(&app, mount, ToastTarget::Dismiss(timed)).center();
    assert!(app.refresh_toasts(until));
    assert!(app.update_frame());
    assert!(pointer(&mut app, point, Pressed));
    assert_eq!(before, capture(&app, font)?);
    present(&mut app);
    assert!(pointer(&mut app, point, Released));
    assert!(!pointer(&mut app, point, Pressed));
    app.push_toast(mount, ToastVariant::Info, "Unmount", Some(until));
    rebuild_and_present(&mut app);
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .remove_node(mount)
        .unwrap();
    rebuild_and_present(&mut app);
    assert!(app.toasts.deadline().is_none());
    assert_eq!(before, capture(&app, font)?);
    Ok(())
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
#[test]
fn appkit_pointer_clicks_a_toast_without_stealing_the_text_focus() {
    use mikui_native::appkit::{AppKitInput, AppKitPointerPosition};

    let (mut app, mount, field) = fixture();
    app.handle_text_field_focus_click(Some(field));
    app.set_focused_node(Some(field));
    let id = app
        .push_toast(mount, ToastVariant::Info, "Saved", None)
        .unwrap();
    rebuild_and_present(&mut app);
    let body = ToastTarget::MarkRead(id);
    let center = rect(&app, mount, body).center();
    let position = AppKitPointerPosition {
        logical: [f64::from(center.x), f64::from(center.y)],
        scale_factor: 1.0,
    };
    let button = |pressed| AppKitInput::PointerButton {
        position,
        button: 0,
        pressed,
    };
    // A press and an Escape before release cancels the click, as in winit.
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved { position });
    app.dispatch_appkit_pointer(button(true));
    escape(&mut app);
    app.dispatch_appkit_pointer(button(false));
    assert!(!app.toast_stack(mount).unwrap().stack().active()[0].read);

    app.dispatch_appkit_pointer(button(true));
    app.dispatch_appkit_pointer(button(false));
    rebuild_and_present(&mut app);
    assert!(app.toast_stack(mount).unwrap().stack().active()[0].read);
    assert_eq!(
        app.focused_node,
        Some(field),
        "the Toast does not take focus"
    );
}
