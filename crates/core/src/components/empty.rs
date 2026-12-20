use mikui_runtime::{AppTree, ClassParseError, NodeId, TextVariant};

use super::{Button, Component, Icon, LowerToTree, LoweringRegistry, Text, View};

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
/// // into a `Document`); here a stroked check mark stands in for it.
/// let plus = mikui_core::components::icon::fixture::check_document();
/// let projects = Empty::new("No projects")
///     .icon(Icon::from_document(plus, IconLabel::Decorative))
///     .description("Create your first project.")
///     .action(Button::new("New project").on_press(|| println!("Create")));
/// let app = Mikui::new().child(projects);
/// ```
pub struct Empty {
    title: String,
    description: Option<String>,
    media: Option<View>,
    content: View,
    actions: View,
    class: String,
    retired: mikui_runtime::tree::Retired,
}

impl Empty {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: None,
            media: None,
            content: View::new().class("flex flex-col items-center gap-4 max-w-96"),
            actions: View::new().class("flex flex-wrap items-center justify-center gap-2"),
            class: String::new(),
            retired: Default::default(),
        }
    }

    /// Show a component above the title, replacing any previous media or icon.
    pub fn media(mut self, media: impl Component) -> Self {
        self.media = Some(
            View::new()
                .class("flex items-center justify-center shrink-0 mb-2")
                .child(media),
        );
        self
    }

    /// Show an [`Icon`] in an accent tile in the media slot, replacing any
    /// previous media or icon. The icon follows the tile's text colour unless
    /// it sets its own.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.media = Some(
            View::new()
                .class("flex items-center justify-center shrink-0 mb-2 w-10 h-10 rounded-lg bg-accent text-accent-foreground")
                .child(icon),
        );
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
        let mut header = View::new().class("flex flex-col items-center gap-2 max-w-96");
        if let Some(media) = self.media.take() {
            header = header.child(media);
        }
        header = header.child(
            Text::new(std::mem::take(&mut self.title))
                .variant(TextVariant::Heading3)
                .class("text-xl font-medium tracking-tight text-foreground"),
        );
        if let Some(description) = self.description.take() {
            header = header.child(
                Text::new(description)
                    .variant(TextVariant::Caption)
                    .class("text-sm text-muted-foreground"),
            );
        }

        let mut class = String::from(
            "flex flex-1 flex-col items-center justify-center gap-6 rounded-lg p-6 text-center",
        );
        if !self.class.is_empty() {
            class.push(' ');
            class.push_str(&self.class);
        }
        let mut root = View::new().class(class).child(header);
        let mut content = std::mem::take(&mut self.content);
        if self.actions.children_len() > 0 {
            content = content.child(std::mem::take(&mut self.actions));
        }
        if content.children_len() > 0 {
            root = root.child(content);
        }
        // A later child can fail after media or content registered handlers,
        // including custom controls whose actions aren't owned by a Button.
        self.retired.edit(tree, |draft| {
            let result = root.lower_to_tree(draft, parent, registry);
            draft.retire(root);
            result
        })
    }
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
        assert_eq!(media.resolved.background, Some(ColorRole::Accent));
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
