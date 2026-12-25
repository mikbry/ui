//! An edge-mounted floating surface built from ordinary elements.
use super::{overlay, Button, Component, LowerToTree, LoweringRegistry, ScrollArea, View};
pub use crate::headless::surface::{Edge, SnapPoint};
use mikui_runtime::{
    view_geometry::{
        CornerPinned, ElementAttributes, FillFrom, Frameless, ShownAt, ShrinkToFit, Spacing,
        SpacingAt, ViewGeometry,
    },
    AppTree, ClassParseError, NodeId, TextVariant,
};
use mikui_style::drawer::{drawer, DrawerRecipe};

pub struct Drawer {
    trigger: Button,
    recipe: DrawerRecipe,
    title: String,
    description: String,
    edge: Edge,
    wide: Option<Edge>,
    handle: bool,
    mobile_handle: bool,
    modal: bool,
    outside: bool,
    stops: Vec<SnapPoint>,
    children: Vec<Box<dyn Component>>,
    footer: Vec<(Box<dyn Component>, bool)>,
    placeholder: bool,
    ratio: Option<f32>,
    /// In another drawer's footer, where its trigger takes the width.
    in_footer: bool,
    origin: crate::origin::Origin,
}

fn actionable(button: Button) -> Button {
    if button.on_press_handler().is_none() {
        button.on_press(|| {})
    } else {
        button
    }
}

impl Drawer {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(trigger: Button, title: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            trigger: actionable(trigger),
            recipe: drawer(),
            title: title.into(),
            description: String::new(),
            edge: Edge::Bottom,
            wide: None,
            handle: false,
            mobile_handle: false,
            modal: true,
            outside: true,
            stops: vec![],
            children: vec![],
            footer: vec![],
            placeholder: false,
            ratio: None,
            in_footer: false,
        }
    }
    pub fn recipe(mut self, recipe: DrawerRecipe) -> Self {
        self.recipe = recipe;
        self
    }
    pub fn description(mut self, value: impl Into<String>) -> Self {
        self.description = value.into();
        self
    }
    pub fn side(mut self, edge: Edge) -> Self {
        self.edge = edge;
        self
    }
    /// At the large-screen breakpoint the surface can move to another
    /// edge or become a centered, non-swipeable dialog.
    pub fn wide_side(mut self, edge: Edge) -> Self {
        self.wide = Some(edge);
        self
    }
    pub fn swipe_handle(mut self, show: bool) -> Self {
        self.handle = show;
        self
    }
    pub fn mobile_swipe_handle(mut self, show: bool) -> Self {
        self.mobile_handle = show;
        self
    }
    pub fn modal(mut self, modal: bool) -> Self {
        self.modal = modal;
        self
    }
    pub fn dismiss_outside(mut self, dismiss: bool) -> Self {
        self.outside = dismiss;
        self
    }
    pub fn snap_points(mut self, points: impl IntoIterator<Item = SnapPoint>) -> Self {
        self.stops = points.into_iter().collect();
        self
    }
    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }
    pub fn footer(mut self, child: impl Component + 'static) -> Self {
        self.footer.push((Box::new(child), false));
        self
    }
    pub fn close(mut self, button: Button) -> Self {
        self.footer.push((Box::new(actionable(button)), true));
        self
    }
    /// Include the muted empty body used when no content has been supplied.
    pub fn placeholder(mut self) -> Self {
        self.placeholder = true;
        self
    }
    /// The placeholder, on the top or bottom edge, in this shape rather than
    /// at the recipe's height.
    pub fn placeholder_ratio(mut self, width: u16, height: u16) -> Self {
        self.placeholder = true;
        self.ratio = Some(f32::from(width) / f32::from(height.max(1)));
        self
    }
}
impl Component for Drawer {}
impl LowerToTree for Drawer {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let style = self.recipe;
        // In a footer the trigger is as wide as the buttons beside it.
        let class: Vec<_> = style
            .root
            .split_whitespace()
            .filter(|class| !self.in_footer || *class != "items-center")
            .collect();
        let root = tree.push_view(parent, class.join(" "))?;
        tree.set_presentation(
            root,
            ElementAttributes(vec![("data-slot", "drawer".into())]),
        );
        let result = self.lower_parts(tree, root, registry);
        if result.is_err() {
            tree.remove_node(root);
        }
        result.map(|()| root)
    }
}
impl Drawer {
    fn lower_parts(
        &mut self,
        tree: &mut AppTree,
        root: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<(), ClassParseError> {
        let style = self.recipe;
        self.trigger.set_rounded(style.round_controls);
        let trigger = self.trigger.lower_to_tree(tree, root, registry)?;
        if self.in_footer {
            tree.set_presentation(
                trigger,
                ViewGeometry {
                    full_width: true,
                    ..Default::default()
                },
            );
        }
        tree.set_presentation(
            trigger,
            ElementAttributes(vec![
                ("data-slot", "drawer-trigger".into()),
                ("aria-haspopup", "dialog".into()),
            ]),
        );
        let panel = tree.push_view(root, format!("hidden {}", style.panel))?;
        let space = style.spacing;
        // The breakpoint from which `wide` takes over.
        let from = style.geometry.breakpoint;
        let wide = self.wide.unwrap_or(self.edge);
        let side = |edge| matches!(edge, Edge::Left | Edge::Right);
        let narrow_center = self.edge == Edge::Center;
        let center = wide == Edge::Center;
        // Spacing on an edge below the breakpoint and from it, or of a centered
        // panel on either side of it.
        let spacing = |narrow: SpacingAt, edge: SpacingAt, centered: SpacingAt| Spacing {
            from,
            narrow: if narrow_center { centered } else { narrow },
            wide: if center { centered } else { edge },
        };
        let at = |inline, top, bottom, gap| SpacingAt {
            inline,
            top,
            bottom,
            gap,
            ..Default::default()
        };
        let (pad, frame) = (space.padding, style.frame.border);
        let border = at(frame, frame, frame, 0.);
        tree.set_presentation(
            panel,
            spacing(
                border,
                border,
                at(
                    space.center_padding,
                    space.center_padding,
                    space.center_padding,
                    space.center_gap,
                ),
            ),
        );
        tree.set_presentation(panel, style.frame);
        tree.set_presentation(
            panel,
            ElementAttributes(vec![
                (
                    "data-snaps",
                    if self.stops.is_empty() {
                        "false"
                    } else {
                        "true"
                    }
                    .into(),
                ),
                ("data-slot", "drawer-content".into()),
                ("role", "dialog".into()),
                ("aria-label", self.title.clone()),
                ("aria-modal", self.modal.to_string()),
                ("tabindex", "-1".into()),
            ]),
        );
        if self.handle || self.mobile_handle {
            let row = tree.push_view(
                panel,
                if self.handle {
                    style.handle_row
                } else {
                    style.mobile_handle_row
                },
            )?;
            let mut attributes = vec![
                ("data-overlay-swipe-handle", "".into()),
                ("aria-hidden", "true".into()),
                ("data-slot", "drawer-handle".into()),
            ];
            if !self.handle {
                attributes.push(("data-narrow-only", "".into()));
                let shown = ShownAt {
                    from,
                    narrow: true,
                    wide: false,
                };
                tree.set_presentation(row, shown);
            }
            tree.set_presentation(row, ElementAttributes(attributes));
            tree.set_presentation(
                row,
                ViewGeometry {
                    full_width: true,
                    height: Some(space.handle_row),
                    ..Default::default()
                },
            );
            // The bar lies at the row's far end.
            let above = space.handle_row.saturating_sub(style.handle_size.1) as f32;
            let row_space = at(0., above, 0., 0.);
            tree.set_presentation(row, spacing(row_space, row_space, row_space));
            let handle = tree.push_view(row, style.handle)?;
            tree.set_presentation(
                handle,
                ViewGeometry {
                    full_width: true,
                    max_width: Some(style.handle_size.0),
                    height: Some(style.handle_size.1),
                    ..Default::default()
                },
            );
            tree.set_presentation(handle, style.handle_surface);
        }
        let header = tree.push_view(panel, style.header)?;
        tree.set_presentation(
            header,
            ElementAttributes(vec![("data-slot", "drawer-header".into())]),
        );
        let narrow_header = SpacingAt {
            center_text: !side(self.edge),
            ..at(pad, pad, 0., space.title_gap)
        };
        // Center the title's taller box on the centered panel's line.
        let lift = (space.title_line - space.center_title_line) / 2.;
        // A header on the top or bottom edge is centered at any width.
        tree.set_presentation(
            header,
            spacing(
                narrow_header,
                SpacingAt {
                    center_text: !side(wide),
                    ..at(pad, pad, 0., space.wide_title_gap)
                },
                at(0., -lift, 0., space.wide_title_gap - lift),
            ),
        );
        let title = tree.push_text(header, &self.title, TextVariant::Body, style.title)?;
        tree.set_presentation(
            title,
            ElementAttributes(vec![
                ("data-slot", "drawer-title".into()),
                ("role", "heading".into()),
                ("aria-level", "2".into()),
            ]),
        );
        if !self.description.is_empty() {
            let description = tree.push_text(
                header,
                &self.description,
                TextVariant::Body,
                style.description,
            )?;
            tree.set_presentation(
                description,
                ElementAttributes(vec![("data-slot", "drawer-description".into())]),
            );
            // A centered panel sets it as a dialog does, without balancing.
            if !center {
                tree.set_presentation(description, mikui_style::element::BalancedText::ALWAYS);
            } else if !narrow_center {
                let below = mikui_style::element::BalancedText {
                    below_px: Some(from),
                };
                tree.set_presentation(description, below);
            }
        }
        let body_space = at(pad, pad, pad, pad);
        let body_spacing = spacing(body_space, body_space, at(0., 0., 0., pad));
        if self.children.is_empty() {
            let body = tree.push_view(panel, style.body)?;
            tree.set_presentation(body, body_spacing);
            tree.set_presentation(body, ShrinkToFit);
            tree.set_presentation(
                body,
                ElementAttributes(vec![("data-slot", "drawer-body".into())]),
            );
            if self.placeholder {
                // A side panel's placeholder fills it, as one with snap points
                // fills what its stop leaves. Elsewhere it has its own height,
                // less what a short window takes: the footer stays in the panel.
                let own = |edge| !side(edge) && self.stops.is_empty();
                let (narrow_own, wide_own) = (own(self.edge), own(wide));
                let placeholder = View::new()
                    .class(if narrow_own || wide_own {
                        ""
                    } else {
                        style.placeholder
                    })
                    .lower_to_tree(tree, body, registry)?;
                let mut surface = style.placeholder_surface;
                if self.ratio.is_some() {
                    surface.radius = 0.;
                }
                tree.set_presentation(placeholder, surface);
                tree.set_presentation(placeholder, ShrinkToFit);
                let shape = |own: bool| SpacingAt {
                    height: (own && self.ratio.is_none()).then_some(space.placeholder_height),
                    ratio: self.ratio.filter(|_| own),
                    ..Default::default()
                };
                if narrow_own != wide_own {
                    // A panel as high as its content has nothing to fill.
                    tree.set_presentation(placeholder, FillFrom(if wide_own { 0. } else { from }));
                }
                tree.set_presentation(
                    placeholder,
                    Spacing {
                        from,
                        narrow: shape(narrow_own),
                        wide: shape(wide_own),
                    },
                );
                tree.set_presentation(
                    placeholder,
                    ElementAttributes(vec![
                        ("data-slot", "drawer-placeholder".into()),
                        (
                            "data-shape",
                            if self.ratio.is_some() {
                                "ratio"
                            } else {
                                "block"
                            }
                            .into(),
                        ),
                    ]),
                );
            }
        } else {
            let body = ScrollArea::new()
                .class(style.body)
                .lower_to_tree(tree, panel, registry)?;
            tree.set_presentation(body, Frameless);
            tree.set_presentation(body, body_spacing);
            tree.set_presentation(
                body,
                ElementAttributes(vec![("data-slot", "drawer-body".into())]),
            );
            for item in &mut self.children {
                registry.lower(item.as_mut(), tree, body)?;
            }
        }
        let mut close = Vec::new();
        if !self.footer.is_empty() {
            let footer = tree.push_view(panel, style.footer)?;
            tree.set_presentation(
                footer,
                ElementAttributes(vec![("data-slot", "drawer-footer".into())]),
            );
            let below = at(pad, 0., pad, space.footer_gap);
            tree.set_presentation(
                footer,
                spacing(below, below, at(0., 0., 0., space.footer_gap)),
            );
            for (item, dismiss) in &mut self.footer {
                let any: &mut dyn std::any::Any = item.as_mut();
                if let Some(button) = any.downcast_mut::<Button>() {
                    button.set_rounded(style.round_controls);
                } else if let Some(nested) = any.downcast_mut::<Drawer>() {
                    nested.in_footer = true;
                }
                let id = registry.lower(item.as_mut(), tree, footer)?;
                if matches!(
                    tree.get(id).map(|node| &node.kind),
                    Some(mikui_runtime::NodeKind::Button(_))
                ) {
                    tree.set_presentation(
                        id,
                        ViewGeometry {
                            full_width: true,
                            ..Default::default()
                        },
                    );
                }
                if *dismiss {
                    tree.set_presentation(
                        id,
                        ElementAttributes(vec![("data-slot", "drawer-close".into())]),
                    );
                    close.push(id);
                }
            }
        }
        // Last, so that the content keeps the initial focus.
        if narrow_center || center {
            let corner = Button::new("")
                .accessible_name("Close")
                .size(super::ButtonSize::IconSm)
                .variant(mikui_runtime::ButtonVariant::Secondary)
                .icon(
                    super::ButtonIconPosition::Start,
                    super::icon::glyph::cross_document(),
                )
                .on_press(|| {});
            let mut corner = corner;
            corner.set_rounded(style.round_controls);
            let id = corner.lower_to_tree(tree, panel, registry)?;
            if narrow_center != center {
                let shown = ShownAt {
                    from,
                    narrow: narrow_center,
                    wide: center,
                };
                tree.set_presentation(id, shown);
            }
            // Against the panel's corner, not its padded content.
            let inset = space.close_inset - space.center_padding;
            tree.set_presentation(
                id,
                CornerPinned {
                    end: inset,
                    top: inset,
                },
            );
            tree.set_presentation(
                id,
                ElementAttributes(vec![("data-slot", "drawer-close-button".into())]),
            );
            close.push(id);
        }
        overlay::bind(
            tree,
            root,
            overlay::Binding {
                trigger,
                panel,
                close,
                modal: self.modal,
                outside: self.outside,
                edge: self.edge,
                wide: self.wide,
                snaps: self.stops.clone(),
            },
            style.geometry,
        );
        Ok(())
    }
}

#[cfg(test)]
mod balance_tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::ButtonVariant;

    #[test]
    fn the_description_balances_its_lines() {
        let trigger = Button::new("Open").variant(ButtonVariant::Outline);
        let (tree, _) = Mikui::new()
            .child(Drawer::new(trigger, "Goal").description("Set your daily goal."))
            .into_parts();
        let balanced = tree.nodes().find_map(|node| match &node.kind {
            mikui_runtime::NodeKind::Text(text) if text.content == "Set your daily goal." => {
                tree.presentation::<mikui_style::element::BalancedText>(node.id)
            }
            _ => None,
        });
        assert_eq!(balanced, Some(&mikui_style::element::BalancedText::ALWAYS));
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    use crate::components::Mikui;

    const VIEW: overlay::Bounds = overlay::Bounds {
        x: 0.,
        y: 0.,
        width: 448.,
        height: 820.,
    };

    fn open(drawer: Drawer) -> (AppTree, NodeId) {
        let (mut tree, _) = Mikui::new().child(drawer).into_parts();
        let root = tree.get(tree.root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(&tree, root).unwrap();
        overlay::activate(&mut tree, trigger, VIEW).unwrap();
        (tree, panel)
    }

    #[test]
    fn a_bottom_panel_is_as_high_as_the_recorded_content_and_no_higher_than_the_gap_allows() {
        let (mut tree, panel) = open(Drawer::new(Button::new("Open"), "Title"));
        let rect = |tree: &AppTree| overlay::layers(tree, VIEW)[0].rect;
        assert_eq!((rect(&tree).y, rect(&tree).height), (104., 708.));
        assert!(overlay::record_extent(&mut tree, panel, 476.));
        assert!(!overlay::record_extent(&mut tree, panel, 476.));
        assert_eq!((rect(&tree).y, rect(&tree).height), (336., 476.));
        overlay::record_extent(&mut tree, panel, 2000.);
        assert_eq!(rect(&tree).height, 708.);
    }

    #[test]
    fn a_narrow_side_panel_takes_three_quarters_of_the_window() {
        let (tree, panel) = open(Drawer::new(Button::new("Open"), "Title").side(Edge::Left));
        assert!(!overlay::is_content_sized(&tree, panel, VIEW.width));
        let rect = overlay::layers(&tree, VIEW)[0].rect;
        assert_eq!((rect.width, rect.height), (336., 804.));
    }

    #[test]
    fn a_parent_under_a_content_high_panel_takes_its_height() {
        let inner = Drawer::new(Button::new("More"), "Inner");
        let (mut tree, outer) = open(Drawer::new(Button::new("Open"), "Outer").footer(inner));
        let layer = overlay::layers(&tree, VIEW)[0];
        let root = tree
            .nodes()
            .filter_map(|node| overlay::parts(&tree, node.id))
            .find(|&(trigger, panel)| panel != outer && overlay::contains(&tree, outer, trigger))
            .unwrap();
        overlay::activate(&mut tree, root.0, VIEW).unwrap();
        overlay::record_extent(&mut tree, layer.panel, 500.);
        overlay::record_extent(&mut tree, root.1, 400.);
        let layers = overlay::layers(&tree, VIEW);
        assert_eq!(layers[1].rect.height, 400.);
        assert_eq!(layers[0].rect.height, 400.);
        assert_eq!(layers[0].rect.y, layers[1].rect.y - 12.);
    }
}
