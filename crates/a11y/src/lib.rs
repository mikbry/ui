#![forbid(unsafe_code)]
//! # mikui-a11y — backend-neutral accessibility tree over `AppTree`
//!
//! Issue #68: once mkui renders custom UI through wgpu/vector/text instead
//! of DOM/native widgets, accessibility cannot be derived from the OS
//! widget tree the way a native toolkit gets it for free. This crate pairs
//! two substrates that already exist for other reasons:
//!
//! - [`mikui_runtime::semantics`] — role/accessible-name/description/
//!   disabled/action metadata from each node and its Field composition (no
//!   geometry).
//! - [`mikui_layout::LayoutResult`] — computed border-box rects, and (per
//!   ADR 0014) the omission of hidden/overlay subtrees from layout
//!   entirely.
//!
//! into one [`AccessTree`]: a flattened, `NodeId`-keyed list of
//! [`AccessNode`]s carrying role, name, description, disabled/focusable
//! state, actions, computed bounds, and a focus-traversal order — the
//! shape a web/wgpu/console adapter (ADR 0016) turns into real DOM
//! attributes, an `AccessKit`-style tree, or a textual affordance list.
//!
//! ## Dependency direction
//!
//! `mikui-runtime` → `mikui-layout` → `mikui-a11y`, the same one-way
//! shape `mikui-layout` itself sits in relative to `mikui-runtime` (ADR
//! 0014). This crate owns no renderer/device/surface type and no text
//! shaping — same "no renderer types" rule `mikui-layout`'s own crate docs
//! state (`grep -rn "wgpu::\|web_sys::\|crossterm::" crates/a11y/src` must
//! stay empty).
//!
//! ## What omission means here
//!
//! [`compute_accessibility_tree`] includes exactly the nodes
//! [`mikui_layout::LayoutResult::get`] has a rect for — nothing more,
//! nothing less. A node is missing from a `LayoutResult` for two reasons
//! (ADR 0014): it resolved `hidden` at the layout's viewport, or it sits
//! inside a subtree rooted at a `LeafMeasure::is_overlay` node (a tooltip/
//! floating menu). This crate does not distinguish the two — both are
//! "not part of the tree a focus/screen-reader sweep should see right
//! now", which satisfies this issue's "hidden nodes are omitted"
//! acceptance criterion. A subtree with `aria-hidden="true"` is left out
//! too, and the roles, names and states that components declare as element
//! attributes on menus, menu rows, tooltips, dialogs and headings are read
//! here.
//!
//! An overlay that the layout omits, or that its owner paints without a
//! node, is not seen by the walk. A host that knows the painted frame adds it
//! to the [`AccessTree`]: rows without a [`NodeId`] as parts addressed by
//! [`PartId`], with their bounds, and the relations between a trigger, its
//! popup, the highlighted row and a description, and the value of a control.
//! `mikui-graphics` does this for menus, Select, Combobox, tooltips, hover
//! cards and toasts, and describes the panels made of nodes (dialogs,
//! drawers, popovers, the mobile sidebar and navigation menus). See
//! `docs/architecture/0016-backend-neutral-accessibility-tree.md`.

use std::collections::{HashMap, HashSet};

use mikui_layout::{LayoutResult, Rect};
use mikui_runtime::{
    declared_access_semantics, explicit_accessible_name, table_caption_name, tree_access_semantics,
    AccessAction, AccessRole, AccessSemantics, AppTree, FieldSlot, IconLabel, Node, NodeId,
    NodeKind, TextVariant,
};

pub mod native;

/// Identity of an element that is painted but has no [`NodeId`], such as a
/// row of a popup drawn by its owner.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PartId {
    pub owner: NodeId,
    /// Chosen by the owner. It stays the same for the same row, scrolled or
    /// not, and must change when the row becomes a different one.
    pub key: u64,
}

/// One element of an [`AccessTree`]: a tree node, or a part of one.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum AccessTarget {
    Node(NodeId),
    Part(PartId),
}

impl AccessTarget {
    /// The node itself, or the node that owns the part.
    pub fn owner(self) -> NodeId {
        match self {
            Self::Node(id) => id,
            Self::Part(part) => part.owner,
        }
    }
}

impl From<NodeId> for AccessTarget {
    fn from(id: NodeId) -> Self {
        Self::Node(id)
    }
}

impl From<PartId> for AccessTarget {
    fn from(part: PartId) -> Self {
        Self::Part(part)
    }
}

#[derive(Debug)]
struct PartEntry {
    parent: Option<AccessTarget>,
    node: AccessNode,
}

/// Links between elements that the tree shape does not express.
#[derive(Debug, Default)]
struct Relations {
    controls: HashMap<AccessTarget, AccessTarget>,
    expanded: HashMap<AccessTarget, bool>,
    active: HashMap<AccessTarget, AccessTarget>,
    described_by: HashMap<AccessTarget, AccessTarget>,
    values: HashMap<AccessTarget, String>,
}

/// One node in the accessibility tree: [`mikui_runtime::semantics`]'s
/// role/name/action metadata, joined with its computed [`Rect`] and its
/// position in the tree's focus order.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessNode {
    pub id: NodeId,
    /// `None` for each top-level node in this projection. For a full tree
    /// these are the children of the synthetic app root, which has no entry.
    /// For [`compute_accessibility_subtree`] the selected panel is itself a
    /// top-level node, with no reference to its out-of-scope parent.
    pub parent: Option<NodeId>,
    /// Only children that themselves have an entry in this tree — a
    /// hidden/overlay-dropped child never appears here, so a consumer
    /// never needs to re-check visibility while walking `children`.
    pub children: Vec<NodeId>,
    pub role: AccessRole,
    pub name: Option<String>,
    pub description: Option<String>,
    pub disabled: bool,
    pub focusable: bool,
    /// `Some(n)` for the `n`-th focusable node in tree (pre-)order, `None`
    /// for a non-focusable node. Issue #68's "define focus traversal order
    /// for interactive nodes" — reading order is the only order this crate
    /// has any basis for; a tab-index-style override is not modeled today
    /// (no node carries one) and would be a `mikui-runtime` data addition,
    /// not a change to this derivation.
    pub focus_order: Option<u32>,
    pub actions: Vec<AccessAction>,
    pub bounds: Rect,
}

/// Associations scoped to a projected Field control or FieldSet. Every
/// referenced node is present in the same snapshot. A validation error
/// container follows any help text in `described_by`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldRelations<Id> {
    pub labelled_by: Option<Id>,
    pub described_by: Vec<Id>,
    pub invalid: bool,
    /// The control must be filled in. Independent of `invalid`.
    pub required: bool,
}

/// Exact numeric data supplied by the host alongside a human-readable description.
/// An absent value denotes an indeterminate range. The host owns normalization.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReadOnlyRange {
    pub min: f32,
    pub max: f32,
    pub value: Option<f32>,
}

/// Flattened, `NodeId`-keyed accessibility tree — the output of
/// [`compute_accessibility_tree`]. Mirrors [`mikui_layout::LayoutResult`]'s
/// own shape (a pre-order `Vec` for deterministic iteration, a map for
/// `get`) for the same reason: `NodeId` has no `Ord`, so there is no
/// sorted view to expose instead.
///
/// Besides tree nodes it can hold parts ([`PartId`]). A part takes its place
/// in preorder, [`Self::iter`], focus order and [`Self::retain`]. Its
/// [`AccessNode`] carries the owner in `id`, the nearest tree node above it
/// in `parent` and no `children`; [`Self::parent_of`] and
/// [`Self::children_of`] give the exact structure.
#[derive(Debug, Default)]
pub struct AccessTree {
    order: Vec<AccessTarget>,
    nodes: HashMap<NodeId, AccessNode>,
    parts: HashMap<PartId, PartEntry>,
    fields: HashMap<NodeId, FieldRelations<NodeId>>,
    ranges: HashMap<NodeId, ReadOnlyRange>,
    relations: Relations,
}

impl AccessTree {
    /// Label, description and validation references for a control or set.
    pub fn field_relations(&self, id: NodeId) -> Option<&FieldRelations<NodeId>> {
        self.fields.get(&id)
    }

    /// Read-only range, if supplied for this included node.
    pub fn range(&self, id: NodeId) -> Option<ReadOnlyRange> {
        self.ranges.get(&id).copied()
    }

    pub fn get(&self, id: NodeId) -> Option<&AccessNode> {
        self.nodes.get(&id)
    }

    /// Every included element, pre-order (a node always precedes its
    /// descendants; siblings keep their source order) — the same
    /// traversal [`mikui_layout::LayoutResult::iter`] documents, and the
    /// order [`AccessNode::focus_order`] is numbered against until
    /// [`Self::set_focus_order`] replaces it.
    pub fn iter(&self) -> impl Iterator<Item = &AccessNode> + '_ {
        self.targets().map(|(_, node)| node)
    }

    /// [`Self::iter`], with the identity of each element.
    pub fn targets(&self) -> impl Iterator<Item = (AccessTarget, &AccessNode)> + '_ {
        self.order.iter().map(move |&target| {
            let node = self.node(target).expect("preorder element");
            (target, node)
        })
    }

    pub fn node(&self, target: AccessTarget) -> Option<&AccessNode> {
        match target {
            AccessTarget::Node(id) => self.nodes.get(&id),
            AccessTarget::Part(id) => self.parts.get(&id).map(|part| &part.node),
        }
    }

    /// The element directly above, or `None` at the top.
    pub fn parent_of(&self, target: AccessTarget) -> Option<AccessTarget> {
        match target {
            AccessTarget::Node(id) => self.nodes.get(&id)?.parent.map(AccessTarget::Node),
            AccessTarget::Part(id) => self.parts.get(&id)?.parent,
        }
    }

    /// The elements directly below, in preorder.
    pub fn children_of(&self, target: AccessTarget) -> Vec<AccessTarget> {
        self.order
            .iter()
            .copied()
            .filter(|&child| self.parent_of(child) == Some(target))
            .collect()
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Add a part as the last child of `parent`, or as a top-level element.
    /// Returns false, leaving the tree unchanged, if the identity is taken or
    /// the parent is absent.
    pub fn add_part(
        &mut self,
        id: PartId,
        parent: Option<AccessTarget>,
        semantics: AccessSemantics,
        bounds: Rect,
    ) -> bool {
        if self.parts.contains_key(&id) || parent.is_some_and(|p| self.node(p).is_none()) {
            return false;
        }
        let mut node_parent = parent;
        while let Some(AccessTarget::Part(part)) = node_parent {
            node_parent = self.parts[&part].parent;
        }
        let at = match parent {
            None => self.order.len(),
            Some(parent) => {
                let start = self.order.iter().position(|&t| t == parent).unwrap();
                let below = self.order[start + 1..]
                    .iter()
                    .take_while(|&&target| self.descends(target, parent))
                    .count();
                start + 1 + below
            }
        };
        self.order.insert(at, AccessTarget::Part(id));
        self.parts.insert(
            id,
            PartEntry {
                parent,
                node: AccessNode {
                    id: id.owner,
                    parent: node_parent.map(AccessTarget::owner),
                    children: Vec::new(),
                    role: semantics.role,
                    name: semantics.name,
                    description: semantics.description,
                    disabled: semantics.disabled,
                    focusable: semantics.focusable,
                    focus_order: None,
                    actions: semantics.actions,
                    bounds,
                },
            },
        );
        true
    }

    fn descends(&self, target: AccessTarget, ancestor: AccessTarget) -> bool {
        std::iter::successors(self.parent_of(target), |&t| self.parent_of(t)).any(|t| t == ancestor)
    }

    fn node_mut(&mut self, target: AccessTarget) -> Option<&mut AccessNode> {
        match target {
            AccessTarget::Node(id) => self.nodes.get_mut(&id),
            AccessTarget::Part(id) => self.parts.get_mut(&id).map(|part| &mut part.node),
        }
    }

    /// Change what an element says about itself. Its place in the tree and in
    /// the focus order stays. Returns false for an absent element.
    pub fn amend(
        &mut self,
        target: AccessTarget,
        change: impl FnOnce(&mut AccessSemantics),
    ) -> bool {
        let Some(node) = self.node_mut(target) else {
            return false;
        };
        let mut semantics = AccessSemantics {
            role: node.role,
            name: node.name.take(),
            description: node.description.take(),
            disabled: node.disabled,
            focusable: node.focusable,
            actions: std::mem::take(&mut node.actions),
        };
        change(&mut semantics);
        node.role = semantics.role;
        node.name = semantics.name;
        node.description = semantics.description;
        node.disabled = semantics.disabled;
        node.focusable = semantics.focusable;
        node.actions = semantics.actions;
        true
    }

    /// Replace an element's bounds, for example with its painted rectangle.
    pub fn set_bounds(&mut self, target: AccessTarget, bounds: Rect) {
        if let Some(node) = self.node_mut(target) {
            node.bounds = bounds;
        }
    }

    /// Number the focus order as the host traverses it. Elements not listed
    /// lose their position; absent ones are skipped.
    pub fn set_focus_order(&mut self, order: impl IntoIterator<Item = AccessTarget>) {
        for node in self.nodes.values_mut() {
            node.focus_order = None;
        }
        for part in self.parts.values_mut() {
            part.node.focus_order = None;
        }
        let mut next = 0;
        for target in order {
            if let Some(node) = self.node_mut(target) {
                if node.focus_order.is_none() {
                    node.focus_order = Some(next);
                    next += 1;
                }
            }
        }
    }

    /// The popup a trigger currently shows.
    pub fn controls(&self, trigger: AccessTarget) -> Option<AccessTarget> {
        self.relations.controls.get(&trigger).copied()
    }

    /// Whether a popup trigger is open. `None` for any other element.
    pub fn expanded(&self, trigger: AccessTarget) -> Option<bool> {
        self.relations.expanded.get(&trigger).copied()
    }

    /// The highlighted item of a popup, or of its trigger.
    pub fn active(&self, owner: AccessTarget) -> Option<AccessTarget> {
        self.relations.active.get(&owner).copied()
    }

    /// The element that describes a control, such as its tooltip.
    pub fn described_by(&self, control: AccessTarget) -> Option<AccessTarget> {
        self.relations.described_by.get(&control).copied()
    }

    /// The text an editable element currently holds, where its owner says so.
    pub fn value(&self, target: AccessTarget) -> Option<&str> {
        self.relations.values.get(&target).map(String::as_str)
    }

    pub fn set_value(&mut self, target: AccessTarget, value: impl Into<String>) {
        if self.node(target).is_some() {
            self.relations.values.insert(target, value.into());
        }
    }

    /// Relate a trigger to its open popup. Both must be present.
    pub fn set_controls(&mut self, trigger: AccessTarget, popup: AccessTarget) {
        if self.node(trigger).is_some() && self.node(popup).is_some() {
            self.relations.controls.insert(trigger, popup);
        }
    }

    pub fn set_expanded(&mut self, trigger: AccessTarget, expanded: bool) {
        if self.node(trigger).is_some() {
            self.relations.expanded.insert(trigger, expanded);
        }
    }

    pub fn set_active(&mut self, owner: AccessTarget, item: AccessTarget) {
        if self.node(owner).is_some() && self.node(item).is_some() {
            self.relations.active.insert(owner, item);
        }
    }

    pub fn set_described_by(&mut self, control: AccessTarget, description: AccessTarget) {
        if self.node(control).is_some() && self.node(description).is_some() {
            self.relations.described_by.insert(control, description);
        }
    }

    /// Restrict a snapshot to nodes exposed by a renderer before allocating
    /// native IDs. Overflowing children can remain visible when their parent
    /// is clipped. Lift them to the nearest retained ancestor in source order.
    /// A part is asked about too, and is dropped with its owner node, wherever
    /// it hangs. `include` runs once per element, in preorder.
    pub fn retain(&mut self, mut include: impl FnMut(&AccessNode) -> bool) {
        self.retain_targets(|_, node| include(node));
    }

    /// [`Self::retain`], with the identity of each element.
    pub fn retain_targets(&mut self, include: impl FnMut(AccessTarget, &AccessNode) -> bool) {
        self.retain_where(true, include);
    }

    /// [`Self::retain_targets`], asking about each element by itself: a part
    /// stays when its owner node is dropped, for a host that publishes what a
    /// node paints and not the node.
    pub fn retain_elements(&mut self, include: impl FnMut(AccessTarget, &AccessNode) -> bool) {
        self.retain_where(false, include);
    }

    fn retain_where(
        &mut self,
        parts_follow_owner: bool,
        mut include: impl FnMut(AccessTarget, &AccessNode) -> bool,
    ) {
        let order = std::mem::take(&mut self.order);
        // Every verdict comes first: a part may hang before its owner.
        let verdicts: Vec<_> = order
            .iter()
            .map(|&target| include(target, self.node(target).expect("preorder element")))
            .collect();
        let dropped: HashSet<_> = order
            .iter()
            .zip(&verdicts)
            .filter_map(|(&target, &kept)| match target {
                AccessTarget::Node(id) if !kept => Some(id),
                _ => None,
            })
            .collect();
        let mut parents = HashMap::<AccessTarget, Option<AccessTarget>>::new();
        for (target, kept) in order.into_iter().zip(verdicts) {
            let parent = self.parent_of(target).and_then(|id| parents[&id]);
            // A part may belong to a node that was never in the tree.
            let owner_dropped = parts_follow_owner
                && matches!(target, AccessTarget::Part(part) if dropped.contains(&part.owner));
            if owner_dropped || !kept {
                parents.insert(target, parent);
                match target {
                    AccessTarget::Node(id) => {
                        self.nodes.remove(&id);
                        self.ranges.remove(&id);
                    }
                    AccessTarget::Part(id) => {
                        self.parts.remove(&id);
                    }
                }
                continue;
            }
            parents.insert(target, Some(target));
            self.order.push(target);
            match target {
                AccessTarget::Node(id) => {
                    let node = self.nodes.get_mut(&id).unwrap();
                    node.parent = parent.map(AccessTarget::owner);
                    node.children.clear();
                    if let Some(AccessTarget::Node(parent)) = parent {
                        self.nodes.get_mut(&parent).unwrap().children.push(id);
                    }
                }
                AccessTarget::Part(id) => {
                    let part = self.parts.get_mut(&id).unwrap();
                    part.parent = parent;
                }
            }
        }
        // Parts keep the nearest remaining tree node as `AccessNode::parent`.
        let above: Vec<_> = self
            .parts
            .keys()
            .map(|&id| {
                let mut parent = self.parts[&id].parent;
                while let Some(AccessTarget::Part(part)) = parent {
                    parent = self.parts[&part].parent;
                }
                (id, parent.map(AccessTarget::owner))
            })
            .collect();
        for (id, parent) in above {
            self.parts.get_mut(&id).unwrap().node.parent = parent;
        }
        // Close the gaps in the focus order, keeping its sequence.
        let mut ranked: Vec<_> = self
            .targets()
            .filter_map(|(target, node)| Some((node.focus_order?, target)))
            .collect();
        ranked.sort_by_key(|&(rank, _)| rank);
        for (rank, (_, target)) in (0..).zip(ranked) {
            self.node_mut(target).unwrap().focus_order = Some(rank);
        }
        self.fields.retain(|owner, field| {
            field.labelled_by = field.labelled_by.filter(|id| self.nodes.contains_key(id));
            field.described_by.retain(|id| self.nodes.contains_key(id));
            self.nodes.contains_key(owner)
        });
        let present: std::collections::HashSet<_> = self.order.iter().copied().collect();
        let relations = &mut self.relations;
        relations.expanded.retain(|id, _| present.contains(id));
        relations.values.retain(|id, _| present.contains(id));
        for links in [
            &mut relations.controls,
            &mut relations.active,
            &mut relations.described_by,
        ] {
            links.retain(|from, to| present.contains(from) && present.contains(to));
        }
    }
}

/// Build the accessibility tree for `tree`, using `layout`'s already-
/// computed rects for bounds and for which nodes are even present (see
/// this crate's module docs on omission). `layout` must have been computed
/// from this same `tree` — a `layout` from an unrelated tree simply yields
/// an empty (or nonsensical) result, same contract
/// [`mikui_layout::LayoutResult::get`] already has with a foreign `NodeId`.
pub fn compute_accessibility_tree(tree: &AppTree, layout: &LayoutResult) -> AccessTree {
    compute_accessibility_subtree(tree, layout, tree.root())
}

/// Project only the subtree rooted at `root`, including that node unless it is
/// the synthetic app root. Modal hosts use this to scope label associations
/// and focus order to the active panel, even when the background has layout.
pub fn compute_accessibility_subtree(
    tree: &AppTree,
    layout: &LayoutResult,
    root: NodeId,
) -> AccessTree {
    compute_accessibility_subtree_with(tree, layout, root, |_, _| None)
}

/// Let a host refine runtime hints and supply exact ranges during the same
/// walk, before computing focus order and associating labels. The callback
/// runs once per included node and never for the synthetic root.
pub fn compute_accessibility_subtree_with(
    tree: &AppTree,
    layout: &LayoutResult,
    root: NodeId,
    mut refine: impl FnMut(&Node, &mut AccessSemantics) -> Option<ReadOnlyRange>,
) -> AccessTree {
    let mut out = AccessTree::default();
    let mut focus_counter: u32 = 0;
    // Walk from the root through `children`, the same traversal
    // `mikui_runtime::snapshot` and `mikui_layout::compute_layout` use —
    // never the arena's own slot order, which free-list reuse can
    // reshuffle after a remove (#83).
    let mut visit_root = |id| {
        visit(
            tree,
            layout,
            id,
            None,
            &mut out,
            &mut focus_counter,
            &mut refine,
        );
    };
    if root != tree.root() {
        visit_root(root);
    } else if let Some(root_node) = tree.get(root) {
        // The synthetic root has no entry. Its children have no parent here.
        for &child in &root_node.children {
            visit_root(child);
        }
    }
    associate_labels(tree, &mut out);
    out
}

fn associate_labels(tree: &AppTree, access: &mut AccessTree) {
    // Resolve only included labels, in document order, regardless of which
    // sibling came first. Rebuild names each walk so hidden labels disappear.
    let mut labels = HashMap::<&str, String>::new();
    for &target in &access.order {
        let id = target.owner();
        let Some(NodeKind::Text(text)) = tree.get(id).map(|node| &node.kind) else {
            continue;
        };
        if text.variant == TextVariant::Label && !text.content.trim().is_empty() {
            if let Some(token) = text.for_id.as_deref().filter(|s| !s.is_empty()) {
                labels
                    .entry(token)
                    .and_modify(|name| name.push(' '))
                    .or_default()
                    .push_str(text.content.trim());
            }
        }
    }
    if labels.is_empty() {
        return;
    }
    for node in access.nodes.values_mut() {
        if explicit_accessible_name(tree, node.id).is_some() {
            continue;
        }
        let token = match (node.role, tree.get(node.id).map(|node| &node.kind)) {
            (AccessRole::Checkbox(_), Some(NodeKind::Custom { props, .. }))
                if node.name.is_none() =>
            {
                props["id"].as_str()
            }
            (AccessRole::ComboBox | AccessRole::Textarea, Some(NodeKind::Custom { props, .. })) => {
                props["id"].as_str()
            }
            // A real label takes precedence over the placeholder fallback.
            (AccessRole::TextField, Some(NodeKind::TextField(field))) => field.id.as_deref(),
            _ => continue,
        };
        if let Some(name) = token.and_then(|token| labels.get(token)) {
            node.name = Some(name.clone());
        }
    }
}

/// Resolve only parts included in this projection. A set's legend names
/// the group, while help and errors describe its individual controls.
fn associate_field_parts(tree: &AppTree, out: &mut AccessTree, root: NodeId) {
    let mut label = None;
    let mut control = None;
    let mut described_by = Vec::new();
    let mut description = Vec::new();
    let children = &out.nodes[&root].children;
    let content = children
        .iter()
        .find(|&&id| tree.field_slot(id) == Some(FieldSlot::Content));
    let parts = children
        .iter()
        .chain(content.into_iter().flat_map(|id| &out.nodes[id].children));
    for &id in parts {
        let part = &out.nodes[&id];
        match tree.field_slot(id) {
            Some(FieldSlot::Legend { .. } | FieldSlot::Label) => label = Some(id),
            Some(FieldSlot::Control) => control = Some(id),
            // A Select's trigger is inside the wrapper that holds its list.
            None => {
                let trigger = part.children.iter().copied().find(|&id| {
                    tree.field_slot(id) == Some(FieldSlot::Control)
                        && matches!(tree.get(id).map(|node| &node.kind),
                            Some(NodeKind::Custom { type_name, .. }) if type_name == "select")
                });
                // A Slider's first thumb is inside its root and control.
                let below = |id| tree.get(id).into_iter().flat_map(|node| &node.children);
                let thumb = below(id).flat_map(|&id| below(id)).copied().find(|id| {
                    tree.field_slot(*id) == Some(FieldSlot::Control) && out.nodes.contains_key(id)
                });
                control = trigger.or(thumb).or(control);
            }
            Some(FieldSlot::Description) => {
                described_by.push(id);
                description.extend(part.name.as_deref());
            }
            Some(FieldSlot::Error) => {
                described_by.push(id);
                let messages = match part.children.as_slice() {
                    [list] if tree.field_slot(*list) == Some(FieldSlot::ErrorList) => {
                        &out.nodes[list].children
                    }
                    _ => &part.children,
                };
                description.extend(
                    messages
                        .iter()
                        .filter_map(|msg| out.nodes[msg].name.as_deref()),
                );
            }
            _ => {}
        }
    }
    let text = description.join(" ");
    let name = label.and_then(|id| out.nodes[&id].name.clone());
    out.nodes.get_mut(&root).unwrap().name = name.clone();
    let target = control.unwrap_or(root);
    let node = out.nodes.get_mut(&target).unwrap();
    if name.is_some() && explicit_accessible_name(tree, target).is_none() {
        node.name = name;
    }
    if !text.is_empty() {
        node.description = Some(text);
    }
    let invalid = match &tree.get(target).unwrap().kind {
        NodeKind::TextField(input) => input.invalid,
        NodeKind::Custom { props, .. } => props["invalid"] == true,
        _ => tree
            .presentation::<mikui_runtime::view_geometry::ElementAttributes>(target)
            .is_some_and(|attributes| {
                attributes
                    .0
                    .iter()
                    .any(|(name, value)| *name == "aria-invalid" && value == "true")
            }),
    };
    out.fields.insert(
        target,
        FieldRelations {
            labelled_by: label,
            described_by,
            invalid,
            required: matches!(
                tree.field_slot(root),
                Some(FieldSlot::Field { required: true, .. })
            ),
        },
    );
}

/// Whether `node` is an `Icon` element its author marked decorative. The
/// platform accessibility bridges in `mikui-graphics` call this too, so the
/// rule has one definition.
pub fn is_decorative_icon(node: &Node) -> bool {
    matches!(
        &node.kind,
        NodeKind::Icon(icon) if icon.label == IconLabel::Decorative
    )
}

fn is_caption_of_text(tree: &AppTree, id: NodeId) -> bool {
    fn only_text(tree: &AppTree, id: NodeId) -> bool {
        let Some(node) = tree.get(id) else {
            return false;
        };
        let semantics = tree_access_semantics(tree, node);
        // What is left out of the tree anyway holds nothing to keep.
        let Some(semantics) = declared_access_semantics(tree, node, semantics) else {
            return true;
        };
        !semantics.focusable
            && matches!(semantics.role, AccessRole::StaticText | AccessRole::Generic)
            && !matches!(node.kind, NodeKind::Custom { .. })
            && node.children.iter().all(|&child| only_text(tree, child))
    }
    tree.get(id)
        .is_some_and(|node| matches!(node.kind, NodeKind::TableCaption(_)))
        && only_text(tree, id)
}

/// Visit `id` and its descendants, pre-order. Returns `true` if `id` got
/// an entry (i.e. the caller should list it as one of its own `children`).
fn visit(
    tree: &AppTree,
    layout: &LayoutResult,
    id: NodeId,
    parent: Option<NodeId>,
    out: &mut AccessTree,
    focus_counter: &mut u32,
    refine: &mut impl FnMut(&Node, &mut AccessSemantics) -> Option<ReadOnlyRange>,
) -> bool {
    let Some(bounds) = layout.get(id) else {
        // Hidden or inside a dropped overlay subtree (ADR 0014) — omit
        // this node and never recurse into its children either: layout
        // already decided nothing in this subtree is part of the tree.
        return false;
    };
    let Some(node) = tree.get(id) else {
        return false;
    };
    // A decorative icon (#1199) is purely visual: omit it, like a hidden
    // node, so it takes no entry, no focus slot and no parent `children` slot.
    if is_decorative_icon(node) {
        return false;
    }
    let Some(mut semantics) =
        declared_access_semantics(tree, node, tree_access_semantics(tree, node))
    else {
        return false;
    };
    // Layout knows what is hidden at this viewport, which the tree alone does not.
    let mut caption_names = false;
    if matches!(node.kind, NodeKind::Table(_)) && explicit_accessible_name(tree, id).is_none() {
        semantics.name = table_caption_name(tree, id, |id| layout.get(id).is_some());
        caption_names = semantics.name.is_some();
    }
    if let Some(range) = refine(node, &mut semantics) {
        out.ranges.insert(id, range);
    }
    let focus_order = if semantics.focusable {
        let order = *focus_counter;
        *focus_counter += 1;
        Some(order)
    } else {
        None
    };

    out.order.push(AccessTarget::Node(id));
    // A menu row or a tab is one element: its label and marks are its name and
    // state.
    let row = matches!(
        semantics.role,
        AccessRole::MenuItem
            | AccessRole::MenuItemCheckbox(_)
            | AccessRole::MenuItemRadio(_)
            | AccessRole::Tab(_)
    );
    out.nodes.insert(
        id,
        AccessNode {
            id,
            parent,
            children: Vec::new(),
            role: semantics.role,
            name: semantics.name,
            description: semantics.description,
            disabled: semantics.disabled,
            focusable: semantics.focusable,
            focus_order,
            actions: semantics.actions,
            bounds,
        },
    );

    let mut children = Vec::new();
    for &child in &node.children {
        // A further menu inside the row stays.
        if row
            && !tree.get(child).is_some_and(|child| {
                declared_access_semantics(tree, child, AccessSemantics::default())
                    .is_some_and(|s| s.role == AccessRole::Menu)
            })
        {
            continue;
        }
        // The table's name already says a caption of text alone.
        if caption_names && is_caption_of_text(tree, child) {
            continue;
        }
        if visit(tree, layout, child, Some(id), out, focus_counter, refine) {
            children.push(child);
        }
    }
    out.nodes
        .get_mut(&id)
        .expect("just inserted above")
        .children = children;
    if matches!(
        tree.field_slot(node.id),
        Some(FieldSlot::Set { .. } | FieldSlot::Field { .. })
    ) {
        associate_field_parts(tree, out, id);
    }
    true
}

/// The web adapter proof the issue's "beyond the first adapter proof" line
/// scopes in — `mikui-web` (#605's DOM half) sets these as real HTML
/// attributes via [`aria_attributes_for_semantics`]; an `AccessKit` tree
/// and console affordances remain follow-up work (#605's wgpu/native
/// attachment; [`native`] supplies the dependency-free projection seam).
/// Maps an [`AccessNode`] to the ARIA attribute
/// values `mikui-web` sets on the element it renders; this crate stays
/// DOM-free (no `web_sys`), so it returns plain data rather than touching
/// any element itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AriaAttributes {
    /// The `role="..."` value, or `None` when the node's role needs none
    /// (today: only [`AccessRole::StaticText`] — see the match in
    /// [`aria_attributes`]/[`aria_attributes_for_semantics`]). This crate
    /// has no view into which HTML tag a caller ends up using, so it
    /// always returns the role its own derivation settles on; a caller
    /// whose native element already implies that role (`mikui-web`'s real
    /// `<button>`/`<input>`/`<img>`) ends up with a harmless, spec-legal
    /// redundant attribute rather than a suppressed one.
    pub role: Option<&'static str>,
    /// `aria-label`. `None` whenever `role` is `generic` (explicit or
    /// implicit, i.e. no `role` attribute at all) even if the node has a
    /// name — ARIA 1.2 prohibits naming the `generic` role
    /// (<https://www.w3.org/TR/wai-aria-1.2/#generic>), so
    /// [`aria_attributes`] never emits one there regardless of what
    /// [`AccessNode::name`] carries.
    ///
    /// For an [`AccessRole::TextField`] node, this uses included labels
    /// with a matching ID, falling back to the field's `placeholder`, but
    /// `mikui-web` deliberately does *not* set it as a real `aria-label`
    /// attribute on the `<input>` it renders (#605 review, fourth
    /// round) — HTML-AAM's own accessible-name computation already
    /// falls back to the native `placeholder` attribute below any real
    /// label, live and dynamically, which a static `aria-label` set at
    /// render time can't be made to do. A future non-DOM adapter (e.g.
    /// `AccessKit`) has no such native fallback to lean on, so this
    /// field keeps carrying the value for that case.
    pub label: Option<String>,
    /// `aria-disabled`. Only emitted when the node is actually marked
    /// disabled — an absent attribute and `aria-disabled="false"` are
    /// equivalent to assistive tech, so this stays `None` instead of
    /// always-present noise.
    pub disabled: Option<bool>,
    /// `tabindex`. `Some(0)` for a focusable node (document tab order);
    /// `Some(-1)` for a non-focusable one. This is always present, never
    /// omitted: a merely-absent `tabindex` does nothing to a native
    /// element the HTML spec already puts in the default tab order
    /// (`<button>`, `<input>`, …), so a handlerless `Button` would stay a
    /// real Tab stop in `mikui-web` despite being excluded from this
    /// crate's own focus order — `tabindex="-1"` is the only attribute
    /// value that actually removes an element from sequential keyboard
    /// navigation
    /// (<https://html.spec.whatwg.org/multipage/interaction.html#the-tabindex-attribute>).
    pub tabindex: Option<i32>,
}

impl AriaAttributes {
    /// `(attribute-name, value)` pairs ready to set on an element, in a
    /// fixed order. Only attributes that actually apply are present.
    /// For headings use [Self::attribute_pairs_for_role] to include the level.
    pub fn attribute_pairs(&self) -> Vec<(&'static str, String)> {
        self.pairs(None)
    }

    /// Include the outline level carried by the source [AccessRole::Heading].
    /// Use the role from the same access node or semantics as these attributes.
    pub fn attribute_pairs_for_role(&self, role: AccessRole) -> Vec<(&'static str, String)> {
        self.pairs(match (self.role, role) {
            (Some("heading"), AccessRole::Heading(level)) => Some(level),
            _ => None,
        })
    }

    fn pairs(&self, level: Option<u8>) -> Vec<(&'static str, String)> {
        let mut pairs = Vec::new();
        if let Some(role) = self.role {
            pairs.push(("role", role.to_string()));
        }
        if let Some(level) = level {
            pairs.push(("aria-level", level.to_string()));
        }
        if let Some(label) = &self.label {
            pairs.push(("aria-label", label.clone()));
        }
        if let Some(disabled) = self.disabled {
            pairs.push(("aria-disabled", disabled.to_string()));
        }
        if let Some(tabindex) = self.tabindex {
            pairs.push(("tabindex", tabindex.to_string()));
        }
        pairs
    }
}

/// Derive the ARIA attributes `mikui-web` (or any DOM-based adapter) would
/// set for `node`. Pure function of [`AccessNode`] — no DOM access, so it
/// is exercised directly by this crate's own tests rather than requiring
/// `mikui-web`/`web_sys`.
pub fn aria_attributes(node: &AccessNode) -> AriaAttributes {
    resolve_aria_attributes(
        node.role,
        node.name.as_deref(),
        node.disabled,
        node.focusable,
    )
}

/// The same derivation as [`aria_attributes`], for a caller that only has
/// [`AccessSemantics`] — role/name/disabled/focusable, no computed
/// bounds — rather than a full tree-backed [`AccessNode`].
///
/// `mikui-web`'s DOM render path (#605) is exactly this caller: it lays
/// elements out through the browser's own CSS (ADR 0013) and never runs
/// [`mikui_layout::compute_layout`], so it has no [`LayoutResult`] to
/// build an [`AccessTree`] from — but it already calls
/// [`mikui_runtime::access_semantics`] per node to render it, and can pass
/// that straight through here. Both functions share every rule; the only
/// difference is what the caller already has in hand.
pub fn aria_attributes_for_semantics(semantics: &AccessSemantics) -> AriaAttributes {
    resolve_aria_attributes(
        semantics.role,
        semantics.name.as_deref(),
        semantics.disabled,
        semantics.focusable,
    )
}

fn resolve_aria_attributes(
    role: AccessRole,
    name: Option<&str>,
    disabled: bool,
    focusable: bool,
) -> AriaAttributes {
    let aria_role = match role {
        AccessRole::Window => Some("document"),
        AccessRole::Generic => Some("generic"),
        AccessRole::Group => Some("group"),
        // ARIA 1.2's `region` landmark role requires an accessible name
        // (https://www.w3.org/TR/wai-aria-1.2/#region) — an unnamed
        // landmark is invalid, not merely unlabeled. Built-in
        // `ScrollArea` without a `label` has no name, so it gets the
        // non-landmark `group` role (naming optional there); only a
        // named one is a `region`.
        AccessRole::ScrollView => {
            if name.is_some() {
                Some("region")
            } else {
                Some("group")
            }
        }
        // Plain static text needs no role at all — a `<div>` with text
        // content is already exposed as text to assistive tech; an
        // explicit `role="text"` is non-standard ARIA.
        AccessRole::StaticText => None,
        AccessRole::Heading(_) => Some("heading"),
        AccessRole::Status => Some("status"),
        AccessRole::Button => Some("button"),
        AccessRole::Checkbox(_) => Some("checkbox"),
        AccessRole::ToggleButton(_) => Some("button"),
        AccessRole::Radio(_) => Some("radio"),
        AccessRole::ProgressBar => Some("progressbar"),
        AccessRole::Slider => Some("slider"),
        AccessRole::Navigation => Some("navigation"),
        AccessRole::Link => Some("link"),
        AccessRole::TextField | AccessRole::Textarea => Some("textbox"),
        AccessRole::ComboBox => Some("combobox"),
        AccessRole::RadioGroup => Some("radiogroup"),
        AccessRole::Image => Some("img"),
        // #274: a `Table`'s own ARIA table model — `table`/`rowgroup`/
        // `row`/`columnheader`/`rowheader`/`cell`, mirroring
        // `AccessRole::Table`'s own doc comment on each variant.
        AccessRole::Menu => Some("menu"),
        AccessRole::MenuBar => Some("menubar"),
        AccessRole::MenuItem => Some("menuitem"),
        AccessRole::MenuItemCheckbox(_) => Some("menuitemcheckbox"),
        AccessRole::MenuItemRadio(_) => Some("menuitemradio"),
        AccessRole::ListBox => Some("listbox"),
        AccessRole::ListBoxOption(_) => Some("option"),
        AccessRole::TabList => Some("tablist"),
        AccessRole::Tab(_) => Some("tab"),
        AccessRole::TabPanel => Some("tabpanel"),
        AccessRole::Tooltip => Some("tooltip"),
        AccessRole::Dialog => Some("dialog"),
        AccessRole::AlertDialog => Some("alertdialog"),
        AccessRole::Alert => Some("alert"),
        AccessRole::Table => Some("table"),
        AccessRole::RowGroup => Some("rowgroup"),
        AccessRole::Row => Some("row"),
        AccessRole::ColumnHeader => Some("columnheader"),
        // Review round 2: `RowHeader` is a distinct ARIA role from
        // `ColumnHeader` — before this, `AccessRole` had no row-header
        // variant at all, so a row header fell through to `ColumnHeader`.
        AccessRole::RowHeader => Some("rowheader"),
        AccessRole::Cell => Some("cell"),
        // `AccessRole` is `#[non_exhaustive]` (future roles land without a
        // breaking change) — fall back to the same "no special treatment"
        // role `AccessRole::Generic` itself maps to, rather than a panic.
        _ => Some("generic"),
    };
    // ARIA 1.2 prohibits naming the `generic` role
    // (https://www.w3.org/TR/wai-aria-1.2/#generic) — "Setting the
    // accessible name on an element with the generic role negatively
    // impacts users". This applies whether the role is explicit
    // (`AccessRole::Generic`) or implicit (`role == None`: `StaticText`'s
    // bare `<div>` has no semantics of its own either), so gate on the
    // *resolved* ARIA role string, not on `role` directly — every other
    // role in this match either requires or permits a name.
    let name_prohibited = matches!(aria_role, None | Some("generic"));
    AriaAttributes {
        role: aria_role,
        label: if name_prohibited {
            None
        } else {
            name.map(str::to_string)
        },
        disabled: if disabled { Some(true) } else { None },
        tabindex: Some(if focusable { 0 } else { -1 }),
    }
}

#[cfg(test)]
mod tests {
    use mikui_layout::{compute_layout, Size};
    use mikui_runtime::{ButtonVariant, ResolvedStyle, TextVariant};

    use super::*;

    /// Deterministic fake measurer, same shape as `mikui-layout`'s own
    /// test fixture — exact-pixel assertions here must not depend on real
    /// glyph metrics.
    struct FakeMeasure;

    impl mikui_layout::LeafMeasure for FakeMeasure {
        fn measure_text(
            &self,
            content: &str,
            _variant: TextVariant,
            _style: &ResolvedStyle,
            _max_width_px: Option<f32>,
        ) -> mikui_layout::Measured {
            mikui_layout::Measured::new(content.chars().count() as f32 * 8.0, 20.0)
        }

        fn measure_button(
            &self,
            label: &str,
            _variant: ButtonVariant,
            _style: &ResolvedStyle,
            _max_width_px: Option<f32>,
        ) -> mikui_layout::Measured {
            mikui_layout::Measured::new(label.chars().count() as f32 * 8.0 + 32.0, 36.0)
        }

        fn measure_text_field(
            &self,
            value: &str,
            placeholder: &str,
            _style: &ResolvedStyle,
            max_width_px: Option<f32>,
        ) -> mikui_layout::Measured {
            let natural = value.len().max(placeholder.len()) as f32 * 8.0;
            mikui_layout::Measured::new(max_width_px.unwrap_or(natural), 28.0)
        }

        fn is_overlay(&self, type_name: &str, _props: &serde_json::Value) -> bool {
            type_name == "projection_test_overlay"
        }
    }

    /// Check the adapter-facing graph against an explicit source-order oracle.
    /// This also catches dangling or stale child IDs and synthetic-root leakage.
    fn assert_projection(access: &AccessTree, expected: &[(NodeId, Option<NodeId>, &[NodeId])]) {
        assert_eq!(access.len(), expected.len());
        assert_eq!(access.is_empty(), expected.is_empty());
        assert_eq!(
            access.iter().map(|node| node.id).collect::<Vec<_>>(),
            expected.iter().map(|(id, _, _)| *id).collect::<Vec<_>>()
        );
        for (id, parent, children) in expected {
            let node = access.get(*id).expect("canonical ID must resolve");
            assert_eq!(node.id, *id);
            assert_eq!(node.parent, *parent);
            assert_eq!(node.children, *children);
            for child in &node.children {
                assert_eq!(access.get(*child).unwrap().parent, Some(*id));
            }
        }
    }

    /// A host that maps what a node paints and not the node keeps its parts.
    #[test]
    fn retain_elements_keeps_the_parts_of_a_dropped_owner_and_prunes_links() {
        let mut tree = AppTree::new();
        let outer = tree.push_view(tree.root(), "flex flex-col").unwrap();
        let owner = tree.push_view(outer, "h-8").unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let part = AccessTarget::Part(PartId { owner, key: 1 });
        let build = || {
            let mut access = compute_accessibility_tree(&tree, &layout);
            let bounds = access.get(owner).unwrap().bounds;
            let semantics = AccessSemantics {
                role: AccessRole::Status,
                name: None,
                description: None,
                disabled: false,
                focusable: false,
                actions: Vec::new(),
            };
            let id = PartId { owner, key: 1 };
            assert!(access.add_part(id, Some(owner.into()), semantics, bounds));
            access.set_controls(owner.into(), part);
            access.set_controls(outer.into(), part);
            access
        };
        let keep = |target: AccessTarget, _: &AccessNode| target != owner.into();

        let mut follows = build();
        follows.retain_targets(keep);
        assert!(follows.node(part).is_none());
        assert_eq!(follows.controls(outer.into()), None);

        let mut stays = build();
        stays.retain_elements(keep);
        assert_eq!(stays.parent_of(part), Some(outer.into()));
        assert_eq!(stays.node(part).unwrap().parent, Some(outer));
        assert_eq!(stays.controls(outer.into()), Some(part));
        assert_eq!(stays.controls(owner.into()), None);
    }

    #[test]
    fn field_relations_report_required_independently_of_invalid() {
        let relations = |required: bool, invalid: bool| {
            let mut tree = AppTree::new();
            let root = tree.root();
            let field = tree.push_view(root, "flex flex-col").unwrap();
            tree.set_field_slot(
                field,
                FieldSlot::Field {
                    orientation: mikui_runtime::FieldOrientation::Vertical,
                    automatic_id: false,
                    disabled: false,
                    invalid,
                    declared_invalid: invalid,
                    required,
                },
            );
            let label = tree
                .push_text(field, "Email", TextVariant::Label, "")
                .unwrap();
            tree.set_field_slot(label, FieldSlot::Label);
            let control = tree
                .push_text_field(field, "", "", "", false, invalid, None)
                .unwrap();
            tree.set_field_slot(control, FieldSlot::Control);
            let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
            let access = compute_accessibility_tree(&tree, &layout);
            let found = access.field_relations(control).unwrap().clone();
            (found.required, found.invalid)
        };
        assert_eq!(relations(false, false), (false, false));
        assert_eq!(relations(true, false), (true, false));
        assert_eq!(relations(false, true), (false, true));
        assert_eq!(relations(true, true), (true, true));
    }

    #[test]
    fn successive_projections_preserve_generations_and_rebuild_removed_children() {
        // ADR 0016 / #605: a native adapter must key its map by the complete
        // runtime ID and replace child lists, including when a tree empties.
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree.push_view(root, "flex flex-col").unwrap();
        let branch = tree.push_view(view, "").unwrap();
        let old = tree
            .push_text(branch, "Old", TextVariant::Body, "")
            .unwrap();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let survivor = tree
            .push_button(view, "Save", ButtonVariant::Primary, "", Some(action))
            .unwrap();
        let tail = tree.push_view(root, "").unwrap();
        let project = |tree: &AppTree| {
            let layout = compute_layout(tree, Size::new(400.0, 300.0), &FakeMeasure);
            compute_accessibility_tree(tree, &layout)
        };
        let before = project(&tree);
        assert_projection(
            &before,
            &[
                (view, None, &[branch, survivor]),
                (branch, Some(view), &[old]),
                (old, Some(branch), &[]),
                (survivor, Some(view), &[]),
                (tail, None, &[]),
            ],
        );
        assert!(before.get(root).is_none());
        assert_eq!(before.get(survivor).unwrap().focus_order, Some(0));

        tree.remove_node(branch).unwrap();
        let removed = project(&tree);
        assert_projection(
            &removed,
            &[
                (view, None, &[survivor]),
                (survivor, Some(view), &[]),
                (tail, None, &[]),
            ],
        );
        assert!(removed.get(branch).is_none());
        assert!(removed.get(old).is_none());

        let replacement = tree.push_view(view, "").unwrap();
        let fresh = tree
            .push_text(replacement, "New", TextVariant::Body, "")
            .unwrap();
        // Prove the fixture actually forces both arena slots to be reused.
        assert_eq!(replacement.index(), branch.index());
        assert_ne!(replacement.generation(), branch.generation());
        assert_eq!(fresh.index(), old.index());
        assert_ne!(fresh.generation(), old.generation());
        assert!(replacement.index() < survivor.index());
        assert!(tree.set_button_label(survivor, "Saved"));
        let mikui_runtime::NodeKind::Button(props) = &mut tree.get_mut(survivor).unwrap().kind
        else {
            panic!("survivor must remain a button");
        };
        props.disabled = true;
        let reused = project(&tree);
        assert_projection(
            &reused,
            &[
                (view, None, &[survivor, replacement]),
                (survivor, Some(view), &[]),
                (replacement, Some(view), &[fresh]),
                (fresh, Some(replacement), &[]),
                (tail, None, &[]),
            ],
        );
        assert!(reused.get(branch).is_none());
        assert!(reused.get(old).is_none());
        let updated = reused.get(survivor).unwrap();
        assert_eq!(updated.name.as_deref(), Some("Saved"));
        assert!(updated.disabled);
        assert!(!updated.focusable);
        assert_eq!(updated.focus_order, None);
        assert!(updated.actions.is_empty());
        // Earlier snapshots remain owned values, not views onto mutable nodes.
        assert_eq!(before.get(survivor).unwrap().name.as_deref(), Some("Save"));
        assert_eq!(before.get(survivor).unwrap().actions, [AccessAction::Press]);

        tree.remove_node(view).unwrap();
        tree.remove_node(tail).unwrap();
        assert_projection(&project(&tree), &[]);
        let reopened = tree.push_view(root, "").unwrap();
        assert_projection(&project(&tree), &[(reopened, None, &[])]);
    }

    #[test]
    fn successive_projections_reconcile_layout_omission_and_restore_canonical_ids() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree.push_view(root, "hidden sm:block").unwrap();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let button = tree
            .push_button(view, "Inside", ButtonVariant::Primary, "", Some(action))
            .unwrap();
        let overlay = tree
            .push_custom(root, "projection_test_overlay", serde_json::json!({}), "")
            .unwrap();
        let overlay_child = tree
            .push_text(overlay, "Overlay", TextVariant::Body, "")
            .unwrap();
        let tail_action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let tail = tree
            .push_button(
                root,
                "Outside",
                ButtonVariant::Primary,
                "",
                Some(tail_action),
            )
            .unwrap();

        for width in [639.0, 640.0, 639.0, 640.0] {
            let layout = compute_layout(&tree, Size::new(width, 300.0), &FakeMeasure);
            let access = compute_accessibility_tree(&tree, &layout);
            assert!(access.get(root).is_none());
            assert!(access.get(overlay).is_none());
            assert!(access.get(overlay_child).is_none());
            assert_eq!(
                access.iter().map(|node| node.id).collect::<Vec<_>>(),
                layout.iter().map(|(id, _)| id).collect::<Vec<_>>()
            );
            if width < 640.0 {
                assert_projection(&access, &[(tail, None, &[])]);
                assert!(access.get(view).is_none());
                assert!(access.get(button).is_none());
                assert_eq!(access.get(tail).unwrap().focus_order, Some(0));
            } else {
                assert_projection(
                    &access,
                    &[
                        (view, None, &[button]),
                        (button, Some(view), &[]),
                        (tail, None, &[]),
                    ],
                );
                assert_eq!(access.get(button).unwrap().focus_order, Some(0));
                assert_eq!(access.get(tail).unwrap().focus_order, Some(1));
            }
        }
    }

    #[test]
    fn projection_consumes_supplied_translated_bounds_without_relayout() {
        // #699 prerequisite: use the supplied post-layout snapshot. This is
        // deliberately not evidence of final native transform/clipping/DPI.
        let (tree, view, text, button) = build_view_text_button_tree();
        let mut layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let original = compute_accessibility_tree(&tree, &layout);
        let offset = mikui_layout::Point::new(-7.0, -31.0);
        layout.translate(text, offset);
        layout.translate(button, offset);
        let translated = compute_accessibility_tree(&tree, &layout);
        assert_projection(
            &translated,
            &[
                (view, None, &[text, button]),
                (text, Some(view), &[]),
                (button, Some(view), &[]),
            ],
        );
        assert_eq!(translated.get(view), original.get(view));
        for id in [text, button] {
            let before = original.get(id).unwrap();
            let after = translated.get(id).unwrap();
            assert_eq!(after.bounds, layout.get(id).unwrap());
            assert_eq!(after.bounds.origin, before.bounds.origin + offset);
            assert_eq!(after.bounds.size, before.bounds.size);
            let mut expected = before.clone();
            expected.bounds = after.bounds;
            assert_eq!(*after, expected);
        }
    }

    /// Issue #68's required fixture: a small `View -> Text + Button` tree.
    /// The button carries a real `on_press` handler — a button with none
    /// has nothing a Press action could fire, so it is neither focusable
    /// nor given one (#605's own regression test below covers that case).
    fn build_view_text_button_tree() -> (AppTree, NodeId, NodeId, NodeId) {
        let mut tree = AppTree::new();
        let root = tree.root();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let view = tree.push_view(root, "flex flex-col").unwrap();
        let text = tree
            .push_text(view, "Profile", TextVariant::Heading2, "")
            .unwrap();
        let button = tree
            .push_button(view, "Save", ButtonVariant::Primary, "", Some(action))
            .unwrap();
        (tree, view, text, button)
    }

    #[test]
    fn checkbox_names_follow_only_included_labels_with_the_matching_token() {
        use mikui_runtime::{AccessChecked, StyleClass};
        let mut tree = AppTree::new();
        let root = tree.root();
        let label = |tree: &mut AppTree, text: &str, token: &str| {
            tree.push_text_with_for_id_unchecked(
                root,
                text,
                TextVariant::Label,
                StyleClass::default(),
                Some(token.to_owned()),
            )
        };
        let first = label(&mut tree, "Email", "alerts");
        label(&mut tree, "Unrelated", "other");
        let control = tree
            .push_custom(root, "checkbox", serde_json::json!({"id":"alerts"}), "")
            .unwrap();
        let last = label(&mut tree, "alerts", "alerts");
        let project = |tree: &AppTree| {
            let layout = compute_layout(tree, Size::new(400.0, 300.0), &FakeMeasure);
            let access = compute_accessibility_tree(tree, &layout);
            access.get(control).unwrap().clone()
        };
        let node = project(&tree);
        assert_eq!(node.name.as_deref(), Some("Email alerts"));
        assert_eq!(node.focus_order, Some(0));
        assert_eq!(node.role, AccessRole::Checkbox(AccessChecked::Unchecked));
        assert_eq!(aria_attributes(&node).role, Some("checkbox"));
        tree.set_text(first, "Push");
        tree.set_class(last, "hidden").unwrap();
        assert_eq!(project(&tree).name.as_deref(), Some("Push"));
        tree.remove_node(first).unwrap();
        assert_eq!(project(&tree).name, None);
    }

    #[test]
    fn text_field_labels_override_placeholder_and_never_use_the_edit_value() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let field = tree
            .push_text_field(root, "typed", "Hint", "", false, false, Some("name".into()))
            .unwrap();
        let label = tree.push_text_with_for_id_unchecked(
            root,
            " Name ",
            TextVariant::Label,
            mikui_runtime::StyleClass::default(),
            Some("name".into()),
        );
        let name = |tree: &AppTree| {
            let layout = compute_layout(tree, Size::new(400.0, 300.0), &FakeMeasure);
            compute_accessibility_tree(tree, &layout)
                .get(field)
                .unwrap()
                .name
                .clone()
        };
        assert_eq!(name(&tree).as_deref(), Some("Name"));
        tree.set_text_field_value(field, "different", 0, None);
        assert_eq!(name(&tree).as_deref(), Some("Name"));
        tree.set_class(label, "hidden").unwrap();
        assert_eq!(name(&tree).as_deref(), Some("Hint"));
        tree.set_text_field_state(field, "different", 0, None, "", true);
        assert_eq!(name(&tree), None);
    }

    #[test]
    fn explicit_editor_name_takes_precedence_over_the_associated_label() {
        use mikui_runtime::view_geometry::ElementAttributes;

        let mut tree = AppTree::new();
        let root = tree.root();
        let field = tree
            .push_text_field(
                root,
                "typed",
                "Hint",
                "",
                false,
                false,
                Some("editor".into()),
            )
            .unwrap();
        tree.push_text_with_for_id_unchecked(
            root,
            "Caption",
            TextVariant::Label,
            Default::default(),
            Some("editor".into()),
        );
        tree.set_presentation(
            field,
            ElementAttributes(vec![("aria-label", "Editor".into())]),
        );
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);
        assert_eq!(access.get(field).unwrap().name.as_deref(), Some("Editor"));
    }

    #[test]
    fn modal_subtree_excludes_background_labels_and_restarts_focus_order() {
        let mut tree = AppTree::new();
        let root = tree.root();
        tree.push_button(root, "Show", ButtonVariant::Primary, "", None)
            .unwrap();
        let panel = tree.push_view(root, "").unwrap();
        let control = tree
            .push_custom(panel, "checkbox", serde_json::json!({"id":"alerts"}), "")
            .unwrap();
        let label = |tree: &mut AppTree, parent, text: &str| {
            tree.push_text_with_for_id_unchecked(
                parent,
                text,
                TextVariant::Label,
                Default::default(),
                Some("alerts".into()),
            )
        };
        let background = label(&mut tree, root, "Background");
        let project = |tree: &AppTree| {
            let layout = compute_layout(tree, Size::new(400.0, 300.0), &FakeMeasure);
            compute_accessibility_subtree(tree, &layout, panel)
        };
        let scoped = project(&tree);
        assert!(scoped.get(background).is_none());
        assert_eq!(scoped.get(panel).unwrap().parent, None);
        assert_eq!(scoped.get(control).unwrap().focus_order, Some(0));
        assert_eq!(scoped.get(control).unwrap().name, None);
        label(&mut tree, panel, "Drawer");
        assert_eq!(
            project(&tree).get(control).unwrap().name.as_deref(),
            Some("Drawer")
        );
        tree.set_class(panel, "hidden").unwrap();
        assert!(project(&tree).is_empty());
    }

    #[test]
    fn retaining_rendered_nodes_lifts_children_and_rebuilds_focus_order() {
        let (mut tree, view, text, button) = build_view_text_button_tree();
        let group = tree.push_view(view, "").unwrap();
        let action = tree.actions_mut().register_local(|_| {});
        let last = tree
            .push_button(group, "Last", ButtonVariant::Primary, "", Some(action))
            .unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let mut access = compute_accessibility_tree(&tree, &layout);
        access.retain(|node| node.id != group && node.id != button);
        assert_projection(
            &access,
            &[
                (view, None, &[text, last]),
                (text, Some(view), &[]),
                (last, Some(view), &[]),
            ],
        );
        assert_eq!(access.get(last).unwrap().focus_order, Some(0));
        access.retain(|node| node.id != view);
        assert_projection(&access, &[(text, None, &[]), (last, None, &[])]);
    }

    #[test]
    fn a_part_is_dropped_with_its_owner_wherever_it_hangs() {
        let (tree, view, text, button) = build_view_text_button_tree();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let mut access = compute_accessibility_tree(&tree, &layout);
        // Under a sibling that comes before the owner in preorder.
        let part = PartId {
            owner: button,
            key: 1,
        };
        let bounds = access.get(button).unwrap().bounds;
        assert!(access.add_part(part, Some(text.into()), Default::default(), bounds));
        let mut asked = Vec::new();
        access.retain_targets(|target, _| {
            asked.push(target);
            target != button.into()
        });
        assert_eq!(
            asked,
            [view.into(), text.into(), part.into(), button.into()]
        );
        assert!(access.node(part.into()).is_none());
        assert_eq!(access.len(), 2);
    }

    #[test]
    fn view_text_button_tree_has_stable_ids_labels_roles_and_bounds() {
        let (tree, view, text, button) = build_view_text_button_tree();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);

        // AC: "Tests cover a small View -> Text + Button tree and verify
        // stable ids, labels, roles, and bounds."
        assert_eq!(access.len(), 3);

        let view_node = access.get(view).expect("view must be in the tree");
        assert_eq!(view_node.id, view);
        assert_eq!(view_node.role, AccessRole::Generic);
        assert_eq!(
            view_node.parent, None,
            "a top-level node's parent must be None, not a dangling Some(root)"
        );
        assert_eq!(view_node.children, vec![text, button]);
        assert!(view_node.bounds.size.width > 0.0 && view_node.bounds.size.height > 0.0);

        let text_node = access.get(text).expect("text must be in the tree");
        assert_eq!(text_node.role, AccessRole::Heading(2));
        let aria = aria_attributes(text_node);
        assert_eq!(aria.role, Some("heading"));
        assert!(aria
            .attribute_pairs_for_role(text_node.role)
            .contains(&("aria-level", "2".into())));
        assert!(!text_node.focusable);
        assert_eq!(text_node.name, Some("Profile".to_string()));
        assert_eq!(text_node.parent, Some(view));
        assert!(text_node.bounds.size.width > 0.0);

        let button_node = access.get(button).expect("button must be in the tree");
        assert_eq!(button_node.role, AccessRole::Button);
        assert_eq!(button_node.name, Some("Save".to_string()));
        assert!(button_node.focusable);
        assert_eq!(button_node.actions, vec![AccessAction::Press]);
        assert!(button_node.bounds.size.width > 0.0 && button_node.bounds.size.height > 0.0);

        // Bounds come from `mikui-layout`, not renderer-private geometry:
        // the button's box must sit inside the view's, same as the layout
        // pass computed it.
        assert!(button_node.bounds.origin.y >= view_node.bounds.origin.y);
        assert!(button_node.bounds.bottom() <= view_node.bounds.bottom() + 0.01);
    }

    #[test]
    fn node_id_stays_stable_across_a_label_mutation() {
        // "Keep accessibility IDs tied to NodeId stability" — mutating a
        // node's content in place must not change which NodeId its
        // AccessNode is keyed by, and the new name must show up on the
        // *same* id, not a new one.
        let (mut tree, _view, _text, button) = build_view_text_button_tree();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let before = compute_accessibility_tree(&tree, &layout);
        assert_eq!(before.get(button).unwrap().name, Some("Save".to_string()));

        assert!(tree.set_button_label(button, "Saving..."));
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let after = compute_accessibility_tree(&tree, &layout);

        assert_eq!(
            after.get(button).unwrap().name,
            Some("Saving...".to_string())
        );
        assert_eq!(after.get(button).unwrap().id, button);
    }

    #[test]
    fn disabled_button_is_omitted_from_focus_order_and_has_no_actions() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let ok_action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let enabled = tree
            .push_button(root, "Ok", ButtonVariant::Primary, "", Some(ok_action))
            .unwrap();
        let delete_action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let disabled = tree
            .push_button_with_disabled(
                root,
                "Delete",
                ButtonVariant::Destructive,
                "",
                Some(delete_action),
                true,
            )
            .unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);

        let enabled_node = access.get(enabled).unwrap();
        assert!(enabled_node.focusable);
        assert_eq!(enabled_node.focus_order, Some(0));

        let disabled_node = access.get(disabled).unwrap();
        assert!(!disabled_node.focusable);
        assert_eq!(disabled_node.focus_order, None);
        assert!(disabled_node.disabled);
        assert!(disabled_node.actions.is_empty());
    }

    #[test]
    fn handlerless_button_is_omitted_from_focus_order_and_has_no_actions() {
        // Regression (#605 review): an enabled button with no `on_press`
        // has nothing a Press action could fire — `AppTree`'s own
        // `interact::press` rejects it, and both `mikui-graphics`'s and
        // `mikui-web`'s canvas backend's `is_focusable` require
        // `!disabled && on_press.is_some()`. The accessibility tree must
        // agree: this button must consume no focus-order slot, and a
        // sibling with a real handler must still get the next one.
        let mut tree = AppTree::new();
        let root = tree.root();
        let handlerless = tree
            .push_button(root, "Decorative", ButtonVariant::Primary, "", None)
            .unwrap();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let with_handler = tree
            .push_button(root, "Save", ButtonVariant::Primary, "", Some(action))
            .unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);

        let handlerless_node = access.get(handlerless).unwrap();
        assert!(
            !handlerless_node.disabled,
            "the button itself is not disabled"
        );
        assert!(!handlerless_node.focusable);
        assert_eq!(handlerless_node.focus_order, None);
        assert!(handlerless_node.actions.is_empty());
        assert_eq!(
            aria_attributes(handlerless_node).tabindex,
            Some(-1),
            "an absent tabindex would leave the native <button> a real Tab stop"
        );

        assert_eq!(access.get(with_handler).unwrap().focus_order, Some(0));
    }

    #[test]
    fn focus_order_follows_tree_order_across_siblings_and_depth() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let first_action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let first = tree
            .push_button(
                root,
                "First",
                ButtonVariant::Primary,
                "",
                Some(first_action),
            )
            .unwrap();
        let group = tree.push_view(root, "").unwrap();
        let second_action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let second = tree
            .push_button(
                group,
                "Second",
                ButtonVariant::Secondary,
                "",
                Some(second_action),
            )
            .unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);

        assert_eq!(access.get(first).unwrap().focus_order, Some(0));
        assert_eq!(access.get(second).unwrap().focus_order, Some(1));
    }

    #[test]
    fn top_level_nodes_have_no_dangling_parent_reference() {
        // Regression: every direct child of `AppTree`'s synthetic root
        // must report `parent == None`, not `Some(tree.root())` — the
        // root never gets its own entry in this tree (same as
        // `mikui_layout::LayoutResult`), so `Some(tree.root())` would be
        // a reference `AccessTree::get` could never resolve, and no node
        // would ever be discoverable as a root by checking `parent`.
        let mut tree = AppTree::new();
        let root = tree.root();
        let first = tree.push_view(root, "").unwrap();
        let second = tree
            .push_button(root, "Second", ButtonVariant::Primary, "", None)
            .unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);

        assert_eq!(access.get(first).unwrap().parent, None);
        assert_eq!(access.get(second).unwrap().parent, None);
        // The synthetic root itself is still never a resolvable node.
        assert!(access.get(root).is_none());
    }

    #[test]
    fn hidden_node_and_its_subtree_are_omitted() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let visible_action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let visible = tree
            .push_button(
                root,
                "Visible",
                ButtonVariant::Primary,
                "",
                Some(visible_action),
            )
            .unwrap();
        let hidden_container = tree.push_view(root, "hidden").unwrap();
        let hidden_child = tree
            .push_button(hidden_container, "Hidden", ButtonVariant::Primary, "", None)
            .unwrap();

        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);

        assert!(access.get(visible).is_some());
        assert!(access.get(hidden_container).is_none());
        assert!(access.get(hidden_child).is_none());
        // The hidden button must not even consume a focus-order slot.
        assert_eq!(access.get(visible).unwrap().focus_order, Some(0));
    }

    #[test]
    fn responsive_hidden_node_is_omitted_below_its_breakpoint_and_present_at_it() {
        // #473-style viewport-aware hidden: `hidden sm:block` must be
        // omitted below the `sm:` breakpoint and present at/above it,
        // exactly mirroring `mikui-layout`'s own
        // `header_caption_is_hidden_below_sm_and_visible_at_and_above_it`.
        let mut tree = AppTree::new();
        let caption = tree
            .push_text(
                tree.root(),
                "Modern UI toolkit",
                TextVariant::Caption,
                "hidden sm:block",
            )
            .unwrap();

        let narrow_layout = compute_layout(&tree, Size::new(639.0, 300.0), &FakeMeasure);
        let narrow = compute_accessibility_tree(&tree, &narrow_layout);
        assert!(narrow.get(caption).is_none());

        let wide_layout = compute_layout(&tree, Size::new(640.0, 300.0), &FakeMeasure);
        let wide = compute_accessibility_tree(&tree, &wide_layout);
        assert!(wide.get(caption).is_some());
    }

    #[test]
    fn aria_attributes_cover_role_label_disabled_and_tabindex() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let button = tree
            .push_button_with_disabled(root, "Delete", ButtonVariant::Destructive, "", None, true)
            .unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);
        let node = access.get(button).unwrap();

        let aria = aria_attributes(node);
        assert_eq!(aria.role, Some("button"));
        assert_eq!(aria.label, Some("Delete".to_string()));
        assert_eq!(aria.disabled, Some(true));
        assert_eq!(
            aria.tabindex,
            Some(-1),
            "a disabled button is not in tab order"
        );
        assert_eq!(
            aria.attribute_pairs(),
            vec![
                ("role", "button".to_string()),
                ("aria-label", "Delete".to_string()),
                ("aria-disabled", "true".to_string()),
                ("tabindex", "-1".to_string()),
            ]
        );
    }

    #[test]
    fn aria_attributes_give_static_text_no_role_and_no_label() {
        // Regression: a bare `<div>` with no `role` attribute is still
        // implicitly the `generic` role, and ARIA 1.2 prohibits naming
        // `generic` (https://www.w3.org/TR/wai-aria-1.2/#generic) — an
        // `aria-label` here would be an invalid attribute, not just a
        // redundant one, even though the node does have a name.
        let mut tree = AppTree::new();
        let text = tree
            .push_text(tree.root(), "Profile", TextVariant::Body, "")
            .unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);
        assert_eq!(access.get(text).unwrap().name, Some("Profile".to_string()));
        let aria = aria_attributes(access.get(text).unwrap());
        assert_eq!(aria.role, None);
        assert_eq!(aria.label, None);
        assert_eq!(aria.tabindex, Some(-1));
    }

    #[test]
    fn aria_attributes_never_label_a_named_generic_node() {
        // Same prohibition as the static-text case above, but for the
        // explicit `generic` role (e.g. a `Custom` node whose own `a11y`
        // hint claims it) — ARIA 1.2 draws no distinction between
        // explicit and implicit `generic` for this rule.
        let mut tree = AppTree::new();
        let props = serde_json::json!({
            "a11y": { "role": "generic", "name": "Should never surface" }
        });
        let wrapper = tree.push_custom(tree.root(), "wrapper", props, "").unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);
        assert_eq!(
            access.get(wrapper).unwrap().name,
            Some("Should never surface".to_string())
        );
        let aria = aria_attributes(access.get(wrapper).unwrap());
        assert_eq!(aria.role, Some("generic"));
        assert_eq!(aria.label, None);
    }

    #[test]
    fn aria_attributes_give_an_unnamed_scroll_area_the_non_landmark_group_role() {
        // Regression: `region` requires an accessible name
        // (https://www.w3.org/TR/wai-aria-1.2/#region), so a `ScrollArea`
        // without a label must not become an unnamed `region` landmark.
        let mut tree = AppTree::new();
        let scroll = tree.push_scroll_area(tree.root(), "").unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);
        let node = access.get(scroll).unwrap();
        assert_eq!(node.name, None);
        // An empty ScrollArea (no children at all) is not a Tab stop
        // either, same as a disabled Button/TextField (#390/#495).
        assert!(!node.focusable);
        assert_eq!(node.focus_order, None);
        let aria = aria_attributes(node);
        assert_eq!(aria.role, Some("group"));
        assert_eq!(aria.label, None);
        assert_eq!(aria.tabindex, Some(-1));
    }

    #[test]
    fn aria_attributes_make_a_named_scroll_area_a_region() {
        use mikui_runtime::view_geometry::ScrollAreaLabel;
        let mut tree = AppTree::new();
        let scroll = tree.push_scroll_area(tree.root(), "").unwrap();
        tree.set_presentation(scroll, ScrollAreaLabel("Release notes".into()));
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);
        let node = access.get(scroll).unwrap();
        assert_eq!(node.name.as_deref(), Some("Release notes"));
        let aria = aria_attributes(node);
        assert_eq!(aria.role, Some("region"));
        assert_eq!(aria.label.as_deref(), Some("Release notes"));
    }

    #[test]
    fn non_empty_scroll_area_is_a_tab_stop_positioned_before_its_own_children() {
        // Regression: both `mikui-graphics` (#390) and `mikui-web` (#495)
        // already make a non-empty `ScrollArea` itself a Tab stop,
        // positioned *before* its own children in document order (the
        // `<div tabindex="0">`-style scroll-container convention) — the
        // accessibility tree's derived focus order must agree, not omit
        // an existing keyboard target.
        let mut tree = AppTree::new();
        let root = tree.root();
        let scroll = tree.push_scroll_area(root, "").unwrap();
        let inside_action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let button = tree
            .push_button(
                scroll,
                "Inside",
                ButtonVariant::Primary,
                "",
                Some(inside_action),
            )
            .unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);

        let scroll_node = access.get(scroll).unwrap();
        assert!(scroll_node.focusable);
        assert_eq!(scroll_node.focus_order, Some(0));
        assert_eq!(aria_attributes(scroll_node).tabindex, Some(0));

        let button_node = access.get(button).unwrap();
        assert_eq!(button_node.focus_order, Some(1));
    }

    #[test]
    fn aria_attributes_promote_a_named_scroll_view_to_the_region_landmark_role() {
        let mut tree = AppTree::new();
        let props = serde_json::json!({
            "a11y": { "role": "scroll_view", "name": "Settings panel" }
        });
        let panel = tree
            .push_custom(tree.root(), "settings_panel", props, "")
            .unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);
        let aria = aria_attributes(access.get(panel).unwrap());
        assert_eq!(aria.role, Some("region"));
        assert_eq!(aria.label, Some("Settings panel".to_string()));
    }

    #[test]
    fn aria_attributes_for_semantics_agrees_with_aria_attributes_for_the_same_node() {
        // #605: `mikui-web` has only `AccessSemantics` (no `LayoutResult`,
        // so no `AccessTree`/`AccessNode`) when it renders each element.
        // `aria_attributes_for_semantics` must derive the exact same
        // attributes `aria_attributes` would from the equivalent
        // tree-backed node — same rules, different caller shape.
        let mut tree = AppTree::new();
        let button = tree
            .push_button_with_disabled(
                tree.root(),
                "Delete",
                ButtonVariant::Destructive,
                "",
                None,
                true,
            )
            .unwrap();
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);
        let from_node = aria_attributes(access.get(button).unwrap());

        let semantics = mikui_runtime::access_semantics(tree.get(button).unwrap());
        let from_semantics = aria_attributes_for_semantics(&semantics);

        assert_eq!(from_node, from_semantics);
        assert_eq!(from_semantics.role, Some("button"));
        assert_eq!(from_semantics.label, Some("Delete".to_string()));
        assert_eq!(from_semantics.disabled, Some(true));
        assert_eq!(from_semantics.tabindex, Some(-1));
    }

    #[test]
    fn slider_uses_live_disabled_state_and_preserves_its_accessible_name() {
        let mut tree = AppTree::new();
        let id = tree
            .push_custom(tree.root(), "slider", serde_json::json!({}), "")
            .unwrap();
        for disabled in [false, true] {
            tree.set_custom_props(id, &serde_json::json!({
                "disabled": disabled, "a11y": {"name": "Volume", "actions": ["press"], "disabled": !disabled}
            }));
            let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
            let access = compute_accessibility_tree(&tree, &layout);
            let slider = access.get(id).unwrap();
            assert_eq!(slider.role, AccessRole::Slider);
            assert_eq!(slider.name.as_deref(), Some("Volume"));
            assert_eq!(slider.focus_order, (!disabled).then_some(0));
            assert_eq!(slider.disabled, disabled);
            assert!(slider.actions.is_empty());
            assert_eq!(aria_attributes(slider).role, Some("slider"));
        }
    }

    #[test]
    fn progress_bar_keeps_its_name_and_role_without_a_tab_stop() {
        let aria = aria_attributes_for_semantics(&AccessSemantics {
            role: AccessRole::ProgressBar,
            name: Some("Upload".into()),
            ..Default::default()
        });
        assert_eq!(aria.role, Some("progressbar"));
        assert_eq!(aria.label.as_deref(), Some("Upload"));
        assert_eq!(aria.tabindex, Some(-1));
    }

    #[test]
    fn aria_attributes_give_a_table_row_header_cell_its_own_rowheader_role() {
        // #274 review round 2: `AccessRole::RowHeader` is a new variant —
        // this guards against it silently falling through to the
        // `#[non_exhaustive]` `_ => Some("generic")` arm the way it would
        // before this role existed, and against it being conflated with
        // `ColumnHeader`.
        let mut tree = AppTree::new();
        let table = tree.push_table(tree.root(), "").unwrap();
        let footer = tree
            .push_table_section(table, mikui_runtime::TableSectionKind::Footer, "")
            .unwrap();
        let row = tree.push_table_row(footer, "").unwrap();
        let row_header = tree
            .push_table_cell(row, mikui_runtime::TableCellKind::RowHeader, "")
            .unwrap();
        let data_cell = tree
            .push_table_cell(row, mikui_runtime::TableCellKind::Data, "")
            .unwrap();

        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        let access = compute_accessibility_tree(&tree, &layout);
        assert_eq!(
            aria_attributes(access.get(row_header).unwrap()).role,
            Some("rowheader")
        );
        assert_eq!(
            aria_attributes(access.get(data_cell).unwrap()).role,
            Some("cell")
        );
    }
    #[test]
    fn acceptance_2_decorative_icon_is_absent_and_named_icon_exposes_its_name() {
        use mikui_runtime::{IconColor, IconLabel, IconProps, StyleClass};

        let icon = |label| IconProps {
            image: mikui_runtime::IconImage::Status { halo: false },
            size: 16,
            color: IconColor::Text,
            label,
            fallback: '*',
        };
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree.push_view(root, "").unwrap();
        let decorative =
            tree.push_icon_unchecked(view, icon(IconLabel::Decorative), StyleClass::from_str(""));
        let named = tree.push_icon_unchecked(
            view,
            icon(IconLabel::Named("Saved".into())),
            StyleClass::from_str(""),
        );
        let layout = compute_layout(&tree, Size::new(400.0, 300.0), &FakeMeasure);
        assert!(layout.get(decorative).is_some(), "it is laid out and drawn");
        let access = compute_accessibility_tree(&tree, &layout);

        assert!(access.get(decorative).is_none());
        assert_eq!(access.get(view).unwrap().children, vec![named]);
        let node = access.get(named).unwrap();
        assert_eq!(node.role, AccessRole::Image);
        assert_eq!(node.name.as_deref(), Some("Saved"));
        assert_eq!(aria_attributes(node).role, Some("img"));
    }

    /// A table with a caption made by `fill`, over one cell.
    fn captioned(fill: impl FnOnce(&mut AppTree, NodeId)) -> (AppTree, NodeId, NodeId) {
        let mut tree = AppTree::new();
        let table = tree.push_table(tree.root(), "").unwrap();
        let caption = tree.push_table_caption(table, "").unwrap();
        fill(&mut tree, caption);
        let body = tree
            .push_table_section(table, mikui_runtime::TableSectionKind::Body, "")
            .unwrap();
        let row = tree.push_table_row(body, "").unwrap();
        let cell = tree
            .push_table_cell(row, mikui_runtime::TableCellKind::Data, "")
            .unwrap();
        tree.push_text(cell, "a", TextVariant::Body, "").unwrap();
        (tree, table, caption)
    }

    fn text_caption(class: &'static str) -> impl FnOnce(&mut AppTree, NodeId) {
        move |tree, caption| {
            tree.push_text(caption, "Recent", TextVariant::Body, "")
                .unwrap();
            let view = tree.push_view(caption, "").unwrap();
            tree.push_text(view, "invoices", TextVariant::Body, class)
                .unwrap();
        }
    }

    fn accessed(tree: &AppTree, width: f32) -> AccessTree {
        let layout = compute_layout(tree, Size::new(width, 300.0), &FakeMeasure);
        compute_accessibility_tree(tree, &layout)
    }

    fn name_of(access: &AccessTree, id: NodeId) -> Option<&str> {
        access.get(id).unwrap().name.as_deref()
    }

    #[test]
    fn a_tables_caption_names_it_and_its_text_is_not_read_again() {
        let (mut tree, table, caption) = captioned(text_caption(""));
        let access = accessed(&tree, 400.0);
        assert_eq!(name_of(&access, table), Some("Recent invoices"));
        assert!(access.get(caption).is_none());
        assert_eq!(access.get(table).unwrap().children.len(), 1);
        let semantics = tree_access_semantics(&tree, tree.get(table).unwrap());
        assert_eq!(semantics.name.as_deref(), Some("Recent invoices"));
        assert_eq!(
            aria_attributes(access.get(table).unwrap()).label.as_deref(),
            Some("Recent invoices")
        );

        let text = tree.get(caption).unwrap().children[0];
        tree.set_text(text, "Old");
        assert_eq!(
            name_of(&accessed(&tree, 400.0), table),
            Some("Old invoices")
        );
    }

    #[test]
    fn a_tables_own_name_wins_and_its_caption_stays_readable() {
        let (mut tree, table, caption) = captioned(text_caption(""));
        tree.set_presentation(
            table,
            mikui_runtime::view_geometry::ElementAttributes(vec![("aria-label", "Bills".into())]),
        );
        let access = accessed(&tree, 400.0);
        assert_eq!(name_of(&access, table), Some("Bills"));
        assert!(access.get(caption).is_some());
    }

    #[test]
    fn a_hidden_caption_or_part_of_it_names_nothing() {
        let (mut tree, table, caption) = captioned(text_caption("hidden md:block"));
        assert_eq!(name_of(&accessed(&tree, 400.0), table), Some("Recent"));
        assert_eq!(
            name_of(&accessed(&tree, 900.0), table),
            Some("Recent invoices")
        );
        for class in ["hidden", "hidden md:block"] {
            tree.set_class(caption, class).unwrap();
            let access = accessed(&tree, 400.0);
            assert_eq!(name_of(&access, table), None, "{class}");
            assert!(access.get(caption).is_none());
        }
        tree.set_class(caption, "hidden").unwrap();
        let semantics = tree_access_semantics(&tree, tree.get(table).unwrap());
        assert_eq!(semantics.name, None);
    }

    #[test]
    fn a_control_in_a_caption_stays_reachable() {
        let mut button = None;
        let (tree, table, caption) = captioned(|tree, caption| {
            tree.push_text(caption, "Invoices", TextVariant::Body, "")
                .unwrap();
            button = tree
                .push_button(caption, "All", ButtonVariant::Ghost, "", None)
                .ok();
        });
        let access = accessed(&tree, 400.0);
        assert_eq!(name_of(&access, table), Some("Invoices All"));
        assert!(access.get(caption).is_some());
        assert!(access.get(button.unwrap()).is_some());
    }
}
