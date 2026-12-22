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
//! acceptance criterion, but it also means an *open* overlay (a visible
//! tooltip or menu) is invisible to today's accessibility tree, same as
//! it is to layout. That is a named tolerance, not a silent gap — see
//! `docs/architecture/0016-backend-neutral-accessibility-tree.md`'s
//! Consequences section for the follow-up this implies for the real
//! `mikui-graphics`/`mikui-web` overlay adapters.

use std::collections::HashMap;

use mikui_layout::{LayoutResult, Rect};
use mikui_runtime::{
    explicit_accessible_name, tree_access_semantics, AccessAction, AccessRole, AccessSemantics,
    AppTree, FieldSlot, IconLabel, Node, NodeId, NodeKind, TextVariant,
};

pub mod native;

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
#[derive(Debug, Default)]
pub struct AccessTree {
    order: Vec<NodeId>,
    nodes: HashMap<NodeId, AccessNode>,
    fields: HashMap<NodeId, FieldRelations<NodeId>>,
    ranges: HashMap<NodeId, ReadOnlyRange>,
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

    /// Every included node, pre-order (a node always precedes its
    /// descendants; siblings keep their source order) — the same
    /// traversal [`mikui_layout::LayoutResult::iter`] documents, and the
    /// order [`AccessNode::focus_order`] is numbered against.
    pub fn iter(&self) -> impl Iterator<Item = &AccessNode> + '_ {
        self.order.iter().map(move |id| &self.nodes[id])
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Restrict a snapshot to nodes exposed by a renderer before allocating
    /// native IDs. Overflowing children can remain visible when their parent
    /// is clipped. Lift them to the nearest retained ancestor in source order.
    pub fn retain(&mut self, mut include: impl FnMut(&AccessNode) -> bool) {
        let mut parents = HashMap::new();
        let mut focus = 0;
        self.order.retain(|&id| {
            let node = self.nodes.get_mut(&id).expect("preorder node");
            let parent = node.parent.and_then(|id| parents[&id]);
            if !include(node) {
                parents.insert(id, parent);
                self.nodes.remove(&id);
                self.ranges.remove(&id);
                return false;
            }
            parents.insert(id, Some(id));
            node.parent = parent;
            node.children.clear();
            if node.focusable {
                node.focus_order = Some(focus);
                focus += 1;
            }
            if let Some(parent) = parent {
                self.nodes.get_mut(&parent).unwrap().children.push(id);
            }
            true
        });
        self.fields.retain(|owner, field| {
            field.labelled_by = field.labelled_by.filter(|id| self.nodes.contains_key(id));
            field.described_by.retain(|id| self.nodes.contains_key(id));
            self.nodes.contains_key(owner)
        });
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
    for &id in &access.order {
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
        _ => false,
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
    let mut semantics = tree_access_semantics(tree, node);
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

    out.order.push(id);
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
        // `ScrollArea` semantics never set a name today (#68 has no
        // label mechanism for it yet), so fall back to the non-landmark
        // `group` role (naming optional there) whenever there is none;
        // only promote to `region` once the node actually has a name.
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
        // (https://www.w3.org/TR/wai-aria-1.2/#region). Built-in
        // `ScrollArea` never has one today, so it must not become an
        // unnamed `region` landmark.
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
}
