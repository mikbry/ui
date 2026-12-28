use super::*;
use mikui_core::components::overlay::{self, Bounds, Layer};

pub(super) fn open(
    tree: &AppTree,
    viewport: Rect,
    measure: impl FnMut(NodeId, f32) -> Option<f32>,
) -> Vec<Layer> {
    overlay::layers_measured(tree, bounds(viewport), measure)
}

fn bounds(rect: Rect) -> Bounds {
    Bounds {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    }
}

/// Resolve against post-scroll geometry, including earlier fixed layers. An
/// open list of a Select also adds where it was put to `lists`.
#[allow(clippy::too_many_arguments)] // Each one is walk state the panels share.
pub(super) fn place(
    tree: &AppTree,
    layer: &mut Layer,
    viewport: Rect,
    layout: &mikui_layout::LayoutResult,
    scroll: &HashMap<NodeId, ScrollAreaViewport>,
    measure: &dyn mikui_layout::LeafMeasure,
    viewport_width: f32,
    lists: &mut Vec<(NodeId, mikui_core::components::select::ListState)>,
) -> bool {
    use mikui_runtime::view_geometry::OutOfFlow;

    if !overlay::anchored(tree, layer.panel) {
        return true;
    }
    let Some(anchor) = node_rect(layout, layer.trigger) else {
        return false;
    };
    let mut visible = anchor.intersect(viewport);
    let mut parent = tree.get(layer.trigger).and_then(|node| node.parent);
    while let Some(node) = parent.and_then(|id| tree.get(id)) {
        if let Some(viewport) = scroll.get(&node.id) {
            visible = visible.intersect(viewport.rect);
        }
        if tree.presentation::<OutOfFlow>(node.id).is_some() {
            let Some(panel) = node_rect(layout, node.id) else {
                return false;
            };
            visible = visible.intersect(panel);
            break;
        }
        parent = node.parent;
    }
    if visible.size.width <= 0.0 || visible.size.height <= 0.0 {
        return false;
    }
    if select_list::is_panel(tree, layer.panel) {
        let Some(metrics) =
            select_list::metrics(tree, measure, viewport_width, layer.panel, anchor)
        else {
            return false;
        };
        let Some((state, _)) = mikui_core::components::select::resolve_list(
            tree,
            layer.panel,
            bounds(viewport),
            bounds(anchor),
            metrics,
        ) else {
            return false;
        };
        layer.rect = state.placement.rect;
        lists.push((layer.panel, state));
        return layer.rect.width > 0.0 && layer.rect.height > 0.0;
    }
    if overlay::anchor_auto_width(tree, layer.panel) {
        let measured =
            mikui_layout::measure_fixed_width(tree, measure, viewport_width, layer.panel);
        overlay::fit_anchor_width(tree, layer, measured);
    } else {
        overlay::fit_trigger_width(tree, layer, anchor.size.width);
    }
    let requested = layer.rect;
    let panel = layer.panel;
    let auto_height = overlay::anchor_auto_height(tree, panel);
    let height_at = |width| {
        mikui_layout::measure_fixed_height(tree, measure, viewport_width, panel, width)
            .min(requested.height)
    };
    if auto_height {
        layer.rect.height = height_at(requested.width);
    }
    overlay::place(tree, layer, bounds(viewport), bounds(anchor));
    if auto_height && layer.rect.width > 0.0 && layer.rect.width != requested.width {
        // A left or right placement may constrain the width and wrap content.
        layer.rect = Bounds {
            height: height_at(layer.rect.width),
            ..requested
        };
        overlay::place(tree, layer, bounds(viewport), bounds(anchor));
    }
    layer.rect.width > 0.0 && layer.rect.height > 0.0
}

pub(super) fn layout_rect(bounds: Bounds) -> mikui_layout::Rect {
    mikui_layout::Rect::new(
        mikui_layout::Point::new(bounds.x, bounds.y),
        mikui_layout::Size::new(bounds.width, bounds.height),
    )
}

fn view_hit(node: NodeId, rect: Rect, radius: f32, disabled: bool) -> HitTestEntry {
    HitTestEntry {
        node,
        rect,
        action: None,
        disabled,
        corner_radii: CornerRadii::all(radius),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    }
}

/// A routed View owns a hit region regardless of its decorative children.
/// Appending before children gives descendants their usual paint priority.
pub(super) fn project_view_hit(
    tree: &AppTree,
    node: NodeId,
    rect: Rect,
    radius: f32,
    hits: &mut Vec<HitTestEntry>,
) {
    use mikui_runtime::view_geometry::ElementAttributes;
    if !overlay::routed(tree, node) || rect.size.width <= 0.0 || rect.size.height <= 0.0 {
        return;
    }
    let disabled =
        tree.presentation::<ElementAttributes>(node)
            .is_some_and(|attributes| {
                attributes.0.iter().any(|(name, value)| {
                    *name == "aria-disabled" && value.eq_ignore_ascii_case("true")
                })
            });
    hits.push(view_hit(node, rect, radius, disabled));
}

/// Dim and blur everything painted so far. `backdrop` is the page colour the
/// flat fallback is solved against.
pub(super) fn emit_scrim(
    scene: &mut Scene,
    rect: Rect,
    scrim: mikui_style::element::Scrim,
    backdrop: Color,
    space: BlendSpace,
) {
    let alpha = scrim.alpha.clamp(0.0, 1.0);
    let sigma = scrim.blur.max(0.0);
    if alpha == 0.0 && sigma == 0.0 {
        return;
    }
    let color = Color::rgba(0.0, 0.0, 0.0, alpha);
    scene.push(Primitive::Scrim(crate::types::Scrim {
        rect,
        color,
        sigma,
        fallback: crate::theme::css_neutral_fill(color, backdrop, space),
    }));
}

/// A framed panel's shadows and, on an edge, its bordered fill, or the ring of a
/// centered panel. Both lie over the dimmed page.
fn paint_panel_frame(
    ctx: &mut WgpuRenderCtx<'_>,
    layer: &Layer,
    rect: Rect,
    visible: Rect,
    frame: mikui_style::element::PanelFrame,
    (foreground, background, page): (Color, Color, Color),
    scrim_in_alpha: bool,
) {
    use crate::components::shadow::{emit_shadow, painter_falloff};
    let dimmed = crate::theme::srgb_over(Color::rgba(0.0, 0.0, 0.0, layer.scrim.alpha), page);
    // A theme is dark by the colour of its panels.
    let dark = background.r + background.g + background.b < 1.5 * background.a;
    let radius = layer.radius.max(0.0);
    // How a translucent colour is mixed over that page.
    let over_scrim = |color: Color, space: BlendSpace| {
        if scrim_in_alpha && space == BlendSpace::Linear {
            color.with_alpha(alpha_over_lowered_alpha(color, page, layer.scrim.alpha))
        } else {
            crate::theme::css_neutral_fill(color, dimmed, space)
        }
    };
    ctx.scene.push_clip(visible);
    for shadow in frame.shadows.into_iter().rev() {
        let [r, g, b, a] = shadow.color;
        let (blur_radius, spread) = painter_falloff(shadow.blur, shadow.spread);
        emit_shadow(
            ctx.scene,
            crate::types::Shadow {
                rect,
                blur_radius,
                spread,
                corner_radii: CornerRadii::all(radius),
                color: over_scrim(Color::rgba(r, g, b, a), ctx.blend_space),
                offset_x: shadow.offset_x,
                offset_y: shadow.offset_y,
            },
        );
    }
    if layer.swipe.is_some() {
        ctx.scene.quad(Quad {
            rect,
            fill: background,
            corner_radii: CornerRadii::all(radius),
            stroke: Some(Stroke {
                color: if dark {
                    crate::theme::stroke_for_blend_space(
                        ctx.theme.tokens.border,
                        background,
                        background,
                        ctx.blend_space,
                    )
                } else {
                    background
                },
                width: frame.border,
            }),
        });
    } else {
        let alpha = if dark {
            frame.dark_ring_alpha
        } else {
            frame.ring_alpha
        };
        ctx.scene.quad(Quad {
            rect: rect.expand(frame.ring_width),
            fill: over_scrim(foreground.with_alpha(alpha), ctx.blend_space),
            corner_radii: CornerRadii::all(radius + frame.ring_width),
            stroke: None,
        });
    }
    ctx.scene.pop_clip();
}

#[allow(clippy::too_many_arguments)] // Each one is walk state the panels share.
pub(super) fn paint(
    tree: &AppTree,
    layers: &[Layer],
    viewport: Rect,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    layouts: &mut Vec<NodeLayout>,
    stats: &mut WalkTraversal<'_>,
    scrim_in_alpha: bool,
) -> Result<(), MikuiError> {
    let visible = viewport.intersect(Rect::new(Point::new(0.0, 0.0), ctx.scene.viewport));
    let backdrop = ctx.current_background;
    let (background, foreground) = ctx.theme.tokens.popover_colors.unwrap_or_else(|| {
        (
            ctx.theme.tokens.card_fill.with_alpha(1.0),
            seed_ambient_foreground(ctx.theme),
        )
    });
    for layer in layers {
        let Some(node) = tree.get(layer.panel) else {
            continue;
        };
        let Some(rect) = node_rect(layout.geometry, layer.panel) else {
            continue;
        };
        let clipped = rect.intersect(visible);
        if clipped.size.width <= 0.0 || clipped.size.height <= 0.0 {
            continue;
        }
        if layer.modal {
            ctx.hits.clear();
        }
        let list = stats
            .select_lists
            .iter()
            .find(|(panel, _)| *panel == layer.panel)
            .map(|&(_, state)| state);
        emit_scrim(ctx.scene, visible, layer.scrim, backdrop, ctx.blend_space);
        let moving =
            list.and_then(|state| select_list::frame_of(tree, ctx.registry, layer, &state, rect));
        let group = moving.is_some() && ctx.supports_disabled_layers;
        if let Some(moving) = &moving {
            if group {
                // Its shadows reach outside the panel.
                ctx.scene
                    .push_layer_with_opacity(rect.expand(32.), moving.opacity);
            }
            ctx.scene.push_transform(moving.transform);
        }
        // Without a layer each colour fades by itself.
        let single = moving.as_ref().filter(|_| !group).map(|m| m.opacity);
        let chrome = ctx.scene.primitives.len();
        let radii = CornerRadii::all(layer.radius.max(0.0));
        let (fill, text) = match list {
            Some(_) => select_list::colors(ctx.theme, backdrop.with_alpha(1.)),
            None => (background, foreground),
        };
        if list.is_some() {
            // Faded one primitive at a time, the panel would show its own
            // shadows and ring through itself.
            select_list::frame(ctx, rect, visible, moving.is_some() && !group);
        } else if let Some(&frame) =
            tree.presentation::<mikui_style::element::PanelFrame>(layer.panel)
        {
            paint_panel_frame(
                ctx,
                layer,
                rect,
                visible,
                frame,
                (foreground, background, backdrop),
                scrim_in_alpha,
            );
        } else if let Some(elevation) =
            tree.presentation::<mikui_style::element::Elevation>(layer.panel)
        {
            use crate::components::shadow::{emit_shadow, painter_falloff};
            ctx.scene.push_clip(visible);
            for shadow in elevation.shadows.into_iter().rev() {
                let [r, g, b, a] = shadow.color;
                let (blur_radius, spread) = painter_falloff(shadow.blur, shadow.spread);
                emit_shadow(
                    ctx.scene,
                    crate::types::Shadow {
                        rect,
                        blur_radius,
                        spread,
                        corner_radii: radii,
                        color: crate::theme::css_neutral_fill(
                            Color::rgba(r, g, b, a),
                            backdrop,
                            ctx.blend_space,
                        ),
                        offset_x: shadow.offset_x,
                        offset_y: shadow.offset_y,
                    },
                );
            }
            ctx.scene.quad(Quad {
                rect: rect.expand(elevation.ring_width),
                fill: crate::theme::css_neutral_fill(
                    foreground.with_alpha(elevation.ring_alpha),
                    backdrop,
                    ctx.blend_space,
                ),
                corner_radii: CornerRadii::all(layer.radius + elevation.ring_width),
                stroke: None,
            });
            ctx.scene.pop_clip();
        }
        let content = ctx.scene.primitives.len();
        if let Some(opacity) = single {
            let painted = &mut ctx.scene.primitives[chrome..content];
            select_list::fade(painted, opacity, backdrop, ctx.blend_space);
        }
        ctx.scene.push_clip(clipped);
        // A framed panel on an edge has a border, which its frame painted with the
        // fill.
        let framed = tree
            .presentation::<mikui_style::element::PanelFrame>(layer.panel)
            .is_some()
            && layer.swipe.is_some();
        if !framed && list.is_none() {
            ctx.scene.quad(Quad {
                rect,
                fill,
                corner_radii: radii,
                stroke: None,
            });
        }
        ctx.scene.push_clip_rounded(rect, radii);

        if overlay::anchored(tree, layer.panel) {
            // Padding and separators cover the page just like the rows.
            let mut background_hit = view_hit(layer.panel, rect, layer.radius, true);
            background_hit.clip_rect = Some(clipped);
            ctx.hits.push(background_hit);
        }
        let hit_start = ctx.hits.len();
        ctx.current_foreground = text;
        ctx.current_background = fill;
        ctx.content_x = rect.origin.x;
        ctx.cursor_y = rect.origin.y;
        ctx.resolved_size = Some(rect.size);
        let result = walk_node_or_cached(tree, node, ctx, layout, Some(rect), layouts, None, stats);
        ctx.current_background = backdrop;
        if let Some(state) = list.filter(|_| result.is_ok()) {
            select_list::scroll_arrows(tree, ctx, layer.panel, &state, rect);
        }
        ctx.scene.pop_clip();
        ctx.scene.pop_clip();
        if let Some(opacity) = single {
            let painted = &mut ctx.scene.primitives[content..];
            select_list::fade(painted, opacity, fill, ctx.blend_space);
        }
        if moving.is_some() {
            ctx.scene.pop_transform();
            if group {
                ctx.scene.pop_layer();
            }
        }
        result?;
        for hit in &mut ctx.hits[hit_start..] {
            hit.clip_rect = Some(
                hit.clip_rect
                    .map_or(clipped, |inner| inner.intersect(clipped)),
            );
            if layer.radius > 0.0 {
                let clips = hit.rounded_clip.get_or_insert_with(Default::default);
                Arc::make_mut(clips).push((rect, radii));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{
        hover_card::{HoverCard, HoverCardSide},
        icon::fixture,
        Button, DropdownMenu, MenuEntry, Mikui, ScrollArea, View,
    };

    fn walk(
        tree: &mut AppTree,
        size: Size,
        visible: Rect,
        scroll_offsets: &HashMap<NodeId, f32>,
    ) -> WalkOutput {
        let registry = WgpuRendererRegistry::with_defaults();
        let text = mikui_text::BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: size,
            theme: WgpuTheme::default(),
            text_system: &text,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        walk_app_tree_windowed_in_viewport(tree, &registry, &options, visible)
            .unwrap()
            .0
    }

    #[test]
    fn height_constrained_preview_scrolls_to_an_action_after_wrapped_content() {
        let mut core = Mikui::new().child(
            HoverCard::with_trigger(Button::new("Open"))
                .heading("Details")
                .content(
                    "This paragraph contains more than a short preview can display. ".repeat(12),
                )
                .child(Button::new("Apply").on_press(|| {}))
                .open_delay(std::time::Duration::ZERO),
        );
        let tree = core.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(tree, root).unwrap();
        let area = tree.get(panel).unwrap().children[0];
        let action = tree
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Button(props) if props.label == "Apply"))
            .unwrap()
            .id;
        let size = Size::new(340.0, 144.0);
        let visible = Rect::new(Point::new(0.0, 0.0), size);
        assert!(
            overlay::update_hover_anchor(
                tree,
                trigger,
                true,
                std::time::Duration::ZERO,
                bounds(visible)
            )
            .0
        );

        let initially = walk(tree, size, visible, &HashMap::new());
        assert!(
            initially.scroll_content_lens[&area]
                > initially.scroll_viewports[&area].rect.size.height
        );
        assert!(!initially
            .hit_tests
            .iter()
            .any(|hit| hit.node == action && hit.visible_anchor(size).is_some()));

        let scrolled = walk(tree, size, visible, &HashMap::from([(area, 10_000.0)]));
        assert!(scrolled.scroll_offsets[&area] > 0.0);
        let action_rect = scrolled
            .layouts
            .iter()
            .find(|frame| frame.node == action)
            .unwrap()
            .rect;
        let hit = crate::pointer::hit_test(&scrolled.hit_tests, action_rect.center()).unwrap();
        assert_eq!(hit.node, action);
        assert!(hit.action.is_some());
    }

    #[test]
    fn short_modal_scrolls_to_questionnaire_next_button() {
        use mikui_core::components::{Questionnaire, QuestionnaireLayout};
        use mikui_core::headless::questionnaire::{Choice, Item};
        use mikui_runtime::view_geometry::ElementAttributes;

        let mut core = Mikui::new().child(
            Questionnaire::new(vec![
                Item::new("scope")
                    .label("Which files are in scope?")
                    .description("Choose how broadly the agent can update the workspace.")
                    .required(true)
                    .choice(Choice::new("component").label("Component only"))
                    .choice(Choice::new("feature").label("Complete feature directory"))
                    .choice(Choice::new("workspace").label("Any related workspace file")),
                Item::new("tests")
                    .required(true)
                    .choice(Choice::new("targeted").label("Targeted tests")),
            ])
            .layout(QuestionnaireLayout::Dialog),
        );
        let tree = core.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(tree, root).unwrap();
        let area = tree.get(panel).unwrap().children[0];
        let part = |slot: &str| {
            tree.nodes()
                .find(|node| {
                    tree.presentation::<ElementAttributes>(node.id)
                        .is_some_and(|attrs| {
                            attrs
                                .0
                                .iter()
                                .any(|(key, value)| *key == "data-slot" && value == slot)
                        })
                })
                .unwrap()
                .id
        };
        let first = part("questionnaire-choice");
        let next = part("questionnaire-next");
        let size = Size::new(320., 320.);
        let visible = Rect::new(Point::new(0., 0.), size);
        assert_eq!(
            overlay::activate(tree, trigger, bounds(visible)),
            Some(first)
        );

        let initially = walk(tree, size, visible, &HashMap::new());
        assert!(
            initially.scroll_content_lens[&area]
                > initially.scroll_viewports[&area].rect.size.height
        );
        assert!(!initially
            .hit_tests
            .iter()
            .any(|hit| hit.node == next && hit.visible_anchor(size).is_some()));

        let scrolled = walk(tree, size, visible, &HashMap::from([(area, 10_000.)]));
        assert!(scrolled.scroll_offsets[&area] > 0.);
        let next_rect = scrolled
            .layouts
            .iter()
            .find(|layout| layout.node == next)
            .unwrap()
            .rect;
        let hit = crate::pointer::hit_test(&scrolled.hit_tests, next_rect.center()).unwrap();
        assert_eq!(hit.node, next);
        assert!(hit.action.is_some());
    }

    #[test]
    fn a_side_panel_without_room_moves_below_at_its_full_width() {
        let mut core = Mikui::new().child(
            View::new().class("w-80 p-4 flex flex-col items-center").child(
                HoverCard::with_trigger(Button::new("More"))
                    .side(HoverCardSide::Right)
                    .heading("Preview")
                    .content("Words in this preview wrap onto multiple lines when its width is restricted by the window.")
                    .open_delay(std::time::Duration::ZERO),
            ),
        );
        let tree = core.tree_mut();
        let row = tree.get(tree.root()).unwrap().children[0];
        let root = tree.get(row).unwrap().children[0];
        let (trigger, panel) = overlay::parts(tree, root).unwrap();
        let viewport = tree.get(panel).unwrap().children[0];
        let content = tree.get(viewport).unwrap().children[0];
        let body = tree.get(content).unwrap().children[1];
        let size = Size::new(320.0, 360.0);
        let visible = Rect::new(Point::new(0.0, 0.0), size);
        assert!(
            overlay::update_hover_anchor(
                tree,
                trigger,
                true,
                std::time::Duration::ZERO,
                bounds(visible)
            )
            .0
        );

        let output = walk(tree, size, visible, &HashMap::new());
        let rect = |id| {
            output
                .layouts
                .iter()
                .find(|frame| frame.node == id)
                .unwrap()
                .rect
        };
        let panel_rect = rect(panel);
        let body_rect = rect(body);
        let trigger_rect = rect(trigger);
        assert_eq!(panel_rect.size.width, 256.0);
        assert!(panel_rect.origin.y >= trigger_rect.height_end());
        assert!(body_rect.size.height > 40.0);
        let clip = output.scroll_viewports[&viewport].rect;
        assert!((clip.height_end() - body_rect.height_end() - 10.0).abs() < 0.1);
        assert_eq!(
            crate::pointer::hit_test(&output.hit_tests, trigger_rect.center())
                .unwrap()
                .node,
            trigger
        );
    }

    #[test]
    fn anchored_layers_follow_scrolled_triggers_and_publish_one_hit_per_row() {
        let mut core = Mikui::new().child(
            ScrollArea::new()
                .class("w-64 h-40 p-2 flex flex-col")
                .child(View::new().class("h-24"))
                .child(DropdownMenu::new(Button::new("Open")).entries([
                    MenuEntry::new("Edit").icon(fixture::check_document()),
                    MenuEntry::new("More").submenu([MenuEntry::new("Details")]),
                    MenuEntry::new("Unavailable").disabled(true),
                ]))
                .child(View::new().class("h-96")),
        );
        let tree = core.tree_mut();
        let scroll = tree.get(tree.root()).unwrap().children[0];
        let menu = tree.get(scroll).unwrap().children[1];
        let (trigger, panel) = overlay::parts(tree, menu).unwrap();
        let viewport = tree.get(panel).unwrap().children[0];
        let rows = &tree.get(viewport).unwrap().children;
        let item = rows[0];
        let (branch, nested_panel) = overlay::parts(tree, rows[1]).unwrap();
        let disabled = rows[2];
        let size = Size::new(700.0, 620.0);
        let visible = Rect::new(Point::new(9.0, 35.0), Size::new(640.0, 460.0));
        let render = |tree: &mut AppTree, offset| {
            walk(tree, size, visible, &HashMap::from([(scroll, offset)]))
        };
        let frame = |out: &WalkOutput, id| {
            out.layouts
                .iter()
                .find(|frame| frame.node == id)
                .unwrap()
                .rect
        };
        let closed = render(tree, 0.0);
        overlay::activate(tree, trigger, bounds(visible)).unwrap();
        overlay::route(tree, branch, overlay::Input::Activate, bounds(visible)).unwrap();
        let start = render(tree, 0.0);
        let shifted = render(tree, 23.0);
        for id in [trigger, panel, branch, nested_panel] {
            assert_eq!(
                frame(&start, id).origin.y - frame(&shifted, id).origin.y,
                23.0
            );
        }
        let placed_layers = overlay::layers(tree, bounds(visible));
        for layer in placed_layers {
            let mut placed = layer;
            overlay::place(
                tree,
                &mut placed,
                bounds(visible),
                bounds(frame(&shifted, layer.trigger)),
            );
            assert_eq!(bounds(frame(&shifted, layer.panel)), placed.rect);
        }
        let icon = tree.get(item).unwrap().children[0];
        let label = tree
            .get(tree.get(item).unwrap().children[1])
            .unwrap()
            .children[0];
        for child in [icon, label] {
            let hit = crate::pointer::hit_test(&shifted.hit_tests, frame(&shifted, child).center())
                .unwrap();
            assert_eq!(hit.node, item);
        }
        assert_eq!(
            shifted
                .hit_tests
                .iter()
                .filter(|hit| hit.node == item)
                .count(),
            1
        );
        assert!(
            crate::pointer::hit_test(&shifted.hit_tests, frame(&shifted, disabled).center())
                .is_none()
        );
        assert_eq!(
            natural_content_height(tree, &shifted.layouts),
            natural_content_height(tree, &closed.layouts)
        );

        let panel_rect = frame(&shifted, panel);
        // The submenu may overlap a side of its parent after placement. The
        // top inset above the first row belongs to the parent alone.
        let padding = Point::new(panel_rect.center().x, panel_rect.origin.y + 1.0);
        let backdrop = crate::pointer::hit_entry(&shifted.hit_tests, padding).unwrap();
        assert_eq!(backdrop.node, panel);
        assert!(backdrop.disabled);

        let clipped = render(tree, 300.0);
        assert!(clipped
            .layouts
            .iter()
            .all(|frame| frame.node != panel && frame.node != nested_panel));
    }
}
