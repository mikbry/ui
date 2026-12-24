//! The shared accessibility tree of one completed frame, with its overlays
//! (#1339). Every native host publishes and resolves requests against this
//! tree, so both sides agree on what exists.
//!
//! - Roles that components declare on their elements come from `mikui-a11y`.
//! - Rows and tooltips that are painted without a node become parts, addressed
//!   by their owner and a [`PartKind`].
//! - Bounds in a popup are the painted, clipped ones. A row scrolled out of a
//!   popup is absent.
//! - With a modal open, the tree holds only the modal.
//! - Focus order is `WgpuApp::focus_order`. A highlight that a popup keeps
//!   itself is reported through the `active` relation, not as a focus stop.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use mikui_a11y::{AccessTarget, AccessTree, PartId};
use mikui_core::components::{context_menu, menubar, overlay, select, tooltip};
use mikui_core::headless::{MenubarFocus, MenubarSelection};
use mikui_runtime::{
    view_geometry::ElementAttributes, AccessAction, AccessRole, AccessSemantics, ActionId, AppTree,
    NodeId, NodeKind,
};
use serde_json::Value;

use super::{WalkSnapshot, WgpuApp};
use crate::types::{Point, Rect, Size};
use crate::walker::{menubar as menubar_panel, trigger_visible, HitTestEntry};

/// What a part stands for. Its owner is the node that paints it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PartKind {
    MenubarTrigger(usize),
    MenubarPopup(usize),
    MenubarItem(usize, usize),
    ContextPopup,
    ContextItem(usize),
    ListBox,
    ListHeading(usize),
    ListOption(usize),
    Tooltip,
}

impl PartKind {
    // The upper half of a key identifies the owner's configuration, so a row
    // of a replaced list is a different part.
    // The lower half is the kind and 28 bits of index, which a menubar row
    // shares between its menu and its item.
    fn id(self, owner: NodeId, configuration: u32) -> PartId {
        let (tag, index) = match self {
            Self::MenubarTrigger(menu) => (0, menu),
            Self::MenubarPopup(menu) => (1, menu),
            Self::MenubarItem(menu, item) => (2, (menu & 0xfff) << 16 | item & 0xffff),
            Self::ContextPopup => (3, 0),
            Self::ContextItem(item) => (4, item),
            Self::ListBox => (5, 0),
            Self::ListHeading(row) => (6, row),
            Self::ListOption(index) => (7, index),
            Self::Tooltip => (8, 0),
        };
        let low = (tag as u64) << 28 | (index as u64) & 0xfff_ffff;
        PartId {
            owner,
            key: u64::from(configuration) << 32 | low,
        }
    }

    pub(super) fn of(part: PartId) -> Option<Self> {
        let index = (part.key & 0xfff_ffff) as usize;
        Some(match part.key >> 28 & 0xf {
            0 => Self::MenubarTrigger(index),
            1 => Self::MenubarPopup(index),
            2 => Self::MenubarItem(index >> 16, index & 0xffff),
            3 => Self::ContextPopup,
            4 => Self::ContextItem(index),
            5 => Self::ListBox,
            6 => Self::ListHeading(index),
            7 => Self::ListOption(index),
            8 => Self::Tooltip,
            _ => return None,
        })
    }
}

/// The action a press on this part would run now. A published request is
/// refused when this changes.
pub(super) fn part_action(tree: &AppTree, part: PartId) -> Option<ActionId> {
    let action = match PartKind::of(part)? {
        PartKind::MenubarItem(menu, item) => {
            menubar::action(tree, part.owner, MenubarSelection { menu, item })?
        }
        PartKind::ContextItem(index) => {
            let item = *context_menu::item_ids(tree, part.owner).get(index)?;
            match &tree.get(item)?.kind {
                NodeKind::Button(button) => button.on_press?,
                _ => return None,
            }
        }
        PartKind::ListOption(index) => serde_json::from_value(
            custom(tree, part.owner, "select")?
                .get("option_actions")?
                .get(index)?
                .clone(),
        )
        .ok()?,
        _ => return None,
    };
    tree.actions().get(action).map(|_| action)
}

pub(super) fn is_menu_item(role: AccessRole) -> bool {
    matches!(
        role,
        AccessRole::MenuItem | AccessRole::MenuItemCheckbox(_) | AccessRole::MenuItemRadio(_)
    )
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
/// The element a screen reader should report as focused: the highlighted item
/// of the focused owner, the trigger of a focused popup, or the node itself.
pub(super) fn reported_focus(access: &AccessTree, focused: Option<NodeId>) -> Option<AccessTarget> {
    let focused = AccessTarget::Node(focused?);
    if let Some(active) = access.active(focused) {
        return Some(active);
    }
    let trigger_of_popup = || {
        access.node(focused)?.role.eq(&AccessRole::Menu).then(|| {
            access
                .targets()
                .map(|(target, _)| target)
                .find(|&target| access.controls(target) == Some(focused))
        })?
    };
    trigger_of_popup().or(Some(focused))
}

/// Build the tree for `walk`, which must be the app's latest completed frame
/// of `tree`.
pub(super) fn tree(app: &WgpuApp, tree: &AppTree, walk: &WalkSnapshot) -> AccessTree {
    let root = modal_root(app, tree).unwrap_or_else(|| tree.root());
    let mut access = super::native_accessibility_tree(tree, walk, root);
    let mut gone = HashSet::new();
    declared_popups(app, tree, walk, &mut access, &mut gone);
    menubars(app, tree, walk, &mut access, &mut gone);
    context_menus(app, tree, &mut access);
    selects(app, tree, &mut access);
    tooltips(tree, walk, root, &mut access);

    let order = app.focus_order();
    for &id in &order {
        access.amend(id.into(), |node| node.focusable = !node.disabled);
    }
    access.set_focus_order(order.into_iter().map(AccessTarget::Node));
    if !gone.is_empty() {
        access.retain_targets(
            |target, _| !matches!(target, AccessTarget::Node(id) if gone.contains(&id)),
        );
    }
    access
}

/// The topmost modal panel: the open Dialog or Alert Dialog, the topmost modal
/// overlay, or the mobile Sidebar. Of two nested ones, the inner.
fn modal_root(app: &WgpuApp, tree: &AppTree) -> Option<NodeId> {
    // The content beside the open trigger, with or without a painted panel.
    let dialog = mikui_core::components::alert_dialog::open_trigger_ids(tree)
        .first()
        .and_then(|&trigger| {
            let wrapper = tree.get(tree.get(trigger)?.parent?)?;
            wrapper.children.get(1).copied()
        });
    let layered = overlay::modal_panel(tree).or_else(|| app.sidebar_modal());
    match (dialog, layered) {
        (Some(dialog), Some(layered)) if overlay::contains(tree, dialog, layered) => Some(layered),
        (dialog, layered) => dialog.or(layered),
    }
}

fn custom<'a>(tree: &'a AppTree, id: NodeId, name: &str) -> Option<&'a Value> {
    match &tree.get(id)?.kind {
        NodeKind::Custom { type_name, props } if type_name == name => Some(props),
        _ => None,
    }
}

fn layout_rect(rect: Rect) -> mikui_layout::Rect {
    mikui_layout::Rect::new(
        mikui_layout::Point::new(rect.origin.x, rect.origin.y),
        mikui_layout::Size::new(rect.size.width, rect.size.height),
    )
}

fn configuration(values: &[&Value]) -> u32 {
    let mut hasher = DefaultHasher::new();
    for value in values {
        value.to_string().hash(&mut hasher);
    }
    hasher.finish() as u32
}

/// The visible part of `rect`, painted under the clips of `hit`.
fn painted(app: &WgpuApp, hit: &HitTestEntry, rect: Rect) -> Option<Rect> {
    let viewport = Rect::new(Point::new(0., 0.), app.scene().viewport);
    let rect = hit
        .transform
        .map_or(rect, |transform| transform.transform_rect_bounds(rect));
    let shown = rect
        .intersect(hit.clip_rect.unwrap_or(viewport))
        .intersect(viewport);
    trigger_visible(hit, shown).then_some(shown)
}

fn semantics(role: AccessRole, name: Option<&str>, disabled: bool, press: bool) -> AccessSemantics {
    AccessSemantics {
        role,
        name: name.map(str::to_owned),
        description: None,
        disabled,
        // A row takes focus when it can be chosen.
        focusable: press && !disabled,
        actions: if press && !disabled {
            vec![AccessAction::Press]
        } else {
            Vec::new()
        },
    }
}

/// Menus and tooltips that are tree nodes: relations, names, the highlighted
/// row and painted bounds.
fn declared_popups(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    access: &mut AccessTree,
    gone: &mut HashSet<NodeId>,
) {
    let viewport = app.scene().viewport;
    let layers = overlay::layers(
        tree,
        overlay::Bounds {
            x: 0.,
            y: 0.,
            width: viewport.width,
            height: viewport.height,
        },
    );
    for layer in layers {
        let trigger = AccessTarget::Node(layer.trigger);
        let panel = AccessTarget::Node(layer.panel);
        match access.node(panel).map(|node| node.role) {
            Some(AccessRole::Menu) => {
                access.set_controls(trigger, panel);
                let name = access.node(trigger).and_then(|node| node.name.clone());
                access.amend(panel, |menu| menu.name = menu.name.take().or(name));
            }
            Some(AccessRole::Tooltip) => {
                let text = text_of(access, panel);
                access.amend(panel, |node| {
                    node.name = node.name.take().or_else(|| Some(text.clone()));
                });
                describe(access, trigger, panel, &text);
            }
            _ => {}
        }
    }

    let targets: Vec<_> = access.targets().map(|(target, _)| target).collect();
    for &target in &targets {
        let id = target.owner();
        let opens_menu = tree
            .presentation::<ElementAttributes>(id)
            .is_some_and(|attributes| {
                attributes
                    .0
                    .iter()
                    .any(|(key, value)| *key == "aria-haspopup" && value == "menu")
            });
        if opens_menu {
            access.set_expanded(target, access.controls(target).is_some());
        }
        let in_popup = std::iter::successors(Some(target), |&t| access.parent_of(t)).any(|t| {
            access
                .node(t)
                .is_some_and(|n| matches!(n.role, AccessRole::Menu | AccessRole::Tooltip))
        });
        if !in_popup {
            continue;
        }
        // Every row that can be chosen can also be highlighted.
        access.amend(target, |node| {
            if is_menu_item(node.role) {
                node.focusable = !node.disabled;
            }
        });
        use crate::walker::frames::FrameError;
        match walk.frames.get(id) {
            Ok(frame) => access.set_bounds(target, layout_rect(frame)),
            Err(FrameError::FullyClipped | FrameError::MissingLayout | FrameError::Invisible) => {
                gone.insert(id);
            }
            Err(_) => {}
        }
    }

    // The highlighted row is the focused one, for its menu and the trigger.
    let Some(focused) = walk.focused_node.map(AccessTarget::Node) else {
        return;
    };
    if !access
        .node(focused)
        .is_some_and(|node| is_menu_item(node.role))
    {
        return;
    }
    let menu = std::iter::successors(access.parent_of(focused), |&t| access.parent_of(t))
        .find(|&t| access.node(t).is_some_and(|n| n.role == AccessRole::Menu));
    let Some(menu) = menu else { return };
    access.set_active(menu, focused);
    for &target in &targets {
        if access.controls(target) == Some(menu) {
            access.set_active(target, focused);
        }
    }
}

fn text_of(access: &AccessTree, target: AccessTarget) -> String {
    let mut out = Vec::new();
    let mut pending = vec![target];
    while let Some(target) = pending.pop() {
        if let Some(node) = access.node(target) {
            if node.role == AccessRole::StaticText {
                out.extend(node.name.clone());
            }
        }
        pending.extend(access.children_of(target).into_iter().rev());
    }
    out.join(" ")
}

pub(super) fn describe(
    access: &mut AccessTree,
    control: AccessTarget,
    tooltip: AccessTarget,
    text: &str,
) {
    access.set_described_by(control, tooltip);
    access.amend(control, |node| {
        node.description = match node.description.take() {
            Some(before) if !text.is_empty() => Some(format!("{before} {text}")),
            Some(before) => Some(before),
            None => Some(text.to_owned()).filter(|text| !text.is_empty()),
        };
    });
}

/// `Menubar::menu` bars: one node whose triggers and rows the host paints.
fn menubars(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    access: &mut AccessTree,
    gone: &mut HashSet<NodeId>,
) {
    if walk.frames.menubar_transforms.is_empty() {
        return;
    }
    let metrics = menubar_panel::Metrics {
        theme: &app.theme,
        text_system: app.text_system.as_ref(),
        font: app.text_field_font_id(),
    };
    let bars: Vec<_> = access
        .targets()
        .map(|(target, _)| target.owner())
        .filter(|id| walk.frames.menubar_transforms.contains_key(id))
        .collect();
    for source in bars {
        let bar = AccessTarget::Node(source);
        let Some(props) = menubar_panel::props(tree, source) else {
            continue;
        };
        let (Some(hit), Ok(frame)) = (
            app.hit_tests.iter().find(|hit| hit.node == source),
            walk.frames.get(source),
        ) else {
            gone.insert(source);
            continue;
        };
        let transform = walk.frames.menubar_transforms[&source];
        let model = menubar::model(props);
        let revision = configuration(&[props]);
        access.amend(bar, |node| {
            node.role = AccessRole::MenuBar;
            node.name = props["label"].as_str().map(str::to_owned);
        });
        access.set_bounds(bar, layout_rect(frame));
        let active = (walk.focused_node == Some(source))
            .then(|| {
                app.menubars
                    .focus(Some(source))
                    .or_else(|| model.focus_target())
            })
            .flatten();
        let popup = app.menubars.popup.as_ref().filter(|p| p.node == source);
        for (index, (menu, rect)) in model
            .menus()
            .iter()
            .zip(metrics.triggers(&model, hit.rect))
            .enumerate()
        {
            let rect = transform.transform_rect_bounds(rect).intersect(frame);
            if !trigger_visible(hit, rect) {
                continue;
            }
            let trigger = PartKind::MenubarTrigger(index).id(source, revision);
            access.add_part(
                trigger,
                Some(bar),
                semantics(
                    AccessRole::MenuItem,
                    Some(menu.label()),
                    menu.is_disabled(),
                    true,
                ),
                layout_rect(rect),
            );
            let trigger = AccessTarget::Part(trigger);
            let expanded = popup.is_some_and(|p| p.menu == index);
            access.set_expanded(trigger, expanded);
            if expanded || active == Some(MenubarFocus::Trigger(index)) {
                access.set_active(bar, trigger);
            }
        }
        // Only a published bar can own the popup.
        let Some(popup) = popup else { continue };
        let menu = &model.menus()[popup.menu];
        let trigger = AccessTarget::Part(PartKind::MenubarTrigger(popup.menu).id(source, revision));
        let id = PartKind::MenubarPopup(popup.menu).id(source, revision);
        let parent = access.node(trigger).map_or(bar, |_| trigger);
        access.add_part(
            id,
            Some(parent),
            semantics(AccessRole::Menu, Some(menu.label()), false, false),
            layout_rect(popup.rect),
        );
        let panel = AccessTarget::Part(id);
        access.set_controls(trigger, panel);
        for row in 0..popup.count {
            let item_index = popup.first + row;
            let item = &menu.items()[item_index];
            let id = PartKind::MenubarItem(popup.menu, item_index).id(source, revision);
            let runs = part_action(tree, id).is_some();
            let mut row_semantics = semantics(
                AccessRole::MenuItem,
                Some(item.label()),
                item.is_disabled(),
                runs,
            );
            row_semantics.focusable = !item.is_disabled();
            access.add_part(
                id,
                Some(panel),
                row_semantics,
                layout_rect(popup.row_rect(row).intersect(popup.rect)),
            );
            let selection = MenubarSelection {
                menu: popup.menu,
                item: item_index,
            };
            if active == Some(MenubarFocus::Item(selection)) {
                let row = AccessTarget::Part(id);
                for owner in [panel, trigger, bar] {
                    access.set_active(owner, row);
                }
            }
        }
    }
}

/// Context Menu triggers, and the popup the host paints for one of them.
fn context_menus(app: &WgpuApp, tree: &AppTree, access: &mut AccessTree) {
    let triggers: Vec<_> = access
        .targets()
        .map(|(target, _)| target.owner())
        .filter_map(|id| Some((id, custom(tree, id, "context_menu_trigger")?)))
        .collect();
    for (source, props) in triggers {
        let trigger = AccessTarget::Node(source);
        let label = props["label"].as_str();
        let disabled = !context_menu::enabled(tree, source);
        access.amend(trigger, |node| {
            node.role = AccessRole::Group;
            node.name = label.map(str::to_owned);
            node.disabled = disabled;
            node.focusable = !disabled;
        });
        if let Some(rect) = app
            .hit_tests
            .iter()
            .find(|hit| hit.node == source)
            .and_then(|hit| painted(app, hit, hit.rect))
        {
            access.set_bounds(trigger, layout_rect(rect));
        }
        let popup = app
            .context_popup
            .as_ref()
            .filter(|popup| popup.trigger == source)
            .and_then(|popup| popup.panel.as_ref());
        access.set_expanded(trigger, popup.is_some());
        let (Some(popup), Some(model)) = (popup, context_menu::model(tree, source)) else {
            continue;
        };
        let items = context_menu::item_ids(tree, source);
        let rows: Vec<_> = model
            .items()
            .iter()
            .map(|item| Value::from(vec![item.label().into(), Value::from(item.is_disabled())]))
            .collect();
        let ids: Vec<_> = items.iter().map(|id| format!("{id:?}")).collect();
        let revision = configuration(&[&rows.into(), &ids.into()]);
        let id = PartKind::ContextPopup.id(source, revision);
        access.add_part(
            id,
            Some(trigger),
            semantics(AccessRole::Menu, label, false, false),
            layout_rect(popup.rect),
        );
        let panel = AccessTarget::Part(id);
        access.set_controls(trigger, panel);
        for row in 0..popup.count {
            let index = popup.first + row;
            let Some(item) = model.items().get(index) else {
                break;
            };
            let id = PartKind::ContextItem(index).id(source, revision);
            access.add_part(
                id,
                Some(panel),
                semantics(
                    AccessRole::MenuItem,
                    Some(item.label()),
                    item.is_disabled(),
                    true,
                ),
                layout_rect(popup.row_rect(row).intersect(popup.rect)),
            );
            if model.selected_index() == Some(index) {
                for owner in [panel, trigger] {
                    access.set_active(owner, id.into());
                }
            }
        }
    }
}

/// Select triggers, and the rows of an open list.
fn selects(app: &WgpuApp, tree: &AppTree, access: &mut AccessTree) {
    let selects: Vec<_> = access
        .targets()
        .map(|(target, _)| target.owner())
        .filter_map(|id| Some((id, custom(tree, id, "select")?)))
        .collect();
    for (source, props) in selects {
        let control = AccessTarget::Node(source);
        let disabled = props["disabled"] == true || tree.inherits_disabled(source);
        access.amend(control, |node| {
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
        access.set_expanded(control, false);
        let trigger_hit = app
            .hit_tests
            .iter()
            .find(|hit| hit.node == source && hit.value_rect.is_none());
        let list_hit = app
            .hit_tests
            .iter()
            .find(|hit| hit.node == source && hit.value_rect.is_some());
        let floating = tree
            .presentation::<mikui_style::element::ChoiceField>(source)
            .is_some();
        if let Some(hit) = trigger_hit {
            let mut rect = hit.rect;
            // The in-flow control has one region over trigger and list.
            if !floating {
                rect.size.height = rect
                    .size
                    .height
                    .min(crate::components::select::trigger_height(props));
            }
            if let Some(rect) = painted(app, hit, rect) {
                access.set_bounds(control, layout_rect(rect));
            }
        }
        let list = if floating { list_hit } else { trigger_hit };
        let Some(hit) = list.filter(|_| props["open"] == true) else {
            continue;
        };
        let area = hit.value_rect.unwrap_or(hit.rect);
        let (top, row_height, capacity) =
            crate::pointer::select_row_geometry(tree, source, props, area);
        let rows: Vec<_> = select::popup_rows(tree, source, props, capacity).collect();
        let row_rect = |row: usize, count: usize| {
            Rect::new(
                Point::new(area.origin.x, top + row as f32 * row_height),
                Size::new(area.size.width, count as f32 * row_height),
            )
        };
        let Some(list_rect) = painted(app, hit, row_rect(0, rows.len())) else {
            continue;
        };
        let revision = configuration(&[
            &props["options"],
            &props["option_meta"],
            &props["option_actions"],
            &props["label"],
        ]);
        let name = access.node(control).and_then(|node| node.name.clone());
        let id = PartKind::ListBox.id(source, revision);
        access.add_part(
            id,
            Some(control),
            semantics(AccessRole::ListBox, name.as_deref(), false, false),
            layout_rect(list_rect),
        );
        let panel = AccessTarget::Part(id);
        access.set_controls(control, panel);
        access.set_expanded(control, true);
        let highlighted = props["highlighted"]
            .as_u64()
            .map(|index| index as usize)
            .or_else(|| select::selected_index(props));
        let selected = select::selected_index(props);
        for (row, item) in rows.iter().enumerate() {
            let Some(rect) = painted(app, hit, row_rect(row, 1)) else {
                continue;
            };
            match *item {
                select::Row::Group(label) => {
                    // Named by the index of the option that follows it.
                    let next = rows[row..].iter().find_map(|row| match row {
                        select::Row::Option { index, .. } => Some(*index),
                        _ => None,
                    });
                    access.add_part(
                        PartKind::ListHeading(next.unwrap_or(row)).id(source, revision),
                        Some(panel),
                        semantics(AccessRole::StaticText, Some(label), false, false),
                        layout_rect(rect),
                    );
                }
                select::Row::Option {
                    index,
                    label,
                    disabled: unavailable,
                } => {
                    let id = PartKind::ListOption(index).id(source, revision);
                    access.add_part(
                        id,
                        Some(panel),
                        semantics(
                            AccessRole::ListBoxOption(selected == Some(index)),
                            Some(label),
                            unavailable || disabled,
                            true,
                        ),
                        layout_rect(rect),
                    );
                    if highlighted == Some(index) && !unavailable {
                        for owner in [panel, control] {
                            access.set_active(owner, id.into());
                        }
                    }
                }
            }
        }
    }
}

/// Tooltips the walk painted. Each describes its button, if it has one.
fn tooltips(tree: &AppTree, walk: &WalkSnapshot, root: NodeId, access: &mut AccessTree) {
    let mut seen = HashMap::new();
    for &(node, rect) in &walk.frames.tooltips {
        seen.insert(node, rect);
    }
    for &(node, _) in &walk.frames.tooltips {
        let Some(rect) = seen.remove(&node) else {
            continue;
        };
        if root != tree.root() && !overlay::contains(tree, root, node) {
            continue;
        }
        let Some(props) = custom(tree, node, "tooltip") else {
            continue;
        };
        let content = tooltip::content(props);
        let parent = std::iter::successors(tree.get(node).and_then(|n| n.parent), |&id| {
            tree.get(id)?.parent
        })
        .find(|&id| access.get(id).is_some());
        let id = PartKind::Tooltip.id(node, 0);
        access.add_part(
            id,
            parent.map(AccessTarget::Node),
            semantics(AccessRole::Tooltip, Some(content), false, false),
            layout_rect(rect),
        );
        let control = tree
            .get(node)
            .and_then(|n| tooltip::automatic(tree, n.parent?))
            .filter(|&(_, bubble, _)| bubble == node);
        if let Some((control, ..)) = control {
            describe(access, control.into(), id.into(), content);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_key_keeps_the_index_of_a_very_long_list() {
        let owner = NodeId::from_raw(7, 1);
        for kind in [
            PartKind::ListOption(70_000),
            PartKind::ContextItem(70_000),
            PartKind::ListHeading(70_000),
            PartKind::MenubarItem(3, 40_000),
            PartKind::MenubarTrigger(3),
            PartKind::Tooltip,
        ] {
            assert_eq!(PartKind::of(kind.id(owner, u32::MAX)), Some(kind));
        }
    }
}
