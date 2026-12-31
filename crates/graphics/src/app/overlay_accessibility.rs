//! The shared accessibility tree of one completed frame, with its overlays
//! (#1339). Every native host publishes and resolves requests against this
//! tree, so both sides agree on what exists.
//!
//! - Roles that components declare on their elements come from `mikui-a11y`.
//! - Rows, tooltips, hover cards and toasts that are painted without a node
//!   become parts, addressed by their owner and a [`PartKind`].
//! - Bounds in a popup are the painted, clipped ones. A row scrolled out of a
//!   popup is absent. A trigger or menu bar with nothing painted stays, with
//!   empty bounds.
//! - The panels made of nodes and their triggers are described by [`panels`].
//! - With a modal open, the tree holds only the modal, and the toasts the
//!   pointer reaches above it.
//! - Focus order is `WgpuApp::focus_order`. A highlight that a popup keeps
//!   itself is reported through the `active` relation, not as a focus stop.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use mikui_a11y::{AccessTarget, AccessTree, PartId};
use mikui_core::components::context_menu::ContextEntry;
use mikui_core::components::{
    combobox, context_menu, hover_card, menubar, overlay, select, tooltip,
};
use mikui_core::headless::toast::{ToastTarget, ToastVariant};
use mikui_core::headless::{MenubarFocus, MenubarSelection};
use mikui_runtime::{
    declared_access_semantics, explicit_accessible_name, view_geometry::ElementAttributes,
    AccessAction, AccessRole, AccessSemantics, ActionId, AppTree, NodeId, NodeKind,
};
use serde_json::Value;

use super::{WalkSnapshot, WgpuApp};
use crate::dropdowns::{OpenContext, OpenPanel};
use crate::toast::WgpuToastAction;
use crate::types::{Point, Rect, Size};
use crate::walker::frames::FrameError;
use crate::walker::{menubar as menubar_panel, trigger_visible, HitTestEntry};

#[cfg(any(
    test,
    all(target_os = "macos", feature = "appkit-host"),
    all(target_os = "windows", feature = "windows-accessibility"),
    all(target_os = "linux", feature = "linux-accessibility")
))]
mod paint_order;
mod panels;
#[cfg(any(
    test,
    all(target_os = "macos", feature = "appkit-host"),
    all(target_os = "windows", feature = "windows-accessibility"),
    all(target_os = "linux", feature = "linux-accessibility")
))]
pub(super) use paint_order::paint_order;

/// What a part stands for. Its owner is the node that paints it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PartKind {
    MenubarTrigger(usize),
    MenubarPopup(usize),
    MenubarItem(usize, usize),
    ContextPopup,
    ContextItem(usize),
    /// The submenu of a row of a Context Menu, and a row of it.
    ContextSubmenu(usize),
    ContextSubitem(usize, usize),
    /// A heading of a Context Menu, or of the submenu of a row.
    ContextHeading(Option<usize>, usize),
    ListBox,
    ListHeading(usize),
    ListOption(usize),
    Tooltip,
    /// The message of a list with no option.
    ListEmpty,
    /// A toast or one of its buttons, numbered from [`MARK_READ`]. Its
    /// configuration is the toast.
    Toast(usize),
    HoverCard,
    HoverText,
}

/// The buttons of a toast, after the toast itself at 0.
const MARK_READ: usize = 1;
const MINIMISE: usize = 2;
const DISMISS: usize = 3;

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
            Self::ListEmpty => (9, 0),
            Self::Toast(item) => (10, item),
            Self::HoverCard => (11, 0),
            Self::HoverText => (12, 0),
            Self::ContextSubmenu(owner) => (13, owner),
            Self::ContextSubitem(owner, item) => (14, (owner & 0xfff) << 16 | item & 0xffff),
            Self::ContextHeading(owner, item) => {
                let owner = owner.map_or(0, |owner| owner + 1);
                (15, (owner & 0xfff) << 16 | item & 0xffff)
            }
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
            9 => Self::ListEmpty,
            10 => Self::Toast(index),
            11 => Self::HoverCard,
            12 => Self::HoverText,
            13 => Self::ContextSubmenu(index),
            14 => Self::ContextSubitem(index >> 16, index & 0xffff),
            15 => Self::ContextHeading((index >> 16).checked_sub(1), index & 0xffff),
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
        PartKind::ContextItem(index) | PartKind::ContextSubitem(index, _)
            if custom(tree, part.owner, context_menu::RICH_CONTEXT_TRIGGER).is_some() =>
        {
            context_menu::rich_action(tree, part.owner, index)?
        }
        PartKind::ContextItem(index) => {
            let item = *context_menu::item_ids(tree, part.owner).get(index)?;
            match &tree.get(item)?.kind {
                NodeKind::Button(button) => button.on_press?,
                _ => return None,
            }
        }
        PartKind::ListOption(index) => {
            let action = match combobox_of(tree, part.owner) {
                Some((_, props)) => props.get("options")?.get(index)?.get("action")?,
                None => custom(tree, part.owner, "select")?
                    .get("option_actions")?
                    .get(index)?,
            };
            serde_json::from_value(action.clone()).ok()?
        }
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

/// The element a screen reader should report as focused: the highlighted item
/// of the focused owner, the trigger of a focused popup, or the node itself.
pub(super) fn reported_focus(access: &AccessTree, focused: Option<NodeId>) -> Option<AccessTarget> {
    let focused = AccessTarget::Node(focused?);
    // A Combobox editor, the element with a value, keeps the report while it is
    // on screen. Off screen, its popup takes it.
    if access.value(focused).is_some() {
        let size = access.node(focused)?.bounds.size;
        if size.width > 0. && size.height > 0. {
            return Some(focused);
        }
        return access
            .active(focused)
            .or_else(|| access.controls(focused))
            .or(Some(focused));
    }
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

/// The hit regions of a completed walk by node, each list in walk order.
pub(super) struct Hits<'a>(HashMap<NodeId, Vec<&'a HitTestEntry>>);

impl<'a> Hits<'a> {
    pub(super) fn new(app: &'a WgpuApp) -> Self {
        let mut by_node = HashMap::<_, Vec<_>>::new();
        for hit in &app.hit_tests {
            by_node.entry(hit.node).or_default().push(hit);
        }
        Self(by_node)
    }

    pub(super) fn of(&self, node: NodeId) -> impl Iterator<Item = &'a HitTestEntry> + '_ {
        self.0.get(&node).into_iter().flatten().copied()
    }
}

/// Build the tree for `walk`, which must be the app's latest completed frame
/// of `tree`.
#[cfg(test)]
pub(super) fn tree(app: &WgpuApp, tree: &AppTree, walk: &WalkSnapshot) -> AccessTree {
    tree_with(app, tree, walk, &Hits::new(app))
}

/// [`tree`], with the index its caller already built.
#[cfg(any(test, all(target_os = "macos", feature = "appkit-host")))]
pub(super) fn tree_with(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
) -> AccessTree {
    placed_tree(app, tree, walk, hits).0
}

/// [`tree_with`], and the nodes it gave painted bounds. Every part has them;
/// the other nodes keep their layout boxes.
pub(super) fn placed_tree(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
) -> (AccessTree, HashSet<NodeId>) {
    let mut placed = HashSet::new();
    let root = modal_root(app, tree).unwrap_or_else(|| tree.root());
    let mut access = super::native_accessibility_tree(tree, walk, root);
    // The traversal of a modal starts at its panel, below what may hide it.
    let width = app.scene().viewport.width;
    if root != tree.root() && (hidden(tree, root) || tree.is_hidden_at_viewport(root, width)) {
        access.retain(|_| false);
    }
    panels::place_content(app, tree, walk, hits, &mut access, &mut placed);
    let mut gone = HashSet::new();
    declared_popups(app, tree, walk, &mut access, &mut gone, &mut placed);
    menubars(app, tree, walk, hits, &mut access, &mut placed);
    context_menus(app, tree, walk, hits, &mut access, &mut placed);
    selects(app, tree, walk, hits, &mut access, &mut placed);
    comboboxes(app, tree, walk, hits, &mut access);
    hover_cards(app, tree, walk, hits, &mut access, &mut placed);
    toasts(app, tree, &mut access);
    tooltips(tree, walk, root, &mut access);
    panels::panels(app, tree, walk, hits, &mut access, &mut placed);
    painted_nodes(app, tree, walk, hits, &mut access, &mut placed);
    sliders(tree, &mut access);

    let order = app.focus_order();
    for &id in &order {
        // A disabled tab holds the focus, as its semantics say.
        access.amend(id.into(), |node| {
            node.focusable = !node.disabled || matches!(node.role, AccessRole::Tab(_));
        });
    }
    access.set_focus_order(order.into_iter().map(AccessTarget::Node));
    if !gone.is_empty() {
        access.retain_targets(
            |target, _| !matches!(target, AccessTarget::Node(id) if gone.contains(&id)),
        );
    }
    (access, placed)
}

/// What each thumb of a Slider says of its value.
fn sliders(tree: &AppTree, access: &mut AccessTree) {
    let thumbs: Vec<_> = access
        .iter()
        .filter(|node| node.role == AccessRole::Slider)
        .filter_map(|node| {
            Some((
                node.id,
                mikui_core::components::slider::thumb(tree, node.id)?,
            ))
        })
        .collect();
    for (id, thumb) in thumbs {
        let text = thumb.text.unwrap_or_else(|| thumb.value.to_string());
        access.set_value(id.into(), text);
    }
}

/// The topmost modal panel: the open Dialog or Alert Dialog, the topmost modal
/// overlay, or the mobile Sidebar. Of two nested ones, the inner.
pub(super) fn modal_root(app: &WgpuApp, tree: &AppTree) -> Option<NodeId> {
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

/// The Combobox that `editor` is the editor of, with its props.
fn combobox_of(tree: &AppTree, editor: NodeId) -> Option<(NodeId, &Value)> {
    let field = tree.get(editor)?;
    if !matches!(field.kind, NodeKind::TextField(_)) {
        return None;
    }
    let owner = field.parent?;
    Some((owner, custom(tree, owner, combobox::TYPE_NAME)?))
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

/// The visible part of `rect`, painted under the transform and clips of `hit`.
fn painted(app: &WgpuApp, walk: &WalkSnapshot, hit: &HitTestEntry, rect: Rect) -> Option<Rect> {
    let viewport = Rect::new(Point::new(0., 0.), app.scene().viewport);
    let rect = hit
        .transform
        .map_or(rect, |transform| transform.transform_rect_bounds(rect));
    // `clip_rect` stays in the coordinates inside a scale, so under one the
    // clip on screen is the one the node was painted in. A region with its own
    // value rect is a list, which may have left its card.
    let scaled = hit
        .transform
        .and_then(|_| walk.frames.paint_clip(hit.node, hit.value_rect.is_some()));
    if let Some(clip) = scaled {
        return clip.cut(rect);
    }
    let shown = rect
        .intersect(hit.clip_rect.unwrap_or(viewport))
        .intersect(viewport);
    trigger_visible(hit, shown).then_some(shown)
}

/// The node's frame, cut by the clips it was painted in.
fn frame(walk: &WalkSnapshot, id: NodeId) -> Result<Rect, FrameError> {
    let frame = walk.frames.get(id)?;
    match walk.frames.paint_clip(id, false) {
        Some(clip) => clip.cut(frame).ok_or(FrameError::FullyClipped),
        None => Ok(frame),
    }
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

/// The bounds of an element nothing of which is painted.
fn unpainted() -> mikui_layout::Rect {
    mikui_layout::Rect::new(
        mikui_layout::Point::new(0., 0.),
        mikui_layout::Size::new(0., 0.),
    )
}

/// A trigger, menu bar or popup element that is a tree node stands where it is
/// painted. With nothing painted its bounds are empty. A trigger or bar then
/// stays in the tree like any clipped button, so the focus order stays the
/// keyboard's.
fn painted_nodes(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    access: &mut AccessTree,
    placed: &mut HashSet<NodeId>,
) {
    let nodes: Vec<_> = access
        .targets()
        .filter(|&(target, node)| {
            matches!(target, AccessTarget::Node(_))
                && (access.expanded(target).is_some()
                    || is_menu_item(node.role)
                    || matches!(
                        node.role,
                        AccessRole::Menu | AccessRole::MenuBar | AccessRole::Tooltip
                    ))
        })
        .map(|(target, _)| target.owner())
        .collect();
    for id in nodes {
        // Their builders know which part of the hit region is the trigger.
        if [
            "select",
            "context_menu_trigger",
            context_menu::RICH_CONTEXT_TRIGGER,
            "hover_card_trigger",
            "alert_dialog_trigger",
        ]
        .iter()
        .any(|name| custom(tree, id, name).is_some())
        {
            continue;
        }
        let rect = painted_rect(app, tree, walk, hits, id);
        access.set_bounds(id.into(), rect.map_or_else(unpainted, layout_rect));
        placed.insert(id);
    }
}

/// What is on screen of a node.
fn painted_rect(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    id: NodeId,
) -> Option<Rect> {
    match frame(walk, id) {
        Ok(frame) => Some(frame),
        Err(FrameError::UnsupportedRenderer | FrameError::UnsupportedRotation) => {
            hit_bounds(app, tree, walk, hits, id)
        }
        Err(_) => None,
    }
}

/// Where a node without a frame is painted: what its hit region shows, or, for
/// a box that has none, such as a bar, what those below it show together.
fn hit_bounds(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    id: NodeId,
) -> Option<Rect> {
    let own = hits
        .of(id)
        .find_map(|hit| painted(app, walk, hit, hit.rect));
    own.or_else(|| {
        tree.get(id)?
            .children
            .iter()
            .filter_map(|&child| hit_bounds(app, tree, walk, hits, child))
            .reduce(|a, b| {
                let origin = Point::new(a.origin.x.min(b.origin.x), a.origin.y.min(b.origin.y));
                let size = Size::new(
                    a.width_end().max(b.width_end()) - origin.x,
                    a.height_end().max(b.height_end()) - origin.y,
                );
                Rect::new(origin, size)
            })
    })
}

/// Whether this is a trigger of a bar, not a row of one of its menus.
pub(super) fn is_bar_trigger(access: &AccessTree, target: AccessTarget) -> bool {
    access
        .node(target)
        .is_some_and(|node| is_menu_item(node.role))
        && std::iter::successors(access.parent_of(target), |&t| access.parent_of(t))
            .filter_map(|t| access.node(t))
            .find_map(|node| match node.role {
                AccessRole::Menu => Some(false),
                AccessRole::MenuBar => Some(true),
                _ => None,
            })
            == Some(true)
}

/// Menus and tooltips that are tree nodes: relations, names, the highlighted
/// row and painted bounds.
fn declared_popups(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    access: &mut AccessTree,
    gone: &mut HashSet<NodeId>,
    placed: &mut HashSet<NodeId>,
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
        // One trigger is the Tab stop; each enabled one can be asked for.
        if is_bar_trigger(access, target) {
            access.amend(target, |node| node.focusable = !node.disabled);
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
        match frame(walk, id) {
            Ok(frame) => {
                access.set_bounds(target, layout_rect(frame));
                placed.insert(id);
            }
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

/// The words below `target`. A text that has a name says what is below it, as
/// a shortcut key does, so that is not said again.
fn text_of(access: &AccessTree, target: AccessTarget) -> String {
    let mut out = Vec::new();
    let mut pending = vec![target];
    while let Some(target) = pending.pop() {
        if let Some(node) = access.node(target) {
            if node.role == AccessRole::StaticText {
                if let Some(name) = &node.name {
                    out.push(name.clone());
                    continue;
                }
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
    hits: &Hits<'_>,
    access: &mut AccessTree,
    placed: &mut HashSet<NodeId>,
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
        let label = props["label"].as_str().map(str::to_owned);
        // A bar with nothing painted is still the Tab stop, so it stays. Its
        // popup is painted apart from it, and can show without it.
        let shown = hits.of(source).next().zip(frame(walk, source).ok());
        let transform = walk.frames.menubar_transforms[&source];
        let model = menubar::model(props);
        let revision = configuration(&[props]);
        access.amend(bar, |node| {
            node.role = AccessRole::MenuBar;
            node.name = label;
        });
        access.set_bounds(
            bar,
            shown.map_or_else(unpainted, |(_, frame)| layout_rect(frame)),
        );
        placed.insert(source);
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
            .zip(
                shown
                    .map(|(hit, _)| metrics.triggers(&model, hit.rect))
                    .into_iter()
                    .flatten(),
            )
            .enumerate()
        {
            let rect = transform.transform_rect_bounds(rect);
            let Some(rect) = walk
                .frames
                .paint_clip(source, false)
                .and_then(|clip| clip.cut(rect))
            else {
                continue;
            };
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
        // No row can be highlighted and the bar is not on screen to take the
        // report: the visible popup does.
        if walk.focused_node == Some(source) && shown.is_none() && access.active(bar).is_none() {
            access.amend(panel, |node| node.focusable = true);
            access.set_active(bar, panel);
        }
    }
}

/// Context Menu triggers, and the popup the host paints for one of them.
fn context_menus(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    access: &mut AccessTree,
    placed: &mut HashSet<NodeId>,
) {
    let triggers: Vec<_> = access
        .targets()
        .map(|(target, _)| target.owner())
        .filter_map(|id| {
            let props = custom(tree, id, "context_menu_trigger")
                .or_else(|| custom(tree, id, context_menu::RICH_CONTEXT_TRIGGER))?;
            Some((id, props))
        })
        .collect();
    for (source, props) in triggers {
        let trigger = AccessTarget::Node(source);
        let label = props["label"].as_str();
        let rich = super::context_menu::is_rich(tree, source);
        let disabled = !if rich {
            super::context_menu::rich_enabled(tree, source)
        } else {
            context_menu::enabled(tree, source)
        };
        access.amend(trigger, |node| {
            node.role = AccessRole::Group;
            node.name = label.map(str::to_owned);
            node.disabled = disabled;
            node.focusable = !disabled;
            // Its press does nothing: the menu opens by the other button.
            node.actions.clear();
        });
        let shown = hits
            .of(source)
            .next()
            .and_then(|hit| painted(app, walk, hit, hit.rect));
        access.set_bounds(trigger, shown.map_or_else(unpainted, layout_rect));
        placed.insert(source);
        if rich {
            let open = app.rich_menus.open_context_menu(source);
            access.set_expanded(trigger, open.is_some());
            if let Some(open) = open {
                rich_context_menu(app, access, source, label, &open);
            }
            continue;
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

/// The rows that make a menu with `entries` the same menu. What is checked is
/// not part of it, so a row keeps its identity when it is toggled.
fn entry_rows(entries: &[ContextEntry]) -> Value {
    entries
        .iter()
        .map(|entry| {
            let kind = match &entry.kind {
                _ if entry.is_heading() => 1,
                context_menu::ContextEntryKind::Checkbox { .. } => 2,
                context_menu::ContextEntryKind::Radio { .. } => 3,
                _ => 0,
            };
            Value::from(vec![
                Value::from(entry.label.as_str()),
                entry.disabled.into(),
                kind.into(),
                entry_rows(&entry.children),
            ])
        })
        .collect()
}

/// The open Context Menu with `entries`, and its open submenu.
fn rich_context_menu(
    app: &WgpuApp,
    access: &mut AccessTree,
    source: NodeId,
    label: Option<&str>,
    open: &OpenContext<'_>,
) {
    let trigger = AccessTarget::Node(source);
    let revision = configuration(&[&entry_rows(open.entries)]);
    let viewport = Rect::new(Point::new(0., 0.), app.scene().viewport);
    let mut level = |owner: Option<usize>,
                     parent: AccessTarget,
                     name: Option<&str>,
                     entries: &[ContextEntry],
                     panel: &OpenPanel<'_>| {
        let id = match owner {
            Some(owner) => PartKind::ContextSubmenu(owner),
            None => PartKind::ContextPopup,
        }
        .id(source, revision);
        let shown = panel.rect.intersect(viewport);
        access.add_part(
            id,
            Some(parent),
            semantics(AccessRole::Menu, name, false, false),
            layout_rect(shown),
        );
        let menu = AccessTarget::Part(id);
        access.set_controls(parent, menu);
        access.set_expanded(parent, true);
        for (index, (entry, &row)) in entries.iter().zip(panel.rows).enumerate() {
            let row = row.intersect(shown);
            // As in the other menus, a row that is out of sight is absent.
            if row.size.width <= 0. || row.size.height <= 0. {
                continue;
            }
            let name = Some(entry.label.as_str());
            let (kind, semantics) = if entry.is_heading() {
                (
                    PartKind::ContextHeading(owner, index),
                    semantics(AccessRole::StaticText, name, false, false),
                )
            } else {
                let role = match &entry.kind {
                    context_menu::ContextEntryKind::Checkbox { checked, .. } => {
                        AccessRole::MenuItemCheckbox(*checked)
                    }
                    context_menu::ContextEntryKind::Radio { checked, .. } => {
                        AccessRole::MenuItemRadio(*checked)
                    }
                    _ => AccessRole::MenuItem,
                };
                let kind = owner.map_or(PartKind::ContextItem(index), |owner| {
                    PartKind::ContextSubitem(owner, index)
                });
                let mut semantics = semantics(role, name, entry.disabled, true);
                semantics.description.clone_from(&entry.shortcut);
                (kind, semantics)
            };
            let id = kind.id(source, revision);
            access.add_part(id, Some(menu), semantics, layout_rect(row));
            if owner.is_none() && !entry.children.is_empty() {
                access.set_expanded(id.into(), false);
            }
        }
        menu
    };
    let root = level(None, trigger, label, open.entries, &open.root);
    let row = |index| AccessTarget::Part(PartKind::ContextItem(index).id(source, revision));
    let selected = open.selected.map(row);
    let child = open.child.as_ref().and_then(|(owner, selected, panel)| {
        let entry = open.entries.get(*owner)?;
        let name = Some(entry.label.as_str());
        let menu = level(Some(*owner), row(*owner), name, &entry.children, panel);
        let active = selected.map(|index| {
            PartKind::ContextSubitem(*owner, index)
                .id(source, revision)
                .into()
        });
        Some((menu, active))
    });
    let mut active = |owner: AccessTarget, item: Option<AccessTarget>| {
        if let Some(item) = item.filter(|&item| access.node(item).is_some()) {
            access.set_active(owner, item);
        }
    };
    active(root, selected);
    active(trigger, selected);
    if let Some((menu, item)) = child {
        active(menu, item);
        active(trigger, item);
    }
}

/// Select triggers, and the rows of an open list.
fn selects(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    access: &mut AccessTree,
    placed: &mut HashSet<NodeId>,
) {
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
        // A list of its own is made of nodes, which the tree walk published.
        // Only the trigger's side of the relation is left to say.
        if select::is_list(props) {
            access.set_value(control, select::trigger_label(props));
            if let Some(hit) = hits.of(source).next() {
                let shown = painted(app, walk, hit, hit.rect);
                access.set_bounds(control, shown.map_or_else(unpainted, layout_rect));
            }
            placed.insert(source);
            let panel = select::list_panel(tree, source).map(AccessTarget::Node);
            if let Some(panel) =
                panel.filter(|&panel| props["open"] == true && access.node(panel).is_some())
            {
                let name = access.node(control).and_then(|node| node.name.clone());
                access.amend(panel, |node| node.name = node.name.take().or(name));
                access.set_controls(control, panel);
                access.set_expanded(control, true);
            }
            continue;
        }
        let trigger_hit = hits.of(source).find(|hit| hit.value_rect.is_none());
        let list_hit = hits.of(source).find(|hit| hit.value_rect.is_some());
        let floating = tree
            .presentation::<mikui_style::element::ChoiceField>(source)
            .is_some();
        let shown = trigger_hit.and_then(|hit| {
            let mut rect = hit.rect;
            // The in-flow control has one region over trigger and list.
            if !floating {
                rect.size.height = rect
                    .size
                    .height
                    .min(crate::components::select::trigger_height(props));
            }
            painted(app, walk, hit, rect)
        });
        access.set_bounds(control, shown.map_or_else(unpainted, layout_rect));
        placed.insert(source);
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
        let Some(list_rect) = painted(app, walk, hit, row_rect(0, rows.len())) else {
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
            let Some(rect) = painted(app, walk, hit, row_rect(row, 1)) else {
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

/// Comboboxes: the editor is the one element that takes focus. Its list and
/// the rows of it are painted by the host.
fn comboboxes(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    access: &mut AccessTree,
) {
    let editors: Vec<_> = access
        .targets()
        .map(|(target, _)| target.owner())
        .filter_map(|editor| Some((editor, combobox_of(tree, editor)?)))
        .collect();
    for (editor, (owner, props)) in editors {
        let Some(state) = combobox::Snapshot::from_props(props) else {
            continue;
        };
        let Some(NodeKind::TextField(field)) = tree.get(editor).map(|node| &node.kind) else {
            continue;
        };
        // The wrapper says nothing of its own; its name goes to the editor.
        let mut name = None;
        access.amend(owner.into(), |node| {
            name = node.name.take();
            node.role = AccessRole::Generic;
            node.description = None;
            node.focusable = false;
            node.actions.clear();
        });
        let name = name.unwrap_or_else(|| state.label.clone());
        let control = AccessTarget::Node(editor);
        let disabled = state.disabled || tree.inherits_disabled(editor);
        access.amend(control, |node| {
            node.role = AccessRole::ComboBox;
            node.name = Some(name.clone()).filter(|name| !name.is_empty());
            node.disabled = disabled;
            node.focusable = !disabled;
            node.actions.clear();
        });
        access.set_value(control, field.value.clone());
        // Open is what is painted: the model can be open in a window too short
        // for one option.
        access.set_expanded(control, false);
        let Some((_, rect, rows)) = app
            .comboboxes
            .painted_list()
            .filter(|&(painted, ..)| painted == editor && state.model.is_open())
        else {
            continue;
        };
        let revision = configuration(&[&props["options"], &props["label"]]);
        let id = PartKind::ListBox.id(editor, revision);
        access.add_part(
            id,
            Some(control),
            semantics(AccessRole::ListBox, Some(&name), false, false),
            layout_rect(rect),
        );
        let list = AccessTarget::Part(id);
        access.set_controls(control, list);
        access.set_expanded(control, true);
        // A composition owns the editor: no option can be chosen or moved to.
        let composing = app.preedit.is_some();
        for &(option, row) in rows {
            let row = layout_rect(row.intersect(rect));
            let Some(index) = option else {
                access.add_part(
                    PartKind::ListEmpty.id(editor, revision),
                    Some(list),
                    semantics(
                        AccessRole::StaticText,
                        Some(&state.empty_message),
                        false,
                        false,
                    ),
                    row,
                );
                continue;
            };
            let Some(item) = state.model.items().get(index) else {
                continue;
            };
            let id = PartKind::ListOption(index).id(editor, revision);
            let unavailable = state.model.is_item_disabled(index);
            access.add_part(
                id,
                Some(list),
                semantics(
                    AccessRole::ListBoxOption(state.is_value(index)),
                    Some(item.label()),
                    unavailable,
                    !composing,
                ),
                row,
            );
            if state.model.selected_index() == Some(index) && !unavailable {
                for element in [list, control] {
                    access.set_active(element, id.into());
                }
            }
        }
        // With no row to highlight and no editor on screen, the list takes
        // the focus report. Beside its editor it is no focus stop.
        if app.interaction.focused_node == Some(editor)
            && access.active(control).is_none()
            && painted_rect(app, tree, walk, hits, editor).is_none()
        {
            access.amend(list, |node| node.focusable = true);
        }
    }
}

/// Hover Card triggers, and the preview the host paints for one of them.
fn hover_cards(
    app: &WgpuApp,
    tree: &AppTree,
    walk: &WalkSnapshot,
    hits: &Hits<'_>,
    access: &mut AccessTree,
    placed: &mut HashSet<NodeId>,
) {
    let triggers: Vec<_> = access
        .targets()
        .map(|(target, _)| target.owner())
        .filter_map(|id| Some((id, custom(tree, id, "hover_card_trigger")?)))
        .collect();
    for (source, props) in triggers {
        let trigger = AccessTarget::Node(source);
        let label = props["label"].as_str().filter(|label| !label.is_empty());
        let disabled = props["disabled"] == true || tree.inherits_disabled(source);
        access.amend(trigger, |node| {
            node.role = AccessRole::Button;
            node.name = node.name.take().or_else(|| label.map(str::to_owned));
            node.disabled = disabled;
            node.focusable = !disabled;
        });
        let shown = hits
            .of(source)
            .next()
            .and_then(|hit| painted(app, walk, hit, hit.rect));
        access.set_bounds(trigger, shown.map_or_else(unpainted, layout_rect));
        placed.insert(source);
        let card = walk
            .frames
            .hover_cards
            .iter()
            .find(|&&(painted, ..)| painted == source);
        access.set_expanded(trigger, card.is_some());
        let Some(&(_, rect, text, _)) = card else {
            continue;
        };
        let Some(content) = hover_card::content_id_of(tree, source) else {
            continue;
        };
        if hidden(tree, content) {
            continue;
        }
        let Some(words) = hover_card::content(tree, source) else {
            continue;
        };
        let revision = configuration(&[&Value::from(words)]);
        let id = PartKind::HoverCard.id(source, revision);
        let name = explicit_accessible_name(tree, content);
        access.add_part(
            id,
            Some(trigger),
            semantics(AccessRole::Group, name, false, false),
            layout_rect(rect),
        );
        let group = AccessTarget::Part(id);
        access.set_controls(trigger, group);
        // A focused trigger that is off screen leaves the report to its card.
        let off_screen = access
            .node(trigger)
            .is_some_and(|node| node.bounds.size.width <= 0. || node.bounds.size.height <= 0.);
        if off_screen && app.interaction.focused_node == Some(source) {
            access.amend(group, |node| node.focusable = true);
            access.set_active(trigger, group);
        }
        let shown = text.intersect(rect);
        let words_hidden = tree
            .get(content)
            .and_then(|view| view.children.first())
            .is_none_or(|&text| hidden(tree, text));
        if !words_hidden && shown.size.width > 0. && shown.size.height > 0. {
            access.add_part(
                PartKind::HoverText.id(source, revision),
                Some(group),
                semantics(AccessRole::StaticText, Some(words), false, false),
                layout_rect(shown),
            );
        }
    }
}

/// The painted toasts, in paint order, each with its buttons. They are painted
/// above a modal Drawer and the pointer reaches them there, so they are not
/// scoped to it. With a Dialog, an Alert Dialog or the mobile Sidebar open none
/// is painted.
fn toasts(app: &WgpuApp, tree: &AppTree, access: &mut AccessTree) {
    for stack in app.toasts.stacks() {
        let mount = stack.mount;
        let Some(declared) = tree
            .get(mount)
            .and_then(|node| declared_access_semantics(tree, node, Default::default()))
        else {
            continue;
        };
        if hidden(tree, mount) {
            continue;
        }
        let role = match declared.role {
            AccessRole::Alert => AccessRole::Alert,
            _ => AccessRole::Status,
        };
        // The viewport node is not itself an update.
        access.amend(mount.into(), |node| node.role = AccessRole::Generic);
        let regions = &stack.layout().hit_regions;
        for row in regions {
            let ToastTarget::MarkRead(toast) = row.target else {
                continue;
            };
            let active = stack.stack().active();
            let Some(entry) = active.iter().find(|entry| entry.id == toast) else {
                continue;
            };
            let Some(key) = stack.key(toast) else {
                continue;
            };
            let id = PartKind::Toast(0).id(mount, key);
            let severity = match entry.variant {
                ToastVariant::Success => "Success",
                ToastVariant::Warning => "Warning",
                ToastVariant::Destructive => "Error",
                _ => "Information",
            };
            let mut status = semantics(role, Some(&entry.message), false, false);
            status.description = Some(severity.to_owned());
            access.add_part(id, None, status, layout_rect(row.rect));
            let parent = Some(AccessTarget::Part(id));
            let mut button = |item, name, rect| {
                access.add_part(
                    PartKind::Toast(item).id(mount, key),
                    parent,
                    semantics(AccessRole::Button, Some(name), false, true),
                    layout_rect(rect),
                );
                // A toast takes no focus.
                let button = AccessTarget::Part(PartKind::Toast(item).id(mount, key));
                access.amend(button, |node| node.focusable = false);
            };
            if !entry.read {
                button(MARK_READ, "Mark read", row.rect);
            }
            let minimise = if entry.minimised {
                "Restore"
            } else {
                "Minimise"
            };
            for region in regions {
                if region.target == ToastTarget::ToggleMinimise(toast) {
                    button(MINIMISE, minimise, region.rect);
                } else if region.target == ToastTarget::Dismiss(toast) {
                    button(DISMISS, "Dismiss", region.rect);
                }
            }
        }
    }
}

/// What a press on a toast button does, while the toast is still painted.
pub(super) fn toast_action(app: &WgpuApp, part: PartId) -> Option<WgpuToastAction> {
    let Some(PartKind::Toast(item)) = PartKind::of(part) else {
        return None;
    };
    let key = (part.key >> 32) as u32;
    app.toasts
        .stacks()
        .iter()
        .filter(|stack| stack.mount == part.owner)
        .find_map(|stack| {
            let toast = stack
                .stack()
                .active()
                .iter()
                .find(|toast| stack.key(toast.id) == Some(key))?
                .id;
            let target = match item {
                MARK_READ => ToastTarget::MarkRead(toast),
                MINIMISE => ToastTarget::ToggleMinimise(toast),
                DISMISS => ToastTarget::Dismiss(toast),
                _ => return None,
            };
            Some(stack.action(target))
        })
}

/// Whether the node is in a subtree left out of accessibility. A part has no
/// node of its own for the tree's traversal to leave out.
fn hidden(tree: &AppTree, node: NodeId) -> bool {
    std::iter::successors(tree.get(node), |node| tree.get(node.parent?))
        .any(|node| declared_access_semantics(tree, node, Default::default()).is_none())
}

/// Tooltips the walk painted. Each describes its button, if it has one.
fn tooltips(tree: &AppTree, walk: &WalkSnapshot, root: NodeId, access: &mut AccessTree) {
    let mut seen = HashMap::new();
    for &(node, rect, _) in &walk.frames.tooltips {
        seen.insert(node, rect);
    }
    for &(node, ..) in &walk.frames.tooltips {
        let Some(rect) = seen.remove(&node) else {
            continue;
        };
        if root != tree.root() && !overlay::contains(tree, root, node) {
            continue;
        }
        let Some(props) = custom(tree, node, "tooltip") else {
            continue;
        };
        if hidden(tree, node) {
            continue;
        }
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
    fn toast_keys_are_unique() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::ToastViewport::default());
        let mount = core.tree().get(core.tree().root()).unwrap().children[0];
        let mut seen = HashSet::new();
        // Two stacks give their toasts the same ids.
        for _ in 0..2 {
            let mut stack = crate::toast::WgpuToastStack::new(core.tree(), mount).unwrap();
            for index in 0..150_000 {
                let id = stack.push(ToastVariant::Success, "x", None);
                let key = stack.key(id).expect("a live toast");
                assert!(seen.insert(key), "toast {index} repeats a key");
                assert_eq!(stack.key(id), Some(key));
            }
        }
    }

    #[test]
    fn a_part_key_keeps_the_index_of_a_very_long_list() {
        let owner = NodeId::from_raw(7, 1);
        for kind in [
            PartKind::ListOption(70_000),
            PartKind::ContextItem(70_000),
            PartKind::ContextSubmenu(3),
            PartKind::ContextSubitem(3, 40_000),
            PartKind::ContextHeading(None, 40_000),
            PartKind::ContextHeading(Some(0), 3),
            PartKind::ListHeading(70_000),
            PartKind::MenubarItem(3, 40_000),
            PartKind::MenubarTrigger(3),
            PartKind::Tooltip,
            PartKind::Toast(3),
            PartKind::ListEmpty,
            PartKind::HoverCard,
            PartKind::HoverText,
        ] {
            assert_eq!(PartKind::of(kind.id(owner, u32::MAX)), Some(kind));
        }
    }
}
