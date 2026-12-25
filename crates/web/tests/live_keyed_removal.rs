#![cfg(target_arch = "wasm32")]
//! Real ordinary mounts: bounded keyed removal, immediate cleanup and reentrant callbacks.

use mikui_runtime::{NodeId, NodeKind};
use mikui_web::prelude::*;
use std::cell::{Cell, RefCell};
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

fn children(mount: &DomMount, parent: NodeId) -> Vec<NodeId> {
    mount.tree().get(parent).unwrap().children.clone()
}

fn elements(parent: &Element) -> Vec<Element> {
    (0..parent.children().length())
        .map(|at| parent.children().item(at).unwrap())
        .collect()
}

struct Observer {
    observer: web_sys::MutationObserver,
    _callback: Closure<dyn FnMut()>,
}

impl std::ops::Deref for Observer {
    type Target = web_sys::MutationObserver;
    fn deref(&self) -> &Self::Target {
        &self.observer
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

fn watch(parent: &Element) -> Observer {
    let callback = Closure::<dyn FnMut()>::new(|| {});
    let observer = web_sys::MutationObserver::new(callback.as_ref().unchecked_ref()).unwrap();
    let options = web_sys::MutationObserverInit::new();
    options.set_child_list(true);
    options.set_subtree(true);
    observer.observe_with_options(parent, &options).unwrap();
    Observer {
        observer,
        _callback: callback,
    }
}

fn action(mount: &DomMount, id: NodeId) -> mikui_runtime::ActionId {
    let tree = mount.tree();
    let NodeKind::Button(props) = &tree.get(id).unwrap().kind else {
        panic!("button")
    };
    props.on_press.unwrap()
}

#[wasm_bindgen_test]
fn removal_after_reorder_releases_descendants_and_keeps_other_owners_and_native_state() {
    let calls = Rc::new(Cell::new(0));
    let removed_calls = Rc::new(Cell::new(0));
    let payload = Rc::new(());
    let weak = Rc::downgrade(&payload);
    let count = calls.clone();
    let removed_count = removed_calls.clone();
    let (host, app) = host_app();
    let mount = app
        .child(
            View::new().child(Text::new("removed text")).child(
                View::new()
                    .child(Button::new("removed action").on_press(move || {
                        let _keep = &payload;
                        removed_count.set(removed_count.get() + 1);
                    }))
                    .child(TextField::new("removed field")),
            ),
        )
        .child(TextField::new("A🦀BC"))
        .child(Text::new("surviving text"))
        .child(Button::new("surviving action").on_press(move || count.set(count.get() + 1)))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let removed_ids: Vec<_> = mount
        .tree()
        .nodes()
        .filter(|node| node.id != root && !ids[1..].contains(&node.id))
        .map(|node| node.id)
        .collect();
    let removed_action = removed_ids
        .iter()
        .find_map(|id| {
            let tree = mount.tree();
            match &tree.get(*id).unwrap().kind {
                NodeKind::Button(p) => p.on_press,
                _ => None,
            }
        })
        .unwrap();
    let originals = elements(mount.root());
    let removed_button: HtmlElement = originals[0]
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let removed_input: HtmlInputElement = originals[0]
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let input: HtmlInputElement = originals[1].clone().dyn_into().unwrap();
    let button: HtmlElement = originals[3].clone().dyn_into().unwrap();
    let text_node = originals[2].first_child().unwrap();
    let (other_host, other_app) = host_app();
    let other_count = Rc::new(Cell::new(0));
    let count = other_count.clone();
    let other = other_app
        .child(Button::new("other").on_press(move || count.set(count.get() + 1)))
        .mount()
        .unwrap();
    let other_nodes = elements(other.root());
    let other_id = children(&other, other.tree().root())[0];
    assert_eq!(action(&other, other_id), removed_action);
    let other_watch = watch(other.root());
    let keyed = mount
        .keyed_children(
            root,
            &[
                ("gone", ids[0]),
                ("input", ids[1]),
                ("text", ids[2]),
                ("button", ids[3]),
            ],
        )
        .unwrap();
    keyed.reorder(&["input", "text", "gone", "button"]).unwrap();
    input.focus().unwrap();
    input
        .set_selection_range_with_direction(1, 4, "backward")
        .unwrap();
    let blurs = Rc::new(Cell::new(0));
    let count = blurs.clone();
    let blur = Closure::<dyn FnMut()>::new(move || count.set(count.get() + 1));
    input
        .add_event_listener_with_callback("blur", blur.as_ref().unchecked_ref())
        .unwrap();
    let epoch = mount.tree().epoch();
    let revision = mount.tree().subtree_revision(root);
    let retained_revisions: Vec<_> = ids[1..]
        .iter()
        .map(|id| mount.tree().subtree_revision(*id))
        .collect();
    keyed.remove(&"gone").unwrap();
    assert!(
        weak.upgrade().is_none(),
        "removed action payload must die before mount disposal"
    );
    assert!(!mount.tree().actions().contains(removed_action));
    for id in removed_ids {
        assert!(mount.tree().get(id).is_none());
        assert!(matches!(
            mount.set_text_class(id, "font-bold"),
            Err(DomUpdateError::MissingNode(_))
        ));
    }
    assert_eq!(children(&mount, root), [ids[1], ids[2], ids[3]]);
    assert_eq!(
        elements(mount.root()),
        [
            originals[1].clone(),
            originals[2].clone(),
            originals[3].clone()
        ]
    );
    assert_eq!(document().active_element(), Some(input.clone().into()));
    assert_eq!(input.selection_start().unwrap(), Some(1));
    assert_eq!(input.selection_end().unwrap(), Some(4));
    assert_eq!(
        input.selection_direction().unwrap().as_deref(),
        Some("backward")
    );
    assert_eq!(blurs.get(), 0);
    assert_eq!(mount.tree().focused_text_field(), Some(ids[1]));
    assert_eq!(mount.tree().epoch(), epoch);
    assert!(mount.tree().is_dirty());
    assert_ne!(mount.tree().subtree_revision(root), revision);
    assert_eq!(
        ids[1..]
            .iter()
            .map(|id| mount.tree().subtree_revision(*id))
            .collect::<Vec<_>>(),
        retained_revisions
    );
    assert_eq!(originals[2].first_child(), Some(text_node));
    let revision = mount.tree().subtree_revision(root);
    removed_button.click();
    for event in [
        "input",
        "focus",
        "blur",
        "selectionchange",
        "keyup",
        "mouseup",
    ] {
        removed_input.set_value("stale event");
        removed_input
            .dispatch_event(&web_sys::Event::new(event).unwrap())
            .unwrap();
    }
    assert_eq!(removed_calls.get(), 0);
    assert_eq!(
        mount.tree().focused_text_field(),
        Some(ids[1]),
        "saved removed blur handler must be detached"
    );
    assert_eq!(mount.tree().subtree_revision(root), revision);
    input.set_value("edited 🦀");
    input
        .dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    assert!(
        matches!(&mount.tree().get(ids[1]).unwrap().kind,NodeKind::TextField(p) if p.value=="edited 🦀")
    );
    button.click();
    assert_eq!(calls.get(), 1);
    other_nodes[0]
        .clone()
        .dyn_into::<HtmlElement>()
        .unwrap()
        .click();
    assert_eq!(other_count.get(), 1);
    assert_eq!(elements(other.root()), other_nodes);
    assert_eq!(other_watch.take_records().length(), 0);
    mount.set_text_class(ids[2], "font-bold").unwrap();
    mount.set_text(ids[2], "updated after removal").unwrap();
    keyed.reorder(&["button", "text", "input"]).unwrap();
    assert!(matches!(
        keyed.reorder(&["gone", "button", "text", "input"]),
        Err(DomUpdateError::MissingNode(_))
    ));
    assert!(matches!(
        keyed.remove(&"gone"),
        Err(DomUpdateError::MissingNode(_))
    ));
    input
        .remove_event_listener_with_callback("blur", blur.as_ref().unchecked_ref())
        .unwrap();
    drop(keyed);
    drop(mount);
    button.click();
    input
        .dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    assert_eq!(calls.get(), 1);
    assert!(other.root().is_connected());
    drop(other);
    host.remove();
    other_host.remove();
}

#[wasm_bindgen_test]
fn nested_removal_keeps_document_selection_and_can_empty_the_list() {
    let (host, app) = host_app();
    let mount = app
        .child(
            View::new()
                .child(Text::new("before"))
                .child(View::new().child(Text::new("selected A🦀BC")))
                .child(Text::new("after")),
        )
        .child(Card::new().child(Text::new("unrelated unsupported subtree")))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let parent = children(&mount, root)[0];
    let ids = children(&mount, parent);
    let container = mount.root().first_element_child().unwrap();
    let originals = elements(&container);
    let unrelated = mount.root().last_element_child().unwrap();
    let unrelated_html = unrelated.inner_html();
    let selected = originals[1]
        .first_element_child()
        .unwrap()
        .first_child()
        .unwrap();
    let selection = document().get_selection().unwrap().unwrap();
    selection
        .set_base_and_extent(&selected, 12, &selected, 3)
        .unwrap();
    let keyed = mount
        .keyed_children(
            parent,
            &[("before", ids[0]), ("selected", ids[1]), ("after", ids[2])],
        )
        .unwrap();
    keyed.remove(&"before").unwrap();
    assert_eq!(selection.anchor_node(), Some(selected.clone()));
    assert_eq!(selection.focus_node(), Some(selected.clone()));
    assert_eq!(selection.anchor_offset(), 12);
    assert_eq!(selection.focus_offset(), 3);
    keyed.remove(&"after").unwrap();
    assert_eq!(elements(&container), [originals[1].clone()]);
    assert_eq!(selection.anchor_offset(), 12);
    assert_eq!(selection.focus_offset(), 3);
    keyed.remove(&"selected").unwrap();
    assert!(children(&mount, parent).is_empty());
    assert_eq!(container.child_nodes().length(), 0);
    assert!(!keyed.reorder(&[]).unwrap());
    assert_eq!(unrelated.inner_html(), unrelated_html);
    assert_eq!(mount.root().last_element_child(), Some(unrelated));
    drop(keyed);
    drop(mount);
    selection.remove_all_ranges().unwrap();
    host.remove();
}

#[wasm_bindgen_test]
fn invalid_keys_ids_parent_and_busy_reject_without_writes_and_recover() {
    let (host, app) = host_app();
    let mount = app
        .child(Text::new("a"))
        .child(View::new().child(Text::new("nested")))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let nested = children(&mount, ids[1])[0];
    let stale = NodeId::from_raw(ids[0].index(), ids[0].generation() + 1);
    let keyed = mount
        .keyed_children(root, &[("a", ids[0]), ("view", ids[1])])
        .unwrap();
    let observer = watch(mount.root());
    let revision = mount.tree().subtree_revision(root);
    let html = mount.root().inner_html();
    assert!(matches!(
        keyed.remove(&"unknown"),
        Err(DomUpdateError::InvalidKeys)
    ));
    for (parent, child) in [(root, root), (root, nested), (ids[1], ids[0])] {
        assert!(matches!(
            mount.remove_child(parent, child),
            Err(DomUpdateError::InvalidKeys)
        ));
    }
    for (parent, child) in [(stale, ids[0]), (root, stale)] {
        assert!(
            matches!(mount.remove_child(parent,child),Err(DomUpdateError::MissingNode(id)) if id==stale)
        );
    }
    let guard = mount.tree();
    assert!(matches!(keyed.remove(&"a"), Err(DomUpdateError::Busy)));
    drop(guard);
    assert_eq!(mount.root().inner_html(), html);
    assert_eq!(mount.tree().subtree_revision(root), revision);
    assert_eq!(observer.take_records().length(), 0);
    keyed.remove(&"a").unwrap();
    assert!(matches!(
        mount.remove_child(root, ids[0]),
        Err(DomUpdateError::MissingNode(_))
    ));
    assert!(keyed.reorder(&["view"]).is_ok());
    drop(keyed);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn stale_dom_bindings_reject_before_cleanup_and_recover_with_original_nodes() {
    let (host, app) = host_app();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let mount = app
        .child(
            View::new()
                .child(Button::new("action").on_press(move || count.set(count.get() + 1)))
                .child(Text::new("b")),
        )
        .child(View::new())
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let parent = children(&mount, root)[0];
    let ids = children(&mount, parent);
    let view = mount.root().first_element_child().unwrap();
    let elsewhere = mount.root().last_element_child().unwrap();
    let nodes = elements(&view);
    let action_id = action(&mount, ids[0]);
    let revision = mount.tree().subtree_revision(root);
    let reject = || {
        let html = mount.root().inner_html();
        let observer = watch(mount.root());
        assert!(matches!(
            mount.remove_child(parent, ids[0]),
            Err(DomUpdateError::StaleBinding(_))
        ));
        assert_eq!(mount.tree().subtree_revision(root), revision);
        assert_eq!(children(&mount, parent), ids);
        assert!(mount.tree().actions().contains(action_id));
        assert_eq!(mount.root().inner_html(), html);
        assert_eq!(observer.take_records().length(), 0);
        nodes[0].clone().dyn_into::<HtmlElement>().unwrap().click();
    };
    let clone = nodes[0].clone_node_with_deep(true).unwrap();
    view.replace_child(&clone, &nodes[0]).unwrap();
    reject();
    view.replace_child(&nodes[0], &clone).unwrap();
    elsewhere.append_child(&nodes[0]).unwrap();
    reject();
    view.insert_before(&nodes[0], Some(&nodes[1])).unwrap();
    view.append_child(&nodes[0]).unwrap();
    reject();
    view.insert_before(&nodes[0], Some(&nodes[1])).unwrap();
    let injected = document().create_text_node("injected");
    view.append_child(&injected).unwrap();
    reject();
    view.remove_child(&injected).unwrap();
    elsewhere.append_child(&view).unwrap();
    reject();
    mount.root().insert_before(&view, Some(&elsewhere)).unwrap();
    mount.root().remove();
    reject();
    host.append_child(mount.root()).unwrap();
    assert_eq!(calls.get(), 6);
    mount.remove_child(parent, ids[0]).unwrap();
    nodes[0].clone().dyn_into::<HtmlElement>().unwrap().click();
    assert_eq!(calls.get(), 6);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn unsupported_subtrees_and_component_context_reject_with_live_handlers() {
    fn reject(child: impl mikui_core::components::Component + 'static) {
        let (host, app) = host_app();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let mount = app
            .child(Button::new("ordinary").on_press(move || count.set(count.get() + 1)))
            .child(child)
            .mount()
            .unwrap();
        let root = mount.tree().root();
        let ids = children(&mount, root);
        let observer = watch(mount.root());
        let revision = mount.tree().subtree_revision(root);
        let html = mount.root().inner_html();
        for id in &ids {
            assert!(matches!(
                mount.remove_child(root, *id),
                Err(DomUpdateError::UnsupportedScope(_))
            ));
        }
        assert_eq!(mount.tree().subtree_revision(root), revision);
        assert_eq!(mount.root().inner_html(), html);
        assert_eq!(observer.take_records().length(), 0);
        assert!(mount.tree().actions().contains(action(&mount, ids[0])));
        mount
            .root()
            .first_element_child()
            .unwrap()
            .dyn_into::<HtmlElement>()
            .unwrap()
            .click();
        assert_eq!(
            calls.get(),
            1,
            "unsupported rejection must keep the original handler"
        );
        drop(mount);
        host.remove();
    }
    reject(Text::from_markup("<b>rich</b>"));
    reject(Card::new().child(Text::new("card")));
    reject(AspectRatio::new().child(Text::new("ratio")));
    reject(Toggle::new());
    let (host, app) = host_app();
    let mount = app
        .child(
            Collapsible::new("toggle")
                .default_open(false)
                .child(Text::new("projected")),
        )
        .mount()
        .unwrap();
    let text = mount
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::Text(_)))
        .unwrap()
        .id;
    let parent = mount.tree().get(text).unwrap().parent.unwrap();
    let observer = watch(mount.root());
    assert!(matches!(
        mount.remove_child(parent, text),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    assert_eq!(observer.take_records().length(), 0);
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
fn callback_can_remove_its_own_subtree_patch_reorder_and_mount_then_dispose() {
    let slot = Rc::new(RefCell::new(None::<DomMount>));
    let callback_slot = slot.clone();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let payload = Rc::new(());
    let weak = Rc::downgrade(&payload);
    let (host, app) = host_app();
    let mount = app
        .child(Text::new("status"))
        .child(
            View::new().child(Button::new("remove self").on_press(move || {
                let _keep = &payload;
                count.set(count.get() + 1);
                let slot = callback_slot.borrow();
                let mount = slot.as_ref().unwrap();
                let root = mount.tree().root();
                let ids = children(mount, root);
                let active: HtmlElement = mount
                    .root()
                    .query_selector("button")
                    .unwrap()
                    .unwrap()
                    .dyn_into()
                    .unwrap();
                mount.remove_child(root, ids[1]).unwrap();
                active.click(); // The removed listener is detached even during its own call.
                mount.set_text(ids[0], "from removed callback").unwrap();
                mount.set_text_class(ids[0], "font-bold").unwrap();
                mount.reorder_children(root, &[ids[2], ids[0]]).unwrap();
                let (nested_host, nested_app) = host_app();
                let nested_calls = Rc::new(Cell::new(0));
                let c = nested_calls.clone();
                let nested = nested_app
                    .child(Button::new("nested").on_press(move || c.set(c.get() + 1)))
                    .child(Text::new("nested text"))
                    .mount()
                    .unwrap();
                let nested_ids = children(&nested, nested.tree().root());
                nested
                    .root()
                    .first_element_child()
                    .unwrap()
                    .dyn_into::<HtmlElement>()
                    .unwrap()
                    .click();
                assert_eq!(nested_calls.get(), 1);
                let nested_root = nested.tree().root();
                nested.remove_child(nested_root, nested_ids[1]).unwrap();
                drop(nested);
                nested_host.remove();
            })),
        )
        .child(TextField::new("survivor"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let saved: HtmlElement = mount
        .root()
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    *slot.borrow_mut() = Some(mount);
    saved.click();
    assert_eq!(calls.get(), 1);
    assert!(
        weak.upgrade().is_none(),
        "active dispatch clone must release after return"
    );
    {
        let slot = slot.borrow();
        let mount = slot.as_ref().unwrap();
        assert!(mount.tree().get(ids[1]).is_none());
        assert_eq!(children(mount, root), [ids[2], ids[0]]);
        assert_eq!(
            mount
                .root()
                .last_element_child()
                .unwrap()
                .text_content()
                .as_deref(),
            Some("from removed callback")
        );
        assert!(
            mount.tree().is_dirty(),
            "removed callback still propagates its RuntimeCtx"
        );
    }
    saved.click();
    assert_eq!(calls.get(), 1);
    slot.borrow_mut().take();
    assert_eq!(host.child_nodes().length(), 0);
    host.remove();
}

#[wasm_bindgen_test]
fn departing_blur_preserves_reentrant_survivor_focus_value_and_selection() {
    let (host, app) = host_app();
    let mount = app
        .child(View::new().child(TextField::new("departing")))
        .child(TextField::new("first"))
        .child(TextField::new("last"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let departing: HtmlInputElement = mount
        .root()
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let inputs = elements(mount.root());
    let first: HtmlInputElement = inputs[1].clone().dyn_into().unwrap();
    let last: HtmlInputElement = inputs[2].clone().dyn_into().unwrap();
    // A real native removal must synchronously blur the departing field and
    // run this JavaScript handler while the retained operation holds the tree.
    let onblur = js_sys::Function::new_with_args(
        "first,last",
        r#"
        return function () {
            this.dataset.blurred = 'yes';
            first.focus();
            first.value = 'é🦀one';
            first.setSelectionRange(1, 3, 'backward');
            first.dispatchEvent(new Event('input'));
            last.focus();
            last.value = 'A🦀BC';
            last.setSelectionRange(1, 4, 'backward');
            last.dispatchEvent(new Event('input'));
        };
    "#,
    )
    .call2(&JsValue::NULL, &first, &last)
    .unwrap()
    .dyn_into::<js_sys::Function>()
    .unwrap();
    departing.set_onblur(Some(&onblur));
    departing.focus().unwrap();
    mount.remove_child(root, ids[0]).unwrap();
    assert_eq!(
        departing.get_attribute("data-blurred").as_deref(),
        Some("yes")
    );
    assert_eq!(
        document().active_element().as_ref(),
        Some(last.unchecked_ref())
    );
    assert_eq!(mount.tree().focused_text_field(), Some(ids[2]));
    assert!(matches!(&mount.tree().get(ids[1]).unwrap().kind,
        NodeKind::TextField(p) if p.value == "é🦀one" && p.caret == 2 && p.anchor == Some(6)));
    assert!(matches!(&mount.tree().get(ids[2]).unwrap().kind,
        NodeKind::TextField(p) if p.value == "A🦀BC" && p.caret == 1 && p.anchor == Some(6)));
    assert_eq!(last.selection_start().unwrap(), Some(1));
    assert_eq!(last.selection_end().unwrap(), Some(4));
    assert_eq!(
        last.selection_direction().unwrap().as_deref(),
        Some("backward")
    );
    // Ordinary listeners continue synchronously once the removal has returned.
    first.focus().unwrap();
    assert_eq!(mount.tree().focused_text_field(), Some(ids[1]));
    first.set_value("after removal");
    first
        .dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    assert!(
        matches!(&mount.tree().get(ids[1]).unwrap().kind, NodeKind::TextField(p) if p.value == "after removal")
    );
    departing.set_onblur(None);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn native_blur_can_remove_from_an_independent_mount_without_releasing_outer_guard() {
    let (host, app) = host_app();
    let payload = Rc::new(());
    let weak_payload = Rc::downgrade(&payload);
    let mount = Rc::new(
        app.child(TextField::new("departing"))
            .child(TextField::new("survivor"))
            .child(Button::new("retained action").on_press(move || {
                let _keep = &payload;
            }))
            .mount()
            .unwrap(),
    );
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let inputs = elements(mount.root());
    let departing: HtmlInputElement = inputs[0].clone().dyn_into().unwrap();
    let survivor: HtmlInputElement = inputs[1].clone().dyn_into().unwrap();
    let weak = Rc::downgrade(&mount);
    let target = survivor.clone();
    let called = Rc::new(Cell::new(false));
    let flag = called.clone();
    let survivor_id = ids[1];
    let callback = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        let mount = weak.upgrade().unwrap();
        assert!(matches!(
            mount.remove_child(root, survivor_id),
            Err(DomUpdateError::Busy)
        ));
        target.focus().unwrap();
        let (nested_host, nested_app) = host_app();
        let nested = nested_app
            .child(TextField::new("inner departing"))
            .child(TextField::new("inner survivor"))
            .mount()
            .unwrap();
        let nested_root = nested.tree().root();
        let nested_ids = children(&nested, nested_root);
        assert_eq!(
            nested_ids[1], survivor_id,
            "independent owners have equal raw IDs"
        );
        let inner = elements(nested.root());
        let inner_departing: HtmlInputElement = inner[0].clone().dyn_into().unwrap();
        let inner_survivor: HtmlInputElement = inner[1].clone().dyn_into().unwrap();
        let focus_survivor =
            js_sys::Function::new_with_args("target", "return function () { target.focus(); };")
                .call1(&JsValue::NULL, &inner_survivor)
                .unwrap()
                .dyn_into::<js_sys::Function>()
                .unwrap();
        inner_departing.set_onblur(Some(&focus_survivor));
        inner_departing.focus().unwrap();
        nested.remove_child(nested_root, nested_ids[0]).unwrap();
        assert_eq!(nested.tree().focused_text_field(), Some(nested_ids[1]));
        assert_eq!(
            document().active_element().as_ref(),
            Some(inner_survivor.unchecked_ref())
        );
        assert!(matches!(
            mount.remove_child(root, survivor_id),
            Err(DomUpdateError::Busy)
        ));
        // The outer queue must still receive events after the inner guard ends.
        target.focus().unwrap();
        assert_eq!(nested.tree().focused_text_field(), None);
        inner_departing.set_onblur(None);
        drop(nested);
        nested_host.remove();
        flag.set(true);
    });
    departing
        .add_event_listener_with_callback("blur", callback.as_ref().unchecked_ref())
        .unwrap();
    departing.focus().unwrap();
    mount.remove_child(root, ids[0]).unwrap();
    assert!(called.get());
    assert_eq!(mount.tree().focused_text_field(), Some(ids[1]));
    assert_eq!(
        document().active_element().as_ref(),
        Some(survivor.unchecked_ref())
    );
    departing
        .remove_event_listener_with_callback("blur", callback.as_ref().unchecked_ref())
        .unwrap();
    drop(mount);
    assert!(
        weak_payload.upgrade().is_none(),
        "event queues must not retain their owner"
    );
    assert_eq!(host.child_nodes().length(), 0);
    host.remove();
}

#[wasm_bindgen_test]
fn throwing_native_removal_discards_reentrant_field_events_and_allows_retry() {
    let (host, app) = host_app();
    let mount = app
        .child(TextField::new("departing"))
        .child(TextField::new("survivor"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let inputs = elements(mount.root());
    let departing: HtmlInputElement = inputs[0].clone().dyn_into().unwrap();
    let survivor: HtmlInputElement = inputs[1].clone().dyn_into().unwrap();
    departing.focus().unwrap();
    let revision = mount.tree().subtree_revision(root);
    let throwing = js_sys::Function::new_with_args(
        "target",
        r#"
        return function () {
            target.focus();
            target.value = 'uncommitted';
            target.dispatchEvent(new Event('input'));
            throw new Error('removal failure after field events');
        };
    "#,
    )
    .call1(&JsValue::NULL, &survivor)
    .unwrap()
    .dyn_into::<js_sys::Function>()
    .unwrap();
    let method = JsValue::from_str("removeChild");
    js_sys::Reflect::set(mount.root(), &method, &throwing).unwrap();
    let observer = watch(mount.root());
    assert!(matches!(
        mount.remove_child(root, ids[0]),
        Err(DomUpdateError::Dom(_))
    ));
    assert_eq!(mount.tree().subtree_revision(root), revision);
    assert_eq!(mount.tree().focused_text_field(), Some(ids[0]));
    assert_eq!(children(&mount, root), ids);
    assert_eq!(observer.take_records().length(), 0);
    assert!(
        matches!(&mount.tree().get(ids[1]).unwrap().kind, NodeKind::TextField(p) if p.value == "survivor")
    );
    js_sys::Reflect::delete_property(mount.root(), &method).unwrap();
    // The failed operation must leave no queue that swallows later events or
    // replays old snapshots over this current value on the next removal.
    survivor.blur().unwrap();
    survivor.focus().unwrap();
    survivor.set_value("current");
    survivor
        .dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    assert_eq!(mount.tree().focused_text_field(), Some(ids[1]));
    mount.remove_child(root, ids[0]).unwrap();
    assert_eq!(mount.tree().focused_text_field(), Some(ids[1]));
    assert!(
        matches!(&mount.tree().get(ids[1]).unwrap().kind, NodeKind::TextField(p) if p.value == "current")
    );
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn removing_focused_field_clears_runtime_focus_and_saved_events_stay_inert() {
    let (host, app) = host_app();
    let mount = app
        .child(TextField::new("departing"))
        .child(TextField::new("surviving"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let input: HtmlInputElement = mount
        .root()
        .first_element_child()
        .unwrap()
        .dyn_into()
        .unwrap();
    input.focus().unwrap();
    assert_eq!(mount.tree().focused_text_field(), Some(ids[0]));
    mount.remove_child(root, ids[0]).unwrap();
    assert_eq!(mount.tree().focused_text_field(), None);
    let survivor: HtmlInputElement = mount
        .root()
        .first_element_child()
        .unwrap()
        .dyn_into()
        .unwrap();
    survivor.focus().unwrap();
    input
        .dispatch_event(&web_sys::Event::new("blur").unwrap())
        .unwrap();
    assert_eq!(mount.tree().focused_text_field(), Some(ids[1]));
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn raw_dom_removal_negative_control_keeps_registration_and_saved_listener_alive() {
    let payload = Rc::new(());
    let weak = Rc::downgrade(&payload);
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let (host, app) = host_app();
    let mount = app
        .child(Button::new("raw remove").on_press(move || {
            let _keep = &payload;
            count.set(count.get() + 1);
        }))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let id = children(&mount, root)[0];
    let action_id = action(&mount, id);
    let saved: HtmlElement = mount
        .root()
        .first_element_child()
        .unwrap()
        .dyn_into()
        .unwrap();
    saved.remove();
    saved.click();
    assert_eq!(
        calls.get(),
        1,
        "raw DOM-only removal must expose the lifetime failure"
    );
    assert!(weak.upgrade().is_some());
    assert!(mount.tree().get(id).is_some());
    assert!(mount.tree().actions().contains(action_id));
    // Restore the original binding so ordinary owner disposal also cleans it.
    mount.root().append_child(&saved).unwrap();
    drop(mount);
    assert!(weak.upgrade().is_none());
    saved.click();
    assert_eq!(calls.get(), 1);
    host.remove();
}

#[wasm_bindgen_test]
fn native_remove_exception_leaves_tree_actions_and_listeners_then_retry_succeeds() {
    let (host, app) = host_app();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let mount = app
        .child(Button::new("action").on_press(move || count.set(count.get() + 1)))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let id = children(&mount, root)[0];
    let action_id = action(&mount, id);
    let saved: HtmlElement = mount
        .root()
        .first_element_child()
        .unwrap()
        .dyn_into()
        .unwrap();
    let revision = mount.tree().subtree_revision(root);
    let observer = watch(mount.root());
    let method = JsValue::from_str("removeChild");
    let throwing = js_sys::Function::new_no_args("throw new Error('removal failure control')");
    js_sys::Reflect::set(mount.root(), &method, &throwing).unwrap();
    assert!(matches!(
        mount.remove_child(root, id),
        Err(DomUpdateError::Dom(_))
    ));
    assert_eq!(mount.tree().subtree_revision(root), revision);
    assert!(mount.tree().get(id).is_some());
    assert!(mount.tree().actions().contains(action_id));
    assert!(saved.is_connected());
    assert_eq!(observer.take_records().length(), 0);
    saved.click();
    assert_eq!(calls.get(), 1);
    js_sys::Reflect::delete_property(mount.root(), &method).unwrap();
    mount.remove_child(root, id).unwrap();
    saved.click();
    assert_eq!(calls.get(), 1);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn removed_payload_destructor_can_read_patch_and_remove_a_surviving_sibling() {
    struct OnDrop(Box<dyn Fn()>);
    impl Drop for OnDrop {
        fn drop(&mut self) {
            (self.0)();
        }
    }
    let slot = Rc::new(RefCell::new(None::<DomMount>));
    let callback_slot = slot.clone();
    let dropped = Rc::new(Cell::new(false));
    let flag = dropped.clone();
    let probe = OnDrop(Box::new(move || {
        let slot = callback_slot.borrow();
        let mount = slot.as_ref().unwrap();
        let root = mount.tree().root();
        let ids = children(mount, root);
        assert_eq!(ids.len(), 2, "destructor sees committed removal");
        mount.set_text(ids[0], "patched from destructor").unwrap();
        mount.remove_child(root, ids[1]).unwrap();
        let (host, app) = host_app();
        let nested = app
            .child(Text::new("nested destructor mount"))
            .mount()
            .unwrap();
        drop(nested);
        host.remove();
        flag.set(true);
    }));
    let (host, app) = host_app();
    let mount = app
        .child(Text::new("survivor"))
        .child(Button::new("removed").on_press(move || {
            let _keep = &probe;
        }))
        .child(Button::new("also removed"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    *slot.borrow_mut() = Some(mount);
    slot.borrow()
        .as_ref()
        .unwrap()
        .remove_child(root, ids[1])
        .unwrap();
    assert!(dropped.get());
    let guard = slot.borrow();
    let mount = guard.as_ref().unwrap();
    assert_eq!(children(mount, root), [ids[0]]);
    assert_eq!(
        mount.root().text_content().as_deref(),
        Some("patched from destructor")
    );
    drop(guard);
    slot.borrow_mut().take();
    host.remove();
}

#[wasm_bindgen_test]
fn injected_leaf_subtrees_reject_before_descendant_registrations_are_released() {
    let (host, app) = host_app();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let mount = app
        .child(
            View::new()
                .child(Text::new("plain"))
                .child(Button::new("action").on_press(move || count.set(count.get() + 1)))
                .child(TextField::new("input")),
        )
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let id = children(&mount, root)[0];
    let ids = children(&mount, id);
    let view = mount.root().first_element_child().unwrap();
    let leaves = elements(&view);
    let action_id = action(&mount, ids[1]);
    let revision = mount.tree().subtree_revision(root);
    let reject = || {
        let observer = watch(mount.root());
        let html = mount.root().inner_html();
        assert!(matches!(
            mount.remove_child(root, id),
            Err(DomUpdateError::StaleBinding(_))
        ));
        assert_eq!(mount.tree().subtree_revision(root), revision);
        assert!(mount.tree().actions().contains(action_id));
        assert_eq!(mount.root().inner_html(), html);
        assert_eq!(observer.take_records().length(), 0);
        leaves[1].clone().dyn_into::<HtmlElement>().unwrap().click();
    };
    for leaf in &leaves {
        let injected = document().create_element("span").unwrap();
        leaf.append_child(&injected).unwrap();
        reject();
        leaf.remove_child(&injected).unwrap();
    }
    let payload = leaves[0].first_child().unwrap();
    payload.set_node_value(Some("external text"));
    reject();
    payload.set_node_value(Some("plain"));
    mount.remove_child(root, id).unwrap();
    leaves[1].clone().dyn_into::<HtmlElement>().unwrap().click();
    assert_eq!(calls.get(), 4);
    assert!(!mount.tree().actions().contains(action_id));
    drop(mount);
    host.remove();
}
