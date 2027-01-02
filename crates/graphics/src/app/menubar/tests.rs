use std::{cell::RefCell, rc::Rc, time::Instant};

use mikui_core::components::{Button, Menubar, MenubarMenu, Mikui, ScrollArea, View};

use super::*;
use crate::{Size, WgpuRendererRegistry};

type Selections = Rc<RefCell<Vec<(usize, usize, usize)>>>;

fn bar(owner: usize, seen: &Selections) -> Menubar {
    let seen = Rc::clone(seen);
    Menubar::new("Commands")
        .menu(
            MenubarMenu::new("File")
                .item("Same")
                .item_disabled("Unavailable")
                .item("Same"),
        )
        .menu(MenubarMenu::new("Edit").item("Same"))
        .menu(MenubarMenu::new("Share").item("Disabled").disabled(true))
        .menu(MenubarMenu::new("Help").item_disabled("Unavailable"))
        .on_select(move |selection| {
            seen.borrow_mut()
                .push((owner, selection.menu, selection.item))
        })
}

fn fixture() -> (WgpuApp, Vec<NodeId>, Selections) {
    let seen = Selections::default();
    let core = Mikui::new()
        .child(Button::new("Before").on_press(|| {}))
        .child(bar(0, &seen))
        .child(Button::new("Continue editing in the document").on_press({
            let seen = Rc::clone(&seen);
            move || seen.borrow_mut().push((9, 0, 0))
        }))
        .child(bar(1, &seen))
        .child(Menubar::new("Disabled").menu(MenubarMenu::new("Unavailable").disabled(true)))
        .child(Menubar::new("Empty"))
        .child(Button::new("After").on_press(|| {}));
    let ids = core
        .tree()
        .get(core.tree().root())
        .unwrap()
        .children
        .clone();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(500.0, 400.0));
    (app, ids, seen)
}

fn key(app: &mut WgpuApp, code: KeyCode) -> bool {
    let result = app.route_overlay_key(PhysicalKey::Code(code), true, false, false);
    if result == Some(true) {
        app.rebuild_scene_from_tree();
    }
    result.is_some()
}

fn escape(app: &mut WgpuApp, pressed: bool, repeat: bool, synthetic: bool) -> bool {
    let changed = app
        .route_overlay_key(
            PhysicalKey::Code(KeyCode::Escape),
            pressed,
            repeat,
            synthetic,
        )
        .expect("the dismissal sequence is consumed");
    if changed {
        app.rebuild_scene_from_tree();
    }
    changed
}

fn tab(app: &mut WgpuApp, reverse: bool) {
    app.shift_held = reverse;
    if !key(app, KeyCode::Tab) && app.apply_tab_press(reverse) {
        app.rebuild_scene_from_tree();
    }
}

fn trigger(app: &WgpuApp, node: NodeId, menu: usize) -> Point {
    let bar = app.hit_tests.iter().find(|hit| hit.node == node).unwrap();
    let core = app.core.as_ref().unwrap().borrow();
    let model = menubar::model(paint::props(core.tree(), node).unwrap());
    paint::Metrics {
        theme: &app.theme,
        text_system: app.text_system.as_ref(),
        font: app.text_field_font_id(),
    }
    .triggers(&model, bar.rect)
    .nth(menu)
    .unwrap()
    .center()
}

fn row(app: &WgpuApp, index: usize) -> Point {
    let popup = app.menubars.popup.as_ref().unwrap();
    let row_height = popup.rows.size.height / popup.count as f32;
    Point::new(
        popup.rows.center().x,
        popup.rows.origin.y + (index as f32 + 0.5) * row_height,
    )
}

fn press(app: &mut WgpuApp, point: Point) {
    if app.handle_mouse_press(point, Instant::now()) {
        app.rebuild_scene_from_tree();
    }
}

fn release(app: &mut WgpuApp, point: Point) {
    if app.handle_mouse_release(point) {
        app.rebuild_scene_from_tree();
    }
}

fn click(app: &mut WgpuApp, point: Point) {
    press(app, point);
    release(app, point);
}

#[cfg(feature = "slug")]
fn install_slug_font(app: &mut WgpuApp) -> mikui_text::FontId {
    use std::sync::Arc;
    let mut text = mikui_text::CompositeTextSystem::new();
    let face = text
        .register_sfnt_face(
            Arc::from(
                include_bytes!("../../../../text/tests/fixtures/lato/Lato-Regular.ttf").as_slice(),
            ),
            0,
        )
        .unwrap();
    app.set_text_system(Arc::new(text));
    app.set_slug_font_id(Some(face));
    app.rebuild_scene_from_tree();
    face
}

#[test]
fn drawer_shortcut_waits_for_the_menubar_popup_to_close() {
    use crate::sidebar::WgpuSidebar;

    let seen = Selections::default();
    let mut app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(WgpuSidebar::new("Navigation", bar(0, &seen), View::new()))
        .into_app();
    app.resize_scene_viewport(Size::new(640.0, 420.0));
    let sidebar = app.sidebar.as_ref().unwrap();
    let (toggle, panel) = (sidebar.trigger, sidebar.panel);
    assert!(app.activate_sidebar(toggle));
    app.rebuild_scene_from_tree();
    tab(&mut app, true); // Wrap from Close to the last drawer control.
    app.shift_held = false;
    let owner = app.focused_node.unwrap();
    assert!(key(&mut app, KeyCode::ArrowDown));

    let shortcut = mikui_core::platform::window_event::Key::Character("b".into());
    for (ctrl, cmd) in [(true, false), (false, true)] {
        app.ctrl_held = ctrl;
        app.cmd_held = cmd;
        assert!(!app.apply_sidebar_shortcut(&shortcut, false, false));
        assert_eq!(app.sidebar_modal(), Some(panel));
        assert_eq!(app.focused_node, Some(owner));
        assert!(app.menubars.is_open(Some(owner)));
    }
    app.ctrl_held = false;
    app.cmd_held = false;
    assert!(key(&mut app, KeyCode::Escape));
    assert_eq!(app.sidebar_modal(), Some(panel));
    assert_eq!(app.focused_node, Some(owner));
    assert!(app.menubars.popup.is_none());
    app.ctrl_held = true;
    assert!(app.apply_sidebar_shortcut(&shortcut, false, false));
    app.rebuild_scene_from_tree();
    assert_eq!(app.sidebar_modal(), None);
    assert_eq!(app.focused_node, Some(toggle));
    assert!(seen.borrow().is_empty());
}

#[test]
fn held_escape_cannot_dismiss_the_drawer_after_its_popup() {
    use crate::sidebar::WgpuSidebar;

    let seen = Selections::default();
    let mut app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(WgpuSidebar::new("Navigation", bar(0, &seen), View::new()))
        .into_app();
    app.resize_scene_viewport(Size::new(640.0, 420.0));
    let toggle = app.sidebar.as_ref().unwrap().trigger;
    assert!(app.activate_sidebar(toggle));
    app.rebuild_scene_from_tree();
    tab(&mut app, true);
    app.shift_held = false;
    let owner = app.focused_node;
    assert!(key(&mut app, KeyCode::ArrowDown));
    assert!(app.menubars.popup.is_some());

    assert!(escape(&mut app, true, false, false));
    assert!(app.menubars.popup.is_none());
    assert!(!escape(&mut app, true, true, false));
    app.ctrl_held = true;
    assert!(!escape(&mut app, true, true, false));
    app.ctrl_held = false;
    assert!(!escape(&mut app, true, false, true));
    assert!(!escape(&mut app, true, false, false));
    assert!(app.sidebar_modal().is_some());
    assert_eq!(app.focused_node, owner);
    assert!(!escape(&mut app, false, false, false));
    assert!(escape(&mut app, true, false, false));
    assert!(app.sidebar_modal().is_none());
    assert_eq!(app.focused_node, Some(toggle));
    assert!(seen.borrow().is_empty());
}

#[test]
fn sidebar_popup_owns_visible_rows_beyond_the_drawer_edge() {
    use crate::sidebar::WgpuSidebar;

    let seen = Selections::default();
    let commands = bar(0, &seen).menu(
        MenubarMenu::new("Export")
            .item_disabled("Unavailable")
            .item("Export the current document with all annotations"),
    );
    let background = Button::new("Background").on_press({
        let seen = Rc::clone(&seen);
        move || seen.borrow_mut().push((9, 0, 0))
    });
    let content = View::new().class("flex justify-center").child(background);
    let mut app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(WgpuSidebar::new("Navigation", commands, content))
        .into_app();
    #[cfg(feature = "slug")]
    install_slug_font(&mut app);
    app.resize_scene_viewport(Size::new(640.0, 420.0));
    let sidebar = app.sidebar.as_ref().unwrap();
    let (toggle, panel) = (sidebar.trigger, sidebar.panel);
    let (id, background) = {
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        let bar = tree
            .nodes()
            .find(|node| paint::props(tree, node.id).is_some())
            .unwrap();
        let button = tree.nodes().find(|node| {
            matches!(&node.kind, mikui_runtime::NodeKind::Button(props) if props.label == "Background")
        }).unwrap();
        (bar.id, button.id)
    };
    let center = |id| {
        app.hit_tests
            .iter()
            .find(|hit| hit.node == id)
            .unwrap()
            .rect
            .center()
    };
    let open = center(toggle);
    let backdrop = center(background);
    click(&mut app, open);
    let export = trigger(&app, id, 4);
    click(&mut app, export);
    let disabled = row(&app, 0);
    let command = row(&app, 1);
    assert!(app.sidebar_outside(command));
    assert_eq!(hit_entry(&app.hit_tests, command).unwrap().node, id);

    press(&mut app, command);
    assert!(seen.borrow().is_empty());
    release(&mut app, command);
    assert_eq!(*seen.borrow(), [(0, 4, 1)]);
    assert_eq!(app.sidebar_modal(), Some(panel));
    assert_eq!(app.focused_node, Some(id));
    assert_eq!(app.menubars.focus(Some(id)), Some(MenubarFocus::Trigger(4)));
    assert!(app.menubars.popup.is_none());

    click(&mut app, export);
    click(&mut app, disabled);
    let popup = app.menubars.popup.as_ref().unwrap();
    let padding = Point::new(command.x, popup.rect.origin.y + 2.0);
    assert!(popup.item_at(padding).is_none());
    click(&mut app, padding);
    assert!(app.menubars.popup.is_some());
    assert_eq!(app.sidebar_modal(), Some(panel));
    press(&mut app, command);
    assert!(key(&mut app, KeyCode::Escape));
    release(&mut app, command);
    assert!(app.menubars.popup.is_none());
    assert_eq!(app.focused_node, Some(id));
    assert_eq!(app.sidebar_modal(), Some(panel));

    click(&mut app, export);
    assert!(app.sidebar_outside(backdrop), "background at {backdrop:?}");
    assert!(!app.menubars.popup.as_ref().unwrap().contains(backdrop));
    press(&mut app, backdrop);
    assert!(app.sidebar_modal().is_none());
    assert!(app.menubars.popup.is_none());
    assert!(!app.handle_mouse_release(backdrop));
    assert_eq!(app.focused_node, Some(toggle));
    assert_eq!(*seen.borrow(), [(0, 4, 1)]);
    click(&mut app, backdrop);
    assert_eq!(*seen.borrow(), [(0, 4, 1), (9, 0, 0)]);
}

#[test]
fn native_focus_roves_and_tab_traverses_each_bar_once() {
    let (mut app, ids, seen) = fixture();
    assert_eq!(app.focus_order(), [ids[0], ids[1], ids[2], ids[3], ids[6]]);
    tab(&mut app, false);
    tab(&mut app, false);
    assert_eq!(app.focused_node, Some(ids[1]));
    let first = trigger(&app, ids[1], 0);
    assert!(app.scene.primitives.iter().any(|primitive| {
        matches!(primitive, crate::scene::Primitive::Quad(quad)
            if quad.stroke.is_some_and(|stroke| stroke.color == app.theme.tokens.primary_ring)
                && rect_contains(quad.rect, first))
    }));
    assert!(key(&mut app, KeyCode::ArrowLeft));
    assert_eq!(
        app.menubars.focus(app.focused_node),
        Some(MenubarFocus::Trigger(3))
    );
    assert!(key(&mut app, KeyCode::ArrowDown));
    assert_eq!(
        app.menubars.focus(app.focused_node),
        Some(MenubarFocus::Popup(3))
    );
    assert!(key(&mut app, KeyCode::Enter));
    assert!(seen.borrow().is_empty());
    assert!(key(&mut app, KeyCode::ArrowRight));
    assert!(key(&mut app, KeyCode::End));
    assert_eq!(
        app.menubars.focus(app.focused_node),
        Some(MenubarFocus::Item(MenubarSelection { menu: 0, item: 2 }))
    );
    assert!(key(&mut app, KeyCode::Space));
    assert_eq!(*seen.borrow(), [(0, 0, 2)]);
    assert!(app.menubars.popup.is_none());
    assert_eq!(
        app.menubars.focus(app.focused_node),
        Some(MenubarFocus::Trigger(0))
    );
    assert_eq!(
        app.route_overlay_key(PhysicalKey::Code(KeyCode::Space), true, true, false),
        Some(false)
    );

    key(&mut app, KeyCode::ArrowUp);
    key(&mut app, KeyCode::Escape);
    assert!(app.menubars.popup.is_none());
    assert_eq!(app.focused_node, Some(ids[1]));
    key(&mut app, KeyCode::Enter);
    tab(&mut app, false);
    assert!(app.menubars.popup.is_none());
    assert_eq!(app.focused_node, Some(ids[2]));
    tab(&mut app, false);
    key(&mut app, KeyCode::Enter);
    tab(&mut app, true);
    assert!(app.menubars.popup.is_none());
    assert_eq!(app.focused_node, Some(ids[2]));
    tab(&mut app, true);
    assert_eq!(
        app.menubars.focus(app.focused_node),
        Some(MenubarFocus::Trigger(0))
    );
}

#[test]
fn navigation_preview_and_menubar_share_focus_and_pointer_ownership() {
    use crate::components::WgpuNavigationMenu;
    use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu};

    let seen = Selections::default();
    let core = Mikui::new().child(bar(0, &seen));
    let root = core.tree().root();
    let commands = core.tree().get(root).unwrap().children[0];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let menu = app
        .mount_navigation_menu(
            root,
            "Navigation",
            "",
            WgpuNavigationMenu::new(
                NavigationMenu::new(vec![NavigationItem::Group {
                    label: "Learn".into(),
                    links: vec![NavigationLink::new("Documentation", "/docs")],
                }]),
                false,
            ),
            |_, _, _| panic!("unexpected navigation"),
        )
        .unwrap();
    app.resize_scene_viewport(Size::new(640.0, 400.0));
    let [learn, docs]: [NodeId; 2] = app
        .core()
        .unwrap()
        .borrow()
        .tree()
        .get(menu)
        .unwrap()
        .children
        .clone()
        .try_into()
        .unwrap();
    assert_eq!(app.focus_order(), [commands, learn]);
    tab(&mut app, false);
    let point = app
        .hit_tests
        .iter()
        .find(|hit| hit.node == learn)
        .unwrap()
        .rect
        .center();
    app.pointer
        .update_cursor_raw(point.x.into(), point.y.into());
    assert!(app.update_navigation_hover());
    app.rebuild_scene_from_tree();
    assert_eq!(app.focus_order(), [commands, learn, docs]);

    // The pointer is still over Learn when the keyboard opens File.
    assert!(key(&mut app, KeyCode::ArrowDown));
    assert!(app.menubars.popup.is_some());
    assert_eq!(app.focus_order(), [commands, learn]);
    assert!(!app.update_navigation_hover());

    // A single outside click both dismisses File and pins Learn.
    click(&mut app, point);
    assert!(app.menubars.popup.is_none());
    assert_eq!(app.focused_node, Some(learn));
    assert_eq!(app.focus_order(), [commands, learn, docs]);
    let file = trigger(&app, commands, 0);
    click(&mut app, file);
    assert_eq!(app.focus_order(), [commands, learn]);
    let item = row(&app, 0);
    press(&mut app, item);
    tab(&mut app, false);
    release(&mut app, item);
    assert_eq!(app.focused_node, Some(learn));
    assert!(app.menubars.popup.is_none());
    assert!(seen.borrow().is_empty());
}

#[test]
fn window_blur_cancels_the_command_and_continues_to_other_input_owners() {
    let (mut app, ids, seen) = fixture();
    let file = trigger(&app, ids[1], 0);
    click(&mut app, file);
    let item = row(&app, 0);
    press(&mut app, item);
    assert!(!app.route_menubar_event(&WindowEvent::Focused(false)));
    assert!(app.menubars.popup.is_none());
    assert!(app.redraw_requested);
    release(&mut app, item);
    assert!(seen.borrow().is_empty());
    assert_eq!(app.focused_node, Some(ids[1]));
}

#[test]
fn shortcuts_synthetic_presses_and_releases_cannot_select_a_command() {
    let (mut app, ids, seen) = fixture();
    let file = trigger(&app, ids[1], 0);
    click(&mut app, file);
    let enter = PhysicalKey::Code(KeyCode::Enter);
    assert_eq!(app.route_overlay_key(enter, false, false, false), None);
    assert_eq!(app.route_overlay_key(enter, true, false, true), None);
    for (ctrl, cmd, alt) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        (app.ctrl_held, app.cmd_held, app.alt_held) = (ctrl, cmd, alt);
        assert!(!key(&mut app, KeyCode::Enter));
    }
    assert!(seen.borrow().is_empty());
    app.alt_held = false;
    assert!(key(&mut app, KeyCode::NumpadEnter));
    assert_eq!(*seen.borrow(), [(0, 0, 0)]);
}

#[test]
fn pointer_switches_owned_menus_and_dispatches_only_matching_enabled_rows() {
    let (mut app, ids, seen) = fixture();
    let file = trigger(&app, ids[1], 0);
    let edit = trigger(&app, ids[1], 1);
    let share = trigger(&app, ids[1], 2);
    let other_file = trigger(&app, ids[3], 0);
    assert!(!app.hover_menubar(edit));
    click(&mut app, share);
    assert!(app.menubars.popup.is_none());
    click(&mut app, file);
    assert_eq!(app.focused_node, Some(ids[1]));
    assert!(!app.hover_menubar(share));
    let disabled = row(&app, 1);
    click(&mut app, disabled);
    assert!(seen.borrow().is_empty());
    assert_eq!(app.menubars.popup.as_ref().unwrap().menu, 0);

    let first = row(&app, 0);
    let third = row(&app, 2);
    press(&mut app, first);
    release(&mut app, third);
    assert!(seen.borrow().is_empty());
    assert!(app.hover_menubar(third));
    assert_eq!(
        app.menubars.focus(app.focused_node),
        Some(MenubarFocus::Item(MenubarSelection { menu: 0, item: 2 }))
    );
    press(&mut app, third);
    // Switch away and back before release. The original gesture is stale.
    assert!(app.hover_menubar(edit));
    app.rebuild_scene_from_tree();
    assert_eq!(app.menubars.popup.as_ref().unwrap().menu, 1);
    assert!(app.hover_menubar(file));
    app.rebuild_scene_from_tree();
    release(&mut app, third);
    assert!(seen.borrow().is_empty());

    click(&mut app, third);
    assert_eq!(*seen.borrow(), [(0, 0, 2)]);
    assert!(app.menubars.popup.is_none());
    click(&mut app, other_file);
    let other = row(&app, 0);
    click(&mut app, other);
    assert_eq!(*seen.borrow(), [(0, 0, 2), (1, 0, 0)]);
    assert_eq!(app.focused_node, Some(ids[3]));
    click(&mut app, other_file);
    click(&mut app, other_file);
    assert!(app.menubars.popup.is_none());
}

#[test]
fn popup_blocks_the_page_and_outside_press_dismisses_without_stealing_focus() {
    let (mut app, ids, seen) = fixture();
    let file = trigger(&app, ids[1], 0);
    let page = app
        .hit_tests
        .iter()
        .find(|hit| hit.node == ids[2])
        .unwrap()
        .rect;
    click(&mut app, file);
    let popup = app.menubars.popup.as_ref().unwrap();
    let disabled_or_padding = Point::new(popup.rect.origin.x + 8.0, popup.rect.origin.y + 2.0);
    assert!(page.intersect(popup.rect).size.height > 0.0);
    assert!(crate::pointer::hit_test(&app.hit_tests, disabled_or_padding).is_none());
    click(&mut app, disabled_or_padding);
    assert_eq!(app.focused_node, Some(ids[1]));
    assert!(app.menubars.popup.is_some());

    let outside = Point::new(page.width_end() - 6.0, page.center().y);
    assert!(!app.menubars.popup.as_ref().unwrap().contains(outside));
    click(&mut app, outside);
    assert!(app.menubars.popup.is_none());
    assert_eq!(*seen.borrow(), [(9, 0, 0)]);
    assert_ne!(app.focused_node, Some(ids[1]));
    seen.borrow_mut().clear();

    click(&mut app, file);
    let enabled = row(&app, 0);
    press(&mut app, enabled);
    app.handle_cursor_left();
    release(&mut app, enabled);
    assert!(seen.borrow().is_empty());
    assert!(app.menubars.close(app.focused_node)); // window deactivation
    app.rebuild_scene_from_tree();
    assert_eq!(app.focused_node, Some(ids[1]));
    assert!(app.menubars.popup.is_none());
}

#[test]
fn resize_reanchors_the_popup_and_cancels_the_old_pointer_gesture() {
    let seen = Selections::default();
    let core = Mikui::new().child(
        View::new()
            .class("flex flex-col items-center")
            .child(View::new().class("h-28 shrink-0"))
            .child(bar(0, &seen)),
    );
    let root = core.tree().get(core.tree().root()).unwrap().children[0];
    let id = core.tree().get(root).unwrap().children[1];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(600.0, 360.0));
    let edit = trigger(&app, id, 1);
    click(&mut app, edit);
    let old = app.menubars.popup.as_ref().unwrap().rect;
    assert!(old.origin.y > edit.y);
    let stale = row(&app, 0);
    press(&mut app, stale);

    app.resize_scene_viewport(Size::new(148.0, 164.0));
    let popup = app.menubars.popup.as_ref().unwrap();
    assert_eq!(popup.menu, 1);
    assert!(popup.rect.origin.x < old.origin.x);
    assert!(popup.rect.width_end() <= 148.0);
    assert!(popup.rect.height_end() < trigger(&app, id, 1).y);
    let current = row(&app, 0);
    release(&mut app, current);
    assert!(seen.borrow().is_empty());
    click(&mut app, current);
    assert_eq!(*seen.borrow(), [(0, 1, 0)]);

    // A short viewport keeps navigation and pointer targets aligned
    // when there is room to show only part of the command list.
    let mut app = WgpuApp::with_app_tree(
        Mikui::new().child(bar(0, &seen)),
        WgpuRendererRegistry::with_defaults(),
    );
    app.resize_scene_viewport(Size::new(148.0, 76.0));
    tab(&mut app, false);
    key(&mut app, KeyCode::ArrowDown);
    key(&mut app, KeyCode::End);
    let popup = app.menubars.popup.as_ref().unwrap();
    assert_eq!((popup.first, popup.count), (2, 1));
    let last = row(&app, 0);
    click(&mut app, last);
    assert_eq!(*seen.borrow(), [(0, 1, 0), (0, 0, 2)]);
}

#[test]
fn scrolling_an_anchor_out_of_view_retires_its_popup() {
    let seen = Selections::default();
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("h-20")
            .child(bar(0, &seen).class("shrink-0"))
            .child(View::new().class("h-48 shrink-0")),
    );
    let area = core.tree().get(core.tree().root()).unwrap().children[0];
    let id = core.tree().get(area).unwrap().children[0];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(420.0, 300.0));
    let file = trigger(&app, id, 0);
    click(&mut app, file);
    let popup = app.menubars.popup.as_ref().unwrap();
    assert!(popup.rect.height_end() > app.scroll_viewports[&area].rect.height_end());
    let first = row(&app, 0);
    app.pointer
        .update_cursor_raw(first.x.into(), first.y.into());
    assert!(!app.apply_wheel_to_scroll_area(
        mikui_core::platform::window_event::MouseScrollDelta::LineDelta(0.0, -1.0)
    ));
    app.scroll_offsets.insert(area, 120.0);
    app.rebuild_scene_from_tree();
    assert!(app.menubars.popup.is_none());
    assert_eq!(
        app.menubars.focus(app.focused_node),
        Some(MenubarFocus::Trigger(0))
    );
}

#[test]
fn a_trigger_hidden_in_a_rounded_scroll_corner_cannot_anchor_a_popup() {
    let (mut app, ids, _) = fixture();
    let id = ids[1];
    let file = trigger(&app, id, 0);
    press(&mut app, file);
    assert!(app.handle_mouse_release(file));
    let mut hits = app.hit_tests.clone();
    let hit = hits.iter_mut().find(|hit| hit.node == id).unwrap();
    let clip = Rect::new(
        Point::new(hit.rect.origin.x - 99.0, hit.rect.origin.y - 99.0),
        Size::new(100.0, 100.0),
    );
    hit.clip_rect = Some(clip);
    hit.rounded_clip = Some(std::sync::Arc::new(vec![(
        clip,
        crate::types::CornerRadii::all(20.0),
    )]));
    let backdrop = app.chrome_backdrop();
    let metrics = paint::Metrics {
        theme: &app.theme,
        text_system: app.text_system.as_ref(),
        font: app.text_field_font_id(),
    };
    assert!(app
        .menubars
        .paint_popup(&mut app.scene, &mut hits, &metrics, Some(id), backdrop));
    assert!(app.menubars.popup.is_none());
    assert_eq!(app.menubars.focus(Some(id)), Some(MenubarFocus::Trigger(0)));
}

#[test]
fn opening_a_modal_retires_the_popup_and_preserves_modal_priority() {
    use mikui_core::components::{alert_dialog, AlertDialog};

    let seen = Selections::default();
    let core = Mikui::new()
        .child(bar(0, &seen))
        .child(AlertDialog::new("Delete"));
    let id = core.tree().get(core.tree().root()).unwrap().children[0];
    let dialog = core
        .tree()
        .nodes()
        .find(|node| {
            matches!(&node.kind, mikui_runtime::NodeKind::Custom { type_name, .. }
            if type_name == "alert_dialog_trigger")
        })
        .unwrap()
        .id;
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(420.0, 300.0));
    let file = trigger(&app, id, 0);
    click(&mut app, file);
    let first = row(&app, 0);
    press(&mut app, first);
    assert!(alert_dialog::open_alert_dialog(
        app.core.as_ref().unwrap().borrow_mut().tree_mut(),
        dialog,
    ));
    app.rebuild_scene_from_tree();
    assert!(app.menubars.popup.is_none());
    assert!(!key(&mut app, KeyCode::Enter));
    release(&mut app, first);
    assert!(seen.borrow().is_empty());
    tab(&mut app, false);
    assert!(app.focus_order().contains(&app.focused_node.unwrap()));
    assert_ne!(app.focused_node, Some(id));
}

#[cfg(feature = "gpu-tests")]
#[test]
fn retained_scene_draws_and_removes_the_popup_on_the_gpu() {
    use crate::{capture_scene_rgba, OffscreenRenderer};

    let (mut app, ids, seen) = fixture();
    let gpu = OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, 500, 400).unwrap();
    #[cfg(target_os = "macos")]
    assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
    #[cfg(feature = "slug")]
    let font = Some(install_slug_font(&mut app));
    #[cfg(not(feature = "slug"))]
    let font = None;
    let capture = |app: &WgpuApp, font| {
        capture_scene_rgba(&gpu, &app.scene, app.text_system.as_ref(), font).unwrap()
    };
    let file = trigger(&app, ids[1], 0);
    click(&mut app, file);
    let open = capture(&app, font);
    let popup = app.menubars.popup.as_ref().unwrap().rect;
    let changed = |other: &[u8]| {
        (popup.origin.y.ceil() as usize..popup.height_end().floor() as usize)
            .map(|y| {
                let first = (y * 500 + popup.origin.x.ceil() as usize) * 4;
                let last = (y * 500 + popup.width_end().floor() as usize) * 4;
                open[first..last]
                    .iter()
                    .zip(&other[first..last])
                    .filter(|(a, b)| a != b)
                    .count()
            })
            .sum::<usize>()
    };
    #[cfg(feature = "slug")]
    assert!(
        changed(&capture(&app, None)) > 0,
        "Slug changes the popup labels"
    );
    key(&mut app, KeyCode::Escape);
    assert!(
        changed(&capture(&app, font)) > 100,
        "Escape removes the painted popup"
    );
    key(&mut app, KeyCode::ArrowUp);
    let last = row(&app, 2);
    click(&mut app, last);
    assert_eq!(*seen.borrow(), [(0, 0, 2)]);
    assert!(app.menubars.overlays.is_empty());
}

#[test]
fn replacing_live_props_cancels_a_pending_selection() {
    let (mut app, ids, seen) = fixture();
    let file = trigger(&app, ids[1], 0);
    click(&mut app, file);
    let first = row(&app, 0);
    press(&mut app, first);
    {
        let mut core = app.core.as_ref().unwrap().borrow_mut();
        let tree = core.tree_mut();
        let mut props = paint::props(tree, ids[1]).unwrap().clone();
        props["actions"][0][0] = props["actions"][0][2].clone();
        assert!(tree.set_custom_props(ids[1], &props));
    }
    release(&mut app, first);
    assert!(seen.borrow().is_empty());
    app.rebuild_scene_from_tree();
    assert!(app.menubars.popup.is_none());
}

#[test]
fn live_local_and_remote_commands_can_mutate_the_tree_and_unmount() {
    let (mut app, ids, seen) = fixture();
    let id = ids[1];
    let core = Rc::clone(app.core().unwrap());
    let weak = Rc::downgrade(&core);
    let calls = Rc::clone(&seen);
    {
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let remote = tree.actions_mut().register_remote();
        tree.actions_mut().set_remote_hook(move |tree, action| {
            assert_eq!(action, remote);
            calls.borrow_mut().push((0, 0, 2));
            tree.remove_node(id).unwrap();
        });
        let local = tree.actions_mut().register_local(move |ctx| {
            let core = weak.upgrade().unwrap();
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let mut props = paint::props(tree, id).unwrap().clone();
            props["actions"][0][2] = serde_json::json!(remote);
            assert!(tree.set_custom_props(id, &props));
            ctx.mark_dirty();
        });
        let mut props = paint::props(tree, id).unwrap().clone();
        props["actions"][0][0] = serde_json::json!(local);
        tree.set_custom_props(id, &props);
    }
    app.rebuild_scene_from_tree();
    let file = trigger(&app, id, 0);
    click(&mut app, file);
    let first = row(&app, 0);
    click(&mut app, first);
    assert_eq!(app.focused_node, Some(id));
    assert!(app.menubars.overlays.is_empty());
    assert!(key(&mut app, KeyCode::ArrowUp));
    assert!(key(&mut app, KeyCode::Enter));
    assert_eq!(*seen.borrow(), [(0, 0, 2)]);
    assert!(core.borrow().tree().get(id).is_none());
    assert_eq!(app.focused_node, None);
    assert!(app.menubars.overlays.is_empty());
    assert!(!key(&mut app, KeyCode::Enter));
}

#[test]
fn a_hidden_or_fully_clipped_command_cannot_fire() {
    let (mut app, ids, seen) = fixture();
    let id = ids[1];
    let file = trigger(&app, id, 0);
    click(&mut app, file);
    let first = row(&app, 0);
    press(&mut app, first);
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_class(id, "hidden")
        .unwrap();
    release(&mut app, first);
    assert!(!key(&mut app, KeyCode::Enter));
    app.rebuild_scene_from_tree();
    assert_eq!(app.focused_node, None);
    assert!(app.menubars.overlays.is_empty());
    assert!(seen.borrow().is_empty());

    let mut app = WgpuApp::with_app_tree(
        Mikui::new().child(bar(0, &seen)),
        WgpuRendererRegistry::with_defaults(),
    );
    app.resize_scene_viewport(Size::new(200.0, 24.0));
    tab(&mut app, false);
    key(&mut app, KeyCode::ArrowDown);
    key(&mut app, KeyCode::Enter);
    assert!(app.menubars.popup.is_none());
    assert!(app.menubars.overlays.is_empty());
    assert!(seen.borrow().is_empty());
}

#[test]
fn short_popup_owns_wheel_and_selects_the_last_row_without_keys() {
    use mikui_core::platform::window_event::MouseScrollDelta::{LineDelta, PixelDelta};

    let seen = Selections::default();
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("h-20")
            .child(bar(0, &seen).class("shrink-0"))
            .child(View::new().class("h-48 shrink-0")),
    );
    let area = core.tree().get(core.tree().root()).unwrap().children[0];
    let id = core.tree().get(area).unwrap().children[0];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(148.0, 76.0));
    let file = trigger(&app, id, 0);
    click(&mut app, file);
    let popup = app.menubars.popup.as_ref().unwrap();
    assert_eq!((popup.first, popup.count), (0, 1));
    let point = row(&app, 0);
    assert_eq!(app.scroll_area_at(point).unwrap().0, area);
    app.pointer
        .update_cursor_raw(point.x.into(), point.y.into());
    let wheel = |app: &mut WgpuApp, delta, expected| {
        if app.apply_wheel_to_scroll_area(delta) {
            app.rebuild_scene_from_tree();
        }
        let popup = app.menubars.popup.as_ref().unwrap();
        assert_eq!(popup.first, expected);
        assert_eq!(popup.item_at(point).unwrap().item, expected);
        assert_eq!(
            app.scroll_offsets.get(&area).copied().unwrap_or_default(),
            0.0
        );
    };

    // A round trip while held must not reactivate the original press.
    press(&mut app, point);
    wheel(&mut app, LineDelta(0.0, -1.0), 1);
    wheel(&mut app, LineDelta(0.0, 1.0), 0);
    release(&mut app, point);
    assert!(seen.borrow().is_empty());

    wheel(&mut app, LineDelta(0.0, -1.0), 1);
    click(&mut app, point);
    assert!(seen.borrow().is_empty());
    let height = app.menubars.popup.as_ref().unwrap().rows.size.height;
    let pixels = PixelDelta(crate::platform::PhysicalPosition::new(
        0.0,
        -f64::from(height) / 3.0,
    ));
    wheel(&mut app, pixels, 1);
    wheel(&mut app, pixels, 2);
    wheel(&mut app, LineDelta(0.0, -1.0), 2);
    click(&mut app, point);
    assert_eq!(*seen.borrow(), [(0, 0, 2)]);
    assert!(app.menubars.popup.is_none());
}

#[test]
fn keyboard_reveals_focus_without_firing_a_scrolled_out_command() {
    let seen = Selections::default();
    let core = Mikui::new().child(bar(0, &seen));
    let id = core.tree().get(core.tree().root()).unwrap().children[0];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(148.0, 76.0));
    let file = trigger(&app, id, 0);
    click(&mut app, file);
    let point = row(&app, 0);
    app.pointer
        .update_cursor_raw(point.x.into(), point.y.into());
    assert!(app.apply_wheel_to_scroll_area(
        mikui_core::platform::window_event::MouseScrollDelta::LineDelta(0.0, -1.0)
    ));
    app.rebuild_scene_from_tree();
    assert_eq!(app.menubars.popup.as_ref().unwrap().first, 1);
    assert!(key(&mut app, KeyCode::Enter));
    assert!(seen.borrow().is_empty());
    assert_eq!(app.menubars.popup.as_ref().unwrap().first, 0);
    assert!(key(&mut app, KeyCode::ArrowDown));
    assert_eq!(app.menubars.popup.as_ref().unwrap().first, 2);
    assert!(key(&mut app, KeyCode::Enter));
    assert_eq!(*seen.borrow(), [(0, 0, 2)]);
}

#[test]
fn claimed_press_separates_text_field_clicks_even_if_the_trigger_is_disabled() {
    use mikui_core::components::TextField;
    use std::time::Duration;

    let core = Mikui::new()
        .child(TextField::new("hello world"))
        .child(bar(0, &Selections::default()));
    let ids = core
        .tree()
        .get(core.tree().root())
        .unwrap()
        .children
        .clone();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(500.0, 400.0));
    let field = app
        .hit_tests
        .iter()
        .find(|hit| hit.node == ids[0])
        .unwrap()
        .rect;
    let point = field.inset(app.theme.input(true).padding).origin;
    let disabled = trigger(&app, ids[1], 2);
    let now = Instant::now();
    app.handle_mouse_press(point, now);
    release(&mut app, point);
    assert_eq!(app.last_press.unwrap().3, 1);
    click(&mut app, disabled);
    app.handle_mouse_press(point, now + Duration::from_millis(50));
    assert!(
        app.text_field_drag.is_some(),
        "a fresh click starts a caret drag"
    );
    release(&mut app, point);
    app.handle_mouse_press(point, now + Duration::from_millis(100));
    assert_eq!(app.last_press.unwrap().3, 2);
    assert!(app.text_field_drag.is_none());
    release(&mut app, point);
}

#[test]
fn only_the_native_owner_supplies_menubar_layout_and_hits() {
    use crate::walker::{walk_app_tree, walk_app_tree_windowed, WalkOptions};
    use crate::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
    use std::cell::Cell;

    struct Custom(Rc<Cell<usize>>);
    impl WgpuRenderable for Custom {
        fn type_name(&self) -> &str {
            menubar::TYPE_NAME
        }
        fn render(
            &self,
            _: &mikui_runtime::Node,
            _: &Value,
            _: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, mikui_core::error::MikuiError> {
            self.0.set(self.0.get() + 1);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    let mut core = Mikui::new().child(bar(0, &Selections::default()));
    let id = core.tree().get(core.tree().root()).unwrap().children[0];
    let mut registry = WgpuRendererRegistry::with_defaults();
    let options = WalkOptions {
        viewport: Size::new(500.0, 400.0),
        theme: crate::WgpuTheme::default(),
        text_system: &mikui_text::BitmapTextSystem::new(),
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &HashMap::new(),
        hovered_node: None,
        armed_node: None,
        focused_node: Some(id),
        root_backdrop: None,
        blend_space: crate::components::BlendSpace::Linear,
    };
    // Canvas uses the public windowed walk, even with no cache.
    for out in [
        walk_app_tree(core.tree(), &registry, &options).unwrap(),
        walk_app_tree_windowed(core.tree_mut(), &registry, &options, None)
            .unwrap()
            .0,
    ] {
        assert!(out.hit_tests.is_empty());
        assert!(!out
            .scene
            .primitives
            .iter()
            .any(|p| matches!(p, crate::scene::Primitive::Text(_))));
        assert_eq!(
            out.layouts
                .iter()
                .find(|layout| layout.node == id)
                .unwrap()
                .rect
                .size
                .height,
            0.0
        );
    }
    let renders = Rc::new(Cell::new(0));
    registry.register(Custom(Rc::clone(&renders)));
    walk_app_tree_windowed(core.tree_mut(), &registry, &options, None).unwrap();
    assert_eq!(renders.get(), 1);
    let mut app = WgpuApp::with_app_tree(core, registry);
    app.resize_scene_viewport(options.viewport);
    assert!(renders.get() > 1);
    assert!(app.hit_tests.is_empty());
    assert!(app.focus_order().is_empty());
}

mod coexistence;
