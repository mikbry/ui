//! Ordinary content and media elements used inside a message thread.
use super::{
    AppTree, Attachment, AttachmentOrientation, Bubble, BubbleReaction, BubbleVariant,
    ClassParseError, Image, LowerToTree, Lowered, LoweringRegistry, Media, MessageAlign, NodeId,
    ReactionSide, TextVariant,
};
use crate::components::view_input::Passive;
use mikui_runtime::view_geometry::{EdgeOverlay, ElementAttributes, FitContent, ViewGeometry};
use mikui_style::{
    element::{CornerRadius, Foreground},
    message_content::{attachment, bubble, Tone},
};

fn part(tree: &mut AppTree, node: NodeId, slot: &'static str) {
    tree.set_presentation(node, ElementAttributes(vec![("data-slot", slot.into())]));
}

fn tone(variant: BubbleVariant) -> Tone {
    match variant {
        BubbleVariant::Default => Tone::Primary,
        BubbleVariant::Secondary => Tone::Secondary,
        BubbleVariant::Muted => Tone::Muted,
        BubbleVariant::Tinted => Tone::Tinted,
        BubbleVariant::Outline => Tone::Outline,
        BubbleVariant::Ghost => Tone::Ghost,
        BubbleVariant::Destructive => Tone::Destructive,
    }
}

pub(super) fn attach_edge(
    tree: &mut AppTree,
    root: NodeId,
    side: ReactionSide,
    align: MessageAlign,
) {
    let recipe = bubble(Tone::Muted);
    tree.set_presentation(
        root,
        EdgeOverlay {
            inline_end: align == MessageAlign::End,
            block_start: side == ReactionSide::Top,
            inset: recipe.badge_inset,
            outside: recipe.badge_outside,
        },
    );
}

impl Bubble {
    /// Compose the bubble as an intrinsic-width surface inside a message.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn message(content: impl Into<String>) -> Self {
        Self {
            in_message: true,
            ..Self::new(content)
        }
    }

    /// Announce a text reaction by its accessible name.
    pub fn named_reactions(mut self, text: impl Into<String>, name: impl Into<String>) -> Self {
        self.in_message = true;
        self.reaction_label = Some(name.into());
        self.reactions(text)
    }

    pub(super) fn lower_message(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Lowered {
        let style = bubble(tone(self.variant));
        let root = tree.push_view(parent, format!("{} {}", style.root, self.class))?;
        tree.set_presentation(
            root,
            FitContent {
                max_percent: style.max_percent,
                inline_end: self.align == MessageAlign::End,
            },
        );
        tree.set_presentation(
            root,
            ElementAttributes(vec![
                ("data-slot", "bubble".into()),
                ("data-variant", self.variant.as_str().into()),
                ("data-align", self.align.as_str().into()),
            ]),
        );
        let result = (|| -> Result<(), ClassParseError> {
            let body = tree.push_view(root, style.content)?;
            part(tree, body, "bubble-content");
            tree.set_presentation(body, style.surface);
            tree.set_presentation(body, Foreground(style.ink));
            tree.set_presentation(
                body,
                ViewGeometry {
                    padding: Some(style.padding),
                    padding_inline: Some(style.inline_padding),
                    gap: Some(style.paragraph_gap),
                    ..Default::default()
                },
            );
            if let Some(mut button) = self.button.take() {
                button.lower_to_tree(tree, body, registry)?;
            } else if let Some(child) = self.child.take() {
                registry.lower_boxed(child, tree, body)?;
            } else {
                let content = std::mem::take(&mut self.content);
                for paragraph in content.split("\n\n") {
                    let text = tree.push_text(body, paragraph, TextVariant::Body, style.text)?;
                    tree.set_presentation(text, style.paragraph);
                }
            }
            if let Some((reaction, side, align)) = self.reactions.take() {
                attach_edge(tree, root, side, align);
                let badge = tree.push_view(root, style.badge)?;
                let mut attrs = vec![
                    ("data-slot", "bubble-reactions".into()),
                    ("data-side", side.as_str().into()),
                    ("data-align", align.as_str().into()),
                ];
                if let Some(label) = self.reaction_label.take() {
                    if let Some(access) = crate::headless::message::reaction_summary(&label) {
                        attrs.push(("role", "group".into()));
                        attrs.push(("aria-label", label));
                        tree.set_presentation(badge, access);
                    }
                }
                tree.set_presentation(badge, ElementAttributes(attrs));
                tree.set_presentation(badge, style.badge_surface);
                tree.set_presentation(badge, style.badge_outline);
                tree.set_presentation(
                    badge,
                    FitContent {
                        max_percent: 100,
                        inline_end: false,
                    },
                );
                match reaction {
                    BubbleReaction::Text(text) => {
                        tree.set_presentation(
                            badge,
                            ViewGeometry {
                                padding: Some(style.badge_padding),
                                padding_inline: Some(style.badge_inline_padding),
                                ..Default::default()
                            },
                        );
                        let id = tree.push_text(badge, text, TextVariant::Body, style.text)?;
                        tree.set_presentation(id, Passive);
                    }
                    BubbleReaction::Content(child) => {
                        registry.lower_boxed(child, tree, badge)?;
                    }
                }
            }
            Ok(())
        })();
        if result.is_err() {
            tree.remove_node(root);
        }
        result.map(|()| root)
    }
}

pub(super) fn fit_attachment(tree: &mut AppTree, root: NodeId) {
    tree.set_presentation(
        root,
        FitContent {
            max_percent: attachment().max_percent,
            inline_end: false,
        },
    );
}

impl Attachment {
    /// An image-only preview without an empty title or metadata column.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn preview(image: Image) -> Self {
        Self::file("")
            .orientation(AttachmentOrientation::Vertical)
            .image(image)
    }
    /// A file with optional media and independently focusable actions.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn file(title: impl Into<String>) -> Self {
        Self {
            in_message: true,
            ..Self::new(title)
        }
    }
    pub(super) fn lower_message(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Lowered {
        let style = attachment();
        let vertical = self.orientation == AttachmentOrientation::Vertical;
        let mut tree = self.retired.scope(tree);
        let class = if vertical { style.preview } else { style.row };
        let root = tree.push_view(parent, format!("{class} {}", self.class))?;
        tree.set_presentation(
            root,
            ElementAttributes(vec![
                ("data-slot", "attachment".into()),
                ("data-orientation", self.orientation.as_str().into()),
                ("data-state", self.state.as_str().into()),
                ("data-size", self.size.as_str().into()),
            ]),
        );
        fit_attachment(&mut tree, root);
        tree.set_presentation(root, style.surface);
        tree.set_presentation(
            root,
            ViewGeometry {
                gap: Some(style.gap),
                padding: Some(if vertical {
                    style.preview_padding
                } else {
                    style.padding
                }),
                ..Default::default()
            },
        );
        let result = (|| -> Result<(), ClassParseError> {
            if let Some(media) = self.media.take() {
                let id = match media {
                    Media::Image(image) => {
                        let class = format!("{} {}", style.image, image.class_name());
                        let id = image
                            .class(class)
                            .lower_to_tree(&mut tree, root, registry)?;
                        tree.set_presentation(id, CornerRadius(style.tile.radius));
                        id
                    }
                    media => {
                        let tile = tree.push_view(root, style.media)?;
                        tree.set_presentation(tile, style.tile);
                        match media {
                            Media::Icon(icon) => {
                                icon.size(style.icon_size)
                                    .lower_to_tree(&mut tree, tile, registry)?;
                            }
                            Media::Component(child) => {
                                registry.lower_boxed(child, &mut tree, tile)?;
                            }
                            Media::Image(_) => unreachable!(),
                        }
                        tile
                    }
                };
                part(&mut tree, id, "attachment-media");
            }
            if !self.title.is_empty() || self.description.is_some() {
                let body = tree.push_view(root, style.column)?;
                part(&mut tree, body, "attachment-content");
                let title = tree.push_text(
                    body,
                    std::mem::take(&mut self.title),
                    TextVariant::Body,
                    style.title,
                )?;
                part(&mut tree, title, "attachment-title");
                if let Some(text) = self.description.take() {
                    let caption =
                        tree.push_text(body, text, TextVariant::Caption, style.description)?;
                    part(&mut tree, caption, "attachment-description");
                }
            }
            if !self.actions.is_empty() {
                let actions = tree.push_view(root, style.actions)?;
                part(&mut tree, actions, "attachment-actions");
                for button in &mut self.actions {
                    button.lower_to_tree(&mut tree, actions, registry)?;
                }
            }
            Ok(())
        })();
        if result.is_err() {
            tree.remove_node(root);
        }
        result.map(|()| root)
    }
}
