//! Shared Custom node for a host-owned Toast viewport.
//!
//! The node carries placement. The host owns the live
//! [ToastStack](crate::headless::toast::ToastStack) and its clock.

use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};

/// The viewport corner from which the newest toast is placed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ToastPlacement {
    #[default]
    TopRight,
    BottomRight,
}

/// Mount point for a floating toast stack.
#[derive(Debug, Clone, Copy)]
pub struct ToastViewport {
    placement: ToastPlacement,
    origin: crate::origin::Origin,
}

impl Default for ToastViewport {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            placement: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl ToastViewport {
    pub const TYPE_NAME: &'static str = "toast_viewport";

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(placement: ToastPlacement) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            placement,
        }
    }

    /// Read the placement of a live Toast viewport.
    pub fn placement(tree: &AppTree, id: NodeId) -> Option<ToastPlacement> {
        let NodeKind::Custom { type_name, props } = &tree.get(id)?.kind else {
            return None;
        };
        (type_name == Self::TYPE_NAME).then(|| match props["placement"].as_str() {
            Some("bottom-right") => ToastPlacement::BottomRight,
            _ => ToastPlacement::TopRight,
        })
    }
}

impl Component for ToastViewport {}

impl LowerToTree for ToastViewport {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let placement = match self.placement {
            ToastPlacement::TopRight => "top-right",
            ToastPlacement::BottomRight => "bottom-right",
        };
        tree.push_custom(
            parent,
            Self::TYPE_NAME,
            json!({ "placement": placement }),
            "",
        )
    }
}
