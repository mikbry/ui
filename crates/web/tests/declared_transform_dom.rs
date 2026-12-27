#![cfg(target_arch = "wasm32")]
//! What a component declares on a node's transform is on the page after a run
//! of a view, as on a page built once (#1410).
//!
//! The page runs no views by itself, so these cases apply a new build to the
//! live tree and render what is in it.

use mikui_core::components::{
    Component, Field, InputOtp, Label, Mikui as CoreMikui, TextField, View,
};
use mikui_runtime::reconcile::reconcile;
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, NodeKind};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

struct Page(web_sys::Element);

impl Drop for Page {
    fn drop(&mut self) {
        self.0.remove();
    }
}

fn build(view: impl Component + 'static) -> AppTree {
    CoreMikui::new().child(view).into_parts().0
}

fn render(tree: &Rc<RefCell<AppTree>>) -> Page {
    let wrapper = render_tree(
        &tree.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        tree,
    )
    .expect("render_tree");
    let body = document().body().expect("body");
    body.append_child(&wrapper).expect("append");
    Page(wrapper)
}

fn run_again(tree: &Rc<RefCell<AppTree>>, view: impl Component + 'static) {
    let next = build(view);
    let (root, next_root) = (tree.borrow().root(), next.root());
    Retired::with_borrow(tree, |live, retired| {
        reconcile(live, root, next, next_root, retired)
    })
    .expect("reconcile");
}

/// The computed opacity of each element that matches, with that of every
/// element around it.
fn opacities(root: &web_sys::Element, selector: &str) -> Vec<f32> {
    let found = root.query_selector_all(selector).expect("selector");
    (0..found.length())
        .map(|index| {
            let mut element = found.item(index).map(JsCast::unchecked_into);
            let mut opacity = 1.0;
            while let Some(at) = element {
                let at: web_sys::Element = at;
                let style = web_sys::window()
                    .expect("window")
                    .get_computed_style(&at)
                    .expect("style")
                    .expect("an element's style");
                let own = style.get_property_value("opacity").expect("opacity");
                opacity *= own.parse::<f32>().expect("a number");
                element = at.parent_element();
            }
            opacity
        })
        .collect()
}

fn field(off: bool) -> View {
    View::new().child(Field::new("Name", TextField::new("")).disabled(off))
}

fn built_once(view: impl Component + 'static, selector: &str) -> Vec<f32> {
    let page = render(&Rc::new(RefCell::new(build(view))));
    opacities(&page.0, selector)
}

#[wasm_bindgen_test]
fn a_fields_label_is_dimmed_after_a_run_as_when_built_once() {
    let dimmed = mikui_style::field::field().disabled_opacity;
    assert_eq!(built_once(field(true), "label"), [dimmed]);
    assert_eq!(built_once(field(false), "label"), [1.0]);
    for first in [true, false] {
        let tree = Rc::new(RefCell::new(build(field(first))));
        for step in 0..7 {
            let off = first ^ (step % 2 == 1);
            run_again(&tree, field(off));
            let page = render(&tree);
            assert_eq!(
                opacities(&page.0, "label"),
                built_once(field(off), "label"),
                "step {step}, disabled: {off}"
            );
        }
    }
}

#[wasm_bindgen_test]
fn an_inserted_disabled_label_is_dimmed_once() {
    let host = document().create_element("div").expect("host");
    host.set_id("app");
    let body = document().body().expect("body");
    body.append_child(&host).expect("append");
    let app = mikui_web::Mikui::new().expect("app");
    host.remove_attribute("id").expect("id");
    let _host = Page(host);
    let mount = app.child(View::new()).mount().expect("mount");
    let root = mount.tree().root();
    let inserted = mount
        .insert_child(root, None, Label::new("Name").disabled(true))
        .expect("insert");

    let dimmed = mikui_style::field::field().disabled_opacity;
    assert_eq!(opacities(mount.root(), "label"), [dimmed]);
    let tree = mount.tree();
    assert_eq!(tree.declared_transform(inserted).unwrap().opacity, dimmed);
    assert_eq!(tree.animated_transform(inserted).unwrap().opacity, 1.0);
}

fn code(off: bool) -> View {
    View::new().child(InputOtp::new(4).grouped(2).disabled(off))
}

/// The computed `transform` of the label.
fn turned(root: &web_sys::Element) -> String {
    let label = root
        .query_selector("label")
        .expect("selector")
        .expect("the label");
    web_sys::window()
        .expect("window")
        .get_computed_style(&label)
        .expect("style")
        .expect("an element's style")
        .get_property_value("transform")
        .expect("transform")
}

fn animate(tree: &mut AppTree) {
    let label = tree
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == "Name"))
        .expect("the label")
        .id;
    tree.set_rotation(label, 0.25);
    tree.set_scale(label, 2.0);
    tree.set_opacity(label, 0.8);
}

#[wasm_bindgen_test]
fn a_hosts_animation_stays_on_the_page_while_the_declaration_changes() {
    for first in [true, false] {
        let tree = Rc::new(RefCell::new(build(field(first))));
        animate(&mut tree.borrow_mut());
        for step in 0..4 {
            let off = first ^ (step % 2 == 1);
            run_again(&tree, field(off));
            let page = render(&tree);
            let mut once = build(field(off));
            animate(&mut once);
            let once = render(&Rc::new(RefCell::new(once)));
            let declared = built_once(field(off), "label")[0];
            let shown = opacities(&page.0, "label")[0];
            assert!(
                (shown - declared * 0.8).abs() < 1e-6,
                "step {step}, disabled: {off}: {shown}"
            );
            assert_eq!(opacities(&page.0, "label"), opacities(&once.0, "label"));
            assert_ne!(turned(&page.0), "none");
            assert_eq!(turned(&page.0), turned(&once.0));
        }
    }
}

/// A mounted view writes its retained elements after an event. What it writes
/// is what the runs declared.
#[wasm_bindgen_test]
fn a_retained_view_writes_what_the_last_run_declares() {
    const GROUPS: &str = "[data-slot=input-otp-group]";
    for first in [true, false] {
        let tree = Rc::new(RefCell::new(build(code(first))));
        let page = render(&tree);
        run_again(&tree, code(!first));
        // The run declared this, before the view projects again.
        let dimmed = mikui_style::input_otp::input_otp(false).disabled_opacity;
        let declared = tree
            .borrow()
            .nodes()
            .filter_map(|node| tree.borrow().declared_transform(node.id))
            .any(|declared| declared.opacity == dimmed);
        assert_eq!(declared, !first);
        // A program's write and an event have the view write its elements.
        let editor = {
            let tree = tree.borrow();
            let found = tree
                .nodes()
                .find(|node| matches!(node.kind, NodeKind::TextField(_)));
            found.expect("the editor").id
        };
        assert!(tree
            .borrow_mut()
            .set_text_field_state(editor, "12", 2, None, "", !first));
        let input: web_sys::HtmlInputElement = page
            .0
            .query_selector("input")
            .expect("selector")
            .expect("the editor")
            .unchecked_into();
        input.set_value("12");
        input
            .dispatch_event(&web_sys::Event::new("keyup").expect("event"))
            .expect("keyup");
        let cells = page.0.text_content().unwrap_or_default();
        assert!(cells.contains("12"), "the view did not write: {cells}");
        assert_eq!(
            opacities(&page.0, GROUPS),
            built_once(code(!first), GROUPS),
            "disabled at first: {first}"
        );
    }
}
