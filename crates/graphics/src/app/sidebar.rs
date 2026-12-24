use crate::platform::Key;
use mikui_core::components::alert_dialog;
use mikui_runtime::{AppTree, NodeId, NodeKind};

use super::WgpuApp;
use crate::sidebar::{contains, MountedSidebar};
use crate::{types::rect_contains, Point};

impl WgpuApp {
    pub(super) fn sync_sidebar(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let removed = self
            .sidebar
            .as_ref()
            .is_some_and(|sidebar| !sidebar.is_live(core.borrow().tree()));
        if removed {
            self.sidebar = None;
            self.cancel_pending_gestures();
            let stale_focus = self
                .interaction
                .focused_node
                .is_some_and(|id| core.borrow().tree().get(id).is_none());
            if stale_focus {
                self.blur_focused_text_field();
                self.set_focused_node(None);
            }
        }
        let (was_modal, was_in_panel, changed) = {
            let core = core.borrow();
            let tree = core.tree();
            let mounted = self.sidebar.is_none();
            if mounted {
                self.sidebar = MountedSidebar::find(tree);
            }
            let Some(sidebar) = &mut self.sidebar else {
                return;
            };
            let was_modal = sidebar.is_modal();
            let was_in_panel = self
                .interaction
                .focused_node
                .is_some_and(|id| contains(tree, sidebar.panel, id));
            let mode_changed = sidebar.update_mode(self.scene.viewport.width);
            let suspension_changed = sidebar.sync_suspension(tree);
            let changed = mounted || mode_changed || suspension_changed;
            (was_modal, was_in_panel, changed)
        };
        if !changed {
            return;
        }
        let sidebar = self.sidebar.as_ref().expect("mounted Sidebar");
        let mut dismissed_dialog = false;
        {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            sidebar.project(tree);
            // A dialog in hidden navigation would still own Tab and pointer input.
            if !sidebar.is_open() {
                for trigger in alert_dialog::open_trigger_ids(tree) {
                    if contains(tree, sidebar.panel, trigger) {
                        dismissed_dialog |= alert_dialog::close_alert_dialog(tree, trigger);
                    }
                }
            }
        }
        let target = if sidebar.is_modal() && !was_in_panel {
            Some(sidebar.close)
        } else if dismissed_dialog
            || (was_in_panel && !sidebar.is_open())
            || (was_modal && self.interaction.focused_node == Some(sidebar.close))
        {
            Some(sidebar.trigger)
        } else {
            None
        };
        self.cancel_pending_gestures();
        if let Some(target) = target {
            self.focus_sidebar_button(target);
        }
    }

    pub(super) fn sidebar_modal(&self) -> Option<NodeId> {
        self.sidebar
            .as_ref()
            .filter(|sidebar| sidebar.is_modal())
            .map(|sidebar| sidebar.panel)
    }

    pub(super) fn sidebar_allows(&self, tree: &AppTree, id: NodeId) -> bool {
        self.sidebar_modal()
            .is_none_or(|panel| contains(tree, panel, id))
    }

    pub(super) fn sidebar_outside(&self, cursor: Point) -> bool {
        self.sidebar_modal().is_some_and(|panel| {
            self.layouts
                .iter()
                .find(|layout| layout.node == panel)
                .is_some_and(|layout| !rect_contains(layout.rect, cursor))
        })
    }

    pub(super) fn activate_sidebar(&mut self, node: NodeId) -> bool {
        let Some(sidebar) = self.sidebar.as_ref() else {
            return false;
        };
        if sidebar.owns_button(node) {
            return self.toggle_sidebar();
        }
        false
    }

    pub(super) fn close_sidebar_modal(&mut self) -> bool {
        self.sidebar_modal().is_some() && self.toggle_sidebar()
    }

    pub(super) fn has_open_alert_dialog(&self) -> bool {
        self.core
            .as_ref()
            .is_some_and(|core| !alert_dialog::open_trigger_ids(core.borrow().tree()).is_empty())
    }

    fn toggle_sidebar(&mut self) -> bool {
        let Some(core) = self.core.clone() else {
            return false;
        };
        let Some(sidebar) = &mut self.sidebar else {
            return false;
        };
        let was_modal = sidebar.is_modal();
        let target = {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            if !button_available(tree, sidebar.trigger, self.scene.viewport.width) && !was_modal {
                return false;
            }
            let focus_in_panel = self
                .interaction
                .focused_node
                .is_some_and(|id| contains(tree, sidebar.panel, id));
            sidebar.toggle();
            sidebar.project(tree);
            if sidebar.is_modal() {
                Some(sidebar.close)
            } else if was_modal
                || (!sidebar.is_open() && focus_in_panel)
                || self.interaction.focused_node.is_none()
            {
                Some(sidebar.trigger)
            } else {
                None
            }
        };
        self.cancel_pending_gestures();
        if let Some(target) = target {
            self.focus_sidebar_button(target);
        }
        true
    }

    pub(super) fn focus_sidebar_button(&mut self, id: NodeId) {
        let target = self.core.as_ref().and_then(|core| {
            button_available(core.borrow().tree(), id, self.scene.viewport.width).then_some(id)
        });
        self.blur_focused_text_field();
        self.set_focused_node(target);
        self.invalidate_focus_paint();
    }

    pub(super) fn apply_sidebar_shortcut(
        &mut self,
        key: &Key,
        repeat: bool,
        synthetic: bool,
    ) -> bool {
        let (Some(sidebar), Some(core), Some(focus)) =
            (&self.sidebar, &self.core, self.interaction.focused_node)
        else {
            return false;
        };
        if repeat
            || synthetic
            || self.shift_held
            || self.alt_held
            || self.ctrl_held == self.cmd_held
            || self.preedit.is_some()
            || self.menubars.is_open(self.interaction.focused_node)
            || !matches!(key, Key::Character(value) if value.eq_ignore_ascii_case("b"))
        {
            return false;
        }
        let eligible = {
            let core = core.borrow();
            let tree = core.tree();
            contains(tree, sidebar.scope, focus)
                && self.sidebar_allows(tree, focus)
                && !tree.is_hidden_at_viewport(focus, self.scene.viewport.width)
                && tree.get(focus).is_some_and(|node| match &node.kind {
                    NodeKind::TextField(_) => false,
                    NodeKind::Custom { type_name, .. } => !matches!(
                        type_name.as_str(),
                        "textarea" | "input_otp" | "command_query"
                    ),
                    _ => true,
                })
                && alert_dialog::open_trigger_ids(tree).is_empty()
                && mikui_core::components::open_trigger_ids(tree).is_empty()
        };
        eligible && self.toggle_sidebar()
    }
}

fn button_available(tree: &AppTree, id: NodeId, width: f32) -> bool {
    tree.get(id)
        .is_some_and(crate::walker::is_keyboard_focusable)
        && !tree.is_hidden_at_viewport(id, width)
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc, time::Instant};

    use crate::platform::{KeyCode, PhysicalKey};
    use mikui_core::components::{AlertDialog, Button, ScrollArea, TextField, View};
    use mikui_core::headless::SidebarSide;

    use super::*;
    use crate::{sidebar::WgpuSidebar, Primitive, Rect, Size};

    struct Fixture {
        app: WgpuApp,
        trigger: NodeId,
        close: NodeId,
        panel: NodeId,
        nav: NodeId,
        background: NodeId,
        editor: NodeId,
        alert: NodeId,
        outside: NodeId,
        nav_calls: Rc<Cell<usize>>,
        background_calls: Rc<Cell<usize>>,
        cancel_calls: Rc<Cell<usize>>,
        action_calls: Rc<Cell<usize>>,
    }

    fn fixture(side: SidebarSide, width: f32, default_open: bool) -> Fixture {
        fixture_with_navigation(side, width, default_open, false, false)
    }

    fn fixture_with_navigation(
        side: SidebarSide,
        width: f32,
        default_open: bool,
        editor_in_drawer: bool,
        alert_in_drawer: bool,
    ) -> Fixture {
        let nav_calls = Rc::new(Cell::new(0));
        let nav_count = nav_calls.clone();
        let background_calls = Rc::new(Cell::new(0));
        let background_count = background_calls.clone();
        let cancel_calls = Rc::new(Cell::new(0));
        let cancel_count = cancel_calls.clone();
        let action_calls = Rc::new(Cell::new(0));
        let action_count = action_calls.clone();
        let nav = Button::new("Projects").on_press(move || nav_count.set(nav_count.get() + 1));
        let editor = TextField::new("").placeholder("Search");
        let mut navigation = View::new().class("flex flex-col gap-2").child(nav);
        let mut main =
            View::new()
                .class("flex flex-col p-4 gap-4")
                .child(Button::new("Background").on_press(move || {
                    background_count.set(background_count.get() + 1);
                }));
        let alert = AlertDialog::new("Delete project")
            .title("Delete this project?")
            .on_cancel(move || cancel_count.set(cancel_count.get() + 1))
            .on_action(move || action_count.set(action_count.get() + 1));
        if alert_in_drawer {
            navigation = navigation.child(alert);
        } else {
            main = main.child(alert);
        }
        if editor_in_drawer {
            navigation = navigation.child(editor);
        } else {
            main = main.child(editor);
        }
        let mut app = crate::Mikui::new()
            .unwrap()
            .child(Button::new("Outside scope").on_press(|| {}))
            .with_sidebar(
                WgpuSidebar::new(
                    "Navigation",
                    navigation,
                    ScrollArea::new().class("flex-1").child(main),
                )
                .side(side)
                .default_open(default_open),
            )
            .into_app();
        app.resize_scene_viewport(Size::new(width, 420.0));
        let sidebar = app.sidebar.as_ref().unwrap();
        let (trigger, close, panel) = (sidebar.trigger, sidebar.close, sidebar.panel);
        let core = app.core().unwrap().clone();
        let core = core.borrow();
        let tree = core.tree();
        let button = |label: &str| {
            tree.nodes()
                .find_map(|node| match &node.kind {
                    NodeKind::Button(props) if props.label == label => Some(node.id),
                    _ => None,
                })
                .unwrap()
        };
        let editor = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::TextField(_)))
            .unwrap()
            .id;
        let alert = tree
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger"))
            .unwrap()
            .id;
        Fixture {
            app,
            trigger,
            close,
            panel,
            nav: button("Projects"),
            background: button("Background"),
            outside: button("Outside scope"),
            editor,
            alert,
            nav_calls,
            background_calls,
            cancel_calls,
            action_calls,
        }
    }

    fn rect(app: &WgpuApp, id: NodeId) -> Option<Rect> {
        app.layouts
            .iter()
            .find(|layout| layout.node == id)
            .map(|layout| layout.rect)
    }

    fn press(app: &mut WgpuApp, id: NodeId, key: KeyCode) {
        let key = PhysicalKey::Code(key);
        app.set_focused_node(Some(id));
        assert_eq!(
            app.route_activation_key(key, true, false, false),
            Some(true)
        );
        assert_eq!(
            app.route_activation_key(key, false, false, false),
            Some(true)
        );
        app.rebuild_scene_from_tree();
    }

    fn click(app: &mut WgpuApp, id: NodeId) {
        let point = rect(app, id).unwrap().center();
        app.handle_mouse_press(point, Instant::now());
        assert!(app.handle_mouse_release(point));
        app.rebuild_scene_from_tree();
    }

    #[cfg(feature = "gpu-tests")]
    #[test]
    fn native_gpu_composites_sidebar_and_scrim_only_while_it_owns_the_modal() {
        use crate::{capture_scene_rgba, OffscreenRenderer};

        let Fixture {
            mut app,
            trigger,
            alert,
            ..
        } = fixture(SidebarSide::Right, 640.0, true);
        let backends = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::PRIMARY
        };
        let gpu = OffscreenRenderer::with_backends(backends, 640, 420).unwrap();
        #[cfg(feature = "slug")]
        let font = {
            use std::sync::Arc;
            let mut fonts = crate::CompositeTextSystem::new();
            let id = fonts
                .register_sfnt_face(
                    Arc::from(
                        include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf")
                            .as_slice(),
                    ),
                    0,
                )
                .unwrap();
            app.set_text_system(Arc::new(fonts));
            app.set_slug_font_id(Some(id));
            app.rebuild_scene_from_tree();
            Some(id)
        };
        #[cfg(not(feature = "slug"))]
        let font = None;
        let capture = |app: &WgpuApp| {
            capture_scene_rgba(&gpu, app.scene(), app.text_system().as_ref(), font).unwrap()
        };
        let closed = capture(&app);
        press(&mut app, trigger, KeyCode::Enter);
        let open = capture(&app);
        let backdrop = 4 * (410 * 640 + 16);
        let panel = 4 * (410 * 640 + 630);
        assert_ne!(open[backdrop..backdrop + 4], closed[backdrop..backdrop + 4]);
        assert_ne!(open[panel..panel + 4], open[backdrop..backdrop + 4]);
        assert!(app.apply_escape_press());
        app.rebuild_scene_from_tree();
        let restored = capture(&app);
        assert_eq!(
            restored[backdrop..backdrop + 4],
            closed[backdrop..backdrop + 4]
        );
        assert_eq!(restored[panel..panel + 4], closed[panel..panel + 4]);

        press(&mut app, trigger, KeyCode::Enter);
        app.resize_scene_viewport(Size::new(900.0, 420.0));
        click(&mut app, alert);
        app.resize_scene_viewport(Size::new(640.0, 420.0));
        let dialog = capture(&app);
        assert_eq!(
            dialog[backdrop..backdrop + 4],
            closed[backdrop..backdrop + 4]
        );
        assert_eq!(dialog[panel..panel + 4], closed[panel..panel + 4]);
        assert!(app.apply_escape_press());
        app.rebuild_scene_from_tree();
        let resumed = capture(&app);
        assert_eq!(
            resumed[backdrop..backdrop + 4],
            open[backdrop..backdrop + 4]
        );
        assert_eq!(resumed[panel..panel + 4], open[panel..panel + 4]);
    }

    #[test]
    fn alert_dialog_retains_modal_ownership_when_resizing_to_a_remembered_drawer() {
        for dismiss_with_escape in [false, true] {
            let Fixture {
                mut app,
                trigger,
                close,
                panel,
                alert,
                background,
                background_calls,
                cancel_calls,
                ..
            } = fixture(SidebarSide::Left, 640.0, true);
            click(&mut app, trigger);
            app.resize_scene_viewport(Size::new(900.0, 420.0));
            click(&mut app, alert);
            let (cancel, action) = {
                let core = app.core().unwrap().borrow();
                (
                    alert_dialog::cancel_button_id(core.tree(), alert).unwrap(),
                    alert_dialog::action_button_id(core.tree(), alert).unwrap(),
                )
            };

            app.resize_scene_viewport(Size::new(640.0, 420.0));
            assert!(rect(&app, panel).is_none());
            assert!(!app.scene().primitives.iter().any(|primitive| {
                matches!(primitive, Primitive::Quad(quad) if quad.rect.size == app.scene().viewport
                    && quad.fill == app.theme.dialog().backdrop)
            }));
            assert_eq!(app.focused_node, Some(cancel));
            assert_eq!(app.focus_order(), [cancel, action]);
            assert!(app.apply_tab_press(true));
            assert_eq!(app.focused_node, Some(action));
            assert!(app.apply_tab_press(false));
            assert_eq!(app.focused_node, Some(cancel));

            let point = rect(&app, background).unwrap().center();
            assert!(!app.handle_mouse_press(point, Instant::now()));
            assert!(!app.handle_mouse_release(point));
            assert_eq!(background_calls.get(), 0);
            assert_eq!(app.focused_node, Some(cancel));

            if dismiss_with_escape {
                assert!(app.apply_escape_press());
                app.rebuild_scene_from_tree();
            } else {
                click(&mut app, cancel);
            }
            assert_eq!(cancel_calls.get(), usize::from(!dismiss_with_escape));
            assert!(!app.has_open_alert_dialog());
            assert!(rect(&app, panel).is_some());
            assert_eq!(app.focused_node, Some(close));
            assert_eq!(app.focus_order().first(), Some(&close));
        }
    }

    #[test]
    fn resize_to_closed_drawer_dismisses_navigation_alert_dialog() {
        let Fixture {
            mut app,
            trigger,
            close,
            panel,
            alert,
            background,
            background_calls,
            cancel_calls,
            action_calls,
            ..
        } = fixture_with_navigation(SidebarSide::Left, 768.0, true, false, true);
        click(&mut app, alert);
        let (cancel, action) = {
            let core = app.core().unwrap().borrow();
            (
                alert_dialog::cancel_button_id(core.tree(), alert).unwrap(),
                alert_dialog::action_button_id(core.tree(), alert).unwrap(),
            )
        };
        assert_eq!(app.focused_node, Some(cancel));
        assert_eq!(app.focus_order(), [cancel, action]);
        assert!(rect(&app, cancel).is_some());
        assert!(rect(&app, action).is_some());
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(action));
        let enter = PhysicalKey::Code(KeyCode::Enter);
        assert_eq!(
            app.route_activation_key(enter, true, false, false),
            Some(true)
        );

        app.resize_scene_viewport(Size::new(767.0, 420.0));
        assert!(app.sidebar_modal().is_none());
        assert!(rect(&app, panel).is_none());
        assert!(rect(&app, trigger).is_some());
        assert_eq!(app.focused_node, Some(trigger));
        assert!(!app.has_open_alert_dialog());
        let hidden = [alert, cancel, action];
        assert!(!app
            .hit_test_entries()
            .iter()
            .any(|hit| hidden.contains(&hit.node)));
        app.route_activation_key(enter, false, false, false);
        assert_eq!(cancel_calls.get(), 0);
        assert_eq!(action_calls.get(), 0);
        assert!(app.sidebar_modal().is_none());

        let order = app.focus_order();
        let toggle = order.iter().position(|&id| id == trigger).unwrap();
        assert!(hidden.iter().all(|id| !order.contains(id)));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(order[toggle + 1]));
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node, Some(trigger));
        assert_eq!(
            app.route_activation_key(enter, true, false, false),
            Some(true)
        );
        assert_eq!(
            app.route_activation_key(enter, false, false, false),
            Some(true)
        );
        app.rebuild_scene_from_tree();
        assert_eq!(app.sidebar_modal(), Some(panel));
        assert_eq!(app.focused_node, Some(close));
        assert!(rect(&app, alert).is_some());
        assert!(!app.has_open_alert_dialog());

        assert!(app.apply_escape_press());
        app.rebuild_scene_from_tree();
        click(&mut app, background);
        assert_eq!(background_calls.get(), 1);
    }

    #[test]
    fn resize_to_closed_drawer_consumes_a_cancelled_alert_dialog_pointer_release() {
        let Fixture {
            mut app,
            trigger,
            panel,
            alert,
            background,
            background_calls,
            cancel_calls,
            action_calls,
            ..
        } = fixture_with_navigation(SidebarSide::Left, 768.0, true, false, true);
        click(&mut app, alert);
        let action = {
            let core = app.core().unwrap().borrow();
            alert_dialog::action_button_id(core.tree(), alert).unwrap()
        };
        let point = rect(&app, action).unwrap().center();
        assert!(app.handle_mouse_press(point, Instant::now()));
        assert_eq!(app.pointer.armed(), Some(action));

        app.resize_scene_viewport(Size::new(767.0, 420.0));
        assert!(!app.has_open_alert_dialog());
        assert!(rect(&app, panel).is_none());
        assert_eq!(app.pointer.armed(), None);
        assert_eq!(app.focused_node, Some(trigger));

        let needs_redraw = app.handle_mouse_release(point);
        assert_eq!(app.focused_node, Some(trigger));
        assert!(!needs_redraw);
        assert_eq!(cancel_calls.get(), 0);
        assert_eq!(action_calls.get(), 0);
        assert_eq!(background_calls.get(), 0);

        click(&mut app, background);
        assert_eq!(background_calls.get(), 1);
        assert_eq!(app.focused_node, None);
    }

    #[test]
    fn resize_to_closed_drawer_consumes_a_press_blocked_by_the_alert_dialog() {
        let Fixture {
            mut app,
            trigger,
            alert,
            background,
            background_calls,
            cancel_calls,
            action_calls,
            ..
        } = fixture_with_navigation(SidebarSide::Left, 768.0, true, false, true);
        click(&mut app, alert);
        let point = rect(&app, background).unwrap().center();
        assert!(!app.mouse_input_allowed_given_open_alert_dialog(point));
        assert!(!app.handle_mouse_press(point, Instant::now()));
        assert_eq!(app.pointer.armed(), None);

        app.resize_scene_viewport(Size::new(767.0, 420.0));
        assert!(!app.has_open_alert_dialog());
        assert_eq!(app.focused_node, Some(trigger));

        let needs_redraw = app.handle_mouse_release(point);
        assert_eq!(app.focused_node, Some(trigger));
        assert!(!needs_redraw);
        assert_eq!(cancel_calls.get(), 0);
        assert_eq!(action_calls.get(), 0);
        assert_eq!(background_calls.get(), 0);

        click(&mut app, background);
        assert_eq!(background_calls.get(), 1);
        assert_eq!(app.focused_node, None);
    }

    #[test]
    fn focus_loss_cancels_only_the_held_press_even_if_its_release_is_lost() {
        let Fixture {
            mut app,
            trigger,
            background,
            background_calls,
            ..
        } = fixture(SidebarSide::Left, 768.0, true);
        app.set_focused_node(Some(trigger));
        let point = rect(&app, background).unwrap().center();
        assert!(app.handle_mouse_press(point, Instant::now()));
        assert!(app.cancel_pending_gestures());
        assert_eq!(app.pointer.armed(), None);
        assert_eq!(app.armed_node, None);
        assert!(!app.handle_mouse_release(point));
        assert_eq!(app.focused_node, Some(trigger));
        assert_eq!(background_calls.get(), 0);

        // A release outside the window may never arrive.
        assert!(app.handle_mouse_press(point, Instant::now()));
        assert!(app.cancel_pending_gestures());
        click(&mut app, background);
        assert_eq!(background_calls.get(), 1);
        assert_eq!(app.focused_node, None);
    }

    #[test]
    fn escape_dismisses_the_focused_disclosure_before_the_drawer() {
        use crate::components::WgpuNavigationMenu;
        use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu};

        for side in [SidebarSide::Left, SidebarSide::Right] {
            let Fixture {
                mut app,
                trigger,
                panel,
                nav,
                ..
            } = fixture(side, 640.0, true);
            let core = app.core().unwrap().clone();
            let parent = core.borrow().tree().get(nav).unwrap().parent.unwrap();
            let menu = app
                .mount_navigation_menu(
                    parent,
                    "Project links",
                    "",
                    WgpuNavigationMenu::new(
                        NavigationMenu::new(vec![NavigationItem::Group {
                            label: "Learn".into(),
                            links: vec![NavigationLink::new("Documentation", "/docs")],
                        }]),
                        false,
                    ),
                    |_, _, _| panic!("Escape must not activate a link"),
                )
                .unwrap();
            let [disclosure, link]: [NodeId; 2] = core
                .borrow()
                .tree()
                .get(menu)
                .unwrap()
                .children
                .clone()
                .try_into()
                .unwrap();
            press(&mut app, trigger, KeyCode::Enter);
            for focus_link in [false, true] {
                press(&mut app, disclosure, KeyCode::Enter);
                assert!(app.focus_order().contains(&link));
                if focus_link {
                    assert!(app.apply_tab_press(false));
                    assert_eq!(app.focused_node, Some(link));
                    let point = rect(&app, link).unwrap().center();
                    app.handle_mouse_press(point, Instant::now());
                    assert_eq!(app.pointer.armed(), Some(link));
                    assert!(app.apply_escape_press());
                    assert!(!app.handle_mouse_release(point));
                } else {
                    assert!(app.apply_escape_press());
                }
                app.rebuild_scene_from_tree();
                assert_eq!(app.sidebar_modal(), Some(panel));
                assert_eq!(app.focused_node, Some(disclosure));
                assert!(!app.focus_order().contains(&link));
                assert!(rect(&app, link).is_none());
            }
            assert!(app.apply_escape_press());
            app.rebuild_scene_from_tree();
            assert_eq!(app.sidebar_modal(), None);
            assert_eq!(app.focused_node, Some(trigger));
        }
    }

    #[test]
    fn sidebar_resize_consumes_a_navigation_menu_release_exactly_once() {
        use crate::components::WgpuNavigationMenu;
        use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu};

        let Fixture {
            mut app,
            nav,
            trigger,
            nav_calls,
            background_calls,
            ..
        } = fixture(SidebarSide::Left, 768.0, true);
        let core = app.core().unwrap().clone();
        let parent = core.borrow().tree().get(nav).unwrap().parent.unwrap();
        let calls = nav_calls.clone();
        let menu = app
            .mount_navigation_menu(
                parent,
                "Project links",
                "",
                WgpuNavigationMenu::new(
                    NavigationMenu::new(vec![NavigationItem::Link(NavigationLink::new(
                        "Home", "/home",
                    ))]),
                    false,
                ),
                move |_, _, _| calls.set(calls.get() + 1),
            )
            .unwrap();
        app.rebuild_scene_from_tree();
        let link = core.borrow().tree().get(menu).unwrap().children[0];
        app.set_focused_node(Some(link));
        let point = rect(&app, link).unwrap().center();
        app.handle_mouse_press(point, Instant::now());
        assert_eq!(app.pointer.armed(), Some(link));
        assert!(app.navigation_pointer_press);

        app.resize_scene_viewport(Size::new(767.0, 420.0));
        assert_eq!(app.pointer.armed(), None);
        assert_eq!(app.focused_node, Some(trigger));
        assert!(!app.handle_mouse_release(point));
        assert_eq!(app.focused_node, Some(trigger));
        assert_eq!(nav_calls.get(), 0);
        assert_eq!(background_calls.get(), 0);

        // Neither the physical press nor the menu should own another release.
        assert!(app.handle_mouse_release(point));
        assert_eq!(app.focused_node, None);
        app.resize_scene_viewport(Size::new(768.0, 420.0));
        click(&mut app, link);
        assert_eq!(nav_calls.get(), 1);
    }

    #[test]
    fn resize_after_cursor_exit_owns_exactly_one_release() {
        let Fixture {
            mut app,
            trigger,
            nav,
            nav_calls,
            ..
        } = fixture(SidebarSide::Left, 768.0, true);
        app.set_focused_node(Some(nav));
        let point = rect(&app, nav).unwrap().center();
        assert!(app.handle_mouse_press(point, Instant::now()));
        app.handle_cursor_left();
        assert_eq!(app.pointer.armed(), None);
        app.resize_scene_viewport(Size::new(767.0, 420.0));
        app.resize_scene_viewport(Size::new(768.0, 420.0));
        assert!(!app.handle_mouse_release(point));
        assert_eq!(app.focused_node, Some(trigger));
        assert_eq!(nav_calls.get(), 0);

        // With no press pending, a breakpoint change must leave normal
        // click-miss handling alone.
        app.resize_scene_viewport(Size::new(767.0, 420.0));
        assert!(app.handle_mouse_release(point));
        assert_eq!(app.focused_node, None);
    }

    #[test]
    fn keyboard_dialog_transitions_cancel_held_mouse_presses() {
        let Fixture {
            mut app,
            alert,
            background,
            background_calls,
            action_calls,
            cancel_calls,
            ..
        } = fixture_with_navigation(SidebarSide::Left, 768.0, true, false, true);
        let point = rect(&app, background).unwrap().center();
        assert!(app.handle_mouse_press(point, Instant::now()));
        app.set_focused_node(Some(alert));
        assert!(app.apply_focused_alert_dialog_key(PhysicalKey::Code(KeyCode::Enter)));
        app.rebuild_scene_from_tree();
        let (cancel, action) = {
            let core = app.core().unwrap().borrow();
            (
                alert_dialog::cancel_button_id(core.tree(), alert).unwrap(),
                alert_dialog::action_button_id(core.tree(), alert).unwrap(),
            )
        };
        let point = rect(&app, action).unwrap().center();
        assert!(!app.handle_mouse_release(point));
        assert_eq!(app.focused_node, Some(cancel));
        assert_eq!(background_calls.get(), 0);

        assert!(app.handle_mouse_press(point, Instant::now()));
        // The pointer still owns the pressed visual, so key-down alone
        // needs no repaint. Key-up activates the focused Cancel button.
        let enter = PhysicalKey::Code(KeyCode::Enter);
        assert_eq!(
            app.route_activation_key(enter, true, false, false),
            Some(false)
        );
        assert_eq!(
            app.route_activation_key(enter, false, false, false),
            Some(true)
        );
        app.rebuild_scene_from_tree();
        assert!(!app.has_open_alert_dialog());
        assert!(!app.handle_mouse_release(point));
        assert_eq!(app.focused_node, Some(alert));
        assert_eq!(cancel_calls.get(), 1);
        assert_eq!(action_calls.get(), 0);
    }

    #[test]
    fn blank_drawer_click_blurs_editor_and_moves_keyboard_focus_to_close() {
        for side in [SidebarSide::Left, SidebarSide::Right] {
            let Fixture {
                mut app,
                trigger,
                close,
                panel,
                editor,
                ..
            } = fixture_with_navigation(side, 640.0, true, true, false);
            click(&mut app, trigger);
            click(&mut app, editor);
            let core = app.core().unwrap().clone();
            assert_eq!(app.focused_node, Some(editor));
            assert_eq!(core.borrow().tree().focused_text_field(), Some(editor));

            let drawer = rect(&app, panel).unwrap();
            let blank = Point::new(drawer.center().x, drawer.size.height - 8.0);
            assert!(crate::pointer::hit_test(app.hit_test_entries(), blank).is_none());
            app.handle_mouse_press(blank, Instant::now());
            assert!(app.handle_mouse_release(blank));
            app.rebuild_scene_from_tree();
            assert_eq!(app.focused_node, Some(close));
            assert_eq!(core.borrow().tree().focused_text_field(), None);
            assert!(!app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyX), Some("x")));
            assert!(app.apply_tab_press(true));
            assert_eq!(app.focused_node, Some(editor));
            assert_eq!(core.borrow().tree().focused_text_field(), Some(editor));
        }
    }

    #[test]
    fn desktop_collapse_releases_layout_and_retains_navigation_on_both_edges() {
        for side in [SidebarSide::Left, SidebarSide::Right] {
            let Fixture {
                mut app,
                trigger,
                panel,
                nav,
                background,
                ..
            } = fixture(side, 900.0, true);
            let wide = rect(&app, panel).unwrap();
            let main = app
                .core()
                .unwrap()
                .borrow()
                .tree()
                .get(background)
                .unwrap()
                .parent
                .unwrap();
            let with_panel = rect(&app, main).unwrap();
            assert_eq!(wide.size.width, 256.0);
            assert_eq!(
                wide.origin.x,
                if side == SidebarSide::Left {
                    0.0
                } else {
                    644.0
                }
            );
            assert!(app.focus_order().contains(&nav));

            click(&mut app, trigger);
            assert!(rect(&app, panel).is_none());
            assert!(!app.focus_order().contains(&nav));
            assert!(!app.hit_test_entries().iter().any(|hit| hit.node == nav));
            assert_eq!(
                rect(&app, main).unwrap().size.width - with_panel.size.width,
                wide.size.width
            );
            assert_eq!(app.focused_node, Some(trigger));

            press(&mut app, trigger, KeyCode::Space);
            assert_eq!(rect(&app, panel), Some(wide));
            assert!(rect(&app, nav).is_some());
        }
    }

    #[test]
    fn narrow_drawer_overlays_and_traps_pointer_and_keyboard() {
        let Fixture {
            mut app,
            trigger,
            close,
            panel,
            nav,
            background,
            nav_calls,
            background_calls,
            ..
        } = fixture(SidebarSide::Right, 640.0, true);
        let main = rect(&app, background).unwrap();
        assert!(rect(&app, panel).is_none());
        press(&mut app, trigger, KeyCode::Enter);

        let drawer = rect(&app, panel).unwrap();
        assert_eq!(
            drawer,
            Rect::new(Point::new(352.0, 0.0), Size::new(288.0, 420.0))
        );
        assert_eq!(rect(&app, background), Some(main));
        assert_eq!(app.focused_node, Some(close));
        assert!(app.scene().primitives.iter().any(|primitive| {
            matches!(primitive, Primitive::Quad(quad) if quad.rect.size == app.scene().viewport
                && quad.fill == app.theme.dialog().backdrop)
        }));
        let order = app.focus_order();
        assert_eq!(order.first(), Some(&close));
        assert_eq!(order.last(), Some(&nav));
        assert!(app.scroll_area_ids().iter().all(|id| order.contains(id)));
        assert!(!app
            .hit_test_entries()
            .iter()
            .any(|hit| hit.node == background));
        assert!(app
            .hit_test_entries()
            .iter()
            .all(|hit| hit.clip_rect.is_some()));
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node, Some(nav));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(close));
        click(&mut app, nav);
        assert_eq!(nav_calls.get(), 1);
        assert_eq!(app.focused_node, Some(nav));

        let backdrop = main.center();
        assert!(app.handle_mouse_press(backdrop, Instant::now()));
        app.rebuild_scene_from_tree();
        assert!(!app.handle_mouse_release(backdrop));
        assert_eq!(background_calls.get(), 0);
        assert_eq!(app.focused_node, Some(trigger));
        assert!(rect(&app, panel).is_none());

        press(&mut app, trigger, KeyCode::Space);
        assert!(app.apply_escape_press());
        app.rebuild_scene_from_tree();
        assert_eq!(app.focused_node, Some(trigger));
        press(&mut app, trigger, KeyCode::Enter);
        click(&mut app, close);
        assert!(rect(&app, panel).is_none());
        assert_eq!(app.focused_node, Some(trigger));
    }

    #[test]
    fn breakpoint_preserves_the_two_open_states_and_visible_navigation_focus() {
        let Fixture {
            mut app,
            trigger,
            panel,
            nav,
            ..
        } = fixture(SidebarSide::Left, 768.0, true);
        app.set_focused_node(Some(nav));
        app.resize_scene_viewport(Size::new(767.0, 420.0));
        assert_eq!(app.focused_node, Some(trigger));
        assert!(rect(&app, panel).is_none());

        press(&mut app, trigger, KeyCode::Enter);
        app.set_focused_node(Some(nav));
        app.resize_scene_viewport(Size::new(768.0, 420.0));
        assert!(app.sidebar_modal().is_none());
        assert_eq!(app.focused_node, Some(nav));
        app.resize_scene_viewport(Size::new(767.0, 420.0));
        assert_eq!(app.sidebar_modal(), Some(panel));
        assert_eq!(app.focused_node, Some(nav));

        app.apply_escape_press();
        app.rebuild_scene_from_tree();
        app.resize_scene_viewport(Size::new(768.0, 420.0));
        press(&mut app, trigger, KeyCode::Enter);
        app.resize_scene_viewport(Size::new(767.0, 420.0));
        press(&mut app, trigger, KeyCode::Enter);
        app.resize_scene_viewport(Size::new(768.0, 420.0));
        assert_eq!(app.focused_node, Some(trigger));
        assert!(rect(&app, nav).is_none());
    }

    #[test]
    fn closing_after_trigger_removal_does_not_restore_stale_focus() {
        let Fixture {
            mut app,
            trigger,
            panel,
            ..
        } = fixture(SidebarSide::Left, 640.0, true);
        press(&mut app, trigger, KeyCode::Enter);
        let core = app.core().unwrap().clone();
        core.borrow_mut().tree_mut().remove_node(trigger);
        assert!(app.update_frame());
        assert_eq!(app.sidebar_modal(), Some(panel));
        assert!(app.apply_escape_press());
        app.rebuild_scene_from_tree();
        assert_eq!(app.focused_node, None);
        assert!(rect(&app, panel).is_none());
    }

    #[test]
    fn replacing_the_tree_retires_the_drawer_even_when_panel_ids_match() {
        let Fixture {
            mut app,
            trigger,
            panel,
            ..
        } = fixture(SidebarSide::Left, 640.0, true);
        press(&mut app, trigger, KeyCode::Enter);
        assert_eq!(app.sidebar_modal(), Some(panel));
        let replacement = fixture(SidebarSide::Left, 640.0, true);
        assert_eq!(replacement.panel, panel);
        let core = app.core().unwrap().clone();
        let other = replacement.app.core().unwrap().clone();
        std::mem::swap(core.borrow_mut().tree_mut(), other.borrow_mut().tree_mut());
        app.rebuild_scene_from_tree();
        assert!(app.sidebar_modal().is_none());
        assert!(rect(&app, panel).is_none());
        press(&mut app, trigger, KeyCode::Enter);
        assert_eq!(app.sidebar_modal(), Some(panel));
    }

    #[test]
    fn removing_an_open_sidebar_unmounts_the_modal_and_releases_background_input() {
        let Fixture {
            mut app,
            trigger,
            outside,
            ..
        } = fixture(SidebarSide::Left, 640.0, true);
        press(&mut app, trigger, KeyCode::Enter);
        let scope = app.sidebar.as_ref().unwrap().scope;
        app.core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .remove_node(scope);
        assert!(app.update_frame());
        assert!(app.sidebar.is_none());
        assert_eq!(app.focused_node, None);
        assert_eq!(app.focus_order(), [outside]);
        assert!(app.hit_test_entries().iter().any(|hit| hit.node == outside));
    }

    #[test]
    fn shortcut_is_scoped_and_leaves_editor_and_modified_keys_alone() {
        let Fixture {
            mut app,
            trigger,
            nav,
            editor,
            outside,
            ..
        } = fixture(SidebarSide::Left, 900.0, false);
        let key = Key::Character("B".into());
        app.ctrl_held = true;
        for id in [editor, outside] {
            app.set_focused_node(Some(id));
            assert!(!app.apply_sidebar_shortcut(&key, false, false));
        }
        app.set_focused_node(Some(trigger));
        assert!(!app.apply_sidebar_shortcut(&key, true, false));
        assert!(!app.apply_sidebar_shortcut(&key, false, true));
        app.alt_held = true;
        assert!(!app.apply_sidebar_shortcut(&key, false, false));
        app.alt_held = false;
        app.cmd_held = true;
        assert!(!app.apply_sidebar_shortcut(&key, false, false));
        app.ctrl_held = false;
        assert!(app.apply_sidebar_shortcut(&key, false, false));
        app.rebuild_scene_from_tree();
        assert!(rect(&app, nav).is_some());
        app.set_focused_node(Some(nav));
        assert!(app.apply_sidebar_shortcut(&key, false, false));
        app.rebuild_scene_from_tree();
        assert!(rect(&app, nav).is_none());
        assert_eq!(app.focused_node, Some(trigger));
    }

    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn owned_command_and_control_b_toggle_an_eligible_sidebar_with_exclusions() {
        use crate::app::AppKitChord;

        let Fixture {
            mut app,
            trigger,
            nav,
            ..
        } = fixture(SidebarSide::Left, 900.0, false);
        app.set_focused_node(Some(trigger));
        app.rebuild_scene_from_tree();
        assert!(rect(&app, nav).is_none(), "the drawer starts closed");
        let chord = |app: &mut WgpuApp, chord: AppKitChord| {
            app.appkit_shortcut_key(11, chord, None);
            app.rebuild_scene_from_tree();
        };

        // Shift, Option and Command+Control are excluded by the shared rule.
        for excluded in [
            AppKitChord {
                command: true,
                shift: true,
                ..Default::default()
            },
            AppKitChord {
                command: true,
                option: true,
                ..Default::default()
            },
            AppKitChord {
                command: true,
                control: true,
                ..Default::default()
            },
            AppKitChord::default(),
        ] {
            chord(&mut app, excluded);
            assert!(
                rect(&app, nav).is_none(),
                "an excluded chord left it closed"
            );
        }

        chord(
            &mut app,
            AppKitChord {
                command: true,
                ..Default::default()
            },
        );
        assert!(rect(&app, nav).is_some(), "Command+B opens it");
        app.set_focused_node(Some(nav));
        chord(
            &mut app,
            AppKitChord {
                control: true,
                ..Default::default()
            },
        );
        assert!(rect(&app, nav).is_none(), "Control+B closes it");
        assert!(!app.cmd_held && !app.ctrl_held && !app.shift_held && !app.alt_held);
    }
}
