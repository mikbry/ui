//! Opt-in retained Label/Text projections within #823's paint bounds.
//!
//! The root entry admits one plain Text leaf. The native app host also
//! admits one ordinary View with plain Text children. Both use a complete
//! surface scene with the same system, DPR=1, and no hinting or clip.
//! On refusal, the host uses its full ordinary measurement and paint path.

#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashMap;
use std::sync::Arc;

use mikui_core::error::MikuiError;
#[cfg(not(target_arch = "wasm32"))]
use mikui_layout::flex::column_gap_px;
use mikui_runtime::{AppTree, Node, NodeId, NodeKind, ResolvedStyle, TextProps};
use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_text::{CompositeTextSystem, FontId, HintingMode, LayoutSpec, TextSystem};

use crate::bidi_text::{prepare_bidi_text, GuardedBidiText};
use crate::walker::{
    leading_none_line_height_px, text_font_size_px, walk_app_tree_with_snapshot,
    walk_prepared_labels, PreparedLabel, WalkOptions, WalkOutput, WalkSnapshot,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::{walker::WgpuLeafMeasure, Point};
use crate::{Primitive, Rect, WgpuRendererRegistry};

/// Actual surface paint policy. Any non-default policy selects complete fallback.
#[derive(Clone, Copy, Debug)]
pub struct RootLabelScope {
    pub device_pixel_ratio: f32,
    pub hinting: HintingMode,
    pub clip: Option<Rect>,
}

impl Default for RootLabelScope {
    fn default() -> Self {
        Self {
            device_pixel_ratio: 1.0,
            hinting: HintingMode::None,
            clip: None,
        }
    }
}

/// Geometry, source mapping and accessibility layout from the same walk.
/// `shaped == None` means the complete ordinary projection was selected.
pub struct RootLabelOutput {
    pub walk: WalkOutput,
    pub snapshot: WalkSnapshot,
    pub shaped: Option<GuardedBidiText>,
}

/// Explicit opt-in; ordinary `walk_app_tree` and default widgets are unchanged.
/// Candidates select a single face for the whole original source. Font size
/// and leading come from the normal Text variant/classes, not a second style.
/// A finite fitting content width admits an unwrapped line; insufficient width
/// or final outline room reruns the whole ordinary layout and paint.
pub fn walk_root_label(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    system: Arc<CompositeTextSystem>,
    candidates: &[FontId],
    direction: ParagraphDirection,
    scope: RootLabelScope,
) -> Result<RootLabelOutput, MikuiError> {
    let fallback = || {
        let (walk, snapshot) = walk_app_tree_with_snapshot(tree, registry, options)?;
        Ok(RootLabelOutput {
            walk,
            snapshot,
            shaped: None,
        })
    };
    if !scope.admits(options, &system) {
        return fallback();
    }
    let Some(root) = tree.get(tree.root()) else {
        return fallback();
    };
    if !matches!(root.kind, NodeKind::Root)
        || root.children.len() != 1
        || !root.transform.is_identity()
        || root.resolved != Default::default()
    {
        return fallback();
    }
    let Some(node) = tree.get(root.children[0]) else {
        return fallback();
    };
    let Some(text) = plain_text(tree, node) else {
        return fallback();
    };
    let Some(shaped) = prepare_label(text, &label_spec(node, text), system, candidates, direction)
    else {
        return fallback();
    };
    let prepared = [(node.id, prepared_label(&shaped))].into();
    let (walk, snapshot) = walk_prepared_labels(tree, registry, options, &prepared)?;
    let Some(Primitive::PositionedText { origin, color, .. }) = walk.scene.primitives.first()
    else {
        return fallback();
    };
    if !line_fits(&snapshot, node.id, &shaped) {
        return fallback();
    }
    let Ok(isolated) = shaped.scene(*origin, options.viewport, *color) else {
        return fallback();
    };
    // Prove the complete ordinary paint stream is exactly the guarded root
    // scene, including origins and runs. Extra scopes/chrome never escape.
    if walk.scene != isolated {
        return fallback();
    }
    Ok(RootLabelOutput {
        walk,
        snapshot,
        shaped: Some(shaped),
    })
}

impl RootLabelScope {
    fn admits(self, options: &WalkOptions<'_>, system: &CompositeTextSystem) -> bool {
        // Compare data addresses because the same concrete object can have
        // different trait-object vtables in different codegen units.
        self.device_pixel_ratio == 1.0
            && self.hinting == HintingMode::None
            && self.clip.is_none()
            && std::ptr::addr_eq(options.text_system, system as &dyn TextSystem)
    }
}

fn plain_text<'a>(tree: &AppTree, node: &'a Node) -> Option<&'a TextProps> {
    let NodeKind::Text(text) = &node.kind else {
        return None;
    };
    let style = &node.resolved;
    let supported = ResolvedStyle {
        text_size: style.text_size,
        leading_none: style.leading_none,
        foreground: style.foreground,
        padding: style.padding,
        padding_x: style.padding_x,
        padding_y: style.padding_y,
        ..Default::default()
    };
    (node.children.is_empty()
        && node.transform.is_identity()
        && tree.rich_text(node.id).is_none()
        && supported == *style)
        .then_some(text)
}

fn label_spec(node: &Node, text: &TextProps) -> LayoutSpec {
    let size = text_font_size_px(text.variant, &node.resolved);
    LayoutSpec {
        font_size_px: size,
        line_height_px: leading_none_line_height_px(size, &node.resolved),
        ..Default::default()
    }
}

fn prepare_label(
    text: &TextProps,
    spec: &LayoutSpec,
    system: Arc<CompositeTextSystem>,
    candidates: &[FontId],
    direction: ParagraphDirection,
) -> Option<GuardedBidiText> {
    prepare_bidi_text(
        system,
        &text.content,
        spec,
        None,
        None,
        candidates,
        direction,
    )
    .ok()
}

fn prepared_label(shaped: &GuardedBidiText) -> PreparedLabel<'_> {
    PreparedLabel {
        measured: shaped.layout().measured(),
        paint_runs: shaped.paint_runs(),
    }
}

fn line_fits(snapshot: &WalkSnapshot, node: NodeId, shaped: &GuardedBidiText) -> bool {
    snapshot
        .layout
        .text_content_width_px(node)
        .is_some_and(|width| width_fits(width, shaped))
}

fn width_fits(width: f32, shaped: &GuardedBidiText) -> bool {
    // Recovery slack for legacy wrapping cannot authorize actual overflow.
    width.is_finite()
        && width - mikui_layout::WIDTH_RECOVERY_EPSILON_PX
            >= shaped.layout().measured().logical_width_px
}

/// Opt in one ordinary Label/Text under one View through
/// [`crate::WgpuApp::set_retained_view_label`]. The host draws the complete
/// scene at DPR=1 with the same text system and without hinting, external
/// clipping, transforms, or opacity. Changing the scope requires a new
/// request before the next host frame.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub struct RetainedViewLabel {
    pub node: NodeId,
    pub system: Arc<CompositeTextSystem>,
    pub candidates: Vec<FontId>,
    pub direction: ParagraphDirection,
    pub scope: RootLabelScope,
}

/// Opt in all eligible Label/Text children of one ordinary column View
/// through [`crate::WgpuApp::set_retained_view_labels`].
///
/// The host surface and tree restrictions are those of [`RetainedViewLabel`].
/// Each child tries the same ordered face candidates and paragraph direction
/// independently. A plain child whose source, outlines or final bounds refuse
/// shaping uses ordinary measurement and paint in the same frame.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub struct RetainedViewLabels {
    pub system: Arc<CompositeTextSystem>,
    pub candidates: Vec<FontId>,
    pub direction: ParagraphDirection,
    pub scope: RootLabelScope,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct ViewLabelRequest {
    pub node: Option<NodeId>,
    pub labels: RetainedViewLabels,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct ViewLabelFrame {
    pub walk: WalkOutput,
    pub snapshot: WalkSnapshot,
    pub shaped: Vec<(NodeId, GuardedBidiText)>,
}

#[cfg(not(target_arch = "wasm32"))]
impl ViewLabelRequest {
    pub(crate) fn try_walk(
        &self,
        tree: &AppTree,
        registry: &WgpuRendererRegistry,
        options: &WalkOptions<'_>,
    ) -> Option<ViewLabelFrame> {
        let labels = &self.labels;
        if !labels.scope.admits(options, &labels.system) || tree.has_windowed_rows() {
            return None;
        }
        let root = tree.get(tree.root())?;
        let &[view_id] = root.children.as_slice() else {
            return None;
        };
        if !matches!(root.kind, NodeKind::Root)
            || !root.transform.is_identity()
            || root.resolved != ResolvedStyle::default()
        {
            return None;
        }
        let view = tree.get(view_id)?;
        let NodeKind::View(props) = &view.kind else {
            return None;
        };
        let style = &view.resolved;
        let supported = ResolvedStyle {
            flex: style.flex,
            flex_column: style.flex_column,
            gap: style.gap,
            foreground: style.foreground,
            padding: style.padding,
            padding_x: style.padding_x,
            padding_y: style.padding_y,
            ..Default::default()
        };
        if props.aspect_ratio.is_some()
            || !view.transform.is_identity()
            || (style.flex && !style.flex_column)
            || supported != *style
        {
            return None;
        }
        // Validate the entire topology before shaping any child.
        let children: Vec<_> = view
            .children
            .iter()
            .map(|&id| {
                let node = tree.get(id)?;
                Some((node, plain_text(tree, node)?))
            })
            .collect::<Option<_>>()?;
        // Faces and direction are fixed for the frame. Reuse preparation
        // for identical source and metrics, while checking each origin.
        let mut prepared_sources = HashMap::new();
        let candidates: Vec<_> = children
            .into_iter()
            .map(|(node, text)| {
                if self.node.is_some_and(|id| id != node.id) {
                    return (node, None);
                }
                let spec = label_spec(node, text);
                let key = (
                    text.content.as_str(),
                    spec.font_size_px.to_bits(),
                    spec.line_height_px.to_bits(),
                );
                let shape = prepared_sources.entry(key).or_insert_with(|| {
                    prepare_label(
                        text,
                        &spec,
                        labels.system.clone(),
                        &labels.candidates,
                        labels.direction,
                    )
                });
                (node, shape.clone())
            })
            .collect();
        if candidates.iter().all(|(_, shape)| shape.is_none()) {
            return None;
        }

        // The admitted column stretches every child to the same width and
        // has no main-axis distribution. Ordinary layout gives us each
        // child's offered width and wrapped fallback height in one pass.
        // Once a child is settled, only its height affects the next origin.
        let ordinary = mikui_layout::compute_layout(
            tree,
            mikui_layout::Size::new(options.viewport.width, options.viewport.height),
            &WgpuLeafMeasure::for_walk(options),
        );
        let view_rect = ordinary.get(view_id)?;
        let (_, view_pad_y) = mikui_layout::leaf_padding_px(style);
        let gap = column_gap_px(style);
        let mut cursor_y = 0.0;
        let mut shaped = Vec::new();
        for (node, candidate) in candidates {
            let rect = ordinary.get(node.id)?;
            let width = ordinary.text_content_width_px(node.id)?;
            let (pad_x, pad_y) = mikui_layout::leaf_padding_px(&node.resolved);
            let origin = Point::new(
                rect.origin.x + pad_x,
                (view_rect.origin.y + (cursor_y + view_pad_y)) + pad_y,
            );
            let height = if let Some(shape) = candidate.filter(|shape| {
                width_fits(width, shape) && shape.ink_fits(origin, options.viewport)
            }) {
                let height = shape.layout().measured().block_height_px + pad_y * 2.0;
                shaped.push((node.id, shape));
                height
            } else {
                rect.size.height
            };
            cursor_y += height;
            cursor_y += gap;
        }
        if shaped.is_empty() {
            return None;
        }

        let prepared = shaped
            .iter()
            .map(|(id, shape)| (*id, prepared_label(shape)))
            .collect();
        let (walk, snapshot) = walk_prepared_labels(tree, registry, options, &prepared).ok()?;

        // Check the final paint stream against the guard before publishing
        // either the scene or the ordered source maps.
        let mut paint = walk.scene.primitives.iter().peekable();
        let mut selected = shaped.iter().peekable();
        for &id in &view.children {
            if selected.peek().is_some_and(|(node, _)| *node == id) {
                let (_, shape) = selected.next()?;
                let Some(Primitive::PositionedText { origin, color, .. }) = paint.peek() else {
                    return None;
                };
                let isolated = shape.scene(*origin, options.viewport, *color).ok()?;
                let span = &isolated.primitives;
                if !line_fits(&snapshot, id, shape) || !paint.by_ref().take(span.len()).eq(span) {
                    return None;
                }
            } else if !matches!(paint.next(), Some(Primitive::Text(_))) {
                return None;
            }
        }
        if paint.next().is_some() {
            return None;
        }
        Some(ViewLabelFrame {
            walk,
            snapshot,
            shaped,
        })
    }
}

#[cfg(all(test, feature = "slug", not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{components::BlendSpace, theme::WgpuTheme, walker::RETAINED_LABEL_WALKS, Size};
    use mikui_core::components::{Label, Mikui, View};

    #[test]
    fn a_thousand_labels_share_one_scene_walk() {
        let mut system = CompositeTextSystem::new();
        let face = system
            .register_sfnt_face(
                Arc::from(
                    include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf").as_slice(),
                ),
                0,
            )
            .unwrap();
        let system = Arc::new(system);
        let view = (0..1024).fold(View::new().class("p-2"), |view, _| {
            view.child(Label::new("office"))
        });
        let app = Mikui::new().child(view);
        let tree = app.tree();
        let view = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        let request = ViewLabelRequest {
            node: None,
            labels: RetainedViewLabels {
                system: system.clone(),
                candidates: vec![face],
                direction: ParagraphDirection::Auto,
                scope: RootLabelScope::default(),
            },
        };
        let scroll_offsets = Default::default();
        let options = WalkOptions {
            viewport: Size::new(512.0, 192.0),
            theme: WgpuTheme::light(),
            text_system: &*system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::SrgbDirect,
        };
        let registry = WgpuRendererRegistry::with_defaults();
        let (ordinary, baseline) = walk_app_tree_with_snapshot(tree, &registry, &options).unwrap();
        RETAINED_LABEL_WALKS.set(0);
        let frame = request.try_walk(tree, &registry, &options).unwrap();
        assert_eq!(RETAINED_LABEL_WALKS.get(), 1);

        let selected: Vec<_> = frame
            .shaped
            .iter()
            .map(|(id, shape)| {
                assert_eq!(shape.layout().source(), "office");
                *id
            })
            .collect();
        assert_eq!(selected, view.children[..8]);
        let shaped_runs: usize = frame
            .shaped
            .iter()
            .map(|(_, shape)| shape.paint_runs().len())
            .sum();
        let (positioned, fallback) = frame.walk.scene.primitives.split_at(shaped_runs);
        assert!(positioned
            .iter()
            .all(|p| matches!(p, Primitive::PositionedText { .. })));
        assert_eq!(fallback, &ordinary.scene.primitives[8..]);
        for &id in &view.children {
            assert_eq!(frame.snapshot.layout.get(id), baseline.layout.get(id));
            assert_eq!(
                frame.snapshot.layout.text_content_width_px(id),
                baseline.layout.text_content_width_px(id),
            );
        }
    }
}
