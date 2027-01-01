//! The Graphics renderer's `Icon` element (#1199): the icon's vector data
//! becomes vector-path primitives in the scene, drawn on the same `slug` lane
//! as every other vector path.
//!
//! The lane exists only under the `slug` feature. Without it [`render_icon`]
//! draws the status icons (`Icon::status`, `Icon::status_with_halo`) as fully
//! rounded quads, one per circle, and pushes no primitive for any other icon.
//!
//! The renderer parses nothing (#1250): an `Icon` carries a
//! `mikui_vector::Document` (or the typed status icon, whose document is
//! `mikui_runtime::status_document`). The layers built from a document are
//! cached on the document's `Arc` pointer, so a tree that is walked every
//! frame builds them once.
//!
//! Gradient paints are not drawn: an icon takes one colour, from the text or a
//! token. A paint that is `currentColor` in the document takes that colour; a
//! literal colour keeps its colour.

use mikui_runtime::{IconColor, IconProps, Node};

use super::{color_role_foreground, resolve_text_color, NodeLayout};
use crate::bridge::WgpuRenderCtx;
use crate::types::Rect;

#[cfg(feature = "slug")]
use {
    crate::scene::PlacedVectorPath,
    crate::types::Color,
    mikui_runtime::IconImage,
    mikui_vector::{Document, Stroke, VectorPath},
    std::collections::HashMap,
    std::sync::{Arc, Mutex, OnceLock},
};

/// How many distinct documents the layer cache keeps before it starts over.
#[cfg(feature = "slug")]
const LAYER_CACHE_LIMIT: usize = 256;

// How many times a document's layers were built on this thread, for the cache
// test. Per thread, so icon tests running in parallel do not count into it
// (`build_layers` runs on the thread that calls `layers_of`).
#[cfg(all(feature = "slug", test))]
thread_local! {
    static BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

// How many times the full cache was emptied, by any thread.
#[cfg(all(feature = "slug", test))]
static CLEARS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The paint of one layer, before the node's colour is known.
#[cfg(feature = "slug")]
#[derive(Clone, Copy, Debug, PartialEq)]
enum LayerPaint {
    /// A literal colour in the document (straight-alpha sRGB).
    Solid(Color),
    /// `currentColor`, with the element's accumulated opacity.
    Current { opacity: f32 },
}

/// One fill or one stroke, in document order.
#[cfg(feature = "slug")]
#[derive(Clone, Debug)]
struct Layer {
    path: Arc<VectorPath>,
    stroke: Option<Stroke>,
    paint: LayerPaint,
}

/// A document's layers and the box they are drawn in.
#[cfg(feature = "slug")]
#[derive(Debug)]
struct IconLayers {
    /// `(min_x, min_y, width, height)` in document units.
    view_box: (f32, f32, f32, f32),
    mirrored: bool,
    layers: Vec<Layer>,
}

#[cfg(feature = "slug")]
fn build_layers(document: &Document, mirrored: bool) -> IconLayers {
    use mikui_vector::Paint;

    #[cfg(test)]
    BUILDS.with(|builds| builds.set(builds.get() + 1));

    let view_box = match (document.view_box, document.width, document.height) {
        (Some(v), _, _) => (v.min_x, v.min_y, v.width, v.height),
        (None, Some(w), Some(h)) => (0.0, 0.0, w, h),
        _ => (0.0, 0.0, 0.0, 0.0),
    };
    let paint_of = |paint: &Paint| match paint {
        Paint::Solid(c) => Some(LayerPaint::Solid(Color::rgba(c.r, c.g, c.b, c.a))),
        Paint::CurrentColor { opacity } => Some(LayerPaint::Current { opacity: *opacity }),
        Paint::Gradient(_) => None,
    };
    let path_layer = |path: &VectorPath| {
        let mut path = path.clone();
        if mirrored {
            // Reflect the transformed source coordinates, not the authored
            // local x-axis. Placement restores the reflected view box.
            let transform = &mut path.transform;
            transform.a = -transform.a;
            transform.c = -transform.c;
            transform.tx = -transform.tx;
        }
        Arc::new(path)
    };
    let mut layers = Vec::new();
    for shape in &document.shapes {
        if let (Some(path), Some(paint)) = (&shape.fill_path, shape.fill.as_ref()) {
            if let Some(paint) = paint_of(paint) {
                layers.push(Layer {
                    path: path_layer(path),
                    stroke: None,
                    paint,
                });
            }
        }
        if let Some((stroke, paint)) = &shape.stroke {
            if let Some(paint) = paint_of(paint) {
                layers.push(Layer {
                    path: path_layer(&shape.path),
                    stroke: Some(stroke.clone()),
                    paint,
                });
            }
        }
    }
    IconLayers {
        view_box,
        mirrored,
        layers,
    }
}

/// A cached document: the `Arc` is held so its address cannot be reused by
/// another document while the entry lives.
#[cfg(feature = "slug")]
struct CacheEntry {
    _document: Arc<Document>,
    layers: Arc<IconLayers>,
}

/// The layers of `image`, built once per distinct document.
#[cfg(feature = "slug")]
fn layers_of(image: &IconImage, mirrored: bool) -> Arc<IconLayers> {
    match image {
        IconImage::Status { halo } => {
            static STATUS: [OnceLock<Arc<IconLayers>>; 2] = [OnceLock::new(), OnceLock::new()];
            Arc::clone(STATUS[usize::from(*halo)].get_or_init(|| {
                Arc::new(build_layers(&mikui_runtime::status_document(*halo), false))
            }))
        }
        IconImage::Document(document) => {
            type DocumentKey = (usize, bool);
            static CACHE: OnceLock<Mutex<HashMap<DocumentKey, CacheEntry>>> = OnceLock::new();
            let shared = document.shared();
            let key = (Arc::as_ptr(shared) as usize, mirrored);
            let mut cache = CACHE
                .get_or_init(|| Mutex::new(HashMap::new()))
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(hit) = cache.get(&key) {
                return Arc::clone(&hit.layers);
            }
            if cache.len() >= LAYER_CACHE_LIMIT {
                cache.clear();
                #[cfg(test)]
                CLEARS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            let layers = Arc::new(build_layers(document.document(), mirrored));
            cache.insert(
                key,
                CacheEntry {
                    _document: Arc::clone(shared),
                    layers: Arc::clone(&layers),
                },
            );
            layers
        }
    }
}

/// Renders [`mikui_runtime::NodeKind::Icon`]: scales the document's viewBox to
/// fit the node's square box, preserving aspect ratio and centring it, then
/// pushes one vector-path primitive per fill and per stroke.
///
/// "The text colour" is exactly what a `Text` node at this place gets:
/// [`resolve_text_color`] over the node's own class and the inherited
/// foreground. [`IconColor::Role`] is the theme token for the role, resolved
/// as a `text-*` class with that role resolves for text.
pub(super) fn render_icon(
    node: &Node,
    icon: &IconProps,
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
) {
    let current = match icon.color {
        IconColor::Text => {
            // In an attachment media tile the tile's ink is the inherited
            // foreground, so a class on the icon itself still wins.
            let inherited =
                super::conversation::media_ink(ctx, node).unwrap_or(ctx.current_foreground);
            resolve_text_color(&node.resolved, ctx.theme, inherited)
        }
        IconColor::Role(role) => color_role_foreground(role, ctx.theme),
    };
    #[cfg(feature = "slug")]
    {
        let mirrored = ctx.tree.direction(node.id) == mikui_runtime::Direction::Rtl
            && ctx
                .tree
                .presentation::<mikui_style::element::MirrorInRtl>(node.id)
                .is_some();
        push_layers(ctx.scene, &layers_of(&icon.image, mirrored), rect, current);
    }
    #[cfg(not(feature = "slug"))]
    if let Some(circles) = mikui_runtime::status_circles(&icon.image) {
        push_status_quads(ctx, circles, rect, current);
    }
    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });
}

/// Paint a button's decorative vector using its resolved foreground.
pub fn render_document(
    document: &mikui_runtime::IconDocument,
    scene: &mut crate::scene::Scene,
    rect: Rect,
    color: crate::types::Color,
) {
    #[cfg(feature = "slug")]
    push_layers(
        scene,
        &layers_of(&mikui_runtime::IconImage::Document(document.clone()), false),
        rect,
        color,
    );
    #[cfg(not(feature = "slug"))]
    let _ = (document, scene, rect, color);
}

/// Without the vector lane, each circle of a status icon is a quad whose
/// corners are rounded to its full radius, centred in the node's box.
#[cfg(not(feature = "slug"))]
fn push_status_quads(
    ctx: &mut WgpuRenderCtx<'_>,
    circles: &[(f32, f32)],
    rect: Rect,
    current: crate::types::Color,
) {
    use crate::scene::Quad;
    use crate::types::{CornerRadii, Point, Size};

    let side = rect.size.width.min(rect.size.height);
    let center_x = rect.origin.x + rect.size.width / 2.0;
    let center_y = rect.origin.y + rect.size.height / 2.0;
    for &(fraction, opacity) in circles {
        let diameter = side * fraction;
        let radius = diameter / 2.0;
        ctx.scene.quad(Quad {
            rect: Rect::new(
                Point::new(center_x - radius, center_y - radius),
                Size::new(diameter, diameter),
            ),
            fill: current.multiply_alpha(opacity),
            corner_radii: CornerRadii::all(radius),
            stroke: None,
        });
    }
}

#[cfg(feature = "slug")]
fn push_layers(scene: &mut crate::scene::Scene, parsed: &IconLayers, rect: Rect, current: Color) {
    let (min_x, min_y, vb_w, vb_h) = parsed.view_box;
    let side = rect.size.width.min(rect.size.height);
    // No viewBox and no size: one source unit is one logical pixel.
    let (scale, box_w, box_h) = if vb_w > 0.0 && vb_h > 0.0 {
        let scale = side / vb_w.max(vb_h);
        (scale, vb_w * scale, vb_h * scale)
    } else {
        (1.0, side, side)
    };
    if !(scale.is_finite() && scale > 0.0) {
        return;
    }
    let left = rect.origin.x + (rect.size.width - box_w) / 2.0;
    let top = rect.origin.y + (rect.size.height - box_h) / 2.0;
    let origin_x = if parsed.mirrored {
        left + box_w + min_x * scale
    } else {
        left - min_x * scale
    };
    let origin_px = [origin_x, top - min_y * scale];
    for layer in &parsed.layers {
        let color = match layer.paint {
            LayerPaint::Solid(color) => color,
            LayerPaint::Current { opacity } => current.multiply_alpha(opacity),
        };
        let (stroke, stroke_color, fill_color) = match &layer.stroke {
            Some(stroke) => (Some(stroke.clone()), color, None),
            None => (None, color, Some(color)),
        };
        scene.vector_path(PlacedVectorPath {
            path: Arc::clone(&layer.path),
            stroke,
            stroke_color,
            fill_color,
            origin_px,
            scale_px_per_unit: scale,
        });
    }
}

#[cfg(all(test, feature = "slug"))]
pub(super) mod tests {
    use std::collections::HashMap;

    use mikui_core::components::icon::fixture::{
        check_document, icon_fixture_tree, status_icon_fixture_tree, DECORATIVE_SIZE, NAMED_SIZE,
    };
    use mikui_core::components::{Icon, IconLabel, IconStatus, Mikui, Text, View};
    use mikui_runtime::{ColorRole, IconColor, IconProps, NodeKind, StyleClass};
    use mikui_text::BitmapTextSystem;

    use super::*;
    use crate::bridge::WgpuRendererRegistry;
    use crate::scene::Primitive;
    use crate::theme::WgpuTheme;
    use crate::types::Size;
    use crate::walker::{walk_app_tree, WalkOptions, WalkOutput};
    use crate::BlendSpace;

    fn walk_with(core: &Mikui, theme: WgpuTheme) -> WalkOutput {
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        walk_app_tree(core.tree(), &registry, &options).expect("walk")
    }

    /// A square scene of `side` logical pixels holding what the walker draws
    /// for a status icon (`IconStatus::Ok`, default theme) of `diameter`
    /// pixels centred in it: one vector-path primitive, a filled circle. The
    /// GPU tests of the vector-path lane draw it; the walker, not a scene
    /// function, places the circle.
    pub(crate) fn status_circle_scene(side: u32, diameter: u32) -> crate::scene::Scene {
        let core = Mikui::new().child(
            View::new()
                .class(format!(
                    "flex items-center justify-center w-{0} h-{0}",
                    side / 4
                ))
                .child(Icon::status(IconStatus::Ok, IconLabel::Decorative).size(diameter)),
        );
        let out = walk_with(&core, WgpuTheme::default());
        let mut scene = crate::scene::Scene::new(Size::new(side as f32, side as f32));
        let paths = vector_paths(&out);
        assert_eq!(paths.len(), 1, "a status icon is one filled circle");
        let (x0, y0, x1, y1) = screen_bounds(paths[0]);
        let half = side as f32 / 2.0;
        let radius = diameter as f32 / 2.0;
        for (got, want) in [
            (x0, half - radius),
            (y0, half - radius),
            (x1, half + radius),
            (y1, half + radius),
        ] {
            assert!(
                (got - want).abs() < 0.01,
                "circle at {:?}",
                (x0, y0, x1, y1)
            );
        }
        scene.vector_path(paths[0].clone());
        scene
    }

    fn vector_paths(out: &WalkOutput) -> Vec<&PlacedVectorPath> {
        out.scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::VectorPath(path) => Some(path),
                _ => None,
            })
            .collect()
    }

    fn icon_nodes(core: &Mikui) -> Vec<mikui_runtime::NodeId> {
        core.tree()
            .nodes()
            .filter(|node| matches!(node.kind, NodeKind::Icon(_)))
            .map(|node| node.id)
            .collect()
    }

    fn rect_of(out: &WalkOutput, id: mikui_runtime::NodeId) -> Rect {
        out.layouts
            .iter()
            .find(|layout| layout.node == id)
            .expect("icon is laid out")
            .rect
    }

    /// The path's bounds on screen, in logical pixels.
    fn screen_bounds(path: &PlacedVectorPath) -> (f32, f32, f32, f32) {
        let b = path.path.bounds;
        let corners = [
            (b.min.x, b.min.y),
            (b.max.x, b.min.y),
            (b.min.x, b.max.y),
            (b.max.x, b.max.y),
        ]
        .map(|(x, y)| {
            let p = path
                .path
                .transform
                .transform_point(mikui_vector::Vec2::new(x, y));
            (
                path.origin_px[0] + p.x * path.scale_px_per_unit,
                path.origin_px[1] - p.y * path.scale_px_per_unit,
            )
        });
        let xs = corners.map(|c| c.0);
        let ys = corners.map(|c| c.1);
        (
            xs.iter().copied().fold(f32::MAX, f32::min),
            ys.iter().copied().fold(f32::MAX, f32::min),
            xs.iter().copied().fold(f32::MIN, f32::max),
            ys.iter().copied().fold(f32::MIN, f32::max),
        )
    }

    #[test]
    fn acceptance_1_the_fixture_tree_draws_vector_paths_inside_each_icon_rect() {
        let core = icon_fixture_tree();
        let out = walk_with(&core, WgpuTheme::light());
        let ids = icon_nodes(&core);
        assert_eq!(ids.len(), 2);
        let paths = vector_paths(&out);
        assert_eq!(paths.len(), 2, "one stroked path per fixture icon");
        for (id, size) in ids.into_iter().zip([NAMED_SIZE, DECORATIVE_SIZE]) {
            let rect = rect_of(&out, id);
            assert_eq!(rect.size, Size::new(size as f32, size as f32));
        }
        // Scene order is tree order: the named icon, then the decorative one.
        for (path, id) in paths.iter().zip(icon_nodes(&core)) {
            let rect = rect_of(&out, id);
            let (x0, y0, x1, y1) = screen_bounds(path);
            let eps = 0.01;
            assert!(
                x0 >= rect.origin.x - eps
                    && y0 >= rect.origin.y - eps
                    && x1 <= rect.origin.x + rect.size.width + eps
                    && y1 <= rect.origin.y + rect.size.height + eps,
                "{:?} outside {rect:?}",
                (x0, y0, x1, y1)
            );
            assert!(path.stroke.is_some(), "the fixture icons are stroked");
        }
    }

    /// An attachment's icon media is a tile that keeps its size; a small icon
    /// is drawn at `Icon::size`, centred in it.
    #[test]
    fn an_attachment_media_tile_keeps_its_size_around_a_small_icon() {
        use mikui_core::components::{Attachment, AttachmentGroup};
        let core = Mikui::new().child(
            AttachmentGroup::new().child(
                Attachment::new("Report")
                    .icon(Icon::from_document(check_document(), IconLabel::Decorative).size(16)),
            ),
        );
        let out = walk_with(&core, WgpuTheme::light());
        let tile = core
            .tree()
            .nodes()
            .find(|n| {
                n.class.conversation()
                    == Some(
                        mikui_runtime::conversation::ConversationSlot::AttachmentMedia {
                            image: false,
                        },
                    )
            })
            .expect("media tile");
        let tile_rect = rect_of(&out, tile.id);
        assert_eq!(tile_rect.size, Size::new(40.0, 40.0));
        let icon = icon_nodes(&core)[0];
        let icon_rect = rect_of(&out, icon);
        assert_eq!(icon_rect.size, Size::new(16.0, 16.0));
        let eps = 0.01;
        assert!(
            (icon_rect.origin.x - (tile_rect.origin.x + 12.0)).abs() < eps
                && (icon_rect.origin.y - (tile_rect.origin.y + 12.0)).abs() < eps,
            "icon {icon_rect:?} not centred in {tile_rect:?}"
        );
        let paths = vector_paths(&out);
        assert_eq!(paths.len(), 1);
        let (x0, y0, x1, y1) = screen_bounds(paths[0]);
        assert!(
            x0 >= icon_rect.origin.x - eps
                && y0 >= icon_rect.origin.y - eps
                && x1 <= icon_rect.origin.x + 16.0 + eps
                && y1 <= icon_rect.origin.y + 16.0 + eps
        );
        // The tile's own background quad is the full tile.
        assert!(out.scene.primitives.iter().any(|p| matches!(
            p,
            Primitive::Quad(q) if q.rect == tile_rect
        )));
    }

    /// An icon that follows the text colour in an attachment media tile takes
    /// the tile's ink: the destructive token when the attachment failed, as
    /// the tile's text did before icons.
    #[test]
    fn an_attachment_media_icon_takes_the_error_ink_when_the_attachment_failed() {
        use mikui_core::components::{Attachment, AttachmentGroup, AttachmentState};
        let theme = WgpuTheme::light();
        for (state, class, want) in [
            (AttachmentState::Error, "", theme.tokens.destructive),
            (AttachmentState::Done, "", theme.tokens.body_foreground),
            // A class on the icon itself still wins over the tile's ink.
            (
                AttachmentState::Done,
                "text-destructive",
                theme.tokens.destructive,
            ),
        ] {
            let core = Mikui::new().child(
                AttachmentGroup::new().child(
                    Attachment::new("Report").state(state).icon(
                        Icon::from_document(check_document(), IconLabel::Decorative)
                            .size(16)
                            .class(class),
                    ),
                ),
            );
            let out = walk_with(&core, theme);
            let paths = vector_paths(&out);
            assert_eq!(paths.len(), 1);
            let got = paths[0].fill_color.unwrap_or(paths[0].stroke_color);
            assert_eq!(got, want, "{state:?} {class:?}");
        }
    }

    /// The Graphics half of acceptance 1 of #1200: each state of the status
    /// icon, from the shared tree, fills its circle with the theme token of
    /// its state, in the light and the dark theme; the halo icon's outer
    /// circle is that colour at 35 % alpha.
    #[test]
    fn acceptance_1_each_status_icon_state_fills_a_circle_with_its_theme_token() {
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let core = status_icon_fixture_tree();
            let out = walk_with(&core, theme);
            let ids = icon_nodes(&core);
            assert_eq!(ids.len(), 5);
            let paths = vector_paths(&out);
            // Four plain states, then the halo icon (outer ring, inner circle).
            assert_eq!(paths.len(), 6);
            let tokens = [
                theme.tokens.success,
                theme.tokens.warning,
                theme.tokens.destructive,
                theme.tokens.muted_foreground,
            ];
            for (index, token) in tokens.into_iter().enumerate() {
                let rect = rect_of(&out, ids[index]);
                assert_eq!(rect.size, Size::new(6.0, 6.0));
                assert_eq!(paths[index].fill_color, Some(token), "state {index}");
                assert!(paths[index].stroke.is_none(), "a status icon is filled");
                let (x0, y0, x1, y1) = screen_bounds(paths[index]);
                let eps = 0.01;
                assert!(
                    (x0 - rect.origin.x).abs() < eps
                        && (y0 - rect.origin.y).abs() < eps
                        && (x1 - x0 - 6.0).abs() < eps
                        && (y1 - y0 - 6.0).abs() < eps,
                    "state {index}: circle {:?} in {rect:?}",
                    (x0, y0, x1, y1)
                );
            }
            // Four colours, all different: the states are told apart.
            for a in 0..4 {
                for b in a + 1..4 {
                    assert_ne!(paths[a].fill_color, paths[b].fill_color);
                }
            }
            let halo_rect = rect_of(&out, ids[4]);
            assert_eq!(halo_rect.size, Size::new(9.0, 9.0));
            assert_eq!(
                paths[4].fill_color,
                Some(theme.tokens.success.multiply_alpha(0.35))
            );
            assert_eq!(paths[5].fill_color, Some(theme.tokens.success));
            let (ox0, _, ox1, _) = screen_bounds(paths[4]);
            let (ix0, _, ix1, _) = screen_bounds(paths[5]);
            assert!((ox1 - ox0 - 9.0).abs() < 0.01, "the ring fills the box");
            assert!((ix1 - ix0 - 6.0).abs() < 0.01, "the circle keeps its size");
        }
        assert_ne!(
            WgpuTheme::light().tokens.destructive,
            WgpuTheme::dark().tokens.destructive,
            "the destructive state follows the theme"
        );
    }

    #[test]
    fn the_status_circle_scene_helper_centres_one_vector_circle() {
        let scene = status_circle_scene(32, 8);
        assert_eq!(scene.primitives.len(), 1);
        assert!(matches!(&scene.primitives[0], Primitive::VectorPath(_)));
    }

    #[test]
    fn acceptance_1_the_icon_carries_the_files_caps_and_joins() {
        let core = icon_fixture_tree();
        let out = walk_with(&core, WgpuTheme::light());
        let stroke = vector_paths(&out)[0].stroke.clone().unwrap();
        assert_eq!(stroke.cap, mikui_vector::LineCap::Round);
        assert_eq!(stroke.join, mikui_vector::LineJoin::Round);
        assert_eq!(stroke.width_px, 2.0);
    }

    fn icon_color(core: &Mikui, theme: WgpuTheme) -> Color {
        let out = walk_with(core, theme);
        vector_paths(&out)[0].stroke_color
    }

    fn text_color(core: &Mikui, theme: WgpuTheme) -> Color {
        let out = walk_with(core, theme);
        out.scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t.style.color),
                _ => None,
            })
            .expect("a text primitive")
    }

    fn icon(color: IconColor) -> Icon {
        Icon::from_document(check_document(), IconLabel::Decorative)
            .size(24)
            .color(color)
    }

    #[test]
    fn acceptance_3_icon_without_a_colour_follows_the_text_colour_at_its_place() {
        for (class, theme) in [
            ("text-muted-foreground", WgpuTheme::light()),
            ("text-muted-foreground", WgpuTheme::dark()),
            ("", WgpuTheme::light()),
            ("", WgpuTheme::dark()),
        ] {
            let core = Mikui::new().child(
                View::new()
                    .class(class)
                    .child(Text::new("label"))
                    .child(icon(IconColor::Text)),
            );
            let text = text_color(&core, theme);
            assert_eq!(icon_color(&core, theme), text, "class {class:?}");
            if !class.is_empty() {
                assert_eq!(text, theme.tokens.muted_foreground);
            }
        }
    }

    #[test]
    fn acceptance_3_a_class_on_the_icon_itself_sets_the_text_colour_like_it_does_for_text() {
        let core = Mikui::new().child(
            View::new()
                .child(Text::new("label").class("text-destructive"))
                .child(icon(IconColor::Text).class("text-destructive")),
        );
        let theme = WgpuTheme::light();
        assert_eq!(icon_color(&core, theme), text_color(&core, theme));
    }

    #[test]
    fn acceptance_3_a_token_colour_follows_the_theme_in_light_and_dark() {
        let core = Mikui::new().child(
            View::new()
                .class("text-muted-foreground")
                .child(icon(IconColor::Role(ColorRole::Destructive))),
        );
        let light = icon_color(&core, WgpuTheme::light());
        let dark = icon_color(&core, WgpuTheme::dark());
        assert_eq!(light, WgpuTheme::light().tokens.destructive);
        assert_eq!(dark, WgpuTheme::dark().tokens.destructive);
        assert_ne!(light, dark, "the token differs between the two themes");
    }

    #[test]
    fn a_literal_colour_in_the_file_keeps_the_files_colour() {
        let source = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><path d="M0 0h8v8z" fill="#ff0000"/></svg>"##;
        let core = Mikui::new().child(Icon::from_document(
            mikui_svg::parse_svg(source).unwrap(),
            IconLabel::Decorative,
        ));
        let out = walk_with(&core, WgpuTheme::light());
        let paths = vector_paths(&out);
        assert_eq!(paths[0].fill_color, Some(Color::rgba(1.0, 0.0, 0.0, 1.0)));
        assert!(paths[0].stroke.is_none());
    }

    #[test]
    fn a_document_without_shapes_draws_nothing_and_does_not_panic() {
        let mut app_tree = mikui_runtime::AppTree::new();
        let root = app_tree.root();
        let id = app_tree.push_icon_unchecked(
            root,
            IconProps {
                image: IconImage::Document(
                    mikui_vector::Document {
                        width: None,
                        height: None,
                        view_box: None,
                        shapes: vec![],
                    }
                    .into(),
                ),
                size: 20,
                color: IconColor::Text,
                label: IconLabel::Decorative,
                fallback: '*',
            },
            StyleClass::from_str(""),
        );
        let core = Mikui::with_tree(app_tree);
        let out = walk_with(&core, WgpuTheme::light());
        assert!(vector_paths(&out).is_empty());
        assert_eq!(rect_of(&out, id).size, Size::new(20.0, 20.0));
    }

    #[test]
    fn a_directional_icon_repaints_when_its_ancestor_changes_direction() {
        use mikui_runtime::Direction;
        use mikui_style::element::MirrorInRtl;
        use mikui_vector::PathCommand;

        let mut core = Mikui::new().child(View::new().direction(Direction::Ltr).child(
            Icon::from_document(
                mikui_core::components::icon::glyph::chevron_document(true),
                IconLabel::Decorative,
            ),
        ));
        let parent = core.tree().get(core.tree().root()).unwrap().children[0];
        let icon = core.tree().get(parent).unwrap().children[0];
        core.tree_mut().set_presentation(icon, MirrorInRtl);
        let tip_offset = |out: &WalkOutput| {
            let paths = vector_paths(out);
            let [path] = paths[..] else {
                panic!("expected one chevron stroke")
            };
            let PathCommand::LineTo(tip) = path.path.commands[1] else {
                panic!("expected the chevron tip")
            };
            let x = path.origin_px[0]
                + path.path.transform.transform_point(tip).x * path.scale_px_per_unit;
            x - rect_of(out, icon).center().x
        };
        let ltr = tip_offset(&walk_with(&core, WgpuTheme::light()));
        assert!(ltr < 0.);
        assert!(core.tree_mut().set_direction(parent, Some(Direction::Rtl)));
        let rtl = tip_offset(&walk_with(&core, WgpuTheme::light()));
        assert_eq!(rtl, -ltr);
        assert!(core.tree_mut().set_direction(parent, None));
        assert_eq!(tip_offset(&walk_with(&core, WgpuTheme::light())), ltr);
    }

    #[test]
    fn the_layer_cache_returns_the_same_layers_for_the_same_document() {
        let source = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 31 31"><path d="M1 1h5" stroke="currentColor"/></svg>"#;
        // The cache is shared and emptied when full. An attempt during which
        // another test filled it says nothing, so it is made again.
        let (builds, first, second) = loop {
            let clears = CLEARS.load(std::sync::atomic::Ordering::SeqCst);
            // A new document each time, which no attempt has cached.
            let image = IconImage::Document(mikui_svg::parse_svg(source).unwrap().into());
            let builds = BUILDS.with(std::cell::Cell::get);
            let first = layers_of(&image, false);
            // Another test building icons meanwhile (the suite runs in
            // parallel) does not count into this test's builds.
            std::thread::spawn(move || {
                let elsewhere = IconImage::Document(mikui_svg::parse_svg(source).unwrap().into());
                layers_of(&elsewhere, false);
            })
            .join()
            .unwrap();
            let second = layers_of(&image.clone(), false);
            if CLEARS.load(std::sync::atomic::Ordering::SeqCst) == clears {
                break (builds, first, second);
            }
        };
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(
            BUILDS.with(std::cell::Cell::get) - builds,
            1,
            "built once for a document and its clone"
        );
        // An equal document at another address is its own entry.
        let other = IconImage::Document(mikui_svg::parse_svg(source).unwrap().into());
        assert!(!Arc::ptr_eq(&first, &layers_of(&other, false)));
        // The status icons are built once, whatever the node.
        let status = IconImage::Status { halo: true };
        assert!(Arc::ptr_eq(
            &layers_of(&status, false),
            &layers_of(&status, false)
        ));
    }
}

#[cfg(all(test, not(feature = "slug")))]
mod no_slug_tests {
    use mikui_core::components::icon::fixture::{icon_fixture_tree, status_icon_fixture_tree};
    use mikui_runtime::NodeKind;

    use crate::scene::{Primitive, Quad};
    use crate::theme::WgpuTheme;
    use crate::types::Size;
    use crate::walker::test_walk;

    fn quads(out: &crate::walker::WalkOutput) -> Vec<&Quad> {
        out.scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) => Some(q),
                _ => None,
            })
            .collect()
    }

    /// The Graphics half of acceptance 1 of #1200 without the vector lane:
    /// each state of the shared status tree is a fully rounded quad filling
    /// the icon's box in its theme token; the halo icon is a 9-pixel ring at
    /// 35 % alpha behind the 6-pixel circle.
    #[test]
    fn acceptance_1_each_status_icon_state_is_a_rounded_quad_without_slug() {
        let core = status_icon_fixture_tree();
        let out = test_walk(&core);
        let theme = WgpuTheme::default();
        let ids: Vec<_> = core
            .tree()
            .nodes()
            .filter(|n| matches!(n.kind, NodeKind::Icon(_)))
            .map(|n| n.id)
            .collect();
        assert_eq!(ids.len(), 5);
        let rect_of = |id| {
            out.layouts
                .iter()
                .find(|l| l.node == id)
                .expect("icon is laid out")
                .rect
        };
        let quads = quads(&out);
        assert_eq!(quads.len(), 6, "four circles, then the halo's two");
        let tokens = [
            theme.tokens.success,
            theme.tokens.warning,
            theme.tokens.destructive,
            theme.tokens.muted_foreground,
        ];
        for (index, token) in tokens.into_iter().enumerate() {
            let quad = quads[index];
            assert_eq!(quad.rect, rect_of(ids[index]), "state {index}");
            assert_eq!(quad.rect.size, Size::new(6.0, 6.0));
            assert_eq!(quad.fill, token, "state {index}");
            assert_eq!(quad.corner_radii.top_left, 3.0);
            assert!(quad.stroke.is_none());
        }
        let halo_rect = rect_of(ids[4]);
        let (ring, circle) = (quads[4], quads[5]);
        assert_eq!(ring.rect, halo_rect);
        assert_eq!(ring.rect.size, Size::new(9.0, 9.0));
        assert_eq!(ring.fill, theme.tokens.success.multiply_alpha(0.35));
        assert_eq!(ring.corner_radii.top_left, 4.5);
        assert_eq!(circle.rect.size, Size::new(6.0, 6.0));
        assert_eq!(circle.fill, theme.tokens.success);
        assert_eq!(
            (circle.rect.origin.x, circle.rect.origin.y),
            (halo_rect.origin.x + 1.5, halo_rect.origin.y + 1.5),
            "the circle is centred in the ring"
        );
    }

    #[test]
    fn other_icons_still_draw_nothing_without_slug() {
        let out = test_walk(&icon_fixture_tree());
        assert!(quads(&out).is_empty());
    }
}
