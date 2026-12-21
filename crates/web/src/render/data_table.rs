//! Synchronize existing rows after the underlying input or button listener runs.
use mikui_runtime::{AppTree, NodeId, NodeKind};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event};

struct Binding {
    tree: Rc<RefCell<AppTree>>,
    id: NodeId,
    rows: HashMap<NodeId, Element>,
    table: Element,
    body: Element,
    footer: Element,
    empty: Element,
}
impl Binding {
    fn sync(&self) -> Result<(), JsValue> {
        let mut tree = self.tree.borrow_mut();
        if mikui_core::components::data_table::sync(&mut tree, self.id).is_none() {
            return Ok(());
        }
        let Some(binding) = tree.data_table(self.id) else {
            return Ok(());
        };
        if let Some(body) = tree.get(binding.body) {
            for (index, id) in body.children.iter().enumerate() {
                if let Some(row) = self.rows.get(id) {
                    let current = self.body.children().item(index as u32);
                    if current.as_ref() != Some(row) {
                        self.body
                            .insert_before(row, current.as_ref().map(AsRef::as_ref))?;
                    }
                }
            }
        }
        if let Some(NodeKind::Text(summary)) = tree.get(binding.summary).map(|n| &n.kind) {
            if let Some(label) = self.footer.first_element_child() {
                label.set_text_content(Some(&summary.content));
            }
        }
        super::set_hidden_display(
            &self.empty,
            tree.get(binding.empty).is_some_and(|n| n.resolved.hidden),
        )?;
        for (index, id) in [(1, binding.previous), (2, binding.next)] {
            if let Some(NodeKind::Button(props)) = tree.get(id).map(|n| &n.kind) {
                if let Some(button) = self.footer.children().item(index) {
                    if props.disabled {
                        button.set_attribute("disabled", "")?;
                    } else {
                        button.remove_attribute("disabled")?;
                    }
                }
            }
        }
        if let Some(input) = self.table.query_selector("thead input[type=checkbox]")? {
            if let Some(header) = tree
                .get(binding.table)
                .and_then(|n| n.children.first())
                .and_then(|id| tree.get(*id))
                .and_then(|n| n.children.first())
                .and_then(|id| tree.get(*id))
                .and_then(|n| n.children.first())
                .and_then(|id| tree.get(*id))
                .and_then(|n| n.children.first())
            {
                super::sync_table_checkboxes(&tree, *header, input.unchecked_ref());
            }
        }
        super::apply_table_plan(&tree, binding.table, &self.table, &crate::utils::document())
    }
}

pub(super) fn wire(
    root: &Element,
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
) -> Result<(), JsValue> {
    let Some(binding) = tree.data_table(id) else {
        return Ok(());
    };
    let missing = || JsValue::from_str("Data table control missing");
    let table = root.query_selector("table")?.ok_or_else(missing)?;
    let Some(body) = table.query_selector("tbody")? else {
        return Ok(());
    };
    let rows = tree
        .get(binding.body)
        .ok_or_else(missing)?
        .children
        .iter()
        .enumerate()
        .filter_map(|(i, &node)| Some((node, body.children().item(i as u32)?)))
        .collect();
    let footer = root.last_element_child().ok_or_else(missing)?;
    let empty = footer.previous_element_sibling().ok_or_else(missing)?;
    root.set_attribute("data-slot", "data-table")?;
    let projection = Rc::new(Binding {
        tree: owner.clone(),
        id,
        rows,
        table,
        body,
        footer,
        empty,
    });
    for name in ["input", "change", "click"] {
        let projection = projection.clone();
        let listener = Closure::<dyn FnMut(Event)>::new(move |_| {
            if let Err(e) = projection.sync() {
                web_sys::console::error_1(&e);
            }
        });
        super::windowed::listen_for_element(root, root, name, false, listener)?;
    }
    Ok(())
}
