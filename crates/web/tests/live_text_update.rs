#![cfg(target_arch = "wasm32")]
//! #296: ordinary entrypoint, post-mount Text update in real Chrome.

use mikui_runtime::{NodeId, NodeKind};
use mikui_web::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn host_app() -> (web_sys::Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    // The ordinary entrypoint has already resolved its host. Permit another
    // independent ordinary mount without duplicate document IDs.
    host.remove_attribute("id").unwrap();
    (host, app)
}

fn text_id(mount: &DomMount, content: &str) -> NodeId {
    mount
        .tree()
        .nodes()
        .find_map(|node| match &node.kind {
            NodeKind::Text(text) if text.content == content => Some(node.id),
            _ => None,
        })
        .unwrap()
}

fn button(mount: &DomMount) -> web_sys::HtmlElement {
    mount
        .root()
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn first_action(mount: &DomMount) -> mikui_runtime::ActionId {
    mount
        .tree()
        .nodes()
        .find_map(|node| match &node.kind {
            NodeKind::Button(props) => props.on_press,
            _ => None,
        })
        .unwrap()
}

#[wasm_bindgen_test]
fn normal_mount_text_update_retains_siblings_focus_and_scoped_actions() {
    let count_a = Rc::new(Cell::new(0));
    let count_b = Rc::new(Cell::new(0));
    let (host_a, app_a) = host_app();
    let counter = count_a.clone();
    let mount_a = app_a
        .child(
            View::new()
                .child(Text::new("before").class("text-foreground"))
                .child(Text::new("unchanged"))
                .child(Button::new("A").on_press(move || counter.set(counter.get() + 1))),
        )
        .mount()
        .unwrap();
    let target_id = text_id(&mount_a, "before");
    let target = mount_a
        .root()
        .query_selector(".text-foreground")
        .unwrap()
        .unwrap();
    let parent = target.parent_element().unwrap();
    let sibling = target.next_element_sibling().unwrap();
    let sibling_text = sibling.first_child().unwrap();
    let button_a = button(&mount_a);
    button_a.click();
    assert_eq!(count_a.get(), 1);

    let (host_b, app_b) = host_app();
    let counter = count_b.clone();
    let mount_b = app_b
        .child(
            View::new()
                .child(Text::new("before"))
                .child(Text::new("unchanged"))
                .child(Button::new("B").on_press(move || counter.set(counter.get() + 1))),
        )
        .mount()
        .unwrap();
    assert_eq!(target_id, text_id(&mount_b, "before"));
    assert_eq!(first_action(&mount_a), first_action(&mount_b));
    let button_b = button(&mount_b);
    let root_b = mount_b.root().clone();

    button_a.focus().unwrap();
    let root_a = mount_a.root().clone();
    assert!(mount_a.tree().is_dirty());
    let action_epoch = mount_a.tree().epoch();
    assert!(mount_a
        .set_text(target_id, "after 🦀 <em>literal</em>")
        .unwrap());
    assert!(
        mount_a.tree().is_dirty(),
        "targeted patch must not clear pending action dirtiness"
    );
    assert_eq!(mount_a.tree().epoch(), action_epoch);
    assert_eq!(target.text_content().unwrap(), "after 🦀 <em>literal</em>");
    assert_eq!(target.children().length(), 0, "update remains plain text");
    assert_eq!(target.class_name(), "text-foreground");
    assert_eq!(mount_a.root(), &root_a);
    assert_eq!(target.parent_element().unwrap(), parent);
    assert_eq!(parent.children().item(0).unwrap(), target);
    assert_eq!(target.next_element_sibling().unwrap(), sibling);
    assert_eq!(sibling.first_child().unwrap(), sibling_text);
    assert_eq!(button(&mount_a), button_a);
    assert_eq!(
        document().active_element().unwrap(),
        button_a.clone().into()
    );
    assert_eq!(mount_b.root(), &root_b);
    assert_eq!(button(&mount_b), button_b);
    assert_eq!(text_id(&mount_b, "before"), target_id);
    assert_eq!(
        mount_b
            .root()
            .query_selector("p")
            .unwrap()
            .unwrap()
            .text_content()
            .unwrap(),
        "before"
    );
    assert_eq!(text_id(&mount_a, "after 🦀 <em>literal</em>"), target_id);

    let target_text = target.first_child().unwrap();
    let revision = mount_a.tree().subtree_revision(target_id);
    assert!(!mount_a
        .set_text(target_id, "after 🦀 <em>literal</em>")
        .unwrap());
    assert_eq!(
        target.first_child().unwrap(),
        target_text,
        "equal update is DOM quiet"
    );
    assert_eq!(mount_a.tree().subtree_revision(target_id), revision);
    button_a.click();
    assert_eq!((count_a.get(), count_b.get()), (2, 0));
    button_b.click();
    assert_eq!((count_a.get(), count_b.get()), (2, 1));

    drop(mount_a);
    assert_eq!(host_a.children().length(), 0);
    assert!(mount_b.root().is_connected());
    button_b.click();
    assert_eq!((count_a.get(), count_b.get()), (2, 2));
    drop(mount_b);
    host_a.remove();
    host_b.remove();
}

#[wasm_bindgen_test]
fn unsupported_or_detached_targets_fail_before_mutation() {
    let (host, app) = host_app();
    let mount = app
        .child(Text::from_markup("<strong>rich</strong>"))
        .child(Text::new("plain"))
        .child(Button::new("button"))
        .mount()
        .unwrap();
    let plain = text_id(&mount, "plain");
    let rich = text_id(&mount, "rich");
    let button_id = mount
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::Button(_)))
        .unwrap()
        .id;
    let html = mount.root().inner_html();
    let revision = mount.tree().subtree_revision(mount.tree().root());
    let root = mount.tree().root();
    for id in [
        rich,
        button_id,
        root,
        NodeId::from_raw(plain.index(), plain.generation() + 1),
    ] {
        assert!(mount.set_text(id, "rejected").is_err());
    }
    assert_eq!(mount.root().inner_html(), html);
    assert_eq!(mount.tree().subtree_revision(mount.tree().root()), revision);
    let target = mount.root().children().item(1).unwrap();
    let injected = document().create_element("em").unwrap();
    target.append_child(&injected).unwrap();
    assert!(mount.set_text(plain, "plain").is_err());
    assert_eq!(mount.tree().subtree_revision(root), revision);
    injected.remove();
    assert!(!mount.set_text(plain, "plain").unwrap());
    target.remove();
    assert!(mount.set_text(plain, "detached").is_err());
    assert_eq!(text_id(&mount, "plain"), plain);
    mount.root().append_child(&target).unwrap();
    mount.root().remove();
    assert!(mount.set_text(plain, "detached wrapper").is_err());
    assert_eq!(text_id(&mount, "plain"), plain);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn empty_text_updates_and_run_remains_page_lifetime() {
    let (host, app) = host_app();
    let payload = Rc::new(Cell::new(0));
    let weak_payload = Rc::downgrade(&payload);
    let action_payload = payload.clone();
    let mount = app
        .child(Text::new(""))
        .child(Button::new("owned").on_press(move || action_payload.set(action_payload.get() + 1)))
        .mount()
        .unwrap();
    drop(payload);
    let id = text_id(&mount, "");
    let target = mount.root().first_element_child().unwrap();
    assert!(mount.set_text(id, "filled").unwrap());
    assert!(mount.set_text(id, "").unwrap());
    assert_eq!(mount.root().first_element_child().unwrap(), target);
    assert_eq!(target.text_content().unwrap(), "");
    drop(mount);
    assert!(
        weak_payload.upgrade().is_none(),
        "disposing the mount releases its action payload"
    );
    host.remove();

    let (host, app) = host_app();
    let counter = Rc::new(Cell::new(0));
    let action_counter = counter.clone();
    app.child(
        Button::new("persist").on_press(move || action_counter.set(action_counter.get() + 1)),
    )
    .run()
    .unwrap();
    let button: web_sys::HtmlElement = host
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    button.click();
    assert_eq!(counter.get(), 1);
    mikui_web::render::dispose_windowed_collections(&host);
    host.remove();
}

#[wasm_bindgen_test]
fn direction_updates_keep_the_focused_button_and_nested_scope() {
    use mikui_core::layout::Direction::{Ltr, Rtl};
    let (host, app) = host_app();
    let calls = Rc::new(Cell::new(0));
    let counter = calls.clone();
    let mount = app
        .child(
            View::new()
                .direction(Rtl)
                .child(Button::new("Pay").on_press(move || counter.set(counter.get() + 1)))
                .child(View::new().direction(Ltr).child(Text::new("INV-42"))),
        )
        .mount()
        .unwrap();
    let id = {
        let tree = mount.tree();
        tree.get(tree.root()).unwrap().children[0]
    };
    let control = button(&mount);
    control.focus().unwrap();
    let element = control.parent_element().unwrap();
    let nested = element.query_selector("[dir=ltr]").unwrap().unwrap();
    assert_eq!(element.get_attribute("dir").as_deref(), Some("rtl"));
    assert!(!mount.set_direction(id, Some(Rtl)).unwrap());
    assert!(mount.set_direction(id, Some(Ltr)).unwrap());
    assert_eq!(element.get_attribute("dir").as_deref(), Some("ltr"));
    assert!(mount.set_direction(id, None).unwrap());
    assert!(!element.has_attribute("dir"));
    assert_eq!(nested.get_attribute("dir").as_deref(), Some("ltr"));
    assert_eq!(button(&mount), control);
    assert_eq!(document().active_element().unwrap(), control.clone().into());
    control.click();
    assert_eq!(calls.get(), 1);
    element.set_attribute("dir", "rtl").unwrap();
    assert!(mount.set_direction(id, Some(Ltr)).is_err());
    assert_eq!(mount.tree().direction_scope(id), None);
    host.remove();
}

#[wasm_bindgen_test]
fn pagination_chevrons_follow_live_inherited_direction() {
    use mikui_core::components::PaginationLinks;
    use mikui_core::layout::Direction::{Ltr, Rtl};

    let (host, app) = host_app();
    let mount = app
        .child(
            View::new().direction(Ltr).child(
                PaginationLinks::new()
                    .previous("#previous", "Previous")
                    .page("2", "#page-2", true)
                    .next("#next", "Next"),
            ),
        )
        .mount()
        .unwrap();
    let container = {
        let tree = mount.tree();
        tree.get(tree.root()).unwrap().children[0]
    };
    let icon = |direction| {
        mount
            .root()
            .query_selector(&format!(
                "[data-direction={direction}] [data-slot=pagination-chevron] svg"
            ))
            .unwrap()
            .unwrap()
    };
    let icons = [icon("previous"), icon("next")];
    let scale = |element: &web_sys::Element| {
        mikui_web::utils::window()
            .get_computed_style(element)
            .unwrap()
            .unwrap()
            .get_property_value("scale")
            .unwrap()
    };
    assert!(icons.iter().all(|icon| scale(icon) == "none"));
    assert!(mount.set_direction(container, Some(Rtl)).unwrap());
    assert!(icons.iter().all(|icon| scale(icon) == "-1 1"));
    assert_eq!([icon("previous"), icon("next")], icons);
    let shadow_host = document().create_element("div").unwrap();
    document()
        .body()
        .unwrap()
        .append_child(&shadow_host)
        .unwrap();
    let shadow = shadow_host
        .attach_shadow(&web_sys::ShadowRootInit::new(
            web_sys::ShadowRootMode::Closed,
        ))
        .unwrap();
    shadow.append_child(&host).unwrap();
    assert!(icons.iter().all(|icon| scale(icon) == "-1 1"));
    assert!(mount.set_direction(container, Some(Ltr)).unwrap());
    assert!(icons.iter().all(|icon| scale(icon) == "none"));
    shadow_host.remove();
}
