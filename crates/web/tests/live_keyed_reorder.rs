#![cfg(target_arch = "wasm32")]
//! Real ordinary mounts: stable application keys, state-preserving DOM moves.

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

#[wasm_bindgen_test]
fn root_keys_retain_actual_nodes_focus_backward_selection_and_scoped_handlers() {
    let a = Rc::new(Cell::new(0));
    let b = Rc::new(Cell::new(0));
    let (host_a, app_a) = host_app();
    let counter = a.clone();
    let mount = app_a
        .child(Text::new("label"))
        .child(Button::new("action").on_press(move || counter.set(counter.get() + 1)))
        .child(TextField::new("A🦀BC"))
        .child(Text::new("stationary"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let originals = elements(mount.root());
    let text_node = originals[3].first_child().unwrap();
    let action: HtmlElement = originals[1].clone().dyn_into().unwrap();
    let input: HtmlInputElement = originals[2].clone().dyn_into().unwrap();
    action.click();
    let (host_b, app_b) = host_app();
    let counter = b.clone();
    let other = app_b
        .child(Text::new("label"))
        .child(Button::new("action").on_press(move || counter.set(counter.get() + 1)))
        .child(TextField::new("A🦀BC"))
        .child(Text::new("stationary"))
        .mount()
        .unwrap();
    assert_eq!(ids, children(&other, other.tree().root()));
    let other_html = other.root().inner_html();
    let other_observer = watch(other.root());
    let other_nodes = elements(other.root());
    assert_eq!(mount.reorder_level(root).unwrap(), DomReorderLevel::Root);
    let keyed = mount
        .keyed_children(
            root,
            &[
                ("label", ids[0]),
                ("action", ids[1]),
                ("edit", ids[2]),
                ("still", ids[3]),
            ],
        )
        .unwrap();
    input.focus().unwrap();
    input
        .set_selection_range_with_direction(1, 4, "backward")
        .unwrap();
    let blur_count = Rc::new(Cell::new(0));
    let count = blur_count.clone();
    let blur = Closure::<dyn FnMut()>::new(move || count.set(count.get() + 1));
    input
        .add_event_listener_with_callback("blur", blur.as_ref().unchecked_ref())
        .unwrap();
    let observer = watch(mount.root());
    let epoch = mount.tree().epoch();
    let revisions: Vec<_> = ids
        .iter()
        .map(|id| mount.tree().subtree_revision(*id))
        .collect();
    assert!(keyed
        .reorder(&["edit", "label", "action", "still"])
        .unwrap());
    assert_eq!(children(&mount, root), [ids[2], ids[0], ids[1], ids[3]]);
    assert_eq!(
        elements(mount.root()),
        [
            originals[2].clone(),
            originals[0].clone(),
            originals[1].clone(),
            originals[3].clone()
        ]
    );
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
    assert_eq!(blur_count.get(), 0, "native move must not blur and refocus");
    assert_eq!(mount.tree().epoch(), epoch);
    assert!(mount.tree().is_dirty());
    assert_eq!(
        ids.iter()
            .map(|id| mount.tree().subtree_revision(*id))
            .collect::<Vec<_>>(),
        revisions
    );
    assert_eq!(originals[3].first_child().unwrap(), text_node);
    assert!(observer.take_records().length() > 0);
    let revision = mount.tree().subtree_revision(root);
    assert!(!keyed
        .reorder(&["edit", "label", "action", "still"])
        .unwrap());
    assert!(observer.take_records().length() == 0);
    assert_eq!(mount.tree().subtree_revision(root), revision);
    observer.disconnect();
    // Input handler still updates the same runtime node after a real move.
    input.set_value("edited 🦀");
    input.set_selection_range(2, 5).unwrap();
    input
        .dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    assert!(
        matches!(&mount.tree().get(ids[2]).unwrap().kind, NodeKind::TextField(p) if p.value == "edited 🦀")
    );
    assert!(mount.set_text(ids[0], "patched after move").unwrap());
    action.click();
    assert_eq!((a.get(), b.get()), (2, 0));
    other_nodes[1]
        .clone()
        .dyn_into::<HtmlElement>()
        .unwrap()
        .click();
    assert_eq!((a.get(), b.get()), (2, 1));
    assert_eq!(elements(other.root()), other_nodes);
    assert_eq!(other.root().inner_html(), other_html);
    assert_eq!(other_observer.take_records().length(), 0);
    other_observer.disconnect();
    input
        .remove_event_listener_with_callback("blur", blur.as_ref().unchecked_ref())
        .unwrap();
    drop(keyed);
    drop(mount);
    action.click();
    assert_eq!(
        a.get(),
        2,
        "detached retained button has no listener after disposal"
    );
    assert!(other.root().is_connected());
    drop(other);
    host_a.remove();
    host_b.remove();
}

#[wasm_bindgen_test]
fn nested_view_subtrees_and_every_four_child_permutation_use_retained_bindings() {
    let (host, app) = host_app();
    let mount = app
        .child(
            View::new()
                .child(View::new().child(TextField::new("selection")))
                .child(Text::new("one"))
                .child(Button::new("two"))
                .child(Text::new("three")),
        )
        .child(Card::new().child(Text::new("unrelated unsupported sibling")))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let parent = children(&mount, root)[0];
    let ids = children(&mount, parent);
    let container = mount.root().first_element_child().unwrap();
    let originals = elements(&container);
    let unrelated = mount.root().last_element_child().unwrap();
    let unrelated_text = unrelated.first_child().unwrap();
    assert_eq!(mount.reorder_level(parent).unwrap(), DomReorderLevel::View);
    assert!(matches!(
        mount.reorder_level(root),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    let input: HtmlInputElement = originals[0]
        .first_element_child()
        .unwrap()
        .dyn_into()
        .unwrap();
    input.focus().unwrap();
    input.set_selection_range(1, 5).unwrap();
    // Repeatedly move both leaves and the View containing the focused field.
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                for d in 0..4 {
                    let permutation = [a, b, c, d];
                    if (0..4).any(|at| permutation[at + 1..].contains(&permutation[at])) {
                        continue;
                    }
                    let order: Vec<_> = permutation.iter().map(|at| ids[*at]).collect();
                    mount.reorder_children(parent, &order).unwrap();
                    assert_eq!(children(&mount, parent), order);
                    assert_eq!(
                        elements(&container),
                        permutation
                            .iter()
                            .map(|at| originals[*at].clone())
                            .collect::<Vec<_>>()
                    );
                    assert_eq!(
                        document().active_element().unwrap(),
                        Element::from(input.clone())
                    );
                    assert_eq!(input.selection_start().unwrap(), Some(1));
                    assert_eq!(input.selection_end().unwrap(), Some(5));
                    assert_eq!(unrelated.first_child().unwrap(), unrelated_text);
                }
            }
        }
    }
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn invalid_keys_missing_generations_and_borrow_conflicts_are_write_free_then_recover() {
    let (host, app) = host_app();
    let mount = app
        .child(Text::new("a"))
        .child(Text::new("b"))
        .child(View::new().child(Text::new("foreign")))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let foreign = children(&mount, ids[2])[0];
    let stale = NodeId::from_raw(ids[0].index(), ids[0].generation() + 1);
    let observer = watch(mount.root());
    let html = mount.root().inner_html();
    let revision = mount.tree().subtree_revision(root);
    let keyed = mount
        .keyed_children(root, &[("a", ids[0]), ("b", ids[1]), ("c", ids[2])])
        .unwrap();
    for keys in [vec!["a", "b"], vec!["a", "a", "c"], vec!["a", "b", "new"]] {
        assert!(matches!(
            keyed.reorder(&keys),
            Err(DomUpdateError::InvalidKeys)
        ));
    }
    assert!(matches!(
        mount.keyed_children(root, &[("a", ids[0]), ("a", ids[1]), ("c", ids[2])]),
        Err(DomUpdateError::InvalidKeys)
    ));
    assert!(matches!(
        mount.keyed_children(root, &[("a", ids[0]), ("b", ids[0]), ("c", ids[2])]),
        Err(DomUpdateError::InvalidKeys)
    ));
    assert!(matches!(
        mount.reorder_children(root, &[ids[0], ids[1], foreign]),
        Err(DomUpdateError::InvalidKeys)
    ));
    assert!(
        matches!(mount.reorder_children(root, &[ids[0],stale,ids[2]]), Err(DomUpdateError::MissingNode(id)) if id == stale)
    );
    assert!(matches!(
        mount.reorder_children(stale, &[]),
        Err(DomUpdateError::MissingNode(_))
    ));
    let guard = mount.tree();
    assert!(matches!(
        keyed.reorder(&["b", "a", "c"]),
        Err(DomUpdateError::Busy)
    ));
    assert!(mount.set_text(ids[0], "busy").is_err());
    drop(guard);
    assert_eq!(mount.root().inner_html(), html);
    assert_eq!(mount.tree().subtree_revision(root), revision);
    assert!(observer.take_records().length() == 0);
    observer.disconnect();
    assert!(keyed.reorder(&["b", "a", "c"]).unwrap());
    drop(keyed);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn externally_replaced_reparented_reordered_and_detached_bindings_reject_before_changes() {
    let (host, app) = host_app();
    let mount = app
        .child(View::new().child(Text::new("a")).child(Text::new("b")))
        .child(View::new())
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let parent = children(&mount, root)[0];
    let ids = children(&mount, parent);
    let view = mount.root().first_element_child().unwrap();
    let nodes = elements(&view);
    let revision = mount.tree().subtree_revision(root);
    let reject = || {
        let html = mount.root().inner_html();
        assert!(matches!(
            mount.reorder_children(parent, &[ids[1], ids[0]]),
            Err(DomUpdateError::StaleBinding(_))
        ));
        assert_eq!(mount.root().inner_html(), html);
        assert_eq!(children(&mount, parent), ids);
        assert_eq!(mount.tree().subtree_revision(root), revision);
    };
    let clone = nodes[0].clone_node_with_deep(true).unwrap();
    view.replace_child(&clone, &nodes[0]).unwrap();
    reject();
    view.replace_child(&nodes[0], &clone).unwrap();
    let sibling = mount.root().last_element_child().unwrap();
    sibling.append_child(&nodes[0]).unwrap();
    reject();
    view.insert_before(&nodes[0], Some(&nodes[1])).unwrap();
    view.append_child(&nodes[0]).unwrap();
    reject();
    view.insert_before(&nodes[0], Some(&nodes[1])).unwrap();
    let injected = document().create_text_node("host injection");
    view.append_child(&injected).unwrap();
    reject();
    injected.remove();
    sibling.append_child(&view).unwrap();
    reject();
    mount.root().insert_before(&view, Some(&sibling)).unwrap();
    mount.root().remove();
    reject();
    host.append_child(mount.root()).unwrap();
    assert!(mount.reorder_children(parent, &[ids[1], ids[0]]).unwrap());
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn unsupported_scope_and_missing_native_move_api_are_write_free() {
    let (host, app) = host_app();
    let mount = app
        .child(View::new().child(Text::from_markup("<strong>rich</strong>")))
        .child(Card::new().child(Text::new("card")))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let revision = mount.tree().subtree_revision(root);
    let html = mount.root().inner_html();
    for parent in [root, children(&mount, root)[0], children(&mount, root)[1]] {
        assert!(matches!(
            mount.reorder_children(parent, &children(&mount, parent)),
            Err(DomUpdateError::UnsupportedScope(_))
        ));
    }
    assert_eq!(mount.root().inner_html(), html);
    assert_eq!(mount.tree().subtree_revision(root), revision);
    drop(mount);
    host.remove();

    let (host, app) = host_app();
    let mount = app
        .child(Text::new("a"))
        .child(Text::new("b"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let observer = watch(mount.root());
    let revision = mount.tree().subtree_revision(root);
    js_sys::Reflect::set(mount.root(), &"moveBefore".into(), &JsValue::UNDEFINED).unwrap();
    assert!(matches!(
        mount.reorder_children(root, &[ids[1], ids[0]]),
        Err(DomUpdateError::MoveBeforeUnavailable)
    ));
    assert!(
        !mount.reorder_children(root, &ids).unwrap(),
        "equal order does not require the move capability"
    );
    assert_eq!(children(&mount, root), ids);
    assert_eq!(mount.tree().subtree_revision(root), revision);
    assert!(observer.take_records().length() == 0);
    observer.disconnect();
    js_sys::Reflect::delete_property(mount.root().as_ref(), &"moveBefore".into()).unwrap();
    assert!(mount.reorder_children(root, &[ids[1], ids[0]]).unwrap());
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn action_can_reorder_patch_mount_another_owner_and_dispose_itself_during_dispatch() {
    let slot = Rc::new(RefCell::new(None::<DomMount>));
    let callback_slot = slot.clone();
    let calls = Rc::new(Cell::new(0));
    let callback_calls = calls.clone();
    let payload = Rc::new(());
    let weak = Rc::downgrade(&payload);
    let (host, app) = host_app();
    let mount = app
        .child(Text::new("status"))
        .child(Button::new("reentrant").on_press(move || {
            let _keep = &payload;
            callback_calls.set(callback_calls.get() + 1);
            let slot = callback_slot.borrow();
            let mount = slot.as_ref().unwrap();
            let root = mount.tree().root();
            let ids = children(mount, root);
            mount.reorder_children(root, &[ids[1], ids[0]]).unwrap();
            let text = ids
                .iter()
                .copied()
                .find(|id| matches!(mount.tree().get(*id).unwrap().kind, NodeKind::Text(_)))
                .unwrap();
            mount.set_text(text, "updated from callback").unwrap();
            // A nested ordinary mount must have its own capture and dispatch.
            let (nested_host, nested_app) = host_app();
            let nested = nested_app.child(Text::new("nested")).mount().unwrap();
            let id = children(&nested, nested.tree().root())[0];
            nested.set_text(id, "nested updated").unwrap();
            drop(nested);
            nested_host.remove();
            drop(slot);
            callback_slot.borrow_mut().take();
        }))
        .mount()
        .unwrap();
    let retained_button: HtmlElement = mount
        .root()
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    *slot.borrow_mut() = Some(mount);
    retained_button.click();
    assert_eq!(calls.get(), 1);
    assert!(slot.borrow().is_none());
    assert_eq!(host.children().length(), 0);
    assert!(
        weak.upgrade().is_none(),
        "dispatch releases its last action clone after self-disposal"
    );
    retained_button.click();
    assert_eq!(calls.get(), 1);
    host.remove();
}

#[wasm_bindgen_test]
fn insert_before_negative_control_loses_focus_while_preserving_the_same_node() {
    let (host, app) = host_app();
    let mount = app
        .child(Text::new("before"))
        .child(TextField::new("select me"))
        .mount()
        .unwrap();
    let input: HtmlInputElement = mount
        .root()
        .last_element_child()
        .unwrap()
        .dyn_into()
        .unwrap();
    input.focus().unwrap();
    input.set_selection_range(1, 4).unwrap();
    mount
        .root()
        .insert_before(&input, mount.root().first_child().as_ref())
        .unwrap();
    assert_ne!(
        document().active_element().unwrap(),
        Element::from(input.clone()),
        "control must detect the old remove/reinsert failure"
    );
    assert_eq!(
        mount.root().first_element_child().unwrap(),
        Element::from(input)
    );
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn component_owned_view_rejects_reorder_without_breaking_disclosure_dispatch() {
    let (host, app) = host_app();
    let mount = app
        .child(
            Collapsible::new("toggle")
                .child(Text::new("a"))
                .child(Text::new("b")),
        )
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let wrapper = children(&mount, root)[0];
    let content = children(&mount, wrapper)[1];
    let ids = children(&mount, content);
    let before = mount.root().inner_html();
    let revision = mount.tree().subtree_revision(root);
    assert!(matches!(
        mount.reorder_children(content, &[ids[1], ids[0]]),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    assert_eq!(mount.root().inner_html(), before);
    assert_eq!(mount.tree().subtree_revision(root), revision);
    let trigger: HtmlElement = mount
        .root()
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    trigger.click();
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn moved_document_text_keeps_backward_selection_endpoints_and_text_node_identity() {
    let (host, app) = host_app();
    let mount = app
        .child(Text::new("first"))
        .child(Text::new("A🦀BC"))
        .child(Text::new("last"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let original = elements(mount.root());
    let text_node = original[1].first_child().unwrap();
    let selection = document().get_selection().unwrap().unwrap();
    selection
        .set_base_and_extent(&text_node, 4, &text_node, 1)
        .unwrap();
    assert!(mount
        .reorder_children(root, &[ids[1], ids[0], ids[2]])
        .unwrap());
    assert_eq!(mount.root().first_element_child().unwrap(), original[1]);
    assert_eq!(original[1].first_child().unwrap(), text_node);
    assert_eq!(selection.anchor_node().unwrap(), text_node);
    assert_eq!(selection.focus_node().unwrap(), text_node);
    assert_eq!(
        (selection.anchor_offset(), selection.focus_offset()),
        (4, 1)
    );
    assert_eq!(String::from(selection.to_string()), "🦀B");
    // Native atomic move alone is also a negative control for document ranges.
    let native: js_sys::Function = js_sys::Reflect::get(mount.root(), &"moveBefore".into())
        .unwrap()
        .dyn_into()
        .unwrap();
    native
        .call2(mount.root(), &original[1], &JsValue::NULL)
        .unwrap();
    assert_ne!(selection.anchor_node().as_ref(), Some(&text_node));
    selection.remove_all_ranges().unwrap();
    drop(mount);
    host.remove();
}
