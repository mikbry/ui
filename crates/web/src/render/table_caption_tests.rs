use super::live_view::Output;
use super::{render_tree, WebRendererRegistry};
use mikui_core::components::{Button, Mikui, Table, TableCell, TableRow};
use mikui_runtime::{AppTree, NodeId, NodeKind, TextVariant};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::wasm_bindgen_test;

fn under(tree: &AppTree, id: NodeId, is: &dyn Fn(&NodeKind) -> bool) -> Option<NodeId> {
    let node = tree.get(id)?;
    if is(&node.kind) {
        return Some(id);
    }
    node.children
        .iter()
        .find_map(|&child| under(tree, child, is))
}

/// A view finds its outputs in a table by their place in the tree, which the
/// `<colgroup>` of the column plan must not move.
#[wasm_bindgen_test]
fn texts_and_controls_of_a_table_are_updated_in_place() {
    if web_sys::window().is_none() {
        return;
    }
    let table = || {
        Table::new().row(
            TableRow::new()
                .cell(TableCell::text("cell").class("flex-1"))
                .cell(TableCell::new().child(Button::new("button"))),
        )
    };
    for captioned in [false, true] {
        let app = Mikui::new().child(if captioned {
            table().caption("caption")
        } else {
            table()
        });
        let (tree, _) = app.into_parts();
        let tree = Rc::new(RefCell::new(tree));
        let document = crate::utils::document();
        let registry = WebRendererRegistry::with_defaults();
        let wrapper = render_tree(&tree.borrow(), &document, &registry, "", &tree).expect("render");
        document.body().unwrap().append_child(&wrapper).unwrap();
        let table_el = wrapper.query_selector("table").unwrap().expect("a table");
        assert!(table_el
            .query_selector(":scope > colgroup")
            .unwrap()
            .is_some());

        let root = tree.borrow().root();
        let table_id = tree.borrow().get(root).unwrap().children[0];
        let mut cases = vec![("cell", "td p"), ("button", "button")];
        if captioned {
            cases.push(("caption", "caption p"));
        }
        let mut failed = Vec::new();
        for (content, selector) in cases {
            let id = under(&tree.borrow(), table_id, &|kind| match kind {
                NodeKind::Text(text) => text.content == content,
                NodeKind::Button(button) => button.label == content,
                _ => false,
            })
            .expect("a node");
            let Some(output) = Output::mount(&tree.borrow(), &tree, table_id, &table_el, id) else {
                failed.push(format!("{content}: no element"));
                continue;
            };
            let changed = format!("new {content}");
            {
                let mut tree = tree.borrow_mut();
                if content == "button" {
                    assert!(tree.set_button_label(id, &changed));
                } else {
                    assert!(tree.set_text(id, &changed));
                }
            }
            output.sync(&tree.borrow()).expect("sync");
            let element = table_el.query_selector(selector).unwrap().expect(selector);
            if element.text_content().as_deref() != Some(changed.as_str()) {
                failed.push(format!("{content}: not updated"));
            }
        }
        assert!(failed.is_empty(), "captioned: {captioned}: {failed:?}");
        if captioned {
            let id = under(&tree.borrow(), table_id, &|kind| {
                matches!(kind, NodeKind::TableCaption(_))
            })
            .expect("a caption");
            let output =
                Output::mount(&tree.borrow(), &tree, table_id, &table_el, id).expect("output");
            tree.borrow_mut().set_class(id, "hidden").unwrap();
            output.sync(&tree.borrow()).expect("sync");
            let caption = table_el.query_selector(":scope > caption").unwrap();
            assert!(caption.expect("a caption").has_attribute("hidden"));
        }
        wrapper.remove();
    }
}

fn mount(table: Table, document: &web_sys::Document) -> (Rc<RefCell<AppTree>>, web_sys::Element) {
    let (tree, _) = Mikui::new().child(table).into_parts();
    let tree = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = render_tree(&tree.borrow(), document, &registry, "", &tree).expect("render");
    (tree, wrapper)
}

fn add_caption(tree: &Rc<RefCell<AppTree>>, table: NodeId, content: &str) -> NodeId {
    let mut tree = tree.borrow_mut();
    let id = tree.push_table_caption(table, "").unwrap();
    tree.push_text(id, content, TextVariant::Body, "").unwrap();
    id
}

/// A caption's element belongs to its node: a new node is rendered anew.
#[wasm_bindgen_test]
fn a_replaced_caption_is_rendered_anew() {
    if web_sys::window().is_none() {
        return;
    }
    let document = crate::utils::document();
    let (tree, wrapper) = mount(Table::new().caption("first"), &document);
    document.body().unwrap().append_child(&wrapper).unwrap();
    let table_el = wrapper.query_selector("table").unwrap().expect("a table");
    let table = {
        let tree = tree.borrow();
        tree.get(tree.root()).unwrap().children[0]
    };
    let mut id = under(&tree.borrow(), table, &|kind| {
        matches!(kind, NodeKind::TableCaption(_))
    })
    .expect("a caption");
    let plan = || {
        super::apply_table_plan(&tree.borrow(), table, &table_el, &document, &tree).expect("plan")
    };
    let captions = || table_el.query_selector_all(":scope > caption").unwrap();
    let only_caption = || {
        assert_eq!(captions().length(), 1);
        table_el
            .query_selector(":scope > caption")
            .unwrap()
            .unwrap()
    };

    // The same node keeps its element, with what the page put on it.
    let first = only_caption();
    first.set_attribute("data-kept", "").unwrap();
    plan();
    assert!(only_caption().is_same_node(Some(&first)));
    assert!(only_caption().has_attribute("data-kept"));

    let mut old = first;
    // Two updates in a row, then the same content under a new node.
    for content in ["second", "third", "third"] {
        tree.borrow_mut().remove_node(id).expect("removed");
        id = add_caption(&tree, table, content);
        plan();
        let new = only_caption();
        assert_eq!(new.text_content().as_deref(), Some(content));
        assert!(!new.is_same_node(Some(&old)), "{content}: old element");
        assert!(!new.has_attribute("data-kept"));
        old = new;
    }
    wrapper.remove();
}

/// An XHTML document gives its elements' `tagName` in lower case.
#[wasm_bindgen_test]
fn the_sections_of_a_table_are_found_in_an_xhtml_document() {
    if web_sys::window().is_none() {
        return;
    }
    let document: web_sys::Document = js_sys::eval(
        "document.implementation.createDocument('http://www.w3.org/1999/xhtml', 'html', null)",
    )
    .unwrap()
    .unchecked_into();
    assert_eq!(document.document_element().unwrap().tag_name(), "html");
    let table = Table::new()
        .caption("caption")
        .row(
            TableRow::new()
                .cell(TableCell::text("a").class("flex-1"))
                .cell(TableCell::text("b").class("hidden")),
        )
        .row(TableRow::new().cell(TableCell::text("c").col_span(2)));
    let (tree, wrapper) = mount(table, &document);
    let table_el = wrapper.query_selector("table").unwrap().expect("a table");
    let table = {
        let tree = tree.borrow();
        tree.get(tree.root()).unwrap().children[0]
    };
    // A second plan finds the first one's `<colgroup>` in the table.
    super::apply_table_plan(&tree.borrow(), table, &table_el, &document, &tree).expect("plan");

    let hidden = table_el.query_selector_all("[hidden]").unwrap();
    assert_eq!(hidden.length(), 1);
    assert_eq!(hidden.item(0).unwrap().text_content().as_deref(), Some("b"));
    let spanned = table_el.query_selector_all("[colspan]").unwrap();
    assert_eq!(spanned.length(), 1);
    assert_eq!(
        spanned.item(0).unwrap().text_content().as_deref(),
        Some("c")
    );
    let order: Vec<_> = super::element_children(&table_el)
        .iter()
        .map(|el| el.local_name())
        .collect();
    assert_eq!(order, ["caption", "colgroup", "tbody"]);
}
