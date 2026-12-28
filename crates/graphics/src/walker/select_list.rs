//! The real Select: its trigger, and what its open list needs beyond the
//! ordinary drawing of its nodes.

use super::*;
use crate::components::shadow::{emit_shadow, painter_falloff};
use mikui_core::components::overlay::Bounds;
use mikui_core::components::select::{self, position::ListSide, ListMetrics, ListState};
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_style::element::{Paint, Radius};
use mikui_style::measured::shadcn_nova::{select_list, select_trigger};

/// The chevron's box, and that of a scroll arrow's.
const ICON: f32 = select_list::ITEM_CHECK_WIDTH;

/// Whether `panel` is the list of a Select.
pub(crate) fn is_panel(tree: &AppTree, panel: NodeId) -> bool {
    select::is_list_panel(tree, panel)
}

fn pixels(radius: Radius) -> f32 {
    match radius {
        Radius::Px(radius) => radius,
        Radius::Full => f32::MAX,
    }
}

fn resolve(paint: Paint, theme: &WgpuTheme) -> Color {
    super::preformatted::color(paint, theme)
}

/// Where the trigger shows its value: the box between its paddings, before the
/// icon.
pub(crate) fn value_box(rect: Rect, rtl: bool) -> Rect {
    let padding = select_trigger::root_padding(rtl);
    let border = select_trigger::ROOT_BORDER_WIDTH;
    let reserved = select_trigger::ROOT_GAP + ICON;
    let left = rect.origin.x + padding.left + border + if rtl { reserved } else { 0. };
    let width = (rect.size.width - padding.left - padding.right - 2. * border - reserved).max(0.);
    let height = select_trigger::ROOT_LINE_HEIGHT;
    Rect::new(
        Point::new(left, rect.origin.y + (rect.size.height - height) / 2.),
        Size::new(width, height),
    )
}

fn bounds(rect: Rect) -> Bounds {
    Bounds {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    }
}

/// The scroll offsets for the subtree of `panel`: a list that has just opened
/// starts where its placement puts it.
pub(super) fn offsets<'a>(
    tree: &AppTree,
    panel: NodeId,
    lists: &[(NodeId, ListState)],
    offsets: &'a HashMap<NodeId, f32>,
) -> std::borrow::Cow<'a, HashMap<NodeId, f32>> {
    let fresh = lists.iter().find(|(at, _)| *at == panel).filter(|_| {
        select::list_trigger(tree, panel).is_some_and(|id| select::list_state(tree, id).is_none())
    });
    let viewport = tree.get(panel).and_then(|node| node.children.first());
    match (fresh, viewport) {
        (Some((_, state)), Some(&viewport)) => {
            let mut offsets = offsets.clone();
            offsets.insert(viewport, state.placement.scroll);
            std::borrow::Cow::Owned(offsets)
        }
        _ => std::borrow::Cow::Borrowed(offsets),
    }
}

/// What the placement of the list in `panel` needs, measured from its nodes.
pub(crate) fn metrics(
    tree: &AppTree,
    measure: &dyn mikui_layout::LeafMeasure,
    viewport_width: f32,
    panel: NodeId,
    trigger: Rect,
) -> Option<ListMetrics> {
    let id = select::list_trigger(tree, panel)?;
    let width = trigger.size.width.max(select_list::PANEL_MIN_WIDTH);
    let content_height =
        mikui_layout::measure_fixed_height(tree, measure, viewport_width, panel, width);
    let NodeKind::Custom { props, .. } = &tree.get(id)?.kind else {
        return None;
    };
    let text = select::anchor_option(props)
        .and_then(|at| select::list_items(tree, id).get(at))
        .and_then(|&(control, _)| tree.get(control)?.children.first().copied())
        .and_then(|text| {
            let mut content = mikui_layout::LayoutResult::default();
            content.insert_fixed(
                tree,
                measure,
                viewport_width,
                panel,
                mikui_layout::Rect::new(
                    mikui_layout::Point::new(0., 0.),
                    mikui_layout::Size::new(width, content_height),
                ),
            );
            node_rect(&content, text)
        })
        .map(bounds);
    let rtl = tree.direction(id) == mikui_runtime::Direction::Rtl;
    Some(ListMetrics {
        value: Some(bounds(value_box(trigger, rtl))),
        text,
        content_height,
        touch: false,
    })
}

fn has_attribute(tree: &AppTree, id: NodeId, name: &str) -> bool {
    tree.presentation::<ElementAttributes>(id)
        .is_some_and(|attributes| attributes.0.iter().any(|(key, _)| *key == name))
}

/// A chevron of `ICON` size centred in `rect`.
fn chevron(scene: &mut Scene, rect: Rect, up: bool, color: Color) {
    let center = rect.center();
    super::icon::render_document(
        &mikui_runtime::IconDocument::new(
            mikui_core::components::icon::glyph::chevron_vertical_document(up),
        ),
        scene,
        Rect::new(
            Point::new(center.x - ICON / 2., center.y - ICON / 2.),
            Size::new(ICON, ICON),
        ),
        color,
    );
}

/// The trigger: its box, ring, value and icon, and where it is pressed.
pub(super) fn trigger(
    node: &mikui_runtime::Node,
    props: &serde_json::Value,
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
) {
    let tree = ctx.tree;
    let id = node.id;
    let rtl = tree.direction(id) == mikui_runtime::Direction::Rtl;
    let disabled = props["disabled"] == true || tree.inherits_disabled(id);
    let invalid = select::is_invalid(tree, id)
        || has_attribute(tree, id, "aria-invalid")
        || props["invalid"] == true;
    let focus = !disabled && ctx.focused_node == Some(id);
    let hover = !disabled && ctx.hovered_node == Some(id);
    let size = if props["small"] == true {
        select_trigger::Size::Sm
    } else {
        select_trigger::Size::Default
    };
    let radius = pixels(select_trigger::root_radius(size));
    let opacity = select_trigger::root_opacity(disabled);
    let page = ctx.current_background.with_alpha(1.);
    // Blended as CSS blends them, which leaves nothing for the target to mix.
    let over =
        |paint: Paint, under: Color| crate::theme::srgb_over(resolve(paint, ctx.theme), under);
    // A layer fades the trigger as one group. Without one, each colour is
    // blended on the page as the group would show it.
    let layered = disabled
        && ((ctx.supports_disabled_layers && ctx.current_background.a < 1.)
            || ctx.blend_space == crate::components::BlendSpace::SrgbDirect);
    let shown = |color: Color| {
        if layered {
            color
        } else {
            crate::theme::srgb_over(color.with_alpha(opacity), page)
        }
    };
    let fill = over(select_trigger::root_fill(hover), page);
    if layered {
        let ring = select_trigger::root_shadows(invalid, focus)
            .first()
            .map_or(0., |ring| ring.spread);
        // The layer is clipped to this.
        ctx.scene
            .push_layer_with_opacity(rect.expand(ring + 1.), opacity);
    }
    ctx.scene.quad(Quad {
        rect,
        fill: shown(fill),
        corner_radii: CornerRadii::all(radius),
        stroke: Some(Stroke {
            color: shown(over(
                select_trigger::root_border_color(invalid, focus),
                fill,
            )),
            width: select_trigger::ROOT_BORDER_WIDTH,
        }),
    });

    if let Some(ring) = select_trigger::root_shadows(invalid, focus).first() {
        ctx.scene.quad(Quad {
            rect: rect.expand(ring.spread),
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(radius + ring.spread),
            stroke: Some(Stroke {
                color: shown(over(ring.color, page)),
                width: ring.spread,
            }),
        });
    }

    let value = value_box(rect, rtl);
    let ink = if select::is_placeholder(props) {
        select_trigger::Value::Placeholder
    } else {
        select_trigger::Value::Chosen
    };
    ctx.scene.push_clip(value);
    crate::components::label(
        ctx.scene,
        value,
        select::trigger_label(props),
        TextStyle {
            font_size_px: select_list::ITEM_FONT_SIZE,
            line_height_px: select_trigger::ROOT_LINE_HEIGHT,
            color: shown(over(
                select_trigger::root_text_color(ink, super::in_invalid_field(tree, id)),
                fill,
            )),
            align: if rtl {
                TextAlign::End
            } else {
                TextAlign::Start
            },
            ..ctx.theme.body_style()
        },
    );
    ctx.scene.pop_clip();

    let padding = select_trigger::root_padding(rtl);
    let inset = select_trigger::ROOT_BORDER_WIDTH;
    let x = if rtl {
        rect.origin.x + padding.left + inset
    } else {
        rect.width_end() - padding.right - inset - ICON
    };
    chevron(
        ctx.scene,
        Rect::new(
            Point::new(x, rect.origin.y),
            Size::new(ICON, rect.size.height),
        ),
        false,
        shown(over(select_trigger::ICON_TEXT_COLOR, fill)),
    );
    if layered {
        ctx.scene.pop_layer();
    }

    ctx.hits.push(HitTestEntry {
        node: id,
        rect,
        action: None,
        disabled,
        corner_radii: CornerRadii::all(radius),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    });
    layouts.push(NodeLayout { node: id, rect });
}

/// The panel's shadows, ring and fill.
pub(super) fn frame(ctx: &mut WgpuRenderCtx<'_>, rect: Rect, visible: Rect) {
    let radius = pixels(select_list::PANEL_RADIUS);
    let page = ctx.current_background.with_alpha(1.);
    ctx.scene.push_clip(visible);
    // The first one listed lies on top.
    for shadow in select_list::PANEL_SHADOWS.iter().rev() {
        let color = resolve(shadow.color, ctx.theme);
        let color = crate::theme::css_neutral_fill(color, page, ctx.blend_space);
        if shadow.blur == 0. {
            // A ring.
            ctx.scene.quad(Quad {
                rect: rect.expand(shadow.spread),
                fill: color,
                corner_radii: CornerRadii::all(radius + shadow.spread),
                stroke: None,
            });
        } else {
            let (blur_radius, spread) = painter_falloff(shadow.blur, shadow.spread);
            emit_shadow(
                ctx.scene,
                crate::types::Shadow {
                    rect,
                    blur_radius,
                    spread,
                    corner_radii: CornerRadii::all(radius),
                    color,
                    offset_x: shadow.x,
                    offset_y: shadow.y,
                },
            );
        }
    }
    let fill = resolve(select_list::PANEL_FILL, ctx.theme);
    ctx.scene.quad(Quad {
        rect,
        fill: crate::theme::srgb_over(fill, page),
        corner_radii: CornerRadii::all(radius),
        stroke: None,
    });
    ctx.scene.pop_clip();
}

/// The colour the list's text takes, and its panel's.
pub(super) fn colors(theme: &WgpuTheme, under: Color) -> (Color, Color) {
    let fill = crate::theme::srgb_over(resolve(select_list::PANEL_FILL, theme), under);
    let text = crate::theme::srgb_over(resolve(select_list::PANEL_TEXT_COLOR, theme), fill);
    (fill, text)
}

/// Whether `node` is an item of a list.
pub(super) fn is_item(node: &mikui_runtime::Node) -> bool {
    node.class.raw().ends_with(" select-item")
}

/// The check mark of the chosen item, which lies over the item's end.
pub(super) fn check_mark(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
) {
    let Some(mark) = node.children.get(1).and_then(|&id| tree.get(id)) else {
        return;
    };
    let Some(glyph) = mark.children.first().and_then(|&id| tree.get(id)) else {
        return;
    };
    let NodeKind::Icon(icon) = &glyph.kind else {
        return;
    };
    if mark.resolved.hidden {
        return;
    }
    let rtl = tree.direction(node.id) == mikui_runtime::Direction::Rtl;
    let inset = select_list::item_check_inset(rtl);
    let (width, height) = (
        select_list::ITEM_CHECK_WIDTH,
        select_list::ITEM_CHECK_HEIGHT,
    );
    let x = match (inset.left, inset.right) {
        (Some(left), _) => rect.origin.x + left,
        (None, right) => rect.width_end() - right.unwrap_or(0.) - width,
    };
    let at = Rect::new(
        Point::new(x, rect.origin.y + (rect.size.height - height) / 2.),
        Size::new(width, height),
    );
    super::icon::render_icon(glyph, icon, ctx, at, layouts);
    layouts.push(NodeLayout {
        node: mark.id,
        rect: at,
    });
}

/// The box of the scroll arrow at the top or bottom of the panel.
pub(crate) fn arrow_rect(panel: Rect, up: bool) -> Rect {
    let padding = if up {
        select_list::SCROLL_UP_PADDING
    } else {
        select_list::SCROLL_DOWN_PADDING
    };
    let height = padding.top + ICON + padding.bottom;
    let y = if up {
        panel.origin.y
    } else {
        panel.height_end() - height
    };
    Rect::new(
        Point::new(panel.origin.x, y),
        Size::new(panel.size.width, height),
    )
}

/// Which arrows a list shows: up, then down.
pub(crate) fn arrows(state: &ListState, offset: f32, content: f32, height: f32) -> [bool; 2] {
    let aligned = matches!(state.placement.side, ListSide::Aligned(_));
    let max = (content - height).max(0.);
    [aligned && offset > 1., aligned && offset < max - 1.]
}

/// The arrows over the ends of an aligned list that has more that way.
pub(super) fn scroll_arrows(
    tree: &AppTree,
    ctx: &mut WgpuRenderCtx<'_>,
    panel: NodeId,
    state: &ListState,
    rect: Rect,
) {
    if state.input.viewport.width <= 0. {
        return;
    }
    let touch = select::list_trigger(tree, panel).is_some_and(|id| select::list_touched(tree, id));
    let Some(&viewport) = tree.get(panel).and_then(|node| node.children.first()) else {
        return;
    };
    let offset = ctx.scroll_offsets.get(&viewport).copied().unwrap_or(0.);
    let height = ctx
        .scroll_viewports
        .get(&viewport)
        .map_or(rect.size.height, |v| v.rect.size.height);
    let content = ctx
        .scroll_content_lens
        .get(&viewport)
        .copied()
        .unwrap_or(height);
    let shown = arrows(state, offset, content, height);
    let (fill, text) = colors(ctx.theme, ctx.current_background.with_alpha(1.));
    for (up, shown) in [(true, shown[0]), (false, shown[1])] {
        if !shown || touch {
            continue;
        }
        let at = arrow_rect(rect, up);
        ctx.scene.quad(Quad {
            rect: at,
            fill,
            corner_radii: CornerRadii::all(0.),
            stroke: None,
        });
        chevron(ctx.scene, at, up, text);
        // It covers the items under it.
        ctx.hits.push(HitTestEntry {
            node: panel,
            rect: at,
            action: None,
            disabled: true,
            corner_radii: CornerRadii::all(0.),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        });
    }
}
