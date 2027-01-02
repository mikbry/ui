use std::time::Duration;

use crate::platform::{DeviceId, MouseButton};
use mikui_core::components::ToastViewport;
use mikui_core::headless::toast::{ToastTarget, ToastVariant};
#[cfg(winit_shell)]
use mikui_core::platform::window_event::ElementState::*;

use super::*;
use crate::{render::RenderOutcome, sidebar::WgpuSidebar};

fn layers() -> (WgpuApp, NodeId, Selections) {
    let seen = Selections::default();
    let mut app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(WgpuSidebar::new("Navigation", bar(0, &seen), bar(1, &seen)))
        .child(ToastViewport::default())
        .into_app();
    #[cfg(feature = "slug")]
    install_slug_font(&mut app);
    app.resize_scene_viewport(Size::new(340.0, 420.0));
    let mount = {
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        *tree.get(tree.root()).unwrap().children.last().unwrap()
    };
    (app, mount, seen)
}

fn present(app: &mut WgpuApp) {
    app.update_frame();
    app.handle_render_outcome_for_redraw(RenderOutcome::Drawn);
}

fn hold_and_release_escape(app: &mut WgpuApp) {
    assert!(escape(app, true, false, false));
    assert!(!escape(app, true, true, false));
    assert!(!escape(app, true, false, false));
    assert!(!escape(app, false, false, false));
}

fn toast_pointer(app: &mut WgpuApp, point: Point, state: ElementState) -> bool {
    app.pointer
        .update_cursor_raw(point.x.into(), point.y.into());
    app.route_toast(&WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        button: MouseButton::Left,
        state,
    })
}

#[test]
fn presented_toast_masks_popup_without_moving_keyboard_focus() {
    let (mut app, mount, seen) = layers();
    tab(&mut app, false); // Sidebar toggle
    tab(&mut app, false); // page Menubar
    let page = app.focused_node.unwrap();
    assert!(key(&mut app, KeyCode::ArrowDown));
    let item = row(&app, 0);
    press(&mut app, item);
    let deadline = Instant::now() + Duration::from_secs(60);
    let timed = app
        .push_toast(mount, ToastVariant::Info, "Timed", Some(deadline))
        .unwrap();
    let persistent = app
        .push_toast(mount, ToastVariant::Success, "Saved", None)
        .unwrap();
    present(&mut app);
    let layout = app.toast_stack(mount).unwrap().layout();
    assert_eq!(
        layout.hit(item).unwrap().target,
        ToastTarget::MarkRead(timed)
    );
    assert!(toast_pointer(&mut app, item, Released));
    assert!(!matches!(app.menubars.press, Some(Press::Armed(_))));
    assert!(key(&mut app, KeyCode::End));
    assert!(!app.hover_menubar(item));
    assert!(toast_pointer(&mut app, item, Pressed));
    hold_and_release_escape(&mut app);
    assert!(toast_pointer(&mut app, item, Released));
    assert!(!app.toast_stack(mount).unwrap().stack().active()[0].read);
    assert!(app.menubars.is_open(Some(page)));

    assert!(toast_pointer(&mut app, item, Pressed));
    assert!(toast_pointer(&mut app, item, Released));
    present(&mut app);
    assert!(app.toast_stack(mount).unwrap().stack().active()[0].read);
    assert_eq!(app.focused_node, Some(page));
    assert_eq!(app.on_about_to_wait_tick(), Some(deadline));
    assert!(toast_pointer(&mut app, item, Pressed));
    assert!(app.refresh_toasts(deadline));
    assert!(app.update_frame());
    app.handle_render_outcome_for_redraw(RenderOutcome::Skipped);
    assert!(app.on_about_to_wait_tick().is_some());
    assert!(toast_pointer(&mut app, item, Released));
    assert!(toast_pointer(&mut app, item, Pressed));
    present(&mut app);
    assert!(toast_pointer(&mut app, item, Released));
    assert!(!toast_pointer(&mut app, item, Pressed));
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert!(seen.borrow().is_empty());
    assert!(key(&mut app, KeyCode::Enter));
    assert_eq!(*seen.borrow(), [(1, 0, 2)]);
    let stack = app.toast_stack(mount).unwrap().stack();
    assert_eq!(stack.history()[0].id, timed);
    assert_eq!(stack.active()[0].id, persistent);
    assert!(!stack.active()[0].read);
}

#[test]
fn suspension_closes_the_popup_and_pauses_the_toast_wake() {
    let (mut app, mount, seen) = layers();
    tab(&mut app, false);
    tab(&mut app, false);
    assert!(key(&mut app, KeyCode::ArrowDown));
    let item = row(&app, 0);
    press(&mut app, item);
    let deadline = Instant::now() + Duration::from_secs(60);
    app.push_toast(mount, ToastVariant::Info, "Saved", Some(deadline))
        .unwrap();
    present(&mut app);
    assert_eq!(app.on_about_to_wait_tick(), Some(deadline));
    app.ctrl_held = true;
    assert!(!escape(&mut app, true, false, false));
    app.set_surface_suspended(true);
    assert!(app.menubars.popup.is_none());
    assert_eq!(app.on_about_to_wait_tick(), None);
    app.set_surface_suspended(false);
    // The suspended window missed key-up. A new press must work immediately.
    app.ctrl_held = false;
    assert!(app.redraw_requested);
    assert_eq!(app.on_about_to_wait_tick(), Some(deadline));
    release(&mut app, item);
    assert!(key(&mut app, KeyCode::ArrowDown));
    hold_and_release_escape(&mut app);
    assert!(app.menubars.popup.is_none());
    assert!(seen.borrow().is_empty());
}

#[test]
fn modified_escape_stays_with_the_drawer_popup_until_key_up() {
    let (mut app, _, seen) = layers();
    let sidebar = app.sidebar.as_ref().unwrap();
    let (toggle, panel) = (sidebar.trigger, sidebar.panel);
    assert!(app.activate_sidebar(toggle));
    present(&mut app);
    tab(&mut app, true);
    app.shift_held = false;
    let bar = app.focused_node.unwrap();
    assert!(key(&mut app, KeyCode::ArrowDown));
    assert!(key(&mut app, KeyCode::End));
    let item = app.menubars.focus(Some(bar));
    assert!(matches!(item, Some(MenubarFocus::Item(_))));

    for (ctrl, cmd, alt) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, true, false),
    ] {
        for shift in [false, true] {
            (app.ctrl_held, app.cmd_held, app.alt_held) = (ctrl, cmd, alt);
            app.shift_held = shift;
            assert!(!escape(&mut app, true, false, false));
            assert!(!escape(&mut app, true, true, false));
            // Release the shortcut modifiers first. Neither a repeat nor a
            // second down without a key-up may become a plain Escape.
            (app.ctrl_held, app.cmd_held, app.alt_held) = (false, false, false);
            app.shift_held = false;
            assert!(!escape(&mut app, true, true, false));
            assert!(!escape(&mut app, true, false, false));
            assert!(!escape(&mut app, false, false, false));
            assert_eq!(app.sidebar_modal(), Some(panel));
            assert_eq!(app.focused_node, Some(bar));
            assert_eq!(app.menubars.focus(Some(bar)), item);
            assert!(app.menubars.popup.is_some());
        }
    }

    // Key-up also re-arms Escape when Command is still held.
    app.cmd_held = true;
    assert!(!escape(&mut app, true, false, false));
    assert!(!escape(&mut app, false, false, false));
    app.cmd_held = false;
    app.shift_held = true;
    hold_and_release_escape(&mut app);
    assert!(app.menubars.popup.is_none());
    assert_eq!(
        app.menubars.focus(Some(bar)),
        Some(MenubarFocus::Trigger(0))
    );
    assert_eq!(app.focused_node, Some(bar));
    assert_eq!(app.sidebar_modal(), Some(panel));
    app.shift_held = false;
    hold_and_release_escape(&mut app);
    assert_eq!(app.sidebar_modal(), None);
    assert_eq!(app.focused_node, Some(toggle));
    assert!(seen.borrow().is_empty());
}

#[test]
fn drawer_owns_input_while_toasts_expire_behind_its_popup() {
    let (mut app, mount, seen) = layers();
    let sidebar = app.sidebar.as_ref().unwrap();
    let (toggle, panel, close) = (sidebar.trigger, sidebar.panel, sidebar.close);
    let deadline = Instant::now() + Duration::from_secs(60);
    let timed = app
        .push_toast(mount, ToastVariant::Info, "Timed", Some(deadline))
        .unwrap();
    let persistent = app
        .push_toast(mount, ToastVariant::Info, "Saved", None)
        .unwrap();
    present(&mut app);
    let dismiss = app
        .toast_stack(mount)
        .unwrap()
        .layout()
        .hit_regions
        .iter()
        .find(|hit| hit.target == ToastTarget::Dismiss(persistent))
        .unwrap()
        .rect
        .center();
    assert!(toast_pointer(&mut app, dismiss, Pressed));
    assert!(app.activate_sidebar(toggle));
    present(&mut app);
    assert!(toast_pointer(&mut app, dismiss, Released));
    assert!(app
        .toast_stack(mount)
        .unwrap()
        .layout()
        .hit_regions
        .is_empty());
    assert_eq!(app.focused_node, Some(close));
    tab(&mut app, true); // Wrap past the drawer's scroll area.
    app.shift_held = false;
    let bar = app.focused_node.unwrap();
    assert!(key(&mut app, KeyCode::ArrowDown));
    assert!(app.menubars.is_open(Some(bar)));
    assert_eq!(app.on_about_to_wait_tick(), Some(deadline));
    assert!(app.refresh_toasts(deadline));
    present(&mut app);
    assert_eq!(app.on_about_to_wait_tick(), None);
    assert_eq!(
        app.toast_stack(mount).unwrap().stack().history()[0].id,
        timed
    );
    assert_eq!(app.focused_node, Some(bar));
    assert_eq!(app.sidebar_modal(), Some(panel));
    let item = row(&app, 0);
    assert!(!toast_pointer(&mut app, item, Pressed));
    click(&mut app, item);
    assert_eq!(*seen.borrow(), [(0, 0, 0)]);
    assert!(key(&mut app, KeyCode::ArrowDown));
    hold_and_release_escape(&mut app);
    assert_eq!(app.focused_node, Some(bar));
    assert_eq!(app.sidebar_modal(), Some(panel));
    tab(&mut app, false);
    assert_eq!(app.focused_node, Some(close));
    assert!(escape(&mut app, true, false, false));
    present(&mut app);
    assert_eq!(app.focused_node, Some(toggle));
    assert!(app.sidebar_modal().is_none());
    assert!(toast_pointer(&mut app, dismiss, Pressed));
    assert!(toast_pointer(&mut app, dismiss, Released));
    assert_eq!(
        app.toast_stack(mount).unwrap().stack().history()[0].id,
        persistent
    );
    assert_eq!(app.focused_node, Some(toggle));
}

#[cfg(feature = "gpu-tests")]
#[test]
fn gpu_drawer_popup_suppresses_toast_until_focus_returns_to_page() {
    use crate::{capture_scene_rgba, OffscreenRenderer};

    let (mut app, mount, _) = layers();
    let gpu = OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, 340, 420).unwrap();
    #[cfg(target_os = "macos")]
    assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
    eprintln!("{:?}, slug={}", gpu.adapter_info(), cfg!(feature = "slug"));
    #[cfg(feature = "slug")]
    let font = app.slug_font_id();
    #[cfg(not(feature = "slug"))]
    let font = None;
    let capture = |app: &WgpuApp| {
        capture_scene_rgba(&gpu, app.scene(), app.text_system().as_ref(), font).unwrap()
    };

    let toggle = app.sidebar.as_ref().unwrap().trigger;
    assert!(app.activate_sidebar(toggle));
    present(&mut app);
    tab(&mut app, true);
    let drawer = capture(&app);
    assert!(key(&mut app, KeyCode::ArrowDown));
    let popup = capture(&app);
    assert!(popup != drawer);
    let id = app
        .push_toast(mount, ToastVariant::Success, "Saved", None)
        .unwrap();
    present(&mut app);
    assert!(popup == capture(&app));
    app.shift_held = false;
    app.ctrl_held = true;
    assert!(!escape(&mut app, true, false, false));
    app.ctrl_held = false;
    assert!(!escape(&mut app, true, true, false));
    assert!(!escape(&mut app, false, false, false));
    present(&mut app);
    assert!(popup == capture(&app));
    hold_and_release_escape(&mut app);
    assert!(drawer == capture(&app));
    assert!(escape(&mut app, true, false, false));
    present(&mut app);
    let shown = capture(&app);
    let owner = app.toast_stack(mount).unwrap();
    let bounds = owner.layout().hit_regions[0].rect;
    assert!(app.apply_toast(owner.action(ToastTarget::Dismiss(id))));
    present(&mut app);
    let page = capture(&app);
    assert!(
        (bounds.origin.y as usize..bounds.height_end() as usize).any(|y| {
            let start = (340 * y + bounds.origin.x as usize) * 4;
            let end = (340 * y + bounds.width_end() as usize) * 4;
            shown[start..end] != page[start..end]
        })
    );
}

#[test]
fn combobox_result_covers_the_trigger_then_returns_input_to_the_bar() {
    use mikui_core::components::Combobox;

    let seen = Selections::default();
    let choices = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&choices);
    let core = Mikui::new()
        .child(
            Combobox::new("Fruit")
                .item("Apple")
                .item("Pear")
                .on_select(move |i| log.borrow_mut().push(i)),
        )
        .child(bar(0, &seen));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(500., 360.));
    let order = app.focus_order();
    let (editor, menu) = (order[0], order[1]);
    let mut file = trigger(&app, menu, 0);
    let strip = hit_entry(&app.hit_tests, file).unwrap().rect;
    let field = app
        .hit_tests
        .iter()
        .find(|h| h.node == editor)
        .unwrap()
        .rect
        .center();
    click(&mut app, field);
    assert_eq!(app.focused_node, Some(editor));
    // The trigger center may be in the popup padding. Exercise the part
    // of the trigger that actually overlaps the first result.
    let popup = hit_entry(&app.hit_tests, file).unwrap();
    assert!(popup.disabled);
    let mut first = popup.rect.inset(app.theme.panel_compact().padding);
    first.size.height = crate::components::menu_row_height(&app.theme);
    let overlap = first.intersect(strip);
    assert!(overlap.size.height > 0., "{first:?} {strip:?}");
    file.y = overlap.center().y;
    click(&mut app, file);
    assert_eq!(*choices.borrow(), [0]);
    assert!(app.menubars.popup.is_none());
    assert_eq!(app.focused_node, Some(editor));

    click(&mut app, file);
    assert!(app.menubars.is_open(Some(menu)));
    assert_eq!(app.focused_node, Some(menu));
    click(&mut app, field);
    assert!(app.menubars.popup.is_none());
    assert_eq!(app.focused_node, Some(editor));
    hold_and_release_escape(&mut app);
    assert_eq!(hit_entry(&app.hit_tests, file).unwrap().node, menu);
    assert_eq!(*choices.borrow(), [0]);
    assert!(seen.borrow().is_empty());
}
