//! Timeline labels and status markers composed from shared elements.

use std::rc::Rc;

use mikui_runtime::{
    tree::Retired,
    view_geometry::{ElementAttributes, ViewGeometry},
    AccessRole, AppTree, ClassParseError, NodeId, NodeKind, StyleClass, TextVariant,
};
use mikui_style::{
    element::Shimmer,
    marker::{marker, marker_group, MarkerRecipe, MarkerSpacing},
};

use super::{
    view_input::{button_view, link_view, InlineElement, Passive},
    Component, Icon, IconLabel, LowerToTree, LoweringRegistry, Spinner,
};
use crate::headless::marker::{Interaction, Message};

pub use mikui_runtime::conversation::MarkerVariant;

enum Media {
    Icon(Icon),
    Spinner,
}

#[derive(Default)]
struct Parts {
    stacked: bool,
    message: Message,
    shimmer: bool,
    icon_class: String,
    content_class: String,
}

/// A timeline label with an optional icon. Use [`Self::inline`] to select the
/// shared marker recipe when composing it outside the legacy conversation.
pub struct Marker {
    content: String,
    variant: MarkerVariant,
    media: Option<Media>,
    class: String,
    parts: Option<Parts>,
    origin: crate::origin::Origin,
}

impl Default for Marker {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            content: Default::default(),
            variant: Default::default(),
            media: Default::default(),
            class: Default::default(),
            parts: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl Marker {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            ..Self::default()
        }
    }

    pub fn variant(mut self, variant: MarkerVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Place a vector icon before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.media = Some(Media::Icon(icon));
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Use the shared marker recipe and named elements.
    pub fn inline(mut self) -> Self {
        self.parts.get_or_insert_default();
        self
    }

    /// Expose a status message to assistive technology.
    pub fn status(mut self) -> Self {
        self.parts.get_or_insert_default().message.status = true;
        self
    }

    /// Apply the platform's decorative shimmer animation to the label.
    pub fn shimmer(mut self) -> Self {
        self.parts.get_or_insert_default().shimmer = true;
        self
    }

    /// Place an indeterminate activity indicator in the icon slot.
    pub fn spinner(mut self) -> Self {
        self.parts.get_or_insert_default();
        self.media = Some(Media::Spinner);
        self
    }

    /// Place the icon above the label.
    pub fn stacked(mut self) -> Self {
        self.parts.get_or_insert_default().stacked = true;
        self
    }

    /// Let the row navigate as a native link.
    pub fn link(mut self, href: impl Into<String>) -> Self {
        self.parts.get_or_insert_default().message.interaction =
            Some(Interaction::Link(href.into()));
        self
    }

    /// Let the row act as a button.
    pub fn on_press(mut self, handler: impl Fn() + 'static) -> Self {
        self.parts.get_or_insert_default().message.interaction =
            Some(Interaction::Button(Rc::new(handler)));
        self
    }

    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.parts.get_or_insert_default().message.name = Some(name.into());
        self
    }

    pub fn icon_class(mut self, class: impl Into<String>) -> Self {
        self.parts.get_or_insert_default().icon_class = class.into();
        self
    }

    pub fn content_class(mut self, class: impl Into<String>) -> Self {
        self.parts.get_or_insert_default().content_class = class.into();
        self
    }

    fn lower_inline(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
        parts: &mut Parts,
    ) -> Result<NodeId, ClassParseError> {
        let recipe = marker();
        let body_class = if parts.stacked {
            recipe.stacked
        } else {
            recipe.row
        };
        let (root_class, gap) = match self.variant {
            MarkerVariant::Default => (body_class, recipe.gap),
            MarkerVariant::Separator => (recipe.separator, recipe.separator_gap),
            MarkerVariant::Border => (recipe.frame, recipe.border_gap),
        };
        let interactive_class = match parts.message.interaction.as_ref() {
            Some(Interaction::Link(_)) => recipe.link,
            Some(Interaction::Button(_)) => recipe.interactive,
            None => "",
        };
        let authored = StyleClass::from_str(&self.class).parse()?;
        let root = tree.push_view(
            parent,
            format!("{root_class} {interactive_class} {}", self.class),
        )?;
        if authored.foreground.is_none() {
            tree.set_presentation(root, recipe.foreground);
        }
        let mut attributes = vec![
            ("data-slot", "marker".into()),
            ("data-variant", self.variant.as_str().into()),
        ];
        if let Some(access) = parts.message.semantics(&self.content) {
            let role = match access.role {
                AccessRole::Status => "status",
                AccessRole::Image => "img",
                _ => "group",
            };
            attributes.push(("role", role.into()));
            if let Some(name) = parts.message.label() {
                attributes.push(("aria-label", name.to_owned()));
            }
            tree.set_presentation(root, access);
        }
        tree.set_presentation(root, ElementAttributes(attributes));
        tree.set_presentation(
            root,
            ViewGeometry {
                full_width: authored.width.is_none(),
                gap: authored.gap.is_none().then_some(gap),
                ..Default::default()
            },
        );
        if let Err(error) = self.lower_parts(tree, root, registry, parts, &recipe, body_class) {
            tree.remove_node(root);
            return Err(error);
        }
        let interaction = parts.message.interaction.take();
        let name = parts.message.label().unwrap_or(&self.content);
        match interaction {
            Some(Interaction::Link(href)) => {
                tree.set_presentation(root, recipe.hover_foreground);
                link_view(tree, root, name, &href, false);
            }
            Some(Interaction::Button(handler)) => {
                tree.set_presentation(root, recipe.hover_foreground);
                button_view(tree, root, name, handler);
            }
            None => {
                tree.set_presentation(root, Passive);
            }
        }
        Ok(root)
    }

    fn lower_parts(
        &mut self,
        tree: &mut AppTree,
        root: NodeId,
        registry: &LoweringRegistry,
        parts: &Parts,
        recipe: &MarkerRecipe,
        body_class: &str,
    ) -> Result<(), ClassParseError> {
        if self.variant == MarkerVariant::Separator {
            line(tree, root, recipe, true)?;
        }
        let body = if self.variant == MarkerVariant::Default {
            root
        } else {
            let id = tree.push_view(root, body_class)?;
            tree.set_presentation(id, Passive);
            tree.set_presentation(id, InlineElement::Span);
            tree.set_presentation(
                id,
                ViewGeometry {
                    gap: Some(recipe.gap),
                    ..Default::default()
                },
            );
            id
        };
        if let Some(media) = self.media.take() {
            lower_icon(tree, body, registry, media, recipe, &parts.icon_class)?;
        }
        if !self.content.is_empty() {
            let class = if parts.stacked || self.variant == MarkerVariant::Separator {
                recipe.centered_content
            } else {
                recipe.content
            };
            // The column can shrink in a flex row and remeasure its text at
            // the remaining width, including beside fixed-size media.
            let caption = tree.push_view(body, recipe.caption)?;
            tree.set_presentation(caption, InlineElement::Span);
            tree.set_presentation(caption, Passive);
            let content = tree.push_text(
                caption,
                self.content.as_str(),
                TextVariant::Body,
                format!("{class} {}", parts.content_class),
            )?;
            part(tree, content, "marker-content", false);
            if matches!(
                parts.message.interaction.as_ref(),
                Some(Interaction::Link(_))
            ) {
                tree.set_presentation(content, recipe.underline);
            }
            if parts.shimmer {
                tree.set_presentation(content, Shimmer);
            }
        }
        if self.variant != MarkerVariant::Default {
            line(tree, root, recipe, self.variant == MarkerVariant::Separator)?;
        }
        Ok(())
    }
}

impl Component for Marker {}

impl LowerToTree for Marker {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        if let Some(mut parts) = self.parts.take() {
            return self.lower_inline(tree, parent, registry, &mut parts);
        }
        let icon = match self.media.take() {
            Some(Media::Icon(icon)) => Some(icon),
            _ => None,
        };
        super::conversation::lower_legacy_marker(
            tree,
            parent,
            registry,
            self.variant,
            icon,
            std::mem::take(&mut self.content),
            &self.class,
        )
    }
}

fn part(tree: &mut AppTree, id: NodeId, slot: &str, decorative: bool) {
    tree.set_presentation(id, InlineElement::Span);
    tree.set_presentation(id, Passive);
    let mut attrs = vec![("data-slot", slot.into())];
    if decorative {
        attrs.push(("aria-hidden", "true".into()));
    }
    tree.set_presentation(id, ElementAttributes(attrs));
}

fn line(
    tree: &mut AppTree,
    parent: NodeId,
    recipe: &MarkerRecipe,
    fill: bool,
) -> Result<(), ClassParseError> {
    let id = tree.push_view(parent, "")?;
    part(tree, id, "marker-line", true);
    tree.set_presentation(
        id,
        ViewGeometry {
            height: Some(recipe.line_height),
            full_width: !fill,
            fill,
            ..Default::default()
        },
    );
    tree.set_presentation(id, recipe.line);
    Ok(())
}

fn lower_icon(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    media: Media,
    recipe: &MarkerRecipe,
    class: &str,
) -> Result<(), ClassParseError> {
    let authored = StyleClass::from_str(class).parse()?;
    let id = tree.push_view(parent, format!("{} {class}", recipe.icon))?;
    part(tree, id, "marker-icon", true);
    tree.set_presentation(
        id,
        ViewGeometry {
            height: (authored.height.is_none() && !authored.height_auto)
                .then_some(recipe.icon_height),
            ..Default::default()
        },
    );
    match media {
        Media::Icon(mut icon) => {
            let id = icon.lower_to_tree(tree, id, registry)?;
            if let Some(NodeKind::Icon(props)) = tree.get_mut(id).map(|node| &mut node.kind) {
                props.label = IconLabel::Decorative;
            }
        }
        Media::Spinner => {
            Spinner::new()
                .decorative()
                .lower_to_tree(tree, id, registry)?;
        }
    }
    Ok(())
}

/// A vertical group with consistent marker widths and spacing.
pub struct MarkerGroup {
    children: Vec<Box<dyn Component>>,
    spacing: MarkerSpacing,
    retired: Retired,
    origin: crate::origin::Origin,
}

impl Default for MarkerGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            children: Default::default(),
            spacing: Default::default(),
            retired: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl MarkerGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn child(mut self, marker: Marker) -> Self {
        self.children.push(Box::new(marker.inline()));
        self
    }

    pub fn compact(mut self) -> Self {
        self.spacing = MarkerSpacing::Compact;
        self
    }

    pub fn spacious(mut self) -> Self {
        self.spacing = MarkerSpacing::Spacious;
        self
    }
}

impl Component for MarkerGroup {}

impl LowerToTree for MarkerGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let recipe = marker_group(self.spacing);
        let root = tree.push_view(parent, recipe.class)?;
        tree.set_presentation(root, Passive);
        tree.set_presentation(
            root,
            ElementAttributes(vec![("data-slot", "marker-group".into())]),
        );
        tree.set_presentation(
            root,
            ViewGeometry {
                full_width: true,
                max_width: Some(recipe.max_width),
                gap: Some(recipe.gap),
                ..Default::default()
            },
        );
        let mut tree = self.retired.scope(tree);
        if let Err(error) = registry.lower_children(&mut self.children, &mut tree, root) {
            tree.remove_node(root);
            return Err(error);
        }
        Ok(root)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use mikui_runtime::{tree_access_semantics, AccessAction};
    use mikui_style::element::{HoverForeground, Paint, Surface, Underline};

    use super::*;
    use crate::{
        components::{IconStatus, Mikui},
        headless::{button::PressAction, link::Link},
    };

    fn attr<'a>(tree: &'a AppTree, id: NodeId, key: &str) -> Option<&'a str> {
        tree.presentation::<ElementAttributes>(id)?
            .0
            .iter()
            .find_map(|(name, value)| (*name == key).then_some(value.as_str()))
    }

    #[test]
    fn marker_group_lowers_status_and_dividers_into_named_parts() {
        let app = Mikui::new().child(
            MarkerGroup::new()
                .spacious()
                .child(
                    Marker::new("Thinking…")
                        .accessible_name("Working")
                        .status()
                        .spinner()
                        .shimmer(),
                )
                .child(Marker::new("Today").variant(MarkerVariant::Separator))
                .child(Marker::new("Review").variant(MarkerVariant::Border)),
        );
        let tree = app.tree();
        let group = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        assert_eq!(attr(tree, group.id, "data-slot"), Some("marker-group"));
        let layout = tree.presentation::<ViewGeometry>(group.id).unwrap();
        assert!(layout.full_width);
        assert_eq!((layout.max_width, layout.gap), (Some(384), Some(48)));

        let status = tree.get(group.children[0]).unwrap();
        assert_eq!(attr(tree, status.id, "data-slot"), Some("marker"));
        assert_eq!(attr(tree, status.id, "role"), Some("status"));
        let access = tree_access_semantics(tree, status);
        assert_eq!(access.role, AccessRole::Status);
        assert_eq!(access.name.as_deref(), Some("Working"));
        assert!(!access.focusable);
        let icon = tree.get(status.children[0]).unwrap();
        assert_eq!(attr(tree, icon.id, "data-slot"), Some("marker-icon"));
        assert_eq!(attr(tree, icon.id, "aria-hidden"), Some("true"));
        let spinner = tree.get(icon.children[0]).unwrap();
        assert!(matches!(
            &spinner.kind,
            NodeKind::Custom { type_name, .. } if type_name == Spinner::TYPE_NAME
        ));
        assert_eq!(
            tree_access_semantics(tree, spinner).role,
            AccessRole::Generic
        );
        let content = tree.get(status.children[1]).unwrap().children[0];
        assert_eq!(attr(tree, content, "data-slot"), Some("marker-content"));
        assert!(tree.presentation::<Shimmer>(content).is_some());

        for (marker, variant, lines) in [
            (group.children[1], "separator", 2),
            (group.children[2], "border", 1),
        ] {
            assert_eq!(attr(tree, marker, "data-variant"), Some(variant));
            let root = tree.get(marker).unwrap();
            let dividers = root
                .children
                .iter()
                .copied()
                .filter(|id| attr(tree, *id, "data-slot") == Some("marker-line"));
            assert_eq!(dividers.clone().count(), lines);
            for id in dividers {
                let geometry = tree.presentation::<ViewGeometry>(id).unwrap();
                assert_eq!(geometry.height, Some(1));
                assert_eq!(geometry.fill, lines == 2);
                assert_eq!(geometry.full_width, lines == 1);
                assert_eq!(
                    tree.presentation::<Surface>(id).unwrap().fill,
                    Paint::Border
                );
            }
        }
        assert!(tree.nodes().all(|node| node.class.conversation().is_none()));
    }

    #[test]
    fn icon_only_marker_uses_the_authored_name_without_a_spurious_gap() {
        let app = Mikui::new().child(
            Marker::new("")
                .icon(Icon::status(IconStatus::Ok, IconLabel::Decorative))
                .accessible_name("Synced")
                .class("w-12")
                .icon_class("w-6 h-6"),
        );
        let tree = app.tree();
        let marker = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        assert_eq!(
            tree_access_semantics(tree, marker).name.as_deref(),
            Some("Synced")
        );
        assert!(
            !tree
                .presentation::<ViewGeometry>(marker.id)
                .unwrap()
                .full_width
        );
        assert_eq!(attr(tree, marker.id, "role"), Some("img"));
        assert_eq!(attr(tree, marker.id, "aria-label"), Some("Synced"));
        assert_eq!(marker.children.len(), 1);
        let icon = marker.children[0];
        assert_eq!(attr(tree, icon, "aria-hidden"), Some("true"));
        assert_eq!(
            tree.presentation::<ViewGeometry>(icon).unwrap().height,
            None
        );
    }

    #[test]
    fn marker_link_and_button_keep_only_the_root_interactive() {
        let calls = Rc::new(Cell::new(0));
        let handler = Rc::clone(&calls);
        let app = Mikui::new().child(
            MarkerGroup::new()
                .child(
                    Marker::new("Open changes")
                        .icon(Icon::status(
                            IconStatus::Ok,
                            IconLabel::Named("Done".into()),
                        ))
                        .link("#changes"),
                )
                .child(Marker::new("Revert").on_press(move || handler.set(handler.get() + 1))),
        );
        let tree = app.tree();
        let group = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        let link = tree.get(group.children[0]).unwrap();
        let button = tree.get(group.children[1]).unwrap();
        assert_eq!(tree.binding::<Link>(link.id).unwrap().href, "#changes");
        assert_eq!(tree_access_semantics(tree, link).role, AccessRole::Link);
        assert_eq!(
            tree.presentation::<HoverForeground>(link.id),
            Some(&HoverForeground(Paint::Foreground)),
        );
        assert_eq!(
            tree.presentation::<Underline>(tree.get(link.children[1]).unwrap().children[0]),
            Some(&Underline::offset(3.)),
        );
        assert_eq!(attr(tree, button.id, "role"), Some("button"));
        let access = tree_access_semantics(tree, button);
        assert_eq!(access.role, AccessRole::Button);
        assert_eq!(access.actions, vec![AccessAction::Press]);
        assert!(access.focusable);
        assert_eq!(
            tree.nodes()
                .filter(|node| tree_access_semantics(tree, node).focusable)
                .map(|node| node.id)
                .collect::<Vec<_>>(),
            vec![link.id, button.id],
        );
        assert_eq!(calls.get(), 0);
        let action = PressAction::enabled(tree, button.id).unwrap();
        assert!(tree.actions().fire(action).is_dirty());
        assert_eq!(calls.get(), 1);
    }
}
