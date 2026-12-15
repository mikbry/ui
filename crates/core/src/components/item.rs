//! Informational rows from the pinned new-york-v4 Item recipe (#276).
//! Only the supplied buttons own actions and participate in focus traversal.

use super::{
    Button, Component, Image, ImageFit, LowerToTree, LoweringRegistry, Separator, Text, View,
};
use mikui_runtime::{AppTree, ClassParseError, NodeId, TextVariant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemVariant {
    #[default]
    Default,
    Outline,
    Muted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemSize {
    #[default]
    Default,
    Sm,
}

/// Leading media. Use a short glyph for an icon. Images fill a square crop.
pub enum ItemMedia {
    Text(String),
    Icon(String),
    Image(Image),
}

impl ItemMedia {
    fn view(self) -> View {
        let media = View::new();
        match self {
            Self::Text(text) => media.class("mikui-item-media").child(Text::new(text).class("mikui-item-art")),
            Self::Icon(icon) => media
                .class("mikui-item-media mikui-item-icon flex items-center justify-center w-8 h-8 border bg-muted rounded-lg")
                .child(Text::new(icon).class("mikui-item-art")),
            Self::Image(image) => {
                let class = format!("mikui-item-art {} w-10 h-10", image.class_name());
                media.class("mikui-item-media mikui-item-image w-10 h-10")
                    .child(image.fit(ImageFit::Cover).class(class))
            }
        }
    }
}

/// A passive row with optional media, supporting text and trailing controls.
///
/// ```
/// use mikui_core::components::{Button, Item, ItemGroup, ItemVariant, Mikui};
/// let app = Mikui::new().child(ItemGroup::new()
///     .item(Item::new("Backup").description("Saved locally"))
///     .item(Item::new("Updates").variant(ItemVariant::Outline)
///         .action(Button::new("Check").on_press(|| {}))));
/// ```
pub struct Item {
    title: String,
    description: Option<String>,
    media: Option<ItemMedia>,
    actions: Vec<Button>,
    header: Option<String>,
    footer: Option<String>,
    variant: ItemVariant,
    size: ItemSize,
    class: String,
}

impl Item {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: None,
            media: None,
            actions: Vec::new(),
            header: None,
            footer: None,
            variant: ItemVariant::default(),
            size: ItemSize::default(),
            class: String::new(),
        }
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn media(mut self, media: ItemMedia) -> Self {
        self.media = Some(media);
        self
    }

    pub fn action(mut self, button: Button) -> Self {
        self.actions.push(button);
        self
    }

    pub fn header(mut self, text: impl Into<String>) -> Self {
        self.header = Some(text.into());
        self
    }

    pub fn footer(mut self, text: impl Into<String>) -> Self {
        self.footer = Some(text.into());
        self
    }

    pub fn variant(mut self, variant: ItemVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ItemSize) -> Self {
        self.size = size;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    fn lower_content(
        &mut self,
        tree: &mut AppTree,
        root: NodeId,
        registry: &LoweringRegistry,
        row_class: &str,
    ) -> Result<(), ClassParseError> {
        let framed = self.header.is_some() || self.footer.is_some();
        if let Some(header) = self.header.take() {
            Text::new(header)
                .class("mikui-item-header text-sm")
                .lower_to_tree(tree, root, registry)?;
        }
        let row = if framed {
            tree.push_view(root, format!("mikui-item-body {row_class}"))?
        } else {
            root
        };
        if let Some(media) = self.media.take() {
            media.view().lower_to_tree(tree, row, registry)?;
        }
        let mut content = View::new()
            .class("mikui-item-content flex flex-1 flex-col gap-1")
            .child(
                Text::new(std::mem::take(&mut self.title))
                    .class("mikui-item-title text-sm font-medium"),
            );
        if let Some(description) = self.description.take() {
            content = content.child(
                Text::new(description)
                    .variant(TextVariant::Caption)
                    .class("mikui-item-description text-sm text-muted-foreground"),
            );
        }
        content.lower_to_tree(tree, row, registry)?;
        if !self.actions.is_empty() {
            let mut actions =
                View::new().class("mikui-item-actions flex flex-wrap items-center gap-2");
            for button in std::mem::take(&mut self.actions) {
                actions = actions.child(button);
            }
            actions.lower_to_tree(tree, row, registry)?;
        }
        if let Some(footer) = self.footer.take() {
            Text::new(footer)
                .class("mikui-item-footer text-sm")
                .lower_to_tree(tree, root, registry)?;
        }
        Ok(())
    }
}

impl Component for Item {}

impl LowerToTree for Item {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let appearance = match self.variant {
            ItemVariant::Default => "",
            ItemVariant::Outline => "mikui-item-outline border bg-transparent",
            ItemVariant::Muted => "mikui-item-muted bg-muted/50",
        };
        let (padding, gap) = match self.size {
            ItemSize::Default => ("p-4", "gap-4"),
            ItemSize::Sm => ("mikui-item-sm px-4 py-3", "gap-2.5"),
        };
        let row = format!("flex flex-wrap items-center {gap}");
        let layout = if self.header.is_some() || self.footer.is_some() {
            format!("flex flex-col {gap}")
        } else {
            row.clone()
        };
        let root = tree.push_view(
            parent,
            format!(
                "mikui-item {layout} rounded-lg {padding} {appearance} {}",
                self.class
            ),
        )?;
        if let Err(error) = self.lower_content(tree, root, registry, &row) {
            tree.remove_node(root);
            return Err(error);
        }
        Ok(root)
    }
}

/// A vertical list. Decorative horizontal separators appear only between rows.
pub struct ItemGroup {
    items: Vec<Item>,
    separated: bool,
    class: String,
}

impl ItemGroup {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            separated: true,
            class: String::new(),
        }
    }

    pub fn item(mut self, item: Item) -> Self {
        self.items.push(item);
        self
    }

    pub fn separated(mut self, separated: bool) -> Self {
        self.separated = separated;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Default for ItemGroup {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for ItemGroup {}

impl LowerToTree for ItemGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let group = tree.push_view(
            parent,
            format!("mikui-item-group flex flex-col {}", self.class),
        )?;
        let result = std::mem::take(&mut self.items)
            .into_iter()
            .enumerate()
            .try_for_each(|(i, mut item)| {
                if self.separated && i > 0 {
                    Separator::new()
                        .class("mikui-item-separator")
                        .lower_to_tree(tree, group, registry)?;
                }
                item.lower_to_tree(tree, group, registry)?;
                Ok(())
            });
        // Removing the group also releases callbacks from earlier rows.
        if let Err(error) = result {
            tree.remove_node(group);
            return Err(error);
        }
        Ok(group)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Mikui, TextureHandle};
    use mikui_runtime::{
        access_semantics,
        interact::{press, InteractError, Selector},
        ColorRole, NodeKind,
    };
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn only_enabled_buttons_can_take_focus_and_activate() {
        let calls = Rc::new(Cell::new(0));
        let pressed = calls.clone();
        let app = Mikui::new().child(
            ItemGroup::new()
                .class("max-w-80")
                .item(Item::new("Passive"))
                .item(
                    Item::new("Files")
                        .description("Updated today")
                        .media(ItemMedia::Icon("F".into()))
                        .variant(ItemVariant::Outline)
                        .size(ItemSize::Sm)
                        .action(
                            Button::new("Open").on_press(move || pressed.set(pressed.get() + 1)),
                        )
                        .action(Button::new("Share").disabled(true).on_press(|| panic!())),
                ),
        );
        let tree = app.tree();
        let group = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        assert_eq!(group.resolved.max_width, Some(80));
        let [first, separator, last] = group.children[..] else {
            panic!()
        };
        let passive = tree.get(first).unwrap();
        assert_eq!(passive.children.len(), 1);
        assert_eq!(passive.resolved.padding, Some(4));
        assert_eq!(passive.resolved.gap, Some(4));
        assert_eq!(passive.resolved.background, None);
        assert!(
            matches!(&tree.get(separator).unwrap().kind, NodeKind::Custom {type_name, props}
            if type_name == "separator" && props["decorative"] == true && props["orientation"] == "horizontal")
        );
        let row = tree.get(last).unwrap();
        assert!(row.resolved.border && row.resolved.flex_wrap && row.resolved.gap_half);
        assert_eq!(row.resolved.padding_y, Some(3));
        let [media, content, actions] = row.children[..] else {
            panic!()
        };
        assert_eq!(tree.get(media).unwrap().resolved.width, Some(8));
        assert_eq!(tree.get(content).unwrap().children.len(), 2);
        let [open, share] = tree.get(actions).unwrap().children[..] else {
            panic!()
        };
        for node in tree.nodes() {
            assert_eq!(node.resolved.unknown_count, 0, "{}", node.class.raw());
            let semantics = access_semantics(node);
            assert_eq!(semantics.focusable, node.id == open);
            assert_eq!(semantics.disabled, node.id == share);
        }
        assert!(matches!(
            press(tree, Selector::Id(share)),
            Err(InteractError::Disabled)
        ));
        press(tree, Selector::Id(open)).unwrap();
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn image_keeps_source_dimensions_and_framed_content_order() {
        let image = Image::from_texture(TextureHandle(1), 128, 64);
        let app = Mikui::new().child(
            Item::new("Photo")
                .variant(ItemVariant::Muted)
                .header("Album")
                .media(ItemMedia::Image(image))
                .footer("Yesterday")
                .class("mt-2"),
        );
        let tree = app.tree();
        let root = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        assert_eq!(root.resolved.background, Some(ColorRole::MutedHalf));
        assert_eq!(root.resolved.margin_top, Some(2));
        let [header, body, footer] = root.children[..] else {
            panic!()
        };
        assert_eq!(
            access_semantics(tree.get(header).unwrap()).name.as_deref(),
            Some("Album")
        );
        assert_eq!(
            access_semantics(tree.get(footer).unwrap()).name.as_deref(),
            Some("Yesterday")
        );
        let media = tree.get(tree.get(body).unwrap().children[0]).unwrap();
        let image = tree.get(media.children[0]).unwrap();
        assert_eq!(
            (image.resolved.width, image.resolved.height),
            (Some(10), Some(10))
        );
        assert!(
            matches!(&image.kind, NodeKind::Image(props) if props.fit == ImageFit::Cover && (props.width, props.height) == (128,64))
        );
        assert!(tree.nodes().all(|n| !access_semantics(n).focusable));
    }

    #[test]
    fn optional_separators_and_empty_groups_have_no_orphan_rules() {
        for count in 0_usize..=3 {
            for separated in [true, false] {
                let mut group = ItemGroup::default().separated(separated);
                for _ in 0..count {
                    group = group.item(Item::new("Title"));
                }
                let app = Mikui::new().child(group);
                let tree = app.tree();
                let rules = tree
                    .nodes()
                    .filter(|n| matches!(n.kind, NodeKind::Custom { .. }))
                    .count();
                assert_eq!(
                    rules,
                    if separated {
                        count.saturating_sub(1)
                    } else {
                        0
                    }
                );
                assert!(tree.actions().is_empty());
            }
        }
    }

    #[test]
    fn failed_media_lowering_releases_earlier_rows_and_their_actions() {
        let mut registry = LoweringRegistry::new();
        registry.register::<Text>().register::<Button>();
        let mut tree = AppTree::new();
        let root = tree.root();
        let existing = tree.push_view(root, "").unwrap();
        let payload = Rc::new(Cell::new(false));
        let released = Rc::downgrade(&payload);
        let mut group = ItemGroup::new()
            .item(Item::new("First").action(Button::new("Go").on_press(move || payload.set(true))))
            .item(
                Item::new("Second").media(ItemMedia::Image(Image::from_texture(
                    TextureHandle(1),
                    32,
                    32,
                ))),
            );
        assert!(group.lower_to_tree(&mut tree, root, &registry).is_err());
        assert_eq!(tree.get(root).unwrap().children, [existing]);
        // The registry retains vacant slots for reuse. Observe the actual
        // callback lifetime instead of counting allocated slots.
        assert!(released.upgrade().is_none());
    }
}
