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
use mikui_runtime::{AppTree, Node, NodeId, NodeKind, ResolvedStyle, TextProps};
use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_text::{CompositeTextSystem, FontId, HintingMode, LayoutSpec, TextSystem};

use crate::bidi_text::{prepare_bidi_text, GuardedBidiText};
use crate::walker::{
    leading_none_line_height_px, text_font_size_px, walk_app_tree_with_snapshot,
    walk_prepared_labels, PreparedLabel, WalkOptions, WalkOutput, WalkSnapshot,
};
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
    let Some(shaped) = prepare_label(node, text, system, candidates, direction) else {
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

fn prepare_label(
    node: &Node,
    text: &TextProps,
    system: Arc<CompositeTextSystem>,
    candidates: &[FontId],
    direction: ParagraphDirection,
) -> Option<GuardedBidiText> {
    let size = text_font_size_px(text.variant, &node.resolved);
    let spec = LayoutSpec {
        font_size_px: size,
        line_height_px: leading_none_line_height_px(size, &node.resolved),
        ..Default::default()
    };
    prepare_bidi_text(
        system,
        &text.content,
        &spec,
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
    // Recovery slack for legacy wrapping cannot authorize actual overflow.
    snapshot
        .layout
        .text_content_width_px(node)
        .is_some_and(|width| {
            width.is_finite()
                && width - mikui_layout::WIDTH_RECOVERY_EPSILON_PX
                    >= shaped.layout().measured().logical_width_px
        })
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
        let mut shaped: HashMap<_, _> = children
            .into_iter()
            .filter(|(node, _)| self.node.is_none_or(|id| id == node.id))
            .filter_map(|(node, text)| {
                let shape = prepare_label(
                    node,
                    text,
                    labels.system.clone(),
                    &labels.candidates,
                    labels.direction,
                )?;
                Some((node.id, shape))
            })
            .collect();

        'layout: while !shaped.is_empty() {
            let prepared = shaped
                .iter()
                .map(|(&id, shape)| (id, prepared_label(shape)))
                .collect();
            let (walk, snapshot) = walk_prepared_labels(tree, registry, options, &prepared).ok()?;

            // Prove the complete paint stream in child order. A plain
            // fallback child contributes one Text. A shaped child must
            // contribute exactly its guarded positioned span.
            let mut paint = walk.scene.primitives.iter().peekable();
            for &id in &view.children {
                let Some(shape) = shaped.get(&id) else {
                    if !matches!(paint.next(), Some(Primitive::Text(_))) {
                        return None;
                    }
                    continue;
                };
                let Some(Primitive::PositionedText { origin, color, .. }) = paint.peek() else {
                    return None;
                };
                let isolated = shape.scene(*origin, options.viewport, *color).ok();
                let Some(isolated) = isolated.filter(|_| line_fits(&snapshot, id, shape)) else {
                    // This child's ordinary height can move later labels.
                    // Recheck them at their new origins before committing.
                    shaped.remove(&id);
                    continue 'layout;
                };
                let span = &isolated.primitives;
                if !paint.by_ref().take(span.len()).eq(span) {
                    return None;
                }
            }
            if paint.next().is_some() {
                return None;
            }
            return Some(ViewLabelFrame {
                walk,
                snapshot,
                shaped: view
                    .children
                    .iter()
                    .filter_map(|&id| Some((id, shaped.remove(&id)?)))
                    .collect(),
            });
        }
        None
    }
}
