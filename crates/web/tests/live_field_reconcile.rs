#![cfg(target_arch = "wasm32")]
//! Live insertion and removal keep scoped Direction and Field associations.

use mikui_core::components::{Field, TextField};
use mikui_core::layout::Direction::{Ltr, Rtl};
use mikui_runtime::{FieldSlot, NodeId};
use mikui_web::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlInputElement};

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

fn slot(mount: &DomMount, part: FieldSlot) -> NodeId {
    let tree = mount.tree();
    tree.nodes()
        .find(|node| tree.field_slot(node.id) == Some(part))
        .map(|node| node.id)
        .unwrap()
}

fn describedby(input: &HtmlInputElement) -> Vec<String> {
    input
        .get_attribute("aria-describedby")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

#[wasm_bindgen_test]
fn inserted_views_keep_local_direction_including_nested_ltr_in_rtl() {
    let (host, app) = host_app();
    let mount = app.child(Text::new("first")).mount().unwrap();
    let root = mount.tree().root();
    let inserted = mount
        .insert_child(
            root,
            None,
            View::new()
                .direction(Rtl)
                .child(Text::new("arabic"))
                .child(View::new().direction(Ltr).child(Text::new("INV-42")))
                .child(View::new().child(Text::new("inherits"))),
        )
        .unwrap();
    let nested = children(&mount, inserted)[1];
    let plain = children(&mount, inserted)[2];
    {
        let tree = mount.tree();
        assert_eq!(tree.local_direction(inserted), Some(Rtl));
        assert_eq!(tree.local_direction(nested), Some(Ltr));
        assert_eq!(tree.local_direction(plain), None);
        assert_eq!(tree.direction(plain), Rtl);
    }
    let scoped = mount.root().children().item(1).unwrap();
    assert_eq!(scoped.get_attribute("dir").as_deref(), Some("rtl"));
    let inner = scoped.query_selector("[dir=ltr]").unwrap().unwrap();
    assert_eq!(inner.text_content().as_deref(), Some("INV-42"));
    assert_eq!(
        scoped.children().item(2).unwrap().get_attribute("dir"),
        None
    );
    // The inserted scope remains live: a later change reaches both trees.
    assert!(mount.set_direction(inserted, Some(Ltr)).unwrap());
    assert_eq!(scoped.get_attribute("dir").as_deref(), Some("ltr"));
    assert_eq!(mount.tree().local_direction(inserted), Some(Ltr));
    host.remove();
}

fn mounted_field() -> (Element, DomMount, HtmlInputElement) {
    let (host, app) = host_app();
    let mount = app
        .child(
            Field::new("Name", TextField::new("").id("name"))
                .description("Shown to teammates")
                .errors(["Required"]),
        )
        .mount()
        .unwrap();
    let input: HtmlInputElement = mount
        .root()
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    (host, mount, input)
}

fn remove(mount: &DomMount, part: FieldSlot) {
    let id = slot(mount, part);
    let parent = mount.tree().get(id).unwrap().parent.unwrap();
    mount.remove_child(parent, id).unwrap();
}

#[wasm_bindgen_test]
fn removing_a_field_error_keeps_the_help_reference_and_drops_the_error() {
    let (host, mount, input) = mounted_field();
    let before = describedby(&input);
    assert_eq!(before.len(), 2, "help and error: {before:?}");
    let (help, error) = (before[0].clone(), before[1].clone());
    assert!(mount
        .root()
        .query_selector(&format!("[id={error}]"))
        .unwrap()
        .is_some());
    remove(&mount, FieldSlot::Error);
    assert!(mount
        .root()
        .query_selector(&format!("[id={error}]"))
        .unwrap()
        .is_none());
    assert_eq!(describedby(&input), [help.clone()]);
    for id in describedby(&input) {
        assert!(
            mount
                .root()
                .query_selector(&format!("[id={id}]"))
                .unwrap()
                .is_some(),
            "{id} must still resolve"
        );
    }
    // Removing the last description empties the list instead of leaving "".
    remove(&mount, FieldSlot::Description);
    assert!(!input.has_attribute("aria-describedby"));
    host.remove();
}

#[wasm_bindgen_test]
fn removing_help_keeps_a_surviving_error_reference() {
    let (host, mount, input) = mounted_field();
    let before = describedby(&input);
    remove(&mount, FieldSlot::Description);
    assert_eq!(describedby(&input), [before[1].clone()]);
    host.remove();
}
