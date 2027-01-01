//! Input routed to an ordinary view by its lowering layer.
//! The platform supplies events and the viewport width. Core chooses which
//! events it consumes and which elements need to be updated.

use mikui_runtime::{view_geometry::ElementAttributes, AccessRole, AppTree, NodeId};
use std::time::Duration;

/// Structural content with its own element semantics. It must not acquire
/// a synthetic focus stop from a host's default accessibility projection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Passive;

/// A drag surface whose main axis runs from the bottom to the top. A host
/// gives [`ViewEvent::Drag`] the height as `width` and the fraction from the
/// bottom for it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VerticalDrag;

/// An inert part of a roving control can block pointer activation while
/// leaving keyboard focus on the active member of the group.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PreservePointerFocus;

/// On the root of a group: its members take the focus as elements with a
/// tabindex do in a browser. A disabled member can hold it, and the view hears
/// [`ViewEvent::Focus`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TabindexFocus;

/// On a View: a stop of the Tab key and nothing else, as a shown tab panel is.
/// It hears no input and gets no hit target.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TabStopOnly;

/// Non-interactive feedback above an input surface leaves the underlying
/// pointer targets reachable. Canvas already hit-tests only controls.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PointerTransparent;

/// Block text without paragraph or heading semantics.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BlockText;

/// Phrasing semantics for ordinary elements with inline content.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InlineElement {
    Keyboard,
    Span,
}

pub(crate) fn contains_control(tree: &AppTree, root: NodeId) -> bool {
    let mut pending = tree
        .get(root)
        .into_iter()
        .flat_map(|node| node.children.iter().copied())
        .collect::<Vec<_>>();
    while let Some(id) = pending.pop() {
        let Some(node) = tree.get(id) else { continue };
        let semantics = mikui_runtime::tree_access_semantics(tree, node);
        // An interactive container cannot wrap another control, even if it is disabled.
        if matches!(
            semantics.role,
            AccessRole::Button
                | AccessRole::Link
                | AccessRole::TextField
                | AccessRole::Textarea
                | AccessRole::Checkbox(_)
                | AccessRole::Slider
                | AccessRole::ToggleButton(_)
                | AccessRole::Radio(_)
                | AccessRole::ComboBox
                | AccessRole::RadioGroup
        ) || semantics.focusable
            || !semantics.actions.is_empty()
            || ViewInput::interactive(tree, id)
            || tree.presentation::<ContainsLink>(id).is_some()
        {
            return true;
        }
        pending.extend(node.children.iter().copied());
    }
    false
}

/// A composite that owns native navigation inside its own rendered subtree.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContainsLink;

/// Use native button semantics while preserving the view's named parts.
pub(crate) fn button_view(
    tree: &mut AppTree,
    root: NodeId,
    name: &str,
    callback: std::rc::Rc<dyn Fn()>,
) {
    use mikui_runtime::view_geometry::ElementAttributes;
    crate::headless::button::PressAction::bind(tree, root, name, callback);
    let mut attrs = tree
        .presentation::<ElementAttributes>(root)
        .cloned()
        .unwrap_or_default();
    attrs
        .0
        .retain(|(key, _)| !matches!(*key, "role" | "tabindex" | "aria-label"));
    attrs.0.extend([
        ("role", "button".into()),
        ("tabindex", "0".into()),
        ("aria-label", name.into()),
    ]);
    tree.set_presentation(root, attrs);
}

/// Let a native link own activation of a view with passive content.
pub(crate) fn link_view(tree: &mut AppTree, root: NodeId, name: &str, href: &str, new_tab: bool) {
    crate::headless::link::Link {
        name: name.into(),
        href: href.into(),
        new_tab,
    }
    .bind(tree, root);
}

/// A non-interactive element that transfers a completed click to an editor.
/// Keep its own hit identity so the initial press never starts a caret drag.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct EditorLabel(pub NodeId);

impl mikui_runtime::reconcile::RemapIds for EditorLabel {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self(ids.node(self.0))
    }
}

pub fn editor_target(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    if let Some(target) = tree.binding::<EditorLabel>(id) {
        return tree.get(target.0).map(|node| node.id);
    }
    let target = super::label::associated_control(tree, id)?;
    let access = mikui_runtime::tree_access_semantics(tree, tree.get(target)?);
    matches!(access.role, AccessRole::TextField | AccessRole::Textarea).then_some(target)
}

/// A single real text editor whose presentation is projected onto sibling
/// elements. A label can additionally place the caret at a logical position.
/// Hosts forward element events and dispatch callbacks after releasing borrows.
#[derive(Clone)]
pub struct EditorProjection {
    pub editor: NodeId,
    pub surface: NodeId,
    pub labels: Vec<NodeId>,
    root: NodeId,
    edit: fn(&mut AppTree, NodeId, EditorInput<'_>),
    pending: std::rc::Rc<PendingEditor>,
}

/// Editor operations that need the projected control's selection rules.
pub enum EditorInput<'a> {
    Insert(&'a str),
    Arrow {
        left: bool,
        extend: bool,
    },
    /// A tool's write: `text` replaces `range`, an `(anchor, caret)`, or else
    /// the selection. Empty text deletes it. During a composition the result
    /// is held. `taken` turns false when the control's own rules take nothing
    /// of the text.
    Replace {
        range: Option<(usize, usize)>,
        text: &'a str,
        taken: &'a std::cell::Cell<bool>,
    },
}

#[derive(Default)]
struct PendingEditor {
    position: std::cell::Cell<Option<usize>>,
    notify: std::cell::Cell<Option<Box<dyn FnOnce()>>>,
}

impl PartialEq for EditorProjection {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.pending, &other.pending)
    }
}

impl EditorProjection {
    pub(crate) fn bind(
        tree: &mut AppTree,
        root: NodeId,
        surface: NodeId,
        editor: NodeId,
        labels: Vec<NodeId>,
        edit: fn(&mut AppTree, NodeId, EditorInput<'_>),
    ) {
        // The entire surface takes focus. Only a label places the caret.
        for &label in labels.iter().chain(std::iter::once(&surface)) {
            tree.set_binding(label, EditorLabel(editor));
        }
        let projection = Self {
            root,
            edit,
            editor,
            surface,
            labels,
            pending: Default::default(),
        };
        tree.set_binding(editor, projection.clone());
        tree.set_binding(root, projection);
    }

    /// The element that shows what the editor holds. The editor itself can be
    /// transparent, so a host takes its frame from here.
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// A projected editor consumes even a rejected insertion. A host must
    /// only run its default editing behavior if this returns false.
    pub fn edit(tree: &mut AppTree, editor: NodeId, input: EditorInput<'_>) -> bool {
        let Some(binding) = tree.binding::<Self>(editor) else {
            return false;
        };
        (binding.edit)(tree, binding.root, input);
        true
    }

    pub fn activate(tree: &AppTree, editor: NodeId, label: NodeId) {
        if let Some(projection) = tree.binding::<Self>(editor) {
            projection
                .pending
                .position
                .set(projection.labels.iter().position(|&id| id == label));
        }
    }

    pub(crate) fn take_position(&self) -> Option<usize> {
        self.pending.position.take()
    }

    pub(crate) fn notify(&self, action: impl FnOnce() + 'static) {
        self.pending.notify.set(Some(Box::new(action)));
    }

    pub fn take_notification(tree: &AppTree, root: NodeId) -> Option<Box<dyn FnOnce()>> {
        tree.binding::<Self>(root)?.pending.notify.take()
    }
}

/// The name of an arrow, `Home` or `End` held with shift. A host offers this
/// one first, and the plain name when nothing takes it.
pub fn shifted_key(key: &str) -> Option<&'static str> {
    Some(match key {
        "ArrowUp" => "Shift+ArrowUp",
        "ArrowDown" => "Shift+ArrowDown",
        "ArrowLeft" => "Shift+ArrowLeft",
        "ArrowRight" => "Shift+ArrowRight",
        "Home" => "Shift+Home",
        "End" => "Shift+End",
        _ => return None,
    })
}

#[derive(Clone, Copy)]
pub enum ViewEvent<'a> {
    Activate(NodeId),
    Key(NodeId, &'a str),
    /// The user moved the focus to this member of a [`TabindexFocus`] group:
    /// a press, a completed tap or Tab.
    Focus(NodeId),
    /// A secondary press is about to give this member the focus. A group that
    /// chooses on [`ViewEvent::Focus`] takes the focus here and chooses
    /// nothing, so that the [`ViewEvent::Focus`] is not heard.
    SecondaryPress(NodeId),
    /// Continuous pointer position along a view's main axis, as a fraction of
    /// its length (`width`): from the inline start, or from the bottom of a
    /// [`VerticalDrag`] surface. A host need not clamp it to the view.
    Drag {
        surface: NodeId,
        fraction: f32,
        width: f32,
        start: bool,
    },
    /// A value given to one control, such as by assistive technology.
    Value(NodeId, f32),
    Swipe {
        dx: f32,
        dy: f32,
    },
    Resize,
    Tick,
}

/// Request a single delayed Tick after a control action. A newer request
/// supersedes an older one, and removing the view invalidates the ticket.
#[derive(Clone)]
pub struct DelayedTick {
    token: std::rc::Rc<std::cell::Cell<bool>>,
    elapsed: std::rc::Rc<std::cell::Cell<Duration>>,
    pub delay: Duration,
    passive: bool,
}
impl PartialEq for DelayedTick {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.token, &other.token)
    }
}
impl DelayedTick {
    pub(crate) fn request(tree: &mut AppTree, root: NodeId, delay: Duration) {
        Self::request_with_policy(tree, root, delay, false);
    }

    /// Schedule a passive visual or status update independent of enabled input.
    pub(crate) fn request_passive(tree: &mut AppTree, root: NodeId, delay: Duration) {
        Self::request_with_policy(tree, root, delay, true);
    }

    /// Continue a timer using the current ticket's dispatch policy.
    pub(crate) fn continue_after(tree: &mut AppTree, root: NodeId, delay: Duration) {
        let passive = tree
            .binding::<Self>(root)
            .is_some_and(|ticket| ticket.passive);
        Self::request_with_policy(tree, root, delay, passive);
    }

    fn request_with_policy(tree: &mut AppTree, root: NodeId, delay: Duration, passive: bool) {
        tree.set_binding(
            root,
            Self {
                token: std::rc::Rc::new(std::cell::Cell::new(true)),
                delay,
                elapsed: std::rc::Rc::new(std::cell::Cell::new(delay)),
                passive,
            },
        );
    }
    pub fn take(tree: &AppTree, root: NodeId) -> Option<Self> {
        let ticket = tree.binding::<Self>(root)?;
        ticket.token.replace(false).then(|| ticket.clone())
    }
    /// Record the host's monotonic clock delta on this ticket only. A
    /// superseded timer cannot advance the newly requested interval.
    pub fn record_elapsed(&self, elapsed: Duration) {
        self.elapsed.set(elapsed);
    }
    pub fn elapsed(&self) -> Duration {
        self.elapsed.get()
    }
    pub fn current(&self, tree: &AppTree, root: NodeId) -> bool {
        tree.binding::<Self>(root) == Some(self)
    }
}

/// Opt in to projection when direct children change visibility at the same
/// viewport width. Unrelated class, content and theme updates stay passive.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct ObserveVisibility(Vec<bool>);

#[derive(Clone)]
pub struct ViewInput {
    pub controls: Vec<NodeId>,
    /// Ordinary views that accept activation directly. Native controls
    /// retain their own focus and keyboard behavior.
    pub interactive: Vec<NodeId>,
    pub(crate) focus: Option<NodeId>,
    pub drag_surface: Option<NodeId>,
    pub swipe_surface: Option<NodeId>,
    pub outputs: Vec<NodeId>,
    pub interval: Option<Duration>,
    // A newly mounted view needs an initial projection even if the host
    // viewport has not changed since its previous frame.
    pub(crate) projected_width: Option<f32>,
    // Child identity and order can change without a resize. A descendant's
    // own text or enabled state must not invalidate this projection.
    pub(crate) observe_children: NodeId,
    pub(crate) projected_children: Vec<NodeId>,
    pub(crate) handle: fn(&mut AppTree, NodeId, ViewEvent<'_>, f32) -> bool,
}

impl mikui_runtime::reconcile::RemapIds for ViewInput {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        let all = |list: &[NodeId]| list.iter().map(|&id| ids.node(id)).collect();
        Self {
            controls: all(&self.controls),
            interactive: all(&self.interactive),
            outputs: all(&self.outputs),
            projected_children: all(&self.projected_children),
            focus: self.focus.map(|id| ids.node(id)),
            drag_surface: self.drag_surface.map(|id| ids.node(id)),
            swipe_surface: self.swipe_surface.map(|id| ids.node(id)),
            observe_children: ids.node(self.observe_children),
            ..self.clone()
        }
    }
}

impl PartialEq for ViewInput {
    fn eq(&self, other: &Self) -> bool {
        self.controls == other.controls
            && self.interactive == other.interactive
            && self.focus == other.focus
            && self.drag_surface == other.drag_surface
            && self.swipe_surface == other.swipe_surface
            && self.outputs == other.outputs
            && self.interval == other.interval
            && self.projected_width == other.projected_width
            && self.observe_children == other.observe_children
            && self.projected_children == other.projected_children
            && std::ptr::fn_addr_eq(self.handle, other.handle)
    }
}

impl ViewInput {
    fn is_disabled(tree: &AppTree, root: NodeId) -> bool {
        tree.presentation::<ElementAttributes>(root)
            .is_some_and(|attributes| {
                attributes
                    .0
                    .iter()
                    .any(|(name, value)| *name == "aria-disabled" && value == "true")
            })
    }

    pub fn interactive(tree: &AppTree, target: NodeId) -> bool {
        if crate::headless::button::PressAction::enabled(tree, target).is_some() {
            return true;
        }
        if tree
            .binding::<crate::headless::link::Link>(target)
            .is_some()
        {
            return !tree.inherits_disabled(target);
        }
        if super::overlay::routed(tree, target)
            && matches!(
                tree.get(target).map(|n| &n.kind),
                Some(mikui_runtime::NodeKind::View(_))
            )
        {
            return !tree.inherits_disabled(target);
        }
        Self::owner(tree, target, false)
            .and_then(|root| tree.binding::<Self>(root))
            .is_some_and(|input| input.interactive.contains(&target))
    }

    /// A view with its own handler whose `members` are in one group, the first
    /// being the tab stop.
    #[doc(hidden)]
    pub fn group(
        root: NodeId,
        members: Vec<NodeId>,
        handle: fn(&mut AppTree, NodeId, ViewEvent<'_>, f32) -> bool,
    ) -> Self {
        Self {
            controls: members.clone(),
            focus: members.first().copied(),
            outputs: members.clone(),
            interactive: members,
            drag_surface: None,
            swipe_surface: None,
            interval: None,
            projected_width: None,
            observe_children: root,
            projected_children: Vec::new(),
            handle,
        }
    }

    /// Move the tab stop of a [`ViewInput::group`].
    #[doc(hidden)]
    pub fn set_focus(&mut self, member: NodeId) {
        self.focus = Some(member);
    }

    /// Whether this member may hold the keyboard focus. In a [`TabindexFocus`]
    /// group a member that is itself `aria-disabled` may.
    pub fn may_focus(tree: &AppTree, target: NodeId) -> bool {
        let grouped = Self::owner(tree, target, false).is_some_and(|root| {
            tree.presentation::<TabindexFocus>(root).is_some()
                && tree
                    .binding::<Self>(root)
                    .is_some_and(|input| input.interactive.contains(&target))
        });
        grouped || Self::interactive(tree, target) && !Self::is_disabled(tree, target)
    }

    /// The current tab stop in an explicitly managed group of views.
    pub fn focus_target(tree: &AppTree, target: NodeId) -> Option<NodeId> {
        if crate::headless::button::PressAction::enabled(tree, target).is_some() {
            return Some(target);
        }
        if super::overlay::routed(tree, target) {
            if tree.inherits_disabled(target) {
                return None;
            }
            return super::overlay::routed_focus(tree, target);
        }
        let root = Self::owner(tree, target, false)?;
        let input = tree.binding::<Self>(root)?;
        // Native buttons can share a binding with roving views. Activating
        // a native button must not transfer focus into the group.
        if !input.interactive.contains(&target)
            && matches!(tree.get(target)?.kind, mikui_runtime::NodeKind::Button(_))
        {
            return None;
        }
        input
            .focus
            .filter(|id| input.interactive.contains(id) && tree.get(*id).is_some())
    }

    fn children<'a>(&self, tree: &'a AppTree) -> &'a [NodeId] {
        tree.get(self.observe_children)
            .map_or(&[], |node| node.children.as_slice())
    }

    fn is_current(&self, tree: &AppTree, root: NodeId, width: f32) -> bool {
        self.projected_width == Some(width)
            && self.children(tree) == self.projected_children
            && tree
                .binding::<ObserveVisibility>(root)
                .is_none_or(|snapshot| {
                    self.projected_children
                        .iter()
                        .map(|&id| tree.is_hidden_at_viewport(id, width))
                        .eq(snapshot.0.iter().copied())
                })
    }

    /// Reproject responsive views when their width or direct child list changes.
    pub fn resize_all(tree: &mut AppTree, width: f32) {
        let roots = tree
            .nodes()
            .filter_map(|node| {
                let input = tree.binding::<Self>(node.id)?;
                (!input.is_current(tree, node.id, width)).then_some(node.id)
            })
            .collect::<Vec<_>>();
        for root in roots {
            Self::dispatch(tree, root, ViewEvent::Resize, width);
        }
    }

    pub fn dispatch(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, width: f32) -> bool {
        if tree.inherits_disabled(root) || Self::is_disabled(tree, root) {
            let passive_tick = matches!(event, ViewEvent::Tick)
                && tree
                    .binding::<DelayedTick>(root)
                    .is_some_and(|ticket| ticket.passive);
            if !passive_tick {
                return false;
            }
        }
        let Some(input) = tree.binding::<Self>(root) else {
            return false;
        };
        let handle = input.handle;
        if let ViewEvent::Focus(member) | ViewEvent::SecondaryPress(member) = event {
            // A move the view asked for must not come back to it.
            if tree.presentation::<TabindexFocus>(root).is_none()
                || input.focus == Some(member)
                || !input.interactive.contains(&member)
                || tree.inherits_disabled(member)
            {
                return false;
            }
        }
        if matches!(event, ViewEvent::Resize) {
            if input.is_current(tree, root, width) {
                return false;
            }
            let mut projected = input.clone();
            projected.projected_width = Some(width);
            projected.projected_children = input.children(tree).to_vec();
            if tree.binding::<ObserveVisibility>(root).is_some() {
                let hidden = projected
                    .projected_children
                    .iter()
                    .map(|&id| tree.is_hidden_at_viewport(id, width))
                    .collect();
                tree.set_binding(root, ObserveVisibility(hidden));
            }
            tree.set_binding(root, projected);
        }
        handle(tree, root, event, width)
    }

    /// Find a binding on a live ancestor, keeping nested views independent.
    pub fn owner(tree: &AppTree, target: NodeId, swipe: bool) -> Option<NodeId> {
        if tree.inherits_disabled(target) {
            return None;
        }
        let mut current = tree.get(target)?.parent;
        while let Some(id) = current {
            if let Some(input) = tree.binding::<Self>(id) {
                if (swipe && input.swipe_surface == Some(target))
                    || (!swipe && input.controls.contains(&target))
                {
                    return (!Self::is_disabled(tree, id)).then_some(id);
                }
            }
            current = tree.get(id)?.parent;
        }
        None
    }
}

/// A view can consume held shortcuts without replaying the initial action.
/// Editors and keys without a matching shortcut keep normal platform repeat.
#[derive(Clone, Copy)]
pub(crate) struct RepeatPolicy(pub fn(&AppTree, NodeId, NodeId, &str) -> bool);
impl PartialEq for RepeatPolicy {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}
impl ViewInput {
    pub fn consume_repeat(tree: &AppTree, target: NodeId, key: &str) -> bool {
        Self::owner(tree, target, false).is_some_and(|root| {
            tree.binding::<RepeatPolicy>(root)
                .is_some_and(|policy| (policy.0)(tree, root, target, key))
        })
    }
}

/// One-shot effects from a retained view. The host applies focus after
/// projection and calls application code outside its tree borrow.
#[derive(Clone, Default)]
pub struct ViewResponse(std::rc::Rc<PendingResponse>);
#[derive(Default)]
struct PendingResponse {
    focus: std::cell::Cell<Option<NodeId>>,
    overlay_changed: std::cell::Cell<bool>,
    notify: std::cell::Cell<Option<Box<dyn FnOnce()>>>,
}
impl PartialEq for ViewResponse {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0)
    }
}
impl ViewResponse {
    pub(crate) fn focus(&self, id: NodeId) {
        self.0.focus.set(Some(id));
    }
    pub(crate) fn overlay_changed(&self) {
        self.0.overlay_changed.set(true);
    }
    pub(crate) fn notify(&self, callback: impl FnOnce() + 'static) {
        self.0.notify.set(Some(Box::new(callback)));
    }
    pub fn take_focus(&self) -> Option<NodeId> {
        self.0.focus.take()
    }
    pub fn take_overlay_change(&self) -> bool {
        self.0.overlay_changed.take()
    }
    pub fn take_notification(&self) -> Option<Box<dyn FnOnce()>> {
        self.0.notify.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_runtime::view_geometry::DisabledScope;

    #[test]
    fn a_passive_timer_does_not_enable_disabled_input_or_ordinary_timers() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let owner = tree.push_view(root, "").unwrap();
        tree.set_presentation(root, DisabledScope);
        tree.set_binding(
            owner,
            ViewInput {
                controls: vec![],
                interactive: vec![],
                focus: None,
                drag_surface: None,
                swipe_surface: None,
                outputs: vec![],
                interval: None,
                projected_width: None,
                observe_children: owner,
                projected_children: vec![],
                handle: |_, _, _, _| true,
            },
        );
        tree.declare_ids::<ViewInput>(owner);
        DelayedTick::request(&mut tree, owner, Duration::ZERO);
        assert!(DelayedTick::take(&tree, owner).is_some());
        assert!(!ViewInput::dispatch(
            &mut tree,
            owner,
            ViewEvent::Tick,
            840.
        ));

        DelayedTick::request_passive(&mut tree, owner, Duration::ZERO);
        assert!(DelayedTick::take(&tree, owner).is_some());
        assert!(!ViewInput::dispatch(
            &mut tree,
            owner,
            ViewEvent::Key(owner, "Enter"),
            840.,
        ));
        assert!(ViewInput::dispatch(&mut tree, owner, ViewEvent::Tick, 840.));
    }

    fn heard(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
        matches!(event, ViewEvent::Focus(_)) && tree.get(root).is_some()
    }

    #[test]
    fn a_disabled_member_holds_the_focus_only_in_a_marked_group() {
        use mikui_runtime::view_geometry::DisabledScope;
        let disabled = || ElementAttributes(vec![("aria-disabled", "true".into())]);
        let mut tree = AppTree::new();
        let scope = tree.push_view(tree.root(), "").unwrap();
        let root = tree.push_view(scope, "").unwrap();
        let first = tree.push_view(root, "").unwrap();
        let second = tree.push_view(root, "").unwrap();
        tree.set_presentation(second, disabled());
        tree.set_binding(root, ViewInput::group(root, vec![first, second], heard));
        let may = |tree: &AppTree| [first, second].map(|id| ViewInput::may_focus(tree, id));
        assert_eq!(may(&tree), [true, false]);
        assert!(!ViewInput::dispatch(
            &mut tree,
            root,
            ViewEvent::Focus(second),
            0.
        ));

        tree.set_presentation(root, TabindexFocus);
        assert_eq!(may(&tree), [true, true]);
        let focus =
            |tree: &mut AppTree, id| ViewInput::dispatch(tree, root, ViewEvent::Focus(id), 0.);
        assert!(focus(&mut tree, second));
        assert!(!focus(&mut tree, first), "the move the view asked for");
        assert!(!focus(&mut tree, scope), "not a member");

        tree.set_presentation(root, disabled());
        assert_eq!(may(&tree), [false, false]);
        assert!(!focus(&mut tree, second));
        tree.set_presentation(root, ElementAttributes(Vec::new()));
        tree.set_presentation(scope, DisabledScope);
        assert_eq!(may(&tree), [false, false]);
        assert!(!focus(&mut tree, second));
    }

    #[test]
    fn arrows_and_the_ends_have_a_shifted_name() {
        for name in [
            "ArrowUp",
            "ArrowDown",
            "ArrowLeft",
            "ArrowRight",
            "Home",
            "End",
        ] {
            assert_eq!(shifted_key(name), Some(&*format!("Shift+{name}")));
        }
        assert_eq!(shifted_key("Enter"), None);
        assert_eq!(shifted_key("PageUp"), None);
    }
}
