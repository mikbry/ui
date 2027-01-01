use super::live_view::Output;
use super::{render_tree, WebRendererRegistry};
use mikui_core::components::{Button, Mikui, Table, TableCell, TableRow};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use std::{cell::RefCell, rc::Rc};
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
