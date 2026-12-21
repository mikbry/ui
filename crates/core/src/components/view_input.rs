//! Input routed to an ordinary view by its lowering layer.
//! The platform supplies events and the viewport width. Core chooses which
//! events it consumes and which elements need to be updated.

use mikui_runtime::{AppTree, NodeId};
use std::time::Duration;

#[derive(Clone, Copy)]
pub enum ViewEvent<'a> {
    Activate(NodeId),
    Key(NodeId, &'a str),
    Swipe { dx: f32, dy: f32 },
    Resize,
    Tick,
}

#[derive(Clone)]
pub struct ViewInput {
    pub controls: Vec<NodeId>,
    pub swipe_surface: Option<NodeId>,
    pub outputs: Vec<NodeId>,
    pub interval: Option<Duration>,
    pub(crate) handle: fn(&mut AppTree, NodeId, ViewEvent<'_>, f32) -> bool,
}

impl PartialEq for ViewInput {
    fn eq(&self, other: &Self) -> bool {
        self.controls == other.controls
            && self.swipe_surface == other.swipe_surface
            && self.outputs == other.outputs
            && self.interval == other.interval
            && std::ptr::fn_addr_eq(self.handle, other.handle)
    }
}

impl ViewInput {
    /// Reproject responsive views before the host lays out a new viewport.
    pub fn resize_all(tree: &mut AppTree, width: f32) {
        let roots = tree
            .nodes()
            .filter_map(|node| tree.binding::<Self>(node.id).map(|_| node.id))
            .collect::<Vec<_>>();
        for root in roots {
            Self::dispatch(tree, root, ViewEvent::Resize, width);
        }
    }

    pub fn dispatch(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, width: f32) -> bool {
        let Some(input) = tree.binding::<Self>(root) else {
            return false;
        };
        let handle = input.handle;
        handle(tree, root, event, width)
    }

    /// Find a binding on a live ancestor, keeping nested views independent.
    pub fn owner(tree: &AppTree, target: NodeId, swipe: bool) -> Option<NodeId> {
        let mut current = tree.get(target)?.parent;
        while let Some(id) = current {
            if let Some(input) = tree.binding::<Self>(id) {
                if (swipe && input.swipe_surface == Some(target))
                    || (!swipe && input.controls.contains(&target))
                {
                    return Some(id);
                }
            }
            current = tree.get(id)?.parent;
        }
        None
    }
}
