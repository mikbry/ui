//! Narrow retained DOM updates for ordinary [`crate::Mikui::mount`] owners.
//!
//! This slice of #296 patches plain leaf Text content/classes, permutes
//! mounted siblings and removes supported children explicitly. It does not
//! subscribe to arbitrary tree mutations or acknowledge the whole tree's dirty
//! bit. Worker delivery (#272), themes (#204), and custom component projections
//! (#597) keep their contracts.

use mikui_runtime::{diff_keyed, AppTree, DiffOp, NodeId, NodeKind};
use std::cell::{Ref, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use web_sys::Element;

#[derive(Default)]
pub(crate) struct DomTargets {
    text: HashMap<NodeId, Element>,
    nodes: HashMap<NodeId, Element>,
}

struct Capture {
    owner: Rc<RefCell<AppTree>>,
    targets: DomTargets,
}

thread_local! {
    // Synchronous render instrumentation only; action dispatch never consults
    // this capture. Nested mounts restore the outer capture on exit.
    static DOM_TARGETS: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

pub(crate) fn record_plain_text(
    owner: &Rc<RefCell<AppTree>>,
    tree: &AppTree,
    id: NodeId,
    element: &Element,
) {
    if tree.get(id).is_some_and(|node| node.children.is_empty()) && tree.rich_text(id).is_none() {
        DOM_TARGETS.with_borrow_mut(|targets| {
            if let Some(capture) = targets {
                if Rc::ptr_eq(&capture.owner, owner) {
                    capture.targets.text.insert(id, element.clone());
                }
            }
        });
    }
}

/// Bind the actual result of creation, never a later positional DOM lookup.
pub(crate) fn record_node(owner: &Rc<RefCell<AppTree>>, id: NodeId, element: &Element) {
    DOM_TARGETS.with_borrow_mut(|targets| {
        if let Some(capture) = targets {
            if Rc::ptr_eq(&capture.owner, owner) {
                capture.targets.nodes.insert(id, element.clone());
            }
        }
    });
}

pub(crate) fn capture_targets<T>(
    owner: &Rc<RefCell<AppTree>>,
    render: impl FnOnce() -> T,
) -> (T, DomTargets) {
    struct Restore(Option<Capture>);
    impl Drop for Restore {
        fn drop(&mut self) {
            DOM_TARGETS.with(|targets| targets.replace(self.0.take()));
        }
    }
    let _restore = Restore(DOM_TARGETS.with(|targets| {
        targets.replace(Some(Capture {
            owner: owner.clone(),
            targets: DomTargets::default(),
        }))
    }));
    let result = render();
    let targets = DOM_TARGETS
        .with(|targets| targets.take())
        .map(|capture| capture.targets)
        .unwrap_or_default();
    (result, targets)
}

/// The supported same-parent permutation level. Neither level inserts,
/// removes, reparents, or reconciles arbitrary props.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DomReorderLevel {
    /// All children of the mount's runtime root (the mount wrapper).
    Root,
    /// All children of an ordinary View, including retained View subtrees.
    View,
}

/// A retained-operation error. Preflight validation failures occur before writes.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DomUpdateError {
    #[error("mounted tree is already borrowed")]
    Busy,
    #[error("stale or missing node: {0:?}")]
    MissingNode(NodeId),
    #[error("unsupported DOM update scope: {0:?}")]
    UnsupportedScope(NodeId),
    #[error("class update cannot change renderer-owned hidden visibility")]
    UnsupportedVisibility,
    #[error("invalid class: {0}")]
    InvalidClass(String),
    #[error("invalid child keys or sibling coverage")]
    InvalidKeys,
    #[error("removed Button shares an action with a surviving Button: {0:?}")]
    SharedAction(mikui_runtime::ActionId),
    #[error("DOM binding is detached, replaced, or out of order: {0:?}")]
    StaleBinding(NodeId),
    #[error("browser lacks state-preserving Element.moveBefore")]
    MoveBeforeUnavailable,
    #[error("DOM operation failed: {0:?}")]
    Dom(JsValue),
}

impl From<DomUpdateError> for JsValue {
    fn from(error: DomUpdateError) -> Self {
        JsValue::from_str(&error.to_string())
    }
}

/// Creation-time key association for a complete mounted sibling list.
/// Keys are local to this handle and cannot be rebound after removal.
/// The borrowed mount owns every element and listener; dropping this key
/// association does not dispose children.
pub struct DomKeyedChildren<'a, K> {
    mount: &'a DomMount,
    parent: NodeId,
    bindings: HashMap<K, NodeId>,
}

impl<K: Eq + Hash + Clone> DomKeyedChildren<'_, K> {
    /// Remove one bound child and its descendants. A removed key stays stale;
    /// it cannot be rebound, and removing it again returns `MissingNode`.
    pub fn remove(&self, key: &K) -> Result<(), DomUpdateError> {
        let id = self.bindings.get(key).ok_or(DomUpdateError::InvalidKeys)?;
        self.mount.remove_child(self.parent, *id)
    }

    /// Permute the bound keys, retaining each key's actual DOM subtree.
    pub fn reorder(&self, keys: &[K]) -> Result<bool, DomUpdateError> {
        let order: Result<Vec<_>, _> = keys
            .iter()
            .map(|key| {
                self.bindings
                    .get(key)
                    .copied()
                    .ok_or(DomUpdateError::InvalidKeys)
            })
            .collect();
        self.mount.reorder_children(self.parent, &order?)
    }
}

/// A mounted ordinary DOM tree, returned by [`crate::Mikui::mount`].
///
/// Dropping this owner removes its wrapper and disposes its render listeners
/// and subscriptions. Keep it alive while the UI is in use. [`crate::Mikui::run`]
/// retains the existing page-lifetime mounting behavior.
#[must_use = "Keep the mount owner alive while its DOM is in use"]
pub struct DomMount {
    owner: Rc<RefCell<AppTree>>,
    wrapper: Element,
    targets: RefCell<DomTargets>,
    dispose_on_drop: bool,
}

impl DomMount {
    pub(crate) fn new(owner: Rc<RefCell<AppTree>>, wrapper: Element, targets: DomTargets) -> Self {
        Self {
            owner,
            wrapper,
            targets: RefCell::new(targets),
            dispose_on_drop: true,
        }
    }

    /// The wrapper belonging to this mount alone.
    pub fn root(&self) -> &Element {
        &self.wrapper
    }

    /// Read the mounted tree, including generational IDs for update targets.
    pub fn tree(&self) -> Ref<'_, AppTree> {
        self.owner.borrow()
    }

    /// Change plain leaf Text content in the tree and its existing DOM element.
    ///
    /// Returns `false` for equal content. Missing/stale IDs, other node kinds,
    /// rich text, Text with children, and detached targets return an error
    /// before mutating the tree. Unrelated elements and their listeners are
    /// retained. This explicit update does not clear unrelated pending dirty
    /// state or rebuild custom component projections.
    pub fn set_text(&self, id: NodeId, content: &str) -> Result<bool, JsValue> {
        let targets = self.targets.borrow();
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| JsValue::from(DomUpdateError::Busy))?;
        let node = tree
            .get(id)
            .ok_or_else(|| JsValue::from_str("Text update target is stale or missing"))?;
        if !matches!(node.kind, NodeKind::Text(_))
            || !node.children.is_empty()
            || tree.rich_text(id).is_some()
        {
            return Err(JsValue::from_str(
                "Only plain leaf Text updates are supported",
            ));
        }
        let element = targets
            .text
            .get(&id)
            .filter(|element| self.wrapper.is_connected() && self.wrapper.contains(Some(element)))
            .ok_or_else(|| JsValue::from_str("Text update target is no longer mounted"))?;
        let changed = tree.set_text(id, content);
        if changed {
            element.set_text_content(Some(content));
        }
        Ok(changed)
    }

    /// Replace the raw CSS class of ordinary plain leaf Text in place.
    ///
    /// Uses the normal renderer mapping and runtime style resolution. Empty
    /// class removes the attribute. Equal values are DOM/revision quiet, but
    /// still validate bindings. Only ordinary Root/View ancestry is supported;
    /// rich Text, component-owned contexts and changes to the `hidden` token
    /// (which also owns a visibility attribute) are rejected before writes.
    /// Text nodes, selection, listeners, other attributes and siblings survive.
    /// A failed DOM write leaves runtime state unchanged. Pending dirtiness is
    /// never acknowledged. Release any `tree()` guard before calling.
    pub fn set_text_class(&self, id: NodeId, class: &str) -> Result<bool, DomUpdateError> {
        let targets = self.targets.borrow();
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let NodeKind::Text(text) = &node.kind else {
            return Err(DomUpdateError::UnsupportedScope(id));
        };
        if !node.children.is_empty() || tree.rich_text(id).is_some() {
            return Err(DomUpdateError::UnsupportedScope(id));
        }
        if crate::render::class_has_token(node.class.raw(), "hidden")
            != crate::render::class_has_token(class, "hidden")
        {
            return Err(DomUpdateError::UnsupportedVisibility);
        }
        let element = targets
            .text
            .get(&id)
            .ok_or(DomUpdateError::StaleBinding(id))?;
        check_plain_payload(element, &text.content, id)?;
        self.check_property_path(&tree, id)?;
        if node.class.raw() == class {
            return Ok(false);
        }
        // Resolve before touching the DOM; set_class uses the same parser.
        mikui_runtime::StyleClass::from_str(class)
            .parse()
            .map_err(|error| DomUpdateError::InvalidClass(error.to_string()))?;
        crate::render::apply_plain_class(element, class).map_err(DomUpdateError::Dom)?;
        tree.set_class(id, class)
            .map_err(|error| DomUpdateError::InvalidClass(error.to_string()))
    }

    fn check_property_path(&self, tree: &AppTree, target: NodeId) -> Result<(), DomUpdateError> {
        let targets = self.targets.borrow();
        let mut current = Some(target);
        while let Some(id) = current {
            let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
            if id != target
                && !matches!(
                    &node.kind,
                    NodeKind::Root
                        | NodeKind::View(mikui_runtime::ViewProps { aspect_ratio: None })
                )
            {
                return Err(DomUpdateError::UnsupportedScope(id));
            }
            // Custom siblings can manage a following content View's hidden
            // state, ARIA and events. Do not patch inside those projections.
            if node.children.iter().any(|child| {
                matches!(
                    tree.get(*child).map(|node| &node.kind),
                    Some(NodeKind::Custom { .. })
                )
            }) {
                return Err(DomUpdateError::UnsupportedScope(id));
            }
            let element = targets
                .nodes
                .get(&id)
                .filter(|element| {
                    self.wrapper.is_connected() && self.wrapper.contains(Some(element))
                })
                .ok_or(DomUpdateError::StaleBinding(id))?;
            if node.parent.is_some_and(|parent| {
                element.parent_element().as_ref() != targets.nodes.get(&parent)
            }) {
                return Err(DomUpdateError::StaleBinding(id));
            }
            if id != target {
                self.check_child_bindings(tree, id, element)?;
            }
            current = node.parent;
        }
        Ok(())
    }

    fn check_child_bindings(
        &self,
        tree: &AppTree,
        id: NodeId,
        element: &Element,
    ) -> Result<(), DomUpdateError> {
        let targets = self.targets.borrow();
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let children = element.child_nodes();
        if children.length() as usize != node.children.len() {
            return Err(DomUpdateError::StaleBinding(id));
        }
        for (at, child) in node.children.iter().enumerate() {
            let bound = targets
                .nodes
                .get(child)
                .ok_or(DomUpdateError::StaleBinding(*child))?;
            if children.item(at as u32).as_ref() != Some(bound.as_ref()) {
                return Err(DomUpdateError::StaleBinding(*child));
            }
        }
        Ok(())
    }

    /// Remove one direct child and its supported ordinary subtree.
    ///
    /// Checks the same Root/View scope and exact bindings as reorder, before
    /// any writes. Missing IDs, non-children and unsupported subtrees reject
    /// atomically. An action shared with a surviving Button also rejects:
    /// runtime removal unregisters each removed Button's action.
    /// Surviving nodes, native state and listeners stay in place. Removed
    /// descendants lose their registrations, listeners and target bindings.
    /// Pending dirtiness and the processing epoch are never acknowledged.
    pub fn remove_child(&self, parent: NodeId, child: NodeId) -> Result<(), DomUpdateError> {
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        tree.get(parent)
            .ok_or(DomUpdateError::MissingNode(parent))?;
        let node = tree.get(child).ok_or(DomUpdateError::MissingNode(child))?;
        if node.parent != Some(parent) {
            return Err(DomUpdateError::InvalidKeys);
        }
        self.preflight(&tree, parent)?;
        let mut removed = HashSet::new();
        let mut pending = vec![child];
        let mut actions = HashSet::new();
        while let Some(id) = pending.pop() {
            removed.insert(id);
            let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
            pending.extend_from_slice(&node.children);
            let targets = self.targets.borrow();
            let element = &targets.nodes[&id];
            match &node.kind {
                NodeKind::Text(text) => check_plain_payload(element, &text.content, id)?,
                NodeKind::Button(props) => {
                    check_plain_payload(element, &props.label, id)?;
                    actions.extend(props.on_press);
                }
                NodeKind::TextField(_) if element.child_nodes().length() != 0 => {
                    return Err(DomUpdateError::StaleBinding(id));
                }
                _ => {}
            }
        }
        for node in tree.nodes().filter(|node| !removed.contains(&node.id)) {
            if let NodeKind::Button(props) = &node.kind {
                if let Some(action) = props.on_press.filter(|action| actions.contains(action)) {
                    return Err(DomUpdateError::SharedAction(action));
                }
            }
        }
        // Keep application payload destructors out of the tree borrow. The
        // active dispatch already holds its own clone when removing itself.
        let keep_actions: Vec<_> = actions
            .iter()
            .filter_map(|id| tree.actions().get(*id).cloned())
            .collect();
        let element = self.targets.borrow().nodes[&child].clone();
        let parent_element = self.targets.borrow().nodes[&parent].clone();
        let field_events = crate::render::TextFieldEventGuard::new(&self.owner);
        parent_element
            .remove_child(&element)
            .map_err(DomUpdateError::Dom)?;
        tree.remove_node(child);
        field_events.commit(&mut tree);
        let mut targets = self.targets.borrow_mut();
        for id in removed {
            targets.nodes.remove(&id);
            targets.text.remove(&id);
        }
        drop(targets);
        drop(tree);
        crate::render::dispose_windowed_collections(&element);
        drop(keep_actions);
        Ok(())
    }

    /// Identify the supported same-parent level after checking the entire
    /// scope and its creation-time DOM bindings. Only ordinary Views, plain
    /// leaf Text, leaf Button and leaf TextField subtrees are supported.
    pub fn reorder_level(&self, parent: NodeId) -> Result<DomReorderLevel, DomUpdateError> {
        let tree = self.owner.try_borrow().map_err(|_| DomUpdateError::Busy)?;
        self.preflight(&tree, parent)
    }

    /// Bind application keys once to every current child. Duplicate keys,
    /// duplicate IDs, missing children and foreign IDs are rejected.
    pub fn keyed_children<K: Eq + Hash + Clone>(
        &self,
        parent: NodeId,
        keys: &[(K, NodeId)],
    ) -> Result<DomKeyedChildren<'_, K>, DomUpdateError> {
        let tree = self.owner.try_borrow().map_err(|_| DomUpdateError::Busy)?;
        self.preflight(&tree, parent)?;
        let order: Vec<_> = keys.iter().map(|(_, id)| *id).collect();
        validate_order(&tree, parent, &order)?;
        let bindings: HashMap<_, _> = keys.iter().cloned().collect();
        if bindings.len() != keys.len() {
            return Err(DomUpdateError::InvalidKeys);
        }
        Ok(DomKeyedChildren {
            mount: self,
            parent,
            bindings,
        })
    }

    /// Permute all current children using their full generational IDs as keys.
    /// Use `keyed_children` to associate application keys once. Preflights
    /// every ID, supported subtree and exact DOM binding before any change.
    /// Equal order returns false without DOM writes or revision changes.
    /// Requires native state-preserving `Element.moveBefore`; there is no
    /// remove/reinsert fallback. Pending dirtiness is never acknowledged.
    pub fn reorder_children(
        &self,
        parent: NodeId,
        order: &[NodeId],
    ) -> Result<bool, DomUpdateError> {
        let targets = self.targets.borrow();
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        validate_order(&tree, parent, order)?;
        self.preflight(&tree, parent)?;
        let current = &tree
            .get(parent)
            .ok_or(DomUpdateError::MissingNode(parent))?
            .children;
        let old: Vec<_> = current.iter().map(|id| (*id, *id)).collect();
        let ops = diff_keyed(&old, order, |_, _| false);
        if ops.is_empty() {
            return Ok(false);
        }
        let element = &targets.nodes[&parent];
        let mover = js_sys::Reflect::get(element, &JsValue::from_str("moveBefore"))
            .map_err(DomUpdateError::Dom)?
            .dyn_into::<js_sys::Function>()
            .map_err(|_| DomUpdateError::MoveBeforeUnavailable)?;
        let selection = SelectionEndpoints::capture(element)?;
        // The diff's LIS leaves a stable backbone. Apply moved nodes from
        // right to left, referencing the next final child (already placed).
        let null = JsValue::NULL;
        for op in ops.iter().rev() {
            if let DiffOp::Move { node, at, .. } = op {
                let before = order
                    .get(at + 1)
                    .map(|id| targets.nodes[id].as_ref())
                    .unwrap_or(&null);
                mover
                    .call2(element, &targets.nodes[node], before)
                    .map_err(DomUpdateError::Dom)?;
            }
        }
        let changed = tree.reorder_children(parent, order);
        if let Some(selection) = selection {
            selection.restore()?;
        }
        Ok(changed)
    }

    fn preflight(&self, tree: &AppTree, parent: NodeId) -> Result<DomReorderLevel, DomUpdateError> {
        let targets = self.targets.borrow();
        let node = tree
            .get(parent)
            .ok_or(DomUpdateError::MissingNode(parent))?;
        let level = match &node.kind {
            NodeKind::Root => DomReorderLevel::Root,
            NodeKind::View(props) if props.aspect_ratio.is_none() => DomReorderLevel::View,
            _ => return Err(DomUpdateError::UnsupportedScope(parent)),
        };
        // A View projected by a component (or beside a component's trigger)
        // is not an ordinary independent list. Reject its ancestor context.
        let mut ancestor = node.parent;
        while let Some(id) = ancestor {
            let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
            if !matches!(
                &node.kind,
                NodeKind::Root | NodeKind::View(mikui_runtime::ViewProps { aspect_ratio: None })
            ) || node.children.iter().any(|id| {
                matches!(
                    tree.get(*id).map(|n| &n.kind),
                    Some(NodeKind::Custom { .. })
                )
            }) {
                return Err(DomUpdateError::UnsupportedScope(id));
            }
            let element = targets
                .nodes
                .get(&id)
                .ok_or(DomUpdateError::StaleBinding(id))?;
            let descendant = targets
                .nodes
                .get(&parent)
                .ok_or(DomUpdateError::StaleBinding(parent))?;
            if node.parent.is_some_and(|parent| {
                element.parent_element().as_ref() != targets.nodes.get(&parent)
            }) || !self.wrapper.contains(Some(element))
                || !element.contains(Some(descendant))
            {
                return Err(DomUpdateError::StaleBinding(id));
            }
            ancestor = node.parent;
        }
        self.check_subtree(tree, parent)?;
        Ok(level)
    }

    fn check_subtree(&self, tree: &AppTree, id: NodeId) -> Result<(), DomUpdateError> {
        let targets = self.targets.borrow();
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let supported = match &node.kind {
            NodeKind::Root => id == tree.root(),
            NodeKind::View(props) => props.aspect_ratio.is_none(),
            NodeKind::Text(_) => node.children.is_empty() && tree.rich_text(id).is_none(),
            NodeKind::Button(_) | NodeKind::TextField(_) => node.children.is_empty(),
            _ => false,
        };
        if !supported {
            return Err(DomUpdateError::UnsupportedScope(id));
        }
        let element = targets
            .nodes
            .get(&id)
            .filter(|element| self.wrapper.is_connected() && self.wrapper.contains(Some(element)))
            .ok_or(DomUpdateError::StaleBinding(id))?;
        if let Some(parent) = node.parent {
            if element.parent_element().as_ref() != targets.nodes.get(&parent) {
                return Err(DomUpdateError::StaleBinding(id));
            }
        }
        // Check full childNodes, including injected text/comments. Leaf text
        // payload is renderer-owned; containers must match bindings exactly.
        if matches!(node.kind, NodeKind::Root | NodeKind::View(_)) {
            self.check_child_bindings(tree, id, element)?;
            for child in &node.children {
                self.check_subtree(tree, *child)?;
            }
        }
        Ok(())
    }

    pub(crate) fn persist(mut self) {
        // render_tree's ordinary render scope owns the wrapper/listeners for
        // run() callers, just as before the retained handle was introduced.
        self.dispose_on_drop = false;
    }
}

impl Drop for DomMount {
    fn drop(&mut self) {
        if self.dispose_on_drop {
            crate::render::dispose_windowed_collections(&self.wrapper);
            self.wrapper.remove();
        }
    }
}

// A plain payload has either no child (empty content) or one Text node.
// Never accept injected markup/comments as an ordinary leaf.
fn check_plain_payload(element: &Element, content: &str, id: NodeId) -> Result<(), DomUpdateError> {
    let children = element.child_nodes();
    if children.length() > 1
        || children.item(0).is_some_and(|child| {
            child.node_type() != web_sys::Node::TEXT_NODE
                || child.node_value().as_deref() != Some(content)
        })
        || (children.length() == 0 && !content.is_empty())
    {
        return Err(DomUpdateError::StaleBinding(id));
    }
    Ok(())
}

fn validate_order(tree: &AppTree, parent: NodeId, order: &[NodeId]) -> Result<(), DomUpdateError> {
    let node = tree
        .get(parent)
        .ok_or(DomUpdateError::MissingNode(parent))?;
    for id in order {
        tree.get(*id).ok_or(DomUpdateError::MissingNode(*id))?;
    }
    let keys: HashSet<_> = order.iter().copied().collect();
    if order.len() != node.children.len()
        || keys.len() != order.len()
        || !node.children.iter().all(|id| keys.contains(id))
    {
        return Err(DomUpdateError::InvalidKeys);
    }
    Ok(())
}

// Atomic DOM moves preserve input state, but Chrome still adjusts document
// Selection ranges as though the moved node were removed. Keep endpoint
// objects/UTF-16 offsets and direction, rather than a live Range (which the
// browser adjusts too). Do not touch selection outside the reordered scope.
struct SelectionEndpoints {
    selection: web_sys::Selection,
    anchor: web_sys::Node,
    anchor_offset: u32,
    focus: web_sys::Node,
    focus_offset: u32,
}

impl SelectionEndpoints {
    fn capture(parent: &Element) -> Result<Option<Self>, DomUpdateError> {
        let Some(document) = parent.owner_document() else {
            return Ok(None);
        };
        let Some(selection) = document.get_selection().map_err(DomUpdateError::Dom)? else {
            return Ok(None);
        };
        let (Some(anchor), Some(focus)) = (selection.anchor_node(), selection.focus_node()) else {
            return Ok(None);
        };
        if !parent.contains(Some(&anchor)) && !parent.contains(Some(&focus)) {
            return Ok(None);
        }
        Ok(Some(Self {
            anchor_offset: selection.anchor_offset(),
            focus_offset: selection.focus_offset(),
            selection,
            anchor,
            focus,
        }))
    }

    fn restore(self) -> Result<(), DomUpdateError> {
        if self.selection.anchor_node().as_ref() != Some(&self.anchor)
            || self.selection.focus_node().as_ref() != Some(&self.focus)
            || self.selection.anchor_offset() != self.anchor_offset
            || self.selection.focus_offset() != self.focus_offset
        {
            self.selection
                .set_base_and_extent(
                    &self.anchor,
                    self.anchor_offset,
                    &self.focus,
                    self.focus_offset,
                )
                .map_err(DomUpdateError::Dom)?;
        }
        Ok(())
    }
}
