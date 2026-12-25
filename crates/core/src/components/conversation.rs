//! Static conversation presentation. All content is plain text or existing
//! components. Callers own the data, transfer state and action handlers.
//!
//! ```
//! use mikui_core::components::*;
//! let thread = MessageGroup::new()
//!     .child(Marker::new("Today").variant(MarkerVariant::Separator))
//!     .child(Message::new().header("Sam").child(Bubble::new("Ready?")))
//!     .child(Message::new().align(MessageAlign::End)
//!         .child(Attachment::new("notes.txt").description("2 KB")));
//! let app = Mikui::new().child(ScrollArea::new().child(thread));
//! ```

use super::{Button, Component, Icon, Image, ImageFit, LowerToTree, LoweringRegistry};
use mikui_runtime::conversation::ConversationSlot as Slot;
pub use mikui_runtime::conversation::{
    AttachmentOrientation, AttachmentSize, AttachmentState, BubbleVariant, MarkerVariant,
    MessageAlign, ReactionSide,
};
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, ButtonVariant, ClassParseError, NodeId, StyleClass, TextVariant};

type Lowered = Result<NodeId, ClassParseError>;

mod content;

fn style(slot: Slot, classes: &str) -> StyleClass {
    StyleClass::from_str(classes).with_conversation(slot)
}

fn view(tree: &mut AppTree, parent: NodeId, slot: Slot, classes: &str) -> NodeId {
    tree.push_view_unchecked(parent, style(slot, classes))
}

/// Tag an already lowered node with a conversation slot, keeping its classes.
fn slot_node(tree: &mut AppTree, id: NodeId, slot: Slot) {
    let node = tree.get_mut(id).unwrap();
    node.class = std::mem::take(&mut node.class).with_conversation(slot);
}

fn text(tree: &mut AppTree, parent: NodeId, slot: Slot, value: String, classes: &str) {
    let variant = match slot {
        Slot::MessageHeader | Slot::MessageFooter | Slot::AttachmentDescription => {
            TextVariant::Caption
        }
        _ => TextVariant::Body,
    };
    tree.push_text_unchecked(parent, value, variant, style(slot, classes));
}

// Keep ordinary Button ownership, including disabled behavior and removal
// of the registered callback when any enclosing subtree is retired.
fn control(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    slot: Slot,
    mut button: Button,
) -> Lowered {
    if button.on_press_handler().is_none() && !button.has_href() {
        button = button.disabled(true);
    }
    let id = button.lower_to_tree(tree, parent, registry)?;
    let node = tree.get_mut(id).unwrap();
    node.class = std::mem::take(&mut node.class).with_conversation(slot);
    Ok(id)
}

fn children(
    tree: &mut AppTree,
    root: NodeId,
    parent: NodeId,
    registry: &LoweringRegistry,
    items: &mut Vec<Box<dyn Component>>,
) -> Lowered {
    if let Err(err) = registry.lower_children(items, tree, parent) {
        tree.remove_node(root);
        return Err(err);
    }
    Ok(root)
}

macro_rules! container {
    ($name:ident, $classes:literal) => {
        pub struct $name {
            class: String,
            children: Vec<Box<dyn Component>>,
            retired: Retired,
            origin: crate::origin::Origin,
        }
        impl Default for $name {
            #[cfg_attr(debug_assertions, track_caller)]
            fn default() -> Self {
                Self {
                    class: Default::default(),
                    children: Default::default(),
                    retired: Default::default(),
                    origin: crate::origin::Origin::caller(),
                }
            }
        }
        impl $name {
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
        }
        impl Component for $name {}
        impl LowerToTree for $name {
            fn lower_to_tree(
                &mut self,
                tree: &mut AppTree,
                parent: NodeId,
                registry: &LoweringRegistry,
            ) -> Lowered {
                let _origin = self.origin.enter();
                let root = view(
                    tree,
                    parent,
                    Slot::$name,
                    &format!("{} {}", $classes, self.class),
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
    };
}

container!(BubbleGroup, "flex flex-col gap-2");
container!(AttachmentGroup, "flex gap-3 py-1");

mod message;
pub use message::{Message, MessageFooter, MessageGroup, MessageThread};

/// A chat bubble with text or composed content and an optional reaction.
pub struct Bubble {
    content: String,
    child: Option<Box<dyn Component>>,
    button: Option<Button>,
    variant: BubbleVariant,
    align: MessageAlign,
    reactions: Option<(BubbleReaction, ReactionSide, MessageAlign)>,
    class: String,
    rhea: bool,
    in_message: bool,
    reaction_label: Option<String>,
    origin: crate::origin::Origin,
}

impl Default for Bubble {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            content: Default::default(),
            child: Default::default(),
            button: Default::default(),
            variant: Default::default(),
            align: Default::default(),
            reactions: Default::default(),
            class: Default::default(),
            rhea: Default::default(),
            in_message: Default::default(),
            reaction_label: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

enum BubbleReaction {
    Text(String),
    Content(Box<dyn Component>),
}

impl Bubble {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            ..Self::default()
        }
    }
    /// Use the Rhea bubble recipe.
    pub fn rhea(mut self) -> Self {
        self.rhea = true;
        self
    }
    /// Replace the plain message with rich text or arbitrary components.
    pub fn content(mut self, child: impl Component + 'static) -> Self {
        self.child = Some(Box::new(child));
        self.button = None;
        self
    }
    /// Make the entire message an ordinary, actionable button.
    pub fn content_button(mut self, button: Button) -> Self {
        self.button = Some(button);
        self.child = None;
        self
    }
    pub fn variant(mut self, variant: BubbleVariant) -> Self {
        self.variant = variant;
        self
    }
    pub fn align(mut self, align: MessageAlign) -> Self {
        self.align = align;
        self
    }
    pub fn reactions(self, text: impl Into<String>) -> Self {
        self.reactions_at(text, ReactionSide::Bottom, MessageAlign::End)
    }
    pub fn reactions_at(
        mut self,
        text: impl Into<String>,
        side: ReactionSide,
        align: MessageAlign,
    ) -> Self {
        self.reactions = Some((BubbleReaction::Text(text.into()), side, align));
        self
    }
    /// Anchor an interactive reaction, such as a button or a popover.
    pub fn reaction_content(
        mut self,
        component: impl Component + 'static,
        side: ReactionSide,
        align: MessageAlign,
    ) -> Self {
        self.reactions = Some((BubbleReaction::Content(Box::new(component)), side, align));
        self
    }
    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for Bubble {}
impl LowerToTree for Bubble {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Lowered {
        let _origin = self.origin.enter();
        if self.in_message {
            return self.lower_message(tree, parent, registry);
        }
        let recipe = if self.rhea { "bubble-rhea" } else { "" };
        let root = view(
            tree,
            parent,
            Slot::Bubble(self.variant, self.align),
            &format!("flex flex-col gap-1 {recipe} {}", self.class),
        );
        if self.rhea {
            if let Some((_, side, align)) = &self.reactions {
                content::attach_edge(tree, root, *side, *align);
            }
        }
        let result = self.lower_contents(tree, root, registry);
        if result.is_err() {
            tree.remove_node(root);
        }
        result.map(|()| root)
    }
}

impl Bubble {
    fn lower_contents(
        &mut self,
        tree: &mut AppTree,
        root: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<(), ClassParseError> {
        let slot = Slot::BubbleContent(self.variant);
        let classes = if self.variant == BubbleVariant::Ghost {
            "text-sm leading-relaxed"
        } else if self.rhea {
            "text-sm leading-relaxed px-3 py-2 bubble-rhea-content"
        } else {
            "text-sm leading-relaxed px-3 py-2"
        };
        if let Some(button) = self.button.take() {
            let class = format!("{} {classes} bubble-content-button", button.class_name());
            let id = control(tree, root, registry, slot, button.class(class))?;
            if self.variant == BubbleVariant::Tinted {
                tree.set_presentation(
                    id,
                    mikui_style::element::HoverFill(
                        mikui_style::message_content::TINTED_HOVER_FILL,
                    ),
                );
            }
        } else if let Some(child) = self.child.take() {
            let body = view(tree, root, slot, &format!("flex flex-col {classes}"));
            registry.lower_boxed(child, tree, body)?;
        } else {
            text(tree, root, slot, std::mem::take(&mut self.content), classes);
        }
        if let Some((reaction, side, align)) = self.reactions.take() {
            let slot = Slot::BubbleReactions(side, align);
            match reaction {
                BubbleReaction::Text(label) => text(tree, root, slot, label, "text-sm px-2"),
                BubbleReaction::Content(component) => {
                    let badge = view(tree, root, slot, "flex flex-col bubble-reaction-content");
                    registry.lower_boxed(component, tree, badge)?;
                }
            }
        }
        Ok(())
    }
}

// Keep the original marker projection for callers in existing conversations.
pub use super::marker::Marker;

pub(super) fn lower_legacy_marker(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    variant: MarkerVariant,
    icon: Option<Icon>,
    content: String,
    class: &str,
) -> Lowered {
    let center = variant == MarkerVariant::Separator;
    let justify = if center { "justify-center" } else { "" };
    let root = view(
        tree,
        parent,
        Slot::Marker(variant),
        &format!("flex items-center gap-2 {justify} {class}"),
    );
    if let Some(mut icon) = icon {
        let class = format!("text-muted-foreground {}", icon.class_name());
        icon = icon.class(class);
        let id = icon.lower_to_tree(tree, root, registry)?;
        slot_node(tree, id, Slot::MarkerIcon);
    }
    text(
        tree,
        root,
        Slot::MarkerContent,
        content,
        if center {
            "text-center text-sm text-muted-foreground"
        } else {
            "text-sm text-muted-foreground"
        },
    );
    Ok(root)
}

enum Media {
    Icon(Icon),
    Image(Image),
    Component(Box<dyn Component>),
}

/// Caller-supplied file metadata. State is purely presentational. A trigger
/// and any secondary actions are separate sibling controls.
pub struct Attachment {
    title: String,
    in_message: bool,
    description: Option<String>,
    state: AttachmentState,
    orientation: AttachmentOrientation,
    size: AttachmentSize,
    media: Option<Media>,
    trigger: Option<Button>,
    actions: Vec<Button>,
    class: String,
    retired: Retired,
    origin: crate::origin::Origin,
}

impl Default for Attachment {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            title: Default::default(),
            in_message: Default::default(),
            description: Default::default(),
            state: Default::default(),
            orientation: Default::default(),
            size: Default::default(),
            media: Default::default(),
            trigger: Default::default(),
            actions: Default::default(),
            class: Default::default(),
            retired: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl Attachment {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }
    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }
    pub fn state(mut self, state: AttachmentState) -> Self {
        self.state = state;
        self
    }
    pub fn orientation(mut self, orientation: AttachmentOrientation) -> Self {
        self.orientation = orientation;
        self
    }
    pub fn size(mut self, size: AttachmentSize) -> Self {
        self.size = size;
        self
    }
    /// Show `icon` as the attachment's media, replacing any image.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.media = Some(Media::Icon(icon));
        self
    }
    pub fn image(mut self, image: Image) -> Self {
        self.media = Some(Media::Image(image.fit(ImageFit::Cover)));
        self
    }
    /// Show a component such as a Spinner in the media tile.
    pub fn media(mut self, media: impl Component + 'static) -> Self {
        self.media = Some(Media::Component(Box::new(media)));
        self
    }
    /// The primary control covers the file on DOM. Omit an unnamed control.
    pub fn trigger(mut self, button: Button) -> Self {
        self.trigger = button.has_name().then_some(button);
        self
    }
    /// Add a separately focusable secondary control in declaration order.
    pub fn action(mut self, button: Button) -> Self {
        if button.has_name() {
            self.actions.push(button);
        }
        self
    }
    /// Convenience trigger named "Open" followed by the full file title.
    pub fn on_open(self, handler: impl Fn() + 'static) -> Self {
        let label = format!("Open {}", self.title);
        self.trigger(
            Button::new(label)
                .variant(ButtonVariant::Ghost)
                .on_press(handler),
        )
    }
    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for Attachment {}
impl LowerToTree for Attachment {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Lowered {
        let _origin = self.origin.enter();
        // Preserve the full-card trigger hit area, independent secondary actions,
        // and transfer/size variants through the existing attachment projection.
        if self.in_message
            && self.trigger.is_none()
            && self.state == AttachmentState::Done
            && self.size == AttachmentSize::Default
        {
            return self.lower_message(tree, parent, registry);
        }
        // Vertical attachments use a grid for the DOM preview and actions.
        // flex-col alone selects a column on native without forcing display:flex.
        let direction = match self.orientation {
            AttachmentOrientation::Vertical => "flex-col",
            AttachmentOrientation::Horizontal => "flex items-center",
        };
        let spacing = match self.size {
            AttachmentSize::Default => "gap-2 p-2",
            AttachmentSize::Sm => "gap-2 px-2 py-1",
            AttachmentSize::Xs => "gap-1 p-1",
        };
        let root = view(
            tree,
            parent,
            Slot::Attachment(self.state, self.size, self.orientation),
            &format!("{direction} {spacing} {}", self.class),
        );
        if self.in_message {
            content::fit_attachment(tree, root);
        }
        let result = self.lower_parts(tree, root, registry);
        if result.is_err() {
            tree.remove_node(root);
        }
        result.map(|()| root)
    }
}

impl Attachment {
    fn lower_parts(
        &mut self,
        tree: &mut AppTree,
        root: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<(), ClassParseError> {
        if let Some(media) = self.media.take() {
            match media {
                Media::Icon(mut icon) => {
                    // The tile keeps its size, background and error tint; the
                    // icon is its centred child, sized by `Icon::size`.
                    let tile = view(tree, root, Slot::AttachmentMedia { image: false }, "");
                    icon.lower_to_tree(tree, tile, registry)?;
                }
                Media::Image(mut image) => {
                    let id = image.lower_to_tree(tree, root, registry)?;
                    slot_node(tree, id, Slot::AttachmentMedia { image: true });
                }
                Media::Component(component) => {
                    let tile = view(tree, root, Slot::AttachmentMedia { image: false }, "");
                    registry.lower_boxed(component, &mut self.retired.scope(tree), tile)?;
                }
            }
        }
        if !self.in_message || !self.title.is_empty() || self.description.is_some() {
            let body = view(tree, root, Slot::AttachmentContent, "flex flex-1 flex-col");
            text(
                tree,
                body,
                Slot::AttachmentTitle,
                std::mem::take(&mut self.title),
                if self.size == AttachmentSize::Default {
                    "font-medium text-sm leading-tight"
                } else {
                    "font-medium text-xs leading-tight"
                },
            );
            if let Some(description) = self.description.take() {
                text(
                    tree,
                    body,
                    Slot::AttachmentDescription,
                    description,
                    "text-xs text-muted-foreground",
                );
            }
        }
        if let Some(trigger) = self.trigger.take() {
            // The whole card answers the pointer, its actions included.
            if !trigger.is_disabled() {
                tree.set_presentation(
                    root,
                    mikui_style::element::HoverFill(mikui_style::message_content::CARD_HOVER_FILL),
                );
            }
            control(tree, root, registry, Slot::AttachmentTrigger, trigger)?;
        }
        if !self.actions.is_empty() {
            let actions = view(tree, root, Slot::AttachmentActions, "flex flex-wrap gap-1");
            for action in std::mem::take(&mut self.actions) {
                control(tree, actions, registry, Slot::AttachmentAction, action)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{IconLabel, IconStatus, Mikui, ScrollArea};
    use mikui_runtime::{
        access_semantics,
        interact::{press, Selector},
        NodeKind,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::{Rc, Weak},
    };

    #[test]
    fn defaults_are_inert_and_keep_literal_text_and_slot_identity() {
        let mut app =
            Mikui::new().child(
                ScrollArea::new().child(
                    MessageGroup::new()
                        .child(
                            Marker::new("Today")
                                .icon(Icon::status(IconStatus::Neutral, IconLabel::Decorative)),
                        )
                        .child(Message::new().child(
                            BubbleGroup::new().child(Bubble::new("**<b>**").reactions("+1")),
                        ))
                        .child(AttachmentGroup::new().child(Attachment::new("Report"))),
                ),
            );
        let tree = app.tree_mut();
        let slots: Vec<_> = tree
            .nodes()
            .filter_map(|n| n.class.conversation())
            .collect();
        assert_eq!(
            slots,
            [
                Slot::MessageGroup,
                Slot::Marker(MarkerVariant::Default),
                Slot::MarkerIcon,
                Slot::MarkerContent,
                Slot::Message(MessageAlign::Start),
                Slot::MessageContent(MessageAlign::Start),
                Slot::BubbleGroup,
                Slot::Bubble(BubbleVariant::Default, MessageAlign::Start),
                Slot::BubbleContent(BubbleVariant::Default),
                Slot::BubbleReactions(ReactionSide::Bottom, MessageAlign::End),
                Slot::AttachmentGroup,
                Slot::Attachment(
                    AttachmentState::Done,
                    AttachmentSize::Default,
                    AttachmentOrientation::Horizontal
                ),
                Slot::AttachmentContent,
                Slot::AttachmentTitle
            ]
        );
        assert!(tree.nodes().all(|n| n.resolved.unknown_count == 0));
        assert!(tree.actions().is_empty());
        let names: Vec<_> = tree
            .nodes()
            .filter_map(|n| access_semantics(n).name)
            .collect();
        assert_eq!(names, ["Today", "**<b>**", "+1", "Report"]);
        let id = tree
            .nodes()
            .find(|n| n.class.conversation() == Some(Slot::AttachmentTitle))
            .unwrap()
            .id;
        assert!(tree.set_class(id, "font-bold").unwrap());
        assert_eq!(
            tree.get(id).unwrap().class.conversation(),
            Some(Slot::AttachmentTitle)
        );
    }

    fn file_image() -> mikui_runtime::IconImage {
        mikui_runtime::IconImage::Document(
            crate::components::icon::fixture::check_document().into(),
        )
    }

    fn icon_slots(app: &Mikui) -> Vec<(Slot, bool)> {
        app.tree()
            .nodes()
            .filter(|n| matches!(n.kind, NodeKind::Icon(_)))
            .map(|n| {
                let slot = n.class.conversation().or_else(|| {
                    app.tree()
                        .get(n.parent.unwrap())
                        .and_then(|p| p.class.conversation())
                });
                (slot.unwrap(), n.parent.is_some())
            })
            .collect()
    }

    #[test]
    fn acceptance_2_a_marker_and_an_attachment_lower_their_icon_to_an_icon_element() {
        let app = Mikui::new().child(
            MessageGroup::new()
                .child(
                    Marker::new("Today").icon(Icon::status(IconStatus::Ok, IconLabel::Decorative)),
                )
                .child(AttachmentGroup::new().child(Attachment::new("Report").icon(
                    Icon::from_document(
                        crate::components::icon::fixture::check_document(),
                        IconLabel::Named("File".into()),
                    ),
                ))),
        );
        assert_eq!(
            icon_slots(&app),
            [
                (Slot::MarkerIcon, true),
                (Slot::AttachmentMedia { image: false }, true)
            ]
        );
        let tree = app.tree();
        let marker = tree
            .nodes()
            .find(|n| matches!(n.class.conversation(), Some(Slot::Marker(_))))
            .unwrap();
        // The icon comes before the label, inside the marker.
        assert!(matches!(
            tree.get(marker.children[0]).unwrap().kind,
            NodeKind::Icon(_)
        ));
        assert!(matches!(
            tree.get(marker.children[1]).unwrap().kind,
            NodeKind::Text(_)
        ));
        let attachment = tree
            .nodes()
            .find(|n| matches!(n.class.conversation(), Some(Slot::Attachment(..))))
            .unwrap();
        // The media is a tile carrying the slot, with the icon as its child.
        let tile = tree.get(attachment.children[0]).unwrap();
        assert_eq!(
            tile.class.conversation(),
            Some(Slot::AttachmentMedia { image: false })
        );
        assert!(matches!(tile.kind, NodeKind::View(_)));
        assert!(matches!(
            &tree.get(tile.children[0]).unwrap().kind,
            NodeKind::Icon(i) if i.image == file_image()
        ));
        let names: Vec<_> = tree
            .nodes()
            .filter_map(|n| access_semantics(n).name)
            .collect();
        assert!(names.contains(&"File".to_string()));
    }

    #[test]
    fn unnamed_controls_are_omitted_and_missing_handlers_cannot_receive_focus() {
        let app = Mikui::new().child(
            Attachment::new("notes")
                .trigger(Button::new(" ").on_press(|| panic!()))
                .action(Button::new("").on_press(|| panic!()))
                .action(Button::new("Save")),
        );
        assert!(app.tree().actions().is_empty());
        let buttons: Vec<_> = app
            .tree()
            .nodes()
            .filter(|n| matches!(n.kind, NodeKind::Button(_)))
            .collect();
        assert_eq!(buttons.len(), 1);
        let semantics = access_semantics(buttons[0]);
        assert!(semantics.disabled && !semantics.focusable);
    }

    #[test]
    fn attachment_composes_media_and_retains_native_link_and_named_action() {
        let app = Mikui::new().child(
            Attachment::new("notes")
                .media(crate::components::Spinner::new())
                .trigger(Button::new("Open notes").link_in_new_tab("/notes"))
                .action(
                    Button::new("")
                        .accessible_name("Remove notes")
                        .on_press(|| {}),
                ),
        );
        let tree = app.tree();
        let by_slot = |slot| {
            tree.nodes()
                .find(|node| node.class.conversation() == Some(slot))
                .unwrap()
        };
        let trigger = by_slot(Slot::AttachmentTrigger);
        let semantics = access_semantics(trigger);
        assert!(semantics.focusable && !semantics.disabled);
        let NodeKind::Button(props) = &trigger.kind else {
            panic!("attachment trigger should lower to a Button");
        };
        assert_eq!(
            props.details.as_ref().unwrap().href.as_deref(),
            Some("/notes")
        );
        assert!(props.details.as_ref().unwrap().link_new_tab);
        assert!(props.on_press.is_none());
        let action = access_semantics(by_slot(Slot::AttachmentAction));
        assert_eq!(action.name.as_deref(), Some("Remove notes"));
        assert!(action.focusable);
        let media = by_slot(Slot::AttachmentMedia { image: false });
        assert!(!media.children.is_empty());
    }

    #[test]
    fn controls_are_independent_and_retired_even_after_slot_reuse() {
        let count = Rc::new(Cell::new(0));
        let opened = count.clone();
        let saved = count.clone();
        let mut app = Mikui::new().child(
            Message::new().child(
                Attachment::new("notes")
                    .on_open(move || opened.set(opened.get() + 1))
                    .action(Button::new("Save").on_press(move || saved.set(saved.get() + 10)))
                    .action(Button::new("Retry").disabled(true).on_press(|| panic!())),
            ),
        );
        let registry = app.registry().clone();
        let tree = app.tree_mut();
        let root = tree.root();
        let parent = tree.get(root).unwrap().children[0];
        let actions: Vec<_> = tree
            .nodes()
            .filter_map(|n| match &n.kind {
                NodeKind::Button(b) => b.on_press,
                _ => None,
            })
            .collect();
        assert_eq!(actions.len(), 3);
        press(tree, Selector::Label("Open notes")).unwrap();
        assert_eq!(count.get(), 1);
        press(tree, Selector::Label("Save")).unwrap();
        assert_eq!(count.get(), 11);
        assert!(press(tree, Selector::Label("Retry")).is_err());
        tree.remove_node(parent).unwrap();
        Attachment::new("new")
            .on_open(|| panic!())
            .lower_to_tree(tree, root, &registry)
            .unwrap();
        for action in actions {
            assert!(!tree.actions().contains(action));
            assert!(!tree.actions().fire(action).is_dirty());
        }
        assert_eq!(Rc::strong_count(&count), 1);
    }

    // A destructor can inspect the same retained tree that was being lowered.
    struct ReadOnDrop {
        app: Weak<RefCell<Mikui>>,
        reads: Rc<Cell<usize>>,
    }

    impl Drop for ReadOnDrop {
        fn drop(&mut self) {
            let app = self.app.upgrade().unwrap();
            if app.try_borrow().is_ok() {
                self.reads.set(self.reads.get() + 1);
            }
        }
    }

    // Intentionally unregistered, so lowering stops with this capture intact.
    impl Component for ReadOnDrop {}

    fn failing_thread(app: Weak<RefCell<Mikui>>, reads: Rc<Cell<usize>>) -> MessageGroup {
        let capture = || ReadOnDrop {
            app: app.clone(),
            reads: reads.clone(),
        };
        let file = || {
            let held = capture();
            Attachment::new("notes").on_open(move || {
                let _ = &held;
            })
        };
        MessageGroup::new()
            .child(Message::new().child(file()).child(capture()).child(file()))
            .child(file())
    }

    #[test]
    fn nested_failure_rolls_back_before_releasing_actions_and_unvisited_children() {
        let app = Rc::new(RefCell::new(
            Mikui::new().child(Button::new("Outside").on_press(|| {})),
        ));
        let reads = Rc::new(Cell::new(0));
        let mut thread = failing_thread(Rc::downgrade(&app), reads.clone());
        {
            let mut app = app.borrow_mut();
            let registry = app.registry().clone();
            let tree = app.tree_mut();
            assert!(thread.lower_to_tree(tree, tree.root(), &registry).is_err());
            assert_eq!(tree.nodes().count(), 2);
            press(tree, Selector::Label("Outside")).unwrap();
            assert_eq!(reads.get(), 0);
        }
        drop(thread);
        assert_eq!(reads.get(), 4);
    }

    #[test]
    fn failed_windowed_conversation_row_keeps_previous_window_and_retires_captures() {
        use std::num::NonZeroU32;

        let app = Rc::new(RefCell::new(Mikui::new()));
        let weak = Rc::downgrade(&app);
        let reads = Rc::new(Cell::new(0));
        let row_reads = reads.clone();
        let area = ScrollArea::windowed(2, NonZeroU32::new(48).unwrap(), move |index| {
            if index == 0 {
                MessageGroup::new().child(Attachment::new("kept").on_open(|| {}))
            } else {
                failing_thread(weak.clone(), row_reads.clone())
            }
        });
        *app.borrow_mut() = Mikui::new().child(area);
        Retired::with_borrow(&app, |app, retired| {
            let mut tree = retired.scope(app.tree_mut());
            let area = tree.get(tree.root()).unwrap().children[0];
            tree.sync_windowed_rows(area, 0..1).unwrap();
            let mounted = tree.mounted_windowed_rows(area).to_vec();
            let count = tree.nodes().count();
            assert!(tree.sync_windowed_rows(area, 1..2).is_err());
            assert_eq!(tree.mounted_windowed_rows(area), mounted);
            assert_eq!(tree.nodes().count(), count);
            press(&tree, Selector::Label("Open kept")).unwrap();
            assert_eq!(reads.get(), 0);
        });
        assert_eq!(reads.get(), 4);
    }
}
