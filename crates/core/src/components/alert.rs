use mikui_runtime::{AppTree, ClassParseError, NodeId};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};

/// Visual flavour of an [`Alert`] — mirrors shadcn's `alert.tsx` two-variant
/// set (`default`/`destructive`).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum AlertVariant {
    #[default]
    Default,
    Destructive,
}

impl AlertVariant {
    fn as_wire_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Destructive => "destructive",
        }
    }
}

/// Cross-platform `Alert` (#582) — a non-interactive callout with a title
/// and description, used for inline warnings/notices.
///
/// Like [`super::Badge`], lowers through the
/// [`NodeKind::Custom`](mikui_runtime::NodeKind::Custom) extension slot
/// (`type_name = "alert"`) — see [`super::MenuList`]'s doc for why.  No
/// `mikui-core::headless` module: an alert carries no interaction state,
/// only construction-time data.
pub struct Alert {
    title: String,
    description: String,
    variant: AlertVariant,
    class: String,
}

impl Alert {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: String::new(),
            variant: AlertVariant::default(),
            class: String::new(),
        }
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    pub fn variant(mut self, variant: AlertVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn title_text(&self) -> &str {
        &self.title
    }

    pub fn description_text(&self) -> &str {
        &self.description
    }

    pub fn variant_value(&self) -> AlertVariant {
        self.variant
    }
}

impl Component for Alert {}

impl LowerToTree for Alert {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        let props = json!({
            "title": self.title,
            "description": self.description,
            "variant": self.variant.as_wire_str(),
        });
        tree.push_custom(parent, "alert", props, class)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn alert_lowers_to_a_custom_node_with_title_description_and_variant() {
        let app = Mikui::new().child(
            Alert::new("Heads up!")
                .description("Something needs your attention.")
                .variant(AlertVariant::Destructive),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "alert");
        assert_eq!(props["title"], serde_json::json!("Heads up!"));
        assert_eq!(
            props["description"],
            serde_json::json!("Something needs your attention.")
        );
        assert_eq!(props["variant"], serde_json::json!("destructive"));
    }

    #[test]
    fn alert_defaults_to_the_default_variant_and_empty_description() {
        let app = Mikui::new().child(Alert::new("Note"));

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["variant"], serde_json::json!("default"));
        assert_eq!(props["description"], serde_json::json!(""));
    }

    #[test]
    fn alert_carries_its_class_onto_the_node() {
        let app = Mikui::new().child(Alert::new("Note").class("mt-4"));

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        assert_eq!(node.class.raw(), "mt-4");
    }
}
