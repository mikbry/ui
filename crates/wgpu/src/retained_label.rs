//! Opt-in ordinary retained Label/Text projection within #823's root bounds.
//!
//! The synthetic root must contain exactly one plain Text leaf. Render the
//! returned scene as an isolated root with the supplied system, DPR=1 and no
//! hinting, clip, transform or opacity scopes. Never splice it into a scene.
//! Every refusal returns the complete ordinary walk, including its legacy
//! measurement; no prepared glyphs escape from a rejected attempt.

use std::sync::Arc;

use mikui_core::error::MikuiError;
use mikui_runtime::{AppTree, NodeKind};
use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_text::{CompositeTextSystem, FontId, HintingMode, LayoutSpec, TextSystem};

use crate::bidi_text::{prepare_bidi_text, GuardedBidiText};
use crate::walker::{
    leading_none_line_height_px, text_font_size_px, walk_app_tree_with_snapshot,
    walk_prepared_label, PreparedLabel, WalkOptions, WalkOutput, WalkSnapshot,
};
use crate::{Primitive, Rect, WgpuRendererRegistry};

/// Actual host paint policy. Any non-default policy selects complete fallback.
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
    // Identity includes the registry instance, not merely matching FontIds.
    // Compare data addresses: coercions to dyn TextSystem in different codegen
    // units need not share a vtable even for the exact same concrete object.
    if scope.device_pixel_ratio != 1.0
        || scope.hinting != HintingMode::None
        || scope.clip.is_some()
        || !std::ptr::addr_eq(options.text_system, system.as_ref() as &dyn TextSystem)
    {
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
    let NodeKind::Text(text) = &node.kind else {
        return fallback();
    };
    if !node.children.is_empty()
        || !node.transform.is_identity()
        || tree.rich_text(node.id).is_some()
    {
        return fallback();
    }
    // Deliberately admit only normal typography, color and padding. Geometry
    // classes, unknown/responsive state, borders and tracking require fallback.
    let supported = mikui_runtime::ResolvedStyle {
        text_size: node.resolved.text_size,
        leading_none: node.resolved.leading_none,
        foreground: node.resolved.foreground,
        padding: node.resolved.padding,
        padding_x: node.resolved.padding_x,
        padding_y: node.resolved.padding_y,
        ..Default::default()
    };
    if supported != node.resolved {
        return fallback();
    }
    let size = text_font_size_px(text.variant, &node.resolved);
    let spec = LayoutSpec {
        font_size_px: size,
        line_height_px: leading_none_line_height_px(size, &node.resolved),
        ..Default::default()
    };
    let Ok(shaped) = prepare_bidi_text(
        system,
        &text.content,
        &spec,
        None,
        None,
        candidates,
        direction,
    ) else {
        return fallback();
    };
    let prepared = PreparedLabel {
        node: node.id,
        measured: shaped.layout().measured(),
        paint_runs: shaped.paint_runs(),
    };
    let (walk, snapshot) = walk_prepared_label(tree, registry, options, &prepared)?;
    let width = snapshot
        .layout
        .text_content_width_px(node.id)
        .unwrap_or(0.0);
    let Some(Primitive::PositionedText { origin, color, .. }) = walk.scene.primitives.first()
    else {
        return fallback();
    };
    // The ordinary layout's width includes recovery slack for legacy wrapping.
    // That slack cannot authorize overflow in this unwrapped projection.
    if !width.is_finite()
        || width - mikui_layout::WIDTH_RECOVERY_EPSILON_PX < prepared.measured.logical_width_px
    {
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
