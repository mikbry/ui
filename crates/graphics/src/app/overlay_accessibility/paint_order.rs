//! Where each element of the shared tree was painted, so that a host's hit
//! test can take the one on top.

use std::collections::HashMap;

use mikui_a11y::{AccessTarget, AccessTree, PartId};

use super::{PartKind, WalkSnapshot, WgpuApp};

/// Where a part was painted: the place its painter recorded, or the end of the
/// scene, above everything, if there is none.
fn part(app: &WgpuApp, walk: &WalkSnapshot, id: PartId) -> Option<usize> {
    let node = || walk.frames.painted_at(id.owner, false);
    let recorded = |at: Option<usize>| at.unwrap_or(app.scene().primitives.len());
    Some(match PartKind::of(id)? {
        PartKind::MenubarTrigger(_) => node()?,
        PartKind::MenubarPopup(_) | PartKind::MenubarItem(..) => {
            recorded(app.menubars.popup.as_ref().map(|popup| popup.at))
        }
        PartKind::ContextSubmenu(_)
        | PartKind::ContextSubitem(..)
        | PartKind::ContextHeading(Some(_), _) => {
            let open = app.rich_menus.open_context_menu(id.owner);
            recorded(open.and_then(|open| Some(open.child?.2.at)))
        }
        PartKind::ContextPopup | PartKind::ContextItem(_) | PartKind::ContextHeading(None, _) => {
            if let Some(open) = app.rich_menus.open_context_menu(id.owner) {
                return Some(open.root.at);
            }
            let popup = app.context_popup.as_ref();
            recorded(popup.and_then(|popup| Some(popup.panel.as_ref()?.at)))
        }
        PartKind::ListBox
        | PartKind::ListHeading(_)
        | PartKind::ListOption(_)
        | PartKind::ListEmpty => {
            match app.comboboxes.painted_list() {
                Some((editor, ..)) if editor == id.owner => recorded(app.comboboxes.painted_at()),
                // A Select paints its list with its own node, or lifts it.
                _ => walk.frames.painted_at(id.owner, true)?,
            }
        }
        PartKind::Tooltip => {
            let mut tooltips = walk.frames.tooltips.iter().rev();
            let found = tooltips.find(|&&(owner, ..)| owner == id.owner);
            recorded(found.map(|&(.., at)| at))
        }
        PartKind::HoverCard | PartKind::HoverText => {
            let mut cards = walk.frames.hover_cards.iter();
            let found = cards.find(|&&(owner, ..)| owner == id.owner);
            recorded(found.map(|&(.., at)| at))
        }
        PartKind::Toast(_) => {
            let key = (id.key >> 32) as u32;
            let mut stacks = app.toasts.stacks().iter();
            let found = stacks.find(|stack| {
                stack.mount == id.owner
                    && stack
                        .stack()
                        .active()
                        .iter()
                        .any(|toast| stack.key(toast.id) == Some(key))
            });
            recorded(found.map(|stack| stack.painted_at()))
        }
    })
}

/// A number for each element: of two under a point, the higher is on top. An
/// element with no paint of its own stands where the first one below it does,
/// and otherwise where its parent does.
pub(in crate::app) fn paint_order(
    app: &WgpuApp,
    walk: &WalkSnapshot,
    access: &AccessTree,
) -> HashMap<AccessTarget, u32> {
    let targets: Vec<_> = access.targets().map(|(target, _)| target).collect();
    let mut order = HashMap::new();
    let mut below = HashMap::<AccessTarget, usize>::new();
    for &target in targets.iter().rev() {
        let own = match target {
            AccessTarget::Node(id) => walk.frames.painted_at(id, false),
            AccessTarget::Part(id) => part(app, walk, id),
        };
        let at = own.or_else(|| below.get(&target).copied());
        let Some(at) = at else { continue };
        order.insert(target, at as u32);
        if let Some(parent) = access.parent_of(target) {
            let first = below.entry(parent).or_insert(at);
            *first = (*first).min(at);
        }
    }
    for &target in &targets {
        if !order.contains_key(&target) {
            let parent = access.parent_of(target);
            let at = parent.and_then(|parent| order.get(&parent).copied());
            order.insert(target, at.unwrap_or(0));
        }
    }
    order
}
