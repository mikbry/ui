//! Where each element of the shared tree was painted, so that a host's hit
//! test can take the one on top.

use std::collections::HashMap;

use mikui_a11y::{AccessTarget, AccessTree, PartId};
use mikui_core::headless::toast::ToastTarget;

use super::{PartKind, WalkSnapshot, WgpuApp};
use crate::types::{Primitive, Rect};

/// The place in the scene of the surface painted at `rect`, or the end of the
/// scene, above everything, if it cannot be told.
fn surface(app: &WgpuApp, rect: Option<Rect>) -> usize {
    let primitives = &app.scene().primitives;
    rect.and_then(|rect| {
        primitives
            .iter()
            .rposition(|primitive| matches!(primitive, Primitive::Quad(quad) if quad.rect == rect))
    })
    .unwrap_or(primitives.len())
}

fn part(app: &WgpuApp, walk: &WalkSnapshot, access: &AccessTree, id: PartId) -> Option<usize> {
    let node = || walk.frames.painted_at(id.owner, false);
    Some(match PartKind::of(id)? {
        PartKind::MenubarTrigger(_) => node()?,
        PartKind::MenubarPopup(_) | PartKind::MenubarItem(..) => {
            surface(app, app.menubars.popup.as_ref().map(|popup| popup.rect))
        }
        PartKind::ContextPopup | PartKind::ContextItem(_) => {
            let popup = app.context_popup.as_ref();
            surface(
                app,
                popup.and_then(|popup| Some(popup.panel.as_ref()?.rect)),
            )
        }
        PartKind::ListBox
        | PartKind::ListHeading(_)
        | PartKind::ListOption(_)
        | PartKind::ListEmpty => {
            match app.comboboxes.painted_list() {
                Some((editor, rect, _)) if editor == id.owner => surface(app, Some(rect)),
                // A Select paints its list with its own node, or lifts it.
                _ => walk.frames.painted_at(id.owner, true)?,
            }
        }
        PartKind::Tooltip => {
            let mut tooltips = walk.frames.tooltips.iter().rev();
            let found = tooltips.find(|&&(owner, _)| owner == id.owner);
            surface(app, found.map(|&(_, rect)| rect))
        }
        PartKind::HoverCard | PartKind::HoverText => {
            let mut cards = walk.frames.hover_cards.iter();
            let found = cards.find(|&&(owner, ..)| owner == id.owner);
            surface(app, found.map(|&(_, rect, _)| rect))
        }
        PartKind::Toast(_) => {
            // A toast and its buttons stand on its row.
            let mut row = AccessTarget::Part(id);
            while let Some(parent) = access.parent_of(row) {
                row = parent;
            }
            let bounds = access.node(row)?.bounds;
            let found = app.toasts.stacks().iter().find_map(|stack| {
                stack.layout().hit_regions.iter().find(|region| {
                    matches!(region.target, ToastTarget::MarkRead(_))
                        && region.rect.origin.x == bounds.origin.x
                        && region.rect.origin.y == bounds.origin.y
                })
            });
            surface(app, found.map(|region| region.rect))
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
            AccessTarget::Part(id) => part(app, walk, access, id),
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
