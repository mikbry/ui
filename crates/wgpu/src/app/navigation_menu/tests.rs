use std::cell::RefCell;
use std::time::Instant;

use mikui_core::components::Mikui;
use mikui_core::headless::{
    NavigationItem, NavigationLayout, NavigationMenu, PanelLimits, Resizable, ResizableOrientation,
};
use mikui_runtime::ButtonVariant;

use super::*;
use crate::{Point, Size, WgpuRendererRegistry};

type Activations = Rc<RefCell<Vec<(NavigationTarget, NavigationLink)>>>;

struct Fixture {
    app: WgpuApp,
    menu: NodeId,
    before: NodeId,
    after: NodeId,
    trigger: NodeId,
    first: NodeId,
    second: NodeId,
    direct: NodeId,
    actions: Activations,
}

impl Fixture {
    fn new(rtl: bool, class: &str) -> Self {
        let mut core = Mikui::new();
        let tree = core.tree_mut();
        let page = tree.push_view(tree.root(), "flex flex-col p-4").unwrap();
        let action = tree.actions_mut().register_local(|_| {});
        let before = tree
            .push_button(page, "Before", ButtonVariant::Primary, "", Some(action))
            .unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let actions = Activations::default();
        let sink = Rc::clone(&actions);
        let menu = app
            .mount_navigation_menu(
                page,
                "Main navigation",
                class,
                WgpuNavigationMenu::new(
                    NavigationMenu::new(vec![
                        NavigationItem::Group {
                            label: "Learn".into(),
                            links: vec![
                                NavigationLink::new("Documentation", "/docs").current(true),
                                NavigationLink::new("Examples", "/examples"),
                            ],
                        },
                        NavigationItem::Link(NavigationLink::new("Home", "/home")),
                        NavigationItem::Group {
                            label: "Empty".into(),
                            links: vec![],
                        },
                    ]),
                    rtl,
                ),
                move |_, target, link| sink.borrow_mut().push((target, link.clone())),
            )
            .unwrap();
        let ([trigger, first, second, direct, _], after) = {
            let mut core = app.core().unwrap().borrow_mut();
            let tree = core.tree_mut();
            let controls = tree.get(menu).unwrap().children.clone().try_into().unwrap();
            let action = tree.actions_mut().register_local(|_| {});
            let after = tree
                .push_button(page, "After", ButtonVariant::Primary, "", Some(action))
                .unwrap();
            (controls, after)
        };
        app.rebuild_scene_from_tree();
        Self {
            app,
            menu,
            before,
            after,
            trigger,
            first,
            second,
            direct,
            actions,
        }
    }

    fn key(&mut self, key: KeyCode) {
        assert!(self.app.apply_navigation_key(PhysicalKey::Code(key)));
        self.app.update_frame();
    }

    fn tab(&mut self, reverse: bool, expected: NodeId) {
        assert!(self.app.apply_tab_press(reverse));
        self.app.update_frame();
        assert_eq!(self.app.focused_node, Some(expected));
    }

    fn hit(&self, id: NodeId) -> Option<Point> {
        self.app
            .hit_test_entries()
            .iter()
            .find(|hit| hit.node == id)
            .map(|hit| hit.rect.center())
    }

    fn hover_trigger(&mut self) {
        let point = self.hit(self.trigger).unwrap();
        self.app
            .pointer
            .update_cursor_raw(f64::from(point.x), f64::from(point.y));
        assert!(self.app.update_navigation_hover());
        self.app.update_frame();
    }

    fn click(&mut self, id: NodeId) {
        let point = self.hit(id).expect("visible click target");
        self.app.handle_mouse_press(point, Instant::now());
        self.app.update_frame();
        self.app.handle_mouse_release(point);
        self.app.update_frame();
    }
}

#[test]
fn navigation_menu_and_resizable_share_tab_order() {
    let mut f = Fixture::new(false, "");
    let parent = f
        .app
        .core()
        .unwrap()
        .borrow()
        .tree()
        .get(f.menu)
        .unwrap()
        .parent
        .unwrap();
    let limits = PanelLimits {
        min: 20.0,
        max: 80.0,
    };
    let divider = f
        .app
        .mount_resizable(
            parent,
            "h-24",
            Resizable::new(ResizableOrientation::Horizontal, 50.0, limits, limits).unwrap(),
            false,
            |_, _, _, _| {},
        )
        .unwrap();
    f.app.update_frame();

    f.tab(false, f.before);
    f.tab(false, f.trigger);
    f.key(KeyCode::ArrowDown);
    assert_eq!(
        f.app.focus_order(),
        [f.before, f.trigger, f.first, f.second, f.direct, f.after, divider]
    );
    f.tab(false, f.second);
    f.tab(false, f.direct);
    f.tab(false, f.after);
    f.tab(false, divider);
    f.tab(true, f.after);
    assert!(f.hit(f.first).is_none());
}

#[test]
fn keyboard_traverses_visible_controls_and_returns_focus_after_activation() {
    let mut f = Fixture::new(false, "");
    assert_eq!(
        f.app.focus_order(),
        [f.before, f.trigger, f.direct, f.after]
    );
    assert!(f.hit(f.first).is_none());
    f.tab(false, f.before);
    f.tab(false, f.trigger);
    f.key(KeyCode::ArrowDown);
    assert_eq!(f.app.focused_node, Some(f.first));
    f.tab(false, f.second);
    f.tab(false, f.direct);
    assert!(f.hit(f.first).is_none());
    f.tab(false, f.after);
    f.tab(true, f.direct);
    f.tab(true, f.trigger);

    f.key(KeyCode::ArrowUp);
    assert_eq!(f.app.focused_node, Some(f.second));
    assert!(f.app.apply_escape_press());
    f.app.update_frame();
    assert_eq!(f.app.focused_node, Some(f.trigger));
    assert!(f.hit(f.second).is_none());

    f.key(KeyCode::ArrowDown);
    let enter = PhysicalKey::Code(KeyCode::Enter);
    assert!(f.app.handle_activation_key(enter, "Enter", true, false));
    assert!(!f.app.handle_activation_key(enter, "Enter", true, true));
    assert!(f.actions.borrow().is_empty());
    assert!(f.app.handle_activation_key(enter, "Enter", false, false));
    assert!(!f.app.handle_activation_key(enter, "Enter", false, false));
    f.app.update_frame();
    assert_eq!(
        &*f.actions.borrow(),
        &[(
            NavigationTarget::Link { group: 0, index: 0 },
            NavigationLink::new("Documentation", "/docs").current(true),
        )]
    );
    assert_eq!(f.app.focused_node, Some(f.trigger));
    assert!(f.hit(f.first).is_none());
}

#[test]
fn presented_toast_reconciles_navigation_preview_under_a_stationary_pointer() {
    use mikui_core::components::{LowerToTree, ToastViewport};
    use mikui_core::headless::toast::{ToastTarget, ToastVariant};

    // Keep the horizontal disclosure under the top-right row.
    let mut f = Fixture::new(true, "");
    let mount = {
        let mut core = f.app.core().unwrap().borrow_mut();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        tree.set_class(f.before, "hidden").unwrap();
        ToastViewport::default()
            .lower_to_tree(tree, tree.root(), &registry)
            .unwrap()
    };
    f.app.resize_scene_viewport(Size::new(500.0, 420.0));
    f.hover_trigger();
    assert!(f.hit(f.first).is_some());
    let id = f
        .app
        .push_toast(mount, ToastVariant::Info, "Saved", None)
        .unwrap();
    f.app.update_frame();
    assert!(f.hit(f.first).is_some());
    f.app.present_toasts();
    f.app.update_frame();
    assert!(f.hit(f.first).is_none());
    let dismiss = f
        .app
        .toast_stack(mount)
        .unwrap()
        .action(ToastTarget::Dismiss(id));
    assert!(f.app.apply_toast(dismiss));
    f.app.update_frame();
    assert!(f.hit(f.first).is_none());
    f.app.present_toasts();
    f.app.update_frame();
    assert!(f.hit(f.first).is_some());
}

#[test]
fn pointer_preview_pin_cancel_and_link_activation_follow_retained_hits() {
    let mut f = Fixture::new(false, "");
    f.hover_trigger();
    assert!(f.hit(f.first).is_some());
    assert!(f.app.handle_cursor_left());
    f.app.update_frame();
    assert!(f.hit(f.first).is_none());
    f.hover_trigger();
    f.click(f.trigger);
    f.app.handle_cursor_left();
    f.app.update_frame();
    assert!(
        f.hit(f.first).is_some(),
        "click pins a previewed disclosure"
    );

    let first = f.hit(f.first).unwrap();
    let direct = f.hit(f.direct).unwrap();
    f.app.handle_mouse_press(first, Instant::now());
    f.app.handle_mouse_release(direct);
    f.app.update_frame();
    assert!(f.actions.borrow().is_empty());
    assert_eq!(f.app.focused_node, Some(f.trigger));
    f.click(f.second);
    assert_eq!(f.actions.borrow()[0].1.href, "/examples");
    assert_eq!(f.app.focused_node, Some(f.trigger));
    assert!(f.hit(f.second).is_none());
    f.click(f.direct);
    assert_eq!(f.actions.borrow()[1].0, NavigationTarget::Item(1));
}

#[test]
fn compact_rtl_resize_and_removal_keep_identity_and_cancel_old_gestures() {
    let mut f = Fixture::new(true, "h-20");
    assert!(f.hit(f.trigger).unwrap().x > f.hit(f.direct).unwrap().x);
    f.tab(false, f.before);
    f.tab(false, f.trigger);
    f.key(KeyCode::ArrowLeft);
    assert_eq!(f.app.focused_node, Some(f.direct));
    f.key(KeyCode::ArrowRight);
    f.key(KeyCode::ArrowDown);
    let old = f.hit(f.first).unwrap();
    f.app.handle_mouse_press(old, Instant::now());
    f.app.resize_scene_viewport(Size::new(340.0, 360.0));
    assert_eq!(
        f.app.navigation_menus[0].model.layout(),
        NavigationLayout::Vertical
    );
    assert_eq!(f.app.focused_node, Some(f.first));
    f.app.handle_mouse_release(f.hit(f.first).unwrap());
    assert!(f.actions.borrow().is_empty());

    f.tab(false, f.second);
    assert!(f.hit(f.second).is_some());
    assert!(f.hit(f.trigger).is_none());
    f.key(KeyCode::ArrowRight);
    assert_eq!(f.app.focused_node, Some(f.trigger));
    f.key(KeyCode::ArrowLeft);
    assert_eq!(f.app.focused_node, Some(f.first));
    assert!(f.app.blur_navigation_menus());
    f.app.update_frame();
    assert_eq!(f.app.focused_node, None);
    assert!(f.hit(f.first).is_none());

    let core = Rc::clone(f.app.core().unwrap());
    core.borrow_mut().tree_mut().remove_node(f.menu);
    f.app.update_frame();
    assert!(f.app.navigation_menus.is_empty());
    assert!(!f.app.activate_navigation_control(f.first));
    assert_eq!(f.app.focus_order(), [f.before, f.after]);
}

#[cfg(feature = "gpu-tests")]
#[test]
fn retained_navigation_menu_paints_panel_in_native_readback() {
    use crate::{capture_scene_rgba, OffscreenRenderer};

    let mut f = Fixture::new(false, "");
    f.app.set_surface_size(500, 300, 1.0);
    #[cfg(feature = "slug")]
    let font = {
        let mut fonts = crate::CompositeTextSystem::new();
        let data = include_bytes!("../../../../text/tests/fixtures/lato/Lato-Regular.ttf");
        let font = fonts
            .register_sfnt_face(std::sync::Arc::from(data.as_slice()), 0)
            .unwrap();
        f.app.set_text_system(std::sync::Arc::new(fonts));
        f.app.set_slug_font_id(Some(font));
        Some(font)
    };
    #[cfg(not(feature = "slug"))]
    let font = None;

    let backend = if cfg!(target_os = "macos") {
        wgpu::Backend::Metal
    } else {
        wgpu::Backend::Vulkan
    };
    let target = OffscreenRenderer::with_backends(backend.into(), 500, 300)
        .expect("native navigation menu offscreen adapter");
    assert_eq!(target.adapter_info().backend, backend);
    let render = |app: &WgpuApp| {
        capture_scene_rgba(&target, app.scene(), &**app.text_system(), font)
            .expect("navigation menu readback")
    };

    f.tab(false, f.before);
    f.tab(false, f.trigger);
    let closed = render(&f.app);
    f.key(KeyCode::ArrowDown);
    let panel_link = f.hit(f.first).unwrap();
    let open = render(&f.app);
    let y = panel_link.y as usize;
    let row = y * 500 * 4..(y + 1) * 500 * 4;
    assert_ne!(&open[row.clone()], &closed[row.clone()]);
    assert!(f.app.apply_escape_press());
    f.app.update_frame();
    let dismissed = render(&f.app);
    assert_eq!(&dismissed[row.clone()], &closed[row]);
}
