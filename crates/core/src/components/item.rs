//! Informational rows built from ordinary elements with named parts.

use super::{
    view_input::{contains_control, BlockText, Passive},
    AspectRatio, Button, Component, Icon, Image, ImageFit, LowerToTree, LoweringRegistry,
    Separator, Text,
};
use mikui_runtime::{
    view_geometry::{ContentInsets, ElementAttributes, ViewGeometry},
    AppTree, ClassParseError, Direction, IconLabel, NodeId, NodeKind, StyleClass, TextVariant,
};
use mikui_style::item::{self, ItemGroupRecipe, ItemRecipe, ItemRecipeSize};

pub use mikui_style::item::{ItemSize, ItemSpacing, ItemVariant, ItemWidth};

/// Leading media. Images fill a square crop.
pub enum ItemMedia {
    Text(String),
    Icon(String),
    Image(Image),
}

enum Media {
    Builtin(ItemMedia),
    Icon(Icon, bool),
    Component(Box<dyn Component>),
}

enum Header {
    Text(String),
    Image(Image),
    Component(Box<dyn Component>),
}

/// A row with optional media, supporting text and trailing controls.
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
    title_detail: Option<String>,
    description: Option<String>,
    compact_description: bool,
    flush: bool,
    secondary: Option<String>,
    media: Option<Media>,
    actions: Vec<Box<dyn Component>>,
    header: Option<Header>,
    footer: Option<String>,
    variant: ItemVariant,
    size: ItemRecipeSize,
    class: String,
    link: Option<(String, bool)>,
    origin: crate::origin::Origin,
}

impl Item {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            title: title.into(),
            title_detail: None,
            description: None,
            compact_description: false,
            flush: false,
            secondary: None,
            media: None,
            actions: Vec::new(),
            header: None,
            footer: None,
            variant: ItemVariant::default(),
            size: ItemRecipeSize::default(),
            class: String::new(),
            link: None,
        }
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Display a smaller line gap between the title and description.
    pub fn compact_description(mut self) -> Self {
        self.compact_description = true;
        self
    }

    /// Let a surrounding container, such as a menu entry, provide the padding.
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self
    }

    /// Add muted metadata after the title on the same line.
    pub fn title_detail(mut self, detail: impl Into<String>) -> Self {
        self.title_detail = Some(detail.into());
        self
    }

    /// Add trailing information such as a duration beside the main content.
    pub fn secondary(mut self, text: impl Into<String>) -> Self {
        self.secondary = Some(text.into());
        self
    }

    pub fn media(mut self, media: ItemMedia) -> Self {
        self.media = Some(Media::Builtin(media));
        self
    }

    /// Add a leading vector icon at the default media size.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.media = Some(Media::Icon(icon, false));
        self
    }

    /// Use the recipe's compact icon presentation.
    pub fn media_icon(mut self, icon: Icon) -> Self {
        self.media = Some(Media::Icon(icon, true));
        self
    }

    pub fn icon_tile(self, icon: Icon) -> Self {
        self.media_icon(icon)
    }

    /// Add an avatar or another ordinary element to the leading media slot.
    pub fn media_component(mut self, component: impl Component + 'static) -> Self {
        self.media = Some(Media::Component(Box::new(component)));
        self
    }

    pub fn action(self, button: Button) -> Self {
        self.action_content(button)
    }

    /// Add a trailing icon. A decorative icon creates no additional Tab stop.
    pub fn action_icon(self, icon: Icon) -> Self {
        self.action_content(icon)
    }

    /// Add to the action region with the component's own semantics.
    pub fn action_content(mut self, component: impl Component + 'static) -> Self {
        self.actions.push(Box::new(component));
        self
    }

    pub fn header(mut self, text: impl Into<String>) -> Self {
        self.header = Some(Header::Text(text.into()));
        self
    }

    /// Stretch a square cover image to the width of the header.
    pub fn header_image(mut self, image: Image) -> Self {
        self.header = Some(Header::Image(image));
        self
    }

    pub fn header_content(mut self, component: impl Component + 'static) -> Self {
        self.header = Some(Header::Component(Box::new(component)));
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
        self.size = size.into();
        self
    }

    /// Use the smallest padding and description size.
    pub fn extra_small(mut self) -> Self {
        self.size = ItemRecipeSize::Xs;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Make the entire row a link when its contents are passive.
    /// A row containing controls keeps them independently interactive.
    pub fn link(mut self, href: impl Into<String>) -> Self {
        self.link = Some((href.into(), false));
        self
    }

    /// Open a linked row in a new tab when its contents are passive.
    pub fn link_in_new_tab(mut self, href: impl Into<String>) -> Self {
        self.link = Some((href.into(), true));
        self
    }

    fn lower_content(
        &mut self,
        tree: &mut AppTree,
        root: NodeId,
        registry: &LoweringRegistry,
        recipe: &ItemRecipe,
    ) -> Result<(), ClassParseError> {
        let framed = self.header.is_some() || self.footer.is_some();
        if let Some(header) = self.header.take() {
            header.lower(tree, root, registry, recipe)?;
        }
        let row = if framed {
            let row = tree.push_view(root, recipe.row)?;
            tree.set_presentation(row, Passive);
            tree.set_presentation(
                row,
                ViewGeometry {
                    full_width: true,
                    gap: Some(recipe.gap),
                    ..Default::default()
                },
            );
            row
        } else {
            root
        };
        if let Some(media) = self.media.take() {
            media.lower(tree, row, registry, recipe)?;
        }
        let content = view_part(tree, row, recipe.content, "item-content")?;
        tree.set_presentation(
            content,
            ViewGeometry {
                // Multi-action rows retain the content minimum so actions wrap together.
                fill: self.actions.len() <= 1,
                gap: Some(recipe.content_gap),
                ..Default::default()
            },
        );
        let title = if self.link.is_some() {
            self.title.clone()
        } else {
            std::mem::take(&mut self.title)
        };
        if let Some(detail) = self.title_detail.take() {
            let line = view_part(tree, content, recipe.title_line, "item-title")?;
            tree.set_presentation(
                line,
                ViewGeometry {
                    clip: true,
                    ..Default::default()
                },
            );
            let title = tree.push_text(
                line,
                format!("{title}{}", recipe.title_joiner),
                TextVariant::Body,
                recipe.title,
            )?;
            tree.set_presentation(title, BlockText);
            tree.set_presentation(title, Passive);
            let detail = tree.push_text(line, detail, TextVariant::Body, recipe.title_detail)?;
            tree.set_presentation(detail, Passive);
        } else {
            let node = tree.push_text(content, title, TextVariant::Body, recipe.title)?;
            part(tree, node, "item-title");
            tree.set_presentation(node, BlockText);
        }
        if let Some(description) = self.description.take() {
            let node = tree.push_text(
                content,
                description,
                TextVariant::Caption,
                recipe.description,
            )?;
            part(tree, node, "item-description");
            tree.set_presentation(node, recipe.description_lines);
        }
        if let Some(secondary) = self.secondary.take() {
            let column = view_part(tree, row, "", "item-content")?;
            let text = tree.push_text(column, secondary, TextVariant::Caption, recipe.secondary)?;
            part(tree, text, "item-description");
            tree.set_presentation(text, recipe.description_lines);
        }
        if !self.actions.is_empty() {
            let actions = view_part(tree, row, recipe.actions, "item-actions")?;
            registry.lower_children(&mut self.actions, tree, actions)?;
        }
        if let Some(footer) = self.footer.take() {
            let text = tree.push_text(root, footer, TextVariant::Body, recipe.footer)?;
            part(tree, text, "item-footer");
        }
        Ok(())
    }
}

impl Media {
    fn lower(
        self,
        tree: &mut AppTree,
        row: NodeId,
        registry: &LoweringRegistry,
        recipe: &ItemRecipe,
    ) -> Result<(), ClassParseError> {
        let legacy_icon = matches!(&self, Self::Builtin(ItemMedia::Icon(_)));
        let builtin = matches!(&self, Self::Builtin(_));
        let (class, variant, child): (_, _, Box<dyn Component>) = match self {
            Self::Builtin(ItemMedia::Text(text)) => (
                recipe.media.to_owned(),
                "default",
                Box::new(Text::new(text).class(recipe.glyph)),
            ),
            Self::Builtin(ItemMedia::Icon(glyph)) => (
                recipe.glyph_media.to_owned(),
                "icon",
                Box::new(Text::new(glyph).class(recipe.glyph)),
            ),
            Self::Builtin(ItemMedia::Image(image)) => {
                let class = format!("{} {}", image.class_name(), recipe.image_size);
                (
                    format!("{} {}", recipe.media, recipe.image_size),
                    "image",
                    Box::new(image.fit(ImageFit::Cover).class(class)),
                )
            }
            Self::Icon(icon, compact) => (
                recipe.media.to_owned(),
                if compact { "icon" } else { "default" },
                Box::new(if compact {
                    icon.size(recipe.icon_size)
                } else {
                    icon.size(recipe.media_icon_size)
                }),
            ),
            Self::Component(component) => (recipe.media.to_owned(), "default", component),
        };
        let media = tree.push_view(row, class)?;
        let child = registry.lower_boxed(child, tree, media)?;
        tree.set_presentation(media, Passive);
        if builtin {
            tree.set_presentation(child, Passive);
        }
        let mut attributes = vec![
            ("data-slot", "item-media".into()),
            ("data-variant", variant.into()),
        ];
        if legacy_icon
            || matches!(&tree.get(child).unwrap().kind, NodeKind::Icon(icon) if icon.label == IconLabel::Decorative)
        {
            attributes.push(("aria-hidden", "true".into()));
        }
        tree.set_presentation(media, ElementAttributes(attributes));
        if variant == "image" {
            tree.set_presentation(
                media,
                ViewGeometry {
                    clip: true,
                    ..Default::default()
                },
            );
            tree.set_presentation(media, recipe.image_radius);
        }
        Ok(())
    }
}

impl Header {
    fn lower(
        self,
        tree: &mut AppTree,
        root: NodeId,
        registry: &LoweringRegistry,
        recipe: &ItemRecipe,
    ) -> Result<(), ClassParseError> {
        match self {
            Self::Text(title) => {
                let node = tree.push_text(root, title, TextVariant::Body, recipe.header)?;
                part(tree, node, "item-header");
            }
            Self::Image(image) => {
                let header = view_part(tree, root, recipe.header_media, "item-header")?;
                tree.set_presentation(
                    header,
                    ViewGeometry {
                        full_width: true,
                        ..Default::default()
                    },
                );
                let class = format!("{} {}", image.class_name(), recipe.header_image);
                AspectRatio::new()
                    .image(image.fit(ImageFit::Cover).class(class))
                    .lower_to_tree(tree, header, registry)?;
            }
            Self::Component(component) => {
                let header = view_part(tree, root, recipe.header_media, "item-header")?;
                tree.set_presentation(
                    header,
                    ViewGeometry {
                        full_width: true,
                        ..Default::default()
                    },
                );
                registry.lower_boxed(component, tree, header)?;
            }
        }
        Ok(())
    }
}

fn part(tree: &mut AppTree, id: NodeId, slot: &str) {
    tree.set_presentation(id, Passive);
    tree.set_presentation(id, ElementAttributes(vec![("data-slot", slot.into())]));
}

fn view_part(
    tree: &mut AppTree,
    parent: NodeId,
    class: &str,
    slot: &str,
) -> Result<NodeId, ClassParseError> {
    let id = tree.push_view(parent, class)?;
    part(tree, id, slot);
    Ok(id)
}

impl Component for Item {}

// Keep the default below a caller's first breakpoint, but let the
// utility cascade choose the width above it instead of forcing 100% inline.
fn width_defaults(class: &str) -> (bool, &'static str) {
    if !super::field::has_width_override(class) {
        (true, "")
    } else if class
        .split_whitespace()
        .any(|token| token.starts_with("w-"))
    {
        (false, "")
    } else {
        (false, "w-full ")
    }
}

impl LowerToTree for Item {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let recipe = item::item(
            self.variant,
            self.size,
            self.compact_description,
            self.flush,
        );
        let layout = if self.header.is_some() || self.footer.is_some() {
            recipe.framed
        } else {
            recipe.row
        };
        let authored = StyleClass::from_str(&self.class).parse()?;
        let (full_width, stretch) = width_defaults(&self.class);
        let class = |appearance| {
            format!(
                "{} {layout} {} {appearance} {stretch}{}",
                recipe.root, recipe.fallback_spacing, self.class
            )
        };
        let passive_class = class("");
        let root = tree.push_view(parent, class(recipe.appearance))?;
        tree.set_presentation(
            root,
            ElementAttributes(vec![
                ("data-slot", "item".into()),
                (
                    "data-size",
                    match self.size {
                        ItemRecipeSize::Default => "default",
                        ItemRecipeSize::Sm => "sm",
                        ItemRecipeSize::Xs => "xs",
                    }
                    .into(),
                ),
                (
                    "data-variant",
                    match self.variant {
                        ItemVariant::Default => "default",
                        ItemVariant::Outline => "outline",
                        ItemVariant::Muted => "muted",
                    }
                    .into(),
                ),
            ]),
        );
        tree.set_presentation(
            root,
            ViewGeometry {
                full_width,
                padding: (authored.padding.is_none() && authored.padding_y.is_none())
                    .then_some(recipe.padding),
                padding_inline: (authored.padding.is_none() && authored.padding_x.is_none())
                    .then_some(recipe.padding_inline),
                gap: authored.gap.is_none().then_some(recipe.gap),
                ..Default::default()
            },
        );
        tree.set_presentation(root, recipe.radius);
        tree.set_presentation(
            root,
            ContentInsets {
                inline: recipe.inset,
                top: recipe.inset,
                bottom: recipe.inset,
            },
        );
        if let Err(error) = self.lower_content(tree, root, registry, &recipe) {
            tree.remove_node(root);
            return Err(error);
        }
        if let Some((href, new_tab)) = &self.link {
            if !contains_control(tree, root) {
                if let Err(error) = tree.set_class(root, &passive_class) {
                    tree.remove_node(root);
                    return Err(error);
                }
                super::view_input::link_view(tree, root, &self.title, href, *new_tab);
                tree.set_presentation(root, recipe.link_surface);
                tree.set_presentation(root, recipe.hover);
                return Ok(root);
            }
        }
        tree.set_presentation(root, Passive);
        Ok(root)
    }
}

/// A list of rows with optional separators or equal-width columns.
pub struct ItemGroup {
    items: Vec<Item>,
    separated: bool,
    class: String,
    columns: usize,
    width: Option<ItemWidth>,
    spacing: Option<ItemSpacing>,
    direction: Option<Direction>,
    origin: crate::origin::Origin,
}

impl ItemGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            items: Vec::new(),
            separated: true,
            class: String::new(),
            columns: 1,
            width: None,
            spacing: None,
            direction: None,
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

    pub fn width(mut self, width: ItemWidth) -> Self {
        self.width = Some(width);
        self
    }

    pub fn spacing(mut self, spacing: ItemSpacing) -> Self {
        self.spacing = Some(spacing);
        self
    }

    /// Arrange items in equal-width columns. Separators belong to the list layout.
    pub fn columns(mut self, columns: usize) -> Self {
        self.columns = columns.max(1);
        self
    }

    pub fn direction(mut self, direction: Direction) -> Self {
        self.direction = Some(direction);
        self
    }

    fn lower_items(
        &mut self,
        tree: &mut AppTree,
        group: NodeId,
        registry: &LoweringRegistry,
        recipe: &ItemGroupRecipe,
        gap: Option<u32>,
    ) -> Result<(), ClassParseError> {
        let count = self.items.len();
        let columns = self.columns.min(count.max(1));
        let mut row = group;
        for (index, mut item) in std::mem::take(&mut self.items).into_iter().enumerate() {
            if columns > 1 && index % columns == 0 {
                row = tree.push_view(group, recipe.row)?;
                tree.set_presentation(row, Passive);
                tree.set_presentation(
                    row,
                    ElementAttributes(vec![("role", "presentation".into())]),
                );
                tree.set_presentation(
                    row,
                    ViewGeometry {
                        full_width: true,
                        equal_children: true,
                        gap,
                        ..Default::default()
                    },
                );
            }
            if columns == 1 && self.separated && index > 0 {
                let separator = Separator::new()
                    .class(recipe.separator)
                    .lower_to_tree(tree, group, registry)?;
                part(tree, separator, "item-separator");
            }
            // The wrapper keeps list membership distinct from the native
            // anchor role. Ordinary unlinked rows remain direct children.
            let parent = if item.link.is_some() {
                let wrapper = tree.push_view(row, recipe.linked_item)?;
                tree.set_presentation(wrapper, Passive);
                wrapper
            } else {
                row
            };
            let id = item.lower_to_tree(tree, parent, registry)?;
            let list_item = if parent == row {
                id
            } else {
                tree.set_presentation(parent, mikui_runtime::view_geometry::FollowChildVisibility);
                parent
            };
            let mut attributes = tree
                .presentation::<ElementAttributes>(list_item)
                .cloned()
                .unwrap_or_default();
            attributes.0.push(("role", "listitem".into()));
            tree.set_presentation(list_item, attributes);
        }
        let remainder = count % columns;
        if remainder > 0 {
            for _ in remainder..columns {
                let placeholder = tree.push_view(row, "")?;
                tree.set_presentation(placeholder, Passive);
                tree.set_presentation(
                    placeholder,
                    ElementAttributes(vec![("aria-hidden", "true".into())]),
                );
            }
        }
        Ok(())
    }
}

impl Default for ItemGroup {
    #[cfg_attr(debug_assertions, track_caller)]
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
        let _origin = self.origin.enter();
        let recipe = item::group(self.width, self.spacing);
        let authored = StyleClass::from_str(&self.class).parse()?;
        let gap = recipe.gap.or_else(|| {
            if self.separated && self.columns == 1 {
                return None;
            }
            self.items
                .iter()
                .map(|item| item::adjacent_gap(item.size))
                .min()
        });
        let (full_width, stretch) = width_defaults(&self.class);
        let root = tree.push_view(parent, format!("{} {stretch}{}", recipe.root, self.class))?;
        tree.set_presentation(root, Passive);
        tree.set_presentation(
            root,
            ElementAttributes(vec![
                ("data-slot", "item-group".into()),
                ("role", "list".into()),
            ]),
        );
        tree.set_presentation(
            root,
            ViewGeometry {
                full_width,
                max_width: recipe.max_width,
                gap: if authored.gap.is_some() { None } else { gap },
                ..Default::default()
            },
        );
        if let Some(direction) = self.direction {
            tree.set_direction(root, Some(direction));
        }
        if let Err(error) = self.lower_items(tree, root, registry, &recipe, gap) {
            tree.remove_node(root);
            return Err(error);
        }
        Ok(root)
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
    fn responsive_widths_keep_the_base_stretch_out_of_inline_styles() {
        let app = Mikui::new().child(
            ItemGroup::new()
                .class("md:w-96")
                .item(Item::new("Row").class("sm:w-64")),
        );
        let tree = app.tree();
        let group = tree.get(tree.root()).unwrap().children[0];
        let item = tree.get(group).unwrap().children[0];
        for (id, units) in [(group, 96), (item, 64)] {
            let node = tree.get(id).unwrap();
            assert!(node
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "w-full"));
            assert!(!tree.presentation::<ViewGeometry>(id).unwrap().full_width);
            assert_eq!(node.resolved.at_viewport(320.).width, None);
            assert_eq!(node.resolved.at_viewport(840.).width, Some(units));
        }
    }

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

#[cfg(test)]
#[path = "item/tests.rs"]
mod composed_tests;
