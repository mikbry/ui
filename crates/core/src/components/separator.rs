use mikui_runtime::{AppTree, ClassParseError, NodeId};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};

/// Orientation of a [`Separator`] — horizontal (the default, a divider
/// between stacked rows) or vertical (a divider between side-by-side
/// content).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SeparatorOrientation {
    #[default]
    Horizontal,
    Vertical,
}

impl SeparatorOrientation {
    fn as_str(self) -> &'static str {
        match self {
            SeparatorOrientation::Horizontal => "horizontal",
            SeparatorOrientation::Vertical => "vertical",
        }
    }
}

/// Cross-platform `Separator` — a themed divider line with no interaction
/// state at all (#581). Unlike every other component this issue adds,
/// there is no `mikui-core::headless` module for it: a separator has
/// nothing to focus, toggle, or navigate — it is construction-time data
/// only, the same "non-interactive, lowers through `NodeKind::Custom`
/// directly" shape [`super::Badge`] already established for #580.
///
/// `decorative` (default `true`, matching Radix's own default) marks the
/// separator as presentational only — it renders `role="none"` on the web
/// backend rather than `role="separator"`, since a purely visual divider
/// between, say, two button rows carries no information a screen reader
/// should announce. Set it to `false` when the separator is the only cue
/// marking a genuine thematic break (Radix's own guidance), which renders
/// `role="separator"` with `aria-orientation` instead.
pub struct Separator {
    orientation: SeparatorOrientation,
    decorative: bool,
    class: String,
    origin: crate::origin::Origin,
}

impl Separator {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            orientation: SeparatorOrientation::Horizontal,
            decorative: true,
            class: String::new(),
        }
    }

    pub fn orientation(mut self, orientation: SeparatorOrientation) -> Self {
        self.orientation = orientation;
        self
    }

    pub fn decorative(mut self, decorative: bool) -> Self {
        self.decorative = decorative;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Default for Separator {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Separator {}

impl LowerToTree for Separator {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let class = std::mem::take(&mut self.class);
        let props = json!({
            "orientation": self.orientation.as_str(),
            "decorative": self.decorative,
        });
        tree.push_custom(parent, "separator", props, class)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn separator_lowers_to_a_custom_node_with_horizontal_decorative_defaults() {
        let app = Mikui::new().child(Separator::new());
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "separator");
        assert_eq!(props["orientation"], serde_json::json!("horizontal"));
        assert_eq!(props["decorative"], serde_json::json!(true));
    }

    #[test]
    fn vertical_non_decorative_separator_carries_both_overrides() {
        let app = Mikui::new().child(
            Separator::new()
                .orientation(SeparatorOrientation::Vertical)
                .decorative(false),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["orientation"], serde_json::json!("vertical"));
        assert_eq!(props["decorative"], serde_json::json!(false));
    }
}
