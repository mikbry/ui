use mikui_runtime::{
    view_geometry::ElementAttributes, AppTree, ButtonDetails, ButtonIconPosition, ClassParseError,
    NodeId,
};

pub use mikui_style::badge::{BadgeColors, BadgePalette};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};

/// Visual flavour of a [`Badge`] — mirrors `mikui_graphics::theme::BadgeVariant`
/// one-for-one. Kept as its own `mikui-core` type (rather than re-exporting
/// the wgpu one, which this crate must not depend on) so a caller building a
/// cross-platform `Badge` doesn't need a `mikui-graphics` dependency just to name
/// a variant — the same "this crate owns the public builder API's types"
/// shape [`mikui_runtime::ButtonVariant`] already establishes via
/// `mikui-runtime`.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum BadgeVariant {
    #[default]
    Default,
    Destructive,
    Outline,
    Secondary,
    Ghost,
    Link,
}

impl BadgeVariant {
    /// The exact lowercase token `mikui_graphics::bridge::builtins::BadgeRenderer`
    /// (and this crate's own `mikui-web`/`mikui-console` equivalents) parse
    /// out of a `"badge"` `NodeKind::Custom` node's `variant` prop. This is
    /// the wire format #192 already shipped — changing it would break
    /// `examples/atoms-on-wgpu`'s existing `tree.push_custom(parent,
    /// "badge", json!({...}), "")` call sites, so this builder lowers to the
    /// identical strings rather than inventing a new shape.
    fn as_wire_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Destructive => "destructive",
            Self::Outline => "outline",
            Self::Secondary => "secondary",
            Self::Ghost => "ghost",
            Self::Link => "link",
        }
    }
}

/// Size of a [`Badge`] — mirrors `mikui_graphics::theme::BadgeSize`.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum BadgeSize {
    #[default]
    Default,
    Sm,
}

impl BadgeSize {
    fn as_wire_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Sm => "sm",
        }
    }
}

/// Cross-platform `Badge` atom (#580) — a non-interactive label chip for
/// status signals, tags, and tier markers.
///
/// Like [`super::MenuList`], `Badge` lowers through the
/// [`NodeKind::Custom`](mikui_runtime::NodeKind::Custom) extension slot
/// (`type_name = "badge"`) rather than a dedicated `NodeKind` variant —
/// `NodeKind` is not `#[non_exhaustive]`, so a new built-in variant would
/// break every backend's exhaustive match (see [`super::MenuList`]'s own
/// doc for the full reasoning). Unlike `MenuList`, this `type_name` already
/// has a live, documented wgpu-side renderer
/// (`mikui_graphics::bridge::builtins::BadgeRenderer`, #192) and consumer
/// (`examples/atoms-on-wgpu`) predating this builder — `Badge` is this
/// crate's ergonomic front door onto that *same* `"badge"` schema (`label`/
/// `variant`/`size`), not a second, parallel badge mechanism. This builder
/// is what makes the node reachable from `mikui-web`/`mikui-console` too
/// (#580): those backends render a `"badge"` `NodeKind::Custom` node
/// directly, the same way `mikui-console` already special-cases
/// `"menu_list"`.
///
/// Needs no `mikui-core::headless` module (ADR 0015 step 1: "if one doesn't
/// already exist for it") — a badge carries no interaction state (open/
/// closed, selected, drag position, dismissal); it is construction-time
/// data only, same as [`super::Card`]'s chrome.
pub struct Badge {
    label: String,
    variant: BadgeVariant,
    size: BadgeSize,
    class: String,
    nova: bool,
    details: Option<Box<ButtonDetails>>,
    palette: Option<BadgePalette>,
    invalid: bool,
    origin: crate::origin::Origin,
}

impl Badge {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            label: label.into(),
            variant: BadgeVariant::default(),
            size: BadgeSize::default(),
            class: String::new(),
            nova: false,
            details: None,
            palette: None,
            invalid: false,
        }
    }

    pub fn variant(mut self, variant: BadgeVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: BadgeSize) -> Self {
        self.size = size;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Use the Nova badge recipe. Existing badges retain their theme sizing.
    pub fn nova(mut self) -> Self {
        self.nova = true;
        self
    }

    fn details(&mut self) -> &mut ButtonDetails {
        self.nova = true;
        self.details.get_or_insert_with(Default::default)
    }

    /// Add a decorative vector icon at the logical start or end of the label.
    pub fn icon(mut self, position: ButtonIconPosition, document: mikui_vector::Document) -> Self {
        let details = self.details();
        match position {
            ButtonIconPosition::Start => details.leading_icon = Some(document.into()),
            ButtonIconPosition::End => details.trailing_icon = Some(document.into()),
        }
        self
    }

    /// Add a passive status spinner at a logical inline edge.
    pub fn spinner(mut self, position: ButtonIconPosition) -> Self {
        self.details().loading = Some(position);
        self
    }

    /// Render this badge as a browser link while preserving its variant.
    pub fn link(mut self, href: impl Into<String>) -> Self {
        self.details().href = Some(href.into());
        self
    }

    /// Supply theme-specific colors for a status palette.
    pub fn palette(mut self, palette: BadgePalette) -> Self {
        self.nova = true;
        self.palette = Some(palette);
        self
    }

    /// Mark this badge invalid: it carries `aria-invalid="true"` and takes, in
    /// the DOM and on the canvas, the invalid border, and on a focused link the
    /// invalid ring.
    /// Uses the Nova recipe, also when `invalid` is false, so that the look
    /// does not change with it.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.nova = true;
        self.invalid = invalid;
        self
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn variant_value(&self) -> BadgeVariant {
        self.variant
    }

    pub fn size_value(&self) -> BadgeSize {
        self.size
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }
}

impl Component for Badge {}

impl LowerToTree for Badge {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let class = std::mem::take(&mut self.class);
        let mut props = json!({
            "label": self.label,
            "variant": self.variant.as_wire_str(),
            "size": self.size.as_wire_str(),
        });
        if self.nova {
            props["nova"] = json!(true);
        }
        if let Some(details) = &self.details {
            props["details"] = json!(details);
            if let Some(href) = &details.href {
                props["href"] = json!(href);
            }
        }
        if let Some(palette) = self.palette {
            props["palette"] = json!(palette);
        }
        let id = tree.push_custom(parent, "badge", props, class)?;
        if self.invalid {
            let attributes = vec![("aria-invalid", "true".into())];
            tree.set_presentation(id, ElementAttributes(attributes));
        }
        if self
            .details
            .as_ref()
            .is_some_and(|details| details.href.is_some())
        {
            tree.set_presentation(id, super::view_input::ContainsLink);
        }
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn nova_badge_lowers_palette_spinner_and_link_without_making_a_button() {
        let app = Mikui::new().child(
            Badge::new("Status")
                .palette(BadgePalette::BLUE)
                .spinner(ButtonIconPosition::End)
                .link("#status"),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let NodeKind::Custom { type_name, props } = &app.tree().get(root.children[0]).unwrap().kind
        else {
            panic!("expected a Badge")
        };
        assert_eq!(type_name, "badge");
        assert_eq!(props["nova"], true);
        assert_eq!(props["href"], "#status");
        assert_eq!(props["palette"], serde_json::json!(BadgePalette::BLUE));
        let details: ButtonDetails = serde_json::from_value(props["details"].clone()).unwrap();
        assert!(details.has_end());
        assert!(!details.has_start());
    }

    #[test]
    fn only_an_invalid_badge_says_so_and_both_use_the_nova_recipe() {
        let app = Mikui::new()
            .child(Badge::new("Bad").invalid(true))
            .child(Badge::new("Good").invalid(true).invalid(false));
        let tree = app.tree();
        let root = tree.get(tree.root()).unwrap();
        let said = |index: usize| {
            let id = root.children[index];
            let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                panic!("expected a Badge")
            };
            assert_eq!(props["nova"], true);
            tree.presentation::<ElementAttributes>(id)
                .map(|attributes| attributes.0.clone())
        };
        assert_eq!(said(0), Some(vec![("aria-invalid", "true".to_owned())]));
        assert_eq!(said(1), None);
    }

    #[test]
    fn badge_lowers_to_a_custom_node_with_label_variant_and_size() {
        let app = Mikui::new().child(
            Badge::new("v1.0")
                .variant(BadgeVariant::Destructive)
                .size(BadgeSize::Sm),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "badge");
        assert_eq!(props["label"], serde_json::json!("v1.0"));
        assert_eq!(props["variant"], serde_json::json!("destructive"));
        assert_eq!(props["size"], serde_json::json!("sm"));
    }

    #[test]
    fn badge_defaults_to_the_default_variant_and_size() {
        let app = Mikui::new().child(Badge::new("beta"));

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["variant"], serde_json::json!("default"));
        assert_eq!(props["size"], serde_json::json!("default"));
    }

    #[test]
    fn badge_carries_its_class_onto_the_node() {
        let app = Mikui::new().child(Badge::new("tag").class("ml-2"));

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        assert_eq!(node.class.raw(), "ml-2");
    }

    #[test]
    fn every_variant_and_size_round_trips_through_the_documented_wire_strings() {
        // Locks the exact tokens `mikui_graphics::bridge::builtins::BadgeRenderer`
        // (and this issue's new mikui-web/mikui-console equivalents) parse —
        // changing any of these would silently break `examples/atoms-on-wgpu`.
        for (variant, expected) in [
            (BadgeVariant::Default, "default"),
            (BadgeVariant::Destructive, "destructive"),
            (BadgeVariant::Outline, "outline"),
            (BadgeVariant::Secondary, "secondary"),
            (BadgeVariant::Ghost, "ghost"),
            (BadgeVariant::Link, "link"),
        ] {
            let app = Mikui::new().child(Badge::new("x").variant(variant));
            let root = app.tree().get(app.tree().root()).unwrap();
            let node = app.tree().get(root.children[0]).unwrap();
            let NodeKind::Custom { props, .. } = &node.kind else {
                panic!("expected a Custom node")
            };
            assert_eq!(props["variant"], serde_json::json!(expected));
        }

        for (size, expected) in [(BadgeSize::Default, "default"), (BadgeSize::Sm, "sm")] {
            let app = Mikui::new().child(Badge::new("x").size(size));
            let root = app.tree().get(app.tree().root()).unwrap();
            let node = app.tree().get(root.children[0]).unwrap();
            let NodeKind::Custom { props, .. } = &node.kind else {
                panic!("expected a Custom node")
            };
            assert_eq!(props["size"], serde_json::json!(expected));
        }
    }
}
