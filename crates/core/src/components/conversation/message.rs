//! Shared message rows with typed avatar and footer slots.

use mikui_runtime::{
    view_geometry::{ElementAttributes, FitContent, ReverseRow, ViewGeometry},
    ResolvedStyle,
};
use mikui_style::message::{
    message, message_group, message_thread, MessageRecipe, MessageStackRecipe,
};

use super::{
    children, text, view, AppTree, Lowered, MessageAlign, NodeId, Retired, Slot, StyleClass,
    TextVariant,
};
use crate::components::{
    view_input::{InlineElement, Passive},
    Avatar, Button, Component, LowerToTree, LoweringRegistry,
};

/// A close group of consecutive messages, typically from the same author.
pub struct MessageGroup {
    class: String,
    children: Vec<Box<dyn Component>>,
    retired: Retired,
    inline: bool,
    origin: crate::origin::Origin,
}

impl Default for MessageGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            class: Default::default(),
            children: Default::default(),
            retired: Default::default(),
            inline: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl MessageGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Use the shared message group recipe and ordinary elements.
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    fn lower_stack(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
        recipe: MessageStackRecipe,
        slot: &'static str,
    ) -> Lowered {
        let authored = StyleClass::from_str(&self.class).parse()?;
        let width = default_width_class(&authored);
        let root = tree.push_view(parent, format!("{} {width} {}", recipe.class, self.class))?;
        part(tree, root, slot);
        tree.set_presentation(
            root,
            ViewGeometry {
                full_width: !has_authored_width(&authored),
                max_width: if authored.max_width.is_none() && !authored.max_w_4xl {
                    recipe.max_width
                } else {
                    None
                },
                gap: (authored.gap.is_none() && authored.space_y.is_none()).then_some(recipe.gap),
                ..Default::default()
            },
        );
        children(
            &mut self.retired.scope(tree),
            root,
            root,
            registry,
            &mut self.children,
        )
    }
}

impl Component for MessageGroup {}

impl LowerToTree for MessageGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Lowered {
        let _origin = self.origin.enter();
        if self.inline {
            return self.lower_stack(tree, parent, registry, message_group(), "message-group");
        }
        let root = view(
            tree,
            parent,
            Slot::MessageGroup,
            &format!("flex flex-col gap-2 {}", self.class),
        );
        children(
            &mut self.retired.scope(tree),
            root,
            root,
            registry,
            &mut self.children,
        )
    }
}

/// A thread of messages, close groups and related content such as markers.
pub struct MessageThread {
    group: MessageGroup,
    spacious: bool,
    origin: crate::origin::Origin,
}

impl Default for MessageThread {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            group: Default::default(),
            spacious: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl MessageThread {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.group = self.group.child(child);
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.group = self.group.class(class);
        self
    }

    /// Increase the gap between messages and groups in this thread.
    pub fn spacious(mut self) -> Self {
        self.spacious = true;
        self
    }
}

impl Component for MessageThread {}

impl LowerToTree for MessageThread {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Lowered {
        let _origin = self.origin.enter();
        self.group.lower_stack(
            tree,
            parent,
            registry,
            message_thread(self.spacious),
            "message-thread",
        )
    }
}

/// Caption and actions shown below a message's contents.
#[derive(Default)]
pub struct MessageFooter {
    status: Option<String>,
    detail: Option<String>,
    failed: bool,
    actions: Vec<Button>,
}

impl MessageFooter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn status(mut self, text: impl Into<String>) -> Self {
        self.status = Some(text.into());
        self.failed = false;
        self
    }

    /// Add secondary text beside a status, such as a delivery time.
    pub fn detail(mut self, text: impl Into<String>) -> Self {
        self.detail = Some(text.into());
        self
    }

    pub fn failure(mut self, text: impl Into<String>) -> Self {
        self.status = Some(text.into());
        self.failed = true;
        self
    }

    pub fn action(mut self, control: Button) -> Self {
        self.actions.push(control);
        self
    }

    fn lower(
        &mut self,
        tree: &mut AppTree,
        body: NodeId,
        registry: &LoweringRegistry,
        style: &MessageRecipe,
        mut layout: CaptionLayout<'_>,
    ) -> Lowered {
        layout.gap = Some(if self.failed { style.failure_gap } else { 0 });
        let footer = caption_row(tree, body, style, "message-footer", layout)?;
        if let Some(status) = self.status.take() {
            let group = tree.push_view(footer, style.caption_row)?;
            tree.set_presentation(group, Passive);
            tree.set_presentation(
                group,
                ViewGeometry {
                    gap: Some(style.caption_gap),
                    ..Default::default()
                },
            );
            let color = if self.failed {
                style.failed
            } else {
                style.caption
            };
            let label = caption(tree, group, status, color)?;
            tree.set_presentation(
                label,
                ElementAttributes(vec![
                    ("data-slot", "message-status".into()),
                    (
                        "data-variant",
                        if self.failed {
                            "destructive"
                        } else {
                            "default"
                        }
                        .into(),
                    ),
                ]),
            );
            if let Some(detail) = self.detail.take() {
                caption(tree, group, detail, style.detail)?;
            }
        } else if let Some(detail) = self.detail.take() {
            caption(tree, footer, detail, style.detail)?;
        }
        for control in &mut self.actions {
            control.lower_to_tree(tree, footer, registry)?;
        }
        Ok(footer)
    }
}

enum Portrait {
    Initials(String),
    Image(Box<Avatar>),
    Empty,
}

/// A message with optional author avatar, header, and delivery or action footer.
pub struct Message {
    align: MessageAlign,
    avatar: Option<Portrait>,
    header: Option<String>,
    footer: Option<MessageFooter>,
    children: Vec<Box<dyn Component>>,
    retired: Retired,
    class: String,
    avatar_class: String,
    content_class: String,
    header_class: String,
    footer_class: String,
    inline: bool,
    flush_captions: bool,
    origin: crate::origin::Origin,
}

impl Default for Message {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            align: Default::default(),
            avatar: Default::default(),
            header: Default::default(),
            footer: Default::default(),
            children: Default::default(),
            retired: Default::default(),
            class: Default::default(),
            avatar_class: Default::default(),
            content_class: Default::default(),
            header_class: Default::default(),
            footer_class: Default::default(),
            inline: Default::default(),
            flush_captions: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl Message {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn align(mut self, align: MessageAlign) -> Self {
        self.align = align;
        self
    }

    pub fn avatar(mut self, initials: impl Into<String>) -> Self {
        self.avatar = Some(Portrait::Initials(initials.into()));
        self
    }

    pub fn header(mut self, text: impl Into<String>) -> Self {
        self.header = Some(text.into());
        self
    }

    pub fn footer(mut self, text: impl Into<String>) -> Self {
        self.footer = Some(MessageFooter::new().status(text));
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn avatar_class(mut self, class: impl Into<String>) -> Self {
        self.avatar_class = class.into();
        self.inline()
    }

    pub fn content_class(mut self, class: impl Into<String>) -> Self {
        self.content_class = class.into();
        self.inline()
    }

    pub fn header_class(mut self, class: impl Into<String>) -> Self {
        self.header_class = class.into();
        self.inline()
    }

    pub fn footer_class(mut self, class: impl Into<String>) -> Self {
        self.footer_class = class.into();
        self.inline()
    }

    /// Use the shared recipe for the message's named elements.
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    pub fn avatar_image(mut self, avatar: Avatar) -> Self {
        self.avatar = Some(Portrait::Image(Box::new(avatar.button_content())));
        self.inline()
    }

    /// Leave space for an avatar in a close group without drawing a portrait.
    pub fn avatar_slot(mut self) -> Self {
        self.avatar = Some(Portrait::Empty);
        self.inline()
    }

    pub fn footer_content(mut self, footer: MessageFooter) -> Self {
        self.footer = Some(footer);
        self.inline()
    }

    /// Align captions with unpadded message content.
    pub fn flush_captions(mut self) -> Self {
        self.flush_captions = true;
        self.inline()
    }

    fn lower_shared(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Lowered {
        let recipe = message();
        let authored = StyleClass::from_str(&self.class).parse()?;
        let width = default_width_class(&authored);
        let root = tree.push_view(parent, format!("{} {width} {}", recipe.row, self.class))?;
        let end = self.align == MessageAlign::End;
        if end {
            tree.set_presentation(root, ReverseRow);
        }
        tree.set_presentation(root, Passive);
        tree.set_presentation(
            root,
            ElementAttributes(vec![
                ("data-slot", "message".into()),
                ("data-align", self.align.as_str().into()),
            ]),
        );
        tree.set_presentation(
            root,
            ViewGeometry {
                full_width: !has_authored_width(&authored),
                gap: (authored.gap.is_none() && authored.space_x.is_none()).then_some(recipe.gap),
                ..Default::default()
            },
        );
        let tree = &mut *self.retired.scope(tree);
        let result = (|| {
            let has_footer = self.footer.is_some();
            lower_avatar(
                tree,
                root,
                registry,
                &recipe,
                self.avatar.take(),
                has_footer,
                &self.avatar_class,
            )?;
            let style = StyleClass::from_str(&self.content_class).parse()?;
            let body =
                tree.push_view(root, format!("{} {}", recipe.content, self.content_class))?;
            part(tree, body, "message-content");
            tree.set_presentation(
                body,
                ViewGeometry {
                    fill: style.width.is_none(),
                    gap: (style.gap.is_none() && style.space_y.is_none())
                        .then_some(recipe.content_gap),
                    ..Default::default()
                },
            );
            let inset = if self.flush_captions {
                0
            } else {
                recipe.caption_inset
            };
            if let Some(header) = self.header.take() {
                let header_row = caption_row(
                    tree,
                    body,
                    &recipe,
                    "message-header",
                    CaptionLayout {
                        class: &self.header_class,
                        inset,
                        end: false,
                        gap: None,
                    },
                )?;
                caption(tree, header_row, header, recipe.caption)?;
            }
            registry.lower_children(&mut self.children, tree, body)?;
            if end {
                align_fitted_children_to_end(tree, body);
            }
            if let Some(mut footer) = self.footer.take() {
                let result = footer.lower(
                    tree,
                    body,
                    registry,
                    &recipe,
                    CaptionLayout {
                        class: &self.footer_class,
                        inset,
                        end,
                        gap: None,
                    },
                );
                tree.retire(footer);
                result?;
            }
            if end && style.width.is_some() {
                spacer(
                    tree,
                    root,
                    ViewGeometry {
                        fill: true,
                        ..Default::default()
                    },
                )?;
            }
            Ok(root)
        })();
        if result.is_err() {
            tree.remove_node(root);
        }
        result
    }
}

impl Component for Message {}

impl LowerToTree for Message {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Lowered {
        let _origin = self.origin.enter();
        if self.inline {
            return self.lower_shared(tree, parent, registry);
        }
        let root = view(
            tree,
            parent,
            Slot::Message(self.align),
            &format!("flex gap-2 {}", self.class),
        );
        if self.align == MessageAlign::End {
            tree.set_presentation(root, ReverseRow);
        }
        if let Some(Portrait::Initials(avatar)) = self.avatar.take() {
            text(
                tree,
                root,
                Slot::MessageAvatar,
                avatar,
                "text-center text-sm py-1",
            );
        }
        let body = view(
            tree,
            root,
            Slot::MessageContent(self.align),
            "flex flex-col flex-1 gap-2",
        );
        let caption = "font-medium text-muted-foreground";
        if let Some(header) = self.header.take() {
            text(tree, body, Slot::MessageHeader, header, caption);
        }
        children(
            &mut self.retired.scope(tree),
            root,
            body,
            registry,
            &mut self.children,
        )?;
        if let Some(footer) = self.footer.take().and_then(|footer| footer.status) {
            text(tree, body, Slot::MessageFooter, footer, caption);
        }
        Ok(root)
    }
}

fn has_authored_width(style: &ResolvedStyle) -> bool {
    style.width.is_some()
        || [style.sm.as_ref(), style.md.as_ref()]
            .into_iter()
            .flatten()
            .any(|responsive| responsive.width.is_some())
}

fn default_width_class(style: &ResolvedStyle) -> &'static str {
    // Let inline geometry leave breakpoint widths to the host stylesheet.
    if style.width.is_none() && has_authored_width(style) {
        "w-full"
    } else {
        ""
    }
}

fn align_fitted_children_to_end(tree: &mut AppTree, body: NodeId) {
    let mut pending = tree.get(body).unwrap().children.clone();
    while let Some(id) = pending.pop() {
        if let Some(node) = tree.get(id) {
            if node.class.conversation() == Some(Slot::BubbleGroup) {
                pending.extend(node.children.iter().copied());
            }
        }
        if let Some(&fit) = tree.presentation::<FitContent>(id) {
            tree.set_presentation(
                id,
                FitContent {
                    inline_end: true,
                    ..fit
                },
            );
        }
    }
}

fn part(tree: &mut AppTree, id: NodeId, slot: &'static str) {
    tree.set_presentation(id, Passive);
    tree.set_presentation(id, ElementAttributes(vec![("data-slot", slot.into())]));
}

fn spacer(tree: &mut AppTree, parent: NodeId, geometry: ViewGeometry) -> Lowered {
    let id = tree.push_view(parent, "")?;
    tree.set_presentation(id, Passive);
    tree.set_presentation(id, geometry);
    Ok(id)
}

struct CaptionLayout<'a> {
    class: &'a str,
    inset: u32,
    end: bool,
    gap: Option<u32>,
}

fn caption_row(
    tree: &mut AppTree,
    parent: NodeId,
    recipe: &MessageRecipe,
    slot: &'static str,
    layout: CaptionLayout<'_>,
) -> Lowered {
    let style = StyleClass::from_str(layout.class).parse()?;
    let parent =
        if layout.end && (style.width.is_some() || style.max_width.is_some() || style.max_w_4xl) {
            let row = tree.push_view(parent, recipe.row)?;
            tree.set_presentation(row, Passive);
            tree.set_presentation(
                row,
                ViewGeometry {
                    full_width: true,
                    ..Default::default()
                },
            );
            spacer(
                tree,
                row,
                ViewGeometry {
                    fill: true,
                    ..Default::default()
                },
            )?;
            row
        } else {
            parent
        };
    let row = tree.push_view(parent, format!("{} {}", recipe.caption_row, layout.class))?;
    part(tree, row, slot);
    tree.set_presentation(
        row,
        ViewGeometry {
            full_width: style.width.is_none(),
            padding_inline: (style.padding.is_none() && style.padding_x.is_none())
                .then_some(layout.inset),
            gap: layout
                .gap
                .filter(|_| style.gap.is_none() && style.space_x.is_none()),
            ..Default::default()
        },
    );
    if layout.end {
        spacer(
            tree,
            row,
            ViewGeometry {
                fill: true,
                ..Default::default()
            },
        )?;
    }
    Ok(row)
}

fn caption(tree: &mut AppTree, parent: NodeId, text: String, class: &'static str) -> Lowered {
    let id = tree.push_text(parent, text, TextVariant::Caption, class)?;
    tree.set_presentation(id, Passive);
    tree.set_presentation(id, InlineElement::Span);
    Ok(id)
}

fn lower_avatar(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    style: &MessageRecipe,
    portrait: Option<Portrait>,
    has_footer: bool,
    class: &str,
) -> Result<(), mikui_runtime::ClassParseError> {
    let Some(portrait) = portrait else {
        return Ok(());
    };
    let column = tree.push_view(parent, style.avatar_column)?;
    tree.set_presentation(column, Passive);
    spacer(
        tree,
        column,
        ViewGeometry {
            fill: true,
            ..Default::default()
        },
    )?;
    let mut avatar = match portrait {
        Portrait::Image(avatar) => avatar,
        Portrait::Initials(label) => Box::new(Avatar::new(label).button_content()),
        Portrait::Empty => {
            let empty = tree.push_view(column, format!("{} {class}", style.empty_avatar))?;
            tree.set_presentation(empty, ViewGeometry::default());
            tree.set_presentation(empty, Passive);
            tree.set_presentation(
                empty,
                ElementAttributes(vec![
                    ("data-slot", "message-avatar".into()),
                    ("aria-hidden", "true".into()),
                ]),
            );
            return Ok(());
        }
    };
    let slot = tree.push_view(column, format!("{} {class}", style.avatar))?;
    tree.set_presentation(slot, ViewGeometry::default());
    part(tree, slot, "message-avatar");
    avatar.lower_to_tree(tree, slot, registry)?;
    if has_footer {
        spacer(
            tree,
            column,
            ViewGeometry {
                height: Some(style.avatar_footer_offset),
                ..Default::default()
            },
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use mikui_layout::{compute_layout, LeafMeasure, Measured, Size};
    use mikui_runtime::{tree_access_semantics, AccessRole, Direction, NodeKind, ResolvedStyle};

    use crate::components::{
        Attachment, Bubble, BubbleGroup, Image, Mikui, Text, TextureHandle, View,
    };

    use super::*;

    struct FixtureMeasure;

    impl LeafMeasure for FixtureMeasure {
        fn measure_text(
            &self,
            value: &str,
            _: TextVariant,
            _: &ResolvedStyle,
            _: Option<f32>,
        ) -> Measured {
            Measured::new(value.len() as f32 * 8., 20.)
        }

        fn measure_button(
            &self,
            _: &str,
            _: mikui_runtime::ButtonVariant,
            _: &ResolvedStyle,
            _: Option<f32>,
        ) -> Measured {
            Measured::new(32., 32.)
        }

        fn measure_text_field(
            &self,
            _: &str,
            _: &str,
            _: &ResolvedStyle,
            _: Option<f32>,
        ) -> Measured {
            Measured::default()
        }
    }

    fn attr<'a>(tree: &'a AppTree, node: NodeId, key: &str) -> Option<&'a str> {
        tree.presentation::<ElementAttributes>(node)?
            .0
            .iter()
            .find_map(|(name, value)| (*name == key).then_some(value.as_str()))
    }

    fn part_ids<'a>(tree: &'a AppTree, slot: &'a str) -> impl Iterator<Item = NodeId> + 'a {
        tree.nodes()
            .filter(move |node| attr(tree, node.id, "data-slot") == Some(slot))
            .map(|node| node.id)
    }

    #[test]
    fn message_group_keeps_empty_avatar_space_and_the_real_portrait() {
        let app =
            Mikui::new().child(
                MessageThread::new().spacious().child(
                    MessageGroup::new()
                        .inline()
                        .child(Message::new().avatar_slot().child(Text::new("First")))
                        .child(
                            Message::new()
                                .avatar_image(Avatar::new("CN").image(
                                    Image::from_texture(TextureHandle(1), 32, 32).alt("Casey"),
                                ))
                                .child(Text::new("Second")),
                        ),
                ),
            );
        let tree = app.tree();
        let thread = part_ids(tree, "message-thread").next().unwrap();
        let group = part_ids(tree, "message-group").next().unwrap();
        let [empty, avatar]: [NodeId; 2] = part_ids(tree, "message-avatar")
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let [first, second]: [NodeId; 2] = part_ids(tree, "message-content")
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let image = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::Image(_)))
            .unwrap();
        assert_eq!(
            tree_access_semantics(tree, image).name.as_deref(),
            Some("Casey")
        );
        assert!(tree.get(empty).unwrap().children.is_empty());
        assert_eq!(attr(tree, empty, "aria-hidden"), Some("true"));
        assert!(tree.nodes().all(|node| node.class.conversation().is_none()));
        assert_eq!(
            tree.presentation::<ViewGeometry>(thread).unwrap().gap,
            Some(32)
        );
        assert_eq!(
            tree.presentation::<ViewGeometry>(group).unwrap().gap,
            Some(8)
        );
        for (available, max) in [(160., 160.), (840., 384.)] {
            let layout = compute_layout(tree, Size::new(available, 320.), &FixtureMeasure);
            assert_eq!(layout.get(thread).unwrap().size.width, max);
            assert_eq!(layout.get(empty).unwrap().size, Size::new(32., 0.));
            assert_eq!(layout.get(avatar).unwrap().size, Size::new(32., 32.));
            assert_eq!(
                layout.get(first).unwrap().origin.x,
                layout.get(second).unwrap().origin.x
            );
        }
    }

    #[test]
    fn message_mirrors_avatar_and_caption_alignment_with_inherited_direction() {
        let build = |align| {
            Message::new()
                .avatar_image(Avatar::new("CN"))
                .align(align)
                .header("Casey")
                .child(View::new().class("h-20"))
                .footer("Delivered")
        };
        for direction in [Direction::Ltr, Direction::Rtl] {
            for align in [MessageAlign::Start, MessageAlign::End] {
                let app = Mikui::new().child(View::new().direction(direction).child(build(align)));
                let tree = app.tree();
                let layout = compute_layout(tree, Size::new(320., 320.), &FixtureMeasure);
                let avatar = part_ids(tree, "message-avatar").next().unwrap();
                let root = part_ids(tree, "message").next().unwrap();
                let body = part_ids(tree, "message-content").next().unwrap();
                let status = part_ids(tree, "message-status").next().unwrap();
                let avatar_column = tree.get(avatar).unwrap().parent.unwrap();
                assert_eq!(tree.get(root).unwrap().children, [avatar_column, body]);
                assert_eq!(
                    tree.presentation::<ReverseRow>(root).is_some(),
                    align == MessageAlign::End
                );
                let header = part_ids(tree, "message-header").next().unwrap();
                let header = layout.get(tree.get(header).unwrap().children[0]).unwrap();
                let avatar = layout.get(avatar).unwrap();
                let body = layout.get(body).unwrap();
                let status = layout.get(status).unwrap();
                let root = layout.get(root).unwrap();
                if direction == Direction::Rtl {
                    assert_eq!(
                        header.origin.x + header.size.width + 12.,
                        body.origin.x + body.size.width
                    );
                } else {
                    assert_eq!(header.origin.x, body.origin.x + 12.);
                }
                let anchor_right = (align == MessageAlign::End) ^ (direction == Direction::Rtl);
                if anchor_right {
                    assert_eq!(
                        avatar.origin.x + avatar.size.width,
                        root.origin.x + root.size.width
                    );
                    assert_eq!(
                        status.origin.x + status.size.width + 12.,
                        body.origin.x + body.size.width
                    );
                } else {
                    assert_eq!(avatar.origin.x, root.origin.x);
                    assert_eq!(status.origin.x, body.origin.x + 12.);
                }
            }
        }
    }

    #[test]
    fn message_classes_apply_to_named_parts_and_override_default_spacing() {
        let app = Mikui::new().child(
            MessageGroup::new().inline().class("gap-7").child(
                Message::new()
                    .class("w-64 gap-5")
                    .avatar_image(Avatar::new("CN"))
                    .avatar_class("w-10 h-10")
                    .content_class("gap-4")
                    .header_class("px-2")
                    .footer_class("gap-3 px-1")
                    .header("Casey")
                    .child(Text::new("Message"))
                    .footer_content(
                        MessageFooter::new()
                            .action(Button::new("Copy"))
                            .action(Button::new("Retry")),
                    ),
            ),
        );
        let tree = app.tree();
        let part = |slot| part_ids(tree, slot).next().unwrap();
        let geometry = |id| tree.presentation::<ViewGeometry>(id).unwrap();
        for (slot, class) in [
            ("message-group", "gap-7"),
            ("message", "w-64 gap-5"),
            ("message-avatar", "w-10 h-10"),
            ("message-content", "gap-4"),
            ("message-header", "px-2"),
            ("message-footer", "gap-3 px-1"),
        ] {
            assert!(tree.get(part(slot)).unwrap().class.raw().ends_with(class));
        }
        for slot in [
            "message-group",
            "message",
            "message-content",
            "message-footer",
        ] {
            assert_eq!(geometry(part(slot)).gap, None);
        }
        let header = part("message-header");
        let footer = part("message-footer");
        assert_eq!(geometry(header).padding_inline, None);
        assert_eq!(geometry(footer).padding_inline, None);
        let layout = compute_layout(tree, Size::new(320., 320.), &FixtureMeasure);
        let message = layout.get(part("message")).unwrap();
        let avatar = layout.get(part("message-avatar")).unwrap();
        let body = layout.get(part("message-content")).unwrap();
        assert_eq!(message.size.width, 256.);
        assert_eq!(avatar.size, Size::new(40., 40.));
        assert_eq!(body.origin.x - (avatar.origin.x + avatar.size.width), 20.);
        let header_label = layout.get(tree.get(header).unwrap().children[0]).unwrap();
        assert_eq!(header_label.origin.x - body.origin.x, 8.);
        let footer_rect = layout.get(footer).unwrap();
        let [first, second] = tree.get(footer).unwrap().children[..] else {
            panic!()
        };
        let first = layout.get(first).unwrap();
        let second = layout.get(second).unwrap();
        assert_eq!(first.origin.x - footer_rect.origin.x, 4.);
        assert_eq!(second.origin.x - (first.origin.x + first.size.width), 12.);
    }

    #[test]
    fn message_width_classes_keep_default_fill_below_their_breakpoints() {
        let app = Mikui::new().child(
            View::new().class("flex flex-col items-center").child(
                MessageThread::new().class("sm:w-80 md:w-96").child(
                    MessageGroup::new().inline().class("sm:w-72 md:w-80").child(
                        Message::new()
                            .inline()
                            .class("sm:w-64 md:w-72")
                            .child(Text::new("Message")),
                    ),
                ),
            ),
        );
        let tree = app.tree();
        let [thread, group, message] = ["message-thread", "message-group", "message"]
            .map(|slot| part_ids(tree, slot).next().unwrap());
        for id in [thread, group, message] {
            assert!(!tree.presentation::<ViewGeometry>(id).unwrap().full_width);
        }
        for (viewport, widths) in [
            (320., [320., 320., 320.]),
            (700., [320., 288., 256.]),
            (840., [384., 320., 288.]),
        ] {
            let layout = compute_layout(tree, Size::new(viewport, 320.), &FixtureMeasure);
            let actual = [thread, group, message].map(|id| layout.get(id).unwrap().size.width);
            assert_eq!(actual, widths);
        }
    }

    #[test]
    fn outgoing_message_aligns_nested_bubble_groups_without_realigning_custom_content() {
        for direction in [Direction::Ltr, Direction::Rtl] {
            let app = Mikui::new().child(
                View::new().direction(direction).child(
                    Message::new()
                        .inline()
                        .align(MessageAlign::End)
                        .child(
                            BubbleGroup::new()
                                .child(Bubble::message("First"))
                                .child(BubbleGroup::new().child(Bubble::message("Nested"))),
                        )
                        .child(View::new().child(Bubble::message("Unchanged"))),
                ),
            );
            let tree = app.tree();
            let [first, nested, unchanged]: [NodeId; 3] = part_ids(tree, "bubble")
                .collect::<Vec<_>>()
                .try_into()
                .unwrap();
            let layout = compute_layout(tree, Size::new(320., 320.), &FixtureMeasure);
            let body = layout
                .get(part_ids(tree, "message-content").next().unwrap())
                .unwrap();
            for id in [first, nested] {
                assert!(tree.presentation::<FitContent>(id).unwrap().inline_end);
                let bubble = layout.get(id).unwrap();
                if direction == Direction::Ltr {
                    assert_eq!(
                        bubble.origin.x + bubble.size.width,
                        body.origin.x + body.size.width
                    );
                } else {
                    assert_eq!(bubble.origin.x, body.origin.x);
                }
            }
            assert!(
                !tree
                    .presentation::<FitContent>(unchanged)
                    .unwrap()
                    .inline_end
            );
        }
    }

    #[test]
    fn end_message_keeps_custom_content_and_footer_widths_on_its_side() {
        for direction in [Direction::Ltr, Direction::Rtl] {
            let app = Mikui::new().child(
                View::new().direction(direction).child(
                    Message::new()
                        .align(MessageAlign::End)
                        .avatar_image(Avatar::new("CN"))
                        .content_class("w-48")
                        .footer_class("w-32")
                        .child(Text::new("Message"))
                        .footer("Delivered"),
                ),
            );
            let tree = app.tree();
            let layout = compute_layout(tree, Size::new(320., 320.), &FixtureMeasure);
            let part = |slot| layout.get(part_ids(tree, slot).next().unwrap()).unwrap();
            let body = part("message-content");
            let footer = part("message-footer");
            let message = part("message");
            let avatar = part("message-avatar");
            assert_eq!(body.size.width, 192.);
            assert_eq!(footer.size.width, 128.);
            if direction == Direction::Ltr {
                assert_eq!(
                    body.origin.x + body.size.width,
                    footer.origin.x + footer.size.width
                );
                assert_eq!(
                    avatar.origin.x + avatar.size.width,
                    message.origin.x + message.size.width
                );
            } else {
                assert_eq!(body.origin.x, footer.origin.x);
                assert_eq!(avatar.origin.x, message.origin.x);
            }
        }
    }

    #[test]
    fn end_message_aligns_fitted_bubble_and_attachment_to_logical_end() {
        for direction in [Direction::Ltr, Direction::Rtl] {
            let app = Mikui::new().child(
                View::new().direction(direction).child(
                    Message::new()
                        .inline()
                        .align(MessageAlign::End)
                        .avatar_image(Avatar::new("CN"))
                        .child(Bubble::message("Reply"))
                        .child(Attachment::file("notes.txt")),
                ),
            );
            let tree = app.tree();
            let body = part_ids(tree, "message-content").next().unwrap();
            let layout = compute_layout(tree, Size::new(320., 320.), &FixtureMeasure);
            let body_rect = layout.get(body).unwrap();
            let [bubble, attachment] = tree.get(body).unwrap().children[..] else {
                panic!()
            };
            assert_eq!(attr(tree, bubble, "data-slot"), Some("bubble"));
            assert_eq!(attr(tree, attachment, "data-slot"), Some("attachment"));
            for id in [bubble, attachment] {
                assert!(tree.presentation::<FitContent>(id).unwrap().inline_end);
                let rect = layout.get(id).unwrap();
                assert!(rect.size.width < body_rect.size.width);
                if direction == Direction::Ltr {
                    assert_eq!(
                        rect.origin.x + rect.size.width,
                        body_rect.origin.x + body_rect.size.width
                    );
                } else {
                    assert_eq!(rect.origin.x, body_rect.origin.x);
                }
            }
        }
    }

    #[test]
    fn message_avatar_sits_at_the_content_baseline_with_room_for_a_footer() {
        for footer in [None, Some("Delivered")] {
            let mut message = Message::new()
                .avatar_image(Avatar::new("CN"))
                .child(View::new().class("h-20"));
            if let Some(footer) = footer {
                message = message.footer(footer);
            }
            let app = Mikui::new().child(message);
            let tree = app.tree();
            let avatar = part_ids(tree, "message-avatar").next().unwrap();
            let [portrait] = tree.get(avatar).unwrap().children[..] else {
                panic!("the portrait slot should contain only the Avatar");
            };
            let body = part_ids(tree, "message-content").next().unwrap();
            for width in [320., 840.] {
                let layout = compute_layout(tree, Size::new(width, 320.), &FixtureMeasure);
                let avatar = layout.get(avatar).unwrap();
                let body = layout.get(body).unwrap();
                let offset = if footer.is_some() { 32. } else { 0. };
                assert_eq!(avatar.size, Size::new(32., 32.));
                assert_eq!(Some(avatar), layout.get(portrait));
                assert_eq!(
                    avatar.origin.y + avatar.size.height + offset,
                    body.origin.y + body.size.height
                );
            }
        }
    }

    #[test]
    fn message_footer_keeps_status_detail_and_real_actions() {
        let retries = Rc::new(Cell::new(0));
        let seen = Rc::clone(&retries);
        let mut app = Mikui::new().child(
            MessageThread::new()
                .child(
                    Message::new()
                        .footer_content(MessageFooter::new().status("Read").detail("Yesterday")),
                )
                .child(
                    Message::new().footer_content(
                        MessageFooter::new().failure("Failed to send").action(
                            Button::new("")
                                .accessible_name("Retry")
                                .on_press(move || seen.set(seen.get() + 1)),
                        ),
                    ),
                ),
        );
        let tree = app.tree_mut();
        let failed = part_ids(tree, "message-status")
            .find(|&node| attr(tree, node, "data-variant") == Some("destructive"))
            .unwrap();
        assert!(
            matches!(&tree.get(failed).unwrap().kind, NodeKind::Text(text) if text.content == "Failed to send")
        );
        assert!(tree
            .nodes()
            .any(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == "Yesterday")));
        let retry = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::Button(_)))
            .unwrap();
        let access = tree_access_semantics(tree, retry);
        assert_eq!(access.role, AccessRole::Button);
        assert_eq!(access.name.as_deref(), Some("Retry"));
        assert!(access.focusable);
        let NodeKind::Button(retry) = &retry.kind else {
            unreachable!()
        };
        let action = retry.on_press.unwrap();
        tree.fire_action(action);
        assert_eq!(retries.get(), 1);
        let thread = part_ids(tree, "message-thread").next().unwrap();
        tree.remove_node(thread);
        tree.fire_action(action);
        assert_eq!(retries.get(), 1);
    }
}
