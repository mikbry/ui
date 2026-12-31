use mikui_runtime::{
    view_geometry::{ContentInsets, ElementAttributes, ViewGeometry},
    AppTree, ButtonVariant, ClassParseError, NodeId, TextVariant,
};
use mikui_style::empty::empty;

use super::{Button, ButtonSize, Component, Icon, LowerToTree, LoweringRegistry, Text, View};

/// A centered empty state with an optional illustration, description and controls.
///
/// The header and content are ordinary views. Only the controls supplied by
/// the caller participate in focus and activation.
///
/// When lowering directly into a retained tree, release the mutable tree
/// borrow before dropping the builder. The builder keeps discarded
/// handlers alive until then so their destructors can read the live tree.
///
/// ```
/// use mikui_core::prelude::*;
///
/// // Vector data comes from the application (`mikui-svg` turns an SVG file
/// // into a `Document`, and `mikui` exports `parse_svg`); here a stroked
/// // check mark stands in for it.
/// let plus = mikui_core::components::icon::fixture::check_document();
/// let projects = Empty::new("No projects")
///     .icon(Icon::from_document(plus, IconLabel::Decorative))
///     .description("Create your first project.")
///     .action(Button::new("New project").on_press(|| println!("Create")));
/// let app = Mikui::new().child(projects);
/// ```
pub struct Empty {
    recipe: mikui_style::empty::EmptyRecipe,
    title: String,
    description: Option<String>,
    media: Option<(View, &'static str)>,
    content: View,
    actions: View,
    footer: Option<View>,
    support: Option<View>,
    outline: bool,
    muted: bool,
    class: String,
    retired: mikui_runtime::tree::Retired,
    origin: crate::origin::Origin,
}

impl Empty {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(title: impl Into<String>) -> Self {
        Self::with_recipe(title, empty())
    }

    /// Build the same named parts using the enclosing composition's recipe.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn with_recipe(title: impl Into<String>, recipe: mikui_style::empty::EmptyRecipe) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            recipe,
            title: title.into(),
            description: None,
            media: None,
            content: View::new().class(recipe.content),
            actions: View::new().class(recipe.actions),
            footer: None,
            support: None,
            outline: false,
            muted: false,
            class: String::new(),
            retired: Default::default(),
        }
    }

    /// Show a component above the title, replacing any previous media or icon.
    pub fn media(mut self, media: impl Component) -> Self {
        self.media = Some((View::new().class(self.recipe.media).child(media), "default"));
        self
    }

    /// Show an [`Icon`] in an accent tile in the media slot, replacing any
    /// previous media or icon. The icon follows the tile's text colour unless
    /// it sets its own.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.media = Some((View::new().class(self.recipe.icon).child(icon), "icon"));
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Append content below the header and before the action row.
    pub fn content(mut self, child: impl Component) -> Self {
        self.content = self.content.child(child);
        self
    }

    /// Append a native button, preserving its label, variant and handler.
    pub fn action(mut self, button: Button) -> Self {
        self.actions = self.actions.child(button);
        self
    }

    /// Draw a dashed outline around the whole empty state.
    pub fn outline(mut self) -> Self {
        self.outline = true;
        self
    }

    /// Fill the empty state with a muted surface.
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// Place a component below the content and action row, replacing the footer.
    pub fn footer(mut self, component: impl Component) -> Self {
        self.footer = Some(View::new().class(self.recipe.footer).child(component));
        self
    }

    /// Present a link created with `Button::link` in the footer.
    pub fn footer_link(self, button: Button) -> Self {
        let class = format!("{} {}", button.class_name(), self.recipe.footer_link);
        self.footer(
            button
                .class(class)
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Link),
        )
    }

    /// Add explanatory text and a browser link below the main content.
    pub fn support_link(
        mut self,
        prefix: impl Into<String>,
        label: impl Into<String>,
        href: impl Into<String>,
    ) -> Self {
        let recipe = self.recipe;
        self.support = Some(
            View::new()
                .class(recipe.support)
                .child(Text::new(prefix).class(format!("{} leading-relaxed", recipe.description)))
                .child(
                    Button::new(label)
                        .variant(ButtonVariant::Link)
                        .size(ButtonSize::Inline)
                        .link(href),
                ),
        );
        self
    }

    /// Add classes to the outer view.
    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for Empty {}

impl LowerToTree for Empty {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let recipe = self.recipe;
        let title = std::mem::take(&mut self.title);
        let description = self.description.take();
        let mut media = self.media.take();
        let mut content = std::mem::take(&mut self.content);
        let mut actions = std::mem::take(&mut self.actions);
        let mut support = self.support.take();
        let mut footer = self.footer.take();
        let (outline, muted) = (self.outline, self.muted);
        // An inline width would win over the caller's width utility on DOM.
        let use_default_width = !self.class.split_whitespace().any(|token| {
            token
                .rsplit(':')
                .next()
                .is_some_and(|utility| utility.starts_with("w-"))
        });
        // Keep the unprefixed utility in the cascade when the caller
        // changes width only at a breakpoint.
        let has_base_width = self
            .class
            .split_whitespace()
            .any(|token| token.starts_with("w-"));
        let class = if !use_default_width && !has_base_width {
            format!("{} {} {}", recipe.root, recipe.stretch, self.class)
        } else {
            format!("{} {}", recipe.root, self.class)
        };

        // A later child can fail after media or content registered handlers.
        self.retired.edit(tree, |draft| {
            let result = (|| {
                let root = draft.push_view(parent, class)?;
                part(draft, root, "empty");
                draft.set_presentation(
                    root,
                    ViewGeometry {
                        fill: muted,
                        full_width: use_default_width,
                        ..ViewGeometry::default()
                    },
                );
                if muted {
                    draft.set_presentation(root, recipe.muted);
                }
                if outline {
                    draft.set_presentation(root, recipe.outline);
                    draft.set_presentation(
                        root,
                        ContentInsets {
                            inline: recipe.outline.width,
                            top: recipe.outline.width,
                            bottom: recipe.outline.width,
                        },
                    );
                }

                let mut header_class = recipe.header.to_owned();
                if muted {
                    header_class.push(' ');
                    header_class.push_str(recipe.muted_header);
                }
                let header = draft.push_view(root, header_class)?;
                part(draft, header, "empty-header");
                if let Some((view, variant)) = &mut media {
                    let id = view.lower_to_tree(draft, header, registry)?;
                    if *variant == "icon" {
                        draft.set_presentation(id, recipe.icon_surface);
                    }
                    draft.set_presentation(
                        id,
                        ElementAttributes(vec![
                            ("data-slot", "empty-icon".into()),
                            ("data-variant", (*variant).into()),
                        ]),
                    );
                }
                let title = draft.push_text(header, title, TextVariant::Heading3, recipe.title)?;
                part(draft, title, "empty-title");
                if let Some(description) = description {
                    let id = draft.push_text(
                        header,
                        description,
                        TextVariant::Caption,
                        recipe.description,
                    )?;
                    // The muted form sets its description in a narrower column with
                    // `text-pretty`, so its lines are not balanced.
                    let mut paragraph = recipe.paragraph;
                    paragraph.balance &= !muted;
                    draft.set_presentation(id, paragraph);
                    part(draft, id, "empty-description");
                }

                if content.children_len() > 0 || actions.children_len() > 0 || support.is_some() {
                    let body = content.lower_to_tree(draft, root, registry)?;
                    part(draft, body, "empty-content");
                    draft.set_presentation(
                        body,
                        ViewGeometry {
                            full_width: true,
                            gap: Some(recipe.content_gap),
                            ..ViewGeometry::default()
                        },
                    );
                    if let Some(support) = &mut support {
                        let id = support.lower_to_tree(draft, body, registry)?;
                        part(draft, id, "empty-description");
                        super::button::description_link(draft, id);
                    }
                    if actions.children_len() > 0 {
                        let id = actions.lower_to_tree(draft, body, registry)?;
                        part(draft, id, "empty-actions");
                    }
                }
                if let Some(footer) = &mut footer {
                    let id = footer.lower_to_tree(draft, root, registry)?;
                    part(draft, id, "empty-footer");
                }
                Ok(root)
            })();
            // The unvisited children can also own callbacks. Retire on both
            // paths so their destructors never run inside the live tree borrow.
            draft.retire((media, content, actions, support, footer));
            result
        })
    }
}

fn part(tree: &mut AppTree, id: NodeId, name: &'static str) {
    tree.set_presentation(id, ElementAttributes(vec![("data-slot", name.into())]));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{IconLabel, Mikui};
    use mikui_runtime::{ButtonVariant, ColorRole, Node, NodeKind};
    use std::{cell::Cell, rc::Rc};

    fn child<'a>(tree: &'a AppTree, parent: &Node, index: usize) -> &'a Node {
        tree.get(parent.children[index]).unwrap()
    }

    /// A small filled circle standing for any icon in these tests.
    fn dot() -> mikui_vector::Document {
        mikui_runtime::status_document(false)
    }

    fn decorative_icon() -> Icon {
        Icon::from_document(dot(), IconLabel::Decorative)
    }

    #[test]
    fn caller_width_takes_precedence_over_the_default_stretch() {
        let app = Mikui::new()
            .child(Empty::new("No files").class("w-64"))
            .child(Empty::new("No files"));
        let tree = app.tree();
        let children = &tree.get(tree.root()).unwrap().children;
        assert_eq!(tree.get(children[0]).unwrap().resolved.width, Some(64));
        assert!(
            !tree
                .presentation::<ViewGeometry>(children[0])
                .unwrap()
                .full_width
        );
        assert!(
            tree.presentation::<ViewGeometry>(children[1])
                .unwrap()
                .full_width
        );
    }

    #[test]
    fn plain_state_omits_unused_slots_and_keeps_layout_classes() {
        let app = Mikui::new().child(Empty::new("No files").class("border"));
        let tree = app.tree();
        let root = child(tree, tree.get(tree.root()).unwrap(), 0);
        assert!(root.resolved.border && root.resolved.items_center && root.resolved.flex_column);
        assert_eq!(root.children.len(), 1);
        let header = child(tree, root, 0);
        assert_eq!(header.children.len(), 1);
        assert!(matches!(&child(tree, header, 0).kind, NodeKind::Text(t)
            if t.content == "No files" && t.variant == TextVariant::Heading3));
    }

    #[test]
    fn a_muted_state_does_not_balance_its_description() {
        for (empty, expected) in [
            (Empty::new("Inbox"), true),
            (Empty::new("Inbox").muted(), false),
        ] {
            let (tree, _) = crate::components::Mikui::new()
                .child(empty.description("Nothing here."))
                .into_parts();
            let balance = tree.nodes().find_map(|node| {
                tree.presentation::<mikui_style::element::Paragraph>(node.id)
                    .map(|paragraph| paragraph.balance)
            });
            assert_eq!(balance, Some(expected));
        }
    }

    #[test]
    fn media_and_icon_share_one_slot_before_the_title_and_description() {
        let app = Mikui::new().child(
            Empty::new("No messages")
                .description("Check back later")
                .media(Text::new("Replaced"))
                .icon(decorative_icon()),
        );
        let tree = app.tree();
        let root = child(tree, tree.get(tree.root()).unwrap(), 0);
        let header = child(tree, root, 0);
        assert_eq!(header.children.len(), 3);
        let media = child(tree, header, 0);
        let tile = tree
            .presentation::<mikui_style::element::Surface>(media.id)
            .unwrap();
        assert_eq!(tile.fill, mikui_style::element::Paint::Muted);
        assert_eq!(*tile, empty().icon_surface);
        assert_eq!(media.children.len(), 1);
        assert!(
            matches!(&child(tree, media, 0).kind, NodeKind::Icon(i) if i.image == mikui_runtime::IconImage::Document(dot().into())),
            "acceptance 2: the tile holds an Icon element in place of the text"
        );
        assert!(
            matches!(&child(tree, header, 1).kind, NodeKind::Text(t) if t.content == "No messages")
        );
        let description = child(tree, header, 2);
        assert!(matches!(&description.kind, NodeKind::Text(t) if t.content == "Check back later"));
        assert_eq!(
            description.resolved.foreground,
            Some(ColorRole::MutedForeground)
        );
        assert!(tree.nodes().all(|n| n.resolved.unknown_count == 0));
    }

    #[test]
    fn surface_parts_and_support_links_use_ordinary_element_presentations() {
        use mikui_style::element::{DashedBorder, Paint, Surface};

        let app = Mikui::new().child(
            Empty::new("No files")
                .outline()
                .muted()
                .support_link("Need help?", "Contact support", "#support")
                .footer_link(Button::new("Learn more").link("#learn")),
        );
        let tree = app.tree();
        let root = child(tree, tree.get(tree.root()).unwrap(), 0);
        let slots = |id| &tree.presentation::<ElementAttributes>(id).unwrap().0;
        assert_eq!(slots(root.id), &[("data-slot", "empty".into())]);
        assert_eq!(
            tree.presentation::<Surface>(root.id).unwrap().fill,
            Paint::MutedTint(0.3)
        );
        assert_eq!(
            tree.presentation::<DashedBorder>(root.id).unwrap().color,
            Paint::Border
        );
        let content = child(tree, root, 1);
        assert_eq!(
            tree.presentation::<ViewGeometry>(content.id).unwrap().gap,
            Some(10)
        );
        let support = child(tree, content, 0);
        assert_eq!(
            slots(support.id),
            &[("data-slot", "empty-description".into())]
        );
        let footer = child(tree, root, 2);
        for (link, href, size) in [
            (child(tree, support, 1), "#support", ButtonSize::Inline),
            (child(tree, footer, 0), "#learn", ButtonSize::Sm),
        ] {
            assert!(matches!(&link.kind, NodeKind::Button(props)
                if props.variant == ButtonVariant::Link
                && props.details.as_ref().is_some_and(|details| details.href.as_deref() == Some(href)
                    && details.size == Some(size))));
        }
    }

    #[test]
    fn unsupported_child_rolls_back_nodes_and_handlers_before_retry() {
        struct Unsupported;
        impl Component for Unsupported {}

        let registry = LoweringRegistry::with_defaults();
        let mut tree = AppTree::new();
        let parent = tree.root();
        let calls = Rc::new(Cell::new(0));
        let button = |label| {
            let calls = Rc::clone(&calls);
            Button::new(label).on_press(move || calls.set(calls.get() + 1))
        };
        let existing = button("Existing")
            .lower_to_tree(&mut tree, parent, &registry)
            .unwrap();
        tree.clear_dirty();
        let before: Vec<_> = tree.nodes().cloned().collect();
        let revision = tree.subtree_revision(parent);
        let handlers = tree.actions().len();

        let result = Empty::new("No files")
            .media(button("Browse"))
            .content(crate::components::Checkbox::new().on_change(|_| panic!()))
            .content(Unsupported)
            .lower_to_tree(&mut tree, parent, &registry);
        assert!(matches!(result, Err(ClassParseError::UnknownToken(_))));
        assert_eq!(tree.nodes().cloned().collect::<Vec<_>>(), before);
        assert_eq!(tree.subtree_revision(parent), revision);
        assert!(!tree.is_dirty());
        assert_eq!(tree.actions().len(), handlers);
        assert_eq!(Rc::strong_count(&calls), 2);

        let retry = Empty::new("No files")
            .action(button("Browse"))
            .lower_to_tree(&mut tree, parent, &registry)
            .unwrap();
        assert_eq!(tree.get(parent).unwrap().children, [existing, retry]);
        assert_eq!(tree.actions().len(), handlers + 1);
        for node in tree.nodes() {
            if let NodeKind::Button(b) = &node.kind {
                tree.actions().fire(b.on_press.unwrap());
            }
        }
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn custom_media_content_and_actions_lower_in_reading_order() {
        let calls = Rc::new(Cell::new(0));
        let pressed = calls.clone();
        let app = Mikui::new().child(
            Empty::new("Offline")
                .action(Button::new("Retry").on_press(move || pressed.set(pressed.get() + 1)))
                .media(Text::new("Network"))
                .content(Text::new("Last sync"))
                .action(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Outline)
                        .disabled(true),
                )
                .content(Text::new("Yesterday")),
        );
        let tree = app.tree();
        let root = child(tree, tree.get(tree.root()).unwrap(), 0);
        let media = child(tree, child(tree, root, 0), 0);
        assert_eq!(media.resolved.background, None);
        assert!(matches!(&child(tree, media, 0).kind, NodeKind::Text(t) if t.content == "Network"));
        let content = child(tree, root, 1);
        assert!(
            matches!(&child(tree, content, 0).kind, NodeKind::Text(t) if t.content == "Last sync")
        );
        assert!(
            matches!(&child(tree, content, 1).kind, NodeKind::Text(t) if t.content == "Yesterday")
        );
        let actions = child(tree, content, 2);
        let NodeKind::Button(retry) = &child(tree, actions, 0).kind else {
            panic!("expected retry button")
        };
        assert_eq!(retry.label, "Retry");
        assert!(matches!(&child(tree, actions, 1).kind, NodeKind::Button(b)
            if b.label == "Cancel" && b.disabled && b.variant == ButtonVariant::Outline));
        assert_eq!(calls.get(), 0);
        tree.actions().fire(retry.on_press.unwrap());
        assert_eq!(calls.get(), 1);
    }
}
