use std::collections::VecDeque;

use mikui_runtime::{AppTree, ClassParseError, Direction, NodeId, NodeKind, StyleClass};

use super::{Component, LowerToTree, LoweringRegistry, Text, ToggleGroup, ToggleGroupItem, View};

/// Inset and gap defaults for a composed card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardSize {
    #[default]
    Default,
    Sm,
}

impl CardSize {
    fn spacing(self) -> u8 {
        match self {
            Self::Default => 4,
            Self::Sm => 3,
        }
    }
}

/// A card heading with an optional, independently interactive inline-end action.
pub struct CardHeader {
    title: String,
    description: String,
    action: Option<Box<dyn Component>>,
}

impl CardHeader {
    pub fn new(title: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: description.into(),
            action: None,
        }
    }

    pub fn action(mut self, action: impl Component + 'static) -> Self {
        self.action = Some(Box::new(action));
        self
    }
}

#[derive(Default)]
pub struct CardContent {
    children: Vec<Box<dyn Component>>,
    class: String,
    edge_to_edge: bool,
    flush_footer: bool,
}

impl CardContent {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    /// Extend the content to the card edges. When flush, remove the
    /// following gap before the footer.
    pub fn edge_to_edge(mut self, flush_footer: bool) -> Self {
        self.edge_to_edge = true;
        self.flush_footer = flush_footer;
        self
    }
}

#[derive(Default)]
pub struct CardFooter {
    children: Vec<Box<dyn Component>>,
    class: String,
}

impl CardFooter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }
}

enum Part {
    Header(CardHeader),
    Content(CardContent),
    Footer(CardFooter),
    Cover(Box<dyn Component>),
    Child(Box<dyn Component>),
}

/// Cross-platform `Card` container — a [`super::View`]-shaped flex container
/// with themed card chrome (fill, border, rounded corners) every backend
/// paints through its own native surface primitive. See ADR 0015 for the
/// promotion process this is the first proof of beyond `Button`.
pub struct Card {
    class: String,
    retired: mikui_runtime::tree::Retired,
    children: VecDeque<Part>,
    size: CardSize,
    spacing: Option<u8>,
    direction: Option<Direction>,
    spacing_options: Vec<u8>,
    origin: crate::origin::Origin,
}

impl Card {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            class: String::new(),
            retired: Default::default(),
            children: VecDeque::new(),
            size: CardSize::Default,
            spacing: None,
            direction: None,
            spacing_options: Vec::new(),
        }
    }

    pub fn size(mut self, size: CardSize) -> Self {
        self.size = size;
        self
    }

    /// Set the inset and section gap in 4px units.
    pub fn spacing(mut self, units: u8) -> Self {
        self.spacing = Some(units);
        self
    }

    /// Place a single-choice spacing control above the card. Values use
    /// the same 4px units as [Self::spacing].
    pub fn spacing_picker(mut self, values: impl IntoIterator<Item = u8>) -> Self {
        self.spacing_options = values.into_iter().collect();
        self
    }

    pub fn direction(mut self, direction: Direction) -> Self {
        self.direction = Some(direction);
        self
    }

    pub fn heading(mut self, header: CardHeader) -> Self {
        self.children.push_back(Part::Header(header));
        self
    }

    pub fn content(mut self, content: CardContent) -> Self {
        self.children.push_back(Part::Content(content));
        self
    }

    pub fn footer(mut self, footer: CardFooter) -> Self {
        self.children.push_back(Part::Footer(footer));
        self
    }

    /// Add full-bleed media to the beginning of the card.
    pub fn cover(mut self, cover: impl Component + 'static) -> Self {
        self.children.push_front(Part::Cover(Box::new(cover)));
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Add a standard title and description with the card's content spacing.
    pub fn header(mut self, title: impl Into<String>, description: impl Into<String>) -> Self {
        self.class.push_str(" flex flex-col gap-4 p-4");
        self.child(
            View::new()
                .class("card-header w-full flex flex-col gap-1")
                .child(
                    Text::new(title).class("card-title w-full text-base leading-snug font-medium"),
                )
                .child(
                    Text::new(description)
                        .class("card-description w-full text-sm text-muted-foreground"),
                ),
        )
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push_back(Part::Child(Box::new(child)));
        self
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }

    pub fn children_len(&self) -> usize {
        self.children.len()
    }
}

impl Default for Card {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Card {}

fn slot(tree: &mut AppTree, id: NodeId, name: &str) {
    tree.set_presentation(
        id,
        mikui_runtime::view_geometry::ElementAttributes(vec![("data-slot", name.into())]),
    );
}

impl LowerToTree for Card {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let composed = self.spacing.is_some()
            || !self.spacing_options.is_empty()
            || self.size == CardSize::Sm
            || self
                .children
                .iter()
                .any(|part| !matches!(part, Part::Child(_)));
        let spacing = self.spacing.unwrap_or_else(|| self.size.spacing());
        let selected = self
            .spacing_options
            .iter()
            .position(|&value| value == spacing)
            .unwrap_or(0);
        let spacing = self
            .spacing_options
            .get(selected)
            .copied()
            .unwrap_or(spacing);
        let parent = if self.spacing_options.is_empty() {
            parent
        } else {
            tree.push_view(
                parent,
                "card-spacing-picker flex flex-col gap-4 w-full max-w-96",
            )?
        };
        let picker = if self.spacing_options.is_empty() {
            None
        } else {
            let mut group = self.spacing_options.iter().enumerate().fold(
                ToggleGroup::single("Card spacing").class("justify-center"),
                |group, (index, &value)| {
                    group.item(
                        ToggleGroupItem::new(format!("{}px", u16::from(value) * 4))
                            .pressed(index == selected),
                    )
                },
            );
            Some(group.lower_to_tree(tree, parent, registry)?)
        };
        let has_footer = self
            .children
            .iter()
            .any(|part| matches!(part, Part::Footer(_)));
        let has_cover = matches!(self.children.front(), Some(Part::Cover(_)));
        let mut class = std::mem::take(&mut self.class);
        if composed {
            let top = if has_cover { 0 } else { spacing };
            let cover_class = if has_cover { "card-has-cover" } else { "" };
            let bottom = if has_footer { 0 } else { spacing };
            let footer_class = if has_footer { "card-has-footer" } else { "" };
            class = format!("card-composed flex flex-col gap-{spacing} pt-{top} pb-{bottom} {cover_class} {footer_class} {class}");
        }
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let id = tree.push_card_unchecked(parent, style);
        if composed {
            slot(tree, id, "card");
            tree.set_presentation(
                id,
                mikui_style::element::SectionSpacing(u32::from(spacing) * 4),
            );
        }
        if let Some(group) = picker {
            let Some(NodeKind::Custom { props, .. }) = tree.get(group).map(|node| &node.kind)
            else {
                unreachable!("spacing controls lower to a toggle group");
            };
            let mut props = props.clone();
            props["card_target"] = serde_json::json!(id);
            props["card_spacing_options"] = serde_json::json!(self.spacing_options);
            tree.set_custom_props(group, &props);
            tree.set_facts(group, &PICKER);
        }
        if let Some(direction) = self.direction {
            tree.set_direction(id, Some(direction));
        }
        let tree = &mut self.retired.scope(tree);
        let mut footer_parent = None;
        while !self.children.is_empty() {
            let next_is_footer = matches!(self.children.get(1), Some(Part::Footer(_)));
            match self.children.front_mut().expect("nonempty card parts") {
                Part::Child(child) | Part::Cover(child) => {
                    registry.lower(child.as_mut(), tree, id)?;
                }
                Part::Header(header) => {
                    let header_id =
                        tree.push_view(id, format!("card-heading flex gap-1 px-{spacing}"))?;
                    let width = if header.action.is_some() {
                        "w-0 flex-1"
                    } else {
                        "w-full"
                    };
                    let title_class = if self.size == CardSize::Sm {
                        "text-sm"
                    } else {
                        "text-base"
                    };
                    slot(tree, header_id, "card-header");
                    tree.set_presentation(header_id, mikui_style::element::SectionInset::Inline);
                    let copy =
                        View::new()
                            .class(format!("{width} flex flex-col gap-1"))
                            .child(Text::new(&header.title).class(format!(
                                "card-title {title_class} leading-snug font-medium"
                            )))
                            .child(
                                Text::new(&header.description)
                                    .class("card-description text-sm text-muted-foreground"),
                            )
                            .lower_to_tree(tree, header_id, registry)?;
                    if let Some([title, description]) =
                        tree.get(copy).map(|node| node.children.as_slice())
                    {
                        let (title, description) = (*title, *description);
                        slot(tree, title, "card-title");
                        slot(tree, description, "card-description");
                    }
                    if let Some(action) = header.action.as_mut() {
                        let action_id = tree.push_view(header_id, "card-action shrink-0")?;
                        slot(tree, action_id, "card-action");
                        registry.lower(action.as_mut(), tree, action_id)?;
                    }
                }
                Part::Content(content) => {
                    let inset = if content.edge_to_edge { 0 } else { spacing };
                    let edge = if content.edge_to_edge {
                        "card-edge"
                    } else {
                        ""
                    };
                    let class = format!(
                        "card-body flex flex-col px-{inset} {edge} {}",
                        content.class
                    );
                    // Treat flush content and its following footer as a
                    // single section, retaining the gap above the content.
                    let flush = content.flush_footer && next_is_footer;
                    let parent = if flush {
                        tree.push_view(id, "card-flush flex flex-col")?
                    } else {
                        id
                    };
                    let body = tree.push_view(parent, class)?;
                    slot(tree, body, "card-content");
                    if !content.edge_to_edge {
                        tree.set_presentation(body, mikui_style::element::SectionInset::Inline);
                    }
                    registry.lower_children(&mut content.children, tree, body)?;
                    if flush {
                        footer_parent = Some(parent);
                    }
                }
                Part::Footer(footer) => {
                    lower_footer(
                        footer,
                        footer_parent.take().unwrap_or(id),
                        spacing,
                        tree,
                        registry,
                    )?;
                }
            }
            tree.retire(
                self.children
                    .pop_front()
                    .expect("successfully lowered card part"),
            );
        }
        Ok(if picker.is_some() { parent } else { id })
    }
}

/// The picker names its card.
const PICKER: mikui_runtime::reconcile::Facts = mikui_runtime::reconcile::Facts {
    node_props: &["card_target"],
    ..mikui_runtime::reconcile::Facts::NONE
};

pub fn spacing_choice(tree: &AppTree, group: NodeId) -> Option<(NodeId, u8)> {
    let group = tree.get(group)?;
    let NodeKind::Custom { props, .. } = &group.kind else {
        return None;
    };
    let card = serde_json::from_value(props.get("card_target")?.clone()).ok()?;
    let selected = group.children.iter().position(|id| {
        matches!(
            tree.get(*id).map(|child| &child.kind),
            Some(NodeKind::Custom { props, .. }) if props["pressed"] == true
        )
    })?;
    let spacing = props["card_spacing_options"].get(selected)?.as_u64()?;
    Some((card, u8::try_from(spacing).ok()?))
}

pub(crate) fn apply_spacing_choice(tree: &mut AppTree, group: NodeId) {
    let Some((card, spacing)) = spacing_choice(tree, group) else {
        return;
    };
    tree.set_presentation(
        card,
        mikui_style::element::SectionSpacing(u32::from(spacing) * 4),
    );
    let mut pending = vec![card];
    while let Some(id) = pending.pop() {
        let Some(node) = tree.get(id) else { continue };
        let mut tokens: Vec<String> = node
            .class
            .raw()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let change = match tokens.first().map(String::as_str) {
            Some("card-composed") if tokens.len() > 5 => {
                tokens[3] = format!("gap-{spacing}");
                for (idx, prefix, suppressed) in
                    [(4, "pt", "card-has-cover"), (5, "pb", "card-has-footer")]
                {
                    if !tokens.iter().any(|token| token == suppressed) {
                        tokens[idx] = format!("{prefix}-{spacing}");
                    }
                }
                pending.extend(node.children.iter().copied());
                true
            }
            Some("card-heading") if tokens.len() > 3 => {
                tokens[3] = format!("px-{spacing}");
                true
            }
            Some("card-body")
                if tokens.len() > 3 && !tokens.iter().any(|token| token == "card-edge") =>
            {
                tokens[3] = format!("px-{spacing}");
                true
            }
            Some("card-footer") if tokens.len() > 5 => {
                tokens[5] = format!("p-{spacing}");
                true
            }
            Some("card-flush") => {
                pending.extend(node.children.iter().copied());
                false
            }
            _ => false,
        };
        if change {
            let _ = tree.set_class(id, &tokens.join(" "));
        }
    }
}

fn lower_footer(
    footer: &mut CardFooter,
    parent: NodeId,
    spacing: u8,
    tree: &mut AppTree,
    registry: &LoweringRegistry,
) -> Result<(), ClassParseError> {
    let class = format!(
        "card-footer border-t bg-muted flex items-center p-{spacing} {}",
        footer.class
    );
    let id = tree.push_view(parent, class)?;
    slot(tree, id, "card-footer");
    tree.set_presentation(id, mikui_style::element::SectionInset::All);
    registry.lower_children(&mut footer.children, tree, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Button, Mikui, Text};
    use mikui_runtime::NodeKind;

    #[test]
    fn spacing_picker_updates_composed_sections_without_replacing_inputs() {
        let mut app = Mikui::new().child(
            Card::new()
                .heading(CardHeader::new("Login", "Use your email"))
                .content(
                    CardContent::new().child(crate::components::TextField::new("editor state")),
                )
                .footer(CardFooter::new().child(Button::new("Login")))
                .spacing_picker([4, 8]),
        );
        let tree = app.tree_mut();
        let card = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::Card(_)))
            .unwrap()
            .id;
        let field = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::TextField(_)))
            .unwrap()
            .id;
        let toggle = tree
            .nodes()
            .find_map(|node| match &node.kind {
                NodeKind::Custom { props, type_name }
                    if type_name == "toggle_button" && props["label"] == "32px" =>
                {
                    Some(node.id)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(
            super::super::toggle_group::activate(tree, toggle),
            Some(None)
        );
        assert!(tree
            .get(card)
            .unwrap()
            .class
            .raw()
            .contains("gap-8 pt-8 pb-0"));
        let field = tree.get(field).unwrap();
        let body = tree.get(field.parent.unwrap()).unwrap();
        assert!(body.class.raw().contains("px-8"));
        assert!(matches!(&field.kind, NodeKind::TextField(props) if props.value == "editor state"));
        assert_eq!(
            super::super::toggle_group::activate(tree, toggle),
            Some(None)
        );
        assert!(tree
            .get(card)
            .unwrap()
            .class
            .raw()
            .contains("gap-8 pt-8 pb-0"));
    }

    #[test]
    fn card_lowers_to_a_card_node_with_its_children() {
        let app = Mikui::new().child(
            Card::new()
                .class("p-6")
                .child(Text::new("a"))
                .child(Button::new("ok")),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let card = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(card.kind, NodeKind::Card(_)));
        assert_eq!(card.class.raw(), "p-6");
        assert_eq!(card.children.len(), 2);
    }
}
