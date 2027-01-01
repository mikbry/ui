//! What a native host can run for an element of the shared tree, and how it
//! runs it. AppKit and the owner that Windows and Linux share both use these,
//! so an element takes focus or a press on one host as on the others, and
//! through the same component route as the pointer and the keyboard.

use super::menubar::accessibility as menus;
use super::overlay_accessibility::{self, Hits, PartKind};
use super::{WalkSnapshot, WgpuApp};
use crate::components::navigation_menu::retained::{props, CONTROL};
use mikui_a11y::{AccessNode, AccessTarget, AccessTree, PartId};
use mikui_core::components::view_input::{TabStopOnly, TabindexFocus, ViewEvent, ViewInput};
use mikui_core::headless::{MenubarFocus, MenubarSelection};
use mikui_runtime::{
    view_geometry::ElementAttributes, AccessRole, ActionId, AppTree, LocalAction, NodeId, NodeKind,
    RuntimeCtx,
};
use std::cell::RefCell;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PressRoute {
    Button(ActionId),
    Popover(ActionId),
    Checkbox,
    ToggleButton,
    Sidebar(ActionId),
    Navigation,
    /// A routed View row or trigger of a menu.
    Overlay,
    Select,
    Tab,
    /// The trigger of a Dialog or an Alert Dialog.
    DialogTrigger,
    /// A painted part, with the action it would run.
    Part(PartKind, Option<ActionId>),
}

pub(super) enum Dispatch {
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
    TabFocus(NodeId),
    TabPress(NodeId),
    DialogPress(NodeId),
    ContextRow(NodeId, usize, bool),
    /// A row of the submenu that the second value's row owns.
    ContextSubrow(NodeId, usize, usize, bool),
    Option(NodeId, usize, bool),
    Toast(PartId),
    Menubar(menus::Request),
    /// A Slider's thumb to a value. Only AppKit asks for it.
    #[cfg_attr(
        not(all(target_os = "macos", feature = "appkit-host")),
        allow(dead_code)
    )]
    SetValue(NodeId, f32),
}

/// The request this target's focus or press becomes, or `None` if nothing
/// would run. `local` is the press route of the target, where it has one. A
/// host offers an action only if this takes it, so offered and accepted agree.
#[allow(clippy::too_many_arguments)] // One publication's shared state.
pub(super) fn dispatch_of(
    app: &WgpuApp,
    tree: &AppTree,
    current: &AccessTree,
    focus_routes: &HashSet<NodeId>,
    target: AccessTarget,
    press: bool,
    local: Option<PressRoute>,
) -> Option<Dispatch> {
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
            PartKind::MenubarTrigger(menu) => menus::resolve(
                app,
                tree,
                focus_routes,
                source,
                MenubarFocus::Trigger(menu),
                press,
            )
            .map(Dispatch::Menubar),
            PartKind::MenubarItem(menu, item) => menus::resolve(
                app,
                tree,
                focus_routes,
                source,
                MenubarFocus::Item(MenubarSelection { menu, item }),
                press,
            )
            .map(Dispatch::Menubar),
            PartKind::ContextItem(index) => Some(Dispatch::ContextRow(source, index, press)),
            PartKind::ContextSubitem(owner, index) => {
                Some(Dispatch::ContextSubrow(source, owner, index, press))
            }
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
            && in_menu(current, target)
            || is_list_item(tree, source);
        return Some(if row {
            Dispatch::RowFocus(source)
        } else if overlay_accessibility::is_bar_trigger(current, target) {
            Dispatch::BarFocus(source)
        } else if current
            .node(target)
            .is_some_and(|node| matches!(node.role, AccessRole::Tab(_)))
        {
            Dispatch::TabFocus(source)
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
        PressRoute::Tab => Some(Dispatch::TabPress(source)),
        PressRoute::DialogTrigger => Some(Dispatch::DialogPress(source)),
        PressRoute::Part(..) => None,
    }
}

/// Whether `node` is an item of a Select's own list.
fn is_list_item(tree: &AppTree, node: NodeId) -> bool {
    use mikui_core::components::select;
    select::list_trigger(tree, node).is_some_and(|trigger| {
        select::list_items(tree, trigger)
            .iter()
            .any(|&(control, _)| control == node)
    })
}

/// Whether a menu is above this element (a menu bar is not a menu).
fn in_menu(access: &AccessTree, target: AccessTarget) -> bool {
    std::iter::successors(access.parent_of(target), |&t| access.parent_of(t))
        .any(|t| access.node(t).is_some_and(|n| n.role == AccessRole::Menu))
}

/// What the host can run for an element now: whether it takes focus, and how
/// it is pressed.
#[allow(clippy::too_many_arguments)] // One publication's shared state.
pub(super) fn routes(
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
                | PartKind::ContextSubitem(..)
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
    let list = mikui_core::components::select::list_trigger(tree, source);
    if overlay_accessibility::is_menu_item(node.role) || is_list_item(tree, source) {
        let live =
            !node.disabled && mikui_core::components::overlay::routed(tree, source) && live_hit();
        return (live, live.then_some(PressRoute::Overlay));
    }
    if tree
        .get(source)
        .is_some_and(|node| props(node, "select").is_some())
    {
        let live = routed && !node.disabled && access.node(target).is_some();
        // A list of its own opens and closes as a menu does.
        let press = if list.is_some() {
            PressRoute::Overlay
        } else {
            PressRoute::Select
        };
        return (live, live.then_some(press));
    }
    // A tab of a view's own list. With a tabindex group every member takes the
    // focus, not only the one in the Tab order.
    if matches!(node.role, AccessRole::Tab(_)) && ViewInput::may_focus(tree, source) {
        let shown = walk.frames.get(source).is_ok();
        let grouped = ViewInput::owner(tree, source, false)
            .is_some_and(|root| tree.presentation::<TabindexFocus>(root).is_some());
        let focus = shown && (grouped || routed);
        // A press needs no focus route: a list without the group has one for
        // its selected tab only.
        let press = shown && !node.actions.is_empty();
        return (focus, press.then_some(PressRoute::Tab));
    }
    // The shown panel of a view's own tabs, a stop of the Tab key and no more.
    if node.role == AccessRole::TabPanel && tree.presentation::<TabStopOnly>(source).is_some() {
        return (routed && walk.frames.get(source).is_ok(), None);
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
                    || props(
                        node,
                        mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER,
                    )
                    .is_some()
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

pub(super) fn dispatch_action(app: &RefCell<WgpuApp>, action: Option<Dispatch>) -> bool {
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
            let list_item = app
                .core()
                .is_some_and(|core| is_list_item(core.borrow().tree(), node));
            // Already highlighted rows report no change.
            app.route_anchored_input(
                node,
                if list_item {
                    mikui_core::components::overlay::Input::Hover
                } else {
                    mikui_core::components::overlay::Input::Key("")
                },
            );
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
        Some(Dispatch::TabFocus(node)) => {
            let mut app = app.borrow_mut();
            app.blur_focused_text_field();
            app.focus_tab_stop(node);
            app.focus_member(node);
        }
        Some(Dispatch::TabPress(node)) => {
            let mut app = app.borrow_mut();
            app.begin_native_press(node);
            app.focus_member(node);
            return app.dispatch_view_input(node, ViewEvent::Activate(node));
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
            let now = app.clock.now();
            app.refresh_toasts(now);
            let Some(action) = overlay_accessibility::toast_action(&app, part) else {
                return false;
            };
            return app.apply_toast(action);
        }
        Some(Dispatch::ContextSubrow(trigger, owner, index, press)) => {
            let mut app = app.borrow_mut();
            return app.choose_rich_row(trigger, Some(owner), index, press);
        }
        Some(Dispatch::ContextRow(trigger, index, press)) => {
            let mut app = app.borrow_mut();
            let Some(core) = app.core().cloned() else {
                return false;
            };
            if super::context_menu::is_rich(core.borrow().tree(), trigger) {
                return app.choose_rich_row(trigger, None, index, press);
            }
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
        Some(Dispatch::SetValue(node, value)) => {
            use mikui_core::components::view_input::ViewEvent;
            return app
                .borrow_mut()
                .dispatch_view_input(node, ViewEvent::Value(node, value));
        }
        Some(Dispatch::Focus(node)) => {
            let mut app = app.borrow_mut();
            if app.interaction.focused_node == Some(node) {
                // The host can move the editor independently of keyboard
                // focus. Repair only that handoff, preserving live preedit.
                app.handle_text_field_focus_click(Some(node));
                // The page may have been scrolled away from it since.
                app.scroll_into_view(node);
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

fn enabled_checkbox(node: &mikui_runtime::Node) -> bool {
    props(node, "checkbox").is_some_and(|props| props.is_object() && props["disabled"] != true)
}

pub(super) fn is_focus_control(tree: &AppTree, walk: &WalkSnapshot, id: NodeId) -> bool {
    tree.get(id).is_some_and(|node| {
        matches!(node.kind, NodeKind::Button(_))
            || editor_focusable(node, walk)
            || enabled_checkbox(node)
            || mikui_core::components::toggle_group::enabled(tree, id)
            || (walk.frames.get(id).is_ok()
                && props(node, "chart")
                    .and_then(mikui_core::components::chart::model)
                    .is_some())
            || (props(node, "slider").is_some()
                && crate::walker::is_keyboard_focusable(node)
                && walk.frames.get(id).is_ok())
            || (mikui_core::components::slider::thumb(tree, id)
                .is_some_and(|thumb| !thumb.disabled)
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

/// Whether this is an enabled text editor on screen.
fn editor_focusable(node: &mikui_runtime::Node, walk: &WalkSnapshot) -> bool {
    let enabled = match &node.kind {
        NodeKind::TextField(field) => !field.disabled,
        NodeKind::Custom { type_name, props } => {
            type_name == "textarea" && props["disabled"] != true
        }
        _ => false,
    };
    enabled && walk.frames.get(node.id).is_ok()
}

/// Whether this element is a panel made of nodes.
pub(super) fn is_panel(tree: &AppTree, role: AccessRole, source: NodeId) -> bool {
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
