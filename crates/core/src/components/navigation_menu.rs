//! A navigation landmark with ordinary disclosure buttons and native links.
use super::{
    icon::glyph,
    overlay,
    view_input::{link_view, InlineElement, Passive},
    Component, Icon, IconLabel, LowerToTree, LoweringRegistry,
};
use crate::headless::preview::Timing;
use mikui_runtime::{
    view_geometry::{ElementAttributes, FollowChildVisibility, Frameless, ViewGeometry},
    AccessAction, AccessRole, AccessSemantics, AppTree, ClassParseError, Direction, NodeId,
    TextVariant,
};
use mikui_style::{
    element::{AnchorIntrinsicHeight, AnchorWidth, ExpandedFill, HoverFill, LineClamp, Paragraph},
    navigation_menu::{navigation_menu, NavigationRecipe},
};
use std::time::Duration;

pub use mikui_style::navigation_menu::NavigationPanel;
mod input;

/// A top-level destination or a link in an anchored group.
pub struct NavigationMenuLink {
    label: String,
    href: String,
    description: Option<String>,
    icon: Option<Icon>,
    current: bool,
    new_tab: bool,
}

impl NavigationMenuLink {
    pub fn new(label: impl Into<String>, href: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            href: href.into(),
            description: None,
            icon: None,
            current: false,
            new_tab: false,
        }
    }
    pub fn description(mut self, value: impl Into<String>) -> Self {
        self.description = Some(value.into());
        self
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }
    pub fn new_tab(mut self, new_tab: bool) -> Self {
        self.new_tab = new_tab;
        self
    }
}

/// A disclosure and its ordered destinations. Grid groups are desktop-only.
pub struct NavigationMenuGroup {
    label: String,
    links: Vec<NavigationMenuLink>,
    layout: NavigationPanel,
    disabled: bool,
}

impl NavigationMenuGroup {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            links: vec![],
            layout: NavigationPanel::List,
            disabled: false,
        }
    }
    pub fn links(mut self, links: impl IntoIterator<Item = NavigationMenuLink>) -> Self {
        self.links.extend(links);
        self
    }
    pub fn layout(mut self, layout: NavigationPanel) -> Self {
        self.layout = layout;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

enum Entry {
    Group(NavigationMenuGroup),
    Link(NavigationMenuLink),
}

pub struct NavigationMenu {
    label: String,
    entries: Vec<Entry>,
    direction: Option<Direction>,
    align_end: Option<bool>,
    open_delay: Duration,
    close_delay: Duration,
    retired: mikui_runtime::tree::Retired,
    origin: crate::origin::Origin,
}

impl NavigationMenu {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            label: label.into(),
            entries: vec![],
            direction: None,
            align_end: None,
            open_delay: Duration::from_millis(50),
            close_delay: Duration::from_millis(50),
            retired: Default::default(),
        }
    }
    pub fn group(mut self, group: NavigationMenuGroup) -> Self {
        self.entries.push(Entry::Group(group));
        self
    }
    pub fn link(mut self, link: NavigationMenuLink) -> Self {
        self.entries.push(Entry::Link(link));
        self
    }
    pub fn direction(mut self, direction: Direction) -> Self {
        self.direction = Some(direction);
        self
    }
    /// Align the panel with the right edge. The default follows reading direction.
    pub fn align_end(mut self, end: bool) -> Self {
        self.align_end = Some(end);
        self
    }
    pub fn open_delay(mut self, delay: Duration) -> Self {
        self.open_delay = delay;
        self
    }
    pub fn close_delay(mut self, delay: Duration) -> Self {
        self.close_delay = delay;
        self
    }
}

impl Component for NavigationMenu {}

fn part(tree: &mut AppTree, id: NodeId, slot: &'static str) {
    tree.set_presentation(id, ElementAttributes(vec![("data-slot", slot.into())]));
    tree.set_presentation(id, Passive);
}

fn text(
    tree: &mut AppTree,
    parent: NodeId,
    label: &str,
    class: &str,
) -> Result<NodeId, ClassParseError> {
    let id = tree.push_text(parent, label, TextVariant::Body, class)?;
    tree.set_presentation(id, Passive);
    tree.set_presentation(id, InlineElement::Span);
    Ok(id)
}

fn top_control(
    tree: &mut AppTree,
    parent: NodeId,
    style: &NavigationRecipe,
) -> Result<NodeId, ClassParseError> {
    let control = tree.push_view(parent, style.control)?;
    tree.set_presentation(
        control,
        ViewGeometry {
            height: Some(style.height),
            padding_inline: Some(style.inset),
            gap: Some(style.indicator_gap),
            ..Default::default()
        },
    );
    tree.set_presentation(control, style.trigger);
    Ok(control)
}

fn lower_link(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    style: &NavigationRecipe,
    link: NavigationMenuLink,
    top: bool,
) -> Result<NodeId, ClassParseError> {
    let described = link.description.is_some();
    let control = if top {
        top_control(tree, parent, style)?
    } else {
        let control = tree.push_view(parent, if described { style.column } else { style.row })?;
        tree.set_presentation(control, style.link);
        tree.set_presentation(
            control,
            ViewGeometry {
                padding: Some(style.link_padding),
                gap: Some(if described {
                    style.title_gap
                } else {
                    style.icon_gap
                }),
                ..Default::default()
            },
        );
        control
    };
    let mut attrs = vec![
        ("data-slot", "navigation-menu-link".into()),
        ("aria-label", link.label.clone()),
        ("role", "link".into()),
        ("tabindex", "0".into()),
    ];
    if link.current {
        attrs.push(("aria-current", "page".into()));
        let mut surface = if top { style.trigger } else { style.link };
        surface.fill = style.active;
        tree.set_presentation(control, surface);
    }
    tree.set_presentation(control, ElementAttributes(attrs));
    tree.set_presentation(control, HoverFill(style.highlight));
    link_view(tree, control, &link.label, &link.href, link.new_tab);
    if let Some(icon) = link.icon {
        let id = icon
            .size(style.icon_size)
            .lower_to_tree(tree, control, registry)?;
        part(tree, id, "navigation-menu-icon");
    }
    let title = text(
        tree,
        control,
        &link.label,
        if top {
            style.label
        } else if described {
            style.title
        } else {
            style.plain
        },
    )?;
    if let Some(description) = link.description {
        tree.set_presentation(
            title,
            Paragraph {
                line_height_em: style.title_leading,
                balance: false,
            },
        );
        let detail = text(tree, control, &description, style.description)?;
        tree.set_presentation(
            detail,
            Paragraph {
                line_height_em: style.description_leading,
                balance: false,
            },
        );
        tree.set_presentation(detail, LineClamp(style.max_lines));
        part(tree, detail, "navigation-menu-description");
    }
    Ok(control)
}

impl LowerToTree for NavigationMenu {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let style = navigation_menu(NavigationPanel::List);
        let entries = std::mem::take(&mut self.entries);
        self.retired.edit(tree, |tree| {
            let root = tree.push_view(parent, style.item)?;
            if let Some(direction) = self.direction {
                tree.set_direction(root, Some(direction));
            }
            tree.set_presentation(
                root,
                ElementAttributes(vec![
                    ("data-slot", "navigation-menu".into()),
                    ("role", "navigation".into()),
                    ("aria-label", self.label.clone()),
                ]),
            );
            tree.set_presentation(
                root,
                AccessSemantics {
                    role: AccessRole::Navigation,
                    name: Some(self.label.clone()),
                    ..Default::default()
                },
            );
            let list = tree.push_view(root, style.list)?;
            part(tree, list, "navigation-menu-list");
            let rtl = tree.direction(root) == Direction::Rtl;
            let mut items = Vec::new();
            for entry in entries {
                let group = match entry {
                    Entry::Link(link) => {
                        let wrapper = tree.push_view(list, style.item)?;
                        part(tree, wrapper, "navigation-menu-item");
                        let control = lower_link(tree, wrapper, registry, &style, link, true)?;
                        items.push(input::Item {
                            root: control,
                            control,
                            links: vec![],
                        });
                        continue;
                    }
                    Entry::Group(group) => group,
                };
                let style = navigation_menu(group.layout);
                let grid = group.layout == NavigationPanel::Grid;
                let parent = if grid {
                    let responsive = tree.push_view(list, style.item)?;
                    tree.set_presentation(responsive, FollowChildVisibility);
                    responsive
                } else {
                    list
                };
                let wrapper =
                    tree.push_view(parent, if grid { style.wide_item } else { style.item })?;
                if grid {
                    tree.set_presentation(wrapper, ViewGeometry::default());
                }
                part(tree, wrapper, "navigation-menu-item");
                let control = top_control(tree, wrapper, &style)?;
                let disabled =
                    group.disabled || group.links.is_empty() || tree.inherits_disabled(control);
                tree.set_presentation(
                    control,
                    ElementAttributes(vec![
                        ("data-slot", "navigation-menu-trigger".into()),
                        ("role", "button".into()),
                        ("tabindex", if disabled { "-1" } else { "0" }.into()),
                        ("aria-label", group.label.clone()),
                        ("aria-disabled", disabled.to_string()),
                    ]),
                );
                tree.set_presentation(
                    control,
                    AccessSemantics {
                        role: AccessRole::Button,
                        name: Some(group.label.clone()),
                        focusable: !disabled,
                        disabled,
                        actions: if disabled {
                            vec![]
                        } else {
                            vec![AccessAction::Press]
                        },
                        ..Default::default()
                    },
                );
                if !disabled {
                    tree.set_presentation(control, HoverFill(style.highlight));
                    tree.set_presentation(control, ExpandedFill(style.active));
                }
                text(
                    tree,
                    control,
                    &group.label,
                    if disabled {
                        style.disabled_label
                    } else {
                        style.label
                    },
                )?;
                let mut indicator = |edge, tip, fallback| -> Result<NodeId, ClassParseError> {
                    let part_id = tree.push_view(control, style.indicator)?;
                    part(tree, part_id, "navigation-menu-indicator");
                    tree.set_presentation(part_id, ViewGeometry::default());
                    let chevron =
                        glyph::stroked_document(24., 2., &[&[(6., edge), (12., tip), (18., edge)]]);
                    Icon::from_document(chevron, IconLabel::Decorative)
                        .fallback(fallback)
                        .size(style.indicator_size)
                        .lower_to_tree(tree, part_id, registry)?;
                    Ok(part_id)
                };
                let collapsed = indicator(9., 15., '⌄')?;
                let expanded = indicator(15., 9., '⌃')?;
                super::view::set_visible(tree, expanded, false);
                let panel = tree.push_view(wrapper, format!("hidden {}", style.panel))?;
                overlay::bind_indicators(
                    tree,
                    panel,
                    overlay::Indicators {
                        collapsed,
                        expanded,
                    },
                );
                tree.set_presentation(
                    panel,
                    ElementAttributes(vec![
                        ("data-slot", "navigation-menu-content".into()),
                        ("aria-label", group.label),
                    ]),
                );
                tree.set_presentation(panel, style.elevation);
                tree.set_presentation(panel, ViewGeometry::default());
                tree.set_presentation(panel, AnchorIntrinsicHeight);
                tree.set_presentation(panel, mikui_style::element::FitAroundAnchor);
                if let Some((min_viewport, width)) = style.wider {
                    tree.set_presentation(
                        panel,
                        AnchorWidth {
                            min_viewport,
                            width,
                        },
                    );
                }
                let viewport = tree.push_scroll_area(panel, style.viewport)?;
                tree.set_presentation(
                    viewport,
                    ElementAttributes(vec![
                        ("data-slot", "navigation-menu-viewport".into()),
                        ("tabindex", "-1".into()),
                    ]),
                );
                tree.set_presentation(viewport, Frameless);
                let body = tree.push_view(viewport, style.column)?;
                tree.set_presentation(
                    body,
                    ViewGeometry {
                        padding: Some(style.padding),
                        gap: Some(style.grid_gap),
                        ..Default::default()
                    },
                );
                let mut links = vec![];
                let mut row = body;
                for (i, link) in group.links.into_iter().enumerate() {
                    if grid && i % 2 == 0 {
                        row = tree.push_view(body, style.grid_row)?;
                        tree.set_presentation(
                            row,
                            ViewGeometry {
                                gap: Some(style.grid_gap),
                                equal_children: true,
                                ..Default::default()
                            },
                        );
                    }
                    links.push(lower_link(tree, row, registry, &style, link, false)?);
                }
                if !disabled {
                    let mut timing = Timing::new(self.open_delay, self.close_delay);
                    timing.open_on_press = true;
                    timing.pointer_only = true;
                    overlay::bind_hover_anchor(tree, control, timing);
                    overlay::bind_anchor(
                        tree,
                        wrapper,
                        control,
                        panel,
                        overlay::AnchorSpec {
                            nested: false,
                            rtl,
                            end: self.align_end.unwrap_or(rtl),
                            width: style.width,
                            height: f32::INFINITY,
                            gap: style.offset,
                            inset: style.margin,
                            radius: style.trigger.radius,
                            outputs: vec![control, collapsed, expanded],
                            focus: None,
                            placement: None,
                        },
                    );
                }
                items.push(input::Item {
                    root: wrapper,
                    control,
                    links,
                });
            }
            input::bind(tree, root, items);
            Ok(root)
        })
    }
}
