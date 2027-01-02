//! The classes on panels that are painted after the walk: the class on the
//! node of the panel counts, one on its parent or its trigger does not.

use std::time::Instant;

use mikui_core::components::context_menu::{self, ContextEntry};
use mikui_core::components::toast::ToastViewport;
use mikui_core::components::{
    combobox, hover_card, menubar, Combobox, ContextMenu, HoverCard, Menubar, MenubarMenu, Mikui,
    ToastPlacement, View,
};
use mikui_core::headless::toast::ToastVariant;
use mikui_runtime::{AppTree, NodeKind};

use super::*;
use crate::types::Primitive;
use crate::{Point, Size, TextSmoothing, WgpuRendererRegistry};

#[derive(Clone, Copy)]
enum On {
    Node,
    Parent,
    /// For a panel whose trigger is another node.
    Trigger,
    Nothing,
}

fn app(component: impl mikui_core::components::Component + 'static) -> WgpuApp {
    let core = Mikui::new().child(View::new().child(component));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(480.0, 400.0));
    app.rebuild_scene_from_tree();
    app
}

fn find(app: &WgpuApp, wanted: impl Fn(&AppTree, NodeId) -> bool) -> NodeId {
    let core = app.core().unwrap().borrow();
    let tree = core.tree();
    let found = tree.nodes().find(|node| wanted(tree, node.id));
    found.expect("the node").id
}

fn custom(app: &WgpuApp, name: &str) -> NodeId {
    find(app, |tree, id| {
        matches!(
            tree.get(id).map(|node| &node.kind),
            Some(NodeKind::Custom { type_name, .. }) if type_name == name
        )
    })
}

fn mark(app: &mut WgpuApp, node: NodeId, on: On) {
    let core = app.core().unwrap();
    let mut core = core.borrow_mut();
    let tree = core.tree_mut();
    let node = match on {
        On::Node | On::Trigger => node,
        On::Parent => tree.get(node).and_then(|node| node.parent).unwrap(),
        On::Nothing => return,
    };
    let class = format!("{} antialiased", tree.get(node).unwrap().class.raw());
    tree.set_class(node, &class).expect("a class");
}

/// The setting of the innermost part around each text that reads `words`.
fn parts_of(app: &WgpuApp, words: &str) -> Vec<Option<TextSmoothing>> {
    let mut open = Vec::new();
    let mut found = Vec::new();
    for primitive in &app.scene.primitives {
        match primitive {
            Primitive::PushTextSmoothing(part) => open.push(*part),
            Primitive::PopTextSmoothing => {
                open.pop().expect("a pop without its push");
            }
            Primitive::Text(text) if text.content == words => found.push(open.last().copied()),
            _ => {}
        }
    }
    assert!(open.is_empty(), "a push without its pop");
    found
}

fn marked(app: &WgpuApp) -> bool {
    app.scene.primitives.iter().any(|primitive| {
        matches!(
            primitive,
            Primitive::PushTextSmoothing(_) | Primitive::PopTextSmoothing
        )
    })
}

/// `painted` shows the panel of a component whose own node has the class `on`.
fn check(words: &str, painted: impl Fn(On) -> WgpuApp) {
    let part = Some(TextSmoothing::Antialiased);
    assert_eq!(parts_of(&painted(On::Node), words), [part], "on the node");
    assert_eq!(parts_of(&painted(On::Parent), words), [None], "on a parent");
    let plain = painted(On::Nothing);
    assert_eq!(parts_of(&plain, words), [None]);
    assert!(!marked(&plain), "a marker without a class");
}

#[test]
fn the_popup_of_a_menubar() {
    check("Copy", |on| {
        let menu = MenubarMenu::new("File").item("Copy");
        let mut app = app(Menubar::new("Commands").menu(menu));
        let node = custom(&app, menubar::TYPE_NAME);
        mark(&mut app, node, on);
        app.rebuild_scene_from_tree();
        let point = {
            let bar = app.hit_tests.iter().find(|hit| hit.node == node).unwrap();
            Point::new(bar.rect.origin.x + 4.0, bar.rect.center().y)
        };
        app.handle_mouse_press(point, Instant::now());
        app.rebuild_scene_from_tree();
        app.handle_mouse_release(point);
        app.rebuild_scene_from_tree();
        app
    });
}

#[test]
fn the_preview_of_a_hover_card() {
    let painted = |on| {
        let mut app = app(HoverCard::new("Link").content("Details"));
        let trigger = custom(&app, "hover_card_trigger");
        let preview = {
            let core = app.core().unwrap().borrow();
            hover_card::content_id_of(core.tree(), trigger).unwrap()
        };
        assert!(hover_card::open_hover_card(
            app.core().unwrap().borrow_mut().tree_mut(),
            trigger
        ));
        let marked = if matches!(on, On::Trigger) {
            trigger
        } else {
            preview
        };
        mark(&mut app, marked, on);
        app.rebuild_scene_from_tree();
        app
    };
    check("Details", painted);
    assert_eq!(parts_of(&painted(On::Trigger), "Details"), [None]);
}

fn open_context(app: &mut WgpuApp, trigger: NodeId) {
    let at = app.hit_tests.iter().find(|hit| hit.node == trigger);
    let at = at.unwrap().rect.center();
    assert!(app.invoke_context_popup(trigger, Some(at)));
    app.rebuild_scene_from_tree();
}

#[test]
fn the_popup_of_a_context_menu() {
    let painted = |on| {
        let mut app = app(ContextMenu::new("Open here").item("Copy"));
        let trigger = custom(&app, "context_menu_trigger");
        // Opening the menu writes the class of its panel: mark it after.
        open_context(&mut app, trigger);
        let panel = {
            let core = app.core().unwrap().borrow();
            let tree = core.tree();
            let wrapper = tree.get(trigger).and_then(|node| node.parent).unwrap();
            tree.get(wrapper).unwrap().children[1]
        };
        let marked = if matches!(on, On::Trigger) {
            trigger
        } else {
            panel
        };
        mark(&mut app, marked, on);
        app.rebuild_scene_from_tree();
        app
    };
    check("Copy", painted);
    assert_eq!(parts_of(&painted(On::Trigger), "Copy"), [None]);
}

/// The trigger is the only node of this menu.
#[test]
fn the_popup_of_a_context_menu_with_entries() {
    check("Copy", |on| {
        let menu = ContextMenu::new("Open here").entries([ContextEntry::new("Copy")]);
        let mut app = app(menu);
        let trigger = custom(&app, context_menu::RICH_CONTEXT_TRIGGER);
        mark(&mut app, trigger, on);
        app.rebuild_scene_from_tree();
        open_context(&mut app, trigger);
        app
    });
}

#[test]
fn the_list_of_a_combobox() {
    check("Apple", |on| {
        let mut app = app(Combobox::new("Fruit").item("Apple"));
        let node = custom(&app, combobox::TYPE_NAME);
        mark(&mut app, node, on);
        app.rebuild_scene_from_tree();
        assert!(app.apply_tab_press(false));
        app.rebuild_scene_from_tree();
        assert!(app.combobox_key(PhysicalKey::Code(KeyCode::ArrowDown), false, false));
        app.rebuild_scene_from_tree();
        app
    });
}

#[test]
fn the_rows_of_a_toast_viewport() {
    check("Saved", |on| {
        let mut app = app(ToastViewport::new(ToastPlacement::BottomRight));
        let node = find(&app, |tree, id| {
            ToastViewport::placement(tree, id).is_some()
        });
        mark(&mut app, node, on);
        app.push_toast(node, ToastVariant::Info, "Saved", None)
            .expect("a toast");
        app.rebuild_scene_from_tree();
        app
    });
}
