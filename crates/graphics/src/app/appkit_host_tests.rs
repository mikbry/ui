//! Regressions entered at the owned host's event and frame boundaries,
//! without a winit window or the winit render-outcome handler.
use super::*;
use crate::platform::KeyCode;
use crate::WgpuRendererRegistry;
use mikui_core::components::{LowerToTree, Mikui, Textarea, ToastViewport};
use mikui_core::headless::toast::{ToastTarget, ToastVariant};
use mikui_native::appkit::{AppKitInput, AppKitPointerPosition};

fn owned_toast_fixture() -> (Rc<RefCell<WgpuApp>>, NodeId) {
    let mut core = Mikui::new();
    let registry = core.registry().clone();
    let tree = core.tree_mut();
    let mount = ToastViewport::default()
        .lower_to_tree(tree, tree.root(), &registry)
        .unwrap();
    let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    )));
    WgpuApp::update_owner_frame(
        &app,
        || {},
        || {
            let mut app = app.borrow_mut();
            app.set_surface_size(600, 400, 1.0);
            app.push_toast(mount, ToastVariant::Info, "Saved", None)
                .unwrap();
        },
    );
    (app, mount)
}

fn toast_center(app: &WgpuApp, mount: NodeId) -> crate::types::Point {
    let id = app.toast_stack(mount).unwrap().stack().active()[0].id;
    app.toast_stack(mount)
        .unwrap()
        .layout()
        .hit_regions
        .iter()
        .find(|hit| hit.target == ToastTarget::MarkRead(id))
        .unwrap()
        .rect
        .center()
}

fn at(point: crate::types::Point) -> AppKitPointerPosition {
    AppKitPointerPosition {
        logical: [f64::from(point.x), f64::from(point.y)],
        scale_factor: 1.0,
    }
}

#[test]
fn a_toast_owns_clicks_once_the_owner_frame_presents_it() {
    let (app, mount) = owned_toast_fixture();
    let center = toast_center(&app.borrow(), mount);
    app.borrow_mut()
        .pointer
        .update_cursor_raw(f64::from(center.x), f64::from(center.y));
    assert!(
        !app.borrow().over_toast(),
        "not covering before presentation"
    );

    assert!(WgpuApp::present_owner_frame(&app, |_| true));
    assert!(app.borrow().over_toast(), "presented frame covers the page");

    // A skipped frame keeps the coverage the user last saw.
    assert!(!WgpuApp::present_owner_frame(&app, |_| false));
    assert!(app.borrow().over_toast());

    for pressed in [true, false] {
        app.borrow_mut()
            .dispatch_appkit_pointer(AppKitInput::PointerButton {
                position: at(center),
                button: 0,
                pressed,
            });
    }
    WgpuApp::update_owner_frame(&app, || {}, || {});
    assert!(app.borrow().toast_stack(mount).unwrap().stack().active()[0].read);
}

#[test]
fn the_default_pasteboard_never_replaces_an_embedder_host() {
    struct Mine;
    impl mikui_core::platform::PlatformHost for Mine {
        fn copy_to_clipboard(&self, _: &str) -> Result<(), mikui_core::error::MikuiError> {
            Ok(())
        }
        fn share(
            &self,
            _: mikui_core::platform::ShareRequest,
        ) -> Result<(), mikui_core::error::MikuiError> {
            Ok(())
        }
    }
    let new = || WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let mut app = new();
    assert!(app.platform_host.is_none());
    app.install_default_platform_host(Rc::new(mikui_native::appkit_platform::PasteboardHost));
    assert!(
        app.platform_host.is_some(),
        "a plain app gets the pasteboard"
    );

    let mine: Rc<dyn mikui_core::platform::PlatformHost> = Rc::new(Mine);
    let mut embedded = new();
    embedded.set_platform_host(Rc::clone(&mine));
    embedded.install_default_platform_host(Rc::new(mikui_native::appkit_platform::PasteboardHost));
    assert!(Rc::ptr_eq(embedded.platform_host.as_ref().unwrap(), &mine));
}

#[test]
fn printable_keys_type_into_a_textarea_without_a_native_text_session() {
    let core = Mikui::new().child(Textarea::new("hi"));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let area = {
        let core = app.core().unwrap().borrow();
        core.tree().get(core.tree().root()).unwrap().children[0]
    };
    assert!(app.handle_text_field_focus_click(Some(area)));
    assert!(app.sync_focused_node_on_click(Some(area)));
    app.appkit_key_text(KeyCode::KeyA.into(), true, false, true, Some("A"));
    let value = {
        let core = app.core().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core.tree().get(area).unwrap().kind else {
            panic!("expected a Custom textarea")
        };
        props["value"].as_str().unwrap().to_string()
    };
    assert!(
        value.contains('A'),
        "typed text reached the Textarea: {value:?}"
    );
    // Without the characters, only editing commands act (the old behavior).
    app.appkit_key_text(KeyCode::KeyB.into(), true, false, false, None);
}

#[test]
fn a_release_the_editor_swallows_still_clears_the_escape_latch() {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    app.appkit_key(KeyCode::Escape.into(), true, false, false);
    assert!(
        app.menubars.escape_held,
        "the press owns the key until release"
    );
    app.release_held_key(KeyCode::Escape.into());
    assert!(!app.menubars.escape_held);
}

fn divider_fixture() -> (WgpuApp, NodeId) {
    use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};
    let mut core = Mikui::new();
    let tree = core.tree_mut();
    let parent = tree
        .push_view(tree.root(), "flex flex-col gap-4 p-4")
        .unwrap();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let limits = PanelLimits {
        min: 20.0,
        max: 75.0,
    };
    let split = app
        .mount_resizable(
            parent,
            "h-24",
            Resizable::new(ResizableOrientation::Horizontal, 40.0, limits, limits).unwrap(),
            false,
            |_, _, _, _| {},
        )
        .unwrap();
    assert!(app.update_frame());
    (app, split)
}

fn divider_center(app: &WgpuApp, split: NodeId) -> crate::types::Point {
    app.hit_test_entries()
        .iter()
        .find(|hit| hit.node == split)
        .unwrap()
        .rect
        .center()
}

#[test]
fn owned_keys_drive_a_focused_divider_and_own_its_release() {
    let (mut app, split) = divider_fixture();
    assert!(app.apply_tab_press(false));
    assert_eq!(app.focused_node, Some(split));
    assert!(app.update_frame());
    app.appkit_key(KeyCode::Home.into(), true, false, false);
    assert_eq!(app.resizable_sizes(split), Some([25.0, 75.0]));
    app.appkit_key(KeyCode::End.into(), true, false, false);
    assert_eq!(app.resizable_sizes(split), Some([75.0, 25.0]));
    // Shift is not a divider chord.
    app.appkit_key(KeyCode::Home.into(), true, false, true);
    assert_eq!(app.resizable_sizes(split), Some([75.0, 25.0]));
}

#[test]
fn escape_cancels_an_owned_divider_drag_and_keeps_release_ownership() {
    let (mut app, split) = divider_fixture();
    let start = divider_center(&app, split);
    let moved = crate::types::Point::new(start.x + 60.0, start.y);
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved {
        position: at(start),
    });
    app.dispatch_appkit_pointer(AppKitInput::PointerButton {
        position: at(start),
        button: 0,
        pressed: true,
    });
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved {
        position: at(moved),
    });
    let dragged = app.resizable_sizes(split).unwrap();
    assert_ne!(dragged, [40.0, 60.0], "the drag moved the divider");

    app.appkit_key(KeyCode::Escape.into(), true, false, false);
    assert_eq!(app.resizable_sizes(split), Some([40.0, 60.0]));
    app.appkit_key(KeyCode::Escape.into(), false, false, false);
    assert!(
        app.resizable_input.press.is_some(),
        "the press still owns its release"
    );
    app.dispatch_appkit_pointer(AppKitInput::PointerButton {
        position: at(moved),
        button: 0,
        pressed: false,
    });
    assert!(app.resizable_input.press.is_none());
    assert_eq!(app.resizable_sizes(split), Some([40.0, 60.0]));

    // A secondary press during a drag is consumed, never a page context menu.
    app.dispatch_appkit_pointer(AppKitInput::PointerButton {
        position: at(start),
        button: 0,
        pressed: true,
    });
    app.dispatch_appkit_pointer(AppKitInput::PointerButton {
        position: at(start),
        button: 1,
        pressed: true,
    });
    assert!(
        app.resizable_input.press.is_some(),
        "drag survives a right press"
    );
}

#[test]
fn idle_ticks_report_a_toast_expiry_to_arm_then_ask_for_the_frame() {
    use std::time::{Duration, Instant};
    let mut core = Mikui::new();
    let registry = core.registry().clone();
    let tree = core.tree_mut();
    let mount = ToastViewport::default()
        .lower_to_tree(tree, tree.root(), &registry)
        .unwrap();
    let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    )));
    let expiry = Instant::now() + Duration::from_millis(80);
    WgpuApp::update_owner_frame(
        &app,
        || {},
        || {
            let mut app = app.borrow_mut();
            app.set_surface_size(600, 400, 1.0);
            app.push_toast(mount, ToastVariant::Info, "Saved", Some(expiry))
                .unwrap();
        },
    );
    WgpuApp::present_owner_frame(&app, |_| true);

    // The push raised a redraw request; the first post-frame tick owns it.
    let _ = app.borrow_mut().owner_tick();
    let (due, next) = app.borrow_mut().owner_tick();
    assert!(!due, "nothing has expired yet");
    assert!(next.is_some(), "the loop must arm a wake for the expiry");

    std::thread::sleep(Duration::from_millis(120));
    let (due, _) = app.borrow_mut().owner_tick();
    assert!(
        due,
        "the expired Toast asks for a frame while the loop is idle"
    );
}

#[test]
fn a_divider_key_released_into_an_editor_does_not_strand_the_next_press() {
    let (mut app, split) = divider_fixture();
    assert!(app.apply_tab_press(false));
    assert!(app.update_frame());
    app.appkit_key(KeyCode::Home.into(), true, false, false);
    assert_eq!(app.resizable_sizes(split), Some([25.0, 75.0]));
    // Focus moved to an editor, which consumed the release.
    app.release_held_key(KeyCode::Home.into());
    app.appkit_key(KeyCode::End.into(), true, false, false);
    app.release_held_key(KeyCode::End.into());
    app.appkit_key(KeyCode::Home.into(), true, false, false);
    assert_eq!(
        app.resizable_sizes(split),
        Some([25.0, 75.0]),
        "a fresh press after the swallowed release still resizes"
    );
}

#[test]
fn the_owned_loop_blinks_a_focused_caret_and_asks_for_the_next_phase() {
    use mikui_core::components::TextField;
    let core = Mikui::new().child(TextField::new("hi"));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let field = {
        let core = app.core().unwrap().borrow();
        core.tree().get(core.tree().root()).unwrap().children[0]
    };
    app.handle_text_field_focus_click(Some(field));
    app.owner_loop = true;
    let (first, deadline) = app.owner_tick();
    assert!(first, "the first phase is published");
    assert!(deadline.is_some(), "the next flip is armed, not polled");
    let (again, _) = app.owner_tick();
    assert!(!again, "no frame until the phase flips");
}

#[test]
fn a_pointer_outside_the_content_leaves_the_window() {
    let (app, mount) = owned_toast_fixture();
    let center = toast_center(&app.borrow(), mount);
    WgpuApp::present_owner_frame(&app, |_| true);
    let mut app = app.borrow_mut();
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved {
        position: at(center),
    });
    assert!(app.pointer.is_cursor_present());
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved {
        position: at(crate::types::Point::new(-20.0, -20.0)),
    });
    assert!(!app.pointer.is_cursor_present(), "stale hover is cleared");
}

#[test]
fn an_expired_toast_retry_is_consumed_and_a_redraw_request_is_honored() {
    use std::time::{Duration, Instant};
    let (app, _mount) = owned_toast_fixture();
    WgpuApp::present_owner_frame(&app, |_| true);
    let mut app = app.borrow_mut();
    // The Toast push and the presentation left one redraw request behind;
    // the first post-frame tick consumes it, as the shared owner does.
    let _ = app.owner_tick();
    let (due, _) = app.owner_tick();
    assert!(!due, "an idle app asks for nothing");

    // A retry whose delay has passed asks for one frame, then is gone, so a
    // frame that skips again re-arms it with a fresh delay.
    app.toasts.retry_at = Instant::now().checked_sub(Duration::from_millis(5));
    let (due, _) = app.owner_tick();
    assert!(due);
    assert!(app.toasts.retry_at.is_none());
    let (due, next) = app.owner_tick();
    assert!(
        !due && next.is_none(),
        "the overdue deadline is not replayed"
    );

    // A request raised by post-presentation hover reconciliation is a frame.
    app.request_redraw();
    assert!(app.owner_tick().0);
    assert!(!app.owner_tick().0);
}

#[test]
fn the_enabled_f6_theme_toggle_works_on_the_owned_keyboard_path() {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let light = *app.theme();
    app.appkit_key(KeyCode::F6.into(), true, false, false);
    assert_eq!(*app.theme(), light, "F6 does nothing until enabled");
    app.set_theme_toggle_enabled(true);
    app.appkit_key(KeyCode::F6.into(), true, false, false);
    app.appkit_key(KeyCode::F6.into(), false, false, false);
    assert_ne!(*app.theme(), light);
    app.appkit_key(KeyCode::F6.into(), true, true, false);
    assert_ne!(*app.theme(), light, "a held F6 does not strobe the theme");
}

#[test]
fn a_held_key_repeat_does_not_edit_the_control_focused_after_it_started() {
    let core = Mikui::new()
        .child(Textarea::new("ab"))
        .child(Textarea::new("ab"));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let nodes: Vec<NodeId> = {
        let core = app.core().unwrap().borrow();
        core.tree()
            .get(core.tree().root())
            .unwrap()
            .children
            .clone()
    };
    let value = |app: &WgpuApp, id: NodeId| {
        let core = app.core().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
            panic!("expected a Custom textarea")
        };
        props["value"].as_str().unwrap().to_string()
    };
    assert!(app.handle_text_field_focus_click(Some(nodes[0])));
    assert!(app.sync_focused_node_on_click(Some(nodes[0])));
    app.appkit_key_text(KeyCode::KeyX.into(), true, false, false, Some("x"));
    let first = value(&app, nodes[0]);
    assert!(
        first.contains('x'),
        "the first press typed into its own control"
    );

    app.appkit_key_text(KeyCode::KeyX.into(), true, true, false, Some("x"));
    assert!(
        value(&app, nodes[0]).len() > first.len(),
        "its own repeat still types"
    );

    // Focus moves while the key stays down.
    assert!(app.handle_text_field_focus_click(Some(nodes[1])));
    assert!(app.sync_focused_node_on_click(Some(nodes[1])));
    app.appkit_key_text(KeyCode::KeyX.into(), true, true, false, Some("x"));
    assert_eq!(value(&app, nodes[1]), "ab", "the repeat is not transferred");
}

#[test]
fn leaving_the_view_clears_hover_but_an_outside_drag_keeps_updating() {
    // Ordinary departure arrives as its own event.
    let (app, mount) = owned_toast_fixture();
    let center = toast_center(&app.borrow(), mount);
    WgpuApp::present_owner_frame(&app, |_| true);
    {
        let mut app = app.borrow_mut();
        app.dispatch_appkit_pointer(AppKitInput::PointerMoved {
            position: at(center),
        });
        assert!(app.pointer.is_cursor_present());
        app.dispatch_appkit_pointer(AppKitInput::PointerLeft);
        assert!(!app.pointer.is_cursor_present());
    }

    // A divider drag keeps its updates beyond the viewport.
    let (mut app, split) = divider_fixture();
    let start = divider_center(&app, split);
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved {
        position: at(start),
    });
    app.dispatch_appkit_pointer(AppKitInput::PointerButton {
        position: at(start),
        button: 0,
        pressed: true,
    });
    let beyond = crate::types::Point::new(start.x + 5000.0, start.y);
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved {
        position: at(beyond),
    });
    assert_eq!(app.resizable_sizes(split), Some([75.0, 25.0]));
    assert!(
        app.resizable_input.press.is_some(),
        "the drag still owns the pointer"
    );
}

#[test]
fn a_repeat_does_not_reach_a_menubar_focused_after_the_key_went_down() {
    use mikui_core::components::{Menubar, MenubarMenu};
    let core = Mikui::new().child(Textarea::new("ab")).child(
        Menubar::new("Commands")
            .menu(MenubarMenu::new("File").item("First").item("Last"))
            .menu(MenubarMenu::new("Edit").item("Undo")),
    );
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    let area = {
        let core = app.core().unwrap().borrow();
        core.tree().get(core.tree().root()).unwrap().children[0]
    };
    assert!(app.handle_text_field_focus_click(Some(area)));
    assert!(app.sync_focused_node_on_click(Some(area)));
    // The arrow goes down on the Textarea and stays held.
    app.appkit_key(KeyCode::ArrowRight.into(), true, false, false);
    // Focus moves onto the bar, whose File menu is then opened by a fresh key.
    assert!(app.apply_tab_press(false));
    assert_ne!(app.focused_node, Some(area));
    app.appkit_key(KeyCode::ArrowDown.into(), true, false, false);
    app.appkit_key(KeyCode::ArrowDown.into(), false, false, false);
    let bar = app.focused_node;
    let before = app.menubars.focus(bar);
    assert!(app.menubars.is_open(bar), "the File popup is open");

    // The held ArrowRight would move to the Edit menu if it reached the bar.
    app.appkit_key(KeyCode::ArrowRight.into(), true, true, false);
    assert_eq!(app.menubars.focus(bar), before, "model focus is unchanged");
    assert!(
        app.menubars.is_open(bar),
        "the popup is still the File menu"
    );

    // A fresh press is the user's, and does navigate.
    app.appkit_key(KeyCode::ArrowRight.into(), true, false, false);
    assert_ne!(app.menubars.focus(bar), before, "a fresh press still works");
}

#[test]
fn unmapped_keys_keep_distinct_identities_across_overlapping_presses() {
    // macOS codes 3 (F) and 5 (G) have no named KeyCode in the owned shell.
    let (f, g) = (
        crate::platform::physical_key_from_mac_code(3),
        crate::platform::physical_key_from_mac_code(5),
    );
    assert_ne!(f, g, "unmapped keys must not collapse into one identity");

    let core = Mikui::new()
        .child(Textarea::new("ab"))
        .child(Textarea::new("ab"));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let nodes: Vec<NodeId> = {
        let core = app.core().unwrap().borrow();
        core.tree()
            .get(core.tree().root())
            .unwrap()
            .children
            .clone()
    };
    let value = |app: &WgpuApp, id: NodeId| {
        let core = app.core().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
            panic!("expected a Custom textarea")
        };
        props["value"].as_str().unwrap().to_string()
    };
    let focus = |app: &mut WgpuApp, id: NodeId| {
        assert!(app.handle_text_field_focus_click(Some(id)));
        assert!(app.sync_focused_node_on_click(Some(id)));
    };
    focus(&mut app, nodes[0]);
    app.appkit_key_text(f, true, false, false, Some("f"));
    assert!(value(&app, nodes[0]).contains('f'));

    // G goes down in the second Textarea while F is still held.
    focus(&mut app, nodes[1]);
    app.appkit_key_text(g, true, false, false, Some("g"));
    assert!(value(&app, nodes[1]).contains('g'));

    // F's repeat belongs to the first Textarea, not the one that has focus.
    app.appkit_key_text(f, true, true, false, Some("f"));
    assert!(!value(&app, nodes[1]).contains('f'), "F did not transfer");

    // Releasing G does not release F's ownership.
    app.appkit_key_text(g, false, false, false, None);
    app.appkit_key_text(f, true, true, false, Some("f"));
    assert!(
        !value(&app, nodes[1]).contains('f'),
        "G's release is independent"
    );
    focus(&mut app, nodes[0]);
    let before = value(&app, nodes[0]).len();
    app.appkit_key_text(f, true, true, false, Some("f"));
    assert!(
        value(&app, nodes[0]).len() > before,
        "F still repeats at home"
    );
}

#[test]
fn the_owned_hosts_idle_turn_times_a_preview() {
    use mikui_core::components::{overlay, Button, Tooltip};
    use std::{cell::Cell, time::Duration};

    let core = Mikui::new().child(Tooltip::description(Button::new("Save"), "Saves it"));
    let trigger = overlay::hover_triggers(core.tree())[0];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let start = std::time::Instant::now();
    let elapsed = Rc::new(Cell::new(Duration::ZERO));
    let read = Rc::clone(&elapsed);
    app.clock = Clock(Some(Rc::new(move || start + read.get())));
    app.set_surface_size(600, 400, 1.0);
    app.update_frame();
    let open =
        |app: &WgpuApp| overlay::expanded(app.core.as_ref().unwrap().borrow().tree(), trigger);
    let center = app
        .hit_test_entries()
        .iter()
        .find(|hit| hit.node == trigger)
        .unwrap()
        .rect
        .center();
    app.pointer
        .update_cursor_raw(f64::from(center.x), f64::from(center.y));

    let (_, deadline) = app.owner_tick();
    assert_eq!(deadline, Some(start + Duration::from_millis(600)));
    assert!(!open(&app));
    elapsed.set(Duration::from_millis(600));
    let (due, deadline) = app.owner_tick();
    assert!(due && open(&app));
    assert_eq!(deadline, None);
}

/// The owned host has no redraw of its own for a highlight that is not in the
/// tree: each input must leave a frame to draw.
#[test]
fn the_owned_host_opens_a_context_menu_with_entries_and_repaints_its_hover() {
    use mikui_core::components::context_menu::ContextEntry;
    use mikui_core::components::ContextMenu;

    let chosen = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&chosen);
    let core = Mikui::new().child(
        ContextMenu::new("Target")
            .entries([
                ContextEntry::new("Copy"),
                ContextEntry::new("More").submenu([ContextEntry::new("Nested")]),
            ])
            .on_select(move |index| seen.borrow_mut().push(index)),
    );
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(600, 400, 1.0);
    app.update_frame();
    let hit = app.hit_test_entries()[0].clone();
    let button = |app: &mut WgpuApp, point, button, pressed| {
        app.dispatch_appkit_pointer(AppKitInput::PointerButton {
            position: at(point),
            button,
            pressed,
        });
    };
    button(&mut app, hit.rect.center(), 1, true);
    button(&mut app, hit.rect.center(), 1, false);
    assert!(app.update_frame(), "the menu is drawn");
    let open = app.rich_menus.open_context_menu(hit.node).expect("open");
    let more = open.root.rows[1].center();
    app.dispatch_appkit_pointer(AppKitInput::PointerMoved { position: at(more) });
    assert!(
        app.update_frame(),
        "the highlight and the submenu are drawn"
    );
    let open = app.rich_menus.open_context_menu(hit.node).expect("open");
    let nested = open.child.expect("a submenu").2.rows[0].center();
    button(&mut app, nested, 0, true);
    button(&mut app, nested, 0, false);
    assert_eq!(*chosen.borrow(), [1]);
    assert!(app.update_frame(), "the menu is gone");
    assert!(!app.rich_menus.is_open_on(hit.node));
}
