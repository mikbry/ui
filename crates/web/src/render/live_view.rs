//! Reproject changed elements after a retained view processes browser input.
use mikui_core::components::ViewUpdate;
use mikui_runtime::{AppTree, NodeId, NodeKind};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::{closure::Closure, JsValue};
use web_sys::{Element, Event};

// A view's own wrappers render in child order. Resolve each output once
// during mounting. A Table manages its row order separately below.
pub(super) fn descendant(
    tree: &AppTree,
    root: NodeId,
    el: &Element,
    id: NodeId,
) -> Option<Element> {
    if id == root {
        return Some(el.clone());
    }
    let parent = tree.get(id)?.parent?;
    let index = tree.get(parent)?.children.iter().position(|&n| n == id)?;
    descendant(tree, root, el, parent)?
        .children()
        .item(index as u32)
}

pub(super) struct Output {
    id: NodeId,
    el: Element,
    rows: HashMap<NodeId, Element>,
}

impl Output {
    pub(super) fn mount(tree: &AppTree, root: NodeId, el: &Element, id: NodeId) -> Option<Self> {
        let el = descendant(tree, root, el, id)?;
        let mut rows = HashMap::new();
        if matches!(tree.get(id)?.kind, NodeKind::Table(_)) {
            for (&section, section_el) in table_sections(tree, id, &el) {
                for (&row, row_el) in tree
                    .get(section)?
                    .children
                    .iter()
                    .zip(super::element_children(&section_el))
                {
                    rows.insert(row, row_el);
                }
            }
        }
        Some(Self { id, el, rows })
    }

    pub(super) fn sync(&self, tree: &AppTree) -> Result<(), JsValue> {
        let Some(node) = tree.get(self.id) else {
            return Ok(());
        };
        super::set_hidden_display(&self.el, node.resolved.hidden)?;
        match &node.kind {
            NodeKind::Text(text) => self.el.set_text_content(Some(&text.content)),
            NodeKind::Button(button) => {
                if button.disabled {
                    self.el.set_attribute("disabled", "")?;
                } else {
                    self.el.remove_attribute("disabled")?;
                }
            }
            NodeKind::Table(_) => {
                for (&section, section_el) in table_sections(tree, self.id, &self.el) {
                    let Some(section) = tree.get(section) else {
                        continue;
                    };
                    for (index, row_id) in section.children.iter().enumerate() {
                        let Some(row) = self.rows.get(row_id) else {
                            continue;
                        };
                        let current = section_el.children().item(index as u32);
                        if current.as_ref() != Some(row) {
                            section_el.insert_before(row, current.as_ref().map(AsRef::as_ref))?;
                        }
                    }
                }
                super::sync_selection_inputs(tree, self.id, &self.el);
                super::apply_table_plan(tree, self.id, &self.el, &crate::utils::document())?;
            }
            _ => {}
        }
        if let Some(surface) = tree.presentation::<mikui_style::element::Surface>(self.id) {
            super::element_presentation::surface(&self.el, surface)?;
        }
        super::view_geometry::project(tree, self.id, &self.el)
    }
}

fn table_sections<'a>(
    tree: &'a AppTree,
    id: NodeId,
    table: &Element,
) -> impl Iterator<Item = (&'a NodeId, Element)> {
    tree.get(id)
        .into_iter()
        .flat_map(|node| node.children.iter())
        .zip(
            super::element_children(table)
                .into_iter()
                .filter(|el| el.tag_name() != "COLGROUP"),
        )
}

pub(super) fn wire(
    root: &Element,
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
) -> Result<(), JsValue> {
    let Some(update) = tree.binding::<ViewUpdate>(id) else {
        return Ok(());
    };
    let outputs = update
        .outputs()
        .iter()
        .map(|&output| Output::mount(tree, id, root, output))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| JsValue::from_str("Missing retained view output"))?;
    let outputs = Rc::new(outputs);
    for name in ["input", "change", "click"] {
        let owner = owner.clone();
        let outputs = outputs.clone();
        let listener = Closure::<dyn FnMut(Event)>::new(move |_| {
            let mut tree = owner.borrow_mut();
            if ViewUpdate::refresh(&mut tree, id).is_some() {
                for output in outputs.iter() {
                    if let Err(e) = output.sync(&tree) {
                        web_sys::console::error_1(&e);
                    }
                }
            }
        });
        super::windowed::listen_for_element(root, root, name, false, listener)?;
    }
    Ok(())
}
