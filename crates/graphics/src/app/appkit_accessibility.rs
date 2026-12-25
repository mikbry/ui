mod text_field;

use super::menubar::accessibility as menus;
use super::overlay_accessibility::{self, Hits, PartKind};
use super::{WalkSnapshot, WgpuApp};
use crate::components::navigation_menu::retained::{props, CONTROL, MENU};
use mikui_a11y::native::{
    HostActions, NativeAction, NativeNodeId, NativeProjection, NativeSnapshot,
};
use mikui_a11y::{AccessNode, AccessTarget, AccessTree, PartId};
use mikui_core::headless::{MenubarFocus, MenubarSelection};
use mikui_native::appkit::{
    AccessibilityAction, AccessibilityAttachment, AccessibilityNode, AccessibilityRole,
    AccessibilityValue, AppKitWindow,
};
use mikui_runtime::{
    view_geometry::ElementAttributes, AccessChecked, AccessRole, ActionId, AppTree, LocalAction,
    NodeId, NodeKind, RuntimeCtx,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Weak;

/// Result of one owned AppKit frame turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppKitFrame {
    pub action_applied: bool,
    pub presented: bool,
    pub published: bool,
}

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
    projection: NativeProjection,
    // Only the visible subset of the portable projection reaches AppKit.
    controls: HashSet<u64>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PressRoute {
    Button(ActionId),
    Popover(ActionId),
    Checkbox,
    ToggleButton,
    Sidebar(ActionId),
    Navigation,
    /// A routed View row or trigger of a menu.
    Overlay,
    Select,
    /// The trigger of a Dialog or an Alert Dialog.
    DialogTrigger,
    /// A painted part, with the action it would run.
    Part(PartKind, Option<ActionId>),
}

enum Dispatch {
    Focus(NodeId),
    PopoverPress(NodeId),
    Press(NodeId, LocalAction),
    CheckboxPress(NodeId),
    TogglePress(NodeId),
    SidebarPress(NodeId),
    NavigationPress(NodeId),
    OverlayPress(NodeId),
    /// Move a menu's highlight to a row without opening or choosing it.
    RowFocus(NodeId),
    /// Move a menubar's Tab stop to one of its triggers.
    BarFocus(NodeId),
    SelectPress(NodeId),
    DialogPress(NodeId),
    ContextRow(NodeId, usize, bool),
    Option(NodeId, usize, bool),
    Toast(PartId),
    Menubar(menus::Request),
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
        }
    }

    /// Whether the app has a declarative tree to project. A scene-only app
    /// (`Mikui::with_scene`) draws without native accessibility.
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
        dispatch: Option<Dispatch>,
        change: impl FnOnce(&mut WgpuApp),
        present: impl FnOnce(&WgpuApp) -> bool,
    ) -> AppKitFrame {
        let mut result = AppKitFrame::default();
        if self.window.is_closed() {
            return result;
        }

        let Self {
            window,
            app,
            attachment,
            tree_identity,
            published,
            ..
        } = self;
        let attachment = attachment.as_ref();
        let change = || {
            result.action_applied = dispatch_action(app, dispatch);
            {
                let mut app = app.borrow_mut();
                change(&mut app);
                let identity = app.core().map(|core| core.borrow().tree().identity());
                if !same_tree(tree_identity.as_ref(), identity.as_ref()) {
                    app.bind_interaction();
                    *tree_identity = identity;
                }
            }
            let metrics = window.content_view().metrics();
            let [width, height] = metrics.backing_size.map(|size| size.round() as u32);
            let mut app = app.borrow_mut();
            if app.last_surface_size != Some((width, height, metrics.scale_factor)) {
                app.set_surface_size(width, height, metrics.scale_factor as f32);
            }
            drop(app);
            // Capture the generation after native changes in this turn, before
            // the walk and the host's potentially reentrant presentation.
            attachment.and_then(AccessibilityAttachment::generation)
        };

        let (generation, walk) = if let Some(attachment) = attachment {
            WgpuApp::update_owner_frame(app, || attachment.invalidate(), change)
        } else {
            change();
            app.borrow_mut().update_frame();
            (None, None)
        };

        let plan = generation.zip(walk).and_then(|(generation, walk)| {
            plan(&app.borrow(), published.as_ref(), walk).map(|plan| (generation, plan))
        });
        if !window.is_closed() && !window.is_occluded() {
            result.presented = WgpuApp::present_owner_frame(app, present);
        }
        if let Some((generation, mut plan)) = plan {
            let attachment = attachment.expect("frame has an accessibility lease");
            let paint = std::mem::take(&mut plan.paint);
            if let Some(next) = plan.publish(app, result.presented, |nodes, focus, values| {
                attachment.publish_in_paint_order(generation, nodes, focus, values, paint)
            }) {
                *published = Some(next);
                result.published = true;
            }
        }
        if let Some(attachment) = attachment.filter(|_| !result.published) {
            attachment.note_unpublished_frame();
        }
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
        self.schedule_idle();
        result
    }

    fn resolve_action(&self) -> Option<Dispatch> {
        let (id, action) = self.attachment.as_ref()?.take_action()?;
        self.published
            .as_ref()?
            .resolve_action(&self.app.borrow(), id, action)
    }
}

impl Published {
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
        let source = target.owner();
        // A popup that stands in for its trigger hands the focus to it.
        let stands_for = || {
            current
                .targets()
                .map(|(trigger, _)| trigger)
                .find(|&trigger| current.active(trigger) == Some(target))
        };
        if let AccessTarget::Part(part) = target {
            return match PartKind::of(part)? {
                PartKind::MenubarTrigger(menu) => {
                    menus::resolve(app, tree, source, MenubarFocus::Trigger(menu), press)
                        .map(Dispatch::Menubar)
                }
                PartKind::MenubarItem(menu, item) => menus::resolve(
                    app,
                    tree,
                    source,
                    MenubarFocus::Item(MenubarSelection { menu, item }),
                    press,
                )
                .map(Dispatch::Menubar),
                PartKind::ContextItem(index) => Some(Dispatch::ContextRow(source, index, press)),
                PartKind::ListOption(index) => Some(Dispatch::Option(source, index, press)),
                PartKind::Toast(_) => press.then_some(Dispatch::Toast(part)),
                PartKind::MenubarPopup(_) | PartKind::ListBox | PartKind::HoverCard => {
                    (!press).then_some(Dispatch::Focus(source))
                }
                _ => None,
            };
        }
        if !press {
            let row = current
                .node(target)
                .is_some_and(|node| overlay_accessibility::is_menu_item(node.role))
                && in_menu(&current, target);
            return Some(if row {
                Dispatch::RowFocus(source)
            } else if overlay_accessibility::is_bar_trigger(&current, target) {
                Dispatch::BarFocus(source)
            } else if focus_routes.contains(&source) {
                Dispatch::Focus(source)
            } else {
                Dispatch::Focus(stands_for()?.owner())
            });
        }
        match local? {
            PressRoute::Button(action) => tree
                .actions()
                .get(action)
                .cloned()
                .map(|handler| Dispatch::Press(source, handler)),
            PressRoute::ToggleButton => Some(Dispatch::TogglePress(source)),
            PressRoute::Checkbox => Some(Dispatch::CheckboxPress(source)),
            PressRoute::Popover(_) => Some(Dispatch::PopoverPress(source)),
            PressRoute::Sidebar(_) => Some(Dispatch::SidebarPress(source)),
            PressRoute::Navigation => Some(Dispatch::NavigationPress(source)),
            PressRoute::Overlay => Some(Dispatch::OverlayPress(source)),
            PressRoute::Select => Some(Dispatch::SelectPress(source)),
            PressRoute::DialogTrigger => Some(Dispatch::DialogPress(source)),
            PressRoute::Part(..) => None,
        }
    }
}

/// Whether a menu is above this element (a menu bar is not a menu).
fn in_menu(access: &AccessTree, target: AccessTarget) -> bool {
    std::iter::successors(access.parent_of(target), |&t| access.parent_of(t))
        .any(|t| access.node(t).is_some_and(|n| n.role == AccessRole::Menu))
}

/// What the host can run for an element now: whether it takes focus, and how
/// it is pressed.
#[allow(clippy::too_many_arguments)] // One publication's shared state.
fn routes(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    access: &AccessTree,
    hits: &Hits<'_>,
    focus_routes: &HashSet<NodeId>,
    target: AccessTarget,
    node: &AccessNode,
) -> (bool, Option<PressRoute>) {
    let source = target.owner();
    let routed = focus_routes.contains(&source);
    if let AccessTarget::Part(part) = target {
        let Some(kind) = PartKind::of(part) else {
            return (false, None);
        };
        let runs = matches!(
            kind,
            PartKind::MenubarTrigger(_)
                | PartKind::MenubarItem(..)
                | PartKind::ContextItem(_)
                | PartKind::ListOption(_)
        );
        // A popup is focusable only to stand in for an owner that is off screen.
        let stands_in = matches!(
            kind,
            PartKind::MenubarPopup(_) | PartKind::ListBox | PartKind::HoverCard
        ) && node.focusable;
        // A composition refuses both on a Combobox option.
        let composing = matches!(kind, PartKind::ListOption(_))
            && app.preedit.is_some()
            && app.is_combobox_editor(source);
        let focus = (runs || stands_in) && routed && !node.disabled && !composing;
        // A toast button is pressed without taking focus.
        let pressed = matches!(kind, PartKind::Toast(_)) && !node.disabled;
        let press = ((focus || pressed) && !node.actions.is_empty())
            .then(|| PressRoute::Part(kind, overlay_accessibility::part_action(tree, part)));
        return (focus, press);
    }
    let live_hit = || hits.of(source).any(|hit| !hit.disabled);
    if overlay_accessibility::is_menu_item(node.role) {
        let live =
            !node.disabled && mikui_core::components::overlay::routed(tree, source) && live_hit();
        return (live, live.then_some(PressRoute::Overlay));
    }
    if tree
        .get(source)
        .is_some_and(|node| props(node, "select").is_some())
    {
        let live = routed && !node.disabled && access.node(target).is_some();
        return (live, live.then_some(PressRoute::Select));
    }
    // The trigger or link of a Navigation Menu, which its menu routes.
    if matches!(node.role, AccessRole::Button | AccessRole::Link)
        && tree
            .get(source)
            .is_some_and(|node| matches!(node.kind, NodeKind::View(_)))
        && mikui_core::components::overlay::routed(tree, source)
    {
        let focus = routed && !node.disabled && live_hit();
        let press = focus && !node.actions.is_empty();
        return (focus, press.then_some(PressRoute::Overlay));
    }
    // A button with no handler whose press opens a preview.
    if mikui_core::components::overlay::opens_on_press(tree, source)
        && tree.get(source).is_some_and(
            |node| matches!(&node.kind, NodeKind::Button(button) if button.on_press.is_none()),
        )
    {
        // Such a button is no focus stop, and a click still opens its card.
        let live = !node.disabled && live_hit();
        return (live && routed, live.then_some(PressRoute::Overlay));
    }
    // A panel takes focus when it has no control, or stands in for a trigger
    // that is off screen.
    if matches!(
        node.role,
        AccessRole::Dialog | AccessRole::AlertDialog | AccessRole::Group
    ) && node.focusable
        && !node.disabled
        && access
            .targets()
            .any(|(trigger, _)| access.active(trigger) == Some(target))
    {
        return (true, None);
    }
    let dialog = matches!(node.role, AccessRole::Dialog | AccessRole::AlertDialog);
    let focus = routed
        && (dialog
            || is_panel_scroll_region(tree, access, target)
            || is_focus_control(tree, walk, source)
            || tree.get(source).is_some_and(|node| {
                props(node, "context_menu_trigger").is_some()
                    || props(node, "hover_card_trigger").is_some()
                    || props(node, "alert_dialog_trigger").is_some()
            }));
    let press = focus
        .then(|| hits.of(source).find_map(|hit| press_route(app, tree, hit)))
        .flatten();
    (focus, press)
}

/// Whether this is a scroll area of a panel, which the keyboard scrolls.
fn is_panel_scroll_region(tree: &AppTree, access: &AccessTree, target: AccessTarget) -> bool {
    let scrolls = tree
        .get(target.owner())
        .is_some_and(|node| matches!(node.kind, NodeKind::ScrollArea(_)));
    scrolls
        && std::iter::successors(access.parent_of(target), |&t| access.parent_of(t)).any(|t| {
            access
                .node(t)
                .is_some_and(|node| is_panel(tree, node.role, t.owner()))
        })
}

fn dispatch_action(app: &RefCell<WgpuApp>, action: Option<Dispatch>) -> bool {
    app.borrow_mut().bind_interaction();
    match action {
        Some(Dispatch::Menubar(request)) => return request.apply(app),
        Some(Dispatch::OverlayPress(node)) => {
            let mut app = app.borrow_mut();
            app.begin_native_press(node);
            return app.activate_overlay(node);
        }
        Some(Dispatch::RowFocus(node)) => {
            let mut app = app.borrow_mut();
            app.blur_focused_text_field();
            // Already highlighted rows report no change.
            app.route_anchored_input(node, mikui_core::components::overlay::Input::Key(""));
        }
        Some(Dispatch::BarFocus(node)) => {
            let mut app = app.borrow_mut();
            let Some(core) = app.core().cloned() else {
                return false;
            };
            let bounds = app.overlay_bounds();
            let focus = mikui_core::components::menubar::focus_trigger(
                core.borrow_mut().tree_mut(),
                node,
                bounds,
            );
            return app.finish_overlay_transition(focus);
        }
        Some(Dispatch::SelectPress(node)) => {
            let mut app = app.borrow_mut();
            app.begin_native_press(node);
            app.blur_focused_text_field();
            app.set_focused_node(Some(node));
            app.invalidate_focus_paint();
            let Some(core) = app.core().cloned() else {
                return false;
            };
            let action = mikui_core::components::select::toggle(core.borrow_mut().tree_mut(), node);
            if let Some(action) = action {
                app.fire_action_id(action);
            }
        }
        Some(Dispatch::DialogPress(node)) => {
            let mut app = app.borrow_mut();
            app.begin_native_press(node);
            app.set_focused_node(Some(node));
            app.invalidate_focus_paint();
            return app.open_alert_dialog_if_trigger(node);
        }
        Some(Dispatch::Option(node, index, press)) => {
            let mut app = app.borrow_mut();
            if app.is_combobox_editor(node) {
                return app.choose_combobox_option(node, index, press);
            }
            app.blur_focused_text_field();
            app.set_focused_node(Some(node));
            app.invalidate_focus_paint();
            let Some(core) = app.core().cloned() else {
                return false;
            };
            if press {
                let action = mikui_core::components::select::select(
                    core.borrow_mut().tree_mut(),
                    node,
                    index,
                );
                if let Some(action) = action {
                    app.fire_action_id(action);
                }
            } else {
                let mut core = core.borrow_mut();
                let tree = core.tree_mut();
                let Some(mut props) = tree
                    .get(node)
                    .and_then(|node| props(node, "select"))
                    .cloned()
                else {
                    return false;
                };
                props["highlighted"] = index.into();
                tree.set_custom_props(node, &props);
            }
        }
        Some(Dispatch::Toast(part)) => {
            let mut app = app.borrow_mut();
            // A toast past its deadline is gone, painted or not.
            app.refresh_toasts(std::time::Instant::now());
            let Some(action) = overlay_accessibility::toast_action(&app, part) else {
                return false;
            };
            return app.apply_toast(action);
        }
        Some(Dispatch::ContextRow(trigger, index, press)) => {
            let mut app = app.borrow_mut();
            let Some(core) = app.core().cloned() else {
                return false;
            };
            use mikui_core::components::context_menu;
            let Some(&item) = context_menu::item_ids(core.borrow().tree(), trigger).get(index)
            else {
                return false;
            };
            app.set_focused_node(Some(trigger));
            context_menu::set_highlighted(core.borrow_mut().tree_mut(), trigger, item);
            app.invalidate_focus_paint();
            if press {
                return app.confirm_context_row(trigger);
            }
        }
        Some(Dispatch::Focus(node)) => {
            let mut app = app.borrow_mut();
            if app.interaction.focused_node == Some(node) {
                // The host can move the editor independently of keyboard
                // focus. Repair only that handoff, preserving live preedit.
                app.handle_text_field_focus_click(Some(node));
            } else {
                app.focus_tab_stop(node);
            }
        }
        Some(Dispatch::TogglePress(node)) => {
            let handler = {
                let mut app = app.borrow_mut();
                let Some(core) = app.core().cloned() else {
                    return false;
                };
                let Some(action) = mikui_core::components::toggle_group::activate(
                    core.borrow_mut().tree_mut(),
                    node,
                ) else {
                    return false;
                };
                app.blur_focused_text_field();
                app.sync_focused_node_on_click(Some(node));
                action.and_then(|id| core.borrow().tree().actions().get(id).cloned())
            };
            return handler.is_none_or(|handler| invoke_handler(app, handler));
        }
        Some(Dispatch::CheckboxPress(node)) => {
            let handler = {
                let mut app = app.borrow_mut();
                let Some(core) = app.core().cloned() else {
                    return false;
                };
                if !core.borrow().tree().get(node).is_some_and(enabled_checkbox) {
                    return false;
                }
                app.blur_focused_text_field();
                app.sync_focused_node_on_click(Some(node));
                let mut core = core.borrow_mut();
                let tree = core.tree_mut();
                // Space and pointer release use this same write-back. A missing
                // callback still leaves a successfully toggled checkbox.
                mikui_core::components::checkbox::activate(tree, node)
                    .and_then(|action| tree.actions().get(action).cloned())
            };
            return handler.is_none_or(|handler| invoke_handler(app, handler));
        }
        Some(Dispatch::PopoverPress(node)) => {
            let mut app = app.borrow_mut();
            app.begin_native_press(node);
            return app.activate_popover(node);
        }
        Some(Dispatch::SidebarPress(node)) => {
            let mut app = app.borrow_mut();
            app.begin_native_press(node);
            return app.activate_sidebar(node);
        }
        Some(Dispatch::NavigationPress(node)) => {
            let mut app = app.borrow_mut();
            {
                let Some(core) = app.core() else { return false };
                if app
                    .navigation_menu_index_in(core.borrow().tree(), node)
                    .is_none()
                {
                    return false;
                }
            }
            app.blur_focused_text_field();
            app.set_focused_node(Some(node));
            app.invalidate_focus_paint();
            return app.activate_navigation_control(node);
        }
        Some(Dispatch::Press(node, handler)) => {
            let tree = app.borrow_mut().begin_native_press(node);
            let ran = invoke_handler(app, handler);
            if ran {
                app.borrow_mut().finish_native_press(node, tree);
            }
            return ran;
        }
        None => return false,
    }
    true
}

fn invoke_handler(app: &RefCell<WgpuApp>, handler: LocalAction) -> bool {
    let Ok(mut handler) = handler.try_borrow_mut() else {
        return false;
    };
    let mut ctx = RuntimeCtx::default();
    // No app/core/tree or native state borrow spans user code.
    handler(&mut ctx);
    drop(handler);
    app.borrow_mut().finish_local_action(ctx);
    true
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
            projection,
            controls: nodes
                .iter()
                .filter(|n| n.focusable || n.pressable)
                .map(|n| n.id)
                .collect(),
            #[cfg(test)]
            menus: menus::Projection { popup },
        },
        nodes,
        values,
        focus,
        paint,
    })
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

fn enabled_checkbox(node: &mikui_runtime::Node) -> bool {
    props(node, "checkbox").is_some_and(|props| props.is_object() && props["disabled"] != true)
}

fn is_focus_control(tree: &AppTree, walk: &WalkSnapshot, id: NodeId) -> bool {
    tree.get(id).is_some_and(|node| {
        matches!(node.kind, NodeKind::Button(_))
            || text_field::focusable(node, walk)
            || enabled_checkbox(node)
            || mikui_core::components::toggle_group::enabled(tree, id)
            || (walk.frames.get(id).is_ok()
                && props(node, "chart")
                    .and_then(mikui_core::components::chart::model)
                    .is_some())
            || (props(node, "slider").is_some()
                && crate::walker::is_keyboard_focusable(node)
                && walk.frames.get(id).is_ok())
            || crate::components::navigation_menu::retained::enabled(node)
    })
}

fn press_route(
    app: &WgpuApp,
    tree: &AppTree,
    hit: &crate::walker::HitTestEntry,
) -> Option<PressRoute> {
    if hit.disabled {
        return None;
    }
    let node = tree.get(hit.node)?;
    if mikui_core::components::toggle_group::enabled(tree, hit.node) && hit.action.is_none() {
        return Some(PressRoute::ToggleButton);
    }
    if enabled_checkbox(node) && hit.action.is_none() {
        return Some(PressRoute::Checkbox);
    }
    if props(node, "alert_dialog_trigger").is_some() {
        return Some(PressRoute::DialogTrigger);
    }
    if props(node, CONTROL).is_some() && app.navigation_menu_index_in(tree, hit.node).is_some() {
        return Some(PressRoute::Navigation);
    }
    let NodeKind::Button(button) = &node.kind else {
        return None;
    };
    let action = button.on_press?;
    if hit.action != Some(action) || tree.actions().get(action).is_none() {
        return None;
    }
    // Keep validating the action identity for retained triggers. Their
    // owners handle the state change just as for keyboard and pointer input.
    if mikui_core::components::popover::Parts::for_trigger(tree, hit.node).is_some() {
        return Some(PressRoute::Popover(action));
    }
    if app
        .sidebar
        .as_ref()
        .is_some_and(|sidebar| sidebar.owns_button(hit.node))
    {
        return Some(PressRoute::Sidebar(action));
    }
    Some(PressRoute::Button(action))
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
        // A scroll area of a panel that takes the keyboard's focus.
        let region = matches!(runtime.kind, NodeKind::ScrollArea(_))
            && within_panel.contains(&node.id)
            && node.actions.contains(&NativeAction::Focus);
        // Same built-in role and ancestor allowlist as the AppKit owner pilot.
        let name = node.name.clone();
        let mut help = node.description.clone();
        let mut value = None;
        let role = match (&runtime.kind, node.role) {
            (NodeKind::TextField(field), AccessRole::TextField) => {
                value = Some(text_field::committed_value(field));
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
            (NodeKind::ScrollArea(_), AccessRole::ScrollView)
                if region || panel.is_some() && runtime.parent == panel =>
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
            (_, AccessRole::Button) if props(runtime, CONTROL).is_some() => {
                AccessibilityRole::Disclosure {
                    expanded: props(runtime, CONTROL)
                        .is_some_and(|props| props["expanded"] == true),
                }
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
        // The panel is a group, but its trigger may have crossed unpublished
        // scroll wrappers. Attach both to the same visible ancestor so the
        // panel and its actions survive the catalogue's preview ScrollArea.
        let open_panel = app.popovers.panels().any(|parts| parts.panel == source);
        if table_leaf
            || region
            || open_panel
            || routed_button
            || matches!(value, Some(AccessibilityValue::Chart(_)))
            || props(runtime, "toggle_group").is_some()
            || matches!(
                node.role,
                AccessRole::Navigation
                    | AccessRole::Checkbox(_)
                    | AccessRole::TextField
                    | AccessRole::Slider
                    | AccessRole::ProgressBar
                    | AccessRole::Status
                    | AccessRole::ToggleButton(_)
                    | AccessRole::Radio(_)
            )
        {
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
                if !transparent || (requires_frame && walk.frames.get(source).is_err()) {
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

/// Whether this element is a panel made of nodes.
fn is_panel(tree: &AppTree, role: AccessRole, source: NodeId) -> bool {
    matches!(role, AccessRole::Dialog | AccessRole::AlertDialog)
        || tree
            .presentation::<ElementAttributes>(source)
            .is_some_and(|attributes| {
                attributes.0.iter().any(|(key, value)| {
                    *key == "data-slot"
                        && matches!(
                            value.as_str(),
                            "hover-card-content" | "navigation-menu-content"
                        )
                })
            })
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
        AccessRole::ComboBox if matches!(runtime.kind, NodeKind::TextField(_)) => (
            disclosure(expanded == Some(true)),
            Some(AccessibilityValue::ComboboxText(
                snapshot.value(node.id)?.to_owned(),
            )),
        ),
        AccessRole::ComboBox => {
            let props = props(runtime, "select")?;
            (
                disclosure(expanded == Some(true)),
                Some(AccessibilityValue::PopUpButton {
                    selected: mikui_core::components::select::trigger_label(props).to_owned(),
                }),
            )
        }
        AccessRole::Group if props(runtime, "context_menu_trigger").is_some() => {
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
        let [slider, disabled] = initial.nodes.as_slice() else {
            panic!("{:?}", initial.nodes)
        };
        let request = |plan: &Plan, target, action| {
            plan.published.resolve_action(&app.borrow(), target, action)
        };
        let id = slider.id;
        assert!(slider.focusable && !slider.pressable);
        assert_eq!(slider.bounds[2], 64.);
        assert!(slider.bounds[3] > 0. && slider.bounds[3] <= 40.);
        assert_eq!(
            initial.values[&id],
            AccessibilityValue::Slider {
                min: -2.,
                value: 8.,
                max: 8.
            }
        );
        assert!(!disabled.enabled && !disabled.focusable && !disabled.pressable);
        assert!(request(&initial, disabled.id, AccessibilityAction::Focus).is_none());
        assert!(request(&initial, id, AccessibilityAction::Press).is_none());
        let focus = request(&initial, id, AccessibilityAction::Focus);
        assert!(dispatch_action(&app, focus));
        let target = app.borrow().focused_node().unwrap();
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
        assert_eq!(
            adjusted.values[&id],
            AccessibilityValue::Slider {
                min: -2.,
                value: 7.,
                max: 8.
            }
        );
        app.borrow()
            .core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_custom_props(target, &serde_json::json!({"disabled": true}));
        assert!(request(&adjusted, id, AccessibilityAction::Focus).is_none());
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let inactive = plan(&app.borrow(), Some(&adjusted.published), walk.unwrap()).unwrap();
        assert_eq!(inactive.focus, None);
        assert!(request(&inactive, id, AccessibilityAction::Focus).is_none());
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
