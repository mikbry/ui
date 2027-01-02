//! What one completed frame gives Windows and Linux: the elements, where they
//! are painted, where the focus is, and what each offered action runs. The
//! owner stages, checks after presentation and resolves a request through
//! [`offers`], so what is offered and what is accepted cannot differ.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use mikui_a11y::{AccessNode, AccessTarget, AccessTree};
use mikui_core::components::popover;
use mikui_runtime::{
    AccessAction, AccessRole, ActionId, AppTree, NodeId, NodeKind, RuntimeCtx, TextFieldKind,
};

use crate::app::native_routes::{dispatch_of, routes, Dispatch, PressRoute};
use crate::app::overlay_accessibility::{self, Hits};
use crate::app::{WalkSnapshot, WgpuApp};

// A registry can be replaced without touching the tree or even changing
// ActionId. Compare the actual allocation without keeping user code alive.
type WeakAction = std::rc::Weak<RefCell<dyn FnMut(&mut RuntimeCtx)>>;

/// What an element's actions would run.
pub(super) struct Identity {
    route: Option<PressRoute>,
    handlers: Vec<(ActionId, Option<WeakAction>)>,
}

#[cfg(test)]
impl Identity {
    pub(super) fn action(&self) -> ActionId {
        match self.route {
            Some(PressRoute::Button(action)) => action,
            route => panic!("not a plain button: {route:?}"),
        }
    }
}

impl PartialEq for Identity {
    fn eq(&self, other: &Self) -> bool {
        let same = |a: &(ActionId, Option<WeakAction>), b: &(ActionId, Option<WeakAction>)| {
            a.0 == b.0
                && match (&a.1, &b.1) {
                    (Some(a), Some(b)) => a.ptr_eq(b),
                    (None, None) => true,
                    _ => false,
                }
        };
        self.route == other.route
            && self.handlers.len() == other.handlers.len()
            && self
                .handlers
                .iter()
                .zip(&other.handlers)
                .all(|(a, b)| same(a, b))
    }
}

pub(super) struct Offer {
    pub(super) identity: Identity,
    pub(super) focus: Option<Dispatch>,
    pub(super) press: Option<Dispatch>,
}

pub(super) struct Offers {
    /// The published elements only, each with its painted bounds.
    pub(super) access: AccessTree,
    /// Where each element of the frame was painted.
    #[cfg(any(
        test,
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility")
    ))]
    pub(super) order: HashMap<AccessTarget, u32>,
    pub(super) focused: Option<AccessTarget>,
    pub(super) by_target: HashMap<AccessTarget, Offer>,
}

/// The identity of what `target` runs: every action its node was given, which
/// covers a routed row whose component keeps the ids to itself, the action of
/// its button or part, and the route's own.
fn identity(tree: &AppTree, target: AccessTarget, route: Option<PressRoute>) -> Identity {
    let registry = tree.actions();
    let mut actions = match target {
        AccessTarget::Node(id) => {
            let mut actions = registry.owned(id).to_vec();
            if let Some(NodeKind::Button(button)) = tree.get(id).map(|node| &node.kind) {
                actions.extend(button.on_press);
            }
            actions.extend(option_action(tree, id));
            actions
        }
        AccessTarget::Part(part) => overlay_accessibility::part_action(tree, part)
            .into_iter()
            .collect(),
    };
    if let Some(
        PressRoute::Button(action)
        | PressRoute::Popover(action)
        | PressRoute::Sidebar(action)
        | PressRoute::Part(_, Some(action)),
    ) = route
    {
        actions.push(action);
    }
    // An editor's change handler is no action of the element, and a view that
    // the change runs again gives a new one: a client keeps its element.
    if let AccessTarget::Node(id) = target {
        let change = tree.text_change_action(id);
        actions.retain(|&action| Some(action) != change);
    }
    Identity {
        route,
        handlers: actions
            .into_iter()
            .map(|id| (id, registry.get(id).map(Rc::downgrade)))
            .collect(),
    }
}

/// What choosing the list item `id` runs, which its Select keeps.
fn option_action(tree: &AppTree, id: NodeId) -> Option<ActionId> {
    use mikui_core::components::select;
    let trigger = select::list_trigger(tree, id)?;
    let index = select::list_items(tree, trigger)
        .iter()
        .position(|&(control, _)| control == id)?;
    let NodeKind::Custom { props, .. } = &tree.get(trigger)?.kind else {
        return None;
    };
    serde_json::from_value(props["option_actions"].get(index)?.clone()).ok()
}

/// A button whose handler was removed from the registry is offered nothing.
fn withdrawn(tree: &AppTree, target: AccessTarget) -> bool {
    matches!(target, AccessTarget::Node(id) if matches!(
        tree.get(id).map(|node| &node.kind),
        Some(NodeKind::Button(button))
            if button.on_press.is_some_and(|action| tree.actions().get(action).is_none())
    ))
}

/// A popup holds what can be pressed, and is not pressed itself.
fn popup_container(role: AccessRole) -> bool {
    matches!(
        role,
        AccessRole::Menu
            | AccessRole::MenuBar
            | AccessRole::ListBox
            | AccessRole::Dialog
            | AccessRole::AlertDialog
    )
}

/// Whether these hosts have an element for this node: the plain page nodes
/// they already mapped, and what an overlay needs beside them. Other page
/// controls have no mapping here yet.
fn mapped(tree: &AppTree, placed: &HashSet<NodeId>, id: NodeId) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    match &node.kind {
        NodeKind::View(_)
        | NodeKind::Card(_)
        | NodeKind::ScrollArea(_)
        | NodeKind::Text(_)
        | NodeKind::Image(_)
        // A named icon only: `mikui-a11y` already omitted every decorative one.
        | NodeKind::Icon(_)
        | NodeKind::Button(_) => true,
        // A platform picker owns a file input.
        NodeKind::TextField(field) => field.kind != TextFieldKind::File,
        // Triggers and panels of overlays, where the shared tree placed them.
        NodeKind::Custom { type_name, .. } => {
            type_name == "progress"
                || type_name == "textarea"
                || placed.contains(&id)
                    && (type_name == popover::TYPE_NAME
                        || matches!(
                            type_name.as_str(),
                            "select"
                                | "context_menu_trigger"
                                | mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER
                                | "hover_card_trigger"
                                | "alert_dialog_trigger"
                                | "menubar"
                                | "navigation_menu"
                                | "navigation_control"
                                | "wgpu_sidebar_panel"
                        ))
        }
        _ => false,
    }
}

/// Whether a control already says these words, in its name or description.
fn says(control: &AccessNode, words: &str) -> bool {
    let words: Vec<_> = words.split_whitespace().collect();
    [&control.name, &control.description]
        .into_iter()
        .flatten()
        .any(|said| {
            let said: Vec<_> = said.split_whitespace().collect();
            words.is_empty() || said.windows(words.len()).any(|part| part == words)
        })
}

/// Whether what is above an element leaves it out: what a control made of a
/// view already says, and the boxes that lay it or a menu out.
fn left_out(tree: &AppTree, access: &AccessTree, target: AccessTarget) -> bool {
    let above = || {
        std::iter::successors(access.parent_of(target), |&t| access.parent_of(t))
            .filter_map(|t| Some(access.node(t)?.role))
    };
    let passive = access.node(target).filter(|node| {
        !node.focusable
            && node.actions.is_empty()
            && matches!(
                node.role,
                AccessRole::Generic
                    | AccessRole::Group
                    | AccessRole::StaticText
                    | AccessRole::Heading(_)
                    | AccessRole::Image
            )
    });
    let said_by_a_control = passive.is_some_and(|node| {
        std::iter::successors(access.parent_of(target), |&t| access.parent_of(t)).any(|t| {
            matches!(t, AccessTarget::Node(id) if matches!(
                tree.get(id).map(|node| &node.kind),
                Some(NodeKind::View(_))
            )) && access.node(t).is_some_and(|control| {
                matches!(control.role, AccessRole::Button | AccessRole::Link)
                    && says(control, node.name.as_deref().unwrap_or_default())
            })
        })
    });
    let layout_of_a_menu = matches!(target, AccessTarget::Node(_))
        && access.node(target).is_some_and(|node| {
            matches!(
                node.role,
                AccessRole::Generic | AccessRole::Group | AccessRole::ScrollView
            )
        })
        && above().any(|role| matches!(role, AccessRole::Menu | AccessRole::MenuBar));
    said_by_a_control || layout_of_a_menu
}

fn shows(rect: mikui_layout::Rect) -> bool {
    rect.size.width > 0. && rect.size.height > 0.
}

/// What is painted of an element: the shared tree's answer where it has one,
/// and otherwise the frame of the walk.
fn painted(
    walk: &WalkSnapshot,
    placed: &HashSet<NodeId>,
    target: AccessTarget,
    bounds: mikui_layout::Rect,
) -> Option<mikui_layout::Rect> {
    let rect = match target {
        AccessTarget::Node(id) if !placed.contains(&id) => {
            let frame = walk.frames.get(id).ok()?;
            mikui_layout::Rect::new(
                mikui_layout::Point::new(frame.origin.x, frame.origin.y),
                mikui_layout::Size::new(frame.size.width, frame.size.height),
            )
        }
        _ => bounds,
    };
    Some(rect).filter(|&rect| shows(rect))
}

fn union(a: mikui_layout::Rect, b: mikui_layout::Rect) -> mikui_layout::Rect {
    let x = a.origin.x.min(b.origin.x);
    let y = a.origin.y.min(b.origin.y);
    let right = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
    let bottom = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
    mikui_layout::Rect::new(
        mikui_layout::Point::new(x, y),
        mikui_layout::Size::new(right - x, bottom - y),
    )
}

pub(super) fn offers(app: &WgpuApp, tree: &AppTree, walk: &WalkSnapshot) -> Offers {
    let hits = Hits::new(app);
    let (mut access, placed) = overlay_accessibility::placed_tree(app, tree, walk, &hits);
    let focus_routes: HashSet<_> = app.focus_order().into_iter().collect();
    let reported = overlay_accessibility::reported_focus(&access, walk.focused_node);

    let targets: Vec<_> = access.targets().map(|(target, _)| target).collect();
    let mut by_target = HashMap::new();
    for &target in &targets {
        let Some(node) = access.node(target) else {
            continue;
        };
        // A disabled tab is still a focus stop.
        let inert = node.disabled && !matches!(node.role, AccessRole::Tab(_));
        if inert || node.role == AccessRole::Tooltip || withdrawn(tree, target) {
            continue;
        }
        let (focus, route) = routes(app, tree, walk, &access, &hits, &focus_routes, target, node);
        let dispatch =
            |press, route| dispatch_of(app, tree, &access, &focus_routes, target, press, route);
        let focus = (focus && node.focusable)
            .then(|| dispatch(false, None))
            .flatten();
        let route = route
            .filter(|_| node.actions.contains(&AccessAction::Press) && !popup_container(node.role));
        let press = route.and_then(|route| dispatch(true, Some(route)));
        if focus.is_some() || press.is_some() {
            let identity = identity(tree, target, route);
            by_target.insert(
                target,
                Offer {
                    identity,
                    focus,
                    press,
                },
            );
        }
    }

    // From the leaves up: an element with nothing painted stays only for the
    // focus it holds or for what is published below it.
    let mut bounds = HashMap::new();
    let mut below = HashMap::<AccessTarget, Option<mikui_layout::Rect>>::new();
    let mut published = HashSet::new();
    for &target in targets.iter().rev() {
        let Some(node) = access.node(target) else {
            continue;
        };
        // A table is published only to carry its name.
        let named_table = node.role == AccessRole::Table && node.name.is_some();
        let candidate = !left_out(tree, &access, target)
            && match target {
                AccessTarget::Node(id) => named_table || mapped(tree, &placed, id),
                AccessTarget::Part(_) => true,
            };
        let own = painted(walk, &placed, target, node.bounds);
        let children = below.get(&target).copied();
        let keep = candidate && (own.is_some() || reported == Some(target) || children.is_some());
        let shown = own.or(children.flatten());
        if keep {
            published.insert(target);
            // Where the shared tree says nothing is painted, that stays the
            // answer: what hangs from a trigger is not where the trigger is.
            let placed = matches!(target, AccessTarget::Node(id) if placed.contains(&id));
            bounds.insert(target, if placed { own } else { shown });
        }
        if !keep && children.is_none() {
            continue;
        }
        if let Some(parent) = access.parent_of(target) {
            let above = below.entry(parent).or_default();
            *above = match (*above, shown) {
                (Some(a), Some(b)) => Some(union(a, b)),
                (a, b) => a.or(b),
            };
        }
    }

    // The reported element where it can take focus here, and otherwise the
    // nearest published element that holds it.
    let takes = |target: &AccessTarget| {
        published.contains(target)
            && by_target
                .get(target)
                .is_some_and(|offer| offer.focus.is_some())
    };
    let focused = reported.filter(takes).or_else(|| {
        std::iter::successors(reported, |&t| access.parent_of(t))
            .skip(1)
            .find(|t| published.contains(t))
    });
    #[cfg(any(
        test,
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility")
    ))]
    // With every element of the frame, those left out below included.
    let order = super::elements::order(app, walk, &access);
    access.retain_elements(|target, _| published.contains(&target));
    by_target.retain(|target, _| published.contains(target));
    for (target, rect) in bounds {
        let empty = || {
            mikui_layout::Rect::new(
                mikui_layout::Point::new(0., 0.),
                mikui_layout::Size::new(0., 0.),
            )
        };
        access.set_bounds(target, rect.unwrap_or_else(empty));
        let takes_focus = by_target
            .get(&target)
            .is_some_and(|offer| offer.focus.is_some());
        // An element that only holds the report has no Focus action.
        access.amend(target, |node| {
            node.focusable = takes_focus || focused == Some(target);
        });
    }
    Offers {
        access,
        #[cfg(any(
            test,
            all(target_os = "windows", feature = "windows-accessibility"),
            all(target_os = "linux", feature = "linux-accessibility")
        ))]
        order,
        focused,
        by_target,
    }
}
