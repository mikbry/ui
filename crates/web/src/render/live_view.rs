//! Reproject changed elements after a retained view processes browser input.
use mikui_core::components::{
    view_input::{EditorInput, EditorProjection},
    ViewUpdate,
};
use mikui_runtime::{view_geometry::ElementAttributes, AppTree, NodeId, NodeKind};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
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
    let parent_el = descendant(tree, root, el, parent)?;
    // A Table's `<colgroup>` has no node, so its children are not found by index.
    if matches!(tree.get(parent)?.kind, NodeKind::Table(_)) {
        if super::is_table_caption(tree, id) {
            return parent_el.query_selector(":scope > caption").ok().flatten();
        }
        return super::table_sections(tree, parent, &parent_el)
            .find_map(|(&section, section_el)| (section == id).then_some(section_el));
    }
    super::scroll_area::children_holder(&parent_el)
        .children()
        .item(index as u32)
}

/// Projected buttons can start disabled, then receive a live enabled state
/// from the retained tree even outside a DomMount.
pub(super) fn managed_output(tree: &AppTree, node: &mikui_runtime::Node) -> bool {
    use mikui_core::components::{scroll_projection::ScrollProjection, view_input::ViewInput};
    let mut parent = node.parent;
    while let Some(id) = parent {
        if tree
            .binding::<ViewInput>(id)
            .is_some_and(|binding| binding.outputs.contains(&node.id))
            || tree
                .binding::<ScrollProjection>(id)
                .is_some_and(|binding| binding.outputs.contains(&node.id))
        {
            return true;
        }
        parent = tree.get(id).and_then(|n| n.parent);
    }
    false
}

pub(super) struct Output {
    id: NodeId,
    el: Element,
    opacity: Cell<f32>,
    // Only reconcile attributes previously supplied by the owning view.
    managed: RefCell<Vec<&'static str>>,
    rows: HashMap<NodeId, Element>,
    /// For what a Table's plan renders anew.
    owner: Weak<RefCell<AppTree>>,
}

impl Output {
    pub(super) fn mount(
        tree: &AppTree,
        owner: &Rc<RefCell<AppTree>>,
        root: NodeId,
        el: &Element,
        id: NodeId,
    ) -> Option<Self> {
        let el = descendant(tree, root, el, id)?;
        let mut rows = HashMap::new();
        if matches!(tree.get(id)?.kind, NodeKind::Table(_)) {
            for (&section, section_el) in super::table_sections(tree, id, &el) {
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
        Some(Self {
            id,
            el,
            rows,
            owner: Rc::downgrade(owner),
            opacity: Cell::new(tree.get(id)?.transform.opacity),
            managed: RefCell::new(
                tree.presentation::<ElementAttributes>(id)
                    .into_iter()
                    .flat_map(|attrs| attrs.0.iter().map(|(key, _)| *key))
                    .collect(),
            ),
        })
    }

    pub(super) fn sync(&self, tree: &AppTree) -> Result<(), JsValue> {
        let Some(node) = tree.get(self.id) else {
            return Ok(());
        };
        let current = tree
            .presentation::<ElementAttributes>(self.id)
            .map_or(&[][..], |attrs| attrs.0.as_slice());
        let mut previous = self.managed.borrow_mut();
        if !previous
            .iter()
            .copied()
            .eq(current.iter().map(|(key, _)| *key))
        {
            for key in previous.iter() {
                if !current.iter().any(|(name, _)| name == key) {
                    self.el.remove_attribute(key)?;
                }
            }
            previous.clear();
            previous.extend(current.iter().map(|(key, _)| *key));
        }
        drop(previous);
        if self.opacity.replace(node.transform.opacity) != node.transform.opacity
            && !super::slider::styled(tree, self.id)
        {
            super::set_node_opacity(
                &super::table_element_style(&self.el)?,
                node.transform.opacity,
            )?;
        }
        // Keep inline display modes such as line clamping on visible text.
        if node.resolved.hidden || self.el.has_attribute("hidden") {
            super::set_hidden_display(&self.el, node.resolved.hidden)?;
        }
        match &node.kind {
            NodeKind::View(_) => super::element_presentation::foreground(tree, self.id, &self.el)?,
            NodeKind::Text(text) => {
                // A sibling may stream updates while this text is selected.
                if self.el.text_content().as_deref() != Some(&text.content) {
                    self.el.set_text_content(Some(&text.content));
                }
            }
            NodeKind::Button(button) => {
                // A plain label may change without replacing an icon or shortcut.
                if self.el.child_element_count() == 0
                    && self.el.text_content().as_deref() != Some(&button.label)
                {
                    self.el.set_text_content(Some(&button.label));
                    if let Some(name) = mikui_runtime::tree_access_semantics(tree, node).name {
                        self.el.set_attribute("aria-label", &name)?;
                    } else {
                        self.el.remove_attribute("aria-label")?;
                    }
                }
                if button.disabled {
                    self.el.set_attribute("disabled", "")?;
                    self.el.set_attribute("aria-disabled", "true")?;
                } else {
                    self.el.remove_attribute("disabled")?;
                    self.el.remove_attribute("aria-disabled")?;
                }
            }
            NodeKind::TextField(field)
                if !matches!(field.kind, mikui_runtime::TextFieldKind::File) =>
            {
                if let Some(input) = self.el.dyn_ref::<web_sys::HtmlInputElement>() {
                    // A composing input keeps its text until the end.
                    if !tree.is_composing(self.id) && input.value() != field.value {
                        input.set_value(&field.value);
                    }
                }
            }
            NodeKind::TableCell(_) => super::set_col_span(node, &self.el)?,
            NodeKind::Table(_) => {
                for (&section, section_el) in super::table_sections(tree, self.id, &self.el) {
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
                if let Some(owner) = self.owner.upgrade() {
                    let document = crate::utils::document();
                    super::apply_table_plan(tree, self.id, &self.el, &document, &owner)?;
                }
            }
            _ => {}
        }
        if let Some(surface) = tree
            .presentation::<mikui_style::element::Surface>(self.id)
            .filter(|_| !super::slider::styled(tree, self.id))
        {
            super::element_presentation::surface(&self.el, surface)?;
        }
        super::view_geometry::project(tree, self.id, &self.el)
    }
}

pub(super) fn wire(
    root: &Element,
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
    shared: Option<(&[NodeId], Rc<Vec<Output>>)>,
) -> Result<(), JsValue> {
    let Some(update) = tree.binding::<ViewUpdate>(id) else {
        return Ok(());
    };
    let outputs = if let Some((_, outputs)) = shared.filter(|(ids, _)| *ids == update.outputs()) {
        outputs
    } else {
        let outputs = update
            .outputs()
            .iter()
            .map(|&output| Output::mount(tree, owner, id, root, output))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| JsValue::from_str("Missing retained view output"))?;
        Rc::new(outputs)
    };
    if let Some(projected) = tree.binding::<EditorProjection>(id) {
        return wire_editor(root, tree, owner, id, projected, outputs);
    }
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

/// A projected editor keeps one native input for focus, IME, clipboard,
/// selection and autofill. Its sibling elements display the accepted value.
fn wire_editor(
    root: &Element,
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
    projected: &EditorProjection,
    outputs: Rc<Vec<Output>>,
) -> Result<(), JsValue> {
    use super::{
        byte_offset_to_utf16_offset, windowed::listen_for_element, Composer, InputSelection,
        NativeTextField,
    };
    let find = |target| {
        descendant(tree, id, root, target)
            .ok_or_else(|| JsValue::from_str("Missing projected editor element"))
    };
    let editor = projected.editor;
    let input = find(editor)?.dyn_into::<web_sys::HtmlInputElement>()?;
    let surface = find(projected.surface)?;
    super::table_element_style(&surface)?.set_property("position", "relative")?;
    let style = input.style();
    for (property, value) in [
        ("position", "absolute"),
        ("inset", "0"),
        ("opacity", "0"),
        ("width", "100%"),
        ("height", "100%"),
        ("min-width", "0"),
        ("min-height", "0"),
        ("pointer-events", "none"),
    ] {
        style.set_property(property, value)?;
    }

    let native = Rc::new(NativeTextField::new(&crate::utils::document())?);
    let sync = {
        let input = input.clone();
        let owner = owner.clone();
        let native = native.clone();
        Rc::new(move || -> Result<(), JsValue> {
            let Ok(mut tree) = owner.try_borrow_mut() else {
                return Ok(());
            };
            if ViewUpdate::refresh(&mut tree, id).is_none() {
                return Ok(());
            }
            for output in outputs.iter() {
                output.sync(&tree)?;
            }
            let Some(NodeKind::TextField(field)) = tree.get(editor).map(|node| &node.kind) else {
                return Ok(());
            };
            if native.read_value(&input)? != field.value {
                native.write_value(&input, &field.value)?;
            }
            let utf16 = |offset| byte_offset_to_utf16_offset(&field.value, offset) as u32;
            let caret = utf16(field.caret);
            let anchor = field.anchor.map(utf16).unwrap_or(caret);
            let selection = InputSelection {
                start: caret.min(anchor),
                end: caret.max(anchor),
                direction: if anchor > caret {
                    "backward"
                } else {
                    "forward"
                }
                .into(),
            };
            if !native.read_selection(&input)?.matches(&selection) {
                native.write_selection(&input, &selection)?;
            }
            let callback = EditorProjection::take_notification(&tree, id);
            drop(tree);
            if let Some(notify) = callback {
                notify();
            }
            Ok(())
        })
    };
    let control = Rc::new(ProjectedEditor {
        owner: owner.clone(),
        editor,
        input: input.clone(),
        native,
        sync: sync.clone(),
    });
    let composer: Rc<dyn Composer> = control.clone();
    for target in [id, editor] {
        crate::live_update::record_composer(owner, target, &composer);
    }
    // While the editor composes, the view's sync does nothing. The field's
    // own listeners run first, so the run after an end sees it closed.
    for name in [
        "input",
        "focus",
        "blur",
        "selectionchange",
        "keyup",
        "mouseup",
        "compositionstart",
        "compositionend",
    ] {
        // These also keep the mount's handle alive.
        let control = control.clone();
        let handler = Closure::<dyn FnMut(Event)>::new(move |_| {
            if let Err(e) = (control.sync)() {
                web_sys::console::error_1(&e);
            }
        });
        listen_for_element(root, &input, name, false, handler)?;
    }
    {
        let owner = owner.clone();
        let sync = sync.clone();
        let handler = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some(key) = event.dyn_ref::<web_sys::KeyboardEvent>() else {
                return;
            };
            if key.is_composing() || key.ctrl_key() || key.meta_key() || key.alt_key() {
                return;
            }
            let left = match key.key().as_str() {
                "ArrowLeft" => true,
                "ArrowRight" => false,
                _ => return,
            };
            let Ok(mut tree) = owner.try_borrow_mut() else {
                return;
            };
            if tree.is_composing(editor) {
                return;
            }
            let input = EditorInput::Arrow {
                left,
                extend: key.shift_key(),
            };
            if EditorProjection::edit(&mut tree, editor, input) {
                drop(tree);
                event.prevent_default();
                if let Err(e) = sync() {
                    web_sys::console::error_1(&e);
                }
            }
        });
        listen_for_element(root, &input, "keydown", false, handler)?;
    }
    for &label in projected
        .labels
        .iter()
        .chain(std::iter::once(&projected.surface))
    {
        let passive = label == projected.surface;
        let target = find(label)?;
        let down = Closure::<dyn FnMut(Event)>::new(|event: Event| event.prevent_default());
        listen_for_element(root, &target, "mousedown", false, down)?;
        let owner = owner.clone();
        let input = input.clone();
        let sync = sync.clone();
        let click = Closure::<dyn FnMut(Event)>::new(move |_| {
            if input.disabled() {
                return;
            }
            let _ = input.focus();
            if passive {
                return;
            }
            let Ok(tree) = owner.try_borrow() else { return };
            EditorProjection::activate(&tree, editor, label);
            drop(tree);
            if let Err(e) = sync() {
                web_sys::console::error_1(&e);
            }
        });
        listen_for_element(root, &target, "click", false, click)?;
    }
    Ok(())
}

/// The tree holds the composition of a projected editor; the view catches up
/// after it has ended.
struct ProjectedEditor {
    owner: Rc<RefCell<AppTree>>,
    editor: NodeId,
    input: web_sys::HtmlInputElement,
    native: Rc<super::NativeTextField>,
    sync: Rc<dyn Fn() -> Result<(), JsValue>>,
}

impl super::Composer for ProjectedEditor {
    fn is_composing(&self) -> bool {
        self.owner
            .try_borrow()
            .is_ok_and(|tree| tree.is_composing(self.editor))
    }

    fn close(&self, confirm: bool) -> Result<bool, JsValue> {
        let Ok(tree) = self.owner.try_borrow_mut() else {
            return Ok(false);
        };
        let native = super::NativeEditor::Input(self.input.clone(), self.native.clone());
        let closed = crate::live_update::close_tree_composition(
            &self.owner,
            tree,
            self.editor,
            &native,
            confirm,
        );
        // Also after a failed native step: the composition is closed, and the
        // view's report must not be lost.
        if !matches!(closed, Ok(false)) {
            (self.sync)()?;
        }
        closed
    }
}
