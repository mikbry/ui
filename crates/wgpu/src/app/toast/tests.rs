use std::time::Duration;

use mikui_core::components::{AlertDialog, LowerToTree, Mikui, TextField, ToastViewport};
use winit::event::ElementState::{Pressed, Released};

use super::*;
use crate::{Primitive, Rect, WgpuRendererRegistry};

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
    assert!(app.update_frame());
    (app, id, field)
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

fn click(app: &mut WgpuApp, mount: NodeId, target: ToastTarget) {
    let point = rect(app, mount, target).center();
    assert!(pointer(app, point, Pressed));
    assert!(pointer(app, point, Released));
    assert!(app.update_frame());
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
    assert!(app.update_frame());
    assert!(!app.update_frame());
    assert_eq!(app.focus_order(), order);
    assert!(!app.hit_test_entries().iter().any(|hit| hit.node == mount));
    let body = ToastTarget::MarkRead(id);
    assert_eq!(rect(&app, mount, body).origin.y, 12.0);
    assert_eq!(rect(&app, mount, body).width_end(), 588.0);
    core.borrow_mut()
        .tree_mut()
        .set_custom_props(mount, &serde_json::json!({"placement":"bottom-right"}));
    assert!(app.update_frame());
    let full = rect(&app, mount, body);
    assert_eq!(full.height_end(), 388.0);
    assert!(pointer(&mut app, full.center(), Pressed));
    assert!(app.apply_escape_press());
    assert!(pointer(&mut app, full.center(), Released));
    assert!(!app.toast_stack(mount).unwrap().stack().active()[0].read);
    click(&mut app, mount, body);
    assert!(app.toast_stack(mount).unwrap().stack().active()[0].read);
    click(&mut app, mount, ToastTarget::ToggleMinimise(id));
    assert!(rect(&app, mount, body).size.height < full.size.height);
    click(&mut app, mount, ToastTarget::ToggleMinimise(id));
    assert_eq!(rect(&app, mount, body), full);
    click(&mut app, mount, ToastTarget::Dismiss(id));
    assert_eq!(app.focused_node, Some(field));
    assert_eq!(core.borrow().tree().focused_text_field(), Some(field));
    assert!(!app.apply_toast(mount, ToastTarget::Dismiss(id)));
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
    assert!(app.update_frame());
    assert_eq!(app.on_about_to_wait_tick(), Some(sooner));
    app.handle_text_field_focus_click(Some(field));
    assert!(app.on_about_to_wait_tick().unwrap() < sooner);
    app.blur_focused_text_field();
    assert!(app.apply_toast(mount, ToastTarget::Dismiss(second)));
    assert_eq!(app.on_about_to_wait_tick(), Some(later));
    let due = app
        .push_toast(mount, ToastVariant::Success, "Due", Some(Instant::now()))
        .unwrap();
    assert_eq!(app.on_about_to_wait_tick(), Some(later));
    assert_eq!(app.toast_stack(mount).unwrap().stack().history()[0].id, due);
    assert!(!app.update_frame());
    assert!(app.apply_toast(mount, ToastTarget::Dismiss(first)));
    assert!(app.update_frame());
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
    assert!(app.update_frame());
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
    assert!(pointer(&mut app, point, Pressed));
    core.borrow_mut().tree_mut().remove_node(id).unwrap();
    let replacement = mount(&mut core.borrow_mut());
    assert_eq!(id.index(), replacement.index());
    assert_ne!(id, replacement);
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert!(app.toasts.stacks.is_empty());
    assert!(pointer(&mut app, point, Released));
    assert!(!app.apply_toast(id, ToastTarget::Dismiss(old)));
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
    assert!(app.update_frame());
    let point = rect(&app, mount, ToastTarget::Dismiss(id)).center();
    app.text_field_click_gesture = Some(field);
    assert!(!pointer(&mut app, point, Released));
    app.text_field_click_gesture = None;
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
    assert!(app.apply_escape_press());
    assert!(app.update_frame());

    assert!(pointer(&mut app, point, Pressed));
    core.borrow_mut()
        .tree_mut()
        .set_class(mount, "hidden")
        .unwrap();
    assert!(app.update_frame());
    assert!(app
        .toast_stack(mount)
        .unwrap()
        .layout()
        .hit_regions
        .is_empty());
    core.borrow_mut().tree_mut().set_class(mount, "").unwrap();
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
    assert!(app.update_frame());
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
    click(&mut app, first, ToastTarget::Dismiss(id));
}

#[test]
fn retained_toast_masks_a_covered_page_button_but_keeps_existing_drags() {
    use mikui_core::components::Button;
    let mut core = Mikui::new().child(Button::new("Page").class("w-64 h-16").on_press(|| {}));
    let mount = mount(&mut core);
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(320, 200, 1.0);
    assert!(app.update_frame());
    let button = app.hit_test_entries()[0].node;
    let point = app.hit_test_entries()[0].rect.center();
    assert!(!pointer(&mut app, point, Pressed));
    app.handle_mouse_press(point, Instant::now());
    assert_eq!(app.pointer.armed(), Some(button));
    app.push_toast(mount, ToastVariant::Success, "New", None);
    assert!(pointer(&mut app, point, Released));
    assert_eq!(app.pointer.armed(), None);
    assert_eq!(app.hovered_node, None);
    app.slider_drag = Some(button);
    assert!(!pointer(&mut app, point, Released));
    assert_eq!(app.slider_drag, Some(button));
    app.slider_drag = None;
    assert!(pointer(&mut app, point, Pressed));
    app.set_surface_size(325, 210, 1.0);
    assert!(pointer(&mut app, point, Released));
    assert!(!app.toast_stack(mount).unwrap().stack().active()[0].read);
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
        app.text_system = Arc::new(text);
        app.set_slug_font_id(Some(face));
        Some(face)
    };
    #[cfg(not(feature = "slug"))]
    let font = None;
    app.set_surface_size(640, 360, 1.0);
    app.handle_text_field_focus_click(Some(field));
    assert!(app.update_frame());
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
    app.push_toast(mount, ToastVariant::Success, "Changes saved", Some(until));
    assert!(app.update_frame());
    assert_eq!(shown, capture(&app, font)?);
    assert!(app.refresh_toasts(until));
    assert!(app.update_frame());
    assert_eq!(before, capture(&app, font)?);
    app.push_toast(mount, ToastVariant::Info, "Unmount", Some(until));
    assert!(app.update_frame());
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .remove_node(mount)
        .unwrap();
    assert!(app.update_frame());
    assert!(app.toasts.deadline().is_none());
    assert_eq!(before, capture(&app, font)?);
    Ok(())
}
