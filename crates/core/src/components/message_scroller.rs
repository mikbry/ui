//! A transcript composed of ordinary scrollable, text, menu and button elements.
mod controls;
use super::{
    hover_card::HoverCardSide,
    marker::{Marker, MarkerVariant},
    scroll_projection::{ScrollProjection, ScrollResult, ScrollWake},
    Button, ButtonIconPosition, ButtonSize, Component, DropdownMenu, HoverCard, LowerToTree,
    LoweringRegistry, MenuEntry, MenuWidth, View,
};
use crate::headless::message_scroller::{
    self, Align, History, Item, MessageScroller as Model, Position,
};
use mikui_runtime::{
    tree::Retired,
    view_geometry::{CenterInline, EdgeOverlay, ElementAttributes, Frameless, ViewGeometry},
    AppTree, ButtonVariant, ClassParseError, NodeId, TextVariant,
};
use mikui_style::message_scroller as recipe;
use std::{cell::RefCell, rc::Rc};

struct Row {
    id: String,
    label: Option<String>,
    child: Box<dyn Component>,
}
type Status = fn(bool, bool) -> &'static str;
#[derive(Clone, Copy)]
enum Footer {
    Status(Status),
    PositionTabs(Position),
    History(usize),
}
struct Header {
    links: Vec<(NodeId, NodeId)>,
    reset: Option<NodeId>,
}
enum Navigation {
    Commands,
    Outline,
}

/// Transcripts may include arbitrary component content. Anchors start a new turn.
#[derive(Default)]
pub struct MessageScroller {
    title: String,
    description: String,
    hint: Option<String>,
    position: Position,
    margin: f32,
    nav: Option<Navigation>,
    footer: Option<Footer>,
    history_hint: Option<String>,
    history_notice: Option<(String, String)>,
    end_marker: Option<String>,
    rows: Vec<Row>,
    retired: Retired,
}
impl MessageScroller {
    pub fn new(title: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: description.into(),
            ..Default::default()
        }
    }
    pub fn position(mut self, position: Position) -> Self {
        self.position = position;
        self
    }
    pub fn scroll_margin(mut self, margin: f32) -> Self {
        self.margin = margin;
        self
    }
    pub fn commands(mut self) -> Self {
        self.nav = Some(Navigation::Commands);
        self
    }
    pub fn outline(mut self) -> Self {
        self.nav = Some(Navigation::Outline);
        self
    }
    pub fn scroll_status(mut self, status: Status) -> Self {
        self.footer = Some(Footer::Status(status));
        self
    }
    /// Select a saved opening preference independently of the initial scroll offset.
    pub fn position_tabs(mut self, selection: Position) -> Self {
        self.footer = Some(Footer::PositionTabs(selection));
        self
    }
    pub fn history(mut self, initial_count: usize) -> Self {
        self.footer = Some(Footer::History(initial_count));
        self
    }
    pub fn history_hint(mut self, hint: impl Into<String>) -> Self {
        self.history_hint = Some(hint.into());
        self
    }
    pub fn history_notice(
        mut self,
        title: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        self.history_notice = Some((title.into(), description.into()));
        self
    }
    pub fn end_marker(mut self, label: impl Into<String>) -> Self {
        self.end_marker = Some(label.into());
        self
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    pub fn anchor(
        mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        child: impl Component + 'static,
    ) -> Self {
        self.rows.push(Row {
            id: id.into(),
            label: Some(label.into()),
            child: Box::new(child),
        });
        self
    }
    pub fn item(mut self, id: impl Into<String>, child: impl Component + 'static) -> Self {
        self.rows.push(Row {
            id: id.into(),
            label: None,
            child: Box::new(child),
        });
        self
    }
}
impl Component for MessageScroller {}

fn part(tree: &mut AppTree, id: NodeId, slot: &str) {
    tree.set_presentation(id, ElementAttributes(vec![("data-slot", slot.into())]));
}

fn rule(tree: &mut AppTree, parent: NodeId, height: u32) -> Result<NodeId, ClassParseError> {
    let line = tree.push_view(parent, recipe::ITEM)?;
    tree.set_presentation(
        line,
        ViewGeometry {
            height: Some(height),
            ..Default::default()
        },
    );
    Ok(line)
}

fn short_label(text: &str) -> String {
    if text.chars().count() > 42 {
        format!("{}...", text.chars().take(39).collect::<String>())
    } else {
        text.to_string()
    }
}

enum Glyph {
    Down,
    Outline,
    Reset,
}
fn glyph(glyph: Glyph) -> mikui_vector::Document {
    use mikui_vector::{
        Affine2, Bounds, Document, FillRule, Paint,
        PathCommand::{LineTo, MoveTo, QuadTo},
        Shape, Stroke, Vec2, VectorPath, ViewBox,
    };
    let p = |x, y: f32| Vec2::new(x, -y);
    let commands = match glyph {
        Glyph::Down => vec![
            MoveTo(p(12., 5.)),
            LineTo(p(12., 19.)),
            MoveTo(p(5., 12.)),
            LineTo(p(12., 19.)),
            LineTo(p(19., 12.)),
        ],
        Glyph::Reset => vec![
            MoveTo(p(21., 10.)),
            LineTo(p(18.5, 6.)),
            QuadTo {
                control: p(16., 3.),
                to: p(12., 3.),
            },
            QuadTo {
                control: p(3., 3.),
                to: p(3., 12.),
            },
            QuadTo {
                control: p(3., 21.),
                to: p(12., 21.),
            },
            QuadTo {
                control: p(19., 21.),
                to: p(21., 14.),
            },
            MoveTo(p(21., 4.)),
            LineTo(p(21., 10.)),
            LineTo(p(15., 10.)),
        ],
        Glyph::Outline => [3., 9., 15., 21.]
            .into_iter()
            .flat_map(|y| [MoveTo(p(2., y)), LineTo(p(22., y))])
            .collect(),
    };
    let path = VectorPath {
        commands,
        fill: FillRule::NonZero,
        transform: Affine2::IDENTITY,
        bounds: Bounds::new(p(0., 24.), p(24., 0.)),
    };
    Document {
        width: Some(24.),
        height: Some(24.),
        view_box: Some(ViewBox {
            min_x: 0.,
            min_y: 0.,
            width: 24.,
            height: 24.,
        }),
        shapes: vec![Shape {
            path,
            fill: None,
            fill_path: None,
            stroke: Some((Stroke::new(2.), Paint::CurrentColor { opacity: 1. })),
        }],
    }
}

impl MessageScroller {
    fn header(
        &self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
        model: &Rc<RefCell<Model>>,
        wake: &ScrollWake,
    ) -> Result<Header, ClassParseError> {
        let mut entries_by_turn = Vec::new();
        let header = tree.push_view(parent, recipe::HEADER)?;
        part(tree, header, "card-header");
        tree.set_presentation(
            header,
            ViewGeometry {
                padding: Some(recipe::PADDING),
                ..Default::default()
            },
        );
        let labels = tree.push_view(header, recipe::LABELS)?;
        tree.set_presentation(
            labels,
            ViewGeometry {
                fill: true,
                ..Default::default()
            },
        );
        let title = tree.push_text(labels, &self.title, TextVariant::Body, recipe::TITLE)?;
        part(tree, title, "card-title");
        let desc = tree.push_text(
            labels,
            &self.description,
            TextVariant::Body,
            recipe::DESCRIPTION,
        )?;
        part(tree, desc, "card-description");
        let choices = self.rows.iter().filter_map(|row| {
            let label = short_label(row.label.as_deref()?);
            let id = row.id.clone();
            let model = model.clone();
            let wake = wake.clone();
            Some((label, move || {
                model.borrow_mut().scroll_to_message(&id, Align::Start);
                wake.request();
            }))
        });
        match self.nav {
            Some(Navigation::Commands) => {
                let entries = std::iter::once(MenuEntry::label("Conversations"))
                    .chain(choices.map(|(label, jump)| MenuEntry::new(label).on_select(jump)));
                let menu = DropdownMenu::new(
                    Button::new("Jump to...")
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Default)
                        .rounded(true),
                )
                .recipe(recipe::command_menu())
                .entries(entries)
                .align_end(true)
                .width(MenuWidth::ExtraLarge);
                registry.lower_boxed(Box::new(menu), tree, header)?;
            }
            Some(Navigation::Outline) => {
                let trigger = Button::new("")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Icon)
                    .icon(ButtonIconPosition::Start, glyph(Glyph::Outline))
                    .accessible_name("Open transcript outline")
                    .on_press(|| {});
                let mut preview = HoverCard::with_trigger(trigger)
                    .side(HoverCardSide::Left)
                    .open_on_press(true);
                for (label, jump) in choices {
                    preview = preview.child(
                        View::new().class(recipe::ITEM).child(
                            Button::new(label)
                                .size(ButtonSize::Sm)
                                .full_width(true)
                                .variant(ButtonVariant::Ghost)
                                .on_press(jump),
                        ),
                    );
                }
                let preview = registry.lower_boxed(Box::new(preview), tree, header)?;
                // Collect links in document order without relying on the preview's internal wrapper depth.
                if let Some((_, panel)) = super::overlay::parts(tree, preview) {
                    collect_links(tree, panel, &mut entries_by_turn);
                }
                for &(wrapper, link) in &entries_by_turn {
                    part(tree, wrapper, "message-scroller-outline-item");
                    part(tree, link, "message-scroller-outline-link");
                }
            }
            None => {}
        }
        let line = rule(tree, parent, recipe::RULE_HEIGHT)?;
        tree.set_presentation(line, recipe::RULE);
        let reset = if matches!(self.footer, Some(Footer::History(_))) {
            Some(controls::reset_button(tree, header, registry)?)
        } else {
            None
        };
        Ok(Header {
            links: entries_by_turn,
            reset,
        })
    }
}

fn collect_links(tree: &AppTree, id: NodeId, links: &mut Vec<(NodeId, NodeId)>) {
    let Some(node) = tree.get(id) else { return };
    for &child in &node.children {
        if matches!(
            tree.get(child).map(|el| &el.kind),
            Some(mikui_runtime::NodeKind::Button(_))
        ) {
            links.push((id, child));
        } else {
            collect_links(tree, child, links);
        }
    }
}

impl LowerToTree for MessageScroller {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let root = tree.push_view(parent, recipe::COLUMN)?;
        part(tree, root, "message-scroller");
        tree.set_presentation(
            root,
            ViewGeometry {
                max_width: Some(recipe::WIDTH),
                full_width: true,
                gap: Some(recipe::HINT_GAP),
                ..Default::default()
            },
        );
        let host = tree.push_view(root, recipe::COLUMN)?;
        tree.set_presentation(
            host,
            EdgeOverlay {
                inline_end: false,
                block_start: false,
                inset: 0.,
                outside: recipe::button_offset(self.footer.map(|footer| match footer {
                    Footer::Status(_) => recipe::STATUS_HEIGHT,
                    Footer::PositionTabs(_) => recipe::TAB_HEIGHT,
                    Footer::History(_) => recipe::HISTORY_CONTROLS_HEIGHT,
                })),
            },
        );
        let card = tree.push_view(host, recipe::COLUMN)?;
        part(tree, card, "card");
        tree.set_presentation(
            card,
            ViewGeometry {
                height: Some(recipe::HEIGHT),
                clip: true,
                ..Default::default()
            },
        );
        tree.set_presentation(card, recipe::CARD);
        let mut model = Model::new(self.position);
        model.set_scroll_margin(self.margin);
        model.set_content_padding(recipe::PADDING as f32, recipe::PADDING as f32);
        let model = Rc::new(RefCell::new(model));
        let wake = ScrollWake::default();
        let controller = controls::Controller {
            model: model.clone(),
            wake: wake.clone(),
        };
        let Header { links, reset } = self.header(tree, card, registry, &model, &wake)?;
        let viewport = tree.push_scroll_area(card, recipe::VIEWPORT)?;
        tree.set_presentation(viewport, Frameless);
        tree.set_presentation(viewport, message_scroller::viewport_semantics());
        tree.set_presentation(
            viewport,
            ElementAttributes(vec![
                ("data-slot", "message-scroller-viewport".into()),
                ("tabindex", "0".into()),
                ("aria-label", message_scroller::VIEWPORT_LABEL.into()),
                ("role", "region".into()),
            ]),
        );
        let content = tree.push_view(viewport, recipe::ITEM)?;
        tree.set_presentation(
            content,
            ElementAttributes(vec![
                ("data-slot", "message-scroller-content".into()),
                ("role", "log".into()),
                ("aria-relevant", "additions".into()),
            ]),
        );
        tree.set_presentation(
            content,
            ViewGeometry {
                padding: Some(recipe::PADDING),
                gap: Some(recipe::gap(matches!(self.footer, Some(Footer::Status(_))))),
                ..Default::default()
            },
        );
        let mut items = Vec::new();
        let mut rows = Vec::new();
        for row in self.rows.drain(..) {
            let item = tree.push_view(content, recipe::ITEM)?;
            let anchor = row.label.is_some();
            tree.set_presentation(
                item,
                ElementAttributes(vec![
                    ("data-slot", "message-scroller-item".into()),
                    ("data-message-id", row.id.clone()),
                    ("data-scroll-anchor", anchor.to_string()),
                    ("data-current", "false".into()),
                ]),
            );
            registry.lower_boxed(row.child, &mut self.retired.scope(tree), item)?;
            items.push(item);
            rows.push(Item {
                id: row.id,
                anchor,
                top: 0.,
                height: 0.,
            });
        }
        if let Some(label) = self.end_marker.take() {
            let wrapper = tree.push_view(content, recipe::ITEM)?;
            part(tree, wrapper, "message-scroller-item");
            Marker::new(label)
                .inline()
                .variant(MarkerVariant::Separator)
                .lower_to_tree(tree, wrapper, registry)?;
        }
        let mut outputs = items.clone();
        outputs.extend(links.iter().flat_map(|&(wrapper, link)| [wrapper, link]));
        let status = if let Some(Footer::Status(format)) = self.footer {
            let line = rule(tree, card, recipe::RULE_HEIGHT)?;
            tree.set_presentation(line, recipe::RULE);
            let footer = tree.push_view(card, recipe::ITEM)?;
            tree.set_presentation(
                footer,
                ViewGeometry {
                    padding: Some(recipe::PADDING),
                    ..Default::default()
                },
            );
            let text = tree.push_text(
                footer,
                format(false, false),
                TextVariant::Body,
                recipe::FOOTER,
            )?;
            tree.set_presentation(
                text,
                ElementAttributes(vec![
                    ("data-slot", "message-scroller-status".into()),
                    ("role", "status".into()),
                ]),
            );
            tree.set_presentation(
                text,
                message_scroller::status_semantics(format(false, false)),
            );
            outputs.push(text);
            Some((text, format))
        } else if let Some(footer_type) = self.footer {
            let line = rule(tree, card, recipe::RULE_HEIGHT)?;
            tree.set_presentation(line, recipe::RULE);
            // Anchor feedback to the measured footer, including a wrapped hint.
            let feedback_host =
                if matches!(footer_type, Footer::History(_)) && self.history_notice.is_some() {
                    tree.push_view(card, recipe::ITEM)?
                } else {
                    card
                };
            let footer = tree.push_view(feedback_host, recipe::HISTORY_FOOTER)?;
            tree.set_presentation(
                footer,
                ViewGeometry {
                    padding: Some(recipe::PADDING),
                    ..Default::default()
                },
            );
            if let Footer::History(initial) = footer_type {
                let notice = self
                    .history_notice
                    .take()
                    .map(|(title, description)| {
                        controls::notice(tree, feedback_host, title, description)
                    })
                    .transpose()?;
                controls::HistoryControls {
                    history: History::new(items.len(), initial),
                    reset: reset.expect("history includes reset"),
                    notice,
                    hint: self.history_hint.take(),
                }
                .mount(tree, root, footer, &items, controller, registry)?;
            } else if let Footer::PositionTabs(selection) = footer_type {
                controller.model.borrow_mut().set_opening_choice(selection);
                controls::position_tabs(tree, footer, controller)?;
            }
            None
        } else {
            rule(tree, card, recipe::PADDING)?;
            None
        };
        let button = Button::new("")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::IconSm)
            .rounded(true)
            .icon(ButtonIconPosition::Start, glyph(Glyph::Down))
            .accessible_name("Scroll to end")
            .on_press({
                let model = model.clone();
                let wake = wake.clone();
                move || {
                    model.borrow_mut().scroll_to_end();
                    wake.request();
                }
            })
            .lower_to_tree(tree, host, registry)?;
        part(tree, button, "message-scroller-button");
        tree.set_presentation(button, CenterInline);
        outputs.push(button);
        if let Some(hint) = self.hint.take() {
            tree.push_text(root, hint, TextVariant::Body, recipe::HINT)?;
        }
        let nodes = items.clone();
        let rows = RefCell::new(rows);
        tree.set_binding(
            root,
            ScrollProjection {
                viewport,
                content,
                items,
                wake,
                outputs,
                apply: Rc::new(move |tree, sample| {
                    let mut rows = rows.borrow_mut();
                    for (row, (top, height)) in rows.iter_mut().zip(sample.bounds) {
                        row.top = top;
                        row.height = height;
                    }
                    let mut model = model.borrow_mut();
                    let start = nodes
                        .iter()
                        .take_while(|&&id| tree.get(id).is_some_and(|node| node.resolved.hidden))
                        .count();
                    let target = model.observe_with_width(
                        sample.offset,
                        sample.viewport,
                        sample.extent,
                        sample.width,
                        &rows[start..],
                    );
                    let (up, down) = model.scrollable();
                    let mut changed = false;
                    if let Some((id, format)) = status {
                        let text = format(up, down);
                        if tree.set_text(id, text) {
                            tree.set_presentation(id, message_scroller::status_semantics(text));
                            changed = true;
                        }
                    }
                    for (i, (&node, row)) in nodes
                        .iter()
                        .zip(rows.iter())
                        .filter(|(_, r)| r.anchor)
                        .enumerate()
                    {
                        let current = Some(row.id.as_str()) == model.current_anchor_id();
                        changed |= flag(tree, node, "data-current", current);
                        if let Some(&(wrapper, link)) = links.get(i) {
                            if flag(tree, link, "aria-current", current) {
                                tree.set_presentation(wrapper, recipe::outline_surface(current));
                                changed = true;
                            }
                        }
                    }
                    if flag(tree, button, "data-active", down) {
                        super::view::set_visible(tree, button, down);
                        tree.set_button_state(button, "", !down);
                        changed = true;
                    }
                    ScrollResult { target, changed }
                }),
            },
        );
        Ok(root)
    }
}

fn flag(tree: &mut AppTree, id: NodeId, key: &'static str, value: bool) -> bool {
    let Some(attrs) = tree.presentation::<ElementAttributes>(id) else {
        return false;
    };
    let text = if value { "true" } else { "false" };
    if attrs.0.iter().any(|(k, v)| *k == key && v == text) {
        return false;
    }
    let mut attrs = attrs.clone();
    attrs.0.retain(|(k, _)| *k != key);
    attrs.0.push((key, text.into()));
    tree.set_presentation(id, attrs);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{scroll_projection::ScrollSample, Mikui, Text};
    #[test]
    fn current_turn_and_outline_follow_measurements_without_replacing_nodes() {
        let mut app = Mikui::new().child(
            MessageScroller::new("Thread", "")
                .outline()
                .anchor("first", "First", Text::new("First"))
                .anchor("last", "Last", Text::new("Last")),
        );
        let tree = app.tree_mut();
        let projection = tree
            .nodes()
            .find_map(|node| tree.binding::<ScrollProjection>(node.id))
            .unwrap()
            .clone();
        let links = projection
            .outputs
            .iter()
            .copied()
            .filter(|&id| {
                tree.presentation::<ElementAttributes>(id).is_some_and(|a| {
                    a.0.iter()
                        .any(|(_, v)| v == "message-scroller-outline-link")
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(links.len(), 2);
        for (index, offset) in [300., 0.].into_iter().enumerate() {
            let result = projection.observe(
                tree,
                ScrollSample {
                    width: 320.,
                    offset,
                    viewport: 200.,
                    extent: 500.,
                    bounds: vec![(20., 230.), (250., 230.)],
                },
            );
            assert!(result.changed);
            for (i, &id) in links.iter().enumerate() {
                assert!(tree
                    .presentation::<ElementAttributes>(id)
                    .unwrap()
                    .0
                    .iter()
                    .any(|(key, value)| *key == "aria-current"
                        && value == if i == index { "false" } else { "true" }));
            }
        }
    }
}
