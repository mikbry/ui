#![cfg(target_arch = "wasm32")]
//! #296: bounded property patches through the public ordinary owned mount.

use mikui_runtime::{NodeId, NodeKind, StyleClass};
use mikui_web::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

fn host_app() -> (Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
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

struct Watch {
    observer: web_sys::MutationObserver,
    _callback: Closure<dyn FnMut()>,
}
impl Watch {
    fn new(element: &Element) -> Self {
        let callback = Closure::<dyn FnMut()>::new(|| {});
        let observer = web_sys::MutationObserver::new(callback.as_ref().unchecked_ref()).unwrap();
        let options = web_sys::MutationObserverInit::new();
        options.set_child_list(true);
        options.set_attributes(true);
        options.set_character_data(true);
        options.set_subtree(true);
        observer.observe_with_options(element, &options).unwrap();
        Self {
            observer,
            _callback: callback,
        }
    }
    fn count(&self) -> u32 {
        self.observer.take_records().length()
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

#[wasm_bindgen_test]
fn class_patch_matches_fresh_render_retains_nodes_selection_focus_and_scoped_listeners() {
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let (host, app) = host_app();
    let mount = app
        .child(
            View::new()
                .child(Text::new("A🦀BC").class("text-foreground"))
                .child(TextField::new("A🦀BC"))
                .child(Button::new("action").on_press(move || count.set(count.get() + 1))),
        )
        .child(Card::new().child(Text::new("unrelated unsupported subtree")))
        .mount()
        .unwrap();
    let id = text_id(&mount, "A🦀BC");
    let stylesheet = document().create_element("style").unwrap();
    stylesheet.set_text_content(Some(
        ".issue-296-text-class { color: rgb(12, 34, 56); font-weight: 700; }",
    ));
    host.append_child(&stylesheet).unwrap();
    let root = mount.tree().root();
    let parent = mount.tree().get(root).unwrap().children[0];
    let view = mount.root().first_element_child().unwrap();
    let target = view.first_element_child().unwrap();
    let payload = target.first_child().unwrap();
    let input: HtmlInputElement = view.children().item(1).unwrap().dyn_into().unwrap();
    let action: HtmlElement = view.children().item(2).unwrap().dyn_into().unwrap();
    let unrelated = mount.root().last_element_child().unwrap();
    let unrelated_payload = unrelated.first_child().unwrap();
    target.set_attribute("data-host", "keep").unwrap();
    target
        .set_attribute("style", "letter-spacing: 1px")
        .unwrap();
    let style = target.get_attribute("style");
    let role = target.get_attribute("role");
    let (other_host, other_app) = host_app();
    let other = other_app
        .child(View::new().child(Text::new("A🦀BC").class("text-foreground")))
        .mount()
        .unwrap();
    assert_eq!(id, text_id(&other, "A🦀BC"));
    let other_html = other.root().inner_html();
    let other_watch = Watch::new(other.root());
    let watch = Watch::new(mount.root());
    let sibling_revision = mount
        .tree()
        .subtree_revision(text_id(&mount, "unrelated unsupported subtree"));
    let epoch = mount.tree().epoch();
    let before = mount.tree().subtree_revision(id);
    input.focus().unwrap();
    input
        .set_selection_range_with_direction(1, 4, "backward")
        .unwrap();
    let blurs = Rc::new(Cell::new(0));
    let counter = blurs.clone();
    let blur = Closure::<dyn FnMut()>::new(move || counter.set(counter.get() + 1));
    input
        .add_event_listener_with_callback("blur", blur.as_ref().unchecked_ref())
        .unwrap();
    assert!(mount.set_text_class(id, "font-bold").unwrap());
    assert_eq!(watch.count(), 1, "exactly one class attribute write");
    assert_eq!(target.class_name(), "font-bold");
    assert_eq!(view.first_element_child().unwrap(), target);
    assert_eq!(target.first_child().unwrap(), payload);
    assert_eq!(
        document().active_element().unwrap(),
        Element::from(input.clone())
    );
    assert_eq!(input.selection_start().unwrap(), Some(1));
    assert_eq!(input.selection_end().unwrap(), Some(4));
    assert_eq!(
        input.selection_direction().unwrap().as_deref(),
        Some("backward")
    );
    assert_eq!(blurs.get(), 0);
    // Test document selection separately: creating one can itself reset an
    // input selection in Chrome, before any retained operation is called.
    let selection = document().get_selection().unwrap().unwrap();
    selection
        .set_base_and_extent(&payload, 5, &payload, 1)
        .unwrap();
    let class = "text-primary font-bold md:text-lg issue-296-text-class";
    assert!(mount.set_text_class(id, class).unwrap());
    assert_eq!(watch.count(), 1);
    let computed = web_sys::window()
        .unwrap()
        .get_computed_style(&target)
        .unwrap()
        .unwrap();
    assert_eq!(
        computed.get_property_value("color").unwrap(),
        "rgb(12, 34, 56)"
    );
    assert_eq!(computed.get_property_value("font-weight").unwrap(), "700");
    assert_eq!(selection.anchor_node().unwrap(), payload);
    assert_eq!(selection.focus_node().unwrap(), payload);
    assert_eq!(
        (selection.anchor_offset(), selection.focus_offset()),
        (5, 1)
    );
    assert_eq!(target.get_attribute("style"), style);
    assert_eq!(target.get_attribute("data-host").as_deref(), Some("keep"));
    assert_eq!(target.get_attribute("role"), role);
    assert_eq!(mount.root().last_element_child().unwrap(), unrelated);
    assert_eq!(unrelated.first_child().unwrap(), unrelated_payload);
    assert_eq!(
        mount
            .tree()
            .subtree_revision(text_id(&mount, "unrelated unsupported subtree")),
        sibling_revision
    );
    assert_ne!(mount.tree().subtree_revision(id), before);
    assert_eq!(
        mount.tree().subtree_revision(id),
        mount.tree().subtree_revision(parent)
    );
    assert_eq!(
        mount.tree().subtree_revision(id),
        mount.tree().subtree_revision(root)
    );
    assert_eq!(mount.tree().epoch(), epoch);
    assert!(mount.tree().is_dirty());
    assert_eq!(mount.tree().get(id).unwrap().class.raw(), class);
    assert_eq!(
        mount.tree().get(id).unwrap().resolved,
        StyleClass::from_str(class).parse().unwrap()
    );
    let revision = mount.tree().subtree_revision(root);
    assert!(!mount.set_text_class(id, class).unwrap());
    assert_eq!(watch.count(), 0);
    assert_eq!(mount.tree().subtree_revision(root), revision);
    let (fresh_host, fresh_app) = host_app();
    let fresh = fresh_app
        .child(Text::new("A🦀BC").class(class))
        .mount()
        .unwrap();
    assert_eq!(
        fresh
            .root()
            .first_element_child()
            .unwrap()
            .get_attribute("class"),
        target.get_attribute("class")
    );
    assert_eq!(other.root().inner_html(), other_html);
    assert_eq!(other_watch.count(), 0);
    // Reorder compatibility, then another class patch through retained binding.
    let ids = mount.tree().get(parent).unwrap().children.clone();
    mount
        .reorder_children(parent, &[ids[2], ids[0], ids[1]])
        .unwrap();
    assert!(mount.set_text_class(id, "").unwrap());
    assert!(!target.has_attribute("class"));
    assert_eq!(target.first_child().unwrap(), payload);
    action.click();
    assert_eq!(calls.get(), 1);
    input.set_value("after");
    input
        .dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    assert!(
        matches!(&mount.tree().get(ids[1]).unwrap().kind, NodeKind::TextField(p) if p.value == "after")
    );
    assert!(mount.set_text(id, "content after style").unwrap());
    input
        .remove_event_listener_with_callback("blur", blur.as_ref().unchecked_ref())
        .unwrap();
    selection.remove_all_ranges().unwrap();
    drop(mount);
    action.click();
    assert_eq!(calls.get(), 1, "owner disposal removes retained handlers");
    assert!(other.root().is_connected());
    drop(other);
    drop(fresh);
    host.remove();
    other_host.remove();
    fresh_host.remove();
}

#[wasm_bindgen_test]
fn unsupported_targets_visibility_and_busy_borrows_are_write_free() {
    let (host, app) = host_app();
    let mount = app
        .child(Text::new("plain"))
        .child(Text::from_markup("<strong>rich</strong>"))
        .child(Button::new("button"))
        .child(Card::new().child(Text::new("card")))
        .child(AspectRatio::new().child(Text::new("ratio")))
        .mount()
        .unwrap();
    let id = text_id(&mount, "plain");
    let root = mount.tree().root();
    let button = mount
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::Button(_)))
        .unwrap()
        .id;
    let watch = Watch::new(mount.root());
    let html = mount.root().inner_html();
    let revision = mount.tree().subtree_revision(root);
    for id in [
        root,
        button,
        text_id(&mount, "rich"),
        text_id(&mount, "card"),
        text_id(&mount, "ratio"),
    ] {
        assert!(matches!(
            mount.set_text_class(id, "font-bold"),
            Err(DomUpdateError::UnsupportedScope(_))
        ));
    }
    assert!(matches!(
        mount.set_text_class(NodeId::from_raw(id.index(), id.generation() + 1), "x"),
        Err(DomUpdateError::MissingNode(_))
    ));
    assert!(matches!(
        mount.set_text_class(id, "font-bold hidden"),
        Err(DomUpdateError::UnsupportedVisibility)
    ));
    let guard = mount.tree();
    assert!(matches!(
        mount.set_text_class(id, "x"),
        Err(DomUpdateError::Busy)
    ));
    drop(guard);
    assert_eq!(mount.root().inner_html(), html);
    assert_eq!(mount.tree().subtree_revision(root), revision);
    assert_eq!(watch.count(), 0);
    assert!(mount.set_text_class(id, "font-bold").unwrap());
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn component_owned_text_rejects_while_disclosure_handlers_remain_live() {
    let (host, app) = host_app();
    let mount = app
        .child(
            Collapsible::new("open")
                .default_open(false)
                .child(Text::new("projected")),
        )
        .mount()
        .unwrap();
    let id = text_id(&mount, "projected");
    let custom = mount
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::Custom { .. }))
        .unwrap()
        .id;
    let watch = Watch::new(mount.root());
    let revision = mount.tree().subtree_revision(id);
    assert!(matches!(
        mount.set_text_class(id, "font-bold"),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    assert!(matches!(
        mount.set_text_class(custom, "font-bold"),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    assert_eq!(watch.count(), 0);
    assert_eq!(mount.tree().subtree_revision(id), revision);
    let trigger: HtmlElement = mount
        .root()
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let content = trigger.next_element_sibling().unwrap();
    assert!(content.has_attribute("hidden"));
    trigger.click();
    assert!(!content.has_attribute("hidden"));
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn stale_structures_reject_even_equal_classes_and_recover_with_original_bindings() {
    let (host, app) = host_app();
    let mount = app
        .child(
            View::new()
                .child(Text::new("target"))
                .child(Text::new("sibling")),
        )
        .child(View::new())
        .mount()
        .unwrap();
    let id = text_id(&mount, "target");
    let view = mount.root().first_element_child().unwrap();
    let target = view.first_element_child().unwrap();
    let payload = target.first_child().unwrap();
    let sibling = view.last_element_child().unwrap();
    let elsewhere = mount.root().last_element_child().unwrap();
    let revision = mount.tree().subtree_revision(mount.tree().root());
    let reject = || {
        let watch = Watch::new(mount.root());
        let html = mount.root().inner_html();
        for class in ["font-bold", ""] {
            assert!(matches!(
                mount.set_text_class(id, class),
                Err(DomUpdateError::StaleBinding(_))
            ));
        }
        assert_eq!(watch.count(), 0);
        assert_eq!(mount.root().inner_html(), html);
        assert_eq!(mount.tree().get(id).unwrap().class.raw(), "");
        assert_eq!(mount.tree().subtree_revision(mount.tree().root()), revision);
    };
    let clone = target.clone_node_with_deep(true).unwrap();
    view.replace_child(&clone, &target).unwrap();
    reject();
    view.replace_child(&target, &clone).unwrap();
    elsewhere.append_child(&target).unwrap();
    reject();
    view.insert_before(&target, Some(&sibling)).unwrap();
    view.append_child(&target).unwrap();
    reject();
    view.insert_before(&target, Some(&sibling)).unwrap();
    let injected = document().create_text_node("injected");
    view.append_child(&injected).unwrap();
    reject();
    injected.remove();
    target.append_child(&injected).unwrap();
    reject();
    injected.remove();
    let markup = document().create_element("em").unwrap();
    target.replace_child(&markup, &payload).unwrap();
    reject();
    target.replace_child(&payload, &markup).unwrap();
    payload.set_node_value(Some("external"));
    reject();
    payload.set_node_value(Some("target"));
    elsewhere.append_child(&view).unwrap();
    reject();
    mount.root().insert_before(&view, Some(&elsewhere)).unwrap();
    mount.root().remove();
    reject();
    host.append_child(mount.root()).unwrap();
    assert!(mount.set_text_class(id, "font-bold").unwrap());
    assert_eq!(target.first_child().unwrap(), payload);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn throwing_dom_write_is_a_failure_negative_and_retry_preserves_tree_and_payload() {
    let (host, app) = host_app();
    let mount = app
        .child(Text::new("payload").class("text-foreground"))
        .mount()
        .unwrap();
    let id = text_id(&mount, "payload");
    let target = mount.root().first_element_child().unwrap();
    let payload = target.first_child().unwrap();
    let revision = mount.tree().subtree_revision(id);
    let html = target.outer_html();
    let watch = Watch::new(mount.root());
    let fail = js_sys::Function::new_no_args("throw new Error('injected class write failure')");
    js_sys::Reflect::set(&target, &JsValue::from_str("setAttribute"), &fail).unwrap();
    assert!(matches!(
        mount.set_text_class(id, "font-bold"),
        Err(DomUpdateError::Dom(_))
    ));
    assert_eq!(watch.count(), 0);
    assert_eq!(target.outer_html(), html);
    assert_eq!(mount.tree().subtree_revision(id), revision);
    assert_eq!(mount.tree().get(id).unwrap().class.raw(), "text-foreground");
    js_sys::Reflect::delete_property(target.as_ref(), &"setAttribute".into()).unwrap();
    assert!(mount.set_text_class(id, "font-bold").unwrap());
    // The empty-class removal path is fallible too.
    assert_eq!(watch.count(), 1);
    let fail = js_sys::Function::new_with_args(
        "name",
        "Element.prototype.removeAttribute.call(this, name);
         throw new Error('injected failure after class removal');",
    );
    js_sys::Reflect::set(&target, &"removeAttribute".into(), &fail).unwrap();
    let revision = mount.tree().subtree_revision(id);
    assert!(matches!(
        mount.set_text_class(id, ""),
        Err(DomUpdateError::Dom(_))
    ));
    assert_eq!(watch.count(), 2);
    assert_eq!(mount.tree().subtree_revision(id), revision);
    assert_eq!(target.class_name(), "font-bold");
    js_sys::Reflect::delete_property(target.as_ref(), &"removeAttribute".into()).unwrap();
    assert!(mount.set_text_class(id, "").unwrap());
    assert!(!target.has_attribute("class"));
    assert_eq!(target.first_child().unwrap(), payload);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn empty_text_label_and_existing_hidden_class_keep_their_creation_mapping() {
    let (host, app) = host_app();
    let mount = app
        .child(Text::new(""))
        .child(Label::new("label").for_id("field"))
        .child(Text::new("hidden text").class("hidden text-foreground"))
        .mount()
        .unwrap();
    for content in ["", "label", "hidden text"] {
        let id = text_id(&mount, content);
        let index = mount
            .tree()
            .get(mount.tree().root())
            .unwrap()
            .children
            .iter()
            .position(|child| *child == id)
            .unwrap();
        let target = mount.root().children().item(index as u32).unwrap();
        let payload = target.first_child();
        let class = if content == "hidden text" {
            "hidden font-bold"
        } else {
            "font-bold"
        };
        assert!(mount.set_text_class(id, class).unwrap());
        assert_eq!(target.first_child(), payload);
        if content == "label" {
            assert_eq!(target.tag_name(), "LABEL");
            assert_eq!(target.get_attribute("for").as_deref(), Some("field"));
        }
        if content == "hidden text" {
            assert!(target.has_attribute("hidden"));
            assert!(matches!(
                mount.set_text_class(id, "font-bold"),
                Err(DomUpdateError::UnsupportedVisibility)
            ));
        }
    }
    drop(mount);
    host.remove();
}
