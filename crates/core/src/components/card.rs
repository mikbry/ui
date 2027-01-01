use std::collections::VecDeque;

use mikui_runtime::{
    view_geometry::JustifyEnd, AppTree, ClassParseError, Direction, NodeId, NodeKind, StyleClass,
};

use super::{Component, LowerToTree, LoweringRegistry, Text, ToggleGroup, ToggleGroupItem, View};

/// Holds the place of a default the caller replaces: the picker rewrites
/// the library's classes by position.
const SLOT: &str = "flex";

const HEADER_PADDING: &str = "p-4";

/// Whether `class` has a padding utility of one of these kinds.
fn pads(class: &str, prefixes: &[&str]) -> bool {
    class.split_whitespace().any(|token| {
        prefixes.iter().any(|prefix| {
            token
                .strip_prefix(prefix)
                .is_some_and(|units| units.parse::<u32>().is_ok())
        })
    })
}

/// Whether the caller says anything about this padding, under any variant.
fn names(class: &str, prefixes: &[&str]) -> bool {
    class.split_whitespace().any(|token| {
        let utility = token.rsplit(':').next().unwrap_or(token);
        let utility = utility.trim_start_matches('!');
        prefixes.iter().any(|prefix| utility.starts_with(prefix))
    })
}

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

    /// Add utility classes. `p-*` or `px-*` replaces the default inline inset.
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

    /// Add utility classes. `p-*` replaces the default inset, and `bg-*` the
    /// default fill.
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
    /// What the caller gave [Self::class], without [Self::header]'s own.
    caller_class: String,
    has_header: bool,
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
            caller_class: String::new(),
            has_header: false,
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

    /// Add utility classes. A padding utility replaces the card's default for
    /// the sides it names. The top below a cover and the bottom above a
    /// footer stay flush.
    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self.caller_class = self.class.clone();
        self.has_header = false;
        self
    }

    /// Add a standard title and description with the card's content spacing.
    pub fn header(mut self, title: impl Into<String>, description: impl Into<String>) -> Self {
        self.class.push_str(" flex flex-col gap-4 ");
        self.class.push_str(HEADER_PADDING);
        self.has_header = true;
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
        let caller = self.caller_class.as_str();
        // Only the picker needs it: the stylesheet and the class give every other
        // card its padding, and an application's own rule must win over those.
        let picked = picker.is_some();
        let block_inset = mikui_style::element::SectionBlockInset {
            top: picked && !has_cover && !names(caller, &["p-", "py-", "pt-"]),
            bottom: picked && !has_footer && !names(caller, &["p-", "py-", "pb-"]),
        };
        if self.has_header && pads(caller, &["p-"]) {
            if let Some(at) = class.rfind(HEADER_PADDING) {
                class.replace_range(at..at + HEADER_PADDING.len(), "");
            }
        }
        if composed {
            let top = if has_cover {
                "pt-0".into()
            } else if pads(caller, &["p-", "py-", "pt-"]) {
                SLOT.into()
            } else {
                format!("pt-{spacing}")
            };
            let cover_class = if has_cover { "card-has-cover" } else { "" };
            let bottom = if has_footer {
                "pb-0".into()
            } else if pads(caller, &["p-", "py-", "pb-"]) {
                SLOT.into()
            } else {
                format!("pb-{spacing}")
            };
            let footer_class = if has_footer { "card-has-footer" } else { "" };
            // The flush sides also win over the caller's own `pt-` and `pb-`.
            let own = class
                .split_whitespace()
                .filter(|token| {
                    !(has_cover && pads(token, &["pt-"]) || has_footer && pads(token, &["pb-"]))
                })
                .collect::<Vec<_>>()
                .join(" ");
            // The reference's text size for the card's plain texts. It goes after
            // the tokens the picker rewrites by place, and is left out for a
            // caller's size: CSS would order the two by stylesheet.
            let sized = StyleClass::from_str(caller).parse()?.text_size.is_some();
            let text = if sized { "" } else { "text-sm" };
            class = format!("card-composed flex flex-col gap-{spacing} {top} {bottom} {cover_class} {footer_class} {text} {own}");
        }
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let id = tree.push_card_unchecked(parent, style);
        if composed {
            let size = match self.size {
                CardSize::Default => "default",
                CardSize::Sm => "sm",
            };
            tree.set_presentation(
                id,
                mikui_runtime::view_geometry::ElementAttributes(vec![
                    ("data-slot", "card".into()),
                    ("data-size", size.into()),
                ]),
            );
            tree.set_presentation(id, block_inset);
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
            // `w-fit`, as the DOM's group is: at the start, not across the column.
            tree.set_presentation(group, mikui_runtime::view_geometry::ContentWidth);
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
                    // `items-start` comes last: the picker rewrites the padding by place.
                    let header_id = tree.push_view(
                        id,
                        format!("card-heading flex gap-1 px-{spacing} items-start"),
                    )?;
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
                    // The reference's action also spans the description's row,
                    // whose gap stays when that row is empty.
                    let row = if header.action.is_some() && header.description.is_empty() {
                        " pb-1"
                    } else {
                        ""
                    };
                    let mut copy =
                        View::new()
                            .class(format!("{width} flex flex-col gap-1{row}"))
                            .child(Text::new(&header.title).class(format!(
                                "card-title {title_class} leading-snug font-medium"
                            )));
                    if !header.description.is_empty() {
                        copy = copy.child(
                            Text::new(&header.description)
                                .class("card-description text-sm text-muted-foreground"),
                        );
                    }
                    let copy = copy.lower_to_tree(tree, header_id, registry)?;
                    let lines = tree.get(copy).map(|node| node.children.clone());
                    for (line, name) in lines
                        .into_iter()
                        .flatten()
                        .zip(["card-title", "card-description"])
                    {
                        slot(tree, line, name);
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
                    let own_inline = pads(&content.class, &["p-", "px-"]);
                    let inline = if own_inline {
                        SLOT.into()
                    } else {
                        format!("px-{inset}")
                    };
                    let class =
                        format!("card-body flex flex-col {inline} {edge} {}", content.class);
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
                    if !content.edge_to_edge && !own_inline {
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
                    if tokens[idx] != SLOT && !tokens.iter().any(|token| token == suppressed) {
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
                if tokens.len() > 3
                    && tokens[3] != SLOT
                    && !tokens.iter().any(|token| token == "card-edge") =>
            {
                tokens[3] = format!("px-{spacing}");
                true
            }
            Some("card-footer") if tokens.len() > 5 && tokens[5] != SLOT => {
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
    let own_padding = pads(&footer.class, &["p-"]);
    let padding = if own_padding {
        SLOT.into()
    } else {
        format!("p-{spacing}")
    };
    let own_fill = footer
        .class
        .split_whitespace()
        .any(|c| c.starts_with("bg-"));
    let fill = if own_fill { SLOT } else { "bg-muted/50" };
    let class = format!(
        "card-footer border-t {fill} flex items-center {padding} {}",
        footer.class
    );
    let id = tree.push_view(parent, class)?;
    slot(tree, id, "card-footer");
    if !own_padding {
        tree.set_presentation(id, mikui_style::element::SectionInset::All);
    }
    // The style has no `justify-end`, so the layout is told.
    if footer.class.split_whitespace().any(|c| c == "justify-end") {
        tree.set_presentation(id, JustifyEnd);
    }
    registry.lower_children(&mut footer.children, tree, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Button, Mikui, Text};
    use crate::layout::Direction;
    use mikui_runtime::style::{Leading, TextSize};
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

    /// The one node in the slot `name`.
    fn part(tree: &AppTree, name: &str) -> NodeId {
        tree.nodes()
            .find(|node| {
                tree.presentation::<mikui_runtime::view_geometry::ElementAttributes>(node.id)
                    .is_some_and(|attributes| attributes.0.iter().any(|(_, value)| value == name))
            })
            .expect("a card part")
            .id
    }

    /// Inline, top and bottom padding in units, as the classes resolve.
    fn sides(tree: &AppTree, name: &str) -> [u32; 3] {
        let style = tree.get(part(tree, name)).unwrap().class.parse().unwrap();
        let all = style.padding.unwrap_or(0);
        let block = style.padding_y.unwrap_or(all);
        [
            style.padding_x.unwrap_or(all),
            style.padding_top.unwrap_or(block),
            style.padding_bottom.unwrap_or(block),
        ]
    }

    /// A card with a header and content, and a footer if `footer` has classes.
    fn composed(card: &str, content: &str, footer: Option<&str>) -> Card {
        let composed = Card::new()
            .class(card)
            .heading(CardHeader::new("Title", "Description"))
            .content(CardContent::new().class(content));
        match footer {
            Some(class) => composed.footer(CardFooter::new().class(class)),
            None => composed,
        }
    }

    #[test]
    fn a_title_alone_beside_an_action_keeps_the_descriptions_row_gap() {
        for size in [CardSize::Default, CardSize::Sm] {
            for (action, description) in [(false, ""), (false, "b"), (true, ""), (true, "b")] {
                let mut header = CardHeader::new("a", description);
                if action {
                    header = header.action(Text::new("act"));
                }
                let app = Mikui::new().child(Card::new().size(size).heading(header));
                let tree = app.tree();
                let title = tree.get(part(tree, "card-title")).unwrap();
                let copy = tree.get(title.parent.unwrap()).unwrap();
                let style = copy.class.parse().unwrap();
                let expected = (action && description.is_empty()).then_some(1);
                assert_eq!(style.padding_bottom, expected, "{action} {description:?}");
            }
        }
    }

    #[test]
    fn a_callers_padding_replaces_the_default_for_the_sides_it_names() {
        for (class, expected) in [
            ("", [0, 4, 4]),
            ("p-0", [0, 0, 0]),
            ("p-6", [6, 6, 6]),
            ("px-2", [2, 4, 4]),
            ("py-2", [0, 2, 2]),
            ("pt-2", [0, 2, 4]),
            ("pb-2", [0, 4, 2]),
            ("md:p-0", [0, 4, 4]),
        ] {
            let app = Mikui::new().child(composed(class, "", None));
            assert_eq!(sides(app.tree(), "card"), expected, "card {class}");
        }
        for (class, expected, inset) in [
            ("", [4, 0, 0], true),
            ("p-0", [0, 0, 0], false),
            ("px-2", [2, 0, 0], false),
            ("py-2", [4, 2, 2], true),
        ] {
            let app = Mikui::new().child(composed("", class, None));
            let tree = app.tree();
            assert_eq!(sides(tree, "card-content"), expected, "content {class}");
            let body = part(tree, "card-content");
            let kept = tree.presentation::<mikui_style::element::SectionInset>(body);
            assert_eq!(kept.is_some(), inset, "content {class}");
        }
        for (class, expected, inset) in [("", [4, 4, 4], true), ("p-0", [0, 0, 0], false)] {
            let app = Mikui::new().child(composed("", "", Some(class)));
            let tree = app.tree();
            assert_eq!(sides(tree, "card-footer"), expected, "footer {class}");
            let footer = part(tree, "card-footer");
            let kept = tree.presentation::<mikui_style::element::SectionInset>(footer);
            assert_eq!(kept.is_some(), inset, "footer {class}");
        }
    }

    #[test]
    fn the_sides_at_a_cover_and_a_footer_stay_flush() {
        for class in ["p-6", "py-6", "pb-6"] {
            let app = Mikui::new().child(composed(class, "", Some("")));
            assert_eq!(sides(app.tree(), "card")[2], 0, "footer {class}");
        }
        for class in ["p-6", "py-6", "pt-6"] {
            let app = Mikui::new().child(composed(class, "", None).cover(Text::new("cover")));
            assert_eq!(sides(app.tree(), "card")[1], 0, "cover {class}");
        }
    }

    #[test]
    fn the_headers_own_padding_is_not_the_callers() {
        let lower = |card: Card| {
            let app = Mikui::new().child(card);
            sides(app.tree(), "card")
        };
        let small = || Card::new().size(CardSize::Sm);
        assert_eq!(lower(small().header("a", "b")), [4, 3, 3]);
        assert_eq!(lower(small().class("p-0").header("a", "b")), [0, 0, 0]);
        // A plain card has no slot to look it up by.
        let app = Mikui::new().child(Card::new().class("p-6").header("a", "b"));
        let card = app.tree().get(app.tree().root()).unwrap().children[0];
        let style = app.tree().get(card).unwrap().class.parse().unwrap();
        assert_eq!(style.padding, Some(6));
        // A later class replaces the header's with the rest.
        assert_eq!(lower(small().header("a", "b").class("w-full")), [0, 3, 3]);
    }

    #[test]
    fn the_spacing_picker_keeps_the_callers_padding() {
        let flush = CardContent::new().class("p-0").edge_to_edge(true);
        for content in [CardContent::new().class("p-0"), flush] {
            let mut app = Mikui::new().child(
                Card::new()
                    .class("p-2")
                    .content(content)
                    .footer(CardFooter::new().class("p-1"))
                    .spacing_picker([4, 8]),
            );
            let tree = app.tree_mut();
            for label in ["32px", "16px"] {
                let toggle = tree
                    .nodes()
                    .find_map(|node| match &node.kind {
                        NodeKind::Custom { props, .. } if props["label"] == label => Some(node.id),
                        _ => None,
                    })
                    .unwrap();
                super::super::toggle_group::activate(tree, toggle).unwrap();
                assert_eq!(sides(tree, "card"), [2, 2, 0], "{label}");
                assert_eq!(sides(tree, "card-content"), [0, 0, 0], "{label}");
                assert_eq!(sides(tree, "card-footer"), [1, 1, 1], "{label}");
            }
        }
    }

    use mikui_layout::{compute_layout, LeafMeasure, Measured, Size};
    use mikui_runtime::{ButtonVariant, ResolvedStyle, TextVariant};

    struct Measure;
    impl LeafMeasure for Measure {
        fn measure_text(
            &self,
            _: &str,
            _: TextVariant,
            _: &ResolvedStyle,
            _: Option<f32>,
        ) -> Measured {
            Measured::new(0., 0.)
        }
        fn measure_button(
            &self,
            _: &str,
            _: ButtonVariant,
            _: &ResolvedStyle,
            _: Option<f32>,
        ) -> Measured {
            Measured::new(0., 0.)
        }
        fn measure_text_field(
            &self,
            _: &str,
            _: &str,
            _: &ResolvedStyle,
            _: Option<f32>,
        ) -> Measured {
            Measured::new(0., 0.)
        }
    }

    #[test]
    fn a_card_without_padding_has_the_size_of_its_content() {
        let app = Mikui::new().child(
            View::new().class("flex items-start").child(
                Card::new()
                    .class("p-0")
                    .content(
                        CardContent::new()
                            .class("p-0")
                            .child(View::new().class("w-40 h-20")),
                    )
                    .footer(CardFooter::new().child(View::new().class("h-10"))),
            ),
        );
        let tree = app.tree();
        let layout = compute_layout(tree, Size::new(400., 400.), &Measure);
        let rect = |name| layout.get(part(tree, name)).unwrap();
        let (card, body, footer) = (rect("card"), rect("card-content"), rect("card-footer"));
        assert_eq!(body.origin, card.origin);
        assert_eq!([card.size.width, body.size.width], [160., 160.]);
        // The gap above the footer, then its border and inset.
        assert_eq!(footer.size.height, 1. + 16. + 40. + 16.);
        assert_eq!(card.size.height, 80. + 16. + footer.size.height);
    }

    /// The text size and line of the plain or titled text `content`.
    fn typed(app: &Mikui, content: &str) -> (Option<TextSize>, Option<Leading>) {
        let node = app
            .tree()
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == content))
            .unwrap();
        (node.resolved.text_size, node.resolved.leading_variant())
    }

    fn texts(card: Card) -> Mikui {
        Mikui::new().child(
            card.heading(CardHeader::new("Title", "About").action(Text::new("action")))
                .content(
                    CardContent::new()
                        .child(Text::new("plain"))
                        .child(Text::new("own").class("text-xs")),
                ),
        )
    }

    #[test]
    fn a_composed_card_gives_its_plain_texts_the_small_size() {
        // `text-sm` carries its paired line of 20 px.
        let small = (Some(TextSize::Sm), None);
        for (card, title) in [
            (Card::new(), TextSize::Base),
            (Card::new().size(CardSize::Sm), TextSize::Sm),
        ] {
            let app = texts(card);
            assert_eq!(typed(&app, "plain"), small);
            assert_eq!(typed(&app, "action"), small);
            assert_eq!(typed(&app, "own").0, Some(TextSize::Xs));
            assert_eq!(typed(&app, "Title").0, Some(title));
        }
    }

    #[test]
    fn a_callers_text_size_replaces_the_cards() {
        for (class, expected, small) in [
            ("text-lg", TextSize::Lg, false),
            ("text-xs p-2", TextSize::Xs, false),
            ("text-center", TextSize::Sm, true),
            ("md:text-lg", TextSize::Sm, true),
        ] {
            let app = texts(Card::new().class(class));
            assert_eq!(typed(&app, "plain").0, Some(expected), "{class}");
            let card = app.tree().get(part(app.tree(), "card")).unwrap();
            // The DOM orders the two by its stylesheet, so only one is named.
            let named = card.class.raw().split_whitespace().any(|t| t == "text-sm");
            assert_eq!(named, small, "{class}");
        }
    }

    #[test]
    fn the_spacing_picker_keeps_the_text_size() {
        let mut app = texts(Card::new().spacing_picker([4, 8]));
        let tree = app.tree_mut();
        let card = part(tree, "card");
        let toggle = tree
            .nodes()
            .find(|node| {
                matches!(&node.kind, NodeKind::Custom { props, .. } if props["label"] == "32px")
            })
            .unwrap()
            .id;
        assert_eq!(
            super::super::toggle_group::activate(tree, toggle),
            Some(None)
        );
        let raw = tree.get(card).unwrap().class.raw().to_string();
        let tokens: Vec<_> = raw.split_whitespace().collect();
        assert_eq!(tokens[3..6], ["gap-8", "pt-8", "pb-8"], "{raw}");
        assert!(tokens.contains(&"text-sm"), "{raw}");
        assert_eq!(typed(&app, "plain").0, Some(TextSize::Sm));
    }

    #[test]
    fn a_bare_card_passes_no_text_size_on() {
        let app = Mikui::new().child(Card::new().child(Text::new("plain")));
        assert_eq!(typed(&app, "plain"), (None, None));
    }

    #[test]
    fn a_callers_background_replaces_the_footers_fill() {
        for (class, fills) in [
            ("", vec!["bg-muted/50"]),
            ("border-t bg-card", vec!["bg-card"]),
        ] {
            let app = Mikui::new().child(composed("", "", Some(class)));
            let tree = app.tree();
            let raw = tree.get(part(tree, "card-footer")).unwrap().class.raw();
            let found: Vec<_> = raw
                .split_whitespace()
                .filter(|token| token.starts_with("bg-"))
                .collect();
            assert_eq!(found, fills, "{class}");
        }
    }

    #[test]
    fn a_footers_justify_end_puts_its_children_at_the_end() {
        for (class, expected) in [("", 0.), ("justify-end", 40.)] {
            let app = Mikui::new().child(
                Card::new().class("p-0 w-40").footer(
                    CardFooter::new()
                        .class(format!("p-0 {class}"))
                        .child(View::new().class("w-30 h-10")),
                ),
            );
            let tree = app.tree();
            let layout = compute_layout(tree, Size::new(400., 400.), &Measure);
            let footer = part(tree, "card-footer");
            let child = tree.get(footer).unwrap().children[0];
            let at = |id| layout.get(id).unwrap().origin.x;
            assert_eq!(at(child) - at(footer), expected, "{class}");
        }
    }

    /// Lines of 20 px and custom leaves of 40 x 36 px.
    struct Sized;
    impl LeafMeasure for Sized {
        fn measure_text(
            &self,
            _: &str,
            _: TextVariant,
            _: &ResolvedStyle,
            _: Option<f32>,
        ) -> Measured {
            Measured::new(100., 20.)
        }
        fn measure_button(
            &self,
            _: &str,
            _: ButtonVariant,
            _: &ResolvedStyle,
            _: Option<f32>,
        ) -> Measured {
            Measured::new(0., 0.)
        }
        fn measure_text_field(
            &self,
            _: &str,
            _: &str,
            _: &ResolvedStyle,
            _: Option<f32>,
        ) -> Measured {
            Measured::new(0., 0.)
        }
        fn measure_custom(
            &self,
            _: &str,
            _: &serde_json::Value,
            _: &ResolvedStyle,
            _: Option<f32>,
        ) -> Measured {
            Measured::new(40., 36.)
        }
        // The toggle group holds its items; the items are leaves.
        fn custom_container_insets(
            &self,
            node: &mikui_runtime::Node,
        ) -> Option<mikui_layout::Insets> {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "toggle_group")
                .then(Default::default)
        }
    }

    #[test]
    fn a_card_headers_action_is_as_high_as_its_content() {
        for direction in [Direction::Ltr, Direction::Rtl] {
            let app = Mikui::new().child(Card::new().direction(direction).heading(
                CardHeader::new("Title", "Description").action(View::new().class("w-10 h-5")),
            ));
            let tree = app.tree();
            let layout = compute_layout(tree, Size::new(400., 400.), &Sized);
            let rect = |name| layout.get(part(tree, name)).unwrap();
            let (header, action) = (rect("card-header"), rect("card-action"));
            assert_eq!(header.size.height, 20. + 4. + 20.);
            assert_eq!(action.size.height, 20., "{direction:?}");
            assert_eq!(action.origin.y, header.origin.y);
        }
    }

    #[test]
    fn a_cards_spacing_picker_stands_at_the_start() {
        for direction in [Direction::Ltr, Direction::Rtl] {
            let app = Mikui::new().child(
                View::new()
                    .direction(direction)
                    .child(Card::new().spacing_picker([4, 8])),
            );
            let tree = app.tree();
            let layout = compute_layout(tree, Size::new(384., 400.), &Sized);
            let group = tree
                .nodes()
                .find(|node| {
                    matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "toggle_group")
                })
                .unwrap();
            let rect = layout.get(group.id).unwrap();
            let start = match direction {
                Direction::Ltr => 0.,
                Direction::Rtl => 384. - 80.,
            };
            assert_eq!(
                [rect.origin.x, rect.size.width],
                [start, 80.],
                "{direction:?}"
            );
            // The two items fill the group, in whichever order.
            let mut items: Vec<_> = group
                .children
                .iter()
                .map(|&id| layout.get(id).unwrap().origin.x)
                .collect();
            items.sort_by(f32::total_cmp);
            assert_eq!(items, [start, start + 40.], "{direction:?}");
        }
    }
}
