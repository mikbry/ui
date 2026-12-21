use mikui_runtime::{
    AppTree, ClassParseError, IconColor, IconDocument, IconImage, IconLabel, IconProps, NodeId,
    StyleClass,
};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry, Text};
use crate::layout::Direction;

pub use mikui_runtime::{AlertColors, AlertPalette};

/// Semantic tone of an [`Alert`].
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum AlertVariant {
    #[default]
    Default,
    Destructive,
    Warning,
}

impl AlertVariant {
    fn as_wire_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Destructive => "destructive",
            Self::Warning => "warning",
        }
    }
}

/// An inline callout with a message, optional decorative icon and action.
///
/// The Alert itself has no interaction state. Its action is an ordinary
/// child component that uses the backend's usual input and focus routing.
pub struct Alert {
    title: String,
    description: String,
    variant: AlertVariant,
    palette: Option<AlertPalette>,
    icon: Option<IconDocument>,
    action: Option<Box<dyn Component>>,
    direction: Option<Direction>,
    retired: mikui_runtime::tree::Retired,
    class: String,
}

impl Alert {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: String::new(),
            variant: AlertVariant::default(),
            palette: None,
            icon: None,
            action: None,
            direction: None,
            retired: Default::default(),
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

    /// Override this alert's light and dark colors.
    pub fn palette(mut self, palette: AlertPalette) -> Self {
        self.palette = Some(palette);
        self
    }

    /// Show a decorative icon at the start of the message.
    pub fn icon(mut self, icon: impl Into<IconDocument>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Place a component such as a Button at the inline end of the Alert.
    pub fn action(mut self, action: impl Component + 'static) -> Self {
        self.action = Some(Box::new(action));
        self
    }

    /// Override the inline direction inherited from the parent.
    pub fn direction(mut self, direction: Direction) -> Self {
        self.direction = Some(direction);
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
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        let palette = self
            .palette
            .or_else(|| (self.variant == AlertVariant::Warning).then_some(AlertPalette::WARNING));
        let mut props = json!({
            "title": self.title,
            "description": self.description,
            "variant": self.variant.as_wire_str(),
        });
        if let Some(palette) = palette {
            props["palette"] = json!(palette);
        }
        let root = tree.push_custom(parent, "alert", props, class)?;
        let row = tree.push_view(root, "alert-content flex gap-2")?;
        if let Some(direction) = self.direction {
            tree.set_direction(row, Some(direction));
        }
        if let Some(document) = self.icon.take() {
            tree.push_icon_unchecked(
                row,
                IconProps {
                    image: IconImage::Document(document),
                    size: 16,
                    color: IconColor::Text,
                    label: IconLabel::Decorative,
                    fallback: '•',
                },
                StyleClass::from_str("alert-icon shrink-0"),
            );
        }
        let copy = tree.push_view(row, "alert-copy flex-1 flex flex-col gap-0.5")?;
        Text::new(&self.title)
            .class("alert-title text-sm font-medium")
            .lower_to_tree(tree, copy, registry)?;
        if !self.description.is_empty() {
            let class = if self.variant == AlertVariant::Destructive {
                "alert-description text-sm"
            } else {
                "alert-description text-sm text-muted-foreground"
            };
            let description = Text::new(&self.description)
                .class(class)
                .lower_to_tree(tree, copy, registry)?;
            if self.variant == AlertVariant::Destructive {
                tree.set_opacity(description, 0.9);
            }
        }
        if let Some(action) = self.action.take() {
            let slot = tree.push_view(row, "alert-action shrink-0")?;
            registry.lower_boxed(action, &mut self.retired.scope(tree), slot)?;
        }
        Ok(root)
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
    fn alert_lowers_a_decorative_icon_and_real_action_with_inherited_direction() {
        use crate::components::Button;

        let app = Mikui::new().child(
            Alert::new("Warning")
                .variant(AlertVariant::Warning)
                .direction(Direction::Rtl)
                .icon(mikui_runtime::status_document(false))
                .action(Button::new("Enable").on_press(|| {})),
        );
        let tree = app.tree();
        let id = tree.get(tree.root()).unwrap().children[0];
        let alert = tree.get(id).unwrap();
        let NodeKind::Custom { props, .. } = &alert.kind else {
            panic!("expected an Alert");
        };
        assert_eq!(props["palette"], json!(AlertPalette::WARNING));
        assert_eq!(
            tree.local_direction(alert.children[0]),
            Some(Direction::Rtl)
        );
        let content = tree.get(alert.children[0]).unwrap();
        let icon = tree.get(content.children[0]).unwrap();
        assert!(matches!(&icon.kind, NodeKind::Icon(icon) if icon.label == IconLabel::Decorative));
        let slot = tree.get(content.children[2]).unwrap();
        let button = tree.get(slot.children[0]).unwrap();
        assert!(matches!(&button.kind, NodeKind::Button(button) if button.on_press.is_some()));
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
