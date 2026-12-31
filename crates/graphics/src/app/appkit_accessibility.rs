mod selection;
mod text_field;

#[cfg(test)]
use super::menubar::accessibility as menus;
use super::native_routes::{dispatch_action, dispatch_of, is_panel, routes, Dispatch, PressRoute};
#[cfg(test)]
use super::overlay_accessibility::PartKind;
use super::overlay_accessibility::{self, Hits};
use super::text_requests::TextWrite;
use super::{WalkSnapshot, WgpuApp};
use crate::components::navigation_menu::retained::{props, CONTROL, MENU};
use mikui_a11y::native::{
    HostActions, NativeAction, NativeNodeId, NativeProjection, NativeSnapshot,
};
use mikui_a11y::AccessTarget;
use mikui_core::components::slider;
use mikui_core::text_access::{editor_state, ShownText, TextUnit};
use mikui_native::appkit::{
    AccessibilityAction, AccessibilityAttachment, AccessibilityEditor, AccessibilityExtras,
    AccessibilityGeneration, AccessibilityNode, AccessibilityRole, AccessibilityTextRequest,
    AccessibilityValue, AppKitCommand, AppKitCommandAttachment, AppKitWindow,
};
use mikui_runtime::{
    reconcile::{path_below, Step},
    view_geometry::{ElementAttributes, ScrollAreaLabel},
    AccessChecked, AccessRole, AppTree, NodeId, NodeKind,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::mem::Discriminant;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Weak;

/// Result of one owned AppKit frame turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppKitFrame {
    pub action_applied: bool,
    pub presented: bool,
    pub published: bool,
}

/// A queued action of assistive technology that was resolved against the
/// publication it was asked of.
pub(crate) struct ResolvedAction(Dispatch);

struct TreeVersion {
    identity: Weak<()>,
    revision: Option<u64>,
    epoch: u64,
}

impl TreeVersion {
    fn read(tree: &AppTree) -> Self {
        Self {
            identity: tree.identity(),
            revision: tree.subtree_revision(tree.root()),
            epoch: tree.epoch(),
        }
    }

    fn is_current(&self, tree: &AppTree) -> bool {
        self.identity.ptr_eq(&tree.identity())
            && self.revision == tree.subtree_revision(tree.root())
            && self.epoch == tree.epoch()
    }
}

struct Published {
    version: TreeVersion,
    walk: WalkSnapshot,
    press_routes: HashMap<AccessTarget, PressRoute>,
    /// The thumb behind each published element with a value to step.
    thumbs: HashMap<u64, NodeId>,
    projection: NativeProjection,
    // Only the visible subset of the portable projection reaches AppKit.
    controls: HashSet<u64>,
    /// The node of each published text editor, for a client's writes.
    editor_nodes: HashMap<u64, NodeId>,
    /// What each element of the window reads as, parents first.
    readings: Vec<Reading>,
    /// When anything in or below the node of each element last changed.
    revisions: HashMap<NativeNodeId, u64>,
    #[cfg(test)]
    menus: menus::Projection,
}

type ControlValues = HashMap<u64, AccessibilityValue>;

struct Plan {
    published: Published,
    nodes: Vec<AccessibilityNode>,
    values: ControlValues,
    focus: Option<u64>,
    /// Where each element was painted: the higher number is on top.
    paint: HashMap<u64, u32>,
    /// The selected bytes of the names of the elements with selectable text.
    selection: HashMap<u64, Range<usize>>,
    editors: HashMap<u64, AccessibilityEditor>,
}

impl Plan {
    fn publish(
        self,
        app: &RefCell<WgpuApp>,
        presented: bool,
        publish: impl FnOnce(Vec<AccessibilityNode>, Option<u64>, ControlValues) -> bool,
    ) -> Option<Published> {
        if !presented
            || !app
                .borrow()
                .core()
                .is_some_and(|core| self.published.version.is_current(core.borrow().tree()))
        {
            return None;
        }
        publish(self.nodes, self.focus, self.values).then_some(self.published)
    }
}

/// Opt-in accessibility owner for a declarative [WgpuApp] rendered into an
/// owned [AppKitWindow]. Call on process main. Creation leaves accessibility
/// disabled; enable it explicitly with [Self::set_enabled].
///
/// Route every application change through [Self::update] or invalidate
/// before changing shared state. While attached, the host must leave the
/// window's standard content view and its accessibility properties in place.
/// Native window movement, resize, backing/visibility events and close
/// invalidate through the window owner. The host services its redraw requests
/// from the AppKit event loop.
pub struct AppKitAccessibility<'window> {
    window: &'window AppKitWindow,
    app: Rc<RefCell<WgpuApp>>,
    attachment: Option<AccessibilityAttachment<'window>>,
    tree_identity: Option<Weak<()>>,
    // Keep the last successful projection across empty turns. The attachment
    // fences native actions while its publication is invalidated.
    published: Option<Published>,
    idle: super::appkit_idle::IdleSchedule,
    // The window's Copy and Select all, with or without accessibility.
    commands: Option<AppKitCommandAttachment<'window>>,
}

impl<'window> AppKitAccessibility<'window> {
    /// Take ownership of a host-rendered WGPU app. A declarative app tree is
    /// required to enable accessibility.
    pub fn new(window: &'window AppKitWindow, mut app: WgpuApp) -> Self {
        // Every owned-AppKit launcher shares this owner, so each gets the
        // system pasteboard unless the embedder already supplied a host.
        app.install_default_platform_host(Rc::new(crate::appkit_host::PasteboardHost));
        // This owner's host drives caret, Toast and spinner timers.
        app.owner_loop = true;
        let tree_identity = app.core().map(|core| core.borrow().tree().identity());
        Self {
            window,
            app: Rc::new(RefCell::new(app)),
            attachment: None,
            tree_identity,
            published: None,
            idle: Default::default(),
            commands: window.attach_commands(),
        }
    }

    /// Whether the app has a declarative tree to project. A scene-only app
    /// (`Mikui::with_scene`) draws without native accessibility.
    pub(crate) fn app(&self) -> &Rc<RefCell<WgpuApp>> {
        &self.app
    }

    pub fn has_tree(&self) -> bool {
        self.app.borrow().core().is_some()
    }

    /// After a frame, advance retained timers and arrange the next wake. The
    /// loop sleeps between events, so a deadline that appears only after this
    /// frame still gets its wake, and a due one gets another turn.
    fn schedule_idle(&mut self) {
        if self.window.is_closed() {
            return;
        }
        let (due, deadline) = self.app.borrow_mut().owner_tick();
        let plan = self.idle.plan(std::time::Instant::now(), due, deadline);
        if plan.redraw {
            self.window.request_redraw();
            self.window.wake_for_retry();
        }
        if let Some(delay) = plan.wake_in {
            self.window.wake_after(delay);
        }
    }

    /// Whether the platform sent the window a Copy or Select all, or assistive
    /// technology a write into a text field, that the next turn will run. A
    /// host has that turn before AppKit dispatches another
    /// event, and also while the window is occluded or has no size, with a
    /// presentation callback that returns false: input received after the
    /// command must not be applied before it.
    pub fn has_pending_commands(&self) -> bool {
        self.commands
            .as_ref()
            .is_some_and(AppKitCommandAttachment::has_pending_commands)
            || self
                .attachment
                .as_ref()
                .is_some_and(AccessibilityAttachment::has_text_requests)
    }

    /// Enable or disable this window's native child lease. Returns false if
    /// enabling fails (closed window, scene-only app or unavailable lease).
    /// Enabling schedules the first publication on the next presented frame.
    pub fn set_enabled(&mut self, enabled: bool) -> bool {
        if enabled {
            if self.window.is_closed() || self.app.borrow().core().is_none() {
                return false;
            }
            if self.attachment.is_none() {
                self.attachment = AccessibilityAttachment::attach(self.window);
                if self.attachment.is_none() {
                    return false;
                }
                self.window.request_redraw();
            }
        } else {
            self.attachment = None;
            self.published = None;
        }
        true
    }

    /// Retire the current publication before mutating data through an external
    /// alias. A successful subsequent presentation can republish it.
    pub fn invalidate(&mut self) {
        if let Some(attachment) = &self.attachment {
            attachment.invalidate_between_frames();
            self.window.request_redraw();
        }
    }

    /// Retire the publication and discard queued actions before applying a
    /// host change. Rebuild and present the resulting frame. See [Self::redraw]
    /// for the presentation contract.
    pub fn update(
        &mut self,
        change: impl FnOnce(&mut WgpuApp),
        present: impl FnOnce(&WgpuApp) -> bool,
    ) -> AppKitFrame {
        self.turn(None, change, present)
    }

    /// Reconcile the host's native editor with the last completed walk.
    /// Call after each frame turn, before dispatching more native events.
    pub fn sync_text_input(
        &self,
        input: &mut super::AppKitRetainedInput<'window>,
    ) -> Result<(), mikui_core::error::MikuiError> {
        input.sync(&self.app.borrow())
    }

    /// Service a window redraw request. Revalidate and apply any queued native
    /// action, then rebuild. The presentation callback submits and presents
    /// that frame, returning false if it could not present. Accessibility
    /// publication follows successful presentation.
    ///
    /// Call this when the window requests a redraw, including requests raised
    /// by native actions. Use [Self::update] for application changes. The
    /// presentation callback must leave the app tree intact. The native tree
    /// includes reviewed roles and geometry from a completed walk.
    pub fn redraw(&mut self, present: impl FnOnce(&WgpuApp) -> bool) -> AppKitFrame {
        self.redraw_with_input(|_| {}, present)
    }

    /// Service a redraw and native input queued for the same presented tree.
    /// Resolve the pending AX request before invalidation, then dispatch it
    /// and the input in one turn. In particular, a coalesced mouse move must
    /// not silently cancel a valid Press. Use [Self::update] instead for
    /// host changes such as replacing a route or changing the viewport.
    pub fn redraw_with_input(
        &mut self,
        input: impl FnOnce(&mut WgpuApp),
        present: impl FnOnce(&WgpuApp) -> bool,
    ) -> AppKitFrame {
        let dispatch = self.resolve_action();
        self.turn(dispatch, input, present)
    }

    fn turn(
        &mut self,
        dispatch: Option<ResolvedAction>,
        change: impl FnOnce(&mut WgpuApp),
        present: impl FnOnce(&WgpuApp) -> bool,
    ) -> AppKitFrame {
        if self.window.is_closed() {
            return AppKitFrame::default();
        }
        let action_applied = self.apply(dispatch, change);
        let mut result = self.frame(present);
        result.action_applied = action_applied;
        self.schedule_idle();
        self.offer_commands();
        result
    }

    /// For a shell that lent the app a tree that replaced the last one: drop
    /// the commands sent for the old tree and take the new one as seen, so
    /// that a command for it is not dropped after its first frame.
    pub(crate) fn tree_replaced(&mut self) {
        if let Some(commands) = &self.commands {
            commands.take();
        }
        see_tree(&self.app.borrow(), &mut self.tree_identity);
    }

    /// The input half of a turn: the action, `change`, then the queued commands
    /// and writes. Nothing is walked or drawn; [Self::frame] must follow. Returns
    /// whether an action was applied.
    pub(crate) fn apply(
        &mut self,
        dispatch: Option<ResolvedAction>,
        change: impl FnOnce(&mut WgpuApp),
    ) -> bool {
        if self.window.is_closed() {
            return false;
        }
        let attachment = self.attachment.as_ref();
        // Taken now, run after this turn's input, when the tree is free.
        let commands = self
            .commands
            .as_ref()
            .map_or_else(Vec::new, AppKitCommandAttachment::take);
        // An ID is of the publication that the client read, so it is resolved
        // there, before this turn replaces that publication.
        let requests =
            attachment.map_or_else(Vec::new, AccessibilityAttachment::take_text_requests);
        let published = self.published.as_ref();
        let written_tree = published.map(|p| p.version.identity.clone());
        let writes = requests
            .into_iter()
            .filter_map(|(id, request)| {
                let node = *published?.editor_nodes.get(&id)?;
                Some((node, request))
            })
            .collect();
        // Fence native queries and actions before anything changes.
        if let Some(attachment) = attachment {
            attachment.invalidate();
        }
        let queued = Queued {
            commands,
            written_tree,
            writes,
        };
        let window = self.window;
        apply_to_app(
            &self.app,
            &mut self.tree_identity,
            || window.is_closed(),
            dispatch.map(|action| action.0),
            change,
            queued,
        )
    }

    /// The drawing half of a turn: walk, present and publish what the app holds
    /// now. The caller arranges the idle timers.
    pub(crate) fn frame(&mut self, present: impl FnOnce(&WgpuApp) -> bool) -> AppKitFrame {
        let window = self.window;
        if window.is_closed() {
            return AppKitFrame::default();
        }
        let app = &self.app;
        let result = frame_of_app(
            app,
            self.attachment.as_ref(),
            &mut self.published,
            |app| {
                let metrics = window.content_view().metrics();
                let [width, height] = metrics.backing_size.map(|size| size.round() as u32);
                if app.last_surface_size != Some((width, height, metrics.scale_factor)) {
                    app.set_surface_size(width, height, metrics.scale_factor as f32);
                }
            },
            || {
                !window.is_closed()
                    && !window.is_occluded()
                    && WgpuApp::present_owner_frame(app, present)
            },
        );
        // Both launchers share this owner, so both show the shell's cursor.
        {
            use crate::pointer::PointerCursor;
            use mikui_native::appkit::{set_cursor, AppKitCursor};
            set_cursor(match self.app.borrow().current_cursor {
                PointerCursor::Default => AppKitCursor::Arrow,
                PointerCursor::Pointer => AppKitCursor::PointingHand,
                PointerCursor::Text => AppKitCursor::IBeam,
            });
        }
        result
    }

    /// Tell the window which of Copy and Select all would act now.
    pub(crate) fn offer_commands(&mut self) {
        if let Some(commands) = &self.commands {
            let (copy, select_all) = self.app.borrow_mut().command_availability();
            commands.set_available(copy, select_all);
        }
    }

    pub(crate) fn resolve_action(&self) -> Option<ResolvedAction> {
        let held = self.take_action()?;
        self.resolve_held(&held)
    }

    /// The queued action, still unresolved: it names an element of a
    /// publication. The next frame would discard it.
    pub(crate) fn take_action(&self) -> Option<HeldAction> {
        let (id, action) = self.attachment.as_ref()?.take_action()?;
        self.published.as_ref()?.hold(id, action)
    }

    /// Resolve `held` against the current publication. An element that is no
    /// longer in it, or that may stand for something else now, has no action.
    pub(crate) fn resolve_held(&self, held: &HeldAction) -> Option<ResolvedAction> {
        self.published
            .as_ref()?
            .resolve_held(&self.app.borrow(), held)
            .map(ResolvedAction)
    }
}

/// An action of the platform that waits to be resolved.
pub(crate) struct HeldAction {
    id: u64,
    action: AccessibilityAction,
    /// What told its element from others when the action was asked of it.
    context: Vec<Reading>,
    /// The elements that `context` cannot tell apart, with their revisions.
    alike: Vec<(NativeNodeId, u64)>,
}

/// What a client reads of one element, without its state.
#[derive(Clone, PartialEq)]
struct Reading {
    id: NativeNodeId,
    parent: Option<NativeNodeId>,
    /// The key by which a run matches its node, not by its position.
    key: Option<Step>,
    role: Discriminant<AccessRole>,
    name: Option<String>,
    description: Option<String>,
}

/// What the platform queued for one turn besides its input.
#[derive(Default)]
struct Queued {
    commands: Vec<AppKitCommand>,
    /// The tree that the writes name nodes of.
    written_tree: Option<Weak<()>>,
    writes: Vec<(NodeId, AccessibilityTextRequest)>,
}

/// Note the tree `app` holds. True if it is another than the one last seen.
fn see_tree(app: &WgpuApp, seen: &mut Option<Weak<()>>) -> bool {
    let identity = app.core().map(|core| core.borrow().tree().identity());
    let replaced = !same_tree(seen.as_ref(), identity.as_ref());
    *seen = identity;
    replaced
}

/// [AppKitAccessibility::apply] without its window.
fn apply_to_app(
    app: &Rc<RefCell<WgpuApp>>,
    tree_identity: &mut Option<Weak<()>>,
    closed: impl Fn() -> bool,
    dispatch: Option<Dispatch>,
    change: impl FnOnce(&mut WgpuApp),
    queued: Queued,
) -> bool {
    let applied = dispatch_action(app, dispatch);
    let mut app = app.borrow_mut();
    change(&mut app);
    if see_tree(&app, tree_identity) {
        app.bind_interaction();
    } else if !closed() {
        // A command for a tree that was replaced is dropped.
        for command in queued.commands {
            app.run_command(command);
        }
    }
    // After this turn's input, as commands are: earlier, a write would retire
    // the native editor and lose typed keys. A tree that was replaced, also by
    // an earlier write's handler, has none of these nodes.
    for (node, request) in queued.writes {
        let identity = app.core().map(|core| core.borrow().tree().identity());
        if !closed() && same_tree(queued.written_tree.as_ref(), identity.as_ref()) {
            write_text(&mut app, node, &request);
        }
    }
    applied
}

/// The native child lease of a frame, as [AccessibilityAttachment] gives it.
trait Lease {
    type Ticket;
    fn invalidate(&self);
    fn ticket(&self) -> Option<Self::Ticket>;
    fn publish(
        &self,
        ticket: Self::Ticket,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        values: ControlValues,
        extras: AccessibilityExtras,
    ) -> bool;
    fn note_unpublished_frame(&self);
}

impl Lease for AccessibilityAttachment<'_> {
    type Ticket = AccessibilityGeneration;

    fn invalidate(&self) {
        self.invalidate();
    }

    fn ticket(&self) -> Option<Self::Ticket> {
        self.generation()
    }

    fn publish(
        &self,
        ticket: Self::Ticket,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        values: ControlValues,
        extras: AccessibilityExtras,
    ) -> bool {
        self.publish_with_editors(ticket, nodes, focus, values, extras)
    }

    fn note_unpublished_frame(&self) {
        self.note_unpublished_frame();
    }
}

/// [AppKitAccessibility::frame] without its window.
fn frame_of_app<L: Lease>(
    app: &Rc<RefCell<WgpuApp>>,
    lease: Option<&L>,
    published: &mut Option<Published>,
    resize: impl FnOnce(&mut WgpuApp),
    present: impl FnOnce() -> bool,
) -> AppKitFrame {
    let mut result = AppKitFrame::default();
    let change = || {
        resize(&mut app.borrow_mut());
        // Capture the generation after native changes in this turn, before
        // the walk and the host's potentially reentrant presentation.
        lease.and_then(Lease::ticket)
    };
    // A tree that changed without an `apply` retires its publication here.
    let (generation, walk) = if let Some(lease) = lease {
        WgpuApp::update_owner_frame(app, || lease.invalidate(), change)
    } else {
        change();
        app.borrow_mut().update_frame();
        (None, None)
    };

    let plan = generation.zip(walk).and_then(|(generation, walk)| {
        plan(&app.borrow(), published.as_ref(), walk).map(|plan| (generation, plan))
    });
    result.presented = present();
    if let Some((generation, mut plan)) = plan {
        let lease = lease.expect("frame has an accessibility lease");
        let paint = std::mem::take(&mut plan.paint);
        let mut extras = AccessibilityExtras::default();
        extras.paint = paint;
        extras.selection = std::mem::take(&mut plan.selection);
        extras.editors = std::mem::take(&mut plan.editors);
        if let Some(next) = plan.publish(app, result.presented, |nodes, focus, values| {
            lease.publish(generation, nodes, focus, values, extras)
        }) {
            *published = Some(next);
            result.published = true;
        }
    }
    if let Some(lease) = lease.filter(|_| !result.published) {
        lease.note_unpublished_frame();
    }
    result
}

impl Published {
    /// Keep `action` for a later publication.
    fn hold(&self, id: u64, action: AccessibilityAction) -> Option<HeldAction> {
        Some(HeldAction {
            id,
            action,
            context: self.context(id)?,
            alike: self.alike(id),
        })
    }

    fn resolve_held(&self, app: &WgpuApp, held: &HeldAction) -> Option<Dispatch> {
        if self.context(held.id)? != held.context || self.alike(held.id) != held.alike {
            return None;
        }
        self.resolve_action(app, held.id, held.action)
    }

    /// What tells the element `id` from another one that a run could put in
    /// its place. A node without a key is matched by its position: when a row
    /// goes, the next one takes over its nodes and IDs, and the "Delete" in it
    /// reads the same. So this is all that the window reads as, except below
    /// keyed nodes that do not hold the element. Those are matched for
    /// themselves and say nothing about it.
    fn context(&self, id: u64) -> Option<Vec<Reading>> {
        let id = NativeNodeId::from_raw(id);
        self.readings.iter().find(|reading| reading.id == id)?;
        // Parents come first, so from the back each is found after its child.
        let mut above = HashSet::from([id]);
        for reading in self.readings.iter().rev() {
            if above.contains(&reading.id) {
                above.extend(reading.parent);
            }
        }
        let mut apart = HashSet::new();
        let mut context = Vec::new();
        for reading in &self.readings {
            if reading.key.is_some() && !above.contains(&reading.id)
                || reading.parent.is_some_and(|parent| apart.contains(&parent))
            {
                apart.insert(reading.id);
            } else {
                context.push(reading.clone());
            }
        }
        Some(context)
    }

    /// What [`Self::context`] leaves open: rows without keys can read the same
    /// and differ in a value, or below a key. For the element `id` and each
    /// one above it that has siblings like it, these are it and them. If none
    /// has changed, none has taken the place of another.
    fn alike(&self, id: u64) -> Vec<(NativeNodeId, u64)> {
        let at: HashMap<_, _> = (self.readings.iter().enumerate())
            .map(|(at, reading)| (reading.id, at))
            .collect();
        let mut path = Vec::new();
        let mut next = at.get(&NativeNodeId::from_raw(id));
        while let Some(&found) = next {
            path.push(found);
            next = (self.readings[found].parent).and_then(|parent| at.get(&parent));
        }
        let keys: Vec<_> = (path.iter())
            .filter_map(|&at| self.readings[at].key.as_ref())
            .collect();
        let mut alike = Vec::new();
        for own in path {
            let reading = &self.readings[own];
            if reading.key.is_some() {
                continue;
            }
            let shape = self.shape(own, &keys);
            let same: Vec<_> = (self.readings.iter().enumerate())
                .filter(|(_, other)| other.parent == reading.parent && other.key.is_none())
                .filter(|&(at, _)| at == own || self.shape(at, &keys) == shape)
                .filter_map(|(_, other)| Some((other.id, *self.revisions.get(&other.id)?)))
                .collect();
            if same.len() > 1 {
                alike.extend(same);
            }
        }
        alike
    }

    /// How the element at `top` and those below it read, each with the place
    /// of its parent. As in [`Self::context`], what is below a key is left
    /// out, unless it is one of `keys`, those on the way to the element.
    fn shape<'a>(&'a self, top: usize, keys: &[&Step]) -> Vec<impl PartialEq + 'a> {
        // The place of each element below `top`, or none for one left out.
        let mut places = HashMap::from([(self.readings[top].id, Some(0))]);
        let mut shape = Vec::new();
        for (at, reading) in self.readings.iter().enumerate().skip(top) {
            let mut parent = None;
            if at > top {
                // Preorder: the first element from elsewhere ends it.
                let Some(&above) = reading.parent.and_then(|id| places.get(&id)) else {
                    break;
                };
                let left_out = (reading.key.as_ref()).is_some_and(|key| !keys.contains(&key));
                parent = above.filter(|_| !left_out);
                places.insert(reading.id, parent.map(|_| shape.len()));
                if parent.is_none() {
                    continue;
                }
            }
            shape.push((
                parent,
                &reading.key,
                reading.role,
                &reading.name,
                &reading.description,
            ));
        }
        shape
    }

    fn resolve_action(
        &self,
        app: &WgpuApp,
        id: u64,
        action: AccessibilityAction,
    ) -> Option<Dispatch> {
        let core = app.core()?.borrow();
        let tree = core.tree();
        if !self.version.is_current(tree) || tree.is_dirty() {
            return None;
        }
        if !self.controls.contains(&id) {
            return None;
        }
        let hits = Hits::new(app);
        let current = overlay_accessibility::tree_with(app, tree, &self.walk, &hits);
        let focus_routes: HashSet<_> = app.focus_order().into_iter().collect();
        let action = match action {
            AccessibilityAction::Focus => NativeAction::Focus,
            AccessibilityAction::Press => NativeAction::Press,
            AccessibilityAction::Increment | AccessibilityAction::Decrement => {
                let up = action == AccessibilityAction::Increment;
                let node = *self.thumbs.get(&id)?;
                let thumb = slider::thumb(tree, node).filter(|thumb| !thumb.disabled)?;
                // To the next step on that side: the upper limit can lie between two.
                let min = slider::read(tree, node)?.min;
                let steps = (thumb.value - min) / thumb.step;
                let steps = if up {
                    (steps + 1e-3).floor() + 1.
                } else {
                    (steps - 1e-3).ceil() - 1.
                };
                return Some(Dispatch::SetValue(node, min + steps * thumb.step));
            }
        };
        let mut local = None;
        let target = self.projection.resolve_target_request(
            NativeNodeId::from_raw(id),
            action,
            &current,
            |target, node| {
                let (focus, route) = routes(
                    app,
                    tree,
                    &self.walk,
                    &current,
                    &hits,
                    &focus_routes,
                    target,
                    node,
                );
                local = route.filter(|route| self.press_routes.get(&target) == Some(route));
                HostActions {
                    focus,
                    press: local.is_some(),
                }
            },
        )?;
        let press = action == NativeAction::Press;
        dispatch_of(app, tree, &current, &focus_routes, target, press, local)
    }
}

fn plan(app: &WgpuApp, previous: Option<&Published>, walk: WalkSnapshot) -> Option<Plan> {
    let core = app.core()?.borrow();
    let tree = core.tree();
    let version = TreeVersion::read(tree);
    let mut projection = previous.map_or_else(NativeProjection::default, |p| p.projection.clone());
    if previous.is_some_and(|p| !p.version.identity.ptr_eq(&version.identity)) {
        projection.retire();
    }
    let hits = Hits::new(app);
    let access = overlay_accessibility::tree_with(app, tree, &walk, &hits);
    let focus_routes: HashSet<_> = app.focus_order().into_iter().collect();
    let mut press_routes = HashMap::new();
    let mut focus_targets = HashSet::new();
    for (target, node) in access.targets() {
        let (focus, press) = routes(
            app,
            tree,
            &walk,
            &access,
            &hits,
            &focus_routes,
            target,
            node,
        );
        if focus {
            focus_targets.insert(target);
        }
        if let Some(press) = press {
            press_routes.insert(target, press);
        }
    }
    let reported = overlay_accessibility::reported_focus(&access, walk.focused_node);
    let snapshot = projection
        .update_targets(&access, "", reported, |target, _| HostActions {
            focus: focus_targets.contains(&target),
            press: press_routes.contains_key(&target),
        })
        .ok()?;
    let (nodes, focus, values) = native_nodes(app, tree, &walk, snapshot);
    let selection = selection::parts(app, tree, snapshot, &nodes, &values);
    let thumbs = snapshot
        .iter()
        .filter(|node| {
            matches!(
                values.get(&node.id.value()),
                Some(AccessibilityValue::Thumb { .. })
            )
        })
        .filter_map(|node| Some((node.id.value(), node.source?)))
        .collect();
    let (editors, editor_nodes) = editors(tree, snapshot, &values);
    let keys = keys(tree);
    let readings = snapshot
        .iter()
        .map(|node| Reading {
            id: node.id,
            parent: node.parent,
            // A part has the source of its owner, and no key of its own.
            key: (node.source)
                .filter(|_| snapshot.part(node.id).is_none())
                .and_then(|source| keys.get(&source).cloned()),
            role: std::mem::discriminant(&node.role),
            name: node.name.clone(),
            description: node.description.clone(),
        })
        .collect();
    let revisions = snapshot
        .iter()
        .filter(|node| snapshot.part(node.id).is_none())
        .filter_map(|node| Some((node.id, tree.subtree_revision(node.source?)?)))
        .collect();
    let order = overlay_accessibility::paint_order(app, &walk, &access);
    let shown: HashSet<_> = nodes.iter().map(|node| node.id).collect();
    let paint = snapshot
        .iter()
        .filter_map(|node| {
            let target = snapshot
                .part(node.id)
                .map(AccessTarget::Part)
                .or_else(|| node.source.map(AccessTarget::Node))?;
            Some((node.id.value(), *order.get(&target)?))
        })
        .filter(|(id, _)| shown.contains(id))
        .collect();
    #[cfg(test)]
    let popup = snapshot
        .iter()
        .find(|node| {
            snapshot
                .part(node.id)
                .is_some_and(|part| matches!(PartKind::of(part), Some(PartKind::MenubarPopup(_))))
        })
        .map(|node| node.id.value());
    Some(Plan {
        published: Published {
            version,
            walk,
            press_routes,
            thumbs,
            projection,
            controls: nodes
                .iter()
                .filter(|n| n.focusable || n.pressable)
                .map(|n| n.id)
                .collect(),
            editor_nodes,
            readings,
            revisions,
            #[cfg(test)]
            menus: menus::Projection { popup },
        },
        nodes,
        values,
        focus,
        paint,
        selection,
        editors,
    })
}

/// The key of each node that has one. Counted from itself on, a node without
/// one is number 0 among its siblings. The key 0 looks the same and is left
/// out, which can only refuse an action.
fn keys(tree: &AppTree) -> HashMap<NodeId, Step> {
    let mut keys = HashMap::new();
    let mut parents = vec![tree.root()];
    while let Some(parent) = parents.pop() {
        let Some(node) = tree.get(parent) else {
            continue;
        };
        for (at, &child) in node.children.iter().enumerate() {
            let step = path_below(tree, child, parent, at).pop();
            if let Some(step) = step.filter(|step| step.to_string() != "0") {
                keys.insert(child, step);
            }
            parents.push(child);
        }
    }
    keys
}

/// What a client may write into each published editor, and its node.
fn editors(
    tree: &AppTree,
    snapshot: &NativeSnapshot,
    values: &ControlValues,
) -> (HashMap<u64, AccessibilityEditor>, HashMap<u64, NodeId>) {
    let mut editors = HashMap::new();
    let mut nodes = HashMap::new();
    for node in snapshot.iter() {
        let id = node.id.value();
        let editor = matches!(
            values.get(&id),
            Some(
                AccessibilityValue::TextField(_)
                    | AccessibilityValue::TextArea(_)
                    | AccessibilityValue::SecureTextField { .. }
                    | AccessibilityValue::ComboboxText(_)
            )
        );
        let Some(source) = node.source.filter(|_| editor) else {
            continue;
        };
        let Some(state) = editor_state(tree, source) else {
            continue;
        };
        let mut editor = AccessibilityEditor::new(!state.read_only, state.selection);
        // Any other value says by itself that it changed.
        if matches!(state.value, ShownText::Password { .. }) {
            editor = editor.with_text_changes(tree.text_field_changes(source));
        }
        editors.insert(id, editor);
        nodes.insert(id, source);
    }
    (editors, nodes)
}

/// Make one client's write, converted to what every host shares.
fn write_text(app: &mut WgpuApp, node: NodeId, request: &AccessibilityTextRequest) {
    let write = match request {
        AccessibilityTextRequest::SetValue(text) => TextWrite::SetValue(text),
        AccessibilityTextRequest::ReplaceSelection(text) => TextWrite::ReplaceSelection(text),
        &AccessibilityTextRequest::SetSelection { location, length } => TextWrite::Select {
            location,
            length,
            unit: TextUnit::Utf16,
        },
        _ => return,
    };
    app.write_editor_text(node, write);
}

/// The nodes, values and focus `plan` would publish for this walk, for measurement.
#[cfg(test)]
pub(super) fn measure_nodes(
    app: &WgpuApp,
    walk: WalkSnapshot,
) -> Option<(Vec<AccessibilityNode>, ControlValues, Option<u64>)> {
    plan(app, None, walk).map(|plan| (plan.nodes, plan.values, plan.focus))
}

fn same_tree(before: Option<&Weak<()>>, after: Option<&Weak<()>>) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => before.ptr_eq(after),
        (None, None) => true,
        _ => false,
    }
}

fn native_nodes(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    snapshot: &NativeSnapshot,
) -> (Vec<AccessibilityNode>, Option<u64>, ControlValues) {
    let mut values = ControlValues::new();
    let ui_scale = f64::from(app.ui_scale());
    let panel = app.sidebar.as_ref().map(|sidebar| sidebar.panel);
    let mut nodes = Vec::new();
    let mut groups = HashSet::new();
    // Published menu items that open a menu, by the menu each opens.
    let openers: HashMap<_, _> = snapshot
        .iter()
        .filter_map(|node| Some((snapshot.controls(node.id)?, node.id)))
        .collect();
    let mut submenu_items = HashSet::new();
    let mut within_menu = HashSet::new();
    let mut within_panel = HashSet::new();
    // Controls whose text is their own name: nothing below them is published.
    let mut labelled = HashSet::new();
    let mut focus = None;
    for node in snapshot.iter() {
        let Some(source) = node.source else { continue };
        if node.parent.is_some_and(|parent| labelled.contains(&parent)) {
            labelled.insert(node.id);
            continue;
        }
        if is_panel(tree, node.role, source)
            || tree.get(source).is_some_and(|runtime| {
                props(runtime, MENU).is_some() || props(runtime, CONTROL).is_some()
            })
            || node
                .parent
                .is_some_and(|parent| within_panel.contains(&parent))
        {
            within_panel.insert(node.id);
        }
        if node.parent.is_some_and(|parent| {
            within_menu.contains(&parent)
                || snapshot
                    .get(parent)
                    .is_some_and(|p| matches!(p.role, AccessRole::Menu | AccessRole::MenuBar))
        }) {
            within_menu.insert(node.id);
            // A menu holds its items, not the boxes that lay them out.
            if snapshot.part(node.id).is_none()
                && matches!(
                    node.role,
                    AccessRole::Generic | AccessRole::Group | AccessRole::ScrollView
                )
            {
                continue;
            }
        }
        let Some(runtime) = tree.get(source) else {
            continue;
        };
        if let Some((role, value)) = overlay_role(tree, runtime, snapshot, node) {
            if matches!(runtime.kind, NodeKind::View(_))
                && matches!(node.role, AccessRole::Button | AccessRole::Link)
            {
                labelled.insert(node.id);
            }
            let Some(frame) = node.bounds else { continue };
            if frame.size.width <= 0.0 || frame.size.height <= 0.0 {
                continue;
            }
            // A menu that an item opens hangs from that item. Other popups and
            // their rows hang from the nearest published group.
            let opener = openers
                .get(&node.id)
                .filter(|&id| node.role == AccessRole::Menu && submenu_items.contains(id));
            let mut parent = opener.copied().or(node.parent);
            while let Some(id) = parent.filter(|id| opener.is_none() && !groups.contains(id)) {
                parent = snapshot.get(id).and_then(|node| node.parent);
            }
            if matches!(
                role,
                AccessibilityRole::Group | AccessibilityRole::Navigation
            ) {
                groups.insert(node.id);
            }
            if matches!(role, AccessibilityRole::Disclosure { .. })
                && matches!(value, Some(AccessibilityValue::MenuItem { .. }))
            {
                submenu_items.insert(node.id);
            }
            // A declared role can stand on a control, and the host refuses the
            // whole tree for a popup that is pressed or a focused help tag.
            let help_tag = matches!(value, Some(AccessibilityValue::HelpTag));
            let popup = matches!(
                value,
                Some(
                    AccessibilityValue::Menu
                        | AccessibilityValue::MenuBar
                        | AccessibilityValue::ListBox
                        | AccessibilityValue::Dialog
                        | AccessibilityValue::AlertDialog
                )
            );
            let id = node.id.value();
            if let Some(value) = value {
                values.insert(id, value);
            }
            let focusable = node.actions.contains(&NativeAction::Focus) && !help_tag;
            if node.id == snapshot.focus && focusable {
                focus = Some(id);
            }
            nodes.push(AccessibilityNode {
                id,
                parent: parent.map(NativeNodeId::value),
                role,
                name: node.name.clone(),
                help: snapshot
                    .part(node.id)
                    .is_none()
                    .then(|| combobox_help(tree, source))
                    .flatten()
                    .or_else(|| node.description.clone()),
                bounds: [
                    frame.origin.x,
                    frame.origin.y,
                    frame.size.width,
                    frame.size.height,
                ]
                .map(|value| f64::from(value) * ui_scale),
                enabled: !node.disabled,
                focusable,
                pressable: node.actions.contains(&NativeAction::Press) && !popup && !help_tag,
            });
            continue;
        }
        // Other parts have no AppKit element.
        if snapshot.part(node.id).is_some() {
            continue;
        }
        // A named scroll area, or one of a panel that takes the keyboard's
        // focus.
        let region = matches!(runtime.kind, NodeKind::ScrollArea(_))
            && (tree.presentation::<ScrollAreaLabel>(source).is_some()
                || within_panel.contains(&node.id) && node.actions.contains(&NativeAction::Focus));
        // Same built-in role and ancestor allowlist as the AppKit owner pilot.
        let name = node.name.clone();
        let mut help = node.description.clone();
        let mut value = None;
        let role = match (&runtime.kind, node.role) {
            (NodeKind::TextField(_), AccessRole::TextField) => {
                value = text_field::committed_value(tree, source);
                AccessibilityRole::StaticText
            }
            (NodeKind::Custom { type_name, .. }, AccessRole::Textarea)
                if type_name == "textarea" =>
            {
                value = text_field::committed_value(tree, source);
                AccessibilityRole::StaticText
            }
            (NodeKind::View(_), AccessRole::Generic | AccessRole::Group | AccessRole::Alert)
            | (NodeKind::Card(_), AccessRole::Group) => AccessibilityRole::Group,
            (_, AccessRole::Group) if props(runtime, "chart").is_some() => {
                if !node.actions.contains(&NativeAction::Focus)
                    || name.as_deref().is_none_or(|s| s.trim().is_empty())
                {
                    continue;
                }
                let Some(readout) = help.take().filter(|s| !s.trim().is_empty()) else {
                    continue;
                };
                value = Some(AccessibilityValue::Chart(readout));
                help = Some(
                    "Use arrow keys to change category, Home for first and End for last.".into(),
                );
                AccessibilityRole::Group
            }
            (NodeKind::Custom { type_name, .. }, AccessRole::Generic)
                if panel == Some(source)
                    || type_name == mikui_core::components::popover::TYPE_NAME =>
            {
                AccessibilityRole::Group
            }
            // The box of a Select's list that scrolls holds its options.
            (NodeKind::ScrollArea(_), AccessRole::ScrollView)
                if region
                    || panel.is_some() && runtime.parent == panel
                    || runtime.parent.is_some_and(|parent| {
                        mikui_core::components::select::is_list_panel(tree, parent)
                    }) =>
            {
                AccessibilityRole::Group
            }
            (NodeKind::Text(_), AccessRole::StaticText) => AccessibilityRole::StaticText,
            // AppKit's bounded role set exposes the alternative as passive text.
            (NodeKind::Image(_) | NodeKind::Icon(_), AccessRole::Image) if name.is_some() => {
                AccessibilityRole::StaticText
            }
            (NodeKind::Text(_), AccessRole::Heading(level)) => {
                // The host takes levels 1 to 6 only.
                let level = if level == 0 { 2 } else { level.min(6) };
                value = Some(AccessibilityValue::Heading(level));
                AccessibilityRole::StaticText
            }
            (_, AccessRole::Status)
                if props(runtime, mikui_core::components::Spinner::TYPE_NAME).is_some() =>
            {
                AccessibilityRole::StaticText
            }
            (NodeKind::View(_), AccessRole::Slider) => {
                // Two thumbs on one value limit each other to it.
                let Some((thumb, (min, max))) = slider::thumb(tree, source).and_then(|thumb| {
                    let whole = slider::read(tree, source)?;
                    let limits = if thumb.min < thumb.max {
                        (thumb.min, thumb.max)
                    } else {
                        (whole.min, whole.max)
                    };
                    Some((thumb, limits))
                }) else {
                    continue;
                };
                value = Some(AccessibilityValue::Thumb {
                    min: min.into(),
                    value: thumb.value.into(),
                    max: max.into(),
                    vertical: thumb.vertical,
                    text: thumb.text,
                });
                AccessibilityRole::StaticText
            }
            (_, AccessRole::Slider) => {
                use mikui_core::headless::HeadlessComponent;
                let Some(props) = props(runtime, "slider") else {
                    continue;
                };
                // Read the same snapped value as the thumb, including raw props.
                let slider = mikui_core::components::slider::model(props);
                let state = slider.state();
                if !state.min.is_finite()
                    || !state.max.is_finite()
                    || state.min >= state.max
                    || !(state.min..=state.max).contains(&state.value)
                {
                    continue;
                }
                value = Some(AccessibilityValue::Slider {
                    min: state.min.into(),
                    value: state.value.into(),
                    max: state.max.into(),
                });
                AccessibilityRole::StaticText
            }
            (_, AccessRole::ProgressBar) => {
                let Some(range) = snapshot.range(node.id) else {
                    continue;
                };
                value = Some(match range.value {
                    Some(value) => AccessibilityValue::Progress {
                        value: value.into(),
                        max: range.max.into(),
                    },
                    None => AccessibilityValue::IndeterminateProgress,
                });
                AccessibilityRole::StaticText
            }
            (NodeKind::Button(_), AccessRole::Button) => AccessibilityRole::Button,
            (_, AccessRole::Group) if props(runtime, "toggle_group").is_some() => {
                AccessibilityRole::Group
            }
            (_, AccessRole::ToggleButton(pressed)) if props(runtime, "toggle_button").is_some() => {
                value = Some(AccessibilityValue::ToggleButton(pressed));
                AccessibilityRole::Button
            }
            (_, AccessRole::Radio(checked)) if props(runtime, "toggle_button").is_some() => {
                value = Some(AccessibilityValue::Radio(checked));
                AccessibilityRole::Button
            }
            (_, AccessRole::Checkbox(state)) if props(runtime, "checkbox").is_some() => {
                value = Some(AccessibilityValue::Checkbox(match state {
                    AccessChecked::Unchecked => Some(false),
                    AccessChecked::Checked => Some(true),
                    AccessChecked::Mixed => None,
                }));
                AccessibilityRole::Button
            }
            (_, AccessRole::Navigation) if props(runtime, MENU).is_some() => {
                AccessibilityRole::Navigation
            }
            (_, AccessRole::Link) if props(runtime, CONTROL).is_some() => AccessibilityRole::Link {
                current: props(runtime, CONTROL).is_some_and(|props| props["current"] == true),
            },
            _ => continue,
        };
        // A scroll viewport has no AX element of its own. Preserve source
        // preorder by attaching visible leaves to the nearest published group.
        // Only text and the named image alternatives accepted above may
        // cross table structure. Images still require valid ancestor frames.
        let text = matches!(runtime.kind, NodeKind::Text(_));
        let table_leaf = text || matches!(runtime.kind, NodeKind::Image(_) | NodeKind::Icon(_));
        let mut parent = node.parent;
        // A scrolled catalogue button must have a live, hit-tested route.
        // Never promote a custom Button hint or a hidden focus-only target.
        let routed_button = matches!(runtime.kind, NodeKind::Button(_))
            && node.actions.contains(&NativeAction::Press);
        if table_leaf
            || region
            || routed_button
            || matches!(value, Some(AccessibilityValue::Chart(_)))
            || props(runtime, "toggle_group").is_some()
            || matches!(
                node.role,
                AccessRole::Navigation
                    | AccessRole::Checkbox(_)
                    | AccessRole::TextField
                    | AccessRole::Textarea
                    | AccessRole::Slider
                    | AccessRole::ProgressBar
                    | AccessRole::Status
                    | AccessRole::ToggleButton(_)
                    | AccessRole::Radio(_)
            )
        {
            // The wrappers of a transparent editor, up to the view that
            // shows it, are transparent too.
            let shown_by = walk.frames.shown_by(source);
            let mut hidden_by_view = shown_by.is_some();
            while let Some(id) = parent.filter(|id| !groups.contains(id)) {
                let Some(ancestor) = snapshot.get(id) else {
                    break;
                };
                let Some(source) = ancestor.source else { break };
                let Some(wrapper) = tree.get(source) else {
                    break;
                };
                let transparent = match wrapper.kind {
                    NodeKind::ScrollArea(_) | NodeKind::View(_) | NodeKind::Card(_) => true,
                    NodeKind::Table(_)
                    | NodeKind::TableSection(_)
                    | NodeKind::TableRow(_)
                    | NodeKind::TableCell(_) => table_leaf,
                    _ => false,
                };
                // FrameSnapshot already intersects the leaf with the root and
                // every scroll clip. A structural box may itself be empty or
                // offscreen without clipping its overflowing text.
                let requires_frame = !text || matches!(wrapper.kind, NodeKind::ScrollArea(_));
                hidden_by_view &= shown_by != Some(source);
                let unframed =
                    requires_frame && !hidden_by_view && walk.frames.get(source).is_err();
                if !transparent || unframed {
                    break;
                }
                parent = ancestor.parent;
            }
        }
        let parent = parent.filter(|id| *id != NativeNodeId::WINDOW);
        if parent.is_some_and(|id| !groups.contains(&id)) {
            continue;
        }
        let Ok(mut frame) = walk.frames.get(source) else {
            continue;
        };
        // In a panel the shared tree already says what is painted.
        if within_panel.contains(&node.id) {
            match node.bounds {
                Some(painted) => {
                    frame.origin.x = painted.origin.x;
                    frame.origin.y = painted.origin.y;
                    frame.size.width = painted.size.width;
                    frame.size.height = painted.size.height;
                }
                None => continue,
            }
            if frame.size.width <= 0.0 || frame.size.height <= 0.0 {
                continue;
            }
        }
        if matches!(
            role,
            AccessibilityRole::Group | AccessibilityRole::Navigation
        ) {
            groups.insert(node.id);
        }
        let id = node.id.value();
        if let Some(value) = value {
            values.insert(id, value);
        }
        let focusable = node.actions.contains(&NativeAction::Focus);
        if node.id == snapshot.focus && focusable {
            focus = Some(id);
        }
        nodes.push(AccessibilityNode {
            id,
            parent: parent.map(NativeNodeId::value),
            role,
            name,
            help,
            bounds: [
                frame.origin.x,
                frame.origin.y,
                frame.size.width,
                frame.size.height,
            ]
            .map(|value| f64::from(value) * ui_scale),
            enabled: !node.disabled,
            focusable,
            pressable: node.actions.contains(&NativeAction::Press),
        });
    }
    (nodes, focus, values)
}

/// What the list of a Combobox editor shows, read out as the editor's help.
fn combobox_help(tree: &AppTree, editor: NodeId) -> Option<String> {
    let NodeKind::TextField(field) = &tree.get(editor)?.kind else {
        return None;
    };
    let (_, state) = super::combobox::owner(tree, editor)?;
    Some(super::combobox::accessibility_help(&state, &field.value))
}

/// The AppKit role of a menu, list, tooltip or popup trigger, or of one of
/// their rows. `None` leaves the element to the other rules.
fn overlay_role(
    tree: &AppTree,
    runtime: &mikui_runtime::Node,
    snapshot: &NativeSnapshot,
    node: &mikui_a11y::native::NativeNode,
) -> Option<(AccessibilityRole, Option<AccessibilityValue>)> {
    let expanded = snapshot.expanded(node.id);
    let attribute = |name: &str| {
        let attributes = &tree.presentation::<ElementAttributes>(runtime.id)?.0;
        attributes
            .iter()
            .find_map(|(key, value)| (*key == name).then_some(value.as_str()))
    };
    let disclosure = |expanded| AccessibilityRole::Disclosure { expanded };
    let item = |checked| {
        let role = expanded.map_or(AccessibilityRole::Button, disclosure);
        (role, Some(AccessibilityValue::MenuItem { checked }))
    };
    Some(match node.role {
        AccessRole::Dialog => (AccessibilityRole::Group, Some(AccessibilityValue::Dialog)),
        AccessRole::AlertDialog => (
            AccessibilityRole::Group,
            Some(AccessibilityValue::AlertDialog),
        ),
        // A Navigation Menu, which holds its triggers, panels and links.
        AccessRole::Navigation if attribute("data-slot") == Some("navigation-menu") => {
            (AccessibilityRole::Navigation, None)
        }
        // A link of a Navigation Menu panel or bar.
        AccessRole::Link if attribute("data-slot") == Some("navigation-menu-link") => (
            AccessibilityRole::Link {
                current: attribute("aria-current").is_some(),
            },
            None,
        ),
        AccessRole::Menu => (AccessibilityRole::Group, Some(AccessibilityValue::Menu)),
        AccessRole::MenuBar => (AccessibilityRole::Group, Some(AccessibilityValue::MenuBar)),
        AccessRole::ListBox => (AccessibilityRole::Group, Some(AccessibilityValue::ListBox)),
        AccessRole::MenuItem => item(None),
        AccessRole::MenuItemCheckbox(checked) | AccessRole::MenuItemRadio(checked) => {
            item(Some(checked))
        }
        AccessRole::ListBoxOption(selected) => (
            AccessibilityRole::Button,
            Some(AccessibilityValue::ListOption { selected }),
        ),
        AccessRole::Tooltip => (
            AccessibilityRole::StaticText,
            Some(AccessibilityValue::HelpTag),
        ),
        // A group heading of a list.
        AccessRole::StaticText if snapshot.part(node.id).is_some() => {
            (AccessibilityRole::StaticText, None)
        }
        // A Combobox editor, which holds its value.
        AccessRole::ComboBox if matches!(runtime.kind, NodeKind::TextField(_)) => {
            let committed = match editor_state(tree, runtime.id)?.value {
                ShownText::Text(text) => text,
                ShownText::Password { .. } => return None,
            };
            (
                disclosure(expanded == Some(true)),
                Some(AccessibilityValue::ComboboxText(committed)),
            )
        }
        AccessRole::ComboBox => {
            let props = props(runtime, "select")?;
            (
                disclosure(expanded == Some(true)),
                Some(AccessibilityValue::PopUpButton {
                    selected: mikui_core::components::select::trigger_label(props).to_owned(),
                }),
            )
        }
        AccessRole::Group
            if props(runtime, "context_menu_trigger")
                .or_else(|| {
                    props(
                        runtime,
                        mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER,
                    )
                })
                .is_some() =>
        {
            (AccessibilityRole::Group, None)
        }
        // A toast or a preview, and the buttons of a toast.
        AccessRole::Status | AccessRole::Alert | AccessRole::Group
            if snapshot.part(node.id).is_some() =>
        {
            (AccessibilityRole::Group, None)
        }
        AccessRole::Button if snapshot.part(node.id).is_some() => (AccessibilityRole::Button, None),
        // A button that opens a menu says whether it is open.
        AccessRole::Button => (disclosure(expanded?), None),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WgpuRendererRegistry;
    use mikui_core::components::Mikui;
    use mikui_runtime::{ButtonVariant, TextVariant};
    use std::cell::Cell;

    fn buttons() -> (Rc<RefCell<WgpuApp>>, [NodeId; 2]) {
        let mut tree = AppTree::new();
        let action = tree.actions_mut().register_local(|_| {});
        let buttons = ["First", "Second"].map(|name| {
            tree.push_button(
                tree.root(),
                name,
                ButtonVariant::Primary,
                "w-40 h-12 mt-4",
                Some(action),
            )
            .unwrap()
        });
        let mut app = WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        );
        app.set_surface_size(400, 240, 1.0);
        (Rc::new(RefCell::new(app)), buttons)
    }

    /// The publication fences of a native lease, without a window.
    #[derive(Default)]
    struct FakeLease {
        generation: Cell<u64>,
        live: RefCell<Option<Vec<String>>>,
        tickets: Cell<u32>,
        unpublished: Cell<u32>,
    }

    impl Lease for FakeLease {
        type Ticket = u64;

        fn invalidate(&self) {
            self.generation.set(self.generation.get() + 1);
            self.live.take();
        }

        fn ticket(&self) -> Option<u64> {
            self.tickets.set(self.tickets.get() + 1);
            Some(self.generation.get())
        }

        fn publish(
            &self,
            ticket: u64,
            nodes: Vec<AccessibilityNode>,
            _: Option<u64>,
            _: ControlValues,
            _: AccessibilityExtras,
        ) -> bool {
            let current = ticket == self.generation.get();
            if current {
                let names = nodes.into_iter().filter_map(|node| node.name).collect();
                self.live.replace(Some(names));
            }
            current
        }

        fn note_unpublished_frame(&self) {
            self.unpublished.set(self.unpublished.get() + 1);
        }
    }

    fn frame_with(
        app: &Rc<RefCell<WgpuApp>>,
        lease: &FakeLease,
        published: &mut Option<Published>,
        presented: bool,
    ) -> AppKitFrame {
        frame_of_app(app, Some(lease), published, |_| {}, || presented)
    }

    fn rename(app: &mut WgpuApp, button: NodeId, label: &str) {
        let core = app.core().unwrap();
        assert!(core.borrow_mut().tree_mut().set_button_label(button, label));
    }

    fn identity_of(app: &Rc<RefCell<WgpuApp>>) -> Option<Weak<()>> {
        let app = app.borrow();
        let identity = app.core().unwrap().borrow().tree().identity();
        Some(identity)
    }

    #[test]
    fn input_applied_apart_from_its_frame_is_walked_and_published_once() {
        let (app, [first, second]) = buttons();
        let lease = FakeLease::default();
        let mut published = None;
        let mut identity = identity_of(&app);
        // Twice before one frame.
        for label in ["Once", "Applied"] {
            lease.invalidate();
            apply_to_app(
                &app,
                &mut identity,
                || false,
                None,
                |app| rename(app, first, label),
                Queued::default(),
            );
        }
        assert!(app.borrow().core().unwrap().borrow().tree().is_dirty());
        assert_eq!(lease.tickets.get(), 0);
        rename(&mut app.borrow_mut(), second, "Later");
        assert!(frame_with(&app, &lease, &mut published, true).published);
        assert_eq!(lease.tickets.get(), 1);
        let names = lease.live.borrow().clone().unwrap();
        assert_eq!(names, ["Applied", "Later"]);
    }

    #[test]
    fn a_frame_without_input_retires_the_old_publication() {
        let (app, [first, _]) = buttons();
        let lease = FakeLease::default();
        let mut published = None;
        assert!(frame_with(&app, &lease, &mut published, true).published);
        rename(&mut app.borrow_mut(), first, "Changed");
        // Nothing presented, nothing published: the old one is gone all the same.
        assert!(!frame_with(&app, &lease, &mut published, false).published);
        assert!(lease.live.borrow().is_none());
        assert_eq!(lease.unpublished.get(), 1);
        assert!(frame_with(&app, &lease, &mut published, true).published);
        assert_eq!(lease.live.borrow().as_ref().unwrap()[0], "Changed");
        assert!(published
            .unwrap()
            .version
            .is_current(app.borrow().core().unwrap().borrow().tree()));
    }

    #[test]
    fn a_tree_seen_when_lent_keeps_its_focus_and_takes_commands() {
        let field = || {
            let core = Mikui::new().child(mikui_core::components::TextField::new("abc"));
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            app.update_frame();
            let node = app.focus_order()[0];
            (Rc::new(RefCell::new(app)), node)
        };
        let (app, _) = field();
        let mut identity = identity_of(&app);
        let (other, node) = field();
        // As a window shell that lends a tree the application replaced.
        {
            let mut app = app.borrow_mut();
            let core = Rc::clone(app.core().unwrap());
            std::mem::swap(
                core.borrow_mut().tree_mut(),
                other.borrow().core().unwrap().borrow_mut().tree_mut(),
            );
            app.tree_replaced();
            app.interaction.bind(core.borrow().tree());
            assert!(see_tree(&app, &mut identity));
            app.update_frame();
            app.appkit_key(crate::platform::KeyCode::Tab.into(), true, false, false);
            assert_eq!(app.interaction.focused_node, Some(node));
        }
        let queued = Queued {
            commands: vec![AppKitCommand::SelectAll],
            ..Queued::default()
        };
        apply_to_app(&app, &mut identity, || false, None, |_| {}, queued);
        let app = app.borrow();
        assert_eq!(app.interaction.focused_node, Some(node));
        let core = app.core().unwrap().borrow();
        let selected = mikui_core::text_access::editor_state(core.tree(), node).unwrap();
        assert_eq!(selected.selection, 0..3);
    }

    #[test]
    fn a_press_runs_in_apply_unless_its_tree_changed_first() {
        let (app, [first, second]) = buttons();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        {
            let app = app.borrow();
            let mut core = app.core().unwrap().borrow_mut();
            let tree = core.tree_mut();
            let action = tree
                .actions_mut()
                .register_local(move |_| count.set(count.get() + 1));
            assert!(tree.set_button_props(first, "First", ButtonVariant::Primary, Some(action)));
        }
        let lease = FakeLease::default();
        let mut published = None;
        let mut identity = identity_of(&app);
        let mut press = |published: &Option<Published>| {
            let published = published.as_ref().unwrap();
            let id = *published.controls.iter().min().unwrap();
            let action = published.resolve_action(&app.borrow(), id, AccessibilityAction::Press);
            apply_to_app(
                &app,
                &mut identity,
                || false,
                action,
                |_| {},
                Queued::default(),
            )
        };
        frame_with(&app, &lease, &mut published, true);
        assert!(press(&published));
        assert_eq!(calls.get(), 1);
        frame_with(&app, &lease, &mut published, true);
        rename(&mut app.borrow_mut(), second, "Other");
        assert!(!press(&published));
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn a_held_press_is_refused_when_its_row_may_be_another_one() {
        let mut tree = AppTree::new();
        let action = tree.actions_mut().register_local(|_| {});
        let list = tree.push_view(tree.root(), "flex flex-col").unwrap();
        let rows = ["alpha", "beta"].map(|name| {
            let row = tree.push_view(list, "flex flex-col").unwrap();
            let text = tree.push_text(row, name, TextVariant::Body, "h-8").unwrap();
            // The buttons are in a box of their own and read the same.
            let tools = tree.push_view(row, "flex flex-col").unwrap();
            for label in ["Edit", "Delete"] {
                let class = "w-40 h-8";
                tree.push_button(tools, label, ButtonVariant::Primary, class, Some(action))
                    .unwrap();
            }
            (row, text)
        });
        let core = Mikui::with_tree(tree);
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(400, 480, 1.0);
        let app = Rc::new(RefCell::new(app));
        let core = app.borrow().core().unwrap().clone();
        let lease = FakeLease::default();
        let mut published = None;
        // Whether a press on the last "Delete" outlives `text` in a row.
        let mut survives = |row: usize, text: &str| {
            assert!(frame_with(&app, &lease, &mut published, true).published);
            let before = published.as_ref().unwrap();
            let id = *before.controls.iter().max().unwrap();
            let held = before.hold(id, AccessibilityAction::Press).unwrap();
            assert!(before.resolve_held(&app.borrow(), &held).is_some());
            assert!(core.borrow_mut().tree_mut().set_text(rows[row].1, text));
            assert!(frame_with(&app, &lease, &mut published, true).published);
            let after = published.as_ref().unwrap();
            assert!(after.controls.contains(&id));
            after.resolve_held(&app.borrow(), &held).is_some()
        };
        assert!(!survives(1, "gamma"), "its own row");
        assert!(!survives(0, "beta"), "a row that is matched by position");
        for (at, (row, _)) in rows.iter().enumerate() {
            core.borrow_mut().tree_mut().set_key(*row, (at + 1).into());
        }
        assert!(survives(0, "renamed"), "another row with a key");
    }

    #[test]
    fn a_held_press_is_refused_when_only_state_or_a_keyed_part_tells_its_row() {
        // Each row is a field, a text in a keyed box and "Delete". The rows
        // before the last one read like it, `section` does not.
        let mut tree = AppTree::new();
        let action = tree.actions_mut().register_local(|_| {});
        let top = tree.push_view(tree.root(), "flex flex-col").unwrap();
        let field = |tree: &mut AppTree, parent, value: &str| {
            tree.push_text_field(parent, value, "", "w-40 h-8", false, false, None)
                .unwrap()
        };
        let section = tree.push_view(top, "flex flex-col").unwrap();
        let other = field(&mut tree, section, "other");
        let list = tree.push_view(top, "flex flex-col").unwrap();
        let rows = ["alpha", "beta"].map(|name| {
            let row = tree.push_view(list, "flex flex-col").unwrap();
            let value = field(&mut tree, row, name);
            let keyed = tree.push_view(row, "flex flex-col").unwrap();
            tree.set_key(keyed, name.into());
            let text = tree
                .push_text(keyed, name, TextVariant::Body, "h-8")
                .unwrap();
            let (variant, class) = (ButtonVariant::Primary, "w-40 h-8");
            tree.push_button(row, "Delete", variant, class, Some(action))
                .unwrap();
            (row, value, text)
        });
        let core = Mikui::with_tree(tree);
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(400, 480, 1.0);
        let app = Rc::new(RefCell::new(app));
        let core = app.borrow().core().unwrap().clone();
        let lease = FakeLease::default();
        let mut published = None;
        // Whether a press on the last "Delete" outlives `change`.
        let mut survives = |change: &dyn Fn(&mut AppTree)| {
            assert!(frame_with(&app, &lease, &mut published, true).published);
            let before = published.as_ref().unwrap();
            let id = *before.controls.iter().max().unwrap();
            let held = before.hold(id, AccessibilityAction::Press).unwrap();
            assert!(before.resolve_held(&app.borrow(), &held).is_some());
            change(core.borrow_mut().tree_mut());
            assert!(frame_with(&app, &lease, &mut published, true).published);
            let after = published.as_ref().unwrap();
            assert!(after.controls.contains(&id));
            after.resolve_held(&app.borrow(), &held).is_some()
        };
        let write = |tree: &mut AppTree, field, value: &str| {
            assert!(tree.set_text_field_value(field, value, 0, None));
        };
        assert!(survives(&|_| {}), "no change");
        assert!(survives(&|tree| write(tree, other, "new")), "elsewhere");
        // What a run writes when the first row goes and a new one comes last.
        assert!(
            !survives(&|tree| {
                write(tree, rows[0].1, "beta");
                write(tree, rows[1].1, "gamma");
            }),
            "the values moved up"
        );
        assert!(
            !survives(&|tree| {
                assert!(tree.set_text(rows[0].2, "beta"));
                assert!(tree.set_text(rows[1].2, "gamma"));
            }),
            "the keyed texts moved up"
        );
        for (at, (row, ..)) in rows.iter().enumerate() {
            core.borrow_mut().tree_mut().set_key(*row, (at + 1).into());
        }
        assert!(
            survives(&|tree| write(tree, rows[0].1, "renamed")),
            "another row with a key"
        );
    }

    #[test]
    fn a_button_with_several_hit_regions_takes_the_first_that_can_be_pressed() {
        let (app, [first, _]) = buttons();
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let action = {
            let mut app = app.borrow_mut();
            let at = app
                .hit_tests
                .iter()
                .position(|hit| hit.node == first)
                .unwrap();
            let live = app.hit_tests[at].clone();
            let mut disabled = live.clone();
            disabled.disabled = true;
            let mut inert = live.clone();
            inert.action = None;
            app.hit_tests.splice(at..at, [disabled, inert]);
            live.action.unwrap()
        };
        let plan = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        assert_eq!(
            plan.published.press_routes.get(&first.into()),
            Some(&PressRoute::Button(action))
        );
    }

    #[test]
    fn ax_focus_moves_the_painted_ring_in_the_first_candidate_reporting_focus() {
        use crate::types::{Color, Primitive};

        let (app, [first, second]) = buttons();
        let (_, baseline) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let baseline = baseline.unwrap();
        let [first_frame, second_frame] =
            [first, second].map(|button| baseline.frames.get(button).unwrap());
        let rings = || {
            app.borrow()
                .scene()
                .primitives
                .iter()
                .filter_map(|primitive| match primitive {
                    Primitive::Quad(quad) if quad.fill == Color::TRANSPARENT => {
                        quad.stroke.map(|stroke| (quad.rect, stroke.width))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let assert_ring = |frame: crate::types::Rect| {
            let rings = rings();
            let [(rect, width)] = rings.as_slice() else {
                panic!("expected exactly one focus ring, got {rings:?}");
            };
            assert!(*width > 0.0);
            assert_eq!(*rect, frame.expand(*width));
        };
        assert!(rings().is_empty());

        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || assert!(app.borrow_mut().apply_tab_press(false)),
        );
        let initial = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        assert_eq!(initial.focus, Some(initial.nodes[0].id));
        assert_ring(first_frame);
        let published = initial.publish(&app, true, |_, _, _| true).unwrap();
        // Warm the retained scene before an AX-only focus change.
        WgpuApp::update_owner_frame(&app, || {}, || {});

        let (applied, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || dispatch_action(&app, Some(Dispatch::Focus(second))),
        );
        assert!(applied);
        let next = plan(&app.borrow(), Some(&published), walk.unwrap()).unwrap();
        next.publish(&app, true, |nodes, focus, _| {
            assert_eq!(nodes[1].name.as_deref(), Some("Second"));
            assert_eq!(focus, Some(nodes[1].id));
            assert_ring(second_frame);
            true
        })
        .unwrap();
    }

    #[test]
    fn popover_press_publishes_only_the_open_editors_committed_value_and_focus() {
        use crate::platform::Ime;
        use mikui_core::components::{Popover, ScrollArea, TextField, View};

        // Like the grouped catalogue, the preview scrolls inside a published
        // group. Its intermediate wrappers have no native AX elements.
        let core = Mikui::new().child(View::new().child(ScrollArea::new().class("h-64").child(
            View::new().child(Popover::new("Show", "Settings").child(TextField::new("abc"))),
        )));
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let frame = |previous: Option<&Published>, action: Option<Dispatch>| {
            let (_, walk) = WgpuApp::update_owner_frame(
                &app,
                || {},
                || {
                    if action.is_some() {
                        assert!(dispatch_action(&app, action));
                    }
                },
            );
            plan(&app.borrow(), previous, walk.unwrap()).unwrap()
        };
        let initial = frame(None, None);
        assert!(initial.values.is_empty());
        let trigger = initial.nodes.iter().find(|node| node.pressable).unwrap().id;
        let press = |published: &Published| {
            published
                .resolve_action(&app.borrow(), trigger, AccessibilityAction::Press)
                .unwrap()
        };
        let open = frame(Some(&initial.published), Some(press(&initial.published)));
        let editor = open.focus.unwrap();
        assert_eq!(
            open.values[&editor],
            AccessibilityValue::TextField("abc".into())
        );
        {
            let mut app = app.borrow_mut();
            let field = app.text_field_ime_target().unwrap().0;
            assert_eq!(app.focused_node(), Some(field));
            app.ime_target = Some(field);
            app.apply_text_field_ime(Ime::Enabled);
            assert!(app.apply_text_field_ime(Ime::Preedit("X".into(), Some((1, 1)))));
        }
        let composing = frame(Some(&open.published), None);
        assert_eq!(composing.values, open.values);
        assert_eq!(composing.focus, Some(editor));
        let closed = frame(
            Some(&composing.published),
            Some(press(&composing.published)),
        );
        assert_eq!(closed.focus, Some(trigger));
        assert!(closed.values.is_empty());
        assert!(app.borrow().preedit.is_none());
        assert!(app.borrow().text_field_ime_target().is_none());
        assert!(closed
            .published
            .resolve_action(&app.borrow(), editor, AccessibilityAction::Focus)
            .is_none());
    }

    #[test]
    fn ax_button_focus_ends_text_field_focus_before_paint_and_publication() {
        use crate::platform::Ime;
        use crate::types::{Color, Primitive};

        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "abc", "", "w-40 h-12 mt-4", false, false, None)
            .unwrap();
        assert!(tree.set_text_field_value(field, "abc", 2, Some(1)));
        let action = tree.actions_mut().register_local(|_| {});
        let button = tree
            .push_button(
                tree.root(),
                "Next",
                ButtonVariant::Primary,
                "w-40 h-12 mt-4",
                Some(action),
            )
            .unwrap();
        let mut app = WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        );
        app.set_surface_size(400, 240, 1.0);
        app.rebuild_scene_from_tree();
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(field));
        app.ime_target = Some(field);
        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("X".into(), Some((1, 1)))));
        let app = Rc::new(RefCell::new(app));
        let paints_text = |text: &str| {
            app.borrow().scene().primitives.iter().any(
                |primitive| matches!(primitive, Primitive::Text(painted) if painted.content == text),
            )
        };
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let initial = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        assert!(paints_text("aXc"));
        let published = initial
            .publish(&app, true, |nodes, focus, values| {
                assert_eq!(
                    values[&nodes[0].id],
                    AccessibilityValue::TextField("abc".into())
                );
                assert_eq!(focus, Some(nodes[0].id));
                true
            })
            .unwrap();

        let (applied, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || dispatch_action(&app, Some(Dispatch::Focus(button))),
        );
        assert!(applied);
        let walk = walk.unwrap();
        assert_eq!(walk.focused_node, Some(button));
        let frame = walk.frames.get(button).unwrap();
        let next = plan(&app.borrow(), Some(&published), walk).unwrap();
        next.publish(&app, true, |nodes, focus, values| {
            let [editor, node] = nodes.as_slice() else {
                panic!("expected the TextField and Button in the native projection");
            };
            assert_eq!(
                values[&editor.id],
                AccessibilityValue::TextField("abc".into())
            );
            assert_eq!(node.name.as_deref(), Some("Next"));
            assert_eq!(focus, Some(node.id));
            let app = app.borrow();
            let rings: Vec<_> = app
                .scene()
                .primitives
                .iter()
                .filter_map(|primitive| match primitive {
                    Primitive::Quad(quad) if quad.fill == Color::TRANSPARENT => {
                        quad.stroke.map(|stroke| (quad.rect, stroke.width))
                    }
                    _ => None,
                })
                .collect();
            let [(rect, width)] = rings.as_slice() else {
                panic!("expected only the Button focus ring, got {rings:?}");
            };
            assert_eq!(*rect, frame.expand(*width));
            assert!(app.preedit.is_none());
            assert!(!app.ime_session_active);
            assert_eq!(app.pending_ime_target, Some(None));
            let core = app.core().unwrap().borrow();
            let tree = core.tree();
            assert_eq!(tree.focused_text_field(), None);
            let NodeKind::TextField(field) = &tree.get(field).unwrap().kind else {
                unreachable!()
            };
            assert_eq!(
                (field.value.as_str(), field.caret, field.anchor),
                ("abc", 2, Some(1))
            );
            true
        })
        .unwrap();
        assert!(paints_text("abc"));
        assert!(!paints_text("aXc"));
    }

    #[test]
    fn failed_hidden_candidates_preserve_the_last_published_button_id() {
        let (app, [button, _]) = buttons();
        let core = app.borrow().core().unwrap().clone();
        let mut previous = None;
        let mut previous_id = None;
        let mut stage = |class: &str, presented, native_accepts| {
            let (_, walk) = WgpuApp::update_owner_frame(
                &app,
                || {},
                || {
                    core.borrow_mut()
                        .tree_mut()
                        .set_class(button, class)
                        .unwrap();
                },
            );
            let candidate = plan(&app.borrow(), previous.as_ref(), walk.unwrap()).unwrap();
            let id = candidate
                .nodes
                .iter()
                .find(|node| node.name.as_deref() == Some("First"))
                .map(|node| node.id);
            assert_eq!(id.is_some(), class != "hidden");
            if let Some(published) = candidate.publish(&app, presented, |_, _, _| {
                assert!(
                    presented,
                    "a failed presentation must skip native publication"
                );
                native_accepts
            }) {
                previous = Some(published);
                previous_id = id;
            }
            (id, previous_id)
        };
        let (id, _) = stage("w-40 h-12 mt-4", true, true);
        assert!(id.is_some());
        assert_eq!(stage("hidden", false, true), (None, id));
        assert_eq!(stage("hidden", true, false), (None, id));
        assert_eq!(stage("w-40 h-12 mt-4", true, true), (id, id));
        assert_eq!(stage("hidden", true, true), (None, None));
        let (returned, _) = stage("w-40 h-12 mt-4", true, true);
        assert!(returned.is_some());
        assert_ne!(returned, id);
    }

    #[test]
    fn chart_focus_navigates_the_source_and_publishes_values_inside_scroll() {
        use crate::platform::KeyCode;
        use mikui_core::components::{Chart, ScrollArea, View};
        use mikui_core::headless::{ChartData, ChartKind, ChartSeries};

        let data = ChartData::new(
            ["Jan", "Feb", "Mar"],
            vec![ChartSeries::new("x", "Visitors", [1; 3], [3., 0., -2.5])],
        )
        .unwrap();
        let chart = Chart::new("Monthly", ChartKind::Bar, data);
        let table = chart.table("Month");
        let core = Mikui::new().child(
            ScrollArea::new()
                .class("h-96")
                .child(View::new().class("flex flex-col").child(chart).child(table)),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || app.borrow_mut().set_surface_size(600, 500, 1.0),
        );
        let initial = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let group = initial
            .nodes
            .iter()
            .find(|n| n.name.as_deref() == Some("Monthly"))
            .unwrap();
        assert_eq!(group.role, AccessibilityRole::Group);
        assert!(group.focusable && !group.pressable);
        let id = group.id;
        assert_eq!(
            initial.values[&id],
            AccessibilityValue::Chart("Jan  Visitors 3".into())
        );
        let mut published = initial.publish(&app, true, |_, _, _| true).unwrap();
        assert!(published
            .resolve_action(&app.borrow(), id, AccessibilityAction::Press)
            .is_none());
        let focus = published.resolve_action(&app.borrow(), id, AccessibilityAction::Focus);
        assert!(dispatch_action(&app, focus));
        assert!(!app.borrow_mut().apply_chart_key(KeyCode::Space.into()));
        assert!(!app.borrow_mut().apply_chart_key(KeyCode::Tab.into()));
        for (key, expected) in [
            (KeyCode::ArrowRight, "Feb  Visitors 0"),
            (KeyCode::ArrowDown, "Mar  Visitors -2.5"),
            (KeyCode::Home, "Jan  Visitors 3"),
            (KeyCode::End, "Mar  Visitors -2.5"),
            (KeyCode::ArrowLeft, "Feb  Visitors 0"),
            (KeyCode::ArrowUp, "Jan  Visitors 3"),
        ] {
            let (_, walk) = WgpuApp::update_owner_frame(
                &app,
                || {},
                || {
                    let mut app = app.borrow_mut();
                    app.appkit_key(key.into(), true, false, false);
                    app.appkit_key(key.into(), false, false, false);
                },
            );
            let next = plan(&app.borrow(), Some(&published), walk.unwrap()).unwrap();
            assert_eq!(next.focus, Some(id));
            assert_eq!(next.values[&id], AccessibilityValue::Chart(expected.into()));
            published = next.publish(&app, true, |_, _, _| true).unwrap();
        }
        app.borrow_mut()
            .appkit_key(KeyCode::Tab.into(), true, false, false);
        assert!(!app.borrow_mut().apply_chart_key(KeyCode::ArrowRight.into()));
    }

    #[test]
    fn conversation_inside_scroll_keeps_reading_and_action_order() {
        use mikui_core::components::{
            Attachment, Bubble, Button, Marker, Message, MessageAlign, MessageGroup, ScrollArea,
            View,
        };
        let core = Mikui::new().child(
            ScrollArea::new().child(
                View::new().child(
                    MessageGroup::new()
                        .child(
                            Marker::new("Today").icon(mikui_core::components::Icon::status(
                                mikui_core::components::IconStatus::Neutral,
                                mikui_core::components::IconLabel::Decorative,
                            )),
                        )
                        .child(
                            Message::new()
                                .align(MessageAlign::End)
                                .avatar("ME")
                                .header("You")
                                .child(Bubble::new("Draft"))
                                .child(
                                    Attachment::new("notes.txt")
                                        .on_open(|| {})
                                        .action(Button::new("Save").on_press(|| {}))
                                        .action(
                                            Button::new("Retry")
                                                .disabled(true)
                                                .on_press(|| panic!()),
                                        ),
                                )
                                .footer("Sent"),
                        ),
                ),
            ),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || app.borrow_mut().set_surface_size(800, 600, 1.0),
        );
        let initial = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let names: Vec<_> = initial
            .nodes
            .iter()
            .filter_map(|n| n.name.as_deref())
            .collect();
        assert_eq!(
            names,
            [
                "Today",
                "ME",
                "You",
                "Draft",
                "notes.txt",
                "Open notes.txt",
                "Save",
                "Sent"
            ]
        );
        let controls: Vec<_> = initial
            .nodes
            .iter()
            .filter(|n| n.pressable && n.focusable)
            .filter_map(|n| n.name.as_deref())
            .collect();
        assert_eq!(controls, ["Open notes.txt", "Save"]);
        for node in &initial.nodes {
            let press = initial.published.resolve_action(
                &app.borrow(),
                node.id,
                AccessibilityAction::Press,
            );
            assert_eq!(matches!(press, Some(Dispatch::Press(..))), node.pressable);
        }
    }

    #[test]
    fn scrolled_document_keeps_visible_text_in_order_without_control_routes() {
        use mikui_core::components::{ScrollArea, Table, TableCell, TableRow, Text, View};

        let core = Mikui::new().child(
            ScrollArea::new().class("w-80 h-64").child(
                View::new()
                    .class("flex flex-col")
                    .child(Text::new("Été 東京").variant(TextVariant::Heading4))
                    .child(Text::from_markup("A <strong>paragraph</strong>"))
                    .child(
                        Table::new()
                            .header(TableRow::new().cell(TableCell::header_text("Name")))
                            .row(TableRow::new().cell(TableCell::text("Ada"))),
                    )
                    .child(View::new().child(Text::new("- Item")))
                    .child(View::new().class("hidden").child(Text::new("Hidden"))),
            ),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let plan = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        assert_eq!(
            plan.nodes
                .iter()
                .map(|n| n.name.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Été 東京", "A paragraph", "Name", "Ada", "- Item"]
        );
        assert_eq!(
            plan.values,
            [(plan.nodes[0].id, AccessibilityValue::Heading(4))].into()
        );
        assert_eq!(plan.focus, None);
        for node in &plan.nodes {
            assert_eq!(node.role, AccessibilityRole::StaticText);
            assert_eq!(node.parent, None);
            assert!(!node.focusable && !node.pressable);
            for action in [AccessibilityAction::Focus, AccessibilityAction::Press] {
                assert!(plan
                    .published
                    .resolve_action(&app.borrow(), node.id, action)
                    .is_none());
            }
        }
    }

    #[test]
    fn visible_heading_overflows_a_zero_height_view_but_not_its_scroll_clip() {
        use crate::walker::frames::FrameError;

        let mut tree = AppTree::new();
        let root = tree.root();
        let group = tree.push_view(root, "w-64 h-48").unwrap();
        let scroll = tree.push_scroll_area(group, "w-64 h-6").unwrap();
        let wrapper = tree
            .push_view(scroll, "flex flex-col h-0 shrink-0")
            .unwrap();
        let title = tree
            .push_text(
                wrapper,
                "Visible title",
                TextVariant::Heading2,
                "h-12 shrink-0",
            )
            .unwrap();
        tree.push_text(wrapper, "Clipped", TextVariant::Body, "h-8 shrink-0")
            .unwrap();
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let walk = walk.unwrap();
        assert_eq!(walk.frames.get(wrapper), Err(FrameError::FullyClipped));
        let frame = walk.frames.get(title).unwrap();
        assert_eq!(
            frame.size.height,
            app.borrow().scroll_viewports[&scroll].rect.size.height
        );
        let first = plan(&app.borrow(), None, walk).unwrap();
        let [page, heading] = first.nodes.as_slice() else {
            panic!("expected the group and visible heading: {:?}", first.nodes);
        };
        assert_eq!(heading.parent, Some(page.id));
        assert_eq!(heading.name.as_deref(), Some("Visible title"));
        assert_eq!(heading.bounds[3], f64::from(frame.size.height));
        assert_eq!(first.values[&heading.id], AccessibilityValue::Heading(2));
        for action in [AccessibilityAction::Focus, AccessibilityAction::Press] {
            assert!(first
                .published
                .resolve_action(&app.borrow(), heading.id, action)
                .is_none());
        }

        let core = app.borrow().core().unwrap().clone();
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                core.borrow_mut()
                    .tree_mut()
                    .set_class(wrapper, "h-12")
                    .unwrap();
            },
        );
        let next = plan(&app.borrow(), Some(&first.published), walk.unwrap()).unwrap();
        assert_eq!(next.nodes[1].id, heading.id);
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                assert!(core.borrow_mut().tree_mut().set_opacity(root, 0.0));
            },
        );
        let hidden = plan(&app.borrow(), Some(&next.published), walk.unwrap()).unwrap();
        assert!(hidden.nodes.is_empty() && hidden.values.is_empty());
    }

    #[test]
    fn scrolled_buttons_require_a_visible_route_and_retire_on_scroll() {
        let mut tree = AppTree::new();
        let scroll = tree.push_scroll_area(tree.root(), "w-64 h-12").unwrap();
        let menu = tree.push_view(scroll, "flex flex-col").unwrap();
        let action = tree.actions_mut().register_local(|_| {});
        for (name, route) in [
            ("Open", Some(action)),
            ("No handler", None),
            ("Other", Some(action)),
        ] {
            tree.push_button(menu, name, ButtonVariant::Ghost, "h-12 shrink-0", route)
                .unwrap();
        }
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let first = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [open] = first.nodes.as_slice() else {
            panic!("expected only the first button: {:?}", first.nodes);
        };
        assert_eq!(open.name.as_deref(), Some("Open"));
        assert!(matches!(
            first
                .published
                .resolve_action(&app.borrow(), open.id, AccessibilityAction::Press),
            Some(Dispatch::Press(..))
        ));
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                assert!(app.borrow_mut().scroll_area_by(scroll, 48.0));
            },
        );
        let next = plan(&app.borrow(), Some(&first.published), walk.unwrap()).unwrap();
        let [other] = next.nodes.as_slice() else {
            panic!("expected only the next routed button: {:?}", next.nodes);
        };
        assert_eq!(other.name.as_deref(), Some("Other"));
        assert_ne!(other.id, open.id);
        for action in [AccessibilityAction::Focus, AccessibilityAction::Press] {
            assert!(next
                .published
                .resolve_action(&app.borrow(), open.id, action)
                .is_none());
        }
    }

    #[test]
    fn clipped_and_invisible_wrappers_cannot_publish_or_dispatch_descendants() {
        let mut tree = AppTree::new();
        let scroll = tree.push_scroll_area(tree.root(), "w-64 h-6").unwrap();
        let wrapper = tree.push_view(scroll, "flex flex-col").unwrap();
        tree.push_text(wrapper, "Title", TextVariant::Heading2, "text-3xl")
            .unwrap();
        tree.push_text(wrapper, "Later", TextVariant::Body, "")
            .unwrap();
        let field = tree
            .push_text_field(
                wrapper,
                "",
                "Editor",
                "w-40 h-16 shrink-0",
                false,
                false,
                None,
            )
            .unwrap();
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let first = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [title] = first.nodes.as_slice() else {
            panic!("{:?}", first.nodes)
        };
        assert_eq!(title.name.as_deref(), Some("Title"));
        assert_eq!(
            title.bounds[3],
            f64::from(app.borrow().scroll_viewports[&scroll].rect.size.height)
        );
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                assert!(app.borrow_mut().scroll_area_by(scroll, 1000.0));
            },
        );
        let last = plan(&app.borrow(), Some(&first.published), walk.unwrap()).unwrap();
        let [editor] = last.nodes.as_slice() else {
            panic!("{:?}", last.nodes)
        };
        assert_eq!(editor.name.as_deref(), Some("Editor"));
        assert!(last.values.contains_key(&editor.id));
        assert!(!last.values.contains_key(&title.id));
        let core = app.borrow().core().unwrap().clone();
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                assert!(core.borrow_mut().tree_mut().set_opacity(wrapper, 0.0));
                app.borrow_mut().set_focused_node(Some(field));
            },
        );
        let hidden = plan(&app.borrow(), Some(&last.published), walk.unwrap()).unwrap();
        assert!(hidden.nodes.is_empty() && hidden.values.is_empty());
        assert_eq!(hidden.focus, None);
        assert!(hidden
            .published
            .resolve_action(&app.borrow(), editor.id, AccessibilityAction::Focus)
            .is_none());
    }

    #[test]
    fn bounded_publication_uses_walk_geometry_and_executable_routes() {
        let mut tree = AppTree::new();
        let group = tree.push_view(tree.root(), "w-64 h-48").unwrap();
        tree.push_text(group, "Label", TextVariant::Body, "h-8")
            .unwrap();
        let action = tree.actions_mut().register_local(|_| {});
        let button = tree
            .push_button(
                group,
                "Press",
                ButtonVariant::Primary,
                "w-40 h-12",
                Some(action),
            )
            .unwrap();
        let scroll = tree.push_scroll_area(group, "w-48 h-20").unwrap();
        tree.push_text(scroll, "Scrolled text", TextVariant::Body, "h-8")
            .unwrap();
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                let mut app = app.borrow_mut();
                app.set_ui_scale(1.25);
                app.set_surface_size(800, 480, 2.0);
                app.set_focused_node(Some(button));
            },
        );
        let walk = walk.unwrap();
        let bounds = walk.frames.get(button).unwrap();
        let initial = plan(&app.borrow(), None, walk).unwrap();
        let [group, label, button_node, scrolled] = initial.nodes.as_slice() else {
            panic!("expected only the reviewed roles: {:?}", initial.nodes);
        };
        assert_eq!(group.role, AccessibilityRole::Group);
        assert_eq!(label.role, AccessibilityRole::StaticText);
        assert_eq!(label.parent, Some(group.id));
        assert_eq!(scrolled.name.as_deref(), Some("Scrolled text"));
        assert_eq!(scrolled.parent, Some(group.id));
        assert_eq!(button_node.role, AccessibilityRole::Button);
        assert_eq!(button_node.parent, Some(group.id));
        assert_eq!(
            button_node.bounds,
            [
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height
            ]
            .map(|v| f64::from(v) * 1.25)
        );
        assert_eq!(initial.focus, Some(button_node.id));
        assert!(button_node.focusable && button_node.pressable);
        assert_eq!(
            initial.published.press_routes.get(&button.into()),
            Some(&PressRoute::Button(action))
        );

        let core = app.borrow().core().unwrap().clone();
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                assert!(core
                    .borrow_mut()
                    .tree_mut()
                    .actions_mut()
                    .remove(action)
                    .is_some());
            },
        );
        let no_action = plan(&app.borrow(), Some(&initial.published), walk.unwrap()).unwrap();
        assert_eq!(no_action.nodes[2].id, button_node.id);
        assert!(!no_action.nodes[2].pressable);
        assert!(no_action.nodes[2].focusable);
    }

    #[test]
    fn toggle_group_publishes_all_items_and_dispatches_a_non_tab_stop() {
        use mikui_core::components::{ScrollArea, Spinner, Toggle, ToggleGroup, ToggleGroupItem};
        let core = Mikui::new().child(
            ScrollArea::new()
                .class("w-64 h-48")
                .child(Toggle::new().label("Bold").pressed(true))
                .child(Spinner::new().label("Saving changes"))
                .child(
                    ToggleGroup::single("Alignment")
                        .item(ToggleGroupItem::new("L").pressed(true))
                        .item(ToggleGroupItem::new("C").disabled(true))
                        .item(ToggleGroupItem::new("R").aria_label("Right")),
                ),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let first = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [bold, status, group, left, center, right] = first.nodes.as_slice() else {
            panic!("{:?}", first.nodes)
        };
        assert_eq!(
            first.values[&bold.id],
            AccessibilityValue::ToggleButton(true)
        );
        assert_eq!(status.name.as_deref(), Some("Saving changes"));
        assert!(!status.focusable && !status.pressable);
        assert!(!first.values.contains_key(&status.id));
        assert_eq!(group.role, AccessibilityRole::Group);
        assert_eq!(group.name.as_deref(), Some("Alignment"));
        assert_eq!(right.parent, Some(group.id));
        assert_eq!(right.name.as_deref(), Some("Right"));
        assert!(!center.enabled && !center.focusable && !center.pressable);
        assert!(right.focusable && right.pressable);
        let id = *app.borrow().focus_order().last().unwrap();
        assert_eq!(
            first.published.press_routes[&id.into()],
            PressRoute::ToggleButton
        );
        let press = |target| {
            first
                .published
                .resolve_action(&app.borrow(), target, AccessibilityAction::Press)
        };
        assert!(press(status.id).is_none());
        assert!(press(center.id).is_none());
        assert!(dispatch_action(&app, press(right.id)));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let after = plan(&app.borrow(), Some(&first.published), walk.unwrap()).unwrap();
        assert_eq!(after.values[&left.id], AccessibilityValue::Radio(false));
        assert_eq!(after.values[&right.id], AccessibilityValue::Radio(true));
    }

    #[test]
    fn avatar_alternatives_survive_unpublished_scroll_groups_without_focus() {
        use mikui_core::components::{Avatar, Image, ScrollArea};
        use mikui_runtime::TextureHandle;
        let core = Mikui::new().child(
            ScrollArea::new()
                .class("w-48 h-24")
                .child(Avatar::new("CN").image(Image::from_texture(TextureHandle(1), 32, 32)))
                .child(Avatar::new("JD"))
                .child(Image::from_texture(TextureHandle(2), 32, 32)),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let frame = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        assert_eq!(frame.nodes.len(), 2);
        for (leaf, name) in frame.nodes.iter().zip(["CN", "JD"]) {
            assert_eq!(leaf.role, AccessibilityRole::StaticText);
            assert_eq!(leaf.name.as_deref(), Some(name));
            assert!(!leaf.focusable && !leaf.pressable);
        }
    }

    #[test]
    fn acceptance_2_a_named_icon_is_published_and_a_decorative_icon_is_not() {
        use mikui_core::components::icon::fixture::check_document;
        use mikui_core::components::{Icon, IconLabel, ScrollArea};
        let core = Mikui::new().child(
            ScrollArea::new()
                .class("w-48 h-24")
                .child(Icon::from_document(
                    check_document(),
                    IconLabel::Named("Saved".into()),
                ))
                .child(Icon::from_document(check_document(), IconLabel::Decorative)),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let frame = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        assert_eq!(frame.nodes.len(), 1, "only the named icon is published");
        assert_eq!(frame.nodes[0].role, AccessibilityRole::StaticText);
        assert_eq!(frame.nodes[0].name.as_deref(), Some("Saved"));
    }

    #[test]
    fn avatar_table_publishes_only_visible_named_passive_leaves() {
        use mikui_core::components::{Avatar, Image, ScrollArea, Table, TableCell, TableRow};
        use mikui_runtime::TextureHandle;

        let image = || Image::from_texture(TextureHandle(1), 32, 32);
        let core = Mikui::new().child(
            ScrollArea::new().class("w-80 h-6").child(
                Table::new()
                    .row(
                        TableRow::new()
                            .cell(
                                TableCell::new()
                                    .child(Avatar::new("CN").image(image().class("w-1"))),
                            )
                            .cell(TableCell::new().child(Avatar::new("JD")))
                            .cell(TableCell::new().child(image())),
                    )
                    .row(
                        TableRow::new()
                            .cell(TableCell::new().child(Avatar::new("Clipped").image(image()))),
                    ),
            ),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let frame = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        assert_eq!(frame.nodes.len(), 2, "{:?}", frame.nodes);
        assert_eq!(frame.focus, None);
        assert_eq!(frame.nodes[0].bounds[2], 4.); // Native image keeps its crop width.
        for (leaf, name) in frame.nodes.iter().zip(["CN", "JD"]) {
            assert_eq!(leaf.role, AccessibilityRole::StaticText);
            assert_eq!(leaf.name.as_deref(), Some(name));
            assert_eq!(leaf.parent, None);
            assert!(leaf.bounds[3] > 0. && leaf.bounds[3] <= 24.);
            assert!(!leaf.focusable && !leaf.pressable);
            for action in [AccessibilityAction::Focus, AccessibilityAction::Press] {
                assert!(frame
                    .published
                    .resolve_action(&app.borrow(), leaf.id, action)
                    .is_none());
            }
        }
    }

    #[test]
    fn spinner_publishes_a_passive_name_beside_a_scroll_area_editor() {
        use mikui_core::components::{Progress, ScrollArea, Spinner, TextField};
        let core = Mikui::new().child(
            ScrollArea::new()
                .class("w-48 h-24")
                .child(Spinner::new().label("Saving changes"))
                .child(Progress::new("Upload").max(4.).value(1.))
                .child(TextField::new("Jo").placeholder("Name")),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let frame = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [status, upload, editor] = frame.nodes.as_slice() else {
            panic!("{:?}", frame.nodes)
        };
        assert_eq!(status.name.as_deref(), Some("Saving changes"));
        assert_eq!(status.role, AccessibilityRole::StaticText);
        assert!(!status.focusable && !status.pressable);
        assert!(!frame.values.contains_key(&status.id));
        assert_eq!(upload.name.as_deref(), Some("Upload"));
        assert!(!upload.focusable && !upload.pressable);
        assert_eq!(
            frame.values[&upload.id],
            AccessibilityValue::Progress { value: 1., max: 4. }
        );
        assert!(editor.focusable && !editor.pressable);
        assert_eq!(
            frame.values[&editor.id],
            AccessibilityValue::TextField("Jo".into())
        );
    }

    #[test]
    fn button_group_publishes_its_label_and_independent_button_actions() {
        use mikui_core::components::{Button, ButtonGroup};
        use std::cell::Cell;

        let calls = Rc::new(Cell::new(0));
        let button = |label, amount| {
            let calls = calls.clone();
            Button::new(label).on_press(move || calls.set(calls.get() + amount))
        };
        let core = Mikui::new().child(
            ButtonGroup::new()
                .label("Edit")
                .child(button("Cut", 1))
                .child(button("Copy", 2).disabled(true))
                .child(button("Paste", 4)),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let initial = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [group, cut, copy, paste] = initial.nodes.as_slice() else {
            panic!("expected the group and three buttons: {:?}", initial.nodes);
        };
        assert_eq!(group.role, AccessibilityRole::Group);
        assert_eq!(group.name.as_deref(), Some("Edit"));
        assert!(!group.focusable && !group.pressable);
        for (node, label) in [(cut, "Cut"), (copy, "Copy"), (paste, "Paste")] {
            assert_eq!(node.parent, Some(group.id));
            assert_eq!(node.role, AccessibilityRole::Button);
            assert_eq!(node.name.as_deref(), Some(label));
            assert!(node.bounds[2] > 0. && node.bounds[3] > 0.);
        }
        assert!(!copy.enabled && !copy.focusable && !copy.pressable);
        assert!(cut.focusable && cut.pressable && paste.focusable && paste.pressable);
        let buttons = [(cut.id, 1), (paste.id, 5)];
        let mut published = initial.publish(&app, true, |_, _, _| true).unwrap();
        for (id, total) in buttons {
            for action in [AccessibilityAction::Focus, AccessibilityAction::Press] {
                let dispatch = published.resolve_action(&app.borrow(), id, action);
                let (applied, walk) =
                    WgpuApp::update_owner_frame(&app, || {}, || dispatch_action(&app, dispatch));
                assert!(applied);
                let next = plan(&app.borrow(), Some(&published), walk.unwrap()).unwrap();
                assert_eq!(next.focus, Some(id));
                published = next.publish(&app, true, |_, _, _| true).unwrap();
            }
            assert_eq!(calls.get(), total);
        }
    }

    #[test]
    fn slider_requests_follow_the_visible_range_and_retire_on_disable() {
        use mikui_core::components::{ScrollArea, Slider};
        let core = Mikui::new()
            .child(
                ScrollArea::new().class("w-48 h-10").child(
                    Slider::new()
                        .class("w-16 h-16 shrink-0")
                        .min(-2.)
                        .max(8.)
                        .step(3.)
                        .value(8.),
                ),
            )
            .child(Slider::new().disabled(true))
            .child(Slider::new().class("w-0"));
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let initial = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [thumb, disabled, ..] = initial.nodes.as_slice() else {
            panic!("{:?}", initial.nodes)
        };
        let request = |plan: &Plan, target, action| {
            plan.published.resolve_action(&app.borrow(), target, action)
        };
        let id = thumb.id;
        assert!(thumb.focusable && !thumb.pressable);
        // The 12px thumb, clipped by the scroll area it reaches above.
        assert_eq!(thumb.bounds[2..], [12., 8.]);
        let value = |value: f64| AccessibilityValue::Thumb {
            min: -2.,
            value,
            max: 8.,
            vertical: false,
            text: None,
        };
        assert_eq!(initial.values[&id], value(8.));
        assert!(!disabled.enabled && !disabled.focusable && !disabled.pressable);
        for action in [
            AccessibilityAction::Focus,
            AccessibilityAction::Increment,
            AccessibilityAction::Decrement,
        ] {
            assert!(
                request(&initial, disabled.id, action).is_none(),
                "{action:?}"
            );
        }
        assert!(request(&initial, id, AccessibilityAction::Press).is_none());
        // The upper limit is off the step: down from it goes to the last step.
        let mut published = initial;
        let mut shown = 8.;
        for (action, expected) in [
            (AccessibilityAction::Decrement, 7.),
            (AccessibilityAction::Decrement, 4.),
            (AccessibilityAction::Increment, 7.),
            (AccessibilityAction::Increment, 8.),
        ] {
            let dispatch = request(&published, id, action);
            let (applied, walk) =
                WgpuApp::update_owner_frame(&app, || {}, || dispatch_action(&app, dispatch));
            assert!(applied, "{action:?} from {shown}");
            // Setting a value moves no focus.
            assert_eq!(app.borrow().focused_node(), None);
            published = plan(&app.borrow(), Some(&published.published), walk.unwrap()).unwrap();
            assert_eq!(published.values[&id], value(expected));
            shown = expected;
        }
        let focus = request(&published, id, AccessibilityAction::Focus);
        assert!(dispatch_action(&app, focus));
        let target = app.borrow().focused_node().unwrap();
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let focused = plan(&app.borrow(), Some(&published.published), walk.unwrap()).unwrap();
        assert_eq!(focused.focus, Some(id));
        {
            let app = app.borrow();
            let mut core = app.core().unwrap().borrow_mut();
            let root = slider::root_of(core.tree(), target).unwrap();
            let area = core.tree().get(root).unwrap().parent.unwrap();
            core.tree_mut()
                .set_presentation(area, mikui_runtime::view_geometry::DisabledScope);
        }
        assert!(request(&focused, id, AccessibilityAction::Increment).is_none());
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let inactive = plan(&app.borrow(), Some(&focused.published), walk.unwrap()).unwrap();
        assert_eq!(inactive.focus, None);
        assert!(request(&inactive, id, AccessibilityAction::Focus).is_none());
    }

    #[test]
    fn a_hand_pushed_slider_node_keeps_its_value_and_keys() {
        let mut core = Mikui::new();
        crate::slider_input::push_custom_slider(
            &mut core,
            None,
            serde_json::json!({"min": -2, "max": 8, "step": 3, "value": 8}),
            "",
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let initial = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [slider] = initial.nodes.as_slice() else {
            panic!("{:?}", initial.nodes)
        };
        let id = slider.id;
        let value = |value| AccessibilityValue::Slider {
            min: -2.,
            value,
            max: 8.,
        };
        assert_eq!(initial.values[&id], value(8.));
        let request = |action| initial.published.resolve_action(&app.borrow(), id, action);
        assert!(request(AccessibilityAction::Increment).is_none());
        assert!(dispatch_action(&app, request(AccessibilityAction::Focus)));
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                assert!(app
                    .borrow_mut()
                    .apply_slider_key(crate::platform::KeyCode::ArrowLeft.into()));
            },
        );
        let adjusted = plan(&app.borrow(), Some(&initial.published), walk.unwrap()).unwrap();
        assert_eq!(adjusted.focus, Some(id));
        assert_eq!(adjusted.values[&id], value(7.));
    }

    #[test]
    fn progress_uses_clipped_bounds_and_cannot_take_checkbox_focus() {
        use mikui_core::components::{Checkbox, Progress, ScrollArea, View};
        let core = Mikui::new().child(
            View::new()
                .class("w-64 h-48")
                .child(
                    ScrollArea::new()
                        .class("w-48 h-10")
                        .child(
                            Progress::new("Upload")
                                .value(1.125)
                                .max(7.5)
                                .class("w-16 h-16 shrink-0"),
                        )
                        .child(Progress::new("Clipped").class("w-16 h-16 shrink-0")),
                )
                .child(Progress::new("Sync").disabled(true))
                .child(Checkbox::new().default_checked(true)),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let plan = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [group, upload, sync, checkbox] = plan.nodes.as_slice() else {
            panic!("unexpected tree: {:?}", plan.nodes);
        };
        assert_eq!(plan.values.len(), 3);
        assert_eq!(
            plan.values[&upload.id],
            AccessibilityValue::Progress {
                value: 1.125,
                max: 7.5
            }
        );
        assert_eq!(
            plan.values[&sync.id],
            AccessibilityValue::IndeterminateProgress
        );
        assert_eq!(
            plan.values[&checkbox.id],
            AccessibilityValue::Checkbox(Some(true))
        );
        assert_eq!(upload.name.as_deref(), Some("Upload"));
        assert_eq!(upload.help.as_deref(), Some("15%"));
        assert_eq!(sync.help.as_deref(), Some("In progress"));
        assert!(!sync.enabled);
        for node in [upload, sync] {
            assert_eq!(node.parent, Some(group.id));
            assert!(!node.focusable && !node.pressable);
        }
        assert_eq!(upload.bounds[2], 64.0);
        assert!(upload.bounds[3] > 0.0 && upload.bounds[3] < 64.0);
        assert!(checkbox.focusable && checkbox.pressable);
        assert_eq!(app.borrow().focus_order().len(), 2);
    }

    #[test]
    fn checkbox_press_without_a_callback_updates_a_clipped_control_and_preserves_identity() {
        use mikui_core::components::{Checkbox, ScrollArea, View};
        let core = Mikui::new().child(
            View::new()
                .class("w-64 h-48")
                .child(
                    ScrollArea::new().class("w-48 h-10").child(
                        Checkbox::new()
                            .default_checked(true)
                            .indeterminate(true)
                            .class("w-16 h-16 shrink-0"),
                    ),
                )
                .child(Checkbox::new().disabled(true)),
        );
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let first = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [group, checkbox, disabled] = first.nodes.as_slice() else {
            panic!(
                "expected both checkboxes under the enclosing view: {:?}",
                first.nodes
            );
        };
        assert_eq!(
            first.values[&checkbox.id],
            AccessibilityValue::Checkbox(None)
        );
        assert_eq!(checkbox.parent, Some(group.id));
        assert!(checkbox.focusable && checkbox.pressable);
        assert!(!disabled.enabled && !disabled.pressable && !disabled.focusable);
        let order = app.borrow().focus_order();
        let [scroll, id] = order.as_slice() else {
            panic!("expected only ScrollArea and enabled Checkbox")
        };
        let viewport = app.borrow().scroll_viewports[scroll].rect;
        assert_eq!(checkbox.bounds[2], 64.0);
        assert!(checkbox.bounds[3] < 64.0);
        assert_eq!(
            checkbox.bounds[1] + checkbox.bounds[3],
            f64::from(viewport.height_end())
        );
        assert_eq!(
            first.published.press_routes.get(&(*id).into()),
            Some(&PressRoute::Checkbox)
        );
        let (applied, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || dispatch_action(&app, Some(Dispatch::CheckboxPress(*id))),
        );
        assert!(applied);
        let after = plan(&app.borrow(), Some(&first.published), walk.unwrap()).unwrap();
        assert_eq!(after.focus, Some(checkbox.id));
        assert_eq!(after.nodes[1].id, checkbox.id);
        assert_eq!(
            after.values[&checkbox.id],
            AccessibilityValue::Checkbox(Some(false))
        );
        let core = app.borrow().core().unwrap().clone();
        core.borrow_mut()
            .tree_mut()
            .set_custom_props(*id, &serde_json::json!({"disabled": true}));
        assert!(!dispatch_action(&app, Some(Dispatch::CheckboxPress(*id))));
    }

    #[test]
    fn scrolled_navigation_publishes_only_visible_frames_under_the_nearest_group() {
        use crate::components::WgpuNavigationMenu;
        use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu};

        let mut core = Mikui::new();
        let tree = core.tree_mut();
        let group = tree.push_view(tree.root(), "w-48 h-40").unwrap();
        let scroll = tree.push_scroll_area(group, "w-48 h-16").unwrap();
        let wrapper = tree.push_view(scroll, "h-32 shrink-0").unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let links = ["First", "Second", "Third"]
            .map(|name| NavigationItem::Link(NavigationLink::new(name, "/")));
        app.mount_navigation_menu(
            wrapper,
            "Sections",
            "h-32",
            WgpuNavigationMenu::new(NavigationMenu::new(links.into()), false),
            |_, _, _| {},
        )
        .unwrap();
        let app = Rc::new(RefCell::new(app));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let first = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [page, menu, top, middle] = first.nodes.as_slice() else {
            panic!("expected two visible links: {:?}", first.nodes);
        };
        assert_eq!(menu.role, AccessibilityRole::Navigation);
        assert_eq!(menu.parent, Some(page.id));
        assert_eq!(top.name.as_deref(), Some("First"));
        assert_eq!(middle.name.as_deref(), Some("Second"));
        for link in [top, middle] {
            assert_eq!(link.parent, Some(menu.id));
            assert!(link.focusable && link.pressable);
        }
        let viewport = app.borrow().scroll_viewports[&scroll].rect;
        assert_eq!(menu.bounds[3], f64::from(viewport.size.height));
        assert!(middle.bounds[3] < top.bounds[3]);
        assert_eq!(
            middle.bounds[1] + middle.bounds[3],
            f64::from(viewport.height_end())
        );

        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || assert!(app.borrow_mut().scroll_area_by(scroll, 100.0)),
        );
        let next = plan(&app.borrow(), Some(&first.published), walk.unwrap()).unwrap();
        let [_, landmark, second, last] = next.nodes.as_slice() else {
            panic!("expected the last two links: {:?}", next.nodes);
        };
        assert_eq!(landmark.id, menu.id);
        assert_eq!(landmark.parent, Some(page.id));
        assert_eq!(second.id, middle.id);
        assert_eq!(second.parent, Some(menu.id));
        assert_eq!(second.bounds[1], f64::from(viewport.origin.y));
        assert_eq!(last.name.as_deref(), Some("Third"));
        assert_eq!(last.parent, Some(menu.id));
    }

    #[test]
    fn combobox_publishes_its_editor_and_accepts_native_focus() {
        use mikui_core::components::{Combobox, Text, TextField};
        let core = Mikui::new()
            .child(Combobox::new("Fruit").item("Pear").value(0))
            .child(Combobox::new("Locked").disabled(true))
            .child(Text::new("Contact").variant(TextVariant::Heading2))
            .child(TextField::new("  Joé  ").placeholder("Name"));
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let initial = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [field, disabled, heading, plain] = initial.nodes.as_slice() else {
            panic!("expected two comboboxes, a heading and a plain text field")
        };
        assert_eq!(
            initial.values[&field.id],
            AccessibilityValue::ComboboxText("Pear".into())
        );
        assert_eq!(field.name.as_deref(), Some("Fruit"));
        assert_eq!(field.help.as_deref(), Some("Pear"));
        assert_eq!(
            field.role,
            AccessibilityRole::Disclosure { expanded: false }
        );
        assert!(field.focusable && !field.pressable);
        assert!(!disabled.enabled && !disabled.focusable);
        assert_eq!(initial.values[&heading.id], AccessibilityValue::Heading(2));
        assert!(!heading.focusable && !heading.pressable);
        assert_eq!(
            initial.values[&plain.id],
            AccessibilityValue::TextField("  Joé  ".into())
        );
        let id = app.borrow().focus_order()[0];
        let focus = |plan: &Plan, target| {
            let action =
                plan.published
                    .resolve_action(&app.borrow(), target, AccessibilityAction::Focus);
            assert!(dispatch_action(&app, action));
        };
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                focus(&initial, field.id);
                assert!(app.borrow_mut().open_combobox(id));
            },
        );
        let open = plan(&app.borrow(), Some(&initial.published), walk.unwrap()).unwrap();
        assert_eq!(open.focus, Some(field.id));
        assert_eq!(open.values[&heading.id], AccessibilityValue::Heading(2));
        assert!(open
            .published
            .resolve_action(&app.borrow(), heading.id, AccessibilityAction::Focus)
            .is_none());
        assert_eq!(
            open.nodes[0].role,
            AccessibilityRole::Disclosure { expanded: true }
        );
        assert_eq!(
            app.borrow()
                .core()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(id)
        );

        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || focus(&open, plain.id));
        let moved = plan(&app.borrow(), Some(&open.published), walk.unwrap()).unwrap();
        assert_eq!(moved.focus, Some(plain.id));
        assert_eq!(moved.values, initial.values);
        assert_eq!(
            moved.nodes[0].role,
            AccessibilityRole::Disclosure { expanded: false }
        );
        assert_eq!(
            app.borrow().text_field_ime_target().unwrap().0,
            app.borrow().focus_order()[1]
        );
    }

    #[test]
    fn navigation_menu_projects_landmark_disclosure_link_and_focus() {
        use crate::components::WgpuNavigationMenu;
        use mikui_core::headless::{
            NavigationItem, NavigationLink, NavigationMenu, NavigationTarget,
        };

        let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
        let root = app.core().unwrap().borrow().tree().root();
        let followed = Rc::new(RefCell::new(None));
        let capture = Rc::clone(&followed);
        let menu = app
            .mount_navigation_menu(
                root,
                "Main navigation",
                "",
                WgpuNavigationMenu::new(
                    NavigationMenu::new(vec![NavigationItem::Group {
                        label: "Learn".into(),
                        links: vec![NavigationLink::new("Documentation", "/docs").current(true)],
                    }]),
                    false,
                ),
                move |_, target, link| *capture.borrow_mut() = Some((target, link.clone())),
            )
            .unwrap();
        let core = app.core().unwrap().clone();
        let [trigger, link] = core
            .borrow()
            .tree()
            .get(menu)
            .unwrap()
            .children
            .clone()
            .try_into()
            .unwrap();
        let app = Rc::new(RefCell::new(app));
        let frame = |dispatch: Option<Dispatch>, previous: Option<&Published>| {
            let (_, walk) = WgpuApp::update_owner_frame(
                &app,
                || {},
                || {
                    if dispatch.is_some() {
                        assert!(dispatch_action(&app, dispatch));
                    }
                },
            );
            plan(&app.borrow(), previous, walk.unwrap()).unwrap()
        };
        let initial = frame(None, None);
        let [landmark, disclosure] = initial.nodes.as_slice() else {
            panic!("expected closed navigation landmark and trigger");
        };
        assert_eq!(landmark.role, AccessibilityRole::Navigation);
        assert_eq!(landmark.name.as_deref(), Some("Main navigation"));
        assert_eq!(disclosure.parent, Some(landmark.id));
        assert_eq!(
            disclosure.role,
            AccessibilityRole::Disclosure { expanded: false }
        );
        assert!(disclosure.focusable && disclosure.pressable);

        let open = frame(
            Some(Dispatch::NavigationPress(trigger)),
            Some(&initial.published),
        );
        assert_eq!(
            open.nodes[1].role,
            AccessibilityRole::Disclosure { expanded: true }
        );
        assert_eq!(open.focus, Some(disclosure.id));
        assert_eq!(open.nodes[2].name.as_deref(), Some("Documentation"));
        assert_eq!(
            open.nodes[2].role,
            AccessibilityRole::Link { current: true }
        );
        assert_eq!(open.nodes[2].parent, Some(landmark.id));
        assert!(open.nodes[2].focusable && open.nodes[2].pressable);
        assert_eq!(
            open.published.press_routes.get(&link.into()),
            Some(&PressRoute::Navigation)
        );
        let focused = frame(Some(Dispatch::Focus(link)), Some(&open.published));
        assert_eq!(focused.focus, Some(open.nodes[2].id));
        let closed = frame(
            Some(Dispatch::NavigationPress(link)),
            Some(&focused.published),
        );
        assert_eq!(closed.focus, Some(disclosure.id));
        assert_eq!(closed.nodes.len(), 2);
        assert_eq!(
            *followed.borrow(),
            Some((
                NavigationTarget::Link { group: 0, index: 0 },
                NavigationLink::new("Documentation", "/docs").current(true),
            ))
        );
        assert!(!dispatch_action(
            &app,
            Some(Dispatch::NavigationPress(link))
        ));
        assert_eq!(app.borrow().focused_node, Some(trigger));
    }

    #[test]
    fn sidebar_ax_press_and_focus_follow_modal_ownership_and_teardown() {
        use crate::sidebar::WgpuSidebar;
        use mikui_core::components::{Button, Checkbox, Label, TextField, View};
        use mikui_core::headless::SidebarSide;
        use AccessibilityAction::{Focus, Press};

        fn control(plan: &Plan, name: &str) -> u64 {
            let node = plan
                .nodes
                .iter()
                .find(|node| node.name.as_deref() == Some(name))
                .unwrap_or_else(|| panic!("missing {name} in {:?}", plan.nodes));
            assert!(node.enabled && node.focusable && node.pressable);
            assert!(node.bounds[2] > 0.0 && node.bounds[3] > 0.0);
            node.id
        }

        let mut app = crate::Mikui::new()
            .unwrap()
            .with_sidebar(
                WgpuSidebar::new(
                    "Navigation",
                    View::new()
                        .class("flex flex-col gap-2")
                        .child(Button::new("Projects").on_press(|| panic!("focus fired Press")))
                        .child(Checkbox::new().id("pinned").indeterminate(true))
                        .child(Label::new("Pinned").for_id("pinned"))
                        .child(TextField::new("").id("query").placeholder("Search")),
                    View::new()
                        .class("flex flex-col gap-2")
                        .child(Button::new("Background").on_press(|| panic!("modal leaked Press")))
                        .child(Checkbox::new().id("pinned"))
                        .child(Label::new("Alerts").for_id("pinned"))
                        .child(Label::new("Private").for_id("query"))
                        .child(TextField::new("").placeholder("Email")),
                )
                .side(SidebarSide::Right),
            )
            .into_app();
        app.set_surface_size(900, 420, 1.0);
        let app = Rc::new(RefCell::new(app));
        let frame = |previous: Option<&Plan>, request: Option<(u64, AccessibilityAction)>| {
            let previous = previous.map(|plan| &plan.published);
            let (_, walk) = WgpuApp::update_owner_frame(
                &app,
                || {},
                || {
                    if let Some((id, action)) = request {
                        let dispatch = previous.unwrap().resolve_action(&app.borrow(), id, action);
                        assert!(dispatch_action(&app, dispatch));
                    }
                },
            );
            plan(&app.borrow(), previous, walk.unwrap()).unwrap()
        };
        let desktop = frame(None, None);
        let hide = control(&desktop, "Hide sidebar");
        let collapsed = frame(Some(&desktop), Some((hide, Press)));
        assert_eq!(control(&collapsed, "Show sidebar"), hide);
        assert!(!collapsed
            .nodes
            .iter()
            .any(|node| node.name.as_deref() == Some("Projects")));

        app.borrow_mut().set_surface_size(640, 420, 1.0);
        let initial = frame(Some(&collapsed), None);
        let show = control(&initial, "Show sidebar");
        let background = control(&initial, "Background");
        let alerts = control(&initial, "Alerts");
        let field = |plan: &Plan, label: &str| {
            plan.nodes
                .iter()
                .find(|node| {
                    node.name.as_deref() == Some(label)
                        && matches!(
                            plan.values.get(&node.id),
                            Some(AccessibilityValue::TextField(_))
                        )
                })
                .map(|node| node.id)
        };
        let email = field(&initial, "Email").unwrap();
        let focused = frame(Some(&initial), Some((show, Focus)));
        assert_eq!(focused.focus, Some(show));
        let open = frame(Some(&focused), Some((show, Press)));
        let close = control(&open, "Close sidebar");
        assert_eq!(open.focus, Some(close));
        assert!(app.borrow().sidebar_modal().is_some());
        assert!(open.nodes.iter().all(|node| node.bounds[0] >= 352.0));
        assert_eq!(field(&open, "Email"), None);
        for id in [show, background, alerts, email] {
            for action in [Focus, Press] {
                assert!(open
                    .published
                    .resolve_action(&app.borrow(), id, action)
                    .is_none());
            }
        }
        let projects = control(&open, "Projects");
        let search = field(&open, "Search").unwrap();
        let editing = frame(Some(&open), Some((search, Focus)));
        assert_eq!(editing.focus, Some(search));
        assert!(app.borrow().text_field_ime_target().is_some());
        let moved = frame(Some(&editing), Some((projects, Focus)));
        assert!(app.borrow().text_field_ime_target().is_none());
        assert_eq!(moved.focus, Some(projects));
        let pinned = control(&moved, "Pinned");
        let toggled = frame(Some(&moved), Some((pinned, Press)));
        assert_eq!(toggled.focus, Some(pinned));
        assert_eq!(control(&toggled, "Pinned"), pinned);
        assert_eq!(
            toggled.values[&pinned],
            AccessibilityValue::Checkbox(Some(true))
        );
        let refocused = frame(Some(&toggled), Some((close, Focus)));
        assert_eq!(refocused.focus, Some(close));
        let closed = frame(Some(&refocused), Some((close, Press)));
        let restored = control(&closed, "Show sidebar");
        assert_eq!(closed.focus, Some(restored));
        assert_ne!(restored, show);
        assert!(closed
            .published
            .resolve_action(&app.borrow(), alerts, Press)
            .is_none());
        assert!(app.borrow().sidebar_modal().is_none());
        assert!(closed
            .published
            .resolve_action(&app.borrow(), pinned, Press)
            .is_none());
        assert!(closed
            .published
            .resolve_action(&app.borrow(), control(&closed, "Alerts"), Press)
            .is_some());
        assert!(!closed.nodes.iter().any(|node| node.id == close));
        assert!(closed
            .published
            .resolve_action(&app.borrow(), close, Press)
            .is_none());

        let reopened = frame(Some(&closed), Some((restored, Press)));
        let new_close = control(&reopened, "Close sidebar");
        assert_ne!(new_close, close);
        // The overlay paints outside its background's transform. Even a
        // transparent scope must leave the drawer and its own label intact.
        let scope = app.borrow().sidebar.as_ref().unwrap().scope;
        let core = app.borrow().core().unwrap().clone();
        assert!(core.borrow_mut().tree_mut().set_opacity(scope, 0.0));
        let masked = frame(Some(&reopened), None);
        let returned = control(&masked, "Pinned");
        assert_eq!(
            masked.values[&returned],
            AccessibilityValue::Checkbox(Some(true))
        );
        assert_ne!(returned, pinned);
        core.borrow_mut().tree_mut().remove_node(scope);
        assert!(masked
            .published
            .resolve_action(&app.borrow(), new_close, Press)
            .is_none());
        let removed = frame(Some(&masked), None);
        assert!(removed.nodes.is_empty());
        assert_eq!(removed.focus, None);
        assert!(app.borrow().sidebar.is_none());
    }

    #[test]
    fn equal_runtime_ids_and_revisions_do_not_authorize_another_tree() {
        let tree = AppTree::new();
        let replacement = AppTree::new();
        assert_eq!(tree.root(), replacement.root());
        assert_eq!(
            tree.subtree_revision(tree.root()),
            replacement.subtree_revision(replacement.root())
        );
        let version = TreeVersion::read(&tree);
        assert!(version.is_current(&tree));
        assert!(!version.is_current(&replacement));
    }

    #[test]
    fn ax_press_on_a_menu_item_and_an_alert_dialog_cancel_closes_and_refocuses_the_trigger() {
        use mikui_core::components::{alert_dialog, context_menu, AlertDialog, ContextMenu};

        let calls = Rc::new(std::cell::Cell::new(0));
        let count = calls.clone();
        let core = Mikui::new()
            .child(
                ContextMenu::new("Open menu")
                    .item("Copy")
                    .on_select(move |_| count.set(count.get() + 1)),
            )
            .child(AlertDialog::new("Delete"));
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let tree = app.borrow().core().unwrap().clone();
        let trigger_of = |type_name: &str| {
            tree.borrow()
                .tree()
                .nodes()
                .find(
                    |n| matches!(&n.kind, NodeKind::Custom { type_name: t, .. } if t == type_name),
                )
                .unwrap()
                .id
        };
        let (menu, dialog) = (
            trigger_of("context_menu_trigger"),
            trigger_of("alert_dialog_trigger"),
        );
        let frame = |previous: Option<&Published>, action: Option<(u64, AccessibilityAction)>| {
            let (_, walk) = WgpuApp::update_owner_frame(
                &app,
                || {},
                || {
                    if let Some((id, action)) = action {
                        let published = previous.unwrap();
                        let resolved = published.resolve_action(&app.borrow(), id, action);
                        assert!(dispatch_action(&app, resolved));
                    }
                },
            );
            plan(&app.borrow(), previous, walk.unwrap()).unwrap()
        };
        let control = |plan: &Plan, name: &str| {
            let node = plan
                .nodes
                .iter()
                .find(|node| node.name.as_deref() == Some(name))
                .unwrap_or_else(|| panic!("missing {name} in {:?}", plan.nodes));
            assert!(node.pressable, "{name} must accept Press");
            node.id
        };

        assert!(context_menu::open_context_menu(
            tree.borrow_mut().tree_mut(),
            menu
        ));
        let open = frame(None, None);
        let copy = control(&open, "Copy");
        frame(
            Some(&open.published),
            Some((copy, AccessibilityAction::Press)),
        );
        assert_eq!(calls.get(), 1, "the item runs exactly once");
        assert!(!context_menu::is_context_menu_open(
            tree.borrow().tree(),
            menu
        ));
        assert_eq!(app.borrow().focused_node, Some(menu));

        assert!(app.borrow_mut().open_alert_dialog_if_trigger(dialog));
        let open = frame(None, None);
        let cancel = control(&open, "Cancel");
        frame(
            Some(&open.published),
            Some((cancel, AccessibilityAction::Press)),
        );
        assert!(!alert_dialog::is_alert_dialog_open(
            tree.borrow().tree(),
            dialog
        ));
        assert_eq!(app.borrow().focused_node, Some(dialog));
    }

    #[test]
    fn ax_press_whose_handler_replaces_the_tree_does_not_act_on_the_new_tree() {
        use mikui_core::components::{alert_dialog, AlertDialog};
        fn trigger_of(tree: &AppTree) -> NodeId {
            tree.nodes()
                .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger"))
                .unwrap()
                .id
        }
        let shared: Rc<RefCell<Option<Rc<RefCell<Mikui>>>>> = Rc::default();
        let slot = shared.clone();
        let core = Mikui::new().child(AlertDialog::new("Delete").on_action(move || {
            // Replace the view with another, already open, dialog.
            let mut next = Mikui::new().child(AlertDialog::new("Delete"));
            let trigger = trigger_of(next.tree());
            assert!(alert_dialog::open_alert_dialog(next.tree_mut(), trigger));
            *slot.borrow().as_ref().unwrap().borrow_mut() = next;
        }));
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let core = app.borrow().core().unwrap().clone();
        *shared.borrow_mut() = Some(core.clone());
        let trigger = trigger_of(core.borrow().tree());
        assert!(app.borrow_mut().open_alert_dialog_if_trigger(trigger));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let open = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let action = alert_dialog::action_button_id(core.borrow().tree(), trigger).unwrap();
        let native = open
            .nodes
            .iter()
            .find(|node| node.name.as_deref() == Some("Continue"))
            .unwrap()
            .id;
        let resolved =
            open.published
                .resolve_action(&app.borrow(), native, AccessibilityAction::Press);
        assert!(matches!(resolved, Some(Dispatch::Press(..))));
        let before = core.borrow().tree().identity();
        assert!(dispatch_action(&app, resolved));
        let tree = core.borrow();
        let tree = tree.tree();
        assert!(!before.ptr_eq(&tree.identity()), "the handler ran");
        let replaced = trigger_of(tree);
        assert_eq!(
            alert_dialog::action_button_id(tree, replaced),
            Some(action),
            "the old id names the new dialog's action"
        );
        assert!(
            alert_dialog::is_alert_dialog_open(tree, replaced),
            "the old press must not close the new dialog"
        );
    }

    #[test]
    fn ax_press_enter_and_click_on_a_desktop_sidebar_trigger_focus_it_when_another_button_held_focus(
    ) {
        use crate::sidebar::WgpuSidebar;
        use mikui_core::components::{Button, View};
        use AccessibilityAction::{Focus, Press};

        let mut seen = Vec::new();
        for via in ["press", "enter", "click"] {
            let mut app = crate::Mikui::new()
                .unwrap()
                .with_sidebar(
                    WgpuSidebar::new(
                        "Navigation",
                        View::new(),
                        View::new().child(Button::new("Other").on_press(|| {})),
                    )
                    .default_open(false),
                )
                .into_app();
            app.set_surface_size(1200, 600, 1.0);
            let app = Rc::new(RefCell::new(app));
            let frame = |previous: Option<&Plan>, request: Option<(u64, AccessibilityAction)>| {
                let previous = previous.map(|plan| &plan.published);
                let (_, walk) = WgpuApp::update_owner_frame(
                    &app,
                    || {},
                    || {
                        if let Some((id, action)) = request {
                            let dispatch =
                                previous.unwrap().resolve_action(&app.borrow(), id, action);
                            assert!(dispatch_action(&app, dispatch));
                        }
                    },
                );
                plan(&app.borrow(), previous, walk.unwrap()).unwrap()
            };
            let named = |plan: &Plan, name: &str| {
                plan.nodes
                    .iter()
                    .find(|node| node.name.as_deref() == Some(name))
                    .unwrap_or_else(|| panic!("missing {name} in {:?}", plan.nodes))
                    .id
            };
            let initial = frame(None, None);
            let show = named(&initial, "Show sidebar");
            let other = named(&initial, "Other");
            let on_trigger = frame(Some(&initial), Some((show, Focus)));
            let trigger = app.borrow().focused_node.unwrap();
            let ready = if via == "enter" {
                on_trigger
            } else {
                let held = frame(Some(&on_trigger), Some((other, Focus)));
                assert_ne!(app.borrow().focused_node, Some(trigger));
                held
            };
            match via {
                "press" => {
                    frame(Some(&ready), Some((show, Press)));
                }
                "enter" => {
                    let enter = crate::platform::PhysicalKey::Code(crate::platform::KeyCode::Enter);
                    let mut app = app.borrow_mut();
                    assert_eq!(
                        app.route_activation_key(enter, true, false, false),
                        Some(true)
                    );
                    assert_eq!(
                        app.route_activation_key(enter, false, false, false),
                        Some(true)
                    );
                }
                _ => {
                    let mut app = app.borrow_mut();
                    let hit = app
                        .hit_tests
                        .iter()
                        .find(|hit| hit.node == trigger)
                        .unwrap()
                        .clone();
                    let point = crate::types::Point::new(
                        hit.rect.origin.x + hit.rect.size.width / 2.0,
                        hit.rect.origin.y + hit.rect.size.height / 2.0,
                    );
                    app.handle_mouse_press(point, std::time::Instant::now());
                    assert!(app.handle_mouse_release(point));
                }
            }
            frame(Some(&ready), None);
            let app = app.borrow();
            let sidebar = app.sidebar.as_ref().unwrap();
            assert!(!sidebar.is_modal(), "{via}: a desktop sidebar is inline");
            assert_eq!(
                app.focused_node,
                Some(trigger),
                "{via} must leave focus on the trigger"
            );
            seen.push((sidebar.is_open(), app.focused_node));
        }
        assert!(
            seen[0].0,
            "{seen:?}: activating the trigger opens the sidebar"
        );
        assert!(seen.iter().all(|state| *state == seen[0]), "{seen:?}");
    }
}

#[cfg(test)]
mod menubar_tests;

#[cfg(test)]
mod overlay_tests;
