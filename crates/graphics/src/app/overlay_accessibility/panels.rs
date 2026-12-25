//! Panels made of nodes (Dialog, both Alert Dialog forms, Drawer, mobile
//! Sidebar, Popover, a pressed Hover Card and Navigation Menu) and the
//! triggers that open them.

use std::collections::HashSet;

use mikui_a11y::{AccessTarget, AccessTree};
use mikui_core::components::{alert_dialog, dialog, overlay, popover};
use mikui_runtime::{
    view_geometry::ElementAttributes, AccessAction, AccessRole, AppTree, NodeId, NodeKind,
};

use super::{
    custom, explicit_accessible_name, hidden, layout_rect, painted, painted_rect, unpainted, Hits,
    WalkSnapshot, WgpuApp,
};
use crate::types::Rect;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Dialog,
    AlertDialog,
    /// A Hover Card that a press opens: a group, never a dialog.
    Preview,
    Navigation,
}

struct Panel {
    trigger: Option<NodeId>,
    panel: NodeId,
    kind: Kind,
}

fn attribute<'a>(tree: &'a AppTree, id: NodeId, name: &str) -> Option<&'a str> {
    let attributes = &tree.presentation::<ElementAttributes>(id)?.0;
    attributes
        .iter()
        .find_map(|(key, value)| (*key == name).then_some(value.as_str()))
}

/// What a panel that a trigger is bound to is. `None` for a menu or a tooltip,
/// and for a preview that a press does not open.
fn bound_kind(tree: &AppTree, trigger: NodeId, panel: NodeId) -> Option<Kind> {
    match attribute(tree, panel, "role") {
        Some("dialog") => return Some(Kind::Dialog),
        Some("alertdialog") => return Some(Kind::AlertDialog),
        _ => {}
    }
    match attribute(tree, panel, "data-slot") {
        Some("hover-card-content") if overlay::opens_on_press(tree, trigger) => Some(Kind::Preview),
        Some("navigation-menu-content") => Some(Kind::Navigation),
        _ => None,
    }
}

/// The panels their owners hold open.
fn open_panels(app: &WgpuApp, tree: &AppTree) -> Vec<Panel> {
    let viewport = app.scene().viewport;
    let bounds = overlay::Bounds {
        x: 0.,
        y: 0.,
        width: viewport.width,
        height: viewport.height,
    };
    let mut open: Vec<_> = overlay::layers(tree, bounds)
        .into_iter()
        .filter_map(|layer| {
            Some(Panel {
                kind: bound_kind(tree, layer.trigger, layer.panel)?,
                trigger: Some(layer.trigger),
                panel: layer.panel,
            })
        })
        .collect();
    open.extend(app.popovers.panels().map(|parts| Panel {
        trigger: Some(parts.trigger),
        panel: parts.panel,
        kind: Kind::Dialog,
    }));
    for trigger in alert_dialog::open_trigger_ids(tree) {
        let content = tree
            .get(trigger)
            .and_then(|node| tree.get(node.parent?)?.children.get(1).copied());
        let Some(panel) = content else { continue };
        open.push(Panel {
            trigger: Some(trigger),
            panel,
            kind: if dialog::is_dialog(tree, trigger) {
                Kind::Dialog
            } else {
                Kind::AlertDialog
            },
        });
    }
    if let Some(sidebar) = app.sidebar.as_ref().filter(|sidebar| sidebar.is_modal()) {
        open.push(Panel {
            trigger: Some(sidebar.trigger),
            panel: sidebar.panel,
            kind: Kind::Dialog,
        });
    }
    open
}

/// The first of `root` and those below it that `want` takes, in reading order.
fn find(tree: &AppTree, root: NodeId, want: &impl Fn(NodeId) -> bool) -> Option<NodeId> {
    if want(root) {
        return Some(root);
    }
    tree.get(root)?
        .children
        .iter()
        .find_map(|&child| find(tree, child, want))
}

fn words(tree: &AppTree, id: Option<NodeId>) -> Option<String> {
    let id = id.filter(|&id| !hidden(tree, id))?;
    match &tree.get(id)?.kind {
        NodeKind::Text(text) => {
            Some(text.content.to_string()).filter(|text| !text.trim().is_empty())
        }
        _ => None,
    }
}

/// The name and description of an open panel, from what its component declares
/// or already holds. Nothing is made up for one that has no title.
fn labels(tree: &AppTree, open: &Panel) -> (Option<String>, Option<String>) {
    let text = |value: &serde_json::Value| {
        value
            .as_str()
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned)
    };
    if let Some(trigger) = open.trigger {
        if let Some(props) = custom(tree, trigger, "alert_dialog_trigger") {
            if dialog::is_dialog(tree, trigger) {
                return (text(&props["title"]), text(&props["description"]));
            }
            // An Alert Dialog keeps them as the first two texts of its content.
            let child = |index| tree.get(open.panel)?.children.get(index).copied();
            return (words(tree, child(0)), words(tree, child(1)));
        }
    }
    if let Some(props) = custom(tree, open.panel, popover::TYPE_NAME) {
        return (text(&props["label"]), None);
    }
    let declared = explicit_accessible_name(tree, open.panel).map(str::to_owned);
    // The mobile Sidebar's title is the text of its header.
    let name = declared.or_else(|| {
        custom(tree, open.panel, "wgpu_sidebar_panel")?;
        let header = *tree.get(open.panel)?.children.first()?;
        let title = find(tree, header, &|id| {
            matches!(tree.get(id).map(|node| &node.kind), Some(NodeKind::Text(_)))
        });
        words(tree, title)
    });
    (name, words(tree, declared_description(tree, open.panel)))
}

/// The description a Drawer or Popover holds, not that of a panel inside it.
fn declared_description(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    tree.get(id)?.children.iter().find_map(|&child| {
        match attribute(tree, child, "data-slot") {
            Some("drawer-description" | "popover-description") => return Some(child),
            _ if matches!(
                attribute(tree, child, "role"),
                Some("dialog" | "alertdialog")
            ) =>
            {
                return None
            }
            _ => {}
        }
        declared_description(tree, child)
    })
}

/// What is on screen of a panel. `Popover::new` lays its card out as the panel.
fn panel_rect(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    panel: NodeId,
) -> Option<Rect> {
    let laid_out = match custom(tree, panel, popover::TYPE_NAME) {
        Some(_) => *tree.get(panel)?.children.first()?,
        None => panel,
    };
    painted_rect(app, tree, walk, hits, laid_out)
}

/// Give each element of a panel the bounds painted for it.
fn place(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    access: &mut AccessTree,
    placed: &mut HashSet<NodeId>,
    id: NodeId,
) {
    if access.get(id).is_some() {
        let rect = painted_rect(app, tree, walk, hits, id);
        access.set_bounds(id.into(), rect.map_or_else(unpainted, layout_rect));
        placed.insert(id);
    }
    let Some(node) = tree.get(id) else { return };
    for &child in &node.children {
        place(app, tree, walk, hits, access, placed, child);
    }
}

/// Give the content of each open panel its painted bounds. This runs before
/// the steps that know a control better than its frame does, such as an inline
/// Select whose frame holds its list too: what they set is the last word.
pub(super) fn place_content(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    access: &mut AccessTree,
    placed: &mut HashSet<NodeId>,
) {
    for open in open_panels(app, tree) {
        if access.get(open.panel).is_some() {
            place(app, tree, walk, hits, access, placed, open.panel);
        }
    }
}

/// Whether `trigger` opens a panel of these kinds, open or not.
fn opens_a_panel(app: &WgpuApp, tree: &AppTree, trigger: NodeId) -> bool {
    let Some(parent) = tree.get(trigger).and_then(|node| node.parent) else {
        return false;
    };
    if overlay::is_trigger(tree, trigger) {
        return overlay::parts(tree, parent)
            .is_some_and(|(it, panel)| it == trigger && bound_kind(tree, it, panel).is_some());
    }
    // `Popover::new`, whose disabled trigger is one too.
    let popover = tree.get(parent).is_some_and(|node| {
        node.children.first() == Some(&trigger)
            && node
                .children
                .get(1)
                .is_some_and(|&panel| custom(tree, panel, popover::TYPE_NAME).is_some())
    });
    popover
        || app
            .sidebar
            .as_ref()
            .is_some_and(|sidebar| sidebar.trigger == trigger && sidebar.is_mobile())
}

pub(super) fn panels(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    access: &mut AccessTree,
    placed: &mut HashSet<NodeId>,
) {
    let mut shown = Vec::new();
    for open in open_panels(app, tree) {
        let id = open.panel;
        if access.get(id).is_none() {
            continue;
        }
        let (name, description) = labels(tree, &open);
        let target = AccessTarget::Node(id);
        access.amend(target, |node| {
            node.role = match open.kind {
                Kind::Dialog => AccessRole::Dialog,
                Kind::AlertDialog => AccessRole::AlertDialog,
                Kind::Preview | Kind::Navigation => AccessRole::Group,
            };
            node.name = name;
            node.description = description.or(node.description.take());
            node.actions.clear();
        });
        // The Alert Dialog with no size draws its title as plain text.
        if open.kind == Kind::AlertDialog {
            let title = tree.get(id).and_then(|node| node.children.first().copied());
            if let Some(title) = title.filter(|&title| words(tree, Some(title)).is_some()) {
                access.amend(AccessTarget::Node(title), |node| {
                    node.role = AccessRole::Heading(2);
                });
            }
        }
        placed.insert(id);
        // Open is what is painted.
        let Some(rect) = panel_rect(app, tree, walk, hits, id) else {
            access.set_bounds(target, unpainted());
            continue;
        };
        access.set_bounds(target, layout_rect(rect));
        if let Some(trigger) = open.trigger.map(AccessTarget::Node) {
            access.set_controls(trigger, target);
            access.set_expanded(trigger, true);
            shown.push((trigger, target));
        }
    }

    let nodes: Vec<_> = access
        .targets()
        .filter_map(|(target, _)| match target {
            AccessTarget::Node(id) => Some(id),
            AccessTarget::Part(_) => None,
        })
        .collect();
    for &id in &nodes {
        let target = AccessTarget::Node(id);
        if let Some(props) = custom(tree, id, "alert_dialog_trigger") {
            let disabled = props["disabled"] == true || tree.inherits_disabled(id);
            access.amend(target, |node| {
                node.role = AccessRole::Button;
                node.name = node
                    .name
                    .take()
                    .or_else(|| props["label"].as_str().map(str::to_owned));
                node.disabled = disabled;
                node.focusable = !disabled;
                node.actions = if disabled {
                    Vec::new()
                } else {
                    vec![AccessAction::Press]
                };
            });
            let rect = hits
                .of(id)
                .next()
                .and_then(|hit| painted(app, walk, hit, hit.rect));
            access.set_bounds(target, rect.map_or_else(unpainted, layout_rect));
            placed.insert(id);
            if access.expanded(target).is_none() {
                access.set_expanded(target, false);
            }
        } else if custom(tree, id, "navigation_menu").is_some() {
            let rect = painted_rect(app, tree, walk, hits, id);
            access.set_bounds(target, rect.map_or_else(unpainted, layout_rect));
            placed.insert(id);
        } else if let Some(props) = custom(tree, id, "navigation_control") {
            let rect = hits
                .of(id)
                .next()
                .and_then(|hit| painted(app, walk, hit, hit.rect));
            access.set_bounds(target, rect.map_or_else(unpainted, layout_rect));
            placed.insert(id);
            // A mounted Navigation Menu has no panel node: the links it shows
            // are beside its triggers.
            if props["a11y"]["role"] == "button" {
                let expanded = props["expanded"] == true;
                access.set_expanded(target, expanded);
                if let Some(menu) = access.parent_of(target).filter(|_| expanded) {
                    access.set_controls(target, menu);
                }
            }
        } else if attribute(tree, id, "data-slot") == Some("navigation-menu-link") {
            // The text under the title, which a host that reads the link as
            // one element would otherwise drop.
            let below = find(tree, id, &|id| {
                attribute(tree, id, "data-slot") == Some("navigation-menu-description")
            });
            if let Some(description) = words(tree, below) {
                access.amend(target, |node| {
                    node.description = node.description.take().or(Some(description));
                });
            }
        } else if access.expanded(target).is_none() && opens_a_panel(app, tree, id) {
            access.set_expanded(target, false);
        }
    }

    // A press on a preview's trigger opens it, whether or not the button
    // has a handler of its own.
    for id in nodes {
        if !overlay::opens_on_press(tree, id) || tree.inherits_disabled(id) {
            continue;
        }
        access.amend(AccessTarget::Node(id), |node| {
            if node.role == AccessRole::Button
                && !node.disabled
                && !node.actions.contains(&AccessAction::Press)
            {
                node.actions.push(AccessAction::Press);
            }
        });
    }

    // A focused trigger that is off screen leaves the report to its panel.
    for (trigger, panel) in shown {
        let AccessTarget::Node(id) = trigger else {
            continue;
        };
        if walk.focused_node != Some(id) {
            continue;
        }
        let rect = painted_rect(app, tree, walk, hits, id);
        if rect.is_none_or(|rect| rect.size.width <= 0. || rect.size.height <= 0.) {
            access.amend(panel, |node| node.focusable = true);
            access.set_active(trigger, panel);
        }
    }
}
