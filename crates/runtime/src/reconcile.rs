//! Apply a freshly built tree to a live one.
//!
//! A view runs again and lowers into a spare [`AppTree`]. [`reconcile`] makes
//! the children of a live parent equal to the spare tree's root children, and
//! [`reconcile_node`] makes one live node equal to one spare node. Both keep the
//! identity of the nodes and actions that match.
//!
//! Children with a key match by key, the others by kind and by position among
//! those without a key. What a component keeps for itself, and where it keeps
//! ids, is declared as data ([`Facts`], [`RemapIds`]); nothing here knows a
//! component. What data cannot express, a component does in a hook: before a
//! node's values are compared ([`AppTree::set_before_compare`]), or after the
//! whole comparison ([`AppTree::set_after_run`]), children first. Text editors
//! have rules of their own: a `TextField` keeps its selection while its text is
//! unchanged, and a composition on it or on a textarea is never interrupted.
//!
//! One kind of child is not the view's: a child that a renderer declares with
//! [`AppTree::set_added_by_renderer`]. It lives exactly as long as its owner,
//! is neither matched nor removed, and stays behind the view's children.
//!
//! A panic in a hook, or in the equality or `remap_ids` of an attachment, is
//! caught. While ids are checked it is an error. Once the comparison writes, it
//! writes the whole tree and lists the panics in [`Outcome::panics`].
//!
//! Matching and validation come first and write nothing, so an error leaves
//! the live tree as it was. A matched node's handlers move into its live
//! action ids, paired by what each action is for, so an id never passes to a
//! handler of another purpose. What goes is freed before anything new is
//! allocated. Of a node's transform, what the component declares
//! ([`AppTree::declare_transform`]) follows the view, and what a host animates
//! is never read or written.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::mem::Discriminant;

use crate::actions::ActionId;
use crate::contain;
use crate::style::StyleClass;
use crate::tree::{
    clamp_to_char_boundary, handed_down, AppTree, Attachment, ButtonProps, Node, NodeId, NodeKind,
    Retired,
};

/// Identifies a node among its siblings across runs.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum NodeKey {
    Number(u64),
    Negative(i64),
    Text(String),
}

impl From<u64> for NodeKey {
    fn from(value: u64) -> Self {
        Self::Number(value)
    }
}

impl From<u32> for NodeKey {
    fn from(value: u32) -> Self {
        Self::Number(value.into())
    }
}

impl From<usize> for NodeKey {
    fn from(value: usize) -> Self {
        Self::Number(value as u64)
    }
}

impl From<i64> for NodeKey {
    fn from(value: i64) -> Self {
        u64::try_from(value).map_or(Self::Negative(value), Self::Number)
    }
}

/// The type an integer literal gets.
impl From<i32> for NodeKey {
    fn from(value: i32) -> Self {
        i64::from(value).into()
    }
}

impl From<String> for NodeKey {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl std::fmt::Display for NodeKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(number) => write!(f, "{number}"),
            Self::Negative(number) => write!(f, "{number}"),
            Self::Text(text) => write!(f, "{text:?}"),
        }
    }
}

/// One step from a node of a view's output to a node below it, by the rule
/// that matches children: the key, or the position among those without a key.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Step {
    key: Option<NodeKey>,
    at: usize,
    kind: (Discriminant<NodeKind>, Option<String>),
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.key {
            Some(key) => write!(f, "{key}"),
            None => write!(f, "{}", self.at),
        }
    }
}

/// The steps from the output under `base` down to `id`, empty when `id` is
/// `base`. The first `skip` children of `base` are not part of the output, so
/// they do not count.
pub fn path_below(tree: &AppTree, mut id: NodeId, base: NodeId, skip: usize) -> Vec<Step> {
    let mut path = Vec::new();
    while let Some(found) = tree.get(id).filter(|_| id != base) {
        let Some(parent) = found.parent else { break };
        let kind = kind_of(found);
        let (key, at) = if let Some(key) = &tree.nodes[id.index() as usize].key {
            (Some(key.clone()), 0)
        } else {
            let skip = if parent == base { skip } else { 0 };
            (None, tree.position_among_unkeyed(parent, id, skip))
        };
        path.push(Step {
            key,
            at,
            kind: (kind.0, kind.1.map(str::to_owned)),
        });
        id = parent;
    }
    path.reverse();
    path
}

/// Whether a comparison could match these two nodes by their kinds.
pub fn same_kind(a: &Node, b: &Node) -> bool {
    kind_of(a) == kind_of(b)
}

/// The live node each spare node would be written to; `None` for a new one.
pub type Matches = HashMap<NodeId, Option<NodeId>>;

/// Refuses a comparison before anything is written.
pub type Check<'a> = &'a dyn Fn(&AppTree, &AppTree, &Matches) -> bool;

impl From<&str> for NodeKey {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

/// What a component declares about one of its nodes. Data only.
#[derive(Debug, PartialEq, Eq)]
pub struct Facts {
    /// Custom props that are the component's own state.
    pub own_props: &'static [&'static str],
    /// Class tokens that are the component's own state.
    pub own_classes: &'static [&'static str],
    /// Class tokens that are the component's own state only in front of every
    /// other token, where the component puts them. Anywhere else they are
    /// input.
    pub own_leading_classes: &'static [&'static str],
    /// Custom props that hold an action id. An id deeper in a property is
    /// named by a path: member names joined by `.`, with `*` for every item of
    /// an array, as in `options.*.action`.
    pub action_props: &'static [&'static str],
    /// Custom props that hold a node id, named as `action_props` are.
    pub node_props: &'static [&'static str],
    /// A Text's content, a Button's label, or a TextField's value and
    /// selection, is the component's own state.
    pub own_text: bool,
}

impl Facts {
    pub const NONE: Self = Self {
        own_props: &[],
        own_classes: &[],
        own_leading_classes: &[],
        action_props: &[],
        node_props: &[],
        own_text: false,
    };
}

/// What a component runs after a comparison, see [`AppTree::set_after_run`].
#[derive(Clone)]
pub(crate) struct AfterRun(pub(crate) std::rc::Rc<Hook>);

pub(crate) type Hook = dyn Fn(&mut AppTree, NodeId, &Ids);

impl std::fmt::Debug for AfterRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AfterRun")
    }
}

/// What a component runs before a matched node's values are compared, see
/// [`AppTree::set_before_compare`].
#[derive(Clone)]
pub(crate) struct BeforeCompare(pub(crate) std::rc::Rc<Projection>);

pub(crate) type Projection = dyn Fn(&AppTree, NodeId, &mut NodeKind);

impl std::fmt::Debug for BeforeCompare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BeforeCompare")
    }
}

/// An attachment that holds node or action ids.
pub trait RemapIds {
    /// A copy with every id translated.
    fn remap_ids(&self, ids: &Ids) -> Self;
}

/// Translates ids of one tree into ids of another.
pub struct Ids {
    nodes: HashMap<NodeId, NodeId>,
    actions: HashMap<ActionId, ActionId>,
    unknown: Cell<bool>,
    /// The run is being written, so nothing can be refused any more.
    applying: bool,
    inserted: HashSet<NodeId>,
}

impl Ids {
    #[doc(hidden)]
    pub fn new(nodes: HashMap<NodeId, NodeId>, actions: HashMap<ActionId, ActionId>) -> Self {
        Self {
            nodes,
            actions,
            unknown: Cell::new(false),
            applying: false,
            inserted: HashSet::new(),
        }
    }

    /// Whether the run that is being applied made this live node.
    pub fn is_inserted(&self, id: NodeId) -> bool {
        self.inserted.contains(&id)
    }

    /// The translation of `id`. An unknown id is returned as it is, except
    /// while a run is written: then it names nothing.
    pub fn node(&self, id: NodeId) -> NodeId {
        self.nodes
            .get(&id)
            .copied()
            .unwrap_or_else(|| self.unknown(id, NodeId::from_raw(u32::MAX, u32::MAX)))
    }

    /// As [`node`](Self::node).
    pub fn action(&self, id: ActionId) -> ActionId {
        self.actions
            .get(&id)
            .copied()
            .unwrap_or_else(|| self.unknown(id, ActionId::NONE))
    }

    fn unknown<T>(&self, id: T, nothing: T) -> T {
        self.unknown.set(true);
        debug_assert!(!self.applying, "an id outside the view");
        if self.applying {
            nothing
        } else {
            id
        }
    }
}

/// Why a spare tree was not applied.
#[derive(Debug, PartialEq, Eq)]
pub enum ReconcileError {
    DuplicateKey(NodeKey),
    /// An id in the view's output points outside of it.
    UnknownId,
    Unsupported(&'static str),
    /// The `remap_ids` of an attachment panicked while the ids were checked.
    /// `at` is its spare node and the nodes above it, the innermost first.
    Panicked {
        at: Vec<NodeId>,
        message: String,
    },
}

/// What a comparison did.
#[derive(Debug)]
pub struct Outcome {
    /// Whether the live tree changed in a way that can be seen.
    pub changed: bool,
    /// The live node of each spare node that was applied.
    pub nodes: HashMap<NodeId, NodeId>,
    /// What panicked while the tree was written, in the order it happened: the
    /// live node and the nodes above it, innermost first, and the message. The
    /// nodes are those of the view, also where a hook has removed them since.
    /// The tree is whole all the same: a
    /// node whose [`set_before_compare`](AppTree::set_before_compare) hook
    /// panicked has the view's kind, values whose equality panicked count as
    /// different, an attachment whose `remap_ids` panicked is left out, and the
    /// other [`set_after_run`](AppTree::set_after_run) hooks have run.
    pub panics: Vec<(Vec<NodeId>, String)>,
}

/// Each is listed with its live node.
type Panics = Vec<(NodeId, String)>;

/// Each is listed with its node and the nodes above it.
type PanicsBelow = Vec<(Vec<NodeId>, String)>;

/// Make the children of `parent` in `live` equal to those of `spare_root`.
///
/// `spare` is consumed. It and every replaced handler or value go to
/// `retired`, which the caller drops after it has released the borrow of
/// `live` (see [`Retired::with_borrow`]).
///
/// Build both trees through the component registry of the host, or attachments
/// that a later view leaves out stay on the live nodes.
///
/// A panic in code of a component does not leave this function: see
/// [`Outcome::panics`] and [`ReconcileError::Panicked`].
pub fn reconcile(
    live: &mut AppTree,
    parent: NodeId,
    spare: AppTree,
    spare_root: NodeId,
    retired: &mut Retired,
) -> Result<Outcome, ReconcileError> {
    reconcile_checked(live, parent, spare, spare_root, retired, &|_, _, _| true)
}

/// [`reconcile`], unless `check` refuses the matching.
pub fn reconcile_checked(
    live: &mut AppTree,
    parent: NodeId,
    spare: AppTree,
    spare_root: NodeId,
    retired: &mut Retired,
    check: Check<'_>,
) -> Result<Outcome, ReconcileError> {
    run(&mut retired.scope(live), spare, check, |live, spare| {
        plan_children(live, parent, spare, spare_root)
    })
}

/// Make the live node `id` equal to `spare_node`, in its place among its
/// siblings. A node of another kind, or one that does not have the key of
/// `spare_node`, is replaced. A key that `spare_node` does not have is kept.
///
/// Ids in the spare subtree must not point outside of it. Hooks of the live
/// node's ancestors do not run. Only inherited text style is resolved against
/// the live ancestors: what an ancestor writes into the node itself, such as
/// its field slot or the disabled state of a Field, is taken from the spare.
/// `spare` and `retired` are as for [`reconcile`].
pub fn reconcile_node(
    live: &mut AppTree,
    id: NodeId,
    spare: AppTree,
    spare_node: NodeId,
    retired: &mut Retired,
) -> Result<Outcome, ReconcileError> {
    reconcile_node_checked(live, id, spare, spare_node, retired, &|_, _, _| true)
}

/// [`reconcile_node`], unless `check` refuses the matching.
pub fn reconcile_node_checked(
    live: &mut AppTree,
    id: NodeId,
    spare: AppTree,
    spare_node: NodeId,
    retired: &mut Retired,
    check: Check<'_>,
) -> Result<Outcome, ReconcileError> {
    run(&mut retired.scope(live), spare, check, |live, spare| {
        plan_node(live, id, spare, spare_node)
    })
}

struct Pair {
    spare: NodeId,
    live: Option<NodeId>,
}

/// Where the view's top nodes go.
enum Top {
    /// They are all the children, those of this spare node.
    Children(NodeId),
    /// The first pair is one child, at this position.
    Node { at: usize, key: Option<NodeKey> },
}

struct Plan {
    /// The live parent of the view's top nodes.
    parent: NodeId,
    top: Top,
    /// The spare nodes, parents before their children.
    pairs: Vec<Pair>,
    /// Live subtrees that nothing matches.
    removed: Vec<NodeId>,
}

fn run(
    live: &mut AppTree,
    spare: AppTree,
    check: Check<'_>,
    plan: impl FnOnce(&AppTree, &AppTree) -> Result<Plan, ReconcileError>,
) -> Result<Outcome, ReconcileError> {
    let mark = |live: &AppTree| (live.subtree_revision(live.root()), live.epoch());
    let before = mark(live);
    let result = plan(live, &spare).and_then(|plan| {
        validate(live, &spare, &plan)?;
        let matches = plan.pairs.iter().map(|pair| (pair.spare, pair.live));
        if !check(live, &spare, &matches.collect()) {
            return Err(ReconcileError::Unsupported(
                "a component was matched to a node that is not its own",
            ));
        }
        Ok(apply(live, &spare, plan))
    });
    live.retire(spare);
    result.map(|(nodes, panics)| Outcome {
        changed: mark(live) != before,
        nodes,
        panics,
    })
}

/// Rows are built as they scroll into view, which a comparison would undo.
fn refuse_windowed(live: &AppTree, mut id: Option<NodeId>) -> Result<(), ReconcileError> {
    while let Some(node) = id.and_then(|id| live.get(id)) {
        if live.windowed_rows(node.id).is_some() {
            return Err(ReconcileError::Unsupported("windowed rows"));
        }
        id = node.parent;
    }
    Ok(())
}

fn plan_children(
    live: &AppTree,
    parent: NodeId,
    spare: &AppTree,
    spare_root: NodeId,
) -> Result<Plan, ReconcileError> {
    if live.get(parent).is_none() {
        return Err(ReconcileError::Unsupported("the live parent is gone"));
    }
    refuse_windowed(live, Some(parent))?;
    if spare.get(spare_root).is_none() {
        return Err(ReconcileError::Unsupported("the spare parent is gone"));
    }
    let mut plan = Plan {
        parent,
        top: Top::Children(spare_root),
        pairs: Vec::new(),
        removed: Vec::new(),
    };
    match_children(live, Some(parent), spare, spare_root, &mut plan)?;
    Ok(plan)
}

fn plan_node(
    live: &AppTree,
    id: NodeId,
    spare: &AppTree,
    spare_node: NodeId,
) -> Result<Plan, ReconcileError> {
    use ReconcileError::Unsupported;

    let old = live.get(id).ok_or(Unsupported("the live node is gone"))?;
    let parent = old
        .parent
        .ok_or(Unsupported("the root cannot be replaced"))?;
    let new = spare
        .get(spare_node)
        .filter(|_| spare_node != spare.root())
        .ok_or(Unsupported("the spare node is not a node of the view"))?;
    refuse_windowed(live, Some(id))?;

    let siblings = &node(live, parent).children;
    let key = |tree: &AppTree, id: NodeId| tree.nodes[id.index() as usize].key.clone();
    let new_key = key(spare, spare_node);
    if let Some(new_key) = &new_key {
        let taken = |&other: &NodeId| other != id && key(live, other).as_ref() == Some(new_key);
        if siblings.iter().any(taken) {
            return Err(ReconcileError::DuplicateKey(new_key.clone()));
        }
    }
    let same_key = new_key.is_none() || new_key == key(live, id);
    let found = (same_key && kind_of(old) == kind_of(new)).then_some(id);
    let mut plan = Plan {
        parent,
        top: Top::Node {
            at: siblings
                .iter()
                .position(|&other| other == id)
                .expect("a child of its parent"),
            key: key(live, id).filter(|_| new_key.is_none()),
        },
        pairs: vec![Pair {
            spare: spare_node,
            live: found,
        }],
        removed: if found.is_none() {
            vec![id]
        } else {
            Vec::new()
        },
    };
    match_children(live, found, spare, spare_node, &mut plan)?;
    Ok(plan)
}

/// Write a validated plan, and return the live node of each spare node and
/// what panicked on the way.
fn apply(
    live: &mut AppTree,
    spare: &AppTree,
    plan: Plan,
) -> (HashMap<NodeId, NodeId>, PanicsBelow) {
    let new_purposes = purposes(spare, plan.pairs.iter().map(|pair| pair.spare));
    let old_purposes = purposes(live, plan.pairs.iter().filter_map(|pair| pair.live));

    let new_presses = presses(spare, plan.pairs.iter().map(|pair| pair.spare));
    let old_presses = presses(live, plan.pairs.iter().filter_map(|pair| pair.live));

    // What goes is freed first, so that what comes can take its slots.
    live.remove_nodes(&plan.removed);
    // An action that a node outside names keeps its handler, and a matched
    // node gets another one.
    let inside: HashSet<_> = plan.pairs.iter().filter_map(|pair| pair.live).collect();
    // Worked out once, however many of the matched nodes name the action.
    let mut named_outside = HashMap::new();
    let mut outside = |live: &AppTree, action: ActionId| {
        *named_outside.entry(action).or_insert_with(|| {
            let mut others = live.actions.namers(action);
            others.any(|id| !inside.contains(&id) && named_actions(live, id).contains(&action))
        })
    };
    // Handlers are moved, never compared.
    let mut taken = HashSet::new();
    let mut moves = Vec::new();
    let mut changed_actions = HashSet::new();
    for pair in &plan.pairs {
        let mut old = pair
            .live
            .map_or_else(Vec::new, |id| node_actions(live, id, &old_presses));
        old.retain(|&to| !outside(live, to) && taken.insert(to));
        for from in node_actions(spare, pair.spare, &new_presses) {
            let purpose = new_purposes.get(&from);
            let to = old
                .iter()
                .position(|to| old_purposes.get(to) == purpose)
                .map(|at| old.remove(at));
            moves.push((pair.spare, from, to));
        }
        for gone in old {
            live.actions.remove(gone);
            changed_actions.extend(pair.live);
        }
    }

    let mut nodes = HashMap::new();
    let mut inserted = HashSet::new();
    for pair in &plan.pairs {
        let id = pair.live.unwrap_or_else(|| {
            let node = node(spare, pair.spare);
            let spare_parent = node.parent.expect("below the spare root");
            let parent = nodes.get(&spare_parent).copied().unwrap_or(plan.parent);
            let id = live.alloc_and_attach(parent, node.kind.clone(), node.class.clone());
            inserted.insert(id);
            id
        });
        nodes.insert(pair.spare, id);
    }

    let mut actions = HashMap::new();
    for (from_node, from, to) in moves {
        let closure = spare.actions.get(from).expect("validated").clone();
        let to = match to {
            Some(to) => {
                live.actions.replace(to, closure);
                to
            }
            None => {
                let id = nodes[&from_node];
                let to = live.actions.register_local_action(closure);
                live.own_action(id, to);
                if let Some(purpose) = spare.actions.purpose(from) {
                    live.actions.set_purpose(to, purpose);
                }
                changed_actions.insert(id);
                to
            }
        };
        actions.insert(from, to);
    }

    let mut ids = Ids::new(nodes, actions);
    ids.inserted = inserted;
    ids.applying = true;
    let mut panics = Panics::new();
    for pair in &plan.pairs {
        let id = ids.nodes[&pair.spare];
        let changed = write_values(live, id, spare, pair.spare, &ids, &mut panics);
        if changed || changed_actions.contains(&id) {
            live.touch(id);
        }
    }

    let translate = |from: NodeId| {
        let children = &node(spare, from).children;
        children
            .iter()
            .map(|child| ids.nodes[child])
            .collect::<Vec<_>>()
    };
    match plan.top {
        Top::Children(spare_root) => {
            set_view_children(live, plan.parent, translate(spare_root));
        }
        Top::Node { at, key } => {
            let id = ids.nodes[&plan.pairs[0].spare];
            let mut order = node(live, plan.parent).children.clone();
            order.retain(|&other| other != id);
            order.insert(at, id);
            live.reorder_children(plan.parent, &order);
            if key.is_some() {
                live.nodes[id.index() as usize].key = key;
            }
        }
    }
    for pair in &plan.pairs {
        set_view_children(live, ids.nodes[&pair.spare], translate(pair.spare));
    }
    // Taken now, since a hook may remove nodes.
    let above: Vec<_> = std::iter::successors(live.get(plan.parent), |node| {
        node.parent.and_then(|parent| live.get(parent))
    })
    .map(|node| node.id)
    .collect();
    // Last, so that a hook reads the tree as the view left it, and children
    // first, so that it reads what the hooks below it have written.
    for pair in plan.pairs.iter().rev() {
        if let Some(hook) = &spare.nodes[pair.spare.index() as usize].after {
            let id = ids.nodes[&pair.spare];
            if let Err(message) = contain(|| (hook.0)(live, id, &ids)) {
                panics.push((id, message));
            }
        }
    }
    let panics = with_nodes_above(panics, spare, &ids.nodes, &above);
    (ids.nodes, panics)
}

/// Put the children of `parent` in the view's order, with those that a
/// renderer added behind them.
fn set_view_children(live: &mut AppTree, parent: NodeId, mut order: Vec<NodeId>) {
    let children = node(live, parent).children.iter().copied();
    let added: Vec<_> = children
        .filter(|&child| live.is_added_by_renderer(child))
        .collect();
    order.extend_from_slice(&added);
    live.reorder_children(parent, &order);
    // What they take from their owner may have been written just now.
    if !added.is_empty() {
        live.refresh_inherited_text(parent);
    }
}

/// List each panic with its node and the nodes above it. They are read from the
/// view, which the hooks cannot change. `above` are those that hold the view.
fn with_nodes_above(
    panics: Panics,
    spare: &AppTree,
    nodes: &HashMap<NodeId, NodeId>,
    above: &[NodeId],
) -> PanicsBelow {
    if panics.is_empty() {
        return Vec::new();
    }
    let from: HashMap<_, _> = nodes.iter().map(|(&from, &to)| (to, from)).collect();
    let chain = |id: NodeId| {
        let of_view = std::iter::successors(from.get(&id).copied(), |&from| {
            node(spare, from).parent.filter(|up| nodes.contains_key(up))
        });
        let of_view = of_view.map(|from| nodes[&from]);
        of_view.chain(above.iter().copied()).collect()
    };
    let listed = panics.into_iter();
    listed.map(|(id, message)| (chain(id), message)).collect()
}

fn node(tree: &AppTree, id: NodeId) -> &Node {
    tree.get(id).expect("a node of the plan")
}

pub(crate) type Kind<'a> = (Discriminant<NodeKind>, Option<&'a str>);

pub(crate) fn kind_of(node: &Node) -> Kind<'_> {
    let type_name = match &node.kind {
        NodeKind::Custom { type_name, .. } => Some(type_name.as_str()),
        _ => None,
    };
    (std::mem::discriminant(&node.kind), type_name)
}

fn match_children(
    live: &AppTree,
    live_parent: Option<NodeId>,
    spare: &AppTree,
    spare_parent: NodeId,
    plan: &mut Plan,
) -> Result<(), ReconcileError> {
    // What a renderer added is not the view's, so it is neither matched to a
    // node of the view nor removed. It goes when its owner goes.
    let children = live_parent.map_or(&[][..], |id| &node(live, id).children);
    let old = (children.iter().copied()).filter(|&id| !live.is_added_by_renderer(id));
    let mut keyed = HashMap::new();
    let mut unkeyed: HashMap<Kind, VecDeque<NodeId>> = HashMap::new();
    for id in old.clone() {
        match &live.nodes[id.index() as usize].key {
            Some(key) => {
                keyed.insert(key, id);
            }
            None => unkeyed
                .entry(kind_of(node(live, id)))
                .or_default()
                .push_back(id),
        }
    }

    let mut seen = HashSet::new();
    let mut matched = HashSet::new();
    for &from in &node(spare, spare_parent).children {
        let kind = kind_of(node(spare, from));
        let found = match &spare.nodes[from.index() as usize].key {
            Some(key) => {
                if !seen.insert(key) {
                    return Err(ReconcileError::DuplicateKey(key.clone()));
                }
                keyed
                    .get(key)
                    .copied()
                    .filter(|&id| kind_of(node(live, id)) == kind)
            }
            None => unkeyed.get_mut(&kind).and_then(VecDeque::pop_front),
        };
        matched.extend(found);
        plan.pairs.push(Pair {
            spare: from,
            live: found,
        });
        match_children(live, found, spare, from, plan)?;
    }
    plan.removed.extend(old.filter(|id| !matched.contains(id)));
    Ok(())
}

/// The actions a node names: a Button's press and the declared properties.
pub(crate) fn named_actions(tree: &AppTree, id: NodeId) -> Vec<ActionId> {
    let Some(found) = tree.get(id) else {
        return Vec::new();
    };
    let mut named: Vec<_> = press_of(found).into_iter().collect();
    if let NodeKind::Custom { props, .. } = &found.kind {
        let declared = declared_actions(props, facts(tree, id));
        named.extend(
            declared
                .into_iter()
                .filter_map(|(_, value)| parse::<ActionId>(value)),
        );
    }
    named
}

/// What an action is for: a name, and its position in the lists on the way.
type Purpose = (&'static str, Vec<usize>);

/// One step into a property: a member's name, or a position in an array.
#[derive(Clone, Copy)]
enum Segment<'a> {
    Member(&'a str),
    Item(usize),
}

/// Whether the declared `path` leads to `at`. A name may itself hold a `.` or
/// be a `*`, so the segments are compared and not their text.
fn leads_to(path: &str, at: &[Segment<'_>]) -> bool {
    let mut names = path.split('.');
    at.iter().all(|segment| match (segment, names.next()) {
        (Segment::Item(_), name) => name == Some("*"),
        (Segment::Member(member), name) => name == Some(*member) && *member != "*",
    }) && names.next().is_none()
}

/// Call `visit` for every value inside `value`, with the way to it. It does not
/// look inside a value `visit` takes.
fn walk<'a>(
    value: &'a serde_json::Value,
    at: &mut Vec<Segment<'a>>,
    visit: &mut impl FnMut(&[Segment<'a>], &'a serde_json::Value) -> Result<bool, ReconcileError>,
) -> Result<(), ReconcileError> {
    use serde_json::Value;
    let mut step = |segment, value: &'a Value| {
        at.push(segment);
        if !visit(at, value)? {
            walk(value, at, visit)?;
        }
        at.pop();
        Ok(())
    };
    match value {
        Value::Object(map) => map
            .iter()
            .try_for_each(|(name, value)| step(Segment::Member(name), value)),
        Value::Array(items) => (items.iter().enumerate())
            .try_for_each(|(index, value)| step(Segment::Item(index), value)),
        _ => Ok(()),
    }
}

/// The values in `props` that are declared to hold actions.
fn declared_actions<'a>(
    props: &'a serde_json::Value,
    facts: &Facts,
) -> Vec<(Purpose, &'a serde_json::Value)> {
    let mut found = Vec::new();
    if facts.action_props.is_empty() {
        return found;
    }
    let walked = walk(props, &mut Vec::new(), &mut |at, value| {
        let name = facts.action_props.iter().find(|name| leads_to(name, at));
        let indices = at.iter().filter_map(|segment| match segment {
            Segment::Item(index) => Some(*index),
            Segment::Member(_) => None,
        });
        found.extend(name.map(|&name| ((name, indices.collect()), value)));
        Ok(name.is_some())
    });
    debug_assert!(walked.is_ok());
    found
}

/// Change every value of `props` that `path` names.
fn change_at(props: &mut serde_json::Value, path: &str, change: &impl Fn(&mut serde_json::Value)) {
    let (name, rest) = path.split_once('.').unwrap_or((path, ""));
    let next = |value: &mut serde_json::Value| {
        if rest.is_empty() {
            change(value);
        } else {
            change_at(value, rest, change);
        }
    };
    if name == "*" {
        props.as_array_mut().into_iter().flatten().for_each(next);
    } else if let Some(value) = props.get_mut(name) {
        next(value);
    }
}

/// The press a `Button` names.
fn press_of(node: &Node) -> Option<ActionId> {
    match &node.kind {
        NodeKind::Button(button) => button.on_press,
        _ => None,
    }
}

/// The presses that these nodes name.
fn presses(tree: &AppTree, nodes: impl Iterator<Item = NodeId>) -> HashSet<ActionId> {
    nodes.filter_map(|id| press_of(node(tree, id))).collect()
}

/// The actions of a node: those it owns, and a Button's `on_press`, which is
/// registered before its node exists. A press belongs to the Button that names
/// it, not to a wrapper that owns everything registered below it, so one of
/// `named` is left to its Button.
fn node_actions(tree: &AppTree, id: NodeId, named: &HashSet<ActionId>) -> Vec<ActionId> {
    let press = press_of(node(tree, id));
    let mut actions = tree.actions.owned(id).to_vec();
    actions.retain(|action| !named.contains(action) || Some(*action) == press);
    if let Some(action) = press {
        if !actions.contains(&action) && tree.actions.contains(action) {
            actions.push(action);
        }
    }
    actions
}

/// What each action of these nodes is for: what was declared for it, or the
/// name under which a node refers to it.
fn purposes(
    tree: &AppTree,
    nodes: impl Iterator<Item = NodeId> + Clone,
) -> HashMap<ActionId, Purpose> {
    let mut found = HashMap::new();
    for id in nodes.clone() {
        match &node(tree, id).kind {
            NodeKind::Button(ButtonProps {
                on_press: Some(action),
                ..
            }) => {
                found.insert(*action, ("on_press", Vec::new()));
            }
            NodeKind::Custom { props, .. } => {
                for (purpose, value) in declared_actions(props, facts(tree, id)) {
                    if let Some(action) = parse(value) {
                        found.insert(action, purpose);
                    }
                }
            }
            _ => {}
        }
    }
    for id in nodes {
        for &action in tree.actions.owned(id) {
            if let Some(purpose) = tree.actions.purpose(action) {
                found.insert(action, (purpose, Vec::new()));
            }
        }
    }
    found
}

/// Refuse, before the first write, everything that could not be applied whole.
fn validate(live: &mut AppTree, spare: &AppTree, plan: &Plan) -> Result<(), ReconcileError> {
    use ReconcileError::Unsupported;

    check_references(spare, plan)?;
    let mut own_nodes = HashMap::new();
    let mut own_actions = HashMap::new();
    let purposes = purposes(spare, plan.pairs.iter().map(|pair| pair.spare));
    let presses = presses(spare, plan.pairs.iter().map(|pair| pair.spare));
    for pair in &plan.pairs {
        own_nodes.insert(pair.spare, pair.spare);
        let mut seen = HashSet::new();
        for action in node_actions(spare, pair.spare, &presses) {
            if spare.actions.get(action).is_none() {
                return Err(Unsupported("an action without a local handler"));
            }
            own_actions.insert(action, action);
            if !seen.insert(purposes.get(&action)) {
                return Err(Unsupported("two actions of one purpose on a node"));
            }
        }
        let windowed = spare.windowed_rows(pair.spare).is_some()
            || pair.live.is_some_and(|id| live.windowed_rows(id).is_some());
        if windowed {
            return Err(Unsupported("windowed rows"));
        }
    }
    // A view applied in part has handlers on the nodes that are left out.
    let elsewhere: HashSet<_> = match plan.top {
        Top::Children(_) => HashSet::new(),
        Top::Node { .. } => spare
            .nodes()
            .filter(|node| !own_nodes.contains_key(&node.id))
            .flat_map(|node| node_actions(spare, node.id, &HashSet::new()))
            .collect(),
    };
    if spare
        .actions
        .live_ids()
        .any(|id| !own_actions.contains_key(&id) && !elsewhere.contains(&id))
    {
        return Err(Unsupported("an action that no node of the view owns"));
    }

    // Translating every id to itself finds the ones that point elsewhere.
    let ids = Ids::new(own_nodes, own_actions);
    for pair in &plan.pairs {
        for item in &spare.nodes[pair.spare.index() as usize].attachments {
            if let Some(remap) = item.meta.remap {
                match contain(|| remap(&*item.value, &ids)) {
                    // Its destructor may read the live tree, borrowed here.
                    Ok(copy) => live.retire(copy),
                    Err(message) => {
                        let above = |&id: &NodeId| spare.get(id).and_then(|node| node.parent);
                        let at = std::iter::successors(Some(pair.spare), above).collect();
                        return Err(ReconcileError::Panicked { at, message });
                    }
                }
            }
        }
        match &node(spare, pair.spare).kind {
            NodeKind::Button(ButtonProps {
                on_press: Some(action),
                ..
            }) => {
                ids.action(*action);
            }
            NodeKind::Custom { props, .. } => {
                let facts = facts(spare, pair.spare);
                // Only what is inside an object can be declared.
                let members = props.as_object().filter(|_| !is_an_id(props));
                if members.is_none() && holds_an_id(props) {
                    return Err(Unsupported("an id in a property that is not declared"));
                }
                if members.is_none() {
                    continue;
                }
                let names = |paths: &[&str], at: &[Segment<'_>]| {
                    paths.iter().any(|path| leads_to(path, at))
                };
                walk(props, &mut Vec::new(), &mut |at, value| {
                    if names(facts.action_props, at) {
                        if !value.is_null() {
                            ids.action(declared(value)?);
                        }
                    } else if names(facts.node_props, at) {
                        if !value.is_null() {
                            ids.node(declared(value)?);
                        }
                    } else if is_an_id(value) {
                        return Err(Unsupported("an id in a property that is not declared"));
                    } else {
                        return Ok(false);
                    }
                    Ok(true)
                })?;
            }
            _ => {}
        }
    }
    if ids.unknown.get() {
        return Err(ReconcileError::UnknownId);
    }
    Ok(())
}

/// Refuse a reference that does not say which handler is meant: an action
/// that two Buttons name, or that is named under two property names.
fn check_references(spare: &AppTree, plan: &Plan) -> Result<(), ReconcileError> {
    use ReconcileError::Unsupported;

    let mut names = HashMap::new();
    let mut pressed = HashSet::new();
    for pair in &plan.pairs {
        let mut found = Vec::new();
        match &node(spare, pair.spare).kind {
            NodeKind::Button(ButtonProps {
                on_press: Some(action),
                ..
            }) => {
                if !pressed.insert(*action) {
                    return Err(Unsupported("one action named by two buttons"));
                }
                found.push((*action, "on_press"));
            }
            NodeKind::Custom { props, .. } => {
                for ((name, _), value) in declared_actions(props, facts(spare, pair.spare)) {
                    if !value.is_null() {
                        found.push((declared(value)?, name));
                    }
                }
            }
            _ => {}
        }
        for (action, name) in found {
            if names
                .insert(action, name)
                .is_some_and(|other| other != name)
            {
                return Err(Unsupported("one action under two property names"));
            }
        }
    }
    Ok(())
}

/// The id in a property that is declared to hold one.
fn declared<T: serde::de::DeserializeOwned>(
    value: &serde_json::Value,
) -> Result<T, ReconcileError> {
    parse(value).ok_or(ReconcileError::Unsupported(
        "a declared id that cannot be read",
    ))
}

fn facts(tree: &AppTree, id: NodeId) -> &'static Facts {
    tree.nodes[id.index() as usize]
        .facts
        .unwrap_or(&Facts::NONE)
}

fn parse<T: serde::de::DeserializeOwned>(value: &serde_json::Value) -> Option<T> {
    T::deserialize(value).ok()
}

/// Node and action ids are written the same way in JSON.
fn holds_an_id(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match value {
        Value::Object(map) => is_an_id(value) || map.values().any(holds_an_id),
        Value::Array(items) => items.iter().any(holds_an_id),
        _ => false,
    }
}

fn is_an_id(value: &serde_json::Value) -> bool {
    value.as_object().is_some_and(|map| {
        map.len() == 2 && map.contains_key("index") && map.contains_key("generation")
    })
}

/// The spare node's kind with live ids and the live node's own properties.
fn target_kind(live: Option<&NodeKind>, mut kind: NodeKind, facts: &Facts, ids: &Ids) -> NodeKind {
    match &mut kind {
        NodeKind::Button(button) => {
            button.on_press = button.on_press.map(|id| ids.action(id));
        }
        NodeKind::Custom { props, .. } => {
            if props.is_object() {
                for path in facts.action_props {
                    change_at(props, path, &|value| {
                        if let Some(id) = parse(value) {
                            *value = serde_json::json!(ids.action(id));
                        }
                    });
                }
                for path in facts.node_props {
                    change_at(props, path, &|value| {
                        if let Some(id) = parse(value) {
                            *value = serde_json::json!(ids.node(id));
                        }
                    });
                }
            }
            if let (Some(props), Some(NodeKind::Custom { props: old, .. })) =
                (props.as_object_mut(), live)
            {
                for name in facts.own_props {
                    if let Some(value) = old.get(*name) {
                        props.insert((*name).to_owned(), value.clone());
                    }
                }
            }
        }
        _ => {}
    }
    kind
}

/// Take `class` from the view and the component's `own` tokens from the live
/// node. The live class stays as it is while the view's other tokens do not
/// change, so that moving a token is not a difference.
fn keep_own_tokens(class: &mut StyleClass, live: &StyleClass, own: &[&str]) {
    let own = |token: &&str| own.contains(token);
    let rest = |class: &StyleClass| -> Vec<String> {
        let tokens = class.raw().split_whitespace().filter(|t| !own(t));
        tokens.map(str::to_owned).collect()
    };
    let new = rest(class);
    if new == rest(live) {
        *class = live.clone();
        return;
    }
    // Each kept token stays on its side of the others: one at the front, such
    // as a background that a later token overrides, must not move to the end.
    let tokens: Vec<_> = live.raw().split_whitespace().collect();
    let front = tokens.iter().take_while(|t| own(t)).count();
    let merged: Vec<&str> = tokens[..front]
        .iter()
        .copied()
        .chain(new.iter().map(String::as_str))
        .chain(tokens[front..].iter().copied().filter(own))
        .collect();
    class.set_raw(&merged.join(" "));
}

/// As [`keep_own_tokens`], for tokens that are the component's only in front.
fn keep_leading_tokens(class: &mut StyleClass, live: &StyleClass, own: &[&str]) {
    fn split<'a>(class: &'a StyleClass, own: &[&str]) -> (Vec<&'a str>, Vec<&'a str>) {
        let mut tokens: Vec<_> = class.raw().split_whitespace().collect();
        let front = tokens.iter().take_while(|t| own.contains(*t)).count();
        let rest = tokens.split_off(front);
        (tokens, rest)
    }
    let (front, old) = split(live, own);
    let (_, new) = split(class, own);
    if new == old {
        *class = live.clone();
        return;
    }
    let merged = [front, new].concat().join(" ");
    class.set_raw(&merged);
}

/// Keep the live text where it is the component's own. A field also keeps it,
/// with its selection, while it is composing or the view gives the same text.
/// Another text takes over the selection, as far as it reaches.
fn keep_text(live: &AppTree, id: NodeId, kind: &mut NodeKind, facts: &Facts) {
    match (kind, live.get(id).map(|node| &node.kind)) {
        (NodeKind::TextField(new), Some(NodeKind::TextField(old))) => {
            if facts.own_text || live.is_composing(id) || new.value == old.value {
                new.value.clone_from(&old.value);
                new.caret = old.caret;
                new.anchor = old.anchor;
            } else {
                new.caret = clamp_to_char_boundary(&new.value, old.caret);
                new.anchor = old
                    .anchor
                    .map(|anchor| clamp_to_char_boundary(&new.value, anchor))
                    .filter(|&anchor| anchor != new.caret);
            }
        }
        (
            NodeKind::Custom { type_name, props },
            Some(NodeKind::Custom {
                type_name: old_name,
                props: old,
            }),
        ) if type_name == "textarea" && old_name == type_name && live.is_composing(id) => {
            if let Some(props) = props.as_object_mut() {
                for key in ["value", "caret", "anchor", "preferred_column"] {
                    match old.get(key) {
                        Some(value) => props.insert(key.to_owned(), value.clone()),
                        None => props.remove(key),
                    };
                }
            }
        }
        (NodeKind::Text(new), Some(NodeKind::Text(old))) if facts.own_text => {
            new.content.clone_from(&old.content);
        }
        (NodeKind::Button(new), Some(NodeKind::Button(old))) if facts.own_text => {
            new.label.clone_from(&old.label);
        }
        _ => {}
    }
}

/// Write what differs between one spare node and its live node.
fn write_values(
    live: &mut AppTree,
    id: NodeId,
    spare: &AppTree,
    from: NodeId,
    ids: &Ids,
    panics: &mut Panics,
) -> bool {
    let index = id.index() as usize;
    let inserted = ids.is_inserted(id);
    let new = node(spare, from);
    let new_slot = &spare.nodes[from.index() as usize];
    let facts = facts(spare, from);
    // What it names is noted again once it is written.
    live.forget_names(id);
    let old = node(live, id);
    let mut changed = false;

    let mut class = new.class.clone();
    if !inserted && !facts.own_classes.is_empty() {
        keep_own_tokens(&mut class, &old.class, facts.own_classes);
    }
    if !inserted && !facts.own_leading_classes.is_empty() {
        keep_leading_tokens(&mut class, &old.class, facts.own_leading_classes);
    }
    if !inserted {
        match &new.kind {
            NodeKind::TextField(field) => {
                let decided = (!facts.own_text).then(|| field.value.clone());
                live.hold_text(id, decided);
            }
            NodeKind::Custom { type_name, props } if type_name == "textarea" => {
                let decided = (!facts.own_props.contains(&"value"))
                    .then(|| props["value"].as_str().map(str::to_owned))
                    .flatten();
                live.hold_text(id, decided);
            }
            _ => {}
        }
    }
    let shown = |live: &AppTree| {
        let old = (!inserted).then(|| &node(live, id).kind);
        let mut kind = target_kind(old, new.kind.clone(), facts, ids);
        if !inserted {
            keep_text(live, id, &mut kind, facts);
        }
        kind
    };
    let mut kind = shown(live);
    if let Some(hook) = new_slot.before.as_ref().filter(|_| !inserted) {
        if let Err(message) = contain(|| (hook.0)(live, id, &mut kind)) {
            // The hook may have stopped halfway.
            kind = shown(live);
            panics.push((id, message));
        }
    }
    let old = node(live, id);
    // Parents are written first, so text inherits from the new classes.
    let resolved = live
        .resolve_style(old.parent, &kind, &class)
        .unwrap_or_default();
    let rewritten = matches!(
        (&old.kind, &kind),
        (NodeKind::TextField(old), NodeKind::TextField(new)) if old.value != new.value
    );
    if rewritten {
        live.count_text_change(id);
    }
    let old = live.get_mut(id).expect("a node of the plan");
    let repaints_cells = handed_down(&old.kind, &old.resolved) != handed_down(&kind, &resolved);
    if old.kind != kind {
        old.kind = kind;
        changed = true;
    }
    if old.class != class {
        old.class = class;
        changed = true;
    }
    if old.resolved != resolved {
        old.resolved = resolved;
        changed = true;
    }
    if repaints_cells && !inserted {
        live.repaint_cells(id);
    }

    let slot = &mut live.nodes[index];
    if slot.direction != new_slot.direction {
        slot.direction = new_slot.direction;
        changed = true;
    }
    let reselected = slot.selectable != new_slot.selectable;
    if reselected {
        slot.selectable = new_slot.selectable;
        changed = true;
    }
    if slot.field != new_slot.field {
        slot.field = new_slot.field;
        changed = true;
    }
    let runs = |text: &Option<Box<crate::rich_text::RichText>>| {
        text.as_ref().map(|text| {
            let runs = text.runs().map(|(run, style)| (run.to_owned(), style));
            runs.collect::<Vec<_>>()
        })
    };
    if runs(&slot.rich_text) != runs(&new_slot.rich_text) {
        slot.rich_text = new_slot.rich_text.clone();
        changed = true;
    }
    slot.key = new_slot.key.clone();
    slot.facts = new_slot.facts;
    let declared = spare.declared_transform(from).expect("a node of the plan");
    let animated = live.animated_transform(id).expect("a node of the plan");
    changed |= live.write_transform(id, declared, animated);
    live.note_names(id);
    if reselected {
        live.touch_selectable_heirs(id);
    }
    // Not a change: nothing that is shown differs.
    #[cfg(debug_assertions)]
    {
        live.nodes[index].meta.clone_from(&new_slot.meta);
    }
    changed | write_attachments(live, id, &new_slot.attachments, ids, panics)
}

fn write_attachments(
    live: &mut AppTree,
    id: NodeId,
    new: &[Attachment],
    ids: &Ids,
    panics: &mut Panics,
) -> bool {
    let index = id.index() as usize;
    let mut old = std::mem::take(&mut live.nodes[index].attachments);
    let mut items = Vec::with_capacity(new.len());
    let mut changed = false;
    for item in new {
        let same = |other: &Attachment| {
            other.kind == item.kind && (*other.value).type_id() == (*item.value).type_id()
        };
        let current = old.iter().position(same).map(|at| old.remove(at).value);
        let copy = match item.meta.remap {
            Some(remap) => contain(|| remap(&*item.value, ids)),
            None => Ok(item.value.clone()),
        };
        let mut value = match copy {
            Ok(value) => value,
            Err(message) => {
                // Left out: the old one holds what the last view said.
                panics.push((id, message));
                changed |= current.is_some();
                live.retire(current);
                continue;
            }
        };
        match current {
            Some(current) => {
                let equal = item.meta.own
                    || contain(|| (item.meta.equal)(&*current, &*value)).unwrap_or_else(
                        |message| {
                            panics.push((id, message));
                            false
                        },
                    );
                if equal {
                    live.retire(std::mem::replace(&mut value, current));
                } else {
                    live.retire(current);
                    changed = true;
                }
            }
            None => changed = true,
        }
        let mut meta = item.meta.clone();
        meta.from_view = true;
        items.push(Attachment {
            kind: item.kind,
            value,
            meta,
        });
    }
    for item in old {
        if item.meta.from_view {
            live.retire(item.value);
            changed = true;
        } else {
            // Added while running, so it is not the view's to remove.
            items.push(item);
        }
    }
    live.nodes[index].attachments = items;
    changed
}
