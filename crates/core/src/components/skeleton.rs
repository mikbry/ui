use mikui_runtime::{AppTree, ClassParseError, NodeId};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Skeleton` (#582) — a muted placeholder box shown while
/// real content is loading.
///
/// Like [`super::Badge`], lowers through
/// [`NodeKind::Custom`](mikui_runtime::NodeKind::Custom) (`type_name =
/// "skeleton"`). No headless module: non-interactive, construction-time
/// data only. No shimmer/pulse animation — a static muted rect is the
/// baseline this issue ships; an animated variant is a presentation nicety
/// each backend is free to add later without changing this schema.
pub struct Skeleton {
    width: Option<f32>,
    height: Option<f32>,
    class: String,
    origin: crate::origin::Origin,
}

impl Skeleton {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            width: None,
            height: None,
            class: String::new(),
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Default for Skeleton {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Skeleton {}

impl LowerToTree for Skeleton {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let class = std::mem::take(&mut self.class);
        let props = json!({
            "width": self.width,
            "height": self.height,
        });
        tree.push_custom(parent, "skeleton", props, class)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn skeleton_lowers_to_a_custom_node_with_explicit_size() {
        let app = Mikui::new().child(Skeleton::new().width(240.0).height(16.0));

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "skeleton");
        assert_eq!(props["width"], serde_json::json!(240.0));
        assert_eq!(props["height"], serde_json::json!(16.0));
    }

    #[test]
    fn skeleton_without_explicit_size_lowers_nulls() {
        let app = Mikui::new().child(Skeleton::new());

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert!(props["width"].is_null());
        assert!(props["height"].is_null());
    }
}
