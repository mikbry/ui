//! Window-scoped, backend-neutral projection for a future native adapter (#605).
//!
//! This is an owned full-snapshot seam, not an OS adapter. It consumes an
//! existing [`AccessTree`], never recomputes layout, and preserves its bounds
//! verbatim. The host must supply a coherent post-scroll snapshot, establish
//! transforms/clipping/DPI, and map roles to its chosen platform vocabulary.
//! No native action is executable merely because a semantic hint advertises it.

use std::collections::HashMap;
use std::fmt;

use mikui_layout::Rect;
use mikui_runtime::{AccessAction, AccessRole, NodeId};

use crate::{AccessNode, AccessTarget, AccessTree, FieldRelations, PartId, ReadOnlyRange};

/// Adapter ID, meaningful only within one window/session's [`NativeProjection`].
/// Hosts must attach window/session identity to queued requests, reject requests
/// after close, and never reuse a projection for another `AppTree` or window.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct NativeNodeId(u64);

impl NativeNodeId {
    /// Synthetic window root, disjoint from all allocated source-node IDs.
    pub const WINDOW: Self = Self(0);

    /// Decode an untrusted platform request ID; this does not validate it.
    pub const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// The only request kinds this seam currently understands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeAction {
    Focus,
    Press,
}

/// Routes the host can actually execute for this particular node right now.
/// Defaults advertise nothing; custom semantic hints alone install no route.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostActions {
    pub focus: bool,
    pub press: bool,
}

/// A disabled tab is still a focus stop.
fn reachable(node: &AccessNode) -> bool {
    !node.disabled || matches!(node.role, AccessRole::Tab(_))
}

fn supports(node: &AccessNode, action: NativeAction, host: HostActions) -> bool {
    if node.disabled && !(action == NativeAction::Focus && reachable(node)) {
        return false;
    }
    match action {
        NativeAction::Focus => node.focusable && host.focus,
        NativeAction::Press => node.actions.contains(&AccessAction::Press) && host.press,
    }
}

/// Plain native-facing data; roles retain the runtime's backend-neutral meaning.
/// Platform adapters must explicitly handle future, unknown runtime roles.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeNode {
    pub id: NativeNodeId,
    /// `None` only for the synthetic window root. For a part, the node that
    /// owns it: check [`NativeSnapshot::part`] before treating this as the
    /// element itself.
    pub source: Option<NodeId>,
    pub parent: Option<NativeNodeId>,
    pub children: Vec<NativeNodeId>,
    pub role: AccessRole,
    pub name: Option<String>,
    pub description: Option<String>,
    pub disabled: bool,
    pub focusable: bool,
    pub actions: Vec<NativeAction>,
    /// Source layout coordinates, not proven screen coordinates. The synthetic
    /// root has no layout rectangle; its geometry belongs to the window owner.
    pub bounds: Option<Rect>,
}

/// Complete replacement tree, including the window root even when empty.
/// Removing a source node therefore also replaces every affected child list.
#[derive(Clone, Debug)]
pub struct NativeSnapshot {
    nodes: Vec<NativeNode>,
    positions: HashMap<NativeNodeId, usize>,
    fields: HashMap<NativeNodeId, FieldRelations<NativeNodeId>>,
    ranges: HashMap<NativeNodeId, ReadOnlyRange>,
    parts: HashMap<NativeNodeId, PartId>,
    controls: HashMap<NativeNodeId, NativeNodeId>,
    expanded: HashMap<NativeNodeId, bool>,
    values: HashMap<NativeNodeId, String>,
    active: HashMap<NativeNodeId, NativeNodeId>,
    described_by: HashMap<NativeNodeId, NativeNodeId>,
    /// Actual current keyboard focus supplied by the host, or the window root.
    /// This is never inferred from `AccessNode::focus_order`.
    pub focus: NativeNodeId,
}

impl NativeSnapshot {
    /// Field references use this snapshot's window-local node IDs.
    pub fn field_relations(&self, id: NativeNodeId) -> Option<&FieldRelations<NativeNodeId>> {
        self.fields.get(&id)
    }

    /// Read-only numeric range for this publication, independent of status text.
    pub fn range(&self, id: NativeNodeId) -> Option<ReadOnlyRange> {
        self.ranges.get(&id).copied()
    }

    /// The part behind this element, or `None` for a tree node.
    pub fn part(&self, id: NativeNodeId) -> Option<PartId> {
        self.parts.get(&id).copied()
    }

    /// The popup a trigger currently shows.
    pub fn controls(&self, id: NativeNodeId) -> Option<NativeNodeId> {
        self.controls.get(&id).copied()
    }

    /// Whether a popup trigger is open.
    pub fn expanded(&self, id: NativeNodeId) -> Option<bool> {
        self.expanded.get(&id).copied()
    }

    /// The text an editable element holds, where its owner says so.
    pub fn value(&self, id: NativeNodeId) -> Option<&str> {
        self.values.get(&id).map(String::as_str)
    }

    /// The highlighted item of a popup or of its trigger.
    pub fn active(&self, id: NativeNodeId) -> Option<NativeNodeId> {
        self.active.get(&id).copied()
    }

    /// The element that describes a control.
    pub fn described_by(&self, id: NativeNodeId) -> Option<NativeNodeId> {
        self.described_by.get(&id).copied()
    }

    pub fn get(&self, id: NativeNodeId) -> Option<&NativeNode> {
        self.positions
            .get(&id)
            .map(|&position| &self.nodes[position])
    }

    /// Window first, then source preorder. Multiple source roots are children
    /// of the window in their original order.
    pub fn iter(&self) -> impl Iterator<Item = &NativeNode> {
        self.nodes.iter()
    }
}

/// Allocation cannot wrap or reuse an earlier native ID.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IdExhausted;

impl fmt::Display for IdExhausted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("native accessibility node IDs exhausted")
    }
}

impl std::error::Error for IdExhausted {}

/// One projection per live window and source tree. Keys include both parts of
/// runtime `NodeId`. IDs survive consecutive included snapshots; omitted nodes
/// are retired, so even hide/show cannot revive a queued native request ID.
/// Storage is bounded by the current tree; the monotonic counter never resets.
#[derive(Clone, Debug)]
pub struct NativeProjection {
    ids: HashMap<AccessTarget, NativeNodeId>,
    next_id: u64,
    snapshot: Option<NativeSnapshot>,
}

impl Default for NativeProjection {
    fn default() -> Self {
        Self {
            ids: HashMap::new(),
            next_id: 1,
            snapshot: None,
        }
    }
}

impl NativeProjection {
    /// Retire the current tree and its IDs before replacing its incarnation.
    /// Future allocations continue from the same monotonic counter.
    pub fn retire(&mut self) {
        self.ids.clear();
        self.snapshot = None;
    }

    /// Replace the projection from a coherent source snapshot. `host_actions`
    /// queries route availability only; it must not execute a handler. Default
    /// [`HostActions`] is suitable before any host route is installed.
    ///
    /// Parts are published without actions; a host that can run them uses
    /// [`Self::update_targets`]. Absent, stale, disabled or non-focusable
    /// current focus falls back to the window. ID exhaustion leaves the
    /// previous projection intact.
    pub fn update(
        &mut self,
        source: &AccessTree,
        title: impl Into<String>,
        current_focus: Option<NodeId>,
        mut host_actions: impl FnMut(&AccessNode) -> HostActions,
    ) -> Result<&NativeSnapshot, IdExhausted> {
        self.update_targets(
            source,
            title,
            current_focus.map(AccessTarget::Node),
            |target, node| match target {
                AccessTarget::Node(_) => host_actions(node),
                AccessTarget::Part(_) => HostActions::default(),
            },
        )
    }

    /// [`Self::update`] for a host with routes for parts too. Nodes and parts
    /// take IDs from one counter and are retired by the same rule.
    pub fn update_targets(
        &mut self,
        source: &AccessTree,
        title: impl Into<String>,
        current_focus: Option<AccessTarget>,
        mut host_actions: impl FnMut(AccessTarget, &AccessNode) -> HostActions,
    ) -> Result<&NativeSnapshot, IdExhausted> {
        let new_count = source
            .targets()
            .filter(|(target, _)| !self.ids.contains_key(target))
            .count();
        let next_id = self
            .next_id
            .checked_add(u64::try_from(new_count).map_err(|_| IdExhausted)?)
            .ok_or(IdExhausted)?;
        let mut ids = HashMap::with_capacity(source.len());
        for (target, _) in source.targets() {
            let id = self.ids.get(&target).copied().unwrap_or_else(|| {
                let id = NativeNodeId(self.next_id);
                self.next_id += 1;
                id
            });
            ids.insert(target, id);
        }
        self.ids = ids;
        self.next_id = next_id;

        let mut children = HashMap::<Option<AccessTarget>, Vec<NativeNodeId>>::new();
        for (target, _) in source.targets() {
            children
                .entry(source.parent_of(target))
                .or_default()
                .push(self.ids[&target]);
        }
        let mut nodes = Vec::with_capacity(source.len() + 1);
        nodes.push(NativeNode {
            id: NativeNodeId::WINDOW,
            source: None,
            parent: None,
            children: children.remove(&None).unwrap_or_default(),
            role: AccessRole::Window,
            name: Some(title.into()),
            description: None,
            disabled: false,
            focusable: false,
            actions: Vec::new(),
            bounds: None,
        });
        let mut parts = HashMap::new();
        for (target, node) in source.targets() {
            let host = host_actions(target, node);
            let id = self.ids[&target];
            if let AccessTarget::Part(part) = target {
                parts.insert(id, part);
            }
            nodes.push(NativeNode {
                id,
                source: Some(target.owner()),
                parent: Some(
                    source
                        .parent_of(target)
                        .map_or(NativeNodeId::WINDOW, |parent| self.ids[&parent]),
                ),
                children: children.remove(&Some(target)).unwrap_or_default(),
                role: node.role,
                name: node.name.clone(),
                description: node.description.clone(),
                disabled: node.disabled,
                focusable: node.focusable && reachable(node),
                actions: [NativeAction::Focus, NativeAction::Press]
                    .into_iter()
                    .filter(|&action| supports(node, action, host))
                    .collect(),
                bounds: Some(node.bounds),
            });
        }
        let focus = current_focus
            .filter(|&target| {
                source
                    .node(target)
                    .is_some_and(|node| node.focusable && reachable(node))
            })
            .map_or(NativeNodeId::WINDOW, |target| self.ids[&target]);
        let positions = nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
        let of = |id: &NodeId| self.ids[&AccessTarget::Node(*id)];
        let fields = source
            .fields
            .iter()
            .map(|(id, field)| {
                (
                    of(id),
                    FieldRelations {
                        labelled_by: field.labelled_by.as_ref().map(of),
                        described_by: field.described_by.iter().map(of).collect(),
                        invalid: field.invalid,
                        required: field.required,
                    },
                )
            })
            .collect();
        let ranges = source
            .ranges
            .iter()
            .map(|(id, state)| (of(id), *state))
            .collect();
        let links = |from: &HashMap<AccessTarget, AccessTarget>| {
            from.iter()
                .map(|(a, b)| (self.ids[a], self.ids[b]))
                .collect()
        };
        self.snapshot = Some(NativeSnapshot {
            fields,
            ranges,
            parts,
            controls: links(&source.relations.controls),
            values: source
                .relations
                .values
                .iter()
                .map(|(id, value)| (self.ids[id], value.clone()))
                .collect(),
            expanded: source
                .relations
                .expanded
                .iter()
                .map(|(id, &open)| (self.ids[id], open))
                .collect(),
            active: links(&source.relations.active),
            described_by: links(&source.relations.described_by),
            nodes,
            positions,
            focus,
        });
        Ok(self.snapshot.as_ref().expect("snapshot just installed"))
    }

    /// Resolve against this projection's latest advertised snapshot AND fresh
    /// source semantics and host routes. Rejects removed, hidden, disabled,
    /// unadvertised and unknown targets/actions. The host must supply current
    /// source data from the same tree/window, then revalidate and execute on
    /// the UI owner after dropping tree borrows. No handler is invoked here.
    /// A request for a part is rejected; see [`Self::resolve_target_request`].
    pub fn resolve_request(
        &self,
        target: NativeNodeId,
        action: NativeAction,
        live: &AccessTree,
        host_actions: impl FnOnce(&AccessNode) -> HostActions,
    ) -> Option<NodeId> {
        if self.snapshot.as_ref()?.part(target).is_some() {
            return None;
        }
        match self.resolve_target_request(target, action, live, |_, node| host_actions(node))? {
            AccessTarget::Node(id) => Some(id),
            AccessTarget::Part(_) => None,
        }
    }

    /// [`Self::resolve_request`] for nodes and parts.
    pub fn resolve_target_request(
        &self,
        target: NativeNodeId,
        action: NativeAction,
        live: &AccessTree,
        host_actions: impl FnOnce(AccessTarget, &AccessNode) -> HostActions,
    ) -> Option<AccessTarget> {
        let snapshot = self.snapshot.as_ref()?;
        let projected = snapshot.get(target)?;
        if !projected.actions.contains(&action) {
            return None;
        }
        let id = match snapshot.part(target) {
            Some(part) => AccessTarget::Part(part),
            None => AccessTarget::Node(projected.source?),
        };
        let node = live.node(id)?;
        supports(node, action, host_actions(id, node)).then_some(id)
    }
}

#[cfg(test)]
mod tests;
