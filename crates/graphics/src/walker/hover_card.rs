//! Paint after the normal walk, using the final, scrolled trigger hit.
use super::{text_smoothing, HitTestEntry, NodeLayout, WgpuLeafMeasure};
use crate::bridge::WgpuRenderCtx;
use crate::components::ScrollAreaViewport;
use crate::input_router::{from_core_rect, to_core_rect};
use crate::types::{
    ActiveTransform, Affine2, CornerRadii, Insets, NodeTransform, Point, Rect, Size, Text,
    TextStyle,
};
use mikui_core::{components::hover_card, geometry};
use mikui_runtime::{AppTree, NodeId};
use std::collections::HashMap;

pub(crate) fn anchor(hits: &[HitTestEntry], trigger: NodeId, viewport: Size) -> Option<Rect> {
    let hit = hits.iter().find(|h| h.node == trigger && !h.disabled)?;
    let mut visible = hit.rect.intersect(Rect::new(Point::new(0., 0.), viewport));
    if let Some(clip) = hit.clip_rect {
        visible = visible.intersect(clip);
    }
    super::trigger_visible(hit, visible).then_some(visible)
}

/// A node's own transform scopes bracket its whole dispatch, so a trigger inside a transformed ancestor is painted somewhere its
/// layout hit does not describe. `true` when the trigger or any ancestor carries a non-identity transform.
pub(crate) fn is_transformed(tree: &AppTree, trigger: NodeId) -> bool {
    let mut current = Some(trigger);
    while let Some(id) = current {
        let Some(node) = tree.get(id) else { break };
        if !node.transform.is_identity() {
            return true;
        }
        current = node.parent;
    }
    false
}

/// The composed transform in effect after each node on the path from the root to `id` (root first), exactly as the scene paints:
/// a node's pivot is its own laid-out center (the root's: the viewport center). A transformed node with no laid-out rectangle is
/// treated as untransformed.
fn transform_path(
    tree: &AppTree,
    layouts: &[NodeLayout],
    id: NodeId,
    viewport: Size,
) -> Vec<(NodeId, ActiveTransform)> {
    let mut chain = Vec::new();
    let mut current = Some(id);
    while let Some(node) = current {
        chain.push(node);
        current = tree.get(node).and_then(|n| n.parent);
    }
    let screen = Rect::new(Point::new(0., 0.), viewport);
    let mut active = ActiveTransform::IDENTITY;
    let mut path = Vec::with_capacity(chain.len());
    for node_id in chain.into_iter().rev() {
        let Some(node) = tree.get(node_id) else {
            continue;
        };
        if !node.transform.is_identity() {
            let pivot = if node_id == tree.root() {
                Some(screen.center())
            } else {
                layouts
                    .iter()
                    .find(|l| l.node == node_id)
                    .map(|l| l.rect.center())
            };
            if let Some(pivot) = pivot {
                active = active.compose_local(NodeTransform {
                    pivot,
                    rotation: node.transform.rotation,
                    scale: node.transform.scale,
                    opacity: node.transform.opacity,
                });
            }
        }
        path.push((node_id, active));
    }
    path
}

/// The point in `affine`'s source space that lands on `p`, or `None` for a singular transform.
#[cfg(native_shell)]
fn unapply(affine: &Affine2, p: Point) -> Option<Point> {
    let det = affine.a * affine.d - affine.b * affine.c;
    if !det.is_finite() || det.abs() < 1e-9 {
        return None;
    }
    let (x, y) = (p.x - affine.tx, p.y - affine.ty);
    Some(Point::new(
        (affine.d * x - affine.c * y) / det,
        (-affine.b * x + affine.a * y) / det,
    ))
}

/// The trigger's visible rectangle in viewport space, for panel placement and for retiring a hidden anchor. Untransformed triggers
/// keep the existing hit and clip geometry. Under a transformed ancestor, the trigger rect and each enclosing `ScrollArea`
/// viewport are carried through the composed transforms the scene paints with, then intersected with the viewport. Placement needs a
/// rectangle, so a rotation is bounded by its axis-aligned box here; pointer ingress (below) is exact. Other clips recorded on the
/// hit (such as a sidebar panel) are in layout space and are not applied to a transformed trigger.
pub(crate) fn anchor_in_viewport(
    tree: &AppTree,
    hits: &[HitTestEntry],
    layouts: &[NodeLayout],
    scroll_viewports: &HashMap<NodeId, ScrollAreaViewport>,
    trigger: NodeId,
    viewport: Size,
) -> Option<Rect> {
    if !is_transformed(tree, trigger) {
        return anchor(hits, trigger, viewport);
    }
    let hit = hits.iter().find(|h| h.node == trigger && !h.disabled)?;
    let path = transform_path(tree, layouts, trigger, viewport);
    let mut visible_clip = Rect::new(Point::new(0., 0.), viewport);
    for (id, active) in &path {
        if let Some(area) = scroll_viewports.get(id) {
            visible_clip = visible_clip.intersect(active.affine.transform_rect_bounds(area.rect));
        }
    }
    let affine = path.last().map_or(Affine2::IDENTITY, |(_, a)| a.affine);
    let visible = affine
        .transform_rect_bounds(hit.rect)
        .intersect(visible_clip);
    (visible.size.width > 0. && visible.size.height > 0.).then_some(visible)
}

/// Whether `entry` admits `cursor` where it is painted. An untransformed entry uses the ordinary hit semantics unchanged. A
/// transformed one maps the cursor back through its own composed transform for its silhouette (so its rounded corners are exact),
/// and through each enclosing `ScrollArea`'s own transform for that area's rounded mask, so a clipped or rotated-away corner is
/// excluded rather than admitted by a bounding box. Clips the hit records that are not ScrollAreas are not applied.
#[cfg(native_shell)]
fn admits(
    tree: &AppTree,
    entry: &HitTestEntry,
    layouts: &[NodeLayout],
    scroll_viewports: &HashMap<NodeId, ScrollAreaViewport>,
    viewport: Size,
    cursor: Point,
) -> bool {
    // A preview's hit is pushed in viewport space after every transform scope is popped, so it takes the ordinary path.
    let is_preview = hover_card::trigger_for(tree, entry.node).is_some_and(|t| t != entry.node);
    if is_preview || !is_transformed(tree, entry.node) {
        return crate::pointer::hit_entry(std::slice::from_ref(entry), cursor).is_some();
    }
    let path = transform_path(tree, layouts, entry.node, viewport);
    let Some((_, own)) = path.last() else {
        return false;
    };
    let inside_shape = unapply(&own.affine, cursor)
        .is_some_and(|p| crate::types::rect_contains_rounded(entry.rect, entry.corner_radii, p));
    inside_shape
        && path.iter().all(|(id, active)| {
            scroll_viewports.get(id).is_none_or(|area| {
                unapply(&active.affine, cursor).is_some_and(|p| {
                    crate::types::rect_contains_rounded(
                        area.rect,
                        CornerRadii::all(area.corner_radius),
                        p,
                    )
                })
            })
        })
}

/// The topmost painted hit region at `cursor`, blockers included (the viewport-space counterpart of the ordinary hit lookup): the
/// latest-painted admitting entry wins, so a normal or inert entry painted over a transformed trigger hides it, and a transformed
/// trigger is only reached where it is actually painted.
#[cfg(native_shell)]
pub(crate) fn viewport_hit_entry<'a>(
    tree: &AppTree,
    hits: &'a [HitTestEntry],
    layouts: &[NodeLayout],
    scroll_viewports: &HashMap<NodeId, ScrollAreaViewport>,
    viewport: Size,
    cursor: Point,
) -> Option<&'a HitTestEntry> {
    hits.iter()
        .rev()
        .find(|entry| admits(tree, entry, layouts, scroll_viewports, viewport, cursor))
}

/// A preview as painted: its trigger, its card, the text rectangle in it and
/// the place in the scene where its paint starts.
pub(crate) type PaintedCard = (NodeId, Rect, Rect, usize);

pub(super) fn paint(
    tree: &AppTree,
    ctx: &mut WgpuRenderCtx<'_>,
    measure: &WgpuLeafMeasure<'_>,
    layouts: &[NodeLayout],
    scroll_viewports: &HashMap<NodeId, ScrollAreaViewport>,
) -> Vec<PaintedCard> {
    let mut painted = Vec::new();
    let viewport = ctx.scene.viewport;
    let ordinary_hits = ctx.hits.len();
    for index in 0..ordinary_hits {
        let trigger = ctx.hits[index].node;
        if !hover_card::is_hover_card_open(tree, trigger) || !hover_card::enabled(tree, trigger) {
            continue;
        }
        let (Some(anchor), Some(node), Some(content)) = (
            anchor_in_viewport(tree, ctx.hits, layouts, scroll_viewports, trigger, viewport),
            hover_card::content_id_of(tree, trigger),
            hover_card::content(tree, trigger),
        ) else {
            continue;
        };
        let style = TextStyle {
            font_size_px: 14.,
            line_height_px: 20.,
            ..ctx.theme.body_style()
        };
        let width = viewport.width.min(hover_card::WIDTH);
        let pad = 16_f32.min(width / 4.);
        let measured = measure.measure_sized_text(
            content,
            style.font_size_px,
            style.line_height_px,
            style.align,
            Some(width - 2. * pad),
            style.weight,
        );
        let Some(placed) = hover_card::placement(
            to_core_rect(anchor),
            measured.size.height + 2. * pad,
            geometry::Size::new(viewport.width, viewport.height),
        ) else {
            continue;
        };
        let rect = from_core_rect(placed.rect);
        let mut panel = ctx.theme.panel_style();
        panel.padding =
            Insets::all(pad.min(((rect.size.height - style.line_height_px) / 2.).max(0.)));
        panel.corner_radius = 6_f32.min(rect.size.height / 2.).min(width / 2.);
        panel.fill = ctx.theme.tokens.card_fill;
        // #1240: the translucent `--border` over this card's own fill.
        panel.stroke.color = crate::theme::stroke_for_blend_space(
            panel.stroke.color,
            panel.fill,
            ctx.current_background,
            ctx.blend_space,
        );
        let at = ctx.scene.primitives.len();
        let part = text_smoothing::open(ctx.scene, tree.get(node));
        let inner = crate::components::popover(ctx.scene, rect, panel);
        let corner_radii = CornerRadii::all(panel.corner_radius);
        ctx.scene.push_clip_rounded(rect, corner_radii);
        ctx.scene.text(Text {
            rect: inner,
            content: content.to_owned(),
            style,
        });
        ctx.scene.pop_clip();
        text_smoothing::close(ctx.scene, part);
        painted.push((trigger, rect, inner, at));
        // This is a pointer surface, never a keyboard stop or action.
        ctx.hits.push(HitTestEntry {
            node,
            rect,
            action: None,
            disabled: false,
            corner_radii,
            clip_rect: None,
            value_rect: None,
            transform: None,
            rounded_clip: None,
        });
    }
    painted
}

#[cfg(all(test, native_shell))]
mod tests {
    use super::*;
    use mikui_core::components::{HoverCard, Mikui};
    use std::f32::consts::FRAC_PI_4;

    struct Fixture {
        core: Mikui,
        trigger: NodeId,
        parent: NodeId,
        rect: Rect,
        screen: Size,
    }

    fn fixture() -> Fixture {
        let core = Mikui::new().child(HoverCard::new("Link").content("Details"));
        let trigger = hover_card::all_trigger_ids(core.tree())[0];
        let parent = core.tree().get(trigger).unwrap().parent.unwrap();
        Fixture {
            core,
            trigger,
            parent,
            rect: Rect::new(Point::new(100., 100.), Size::new(100., 20.)),
            screen: Size::new(400., 300.),
        }
    }

    fn entry(node: NodeId, rect: Rect, disabled: bool) -> HitTestEntry {
        HitTestEntry {
            node,
            rect,
            action: None,
            disabled,
            corner_radii: CornerRadii::all(0.),
            clip_rect: None,
            value_rect: None,
            transform: None,
            rounded_clip: None,
        }
    }

    fn layouts(f: &Fixture) -> Vec<NodeLayout> {
        vec![NodeLayout {
            node: f.trigger,
            rect: f.rect,
        }]
    }

    fn top(
        f: &Fixture,
        hits: &[HitTestEntry],
        areas: &HashMap<NodeId, ScrollAreaViewport>,
        at: Point,
    ) -> Option<NodeId> {
        viewport_hit_entry(f.core.tree(), hits, &layouts(f), areas, f.screen, at).map(|e| e.node)
    }

    #[test]
    fn a_front_normal_or_inert_hit_hides_a_transformed_trigger_and_painted_priority_decides() {
        let mut f = fixture();
        assert!(f.core.tree_mut().set_scale(f.trigger, 0.5));
        let areas = HashMap::new();
        let center = f.rect.center();
        let other = f.core.tree().root();
        let trigger = entry(f.trigger, f.rect, false);
        // Scaled about its own center, the painted trigger is half the size: the layout corner is no longer over it.
        let layout_corner = Point::new(f.rect.origin.x + 2., f.rect.origin.y + 2.);
        assert_eq!(
            top(&f, std::slice::from_ref(&trigger), &areas, center),
            Some(f.trigger)
        );
        assert_eq!(
            top(&f, std::slice::from_ref(&trigger), &areas, layout_corner),
            None
        );
        // A normal entry painted later covers it; so does an inert blocker (which the caller then refuses to hover).
        for disabled in [false, true] {
            let cover = entry(
                other,
                Rect::new(Point::new(90., 90.), Size::new(120., 40.)),
                disabled,
            );
            let hits = [trigger.clone(), cover];
            let hit =
                viewport_hit_entry(f.core.tree(), &hits, &layouts(&f), &areas, f.screen, center)
                    .unwrap();
            assert_eq!((hit.node, hit.disabled), (other, disabled));
        }
        // Painted before the trigger, the same rectangle does not hide it.
        let behind = entry(
            other,
            Rect::new(Point::new(90., 90.), Size::new(120., 40.)),
            false,
        );
        assert_eq!(top(&f, &[behind, trigger], &areas, center), Some(f.trigger));
    }

    #[test]
    fn an_enclosing_clip_excludes_the_pointer_exactly_including_its_rounded_corner() {
        let mut f = fixture();
        assert!(f.core.tree_mut().set_scale(f.trigger, 0.5));
        let hits = [entry(f.trigger, f.rect, false)];
        let center = f.rect.center();
        let mut areas = HashMap::new();
        // The area covers only the left half of the trigger: the right half is clipped away, the left half stays hoverable.
        let half = Rect::new(Point::new(0., 0.), Size::new(center.x, 300.));
        areas.insert(
            f.parent,
            ScrollAreaViewport {
                rect: half,
                corner_radius: 0.,
            },
        );
        assert_eq!(
            top(&f, &hits, &areas, Point::new(center.x - 5., center.y)),
            Some(f.trigger)
        );
        assert_eq!(
            top(&f, &hits, &areas, Point::new(center.x + 5., center.y)),
            None
        );
        // A rounded mask excludes a corner its bounding rectangle would admit, at a point the trigger really covers.
        let round = Rect::new(Point::new(130., 106.), Size::new(30., 8.));
        areas.insert(
            f.parent,
            ScrollAreaViewport {
                rect: round,
                corner_radius: 4.,
            },
        );
        let corner = Point::new(130.5, 106.5);
        assert!(rect_contains_for_test(round, corner));
        assert_eq!(top(&f, &hits, &areas, corner), None);
        assert_eq!(top(&f, &hits, &areas, round.center()), Some(f.trigger));
    }

    fn rect_contains_for_test(rect: Rect, point: Point) -> bool {
        crate::types::rect_contains(rect, point)
    }

    #[test]
    fn a_rotated_trigger_is_hit_by_its_real_shape_not_its_bounding_box() {
        let mut f = fixture();
        assert!(f.core.tree_mut().set_rotation(f.trigger, FRAC_PI_4));
        let hits = [entry(f.trigger, f.rect, false)];
        let areas = HashMap::new();
        let center = f.rect.center();
        // Along the rotated long axis: inside. Off it, still inside the axis-aligned box: outside.
        assert_eq!(
            top(
                &f,
                &hits,
                &areas,
                Point::new(center.x + 20., center.y + 20.)
            ),
            Some(f.trigger)
        );
        assert_eq!(
            top(
                &f,
                &hits,
                &areas,
                Point::new(center.x + 35., center.y - 35.)
            ),
            None
        );
        let bounds = Affine2::around_pivot(center, FRAC_PI_4, 1.).transform_rect_bounds(f.rect);
        assert!(crate::types::rect_contains(
            bounds,
            Point::new(center.x + 35., center.y - 35.)
        ));
        // The placement rectangle stays a bounding box on purpose.
        let anchor = anchor_in_viewport(
            f.core.tree(),
            &hits,
            &layouts(&f),
            &HashMap::new(),
            f.trigger,
            f.screen,
        )
        .unwrap();
        assert!((anchor.size.width - bounds.size.width).abs() < 0.01);
    }
}
