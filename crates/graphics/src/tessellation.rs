//! Scene → triangle tessellation.
//!
//! Text rasterization is delegated to an [`Arc<dyn TextSystem>`] from
//! [`mikui_text`]; this module no longer owns the 5×7 bitmap table. The
//! tessellator asks the text system to lay out each `Text` primitive into
//! [`LayoutRun`]s, then rasterizes each glyph into an `Alpha` `GlyphImage`
//! and emits one quad per non-zero source pixel.

use std::f32::consts::PI;

use mikui_text::{
    BitmapTextSystem, FontId, GlyphFormat, HintingMode, LayoutSpec, TextAlign as MikuiTextAlign,
    TextSystem, VariationSettings, GLYPH_CELL_HEIGHT_PX, REFERENCE_FONT_SIZE_PX,
};

use crate::types::{
    ActiveTransform, Color, CornerRadii, FontFaceId, FontWeight, GuiTriangle, Icon, Point,
    Primitive, Quad, QuadAA, Rect, Scene, Shadow, Size, Text, TextAlign, TextStyle,
};

/// Number of straight-line segments approximating each 90° corner arc of a
/// rounded rect for shadow bands and backdrop clip geometry.
pub(crate) const CORNER_ARC_SEGMENTS: usize = 8;

/// Analytic-AA feather width, in local-pixel units, the rounded-rect
/// fill/stroke geometry below pads its bounding quad by (#496) — enough
/// room for the SDF's feather to have real geometry to shade on its
/// outward half, not just the SDF's own zero level set. The feather's
/// actual on-screen *width* is controlled by `ui_triangles.wgsl`'s
/// `fwidth`-based divisor, not by this constant; this is purely a CPU-side
/// geometry margin, sized to stay ≥ 1 physical pixel at any device pixel
/// ratio ≥ 1.
pub(crate) const QUAD_AA_FEATHER_PX: f32 = 1.0;

/// Round `value_px` to the nearest physical pixel at `device_pixel_ratio`,
/// then convert back to logical pixels. A local copy of the same snap used
/// by `mikui-vector2d-wgpu`'s Slug lane (Phase 3) — duplicated rather than
/// shared across crates because this module has no `slug`-feature
/// dependency on that crate, and the function is two lines.
fn snap_to_physical_pixel(value_px: f32, device_pixel_ratio: f32) -> f32 {
    (value_px * device_pixel_ratio).round() / device_pixel_ratio.max(f32::EPSILON)
}

pub fn tessellate_scene(scene: &Scene) -> Vec<GuiTriangle> {
    let system = BitmapTextSystem::new();
    tessellate_scene_with_text(scene, &system)
}

/// Tessellate `scene` using an explicit text system. Renderers that hold
/// their own `Arc<dyn TextSystem>` (so they can swap implementations
/// between sprints) call this directly rather than the convenience wrapper.
/// `device_pixel_ratio` is `1.0` (no logical/physical split) — callers with
/// a real per-frame DPR use [`tessellate_primitives`] directly, as the
/// windowed `Renderer::render` does.
pub fn tessellate_scene_with_text(scene: &Scene, text_system: &dyn TextSystem) -> Vec<GuiTriangle> {
    tessellate_primitives(&scene.primitives, text_system, 1.0)
}

/// Tessellate a contiguous slice of primitives. The ordered render path (#66)
/// calls this per [`crate::RenderCommand`] run so each command's geometry is
/// emitted in scene order; `tessellate_scene_with_text` is the whole-scene
/// convenience over the full primitive list.
///
/// `device_pixel_ratio` is the frame's physical-pixels-per-logical-pixel
/// ratio (`1.0` when the caller's pixel space has no logical/physical
/// split) — every bitmap glyph position is snapped to the device-pixel grid
/// (#157 Phase 4 variant B, Codex plan step 8: "snap every glyph to device
/// pixels" — unconditional, unlike Phase 3's Slug baseline snap, which
/// gates on a small-text threshold specifically to protect Phase 1/2's
/// large-text adapter-parity fixtures; the bitmap lane has no equivalent
/// large-text case to protect, since it carries no adapter-comparison
/// fixtures at all). This function re-tessellates fresh from the
/// declarative `Scene` on every call (the windowed renderer calls it once
/// per frame), so — unlike Phase 3's first, reverted cut of the Slug
/// baseline snap — there is no scene-construction-time caching for a DPI
/// change to go stale against.
pub fn tessellate_primitives(
    primitives: &[Primitive],
    text_system: &dyn TextSystem,
    device_pixel_ratio: f32,
) -> Vec<GuiTriangle> {
    tessellate_primitives_with_scale(primitives, text_system, device_pixel_ratio, 1.0)
}

/// `rect` with each edge on the nearest device pixel, halves upwards; `None`
/// for a box thinner than a pixel, which would vanish.
pub(crate) fn snap_box(rect: Rect, ratio_x: f32, ratio_y: f32) -> Option<Rect> {
    let snap = |value: f32, ratio: f32| (value * ratio + 0.5).floor() / ratio;
    let (left, top) = (snap(rect.origin.x, ratio_x), snap(rect.origin.y, ratio_y));
    let width = snap(rect.width_end(), ratio_x) - left;
    let height = snap(rect.height_end(), ratio_y) - top;
    (width > 0. && height > 0.).then(|| Rect::new(Point::new(left, top), Size::new(width, height)))
}

/// Puts every stroked quad, a border or a ring, on whole device pixels as a
/// browser does: each edge goes to the nearest one, halves upwards. Without it
/// a 1 px border at a fractional place covers two rows of pixels, each in part.
///
/// A ring of a moving width ends on a box's edge. Where that inner edge was on
/// a whole pixel, the width follows the outer edge so that it stays there.
///
/// Fills without a stroke keep their place, so that what moves stays smooth,
/// and so does everything under a transform.
pub(crate) fn snap_stroked_quads<'a>(
    primitives: &'a [Primitive],
    ratio_x: f32,
    ratio_y: f32,
    transform: Option<&ActiveTransform>,
) -> std::borrow::Cow<'a, [Primitive]> {
    let stroked =
        |primitive: &Primitive| matches!(primitive, Primitive::Quad(q) if q.stroke.is_some());
    if transform.is_some_and(|t| !t.affine.is_identity()) || !primitives.iter().any(stroked) {
        return primitives.into();
    }
    primitives
        .iter()
        .map(|primitive| match primitive {
            Primitive::Quad(quad) if quad.stroke.is_some() => {
                let rect = quad.rect;
                let Some(snapped) = snap_box(rect, ratio_x, ratio_y) else {
                    return primitive.clone();
                };
                let left = snapped.origin.x;
                let stroke = quad.stroke.map(|mut stroke| {
                    let inner_x = (rect.origin.x + stroke.width) * ratio_x;
                    let inner_y = (rect.origin.y + stroke.width) * ratio_y;
                    let whole = |value: f32| (value - value.round()).abs() < 0.01;
                    let kept = inner_x.round() / ratio_x - left;
                    // At rest a width is whole, and equal boxes keep equal borders.
                    let moving = !whole(stroke.width);
                    if moving && whole(inner_x) && whole(inner_y) && kept > 0. {
                        stroke.width = kept;
                    }
                    stroke
                });
                Primitive::Quad(Quad {
                    rect: snapped,
                    stroke,
                    ..*quad
                })
            }
            other => other.clone(),
        })
        .collect::<Vec<_>>()
        .into()
}

/// [`tessellate_primitives`], plus `node_scale` — the *external* active
/// transform's own uniform scale factor a caller has already decomposed
/// outside this function (#267 review follow-up), `1.0` for every
/// pre-#267 caller. This crate's own `render::mod.rs`/`render::embedded.rs`
/// dispatch report theirs here, since they split a scene's primitives into
/// per-`RenderCommand` ranges and never hand this function a slice
/// containing a `Primitive::PushTransform`/`PopTransform` marker in the
/// first place. The public ADR-0006 escape hatch above instead hands this
/// function the *whole*, marker-bearing scene — it tracks its own internal
/// transform stack (below) and composes *that* scale into the per-
/// primitive feather alongside this parameter, rather than reporting one
/// up front; see `transform_stack`'s own doc comment for why a per-triangle
/// transform, not a single value, is what that case actually needs. A
/// rounded
/// `Quad`'s fill/stroke geometry is padded by [`QUAD_AA_FEATHER_PX`] logical
/// pixels so `ui_triangles.wgsl`'s SDF coverage test has real geometry to
/// feather into — sized to stay >= 1 physical pixel at device pixel ratio
/// 1 with no active transform, the only case that padding amount was ever
/// computed for. `render::mod.rs::gui_vertices`/`render::embedded`'s own
/// `gui_vertices` call then apply the active transform's `affine` to
/// *every* vertex position, padding corners included, strictly after this
/// function returns — a `node_scale` below `1.0` (or a device pixel ratio
/// below `1.0`) shrinks that already-fixed padding right along with the
/// shape itself, so a pixel just outside the unpadded rect that should
/// still get partial coverage can fall outside the padded geometry
/// entirely, with no fragment invocation there at all to shade it (not a
/// quantization error — a hard, silent clip of real partial coverage).
/// `feather_px` below restores the padding to what it must be in *local*
/// (pre-transform, pre-DPR) space so that, after both factors are applied,
/// the net on-screen margin lands back at the original 1-physical-pixel
/// target: dividing by `device_pixel_ratio * node_scale` is exactly the
/// inverse of what both factors do to it downstream. `.max(1e-4)` keeps
/// this finite at `node_scale == 0.0` (`set_scale(node, 0.0)`) — an
/// unguarded `1.0 / 0.0` would feed `f32::INFINITY` into `Rect::expand`,
/// and a zero-scale `Affine2::apply` on an infinite coordinate is `0.0 *
/// f32::INFINITY == NaN`, not the collapsed-to-a-point vertex a zero-scale
/// node should produce. `.max(QUAD_AA_FEATHER_PX)` never *shrinks* the
/// margin below what every pre-#267 caller already shipped and tested
/// against (a scale/DPR product above `1.0` would otherwise narrow it,
/// which is harmless for correctness but an unnecessary behavior change
/// with no bug to fix) — the same floor `render::shadow::shadow_vertices`'s
/// own analogous margin already applies for the same reason.
pub(crate) fn tessellate_primitives_with_scale(
    primitives: &[Primitive],
    text_system: &dyn TextSystem,
    device_pixel_ratio: f32,
    node_scale: f32,
) -> Vec<GuiTriangle> {
    let mut triangles = Vec::new();
    // #504 sixth follow-up review: the real (GPU) render path never hands
    // this function a slice containing `PushClip`/`PopClip` — `render::
    // mod.rs`'s own command dispatch consumes those markers itself, driving
    // the GPU scissor rect directly, and never coalesces a `Clip` command
    // with an adjacent drawable lane (see that module's own `clip_stack`
    // doc), so every slice it passes here is already clip-marker-free. This
    // stack only activates for a caller that hands the *whole*, unsplit
    // primitive list to this documented low-level entry point (`tessellate_
    // scene`/`tessellate_scene_with_text`, or this function directly) —
    // without it, such a caller would see every triangle a `PushClip`/
    // `PopClip` pair was meant to bound rendered in full, unclipped: for
    // text selection specifically (the structural fix this round replaces
    // three rounds of per-glyph-type special-casing with — see
    // `components::text_field::text_field_editable`'s own doc), a second,
    // selected-color copy of an entire label would otherwise paint in full
    // outside its own highlight rectangle on this path.
    //
    // `ClipEdges` (#504 sixth follow-up review, fifth round), not `Rect`:
    // an earlier version of this stack used a finite `UNBOUNDED_MARGIN`
    // (`±1.0e4`) to stand in for "no active ancestor clip", so a real
    // `PlainLeft`/`PlainRight`/`Top`/`Bottom` pass with no ancestor still
    // had *some* finite edge to narrow against — but any real scene
    // geometry beyond that margin (a wide canvas, a field scrolled far
    // from the origin) silently dropped out of the "unbounded" side
    // instead of staying genuinely unclipped, a real, if narrow,
    // regression this round's own review caught. `ClipEdges::UNBOUNDED`
    // uses actual `±f32::INFINITY` instead: `f32::max`/`f32::min` compose
    // exactly with infinities (no precision loss, unlike any finite
    // sentinel), and this type is never converted into a `Rect` — whose
    // `origin + size` reconstruction would turn an infinite edge into
    // `NaN` via `-inf + inf` — until a triangle is actually clipped
    // against it ([`clip_triangle_to_edges`], which reads `x0, y0, x1, y1`
    // directly and never reconstructs a size at all).
    let mut clip_stack: Vec<ClipEdges> = Vec::new();
    // #267 review follow-up: this low-level entry point used to skip
    // `PushTransform`/`PopTransform` outright (see the removed doc comment
    // this replaced, below) — a scene pushed through it directly rendered
    // every transformed node at its untransformed identity size/position,
    // diverging from what the real GPU dispatchers actually draw for the
    // exact same scene. `transform_stack` tracks the same composed
    // `ActiveTransform` the GPU dispatchers do, via the *same*
    // `render::apply_transform_primitive` they call — copied, not
    // re-derived, so the two paths can't drift out of composition order.
    // Every triangle this loop emits is baked into *screen* space before it
    // reaches `triangles` (see the end of the loop body, below) — a host
    // reading `GuiTriangle::points` directly, with no further transform
    // step, now sees exactly what the real GPU dispatchers would draw for
    // the same scene; `GuiTriangle::local_points` keeps the pre-transform
    // coordinates `aa`'s SDF test needs. Because of that, `PushClip`/
    // `PushSelectionPass` below map their rect through the active
    // transform too, into the *same* screen space the geometry is about to
    // land in — narrowing against the untransformed rect here (as a prior
    // version of this fix did) would be wrong for a clip pushed outside
    // the scope it bounds (a `ScrollArea`'s clip around a `set_scale(2.0)`
    // child, or any nested scope) even though it happens to look right for
    // a clip pushed *inside* the same scope. `Affine2::transform_rect_
    // bounds` is exact under a pure scale, and, under rotation, the same
    // axis-aligned-bounding-box approximation `render::apply_clip_
    // primitive` already uses for the real GPU scissor path — this
    // function's own clip now matches that path's precision instead of
    // deliberately exceeding it.
    let mut transform_stack: Vec<ActiveTransform> = Vec::new();
    for primitive in primitives {
        if let Primitive::PushClip(rect) = primitive {
            let screen_rect = transform_stack
                .last()
                .map_or(*rect, |t| t.affine.transform_rect_bounds(*rect));
            let ancestor = clip_stack.last().copied().unwrap_or(ClipEdges::UNBOUNDED);
            clip_stack.push(ancestor.intersect(ClipEdges::from_rect(screen_rect)));
            continue;
        }
        // `PushSelectionPass` (#504 sixth follow-up review, fourth round)
        // builds its own logical sub-rect from the *same* `highlight`
        // rect every one of the five passes carries, then narrows it
        // against the active ancestor exactly like `PushClip` does, in
        // exact logical space — no physical-pixel rounding at all.
        //
        // Fifth round review: *could* this clip to `render::
        // snap_highlight`'s own snapped physical boundary instead, to
        // match the GPU scissor path's rounding bit-for-bit? Tried —
        // reverted, because it regresses the hard-won invariant round
        // six's own structural fix exists to guarantee (see
        // `components::text_field::tests`' own doc on its per-pixel
        // sweeps: "the clip's own exact tolerance ..., not the old
        // per-case 0.5px snap-tolerance"): this CPU path has no physical
        // pixel grid to snap to in the first place — it clips triangle
        // geometry exactly, in `f32` logical space, which is strictly
        // *more* precise than a GPU scissor rect ever can be, not less.
        // Snapping it to a physical-pixel boundary at a fractional
        // device-pixel ratio can move the clip boundary by up to half a
        // physical pixel in logical units, which is exactly what made
        // three real per-pixel-exactness regression tests start failing.
        // A bounded (≤1 physical-pixel-wide), fractional-DPR-only visual
        // difference between this exact software path and the GPU
        // scissor path's necessarily-integer rounding is a real,
        // deliberate, and disclosed consequence of the two paths having
        // fundamentally different precision — not a drifting duplicate
        // implementation of Rule 2 to keep in lock-step with it.
        // #511: `PushClipRounded` narrows `clip_stack` exactly like
        // `PushClip` above — same rect-intersection rule, radii ignored.
        // This low-level direct-entry-point path clips triangle geometry
        // exactly against a rectangle; it has no rounded-triangle-clip
        // routine, and adding one here would duplicate the real GPU
        // dispatch's own per-fragment mask (`render::apply_clip_primitive`'s
        // mask-stack sibling) for a path the real render pipeline never
        // actually exercises (see this function's own opening doc comment:
        // `render::mod.rs` consumes `Clip`-lane markers itself and never
        // hands a clip-marker-bearing slice here). Falling back to the
        // rect is a disclosed, conservative over-approximation — still a
        // strict superset-clip, never admitting geometry the real rounded
        // mask would discard, just not rounding the four corners on this
        // one low-level path — the same bounded precision gap this
        // function's `PushSelectionPass` doc above already accepts for a
        // different reason.
        if let Primitive::PushClipRounded(rect, _radii) = primitive {
            let screen_rect = transform_stack
                .last()
                .map_or(*rect, |t| t.affine.transform_rect_bounds(*rect));
            let ancestor = clip_stack.last().copied().unwrap_or(ClipEdges::UNBOUNDED);
            clip_stack.push(ancestor.intersect(ClipEdges::from_rect(screen_rect)));
            continue;
        }
        if let Primitive::PushSelectionPass(highlight, pass) = primitive {
            let highlight = transform_stack
                .last()
                .map_or(*highlight, |t| t.affine.transform_rect_bounds(*highlight));
            let ancestor = clip_stack.last().copied().unwrap_or(ClipEdges::UNBOUNDED);
            let (sl, sr, st, sb) = (
                highlight.origin.x,
                highlight.width_end(),
                highlight.origin.y,
                highlight.height_end(),
            );
            let own = match pass {
                crate::types::SelectionPass::PlainLeft => ClipEdges { x1: sl, ..ancestor },
                crate::types::SelectionPass::PlainRight => ClipEdges { x0: sr, ..ancestor },
                crate::types::SelectionPass::Top => ClipEdges {
                    x0: sl,
                    x1: sr,
                    y1: st,
                    ..ancestor
                },
                crate::types::SelectionPass::Bottom => ClipEdges {
                    x0: sl,
                    x1: sr,
                    y0: sb,
                    ..ancestor
                },
                crate::types::SelectionPass::Selected => ClipEdges {
                    x0: sl,
                    x1: sr,
                    y0: st,
                    y1: sb,
                },
            };
            clip_stack.push(ancestor.intersect(own));
            continue;
        }
        if matches!(primitive, Primitive::PopClip) {
            clip_stack.pop();
            continue;
        }
        // #267 review follow-up: `apply_transform_primitive` is the exact
        // function the real GPU dispatchers call for these two markers —
        // see `transform_stack`'s own doc comment, above, for why this
        // function now actually tracks the active transform instead of
        // skipping it.
        if matches!(
            primitive,
            Primitive::PushTransform(_) | Primitive::PopTransform
        ) {
            crate::render::apply_transform_primitive(primitive, &mut transform_stack);
            continue;
        }
        let active_transform = transform_stack.last().copied();
        // `node_scale` is the *external* active scale a caller with its own
        // transform stack already decomposed (the real GPU dispatchers'
        // own case — `transform_stack` here always stays empty for them,
        // since they never hand this function a slice containing
        // `PushTransform`/`PopTransform` in the first place); the just-
        // pushed `active_transform`'s own scale is this function's *own*
        // stack's case (every caller above that hands this function a
        // whole, marker-bearing scene). Multiplying them composes both —
        // harmlessly, since in every caller today at most one of the two
        // is ever not `1.0`.
        let feather_px = (1.0
            / (device_pixel_ratio
                * node_scale
                * active_transform.map_or(1.0, |t| t.affine.a.hypot(t.affine.b)))
            .max(1e-4))
        .max(QUAD_AA_FEATHER_PX);
        let mut emitted = Vec::new();
        match primitive {
            // `Shadow` (#481 round 8) draws on its own analytic
            // signed-distance pipeline (`render::shadow`) when routed
            // through the ordered `RenderCommand` dispatch
            // (`render::mod.rs`/`render::embedded.rs`) — `classify_primitive`
            // gives every `Shadow` its own lane there, so `tessellate_quad`'s
            // sibling below is never reached by that path (confirmed: both
            // call `tessellate_primitives` only on the triangle-lane's own
            // sub-ranges, which never contain a `Shadow` primitive).
            //
            // But `tessellate_scene`/`tessellate_scene_with_text`/
            // `tessellate_primitives`/`WgpuRenderer::tessellate` are also
            // documented low-level public API (ADR 0006's "retained escape
            // hatch") that a caller can invoke directly, with no
            // `RenderCommand` dispatch involved at all — #481 round 10
            // review found that for exactly those callers, this arm being a
            // no-op since round 8 means a visible shadow silently produces
            // zero triangles where main always produced real (if flat,
            // `corner_radii`-blind #488) geometry. Restored verbatim per
            // round 10's explicit instruction ("no regression vs. main,
            // nothing more") — not reworked to use the newer analytic/
            // `QuadAA`-based rounded-rect fill, since that would mean
            // rebuilding blur as CPU geometry for a plain triangle-returning
            // tessellator, the same category of approach rounds 1-8 already
            // found compositing bugs in.
            Primitive::Shadow(shadow) | Primitive::BackdropWithShadow { shadow, .. } => {
                tessellate_shadow(&mut emitted, *shadow, feather_px);
            }
            Primitive::Quad(quad) => tessellate_quad(&mut emitted, *quad, feather_px),
            Primitive::Text(text) => {
                tessellate_text(&mut emitted, text, text_system, device_pixel_ratio)
            }
            Primitive::PositionedText { run, origin, color } => {
                tessellate_text_run(
                    &mut emitted,
                    run,
                    *origin,
                    *color,
                    text_system,
                    device_pixel_ratio,
                );
            }
            Primitive::Icon(icon) => {
                tessellate_icon(&mut emitted, icon, text_system, device_pixel_ratio)
            }
            // Backdrop blur (#187) is not tessellated to triangles either —
            // it draws on its own dedicated GPU pass (`render::backdrop`),
            // which samples the frame itself rather than a vertex color.
            // The windowed renderer's ordered command path routes it there
            // directly; `EmbeddedRenderer::render_into` (Phase 1, #175) has
            // no such lane yet, so it silently skips `Backdrop` exactly as
            // it already does for `SlugGlyph`/`VectorPath` below — see that
            // module's doc comment.
            Primitive::Backdrop(_) => {}
            // Only reaches the tessellator where the target cannot be
            // sampled: the fallback is one flat quad.
            Primitive::Scrim(scrim) => tessellate_quad(
                &mut emitted,
                Quad {
                    rect: scrim.rect,
                    fill: scrim.fallback,
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                },
                feather_px,
            ),
            // Slug glyphs are not tessellated to triangles — they draw on the
            // Slug coverage lane (#66). The ordered render path routes them
            // there directly, so the triangle tessellator skips them.
            #[cfg(feature = "slug")]
            Primitive::SlugGlyph(_) => {}
            // Vector paths (#139) draw on the same Slug coverage lane, not
            // tessellated to triangles either.
            #[cfg(feature = "slug")]
            Primitive::VectorPath(_) | Primitive::VectorPathWithBorder { .. } => {}
            // `Image` (#196) draws on its own textured-quad pipeline
            // (`render::build_image_pipeline`), not tessellated to
            // triangles — same "own dedicated GPU pass" shape as
            // `Backdrop` above.
            Primitive::Image(_) => {}
            // For the text expansion, which takes them out; a scene without
            // a Slug font still holds them.
            Primitive::PushTextSmoothing(_) | Primitive::PopTextSmoothing => {}
            // Already handled above, before this match, so the `continue`
            // there always fires first.
            Primitive::PushClip(_)
            | Primitive::PushSelectionPass(_, _)
            | Primitive::PushClipRounded(_, _)
            | Primitive::PopClip
            | Primitive::PushTransform(_)
            | Primitive::PopTransform => {
                unreachable!(
                    "PushClip/PushSelectionPass/PushClipRounded/PopClip/PushTransform/\
                     PopTransform are matched and `continue`d before this match is reached"
                )
            }
            // Layer markers (#533) draw nothing of their own either — like
            // `PushClip`/`PopClip`, the ordered render path
            // (`render::mod.rs`'s own dispatch loop) consumes them before
            // ever classifying a sub-range for this function, redirecting
            // the primitives *between* them (ordinary `Quad`/`Text`/etc.,
            // which still tessellate normally) into an offscreen layer
            // instead. A no-op here, not `unreachable!`, since — unlike
            // `PushClip`/`PopClip` — nothing upstream of this function
            // filters them out of an arbitrary caller-supplied slice (ADR
            // 0006's "retained escape hatch" callers may hand this function
            // anything).
            Primitive::PushLayer(_) | Primitive::PopLayer => {}
        }
        // Bake the active transform into screen space (#267 review
        // follow-up) *before* clipping — `local_points` keeps the
        // pre-transform coordinates `aa`'s SDF test reads, `points` becomes
        // what a host (or `gui_vertices`, further downstream) actually
        // rasterizes. Baking before, not after, clipping means
        // `clip_triangle_to_edges`'s own screen-space clip edges (from the
        // already-screen-space `clip_stack` above) compare directly against
        // `points`, with no separate local/screen clip path to keep in
        // sync.
        if let Some(t) = active_transform {
            for triangle in &mut emitted {
                triangle.local_points = triangle.points;
                triangle.points = triangle.points.map(|p| t.affine.apply(p));
                triangle.opacity = t.opacity;
            }
        }
        match clip_stack.last() {
            Some(clip) => {
                for triangle in emitted {
                    triangles.extend(clip_triangle_to_edges(&triangle, *clip));
                }
            }
            None => triangles.extend(emitted),
        }
    }
    triangles
}

/// A clip's exact logical edges (#504 sixth follow-up review, fifth
/// round) — `x0, y0, x1, y1` kept as plain edges, never a `Rect`'s
/// `origin + size`, so an unbounded side (`UNBOUNDED`'s `±f32::INFINITY`)
/// never needs to survive an `origin + size` reconstruction (`-inf + inf`
/// is `NaN`; every comparison against `NaN` is false, which would
/// silently clip away *everything*, not nothing). `intersect` is plain
/// `f32::max`/`f32::min` on the edges — exact, no rounding, composes
/// correctly with infinities — and [`clip_triangle_to_edges`] reads
/// `x0, y0, x1, y1` directly, so no `Rect` is ever materialized from an
/// unbounded edge anywhere on this path.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ClipEdges {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl ClipEdges {
    const UNBOUNDED: Self = Self {
        x0: f32::NEG_INFINITY,
        y0: f32::NEG_INFINITY,
        x1: f32::INFINITY,
        y1: f32::INFINITY,
    };

    fn from_rect(rect: Rect) -> Self {
        Self {
            x0: rect.origin.x,
            y0: rect.origin.y,
            x1: rect.width_end(),
            y1: rect.height_end(),
        }
    }

    fn intersect(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    fn is_empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
}

/// Clip `triangle` to `edges` (#504 sixth follow-up review's structural
/// selection fix — see `tessellate_primitives`'s own `clip_stack` doc),
/// via Sutherland-Hodgman against the edges' 4 axis-aligned half-planes,
/// fan-triangulating the resulting convex polygon back into `GuiTriangle`s.
/// `color`/`aa` are copied verbatim onto every output triangle — `aa`'s
/// variants (`types::QuadAA`) describe an *absolute*-space SDF test (an
/// outer `rect`/`radii`, not per-vertex barycentric data), so clipping the
/// triangle's own geometry never invalidates it.
///
/// An unbounded edge (`±f32::INFINITY`, from [`ClipEdges::UNBOUNDED`])
/// needs no special case here: `p.x >= -inf`/`p.x <= inf` is true for
/// every finite point, so `clip_polygon_edge` keeps every point on that
/// side without ever calling its `intersect` closure (Sutherland-Hodgman
/// only crosses a half-plane's boundary when a point is outside it,
/// which an unbounded half-plane never is) — the degenerate-`Rect`-via-
/// `lerp_at_x`/`lerp_at_y` case this would otherwise risk simply never
/// arises.
fn clip_triangle_to_edges(triangle: &GuiTriangle, edges: ClipEdges) -> Vec<GuiTriangle> {
    if edges.is_empty() {
        return Vec::new();
    }
    let ClipEdges { x0, y0, x1, y1 } = edges;

    // (screen, local) pairs (#267 review follow-up) — `inside`/`t_at` below
    // test and interpolate the *screen* half of each pair, but every
    // crossing point this produces interpolates both halves at the same
    // `t`, so `local_points` survives clipping exactly: an affine map
    // commutes with linear interpolation, so lerping the screen points at
    // `t` and lerping the local points at that same `t` land on the same
    // pair of corresponding positions a single lerp-then-transform would.
    // This needs no inverse of the active transform (undefined at a
    // zero-scale node) to recover a clipped point's local coordinates.
    let mut polygon: Vec<(Point, Point)> = triangle
        .points
        .into_iter()
        .zip(triangle.local_points)
        .collect();
    polygon = clip_polygon_edge(&polygon, |p| p.x >= x0, |a, b| lerp_t_at_x(a, b, x0));
    polygon = clip_polygon_edge(&polygon, |p| p.x <= x1, |a, b| lerp_t_at_x(a, b, x1));
    polygon = clip_polygon_edge(&polygon, |p| p.y >= y0, |a, b| lerp_t_at_y(a, b, y0));
    polygon = clip_polygon_edge(&polygon, |p| p.y <= y1, |a, b| lerp_t_at_y(a, b, y1));

    if polygon.len() < 3 {
        return Vec::new();
    }
    (1..polygon.len() - 1)
        .map(|i| GuiTriangle {
            points: [polygon[0].0, polygon[i].0, polygon[i + 1].0],
            local_points: [polygon[0].1, polygon[i].1, polygon[i + 1].1],
            color: triangle.color,
            aa: triangle.aa,
            opacity: triangle.opacity,
        })
        .collect()
}

/// One Sutherland-Hodgman clip pass against a single half-plane: `inside`
/// tests which side of that half-plane the *screen* half of a pair is on,
/// `t_at` finds how far along a crossing segment the half-plane boundary
/// lands (#267 review follow-up: used to interpolate both the screen and
/// local half of the pair at that same point, see `clip_triangle_to_edges`'
/// own doc). Standard algorithm shape otherwise — walk the polygon's edges
/// in order, keeping each point that's inside, and inserting the crossing
/// point wherever an edge crosses from inside to outside or back.
fn clip_polygon_edge(
    polygon: &[(Point, Point)],
    inside: impl Fn(Point) -> bool,
    t_at: impl Fn(Point, Point) -> f32,
) -> Vec<(Point, Point)> {
    if polygon.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..polygon.len() {
        let (curr_screen, curr_local) = polygon[i];
        let (prev_screen, prev_local) = polygon[(i + polygon.len() - 1) % polygon.len()];
        let curr_in = inside(curr_screen);
        let prev_in = inside(prev_screen);
        if curr_in {
            if !prev_in {
                let t = t_at(prev_screen, curr_screen);
                out.push((
                    lerp_point(prev_screen, curr_screen, t),
                    lerp_point(prev_local, curr_local, t),
                ));
            }
            out.push((curr_screen, curr_local));
        } else if prev_in {
            let t = t_at(prev_screen, curr_screen);
            out.push((
                lerp_point(prev_screen, curr_screen, t),
                lerp_point(prev_local, curr_local, t),
            ));
        }
    }
    out
}

/// How far, as a fraction of segment `a`-`b`, the vertical line `x = at_x`
/// crosses it. Only ever called (via [`clip_polygon_edge`]) when `a`/`b`
/// are on opposite sides of `at_x`, so the denominator is never zero.
fn lerp_t_at_x(a: Point, b: Point, at_x: f32) -> f32 {
    (at_x - a.x) / (b.x - a.x)
}

/// How far, as a fraction of segment `a`-`b`, the horizontal line
/// `y = at_y` crosses it. Same never-zero-denominator guarantee as
/// [`lerp_t_at_x`].
fn lerp_t_at_y(a: Point, b: Point, at_y: f32) -> f32 {
    (at_y - a.y) / (b.y - a.y)
}

/// Linear interpolation between `a` and `b` at fraction `t`.
fn lerp_point(a: Point, b: Point, t: f32) -> Point {
    Point::new(a.x + t * (b.x - a.x), a.y + t * (b.y - a.y))
}

/// Approximate linear falloff with a center fill and disjoint rounded bands.
fn tessellate_shadow(triangles: &mut Vec<GuiTriangle>, shadow: Shadow, feather_px: f32) {
    const BLUR_BANDS: usize = 8;

    let rect = Rect::new(
        Point::new(
            shadow.rect.origin.x + shadow.offset_x,
            shadow.rect.origin.y + shadow.offset_y,
        ),
        shadow.rect.size,
    );
    let radii = clamp_corner_radii(rect, shadow.corner_radii);
    let color = shadow.color.multiply_alpha(0.6);
    if color.a <= 0.0 {
        return;
    }
    let blur_extent = shadow.blur_radius.max(0.0) * 0.7;
    let grow_radii = |distance: f32| {
        let grow = |radius: f32| (radius + distance).max(0.0);
        CornerRadii {
            top_left: grow(radii.top_left),
            top_right: grow(radii.top_right),
            bottom_right: grow(radii.bottom_right),
            bottom_left: grow(radii.bottom_left),
        }
    };

    if blur_extent == 0.0 {
        let expanded = rect.expand(shadow.spread);
        if expanded.size.width <= 0.0 || expanded.size.height <= 0.0 {
            return;
        }
        let expanded_radii = grow_radii(shadow.spread);
        if corner_radii_are_zero(radii) || corner_radii_are_zero(expanded_radii) {
            push_rect(triangles, expanded, color);
        } else {
            push_rounded_rect_fill(triangles, expanded, expanded_radii, color, feather_px);
        }
        return;
    }

    // Place each contour halfway between target alpha levels. Adjacent bands
    // reuse the same edge vertices so a sample blends only once, at its own
    // target alpha, even on an 8-bit target or under a transform's opacity.
    let mut inner: Vec<Point> = Vec::new();
    for band in 0..BLUR_BANDS {
        let fraction = (band as f32 + 0.5) / BLUR_BANDS as f32;
        let distance = shadow.spread + blur_extent * fraction;
        let expanded = rect.expand(distance);
        if expanded.size.width <= 0.0 || expanded.size.height <= 0.0 {
            continue;
        }
        let radii = grow_radii(distance);
        let band_color = color.multiply_alpha(1.0 - band as f32 / BLUR_BANDS as f32);
        let outermost = band == BLUR_BANDS - 1;
        let (outer, aa) = if outermost {
            // Pad to a box so the existing SDF test can feather the entire
            // curved silhouette. Only this band uses AA coverage.
            (
                rounded_rect_boundary(
                    expanded.expand(feather_px),
                    CornerRadii::all(0.0),
                    CORNER_ARC_SEGMENTS,
                ),
                QuadAA::Fill {
                    rect: expanded,
                    radii,
                },
            )
        } else {
            (
                rounded_rect_boundary(expanded, radii, CORNER_ARC_SEGMENTS),
                QuadAA::None,
            )
        };
        let center = expanded.center();
        for i in 0..outer.len() {
            let next = (i + 1) % outer.len();
            let inside = inner.get(next).copied().unwrap_or(center);
            if outer[i] != outer[next] {
                let mut triangle = GuiTriangle::solid([outer[i], outer[next], inside], band_color);
                triangle.aa = aa;
                triangles.push(triangle);
            }
            if !inner.is_empty() && inner[i] != inside {
                let mut triangle = GuiTriangle::solid([outer[i], inside, inner[i]], band_color);
                triangle.aa = aa;
                triangles.push(triangle);
            }
        }
        inner = outer;
    }
}

fn tessellate_quad(triangles: &mut Vec<GuiTriangle>, quad: Quad, feather_px: f32) {
    let radii = clamp_corner_radii(quad.rect, quad.corner_radii);

    match quad.stroke {
        // A fill-only quad has no second draw to overlap it, so the
        // straight-edge case is always safe as a plain hard-edged rect —
        // #502 review round 2's double-composite bug, and this round's
        // follow-up below, are both specifically about a *second* draw
        // (the stroke bands) sharing the fill's own boundary.
        None if corner_radii_are_zero(radii) => push_rect(triangles, quad.rect, quad.fill),
        None => push_rounded_rect_fill(triangles, quad.rect, radii, quad.fill, feather_px),
        Some(stroke) => {
            let width = stroke.width.max(1.0);
            // #267 review follow-up: a zero-radius quad's fill rect and its
            // 4 straight stroke-band strips used to draw as separate
            // hard-edged geometry. Every band overlaps the fill rect's own
            // edge (and each other, at the four corners), so two
            // independently alpha-blended draws of the same region compound
            // instead of applying once — an opaque fill+stroke at node
            // opacity 0.5 read border alpha 0.75, not 0.5, while the
            // fill-only interior stayed correct. Routing the straight-edge
            // case through the same combined fill+stroke SDF shape #502
            // review round 2 already built for the rounded case fixes this
            // too: `rounded_box_sdf_corners` degenerates exactly to a sharp
            // box at radius 0, so no shader change is needed.
            push_rounded_rect_fill_and_stroke(
                triangles,
                quad.rect,
                radii,
                quad.fill,
                stroke.color,
                width,
                feather_px,
            );
        }
    }
}

/// Clamp each corner radius to half the shorter rect dimension so opposing
/// arcs can never overlap — the per-corner generalization of the uniform
/// clamp `components::card`'s vector-path `rounded_rect_contour` applies to
/// its single `radius`.
pub(crate) fn clamp_corner_radii(rect: Rect, radii: CornerRadii) -> CornerRadii {
    let max_r = (rect.size.width.max(0.0).min(rect.size.height.max(0.0)) * 0.5).max(0.0);
    CornerRadii {
        top_left: radii.top_left.clamp(0.0, max_r),
        top_right: radii.top_right.clamp(0.0, max_r),
        bottom_right: radii.bottom_right.clamp(0.0, max_r),
        bottom_left: radii.bottom_left.clamp(0.0, max_r),
    }
}

fn corner_radii_are_zero(radii: CornerRadii) -> bool {
    radii.top_left <= 0.0
        && radii.top_right <= 0.0
        && radii.bottom_right <= 0.0
        && radii.bottom_left <= 0.0
}

/// Walk `rect`'s boundary clockwise (screen space, `y` down), replacing each
/// corner with a [`CORNER_ARC_SEGMENTS`]-segment circular arc of the
/// matching [`CornerRadii`] member. Point order matches [`push_rect`]'s
/// `top_left → top_right → bottom_right → bottom_left` winding. A zero
/// radius degenerates that corner's whole arc to the rect corner itself
/// (`center` coincides with the corner and `radius` is `0.0`), so the
/// straight-edge case needs no special-casing in the walk itself — only the
/// zero-triangle-count fast path in [`tessellate_quad`] above needs it, for
/// performance.
pub(crate) fn rounded_rect_boundary(rect: Rect, radii: CornerRadii, segments: usize) -> Vec<Point> {
    let x0 = rect.origin.x;
    let y0 = rect.origin.y;
    let x1 = rect.width_end();
    let y1 = rect.height_end();

    let mut points = Vec::with_capacity(4 * (segments + 1));
    // Left-edge tangent → top-edge tangent, sweeping through the actual
    // top-left corner (up and to the left of the arc's own center).
    push_corner_arc(
        &mut points,
        Point::new(x0 + radii.top_left, y0 + radii.top_left),
        radii.top_left,
        PI,
        1.5 * PI,
        segments,
    );
    push_corner_arc(
        &mut points,
        Point::new(x1 - radii.top_right, y0 + radii.top_right),
        radii.top_right,
        1.5 * PI,
        2.0 * PI,
        segments,
    );
    push_corner_arc(
        &mut points,
        Point::new(x1 - radii.bottom_right, y1 - radii.bottom_right),
        radii.bottom_right,
        0.0,
        0.5 * PI,
        segments,
    );
    push_corner_arc(
        &mut points,
        Point::new(x0 + radii.bottom_left, y1 - radii.bottom_left),
        radii.bottom_left,
        0.5 * PI,
        PI,
        segments,
    );
    points
}

/// Append one corner's arc — `segments + 1` points swept from `start_angle`
/// to `end_angle` (radians, standard `x`-right/`y`-down screen convention)
/// around `center` at `radius`. `radius <= 0.0` degenerates every point to
/// `center`, the sharp-corner case.
fn push_corner_arc(
    out: &mut Vec<Point>,
    center: Point,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    segments: usize,
) {
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let angle = start_angle + (end_angle - start_angle) * t;
        out.push(Point::new(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
}

/// Fill a rounded rect via one bounding-box quad (not a faceted polygon),
/// its fragments clipped to the true analytic circular-arc corners by
/// `ui_triangles.wgsl`'s SDF coverage test (#496) rather than a flat-color
/// many-sided approximation — the box is padded by `feather_px` on every
/// side so the feather's outward half has real geometry to shade; `aa`'s
/// own `rect`/`radii` stay the *unpadded* shape, the SDF's reference
/// boundary. `feather_px` is [`QUAD_AA_FEATHER_PX`] for an untransformed,
/// device-pixel-ratio-1 caller — see
/// [`tessellate_primitives_with_scale`]'s own doc for why a scaled-down
/// node or a sub-1 device pixel ratio needs a bigger one (#267 review
/// follow-up).
fn push_rounded_rect_fill(
    triangles: &mut Vec<GuiTriangle>,
    rect: Rect,
    radii: CornerRadii,
    color: Color,
    feather_px: f32,
) {
    if rect.size.width <= 0.0 || rect.size.height <= 0.0 || color.a <= 0.0 {
        return;
    }
    push_quad(
        triangles,
        rect.expand(feather_px),
        color,
        QuadAA::Fill { rect, radii },
    );
}

/// Fill *and* stroke a rounded rect as a single analytic shape, one draw
/// (#502 review round 2): a separate fill draw plus a separate stroke draw
/// would each run their own outer-edge coverage test against the exact same
/// contour, double-compositing that shared edge's partial coverage (two
/// independently-blended ~50%-coverage draws of the same opaque color
/// combine to ~75% coverage, not 50%) and visibly thickening/darkening a
/// bordered rounded corner even when fill and border share a color. One
/// bounding-box quad (padded by [`QUAD_AA_FEATHER_PX`], same as
/// [`push_rounded_rect_fill`]) carries both colors; `ui_triangles.wgsl`
/// picks fill vs. stroke by distance from `rect`/`radii` — the quad's own
/// *outer* contour, unchanged by `width` — and tests coverage against that
/// same contour exactly once. `inset_amount` mirrors the old geometric
/// ring's own clamp — a `width` wider than half the rect's shorter side
/// still produces a sensible (if solid) shape instead of an inverted inner
/// boundary. `feather_px` is the same scale/DPR-aware margin
/// [`push_rounded_rect_fill`] takes — see that function's own doc.
fn push_rounded_rect_fill_and_stroke(
    triangles: &mut Vec<GuiTriangle>,
    rect: Rect,
    radii: CornerRadii,
    fill_color: Color,
    stroke_color: Color,
    width: f32,
    feather_px: f32,
) {
    if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
        return;
    }
    if fill_color.a <= 0.0 && stroke_color.a <= 0.0 {
        return;
    }
    let inset_amount = width.min(rect.size.width * 0.5).min(rect.size.height * 0.5);
    push_quad(
        triangles,
        rect.expand(feather_px),
        fill_color,
        QuadAA::FillStroke {
            rect,
            radii,
            stroke_color,
            stroke_width: inset_amount,
        },
    );
}

/// Two triangles covering `rect`'s four corners, every vertex tagged with
/// `aa` — the shared geometry [`push_rounded_rect_fill`]/
/// [`push_rounded_rect_fill_and_stroke`] build on, one level below
/// [`push_rect`] (which is just this with `aa` fixed to [`QuadAA::None`]).
fn push_quad(triangles: &mut Vec<GuiTriangle>, rect: Rect, color: Color, aa: QuadAA) {
    let top_left = rect.origin;
    let top_right = Point::new(rect.width_end(), rect.origin.y);
    let bottom_left = Point::new(rect.origin.x, rect.height_end());
    let bottom_right = Point::new(rect.width_end(), rect.height_end());
    triangles.push(GuiTriangle {
        points: [top_left, top_right, bottom_right],
        local_points: [top_left, top_right, bottom_right],
        color,
        aa,
        opacity: 1.0,
    });
    triangles.push(GuiTriangle {
        points: [top_left, bottom_right, bottom_left],
        local_points: [top_left, bottom_right, bottom_left],
        color,
        aa,
        opacity: 1.0,
    });
}

fn tessellate_text(
    triangles: &mut Vec<GuiTriangle>,
    text: &Text,
    system: &dyn TextSystem,
    device_pixel_ratio: f32,
) {
    let line_height = text.style.line_height_px.max(1.0);
    let max_lines = line_budget(text.rect.size.height, line_height);
    // The bitmap face is the only face this renderer drives in Sprint 7, so a
    // font handle is always the reserved bitmap identity. `FontId` is opaque
    // (no public raw constructor); callers re-resolve through the text system
    // rather than forging an id from `text.style.font`.
    let spec = LayoutSpec {
        base_direction: text.style.base_direction,
        font_id: FontId::BITMAP,
        font_generation: 0,
        font_size_px: text.style.font_size_px,
        line_height_px: line_height,
        align: map_align(text.style.align),
        max_lines: Some(max_lines),
        hinting: HintingMode::None,
        variations: VariationSettings::empty(),
        synthesis_flags: 0,
    };

    let runs = system.layout(&text.content, &spec, Some(text.rect.size.width));
    for run in &runs {
        tessellate_text_run(
            triangles,
            run,
            text.rect.origin,
            text.style.color,
            system,
            device_pixel_ratio,
        );
    }
}

fn tessellate_text_run(
    triangles: &mut Vec<GuiTriangle>,
    run: &mikui_text::LayoutRun,
    origin: Point,
    color: Color,
    system: &dyn TextSystem,
    device_pixel_ratio: f32,
) {
    for glyph in &run.glyphs {
        // Space (0x20) has an all-zero bitmap; skip the rasterize call
        // entirely so the renderer never allocates an empty image.
        if glyph.glyph_id == ' ' as u32 {
            continue;
        }
        let key = run.cache_key(glyph);
        let image = match system.rasterize(key) {
            Ok(image) => image,
            Err(_) => continue,
        };
        if image.format != GlyphFormat::Alpha {
            continue;
        }
        let base_x = origin.x + run.origin_x_px + glyph.x_px + image.left_px as f32;
        let base_y = origin.y + run.origin_y_px + glyph.y_px + image.top_px as f32;
        // #157 Phase 4 variant B: snap the whole glyph cell's origin as
        // one unit (not each output pixel independently) so its 5×7
        // raster shape is preserved exactly, just aligned to the device
        // pixel grid. Unconditional — every bitmap glyph snaps,
        // regardless of font size (Codex plan step 8's literal text;
        // Codex round 1 of this PR's review correctly rejected an
        // earlier cut that gated this on the same small-text threshold
        // Phase 3 uses for Slug, which would have left the demo's own
        // 16px label unsnapped).
        let base_x = snap_to_physical_pixel(base_x, device_pixel_ratio);
        let base_y = snap_to_physical_pixel(base_y, device_pixel_ratio);
        for oy in 0..image.height_px {
            for ox in 0..image.width_px {
                let alpha = image.data[(oy * image.width_px + ox) as usize];
                if alpha == 0 {
                    continue;
                }
                push_text_cell(
                    triangles,
                    Point::new(base_x + ox as f32, base_y + oy as f32),
                    1.0,
                    color.multiply_alpha(alpha as f32 / 255.0),
                );
            }
        }
    }
}

/// A small, curated, **finite** set of built-in bitmap glyphs
/// (`mikui_text::bitmap`'s 5×7 table — confirmed real entries, not ones
/// that would silently fall back to
/// [`mikui_text::bitmap::FALLBACK_GLYPH`]) used to stand in for icon
/// artwork. Ordered to put the more pictogram-like symbols first. This is
/// the complete set of `IconId`s this crate can render a distinct
/// placeholder glyph for — [`icon_glyph_for_id`] does not wrap around it,
/// so an `IconId` outside `0..ICON_GLYPHS.len()` never silently aliases
/// one of these.
const ICON_GLYPHS: &[char] = &[
    '#', '+', '=', '?', '!', '-', '/', '|', '(', ')', '\'', '.', ',', ':', ';', '·', '«', '»', '0',
    '1', '2', '3', '4', '5', '6', '7', '8', '9',
];

/// Stand-in for an `IconId` outside [`ICON_GLYPHS`]'s range — a codepoint
/// with no entry in `mikui_text::bitmap`'s table (confirmed outside the
/// Latin-1 Supplement block #184 gave full coverage to), so it
/// deliberately renders as [`mikui_text::bitmap::FALLBACK_GLYPH`] (the
/// hollow box) rather than a real letterform. An unrecognized icon must
/// look visibly unresolved, never alias a real one.
const UNKNOWN_ICON_GLYPH: char = '☐';

/// Deterministic mapping from an `IconId` to one of [`ICON_GLYPHS`], or
/// [`UNKNOWN_ICON_GLYPH`] for any id this crate has no placeholder for.
/// Explicit and finite rather than `% ICON_GLYPHS.len()`: a modulo wrap
/// would let an arbitrary id (e.g. `ICON_GLYPHS.len() + 1`) silently
/// alias a different, real `IconId`'s glyph (`icon_glyph_for_id(1) ==
/// icon_glyph_for_id(ICON_GLYPHS.len() + 1)`), which is indistinguishable
/// from actually resolving the requested icon.
fn icon_glyph_for_id(id: u64) -> char {
    match usize::try_from(id) {
        Ok(index) if index < ICON_GLYPHS.len() => ICON_GLYPHS[index],
        _ => UNKNOWN_ICON_GLYPH,
    }
}

/// Icon rendering, reusing the one icon-adjacent drawing path that already
/// exists in this crate: the same 5×7 bitmap glyph table and glyph
/// rasterization [`tessellate_text`] draws real text with. **No icon atlas
/// or image-rasterization pipeline exists anywhere in this crate**
/// ([`crate::types::IconMask`] is defined but nothing constructs or
/// consumes one — real icon artwork, loaded from host-supplied bytes per
/// #173's sandboxed-asset-loading constraint, is its own currently
/// untracked piece of work) — so this draws a representative glyph
/// character chosen deterministically from `icon.icon` via
/// [`icon_glyph_for_id`], not the icon's actual artwork. Unlike a
/// repositioned/rescaled placeholder shape, two different `IconId`s
/// genuinely render different pixel silhouettes here (different letterforms
/// have different bitmap coverage, not just a translated copy of the same
/// shape — see `different_icon_ids_render_genuinely_different_silhouettes`
/// below), because it is the *real* text-rasterization path, not an
/// approximation of one.
fn tessellate_icon(
    triangles: &mut Vec<GuiTriangle>,
    icon: &Icon,
    text_system: &dyn TextSystem,
    device_pixel_ratio: f32,
) {
    let glyph = icon_glyph_for_id(icon.icon.0);
    // Pick the bitmap scale (an integer multiple of `REFERENCE_FONT_SIZE_PX`,
    // per `bitmap_scale`'s quantization) whose glyph cell height comes
    // closest to filling the icon box, so the glyph reads clearly at
    // whatever size the caller drew the icon.
    let target_scale = (icon.rect.size.height / GLYPH_CELL_HEIGHT_PX)
        .round()
        .max(1.0);
    let font_size_px = target_scale * REFERENCE_FONT_SIZE_PX;

    let text = Text {
        rect: icon.rect,
        content: glyph.to_string(),
        style: TextStyle {
            base_direction: Default::default(),
            font: FontFaceId(0),
            font_size_px,
            line_height_px: icon.rect.size.height,
            color: icon.tint,
            align: TextAlign::Center,
            weight: FontWeight::Regular,
        },
    };
    // A placeholder is of the bitmap face; fonts of the system would draw it
    // where this pass cannot.
    if text_system.has_system_fonts() {
        tessellate_text(
            triangles,
            &text,
            &BitmapTextSystem::new(),
            device_pixel_ratio,
        );
    } else {
        tessellate_text(triangles, &text, text_system, device_pixel_ratio);
    }
}

/// How many whole lines fit in a box, at least one. The slack absorbs float
/// error in the box height and is far too small to admit an extra line.
pub(crate) fn line_budget(height: f32, line_height: f32) -> usize {
    (((height + 1.0 / 128.0) / line_height).floor() as usize).max(1)
}

pub(crate) fn map_align(align: TextAlign) -> MikuiTextAlign {
    match align {
        TextAlign::Start => MikuiTextAlign::Start,
        TextAlign::Center => MikuiTextAlign::Center,
        TextAlign::End => MikuiTextAlign::End,
    }
}

fn push_text_cell(triangles: &mut Vec<GuiTriangle>, origin: Point, size: f32, color: Color) {
    let rect = Rect::new(origin, Size::new(size, size));
    push_rect(
        triangles,
        rect.expand(size * 0.2),
        color.multiply_alpha(0.16),
    );
    push_rect(triangles, rect, color);
}

fn push_rect(triangles: &mut Vec<GuiTriangle>, rect: Rect, color: Color) {
    if rect.size.width <= 0.0 || rect.size.height <= 0.0 || color.a <= 0.0 {
        return;
    }
    push_quad(triangles, rect, color, QuadAA::None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WgpuTheme;
    use crate::types::{Scene, Size, Stroke, Text};

    #[test]
    fn a_ring_of_a_moving_width_stays_off_the_box_it_surrounds() {
        let ring = Primitive::Quad(Quad {
            rect: Rect::new(Point::new(21.67, 45.67), Size::new(68.66, 36.66)),
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(12.33),
            stroke: Some(Stroke {
                color: Color::TRANSPARENT,
                width: 2.33,
            }),
        });
        let snapped = snap_stroked_quads(std::slice::from_ref(&ring), 1., 1., None);
        let Primitive::Quad(quad) = &snapped[0] else {
            panic!("a quad");
        };
        assert_eq!(quad.rect.origin, Point::new(22., 46.));
        // It ends where the box begins, at 24 and 48.
        assert_eq!(quad.stroke.unwrap().width, 2.);
        // Equal borders stay equal wherever they are, at 150 % too.
        for at in [1., 2.] {
            let border = Primitive::Quad(Quad {
                rect: Rect::new(Point::new(at, at), Size::new(40., 20.)),
                fill: Color::TRANSPARENT,
                corner_radii: CornerRadii::all(0.),
                stroke: Some(Stroke {
                    color: Color::TRANSPARENT,
                    width: 1.,
                }),
            });
            let snapped = snap_stroked_quads(std::slice::from_ref(&border), 1.5, 1.5, None);
            let Primitive::Quad(quad) = &snapped[0] else {
                panic!("a quad");
            };
            assert_eq!(quad.stroke.unwrap().width, 1., "at {at}");
        }
    }

    /// The set of occupied pixel cells a tessellated icon's triangles
    /// cover, normalized to the icon's own local coordinate frame (its
    /// `rect.origin` subtracted out). `push_text_cell` draws one 1×1 quad
    /// per non-zero glyph pixel with the quad's own origin at that pixel's
    /// position, so each triangle's first point *is* a pixel coordinate —
    /// collecting those (not the triangle's bounding box) captures the
    /// actual rendered silhouette, not just its extent.
    fn icon_pixel_cells(
        triangles: &[GuiTriangle],
        rect_origin: Point,
    ) -> std::collections::BTreeSet<(i32, i32)> {
        triangles
            .iter()
            .map(|t| {
                let p = t.points[0];
                (
                    (p.x - rect_origin.x).round() as i32,
                    (p.y - rect_origin.y).round() as i32,
                )
            })
            .collect()
    }

    #[test]
    fn clip_markers_tessellate_to_no_triangles() {
        // #336: `PushClip`/`PopClip` carry no geometry of their own — only
        // the ordered render path (`render_command::RenderLane::Clip`)
        // consumes them, to drive the GPU scissor rect, not the
        // tessellator.
        let system = BitmapTextSystem::new();
        let prims = vec![
            Primitive::PushClip(Rect::new(Point::new(0.0, 0.0), Size::new(64.0, 64.0))),
            Primitive::PopClip,
        ];
        assert!(tessellate_primitives(&prims, &system, 1.0).is_empty());
    }

    #[test]
    fn different_icon_ids_render_genuinely_different_silhouettes() {
        // Regression (#191 review): `tessellate_icon` used to ignore
        // `icon.icon` entirely (every icon rendered one fixed tinted rect),
        // then, in a first fix pass, varied only a rect's size/offset by
        // id — geometrically different triangles, but still the same
        // silhouette shape, not a different icon. This reuses the real
        // bitmap-glyph rasterization path (`tessellate_text`'s own
        // pipeline) to draw a different built-in glyph per `IconId`, so two
        // different ids must cover genuinely different sets of pixel
        // cells — not a translated/rescaled copy of the same cell pattern.
        let text_system = BitmapTextSystem::new();
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0));
        let tint = Color::rgba(1.0, 1.0, 1.0, 1.0);

        let mut a = Vec::new();
        tessellate_icon(
            &mut a,
            &Icon {
                rect,
                icon: crate::types::IconId(1),
                tint,
            },
            &text_system,
            1.0,
        );
        let mut b = Vec::new();
        tessellate_icon(
            &mut b,
            &Icon {
                rect,
                icon: crate::types::IconId(2),
                tint,
            },
            &text_system,
            1.0,
        );

        assert!(!a.is_empty());
        assert!(!b.is_empty());

        let cells_a = icon_pixel_cells(&a, rect.origin);
        let cells_b = icon_pixel_cells(&b, rect.origin);
        assert_ne!(
            cells_a, cells_b,
            "two different IconIds must cover genuinely different pixel cells, \
             not just a translated/rescaled copy of the same shape"
        );
        // A strictly-translated copy of the same shape would still differ
        // as *sets* (different absolute positions) while having the same
        // *size* (cell count) and the same shape once re-centered on its
        // own bounding box. Require the cell count itself to differ too,
        // which a pure translation/rescale of one shared rect shape could
        // still satisfy by chance but two distinct letterforms reliably
        // don't (confirmed for this exact id pair).
        assert_ne!(
            cells_a.len(),
            cells_b.len(),
            "expected IconId(1) and IconId(2)'s distinct glyph letterforms to cover a \
             different number of pixels, not just different positions (confirmed for \
             this exact id pair; a pure translation/rescale of one shared shape could \
             coincidentally pass this check too, but the set-equality check above is \
             the one that actually rules that out in general)"
        );
    }

    #[test]
    fn same_icon_id_tessellates_identically_across_calls() {
        // The glyph choice must still be deterministic — same id, same
        // output — so it stays stable across frames (no per-frame jitter).
        let text_system = BitmapTextSystem::new();
        let rect = Rect::new(Point::new(4.0, 4.0), Size::new(16.0, 16.0));
        let icon = Icon {
            rect,
            icon: crate::types::IconId(42),
            tint: Color::rgba(0.5, 0.5, 0.5, 1.0),
        };

        let mut first = Vec::new();
        tessellate_icon(&mut first, &icon, &text_system, 1.0);
        let mut second = Vec::new();
        tessellate_icon(&mut second, &icon, &text_system, 1.0);

        assert_eq!(first, second);
    }

    #[test]
    fn icon_renders_a_real_glyph_not_a_blank_or_fallback_box() {
        // Every entry in `ICON_GLYPHS` must be a real bitmap-table glyph,
        // not one that silently falls back to `FALLBACK_GLYPH` (the hollow
        // box every unmapped codepoint renders) — a placeholder that's
        // secretly the same fallback shape for every id would defeat the
        // "genuinely different silhouette" guarantee above.
        for &glyph in ICON_GLYPHS {
            let bits = mikui_text::bitmap_glyph(glyph);
            assert!(
                !mikui_text::bitmap::is_fallback_glyph(&bits),
                "ICON_GLYPHS entry {glyph:?} has no real bitmap-table glyph \
                 and silently renders the fallback box instead"
            );
        }
    }

    #[test]
    fn icon_ids_beyond_the_catalog_never_alias_a_real_icon() {
        // Regression (#191 review): `% ICON_GLYPHS.len()` wrapped around,
        // so IconId(1) and IconId(ICON_GLYPHS.len() as u64 + 1) rendered
        // the exact same glyph — an out-of-catalog id silently impersonated
        // a real, different icon instead of being visibly unresolved.
        let in_catalog = icon_glyph_for_id(1);
        let wrapped_around = icon_glyph_for_id(ICON_GLYPHS.len() as u64 + 1);
        assert_ne!(
            in_catalog, wrapped_around,
            "an id past the catalog's end must not silently alias IconId(1)'s glyph"
        );
        assert_eq!(wrapped_around, UNKNOWN_ICON_GLYPH);

        // The glyph for an out-of-catalog id must actually render as the
        // bitmap table's fallback box, not another real letterform under
        // a different name.
        let bits = mikui_text::bitmap_glyph(UNKNOWN_ICON_GLYPH);
        assert!(
            mikui_text::bitmap::is_fallback_glyph(&bits),
            "UNKNOWN_ICON_GLYPH must render as the real fallback box, so an \
             unresolved icon looks visibly unresolved"
        );

        // Every id actually inside the catalog must still resolve to its
        // own real, distinct glyph — this fix must not turn in-range ids
        // into fallbacks too.
        for id in 0..ICON_GLYPHS.len() as u64 {
            assert_eq!(icon_glyph_for_id(id), ICON_GLYPHS[id as usize]);
        }
    }

    #[test]
    fn icon_glyph_is_non_empty_and_fills_most_of_the_icon_box() {
        // Sanity check that the chosen glyph actually paints visible
        // pixels at a realistic icon size (not, say, collapsing to zero
        // triangles because the computed font size rounds down to
        // nothing).
        let text_system = BitmapTextSystem::new();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(16.0, 16.0));
        let mut triangles = Vec::new();
        tessellate_icon(
            &mut triangles,
            &Icon {
                rect,
                icon: crate::types::IconId(7),
                tint: Color::rgba(1.0, 1.0, 1.0, 1.0),
            },
            &text_system,
            1.0,
        );
        assert!(
            !triangles.is_empty(),
            "a representative icon glyph must render at least one pixel"
        );
        for triangle in &triangles {
            for point in triangle.points {
                assert!(
                    point.x >= rect.origin.x - 1.0 && point.x <= rect.width_end() + 1.0,
                    "glyph pixel at {point:?} should stay roughly within the icon box"
                );
                assert!(
                    point.y >= rect.origin.y - 1.0 && point.y <= rect.height_end() + 1.0,
                    "glyph pixel at {point:?} should stay roughly within the icon box"
                );
            }
        }
    }

    #[test]
    fn text_tessellation_produces_triangles() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        scene.text(Text {
            rect: Rect::new(Point::new(8.0, 8.0), Size::new(220.0, 24.0)),
            content: "Undo Ctrl/Cmd+Z".to_string(),
            style: WgpuTheme::default().body_style(),
        });

        let triangles = tessellate_scene(&scene);
        assert!(!triangles.is_empty());
        assert!(triangles.iter().all(|triangle| triangle.color.a > 0.0));
    }

    #[test]
    fn backdrop_primitive_yields_no_triangles() {
        // #187: `Backdrop` draws on its own GPU pass (`render::backdrop`),
        // never through this triangle tessellator — the fallback path that
        // emits no `Backdrop` at all is how the "no blur cost" acceptance
        // criterion holds, but this proves the primitive itself is also a
        // no-op here even when it IS present in the scene.
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        scene.backdrop(crate::types::Backdrop {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 60.0)),
            corner_radii: CornerRadii::all(12.0),
            blur_radius: 24.0,
            tint: Color::rgba(0.0, 0.0, 0.0, 0.4),
        });
        assert!(tessellate_scene(&scene).is_empty());
    }

    #[test]
    fn shadow_with_zero_blur_keeps_one_fill_with_authored_corners() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        let rect = Rect::new(Point::new(20.0, 20.0), Size::new(100.0, 40.0));
        let shadow = Shadow {
            rect,
            blur_radius: 0.0,
            spread: 3.0,
            color: Color::rgba(0.2, 0.3, 0.4, 0.5),
            corner_radii: CornerRadii {
                top_left: 8.0,
                top_right: 4.0,
                bottom_right: 30.0,
                bottom_left: 0.0,
            },
            offset_x: -5.0,
            offset_y: 7.0,
        };
        scene.shadow(shadow);
        let expanded = Rect::new(Point::new(12.0, 24.0), Size::new(106.0, 46.0));

        let triangles = tessellate_scene(&scene);
        assert_eq!(triangles.len(), 2);
        for triangle in triangles {
            assert_eq!(triangle.color, shadow.color.with_alpha(0.3));
            assert_eq!(
                triangle.aa,
                QuadAA::Fill {
                    rect: expanded,
                    radii: CornerRadii {
                        top_left: 11.0,
                        top_right: 7.0,
                        bottom_right: 23.0,
                        bottom_left: 3.0,
                    },
                }
            );
        }

        let mut triangles = Vec::new();
        tessellate_shadow(
            &mut triangles,
            Shadow {
                corner_radii: CornerRadii::all(0.0),
                ..shadow
            },
            QUAD_AA_FEATHER_PX,
        );
        let mut expected = Vec::new();
        push_rect(&mut expected, expanded, shadow.color.with_alpha(0.3));
        assert_eq!(triangles, expected);
    }

    #[test]
    fn shadow_bands_cover_the_falloff_once_at_monotone_target_alphas() {
        let mut scene = Scene::new(Size::new(240.0, 180.0));
        scene.shadow(Shadow {
            rect: Rect::new(Point::new(60.0, 70.0), Size::new(100.0, 60.0)),
            blur_radius: 80.0,
            spread: -3.0,
            color: Color::rgba(0.2, 0.3, 0.4, 0.8),
            corner_radii: CornerRadii {
                top_left: 8.0,
                top_right: 4.0,
                bottom_right: 16.0,
                bottom_left: 0.0,
            },
            offset_x: 5.0,
            offset_y: -7.0,
        });
        let triangles = tessellate_scene(&scene);

        // Probe through both the inset top edge (y=66) and the top-left
        // arc (center 73,71 and inset radius 5). Stay off mesh edges and
        // the silhouette's one-pixel AA fringe.
        let probes: [fn(f32) -> Point; 2] = [
            |distance: f32| Point::new(113.37, 66.0 - distance),
            |distance: f32| {
                let diagonal = (5.0 + distance) * std::f32::consts::FRAC_1_SQRT_2;
                Point::new(73.23 - diagonal, 71.0 - diagonal)
            },
        ];
        for sample in probes {
            let mut previous_alpha = 1.0;
            for step in 0..=8 {
                let point = sample(7.0 * step as f32);
                let mut covering = triangles.iter().filter(|triangle| {
                    if let QuadAA::Fill { rect, radii } = triangle.aa {
                        assert_eq!(rect.center(), Point::new(115.0, 93.0));
                        assert_eq!(radii.top_left, 57.5);
                        let radius = radii.top_left;
                        let dx = (rect.origin.x + radius - point.x).max(0.0);
                        let dy = (rect.origin.y + radius - point.y).max(0.0);
                        if dx.hypot(dy) > radius {
                            return false;
                        }
                    }
                    triangle_contains_interior(triangle, point)
                });
                let alpha = covering.next().map_or(0.0, |triangle| triangle.color.a);
                assert!(covering.next().is_none(), "multiple blends at {point:?}");
                let expected = 0.48 * (1.0 - step as f32 / 8.0);
                assert!((alpha - expected).abs() < 1e-6, "step {step}: {alpha}");
                assert!(alpha < previous_alpha);
                previous_alpha = alpha;
            }
        }
    }

    #[test]
    fn shadow_with_collapsed_inner_contours_fills_at_the_first_surviving_alpha() {
        let mut triangles = Vec::new();
        tessellate_shadow(
            &mut triangles,
            Shadow {
                rect: Rect::new(Point::new(30.0, 30.0), Size::new(10.0, 8.0)),
                blur_radius: 80.0,
                spread: -18.0,
                color: Color::rgba(0.0, 0.0, 0.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                offset_x: 0.0,
                offset_y: 0.0,
            },
            QUAD_AA_FEATHER_PX,
        );
        let point = Point::new(35.3, 34.2);
        let mut covering = triangles
            .iter()
            .filter(|triangle| triangle_contains_interior(triangle, point));
        let center = covering
            .next()
            .expect("surviving contour must fill the center");
        assert!((center.color.a - 0.45).abs() < 1e-6);
        assert!(covering.next().is_none());
    }

    fn triangle_contains_interior(triangle: &GuiTriangle, point: Point) -> bool {
        let [a, b, c] = triangle.points;
        [(a, b), (b, c), (c, a)].into_iter().all(|(from, to)| {
            (to.x - from.x) * (point.y - from.y) > (to.y - from.y) * (point.x - from.x)
        })
    }

    #[test]
    fn empty_text_yields_no_triangles() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        scene.text(Text {
            rect: Rect::new(Point::new(8.0, 8.0), Size::new(220.0, 24.0)),
            content: String::new(),
            style: WgpuTheme::default().body_style(),
        });
        assert!(tessellate_scene(&scene).is_empty());
    }

    // ---- Phase 4 variant B: bitmap device-pixel snap (#157 step 8) --------

    // dame-rubric.md § Phase 4 variant B (N): the snap function itself,
    // tested in isolation with exact control over the sub-pixel sweep —
    // the same literal claim as Phase 3's Slug baseline snap ("100
    // sub-pixel offsets across one physical-pixel period group into
    // exactly 2 piecewise-constant cells, split at the period's midpoint").
    #[test]
    fn snap_to_physical_pixel_is_piecewise_constant_over_one_period() {
        let base = 10.0f32;
        let mut values = Vec::with_capacity(100);
        for i in 0..100 {
            let t = i as f32 / 100.0;
            values.push(snap_to_physical_pixel(base + t, 1.0));
        }
        let mut distinct = values.clone();
        distinct.dedup();
        assert_eq!(
            distinct,
            vec![10.0, 11.0],
            "expected exactly 2 cells (nearest-pixel snap), got {distinct:?}"
        );
        for (i, &v) in values.iter().enumerate() {
            let t = i as f32 / 100.0;
            let expected = if t < 0.5 { 10.0 } else { 11.0 };
            assert_eq!(
                v, expected,
                "offset {t} landed in the wrong cell (value {v})"
            );
        }
    }

    #[test]
    fn snap_to_physical_pixel_scales_grid_with_device_pixel_ratio() {
        for dpr in [1.0f32, 1.5, 2.0, 3.0] {
            let base = 10.0f32;
            let mut values = Vec::with_capacity(100);
            for i in 0..100 {
                let t = (i as f32 / 100.0) / dpr;
                values.push(snap_to_physical_pixel(base + t, dpr));
            }
            let mut distinct = values.clone();
            distinct.dedup();
            assert_eq!(
                distinct.len(),
                2,
                "device_pixel_ratio {dpr}: expected 2 cells, got {distinct:?}"
            );
            let delta = distinct[1] - distinct[0];
            assert!(
                (delta - 1.0 / dpr).abs() < 1e-4,
                "device_pixel_ratio {dpr}: cell delta {delta} should be one physical \
                 pixel (1/{dpr} logical px)"
            );
        }
    }

    /// Tessellate a single "#" glyph at `font_size_px`, `rect_origin_y`, and
    /// `device_pixel_ratio`, returning the minimum Y coordinate across every
    /// emitted triangle vertex — a stand-in for the glyph cell's overall
    /// screen position that shifts in lockstep with `base_y` regardless of
    /// which specific bits are "on" in the raster.
    fn min_triangle_y(font_size_px: f32, rect_origin_y: f32, device_pixel_ratio: f32) -> f32 {
        let system = BitmapTextSystem::new();
        let mut style = WgpuTheme::default().body_style();
        style.font_size_px = font_size_px;
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        scene.text(Text {
            rect: Rect::new(Point::new(8.0, rect_origin_y), Size::new(220.0, 40.0)),
            content: "#".to_string(),
            style,
        });
        let triangles = tessellate_primitives(&scene.primitives, &system, device_pixel_ratio);
        assert!(
            !triangles.is_empty(),
            "\"#\" must tessellate to some triangles"
        );
        triangles
            .iter()
            .flat_map(|t| t.points.iter().map(|p| p.y))
            .fold(f32::INFINITY, f32::min)
    }

    // Integration-level proof that `tessellate_text` actually wires the snap
    // in (gated correctly) through the real `Scene` -> `tessellate_primitives`
    // path, rather than the math being correct in isolation but never reached.
    #[test]
    fn bitmap_position_snap_moves_in_quantized_physical_pixel_steps_at_every_font_size() {
        // Codex round 1 of the Phase 4 PR review: an earlier cut gated this
        // snap on the same small-text threshold Phase 3 uses for Slug, which
        // left the demo's own 16px label (`examples/text`) unsnapped — Codex
        // plan step 8 says "snap every glyph to device pixels", with no
        // threshold. Sweep several sizes, explicitly including the real
        // demo label size (16px), to prove there is no such gate anymore.
        let device_pixel_ratio = 2.0f32;
        for font_size_px in [12.0f32, 16.0, 20.0, 48.0] {
            let mut values = Vec::with_capacity(100);
            for i in 0..100 {
                let rect_origin_y = 8.0 + i as f32 * 0.05;
                values.push(min_triangle_y(
                    font_size_px,
                    rect_origin_y,
                    device_pixel_ratio,
                ));
            }
            let mut distinct = values.clone();
            distinct.dedup();
            assert!(
                distinct.len() < values.len(),
                "font_size_px {font_size_px}: bitmap text position must be quantized, \
                 not continuous ({} distinct of {})",
                distinct.len(),
                values.len()
            );
            for w in distinct.windows(2) {
                let step = w[1] - w[0];
                assert!(
                    (step - 1.0 / device_pixel_ratio).abs() < 1e-4,
                    "font_size_px {font_size_px}: quantization step {step} must equal \
                     one physical pixel (1/{device_pixel_ratio} logical px)"
                );
            }
        }
    }

    // ---- #212: rounded Quad corner tessellation ---------------------------

    fn fill_triangle_area(triangle: &GuiTriangle) -> f32 {
        let [a, b, c] = triangle.points;
        ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs() * 0.5
    }

    #[test]
    fn zero_corner_radii_fill_only_still_uses_the_plain_rect_fast_path() {
        // No stroke means no second draw to overlap the fill's own edge, so
        // this case has no #267-review-follow-up double-composite bug to
        // fix (see `zero_corner_radii_fill_and_stroke_uses_the_combined_sdf_
        // shape_not_two_overlapping_draws` below) — it stays the cheap,
        // hard-edged `push_rect` path, same as pre-#212/#502.
        let quad = Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 40.0)),
            fill: Color::rgb(1.0, 0.0, 0.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        };
        let mut triangles = Vec::new();
        tessellate_quad(&mut triangles, quad, QUAD_AA_FEATHER_PX);
        assert_eq!(triangles.len(), 2, "a fill-only plain rect is 2 triangles");
        for triangle in &triangles {
            assert_eq!(
                triangle.aa,
                QuadAA::None,
                "a fill-only straight-edged quad needs no SDF test"
            );
        }
    }

    #[test]
    fn zero_corner_radii_fill_and_stroke_uses_the_combined_sdf_shape_not_two_overlapping_draws() {
        // #267 review follow-up: this used to be a fill-rect draw plus 4
        // separate stroke-band draws, each overlapping the fill's own edge
        // (and each other, at the 4 corners) — two independently-blended
        // draws of the same region compound a node's opacity instead of
        // applying it once (opaque fill+stroke at opacity 0.5 read border
        // alpha 0.75, not 0.5). Routing through the same combined
        // fill+stroke SDF shape #502 review round 2 built for the rounded
        // case — with all-zero radii — fixes this: one bounding-box quad
        // (2 triangles), not 10.
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 40.0));
        let radii = CornerRadii::all(0.0);
        let quad = Quad {
            rect,
            fill: Color::rgb(1.0, 0.0, 0.0),
            corner_radii: radii,
            stroke: Some(Stroke {
                color: Color::rgb(0.0, 1.0, 0.0),
                width: 2.0,
            }),
        };
        let mut triangles = Vec::new();
        tessellate_quad(&mut triangles, quad, QUAD_AA_FEATHER_PX);
        assert_eq!(
            triangles.len(),
            2,
            "a zero-radius fill+stroke quad is one bounding-box quad (2 triangles), \
             not a separate fill draw plus 4 separate stroke-band draws"
        );
        for triangle in &triangles {
            assert_eq!(
                triangle.aa,
                QuadAA::FillStroke {
                    rect,
                    radii,
                    stroke_color: quad.stroke.unwrap().color,
                    stroke_width: 2.0,
                },
                "the combined shape must carry zero radii through unchanged — the SDF \
                 degenerates to a sharp box on its own, no special-casing needed"
            );
        }
    }

    #[test]
    fn rounded_quad_fill_emits_one_feathered_bbox_quad_tagged_for_the_sdf_test() {
        // #496: the faceted-fan fill (one triangle per boundary segment,
        // flat-colored, hard-edged) is gone — a rounded `Quad`'s fill is now
        // one bounding-box quad whose fragments `ui_triangles.wgsl`'s SDF
        // coverage test clips to the true analytic circular-arc corners.
        let width = 80.0;
        let height = 40.0;
        let radius = 10.0;
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(width, height));
        let radii = CornerRadii::all(radius);
        let quad = Quad {
            rect,
            fill: Color::rgb(1.0, 1.0, 1.0),
            corner_radii: radii,
            stroke: None,
        };
        let mut triangles = Vec::new();
        tessellate_quad(&mut triangles, quad, QUAD_AA_FEATHER_PX);

        assert_eq!(
            triangles.len(),
            2,
            "a rounded fill is one bounding-box quad (2 triangles), not a faceted fan"
        );

        let area: f32 = triangles.iter().map(fill_triangle_area).sum();
        let expected_bbox_area =
            (width + 2.0 * QUAD_AA_FEATHER_PX) * (height + 2.0 * QUAD_AA_FEATHER_PX);
        assert!(
            (area - expected_bbox_area).abs() < 1e-3,
            "the bbox quad's own area {area} should match the feather-padded rect \
             {expected_bbox_area}"
        );

        for triangle in &triangles {
            assert_eq!(
                triangle.aa,
                QuadAA::Fill { rect, radii },
                "every vertex must carry the *un*padded rect/radii as the SDF's own \
                 reference boundary"
            );
        }
    }

    /// Area-of-the-bbox check for [`tessellate_primitives_with_scale`]'s own
    /// `feather_px` computation (#267 review follow-up, bug 2) — the AA
    /// feather padding a rounded `Quad`'s fill/stroke geometry carries must
    /// grow as `device_pixel_ratio * node_scale` shrinks, so the *active
    /// transform's* later position scaling doesn't clip it back down below
    /// a real physical pixel. Checked through the bbox area it produces
    /// (the same proxy `rounded_quad_fill_emits_one_feathered_bbox_quad_
    /// tagged_for_the_sdf_test` above already uses), not by calling the
    /// private `feather_px` formula directly, so a future refactor of how
    /// it's computed can't silently stop testing the actual observable
    /// contract.
    #[test]
    fn tessellate_primitives_with_scale_grows_the_quad_feather_as_scale_and_dpr_shrink() {
        fn bbox_area_for(device_pixel_ratio: f32, node_scale: f32) -> f32 {
            let width = 80.0;
            let height = 40.0;
            let rect = Rect::new(Point::new(0.0, 0.0), Size::new(width, height));
            let quad = Primitive::Quad(Quad {
                rect,
                fill: Color::rgb(1.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(10.0),
                stroke: None,
            });
            let system = BitmapTextSystem::new();
            let triangles =
                tessellate_primitives_with_scale(&[quad], &system, device_pixel_ratio, node_scale);
            triangles.iter().map(fill_triangle_area).sum()
        }

        let width = 80.0;
        let height = 40.0;

        // Untransformed, DPR 1: byte-for-byte the pre-#267 margin (1
        // logical unit on every side) — no behavior change for the common
        // case.
        let default_area = bbox_area_for(1.0, 1.0);
        let default_expected = (width + 2.0) * (height + 2.0);
        assert!(
            (default_area - default_expected).abs() < 1e-3,
            "untransformed, DPR 1 must match the original fixed 1-unit margin: \
             got {default_area}, expected {default_expected}"
        );

        // Scale 0.25, DPR 1: the margin must grow to 4 local units on every
        // side (1.0 / 0.25) so it still reaches 1 physical pixel after the
        // position transform scales it back down by 0.25.
        let scaled_area = bbox_area_for(1.0, 0.25);
        let scaled_expected = (width + 2.0 * 4.0) * (height + 2.0 * 4.0);
        assert!(
            (scaled_area - scaled_expected).abs() < 1e-3,
            "scale 0.25, DPR 1 must grow the margin to 4 local units: \
             got {scaled_area}, expected {scaled_expected}"
        );

        // Untransformed node, DPR 0.5 (a zoomed-out browser tab, per
        // `render::shadow::shadow_vertices`'s own analogous margin): the
        // margin must grow to 2 local units on every side (1.0 / 0.5), the
        // same formula applying to device pixel ratio alone.
        let dpr_area = bbox_area_for(0.5, 1.0);
        let dpr_expected = (width + 2.0 * 2.0) * (height + 2.0 * 2.0);
        assert!(
            (dpr_area - dpr_expected).abs() < 1e-3,
            "DPR 0.5, untransformed must grow the margin to 2 local units: \
             got {dpr_area}, expected {dpr_expected}"
        );

        // Scale/DPR above 1.0 must never *shrink* the margin below the
        // original 1-unit floor — there is no bug to fix there, only
        // wasted overdraw to avoid introducing.
        let shrink_area = bbox_area_for(2.0, 2.0);
        assert!(
            (shrink_area - default_expected).abs() < 1e-3,
            "scale/DPR above 1.0 must stay floored at the original 1-unit margin: \
             got {shrink_area}, expected {default_expected}"
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn oversized_corner_radii_are_clamped_to_half_the_shorter_side() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 10.0));
        let radii = clamp_corner_radii(rect, CornerRadii::all(1000.0));
        let max_r = 5.0; // half of the shorter side (10.0)
        assert_eq!(radii, CornerRadii::all(max_r));

        let boundary = rounded_rect_boundary(rect, radii, CORNER_ARC_SEGMENTS);
        for p in &boundary {
            assert!(
                (-1e-3..=20.0 + 1e-3).contains(&p.x) && (-1e-3..=10.0 + 1e-3).contains(&p.y),
                "a clamped boundary point must stay within the rect, got {p:?}"
            );
        }
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn asymmetric_corner_radii_only_round_the_requested_corners() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0));
        let radii = CornerRadii {
            top_left: 10.0,
            top_right: 0.0,
            bottom_right: 0.0,
            bottom_left: 0.0,
        };
        let boundary = rounded_rect_boundary(rect, radii, CORNER_ARC_SEGMENTS);
        // The top-right, bottom-right and bottom-left arcs all degenerate to
        // their rect corner; only the top-left arc sweeps away from (0, 0).
        assert!(boundary.contains(&Point::new(40.0, 0.0)));
        assert!(boundary.contains(&Point::new(40.0, 40.0)));
        assert!(boundary.contains(&Point::new(0.0, 40.0)));
        assert!(
            !boundary.contains(&Point::new(0.0, 0.0)),
            "a rounded top-left corner must never touch the exact (0, 0) corner point"
        );
    }

    #[test]
    fn rounded_quad_fill_and_stroke_emits_one_feathered_bbox_quad_tagged_for_the_sdf_test() {
        // #502 review round 2: fill and stroke must be ONE draw, not a
        // separate fill quad plus a separate stroke quad (that double-
        // composites their shared outer edge — see
        // `push_rounded_rect_fill_and_stroke`'s own doc comment). So a
        // rounded `Quad` with both now emits exactly one bounding-box quad,
        // tagged `QuadAA::FillStroke`, carrying the stroke's own color and
        // (clamped) width alongside the fill color every variant already
        // carries as `GuiTriangle::color`.
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 40.0));
        let radius = 10.0;
        let radii = CornerRadii::all(radius);
        let width = 4.0;
        let fill_color = Color::rgb(1.0, 1.0, 1.0);
        let stroke_color = Color::rgb(0.0, 0.0, 1.0);
        let mut triangles = Vec::new();
        push_rounded_rect_fill_and_stroke(
            &mut triangles,
            rect,
            radii,
            fill_color,
            stroke_color,
            width,
            QUAD_AA_FEATHER_PX,
        );

        assert_eq!(
            triangles.len(),
            2,
            "a rounded fill+stroke is one bounding-box quad (2 triangles), not two"
        );

        // The SDF's own outer reference: the quad's *own outer* contour —
        // the same one a `Fill` at this `rect`/`radii` would use — plus the
        // stroke's own color/(clamped) width; the shader picks fill vs.
        // stroke color and tests outer coverage from these, never a
        // separately-clamped radius.
        for triangle in &triangles {
            assert_eq!(
                triangle.color, fill_color,
                "the fill color travels as GuiTriangle::color"
            );
            assert_eq!(
                triangle.aa,
                QuadAA::FillStroke {
                    rect,
                    radii,
                    stroke_color,
                    stroke_width: width
                },
                "the SDF reference must be the quad's own outer contour"
            );
        }
    }

    #[test]
    fn rounded_quad_fill_and_stroke_clamps_width_to_half_the_shorter_side() {
        // #496: `inset_amount`'s old geometric clamp still applies — a
        // `width` wider than half the rect's shorter side must clamp rather
        // than invert the (shader-side) inner boundary.
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 10.0));
        let mut triangles = Vec::new();
        push_rounded_rect_fill_and_stroke(
            &mut triangles,
            rect,
            CornerRadii::all(2.0),
            Color::rgb(1.0, 1.0, 1.0),
            Color::rgb(0.0, 0.0, 1.0),
            1000.0,
            QUAD_AA_FEATHER_PX,
        );
        for triangle in &triangles {
            match triangle.aa {
                QuadAA::FillStroke { stroke_width, .. } => {
                    assert_eq!(
                        stroke_width, 5.0,
                        "width must clamp to half the shorter side (10.0)"
                    )
                }
                other => panic!("expected QuadAA::FillStroke, got {other:?}"),
            }
        }
    }

    /// #504 sixth follow-up review, fifth round: the review's own P2 —
    /// a `±1.0e4` finite sentinel stood in for "no active ancestor clip"
    /// on `PushSelectionPass`'s open-ended plain passes, so any real
    /// scene geometry positioned beyond that margin from the origin (a
    /// wide canvas, a field scrolled far from the origin) silently
    /// dropped out of the "unbounded" side the moment a selection
    /// existed — "renders normally until selection begins" was exactly
    /// this: before a selection, no `PushSelectionPass` fires at all, so
    /// the sentinel never mattered; the instant one does, every pass's
    /// clip narrows against a region that may not even overlap where
    /// the field's real content actually is. Drives a real
    /// `text_field_editable` positioned at x≈12,000 (just past the old
    /// margin) and again near the 16,384 scene-width boundary the
    /// review's own report named, asserts the highlight's own fill
    /// still spans its real (non-empty, non-truncated) range, and that
    /// plain (non-selected) ink still exists on both sides of it.
    #[test]
    fn selection_passes_do_not_drop_plain_ink_far_from_the_origin() {
        use crate::components::text_field_editable;
        use crate::text_edit::TextEditState;

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let style = theme.input(true);
        let value = "mikui field value";

        for origin_x in [11_900.0_f32, 16_300.0_f32] {
            let rect = Rect::new(Point::new(origin_x, 10.0), Size::new(200.0, 36.0));
            let mut state = TextEditState::new(value);
            state.move_home(false);
            state.move_right(false);
            for _ in 0..3 {
                state.move_right(true);
            }
            let mut scene = Scene::new(Size::new(origin_x + 400.0, 400.0));
            text_field_editable(
                &mut scene,
                rect,
                &state,
                style,
                &text_system,
                FontId::BITMAP,
                false,
            );
            let Some(highlight) = scene.primitives.iter().find_map(|p| match p {
                Primitive::PushSelectionPass(r, crate::types::SelectionPass::Selected) => Some(*r),
                _ => None,
            }) else {
                panic!("origin_x {origin_x}: field must produce a real highlight");
            };

            let triangles = tessellate_primitives(&scene.primitives, &text_system, 1.0);

            let fill_xs: Vec<f32> = triangles
                .iter()
                .filter(|t| t.color == style.selection_fill)
                .flat_map(|t| t.points.iter().map(|p| p.x))
                .collect();
            assert!(
                !fill_xs.is_empty(),
                "origin_x {origin_x}: the highlight's own fill produced no \
                 triangles at all — the old margin sentinel clipped it away \
                 entirely"
            );
            let fill_min = fill_xs.iter().cloned().fold(f32::INFINITY, f32::min);
            let fill_max = fill_xs.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
            assert!(
                fill_min >= highlight.origin.x - 1.0 && fill_max <= highlight.width_end() + 1.0,
                "origin_x {origin_x}: highlight fill x-range [{fill_min}, {fill_max}] \
                 doesn't match the real highlight [{}, {})",
                highlight.origin.x,
                highlight.width_end()
            );
            assert!(
                fill_max - fill_min > highlight.size.width * 0.5,
                "origin_x {origin_x}: highlight fill span {} is far narrower than \
                 the real highlight's own width {} — truncated by the old margin",
                fill_max - fill_min,
                highlight.size.width
            );

            let plain_xs: Vec<f32> = triangles
                .iter()
                .filter(|t| t.color == style.text_color)
                .flat_map(|t| t.points.iter().map(|p| p.x))
                .collect();
            assert!(
                plain_xs.iter().any(|&x| x < highlight.origin.x),
                "origin_x {origin_x}: no plain-colored ink survives to the left \
                 of the highlight"
            );
            assert!(
                plain_xs.iter().any(|&x| x > highlight.width_end()),
                "origin_x {origin_x}: no plain-colored ink survives to the \
                 right of the highlight"
            );
        }
    }

    /// #504 sixth follow-up review, fifth round: answers the review's own
    /// question — this CPU path computed its selection-pass boundaries
    /// *independently* of `render::snap_highlight`'s GPU-path pixel-center
    /// snapping, free to silently disagree with it at a fractional device
    /// pixel ratio. Fixed by calling the exact same
    /// [`crate::render::snap_to_pixel_center`] and dividing back to
    /// logical units; this test drives a real `text_field_editable` at
    /// 1.25x and asserts every triangle belonging to the `Selected` pass
    /// (the highlight fill and the selected-color glyphs) falls inside
    /// the *same* snapped boundary the GPU scissor would resolve to —
    /// invariant (c), run against this path's own real triangle output
    /// rather than re-derived in the abstract.
    #[test]
    fn selected_pass_clips_within_one_physical_pixel_of_the_gpu_snapped_boundary() {
        use crate::components::text_field_editable;
        use crate::render::snap_to_pixel_center;
        use crate::text_edit::TextEditState;

        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let style = theme.input(true);
        let value = "mikui field value";
        let dpr = 1.25_f32;
        let one_physical_pixel = 1.0 / dpr;

        for origin_x_step in 0..20 {
            let origin_x = 10.0 + origin_x_step as f32 * 0.37;
            let rect = Rect::new(Point::new(origin_x, 10.0), Size::new(200.0, 36.0));
            let mut state = TextEditState::new(value);
            state.move_home(false);
            for _ in 0..7 {
                state.move_right(true);
            }
            let mut scene = Scene::new(Size::new(2000.0, 2000.0));
            text_field_editable(
                &mut scene,
                rect,
                &state,
                style,
                &text_system,
                FontId::BITMAP,
                false,
            );
            let Some(highlight) = scene.primitives.iter().find_map(|p| match p {
                Primitive::PushSelectionPass(r, crate::types::SelectionPass::Selected) => Some(*r),
                _ => None,
            }) else {
                continue;
            };

            let snap = |v: f32| snap_to_pixel_center(v, dpr) / dpr;
            let (sl, sr, st, sb) = (
                snap(highlight.origin.x),
                snap(highlight.width_end()),
                snap(highlight.origin.y),
                snap(highlight.height_end()),
            );
            // One physical pixel of slack, plus a small float epsilon —
            // this test's job is to catch a *wild* divergence (wrong
            // sign, wrong scale, a stale/unrelated boundary), not to
            // demand the CPU path abandon its own exact clipping to
            // match the GPU scissor's necessarily-integer rounding (see
            // this function's own doc on `PushSelectionPass`).
            let slack = one_physical_pixel + 0.01;

            let triangles = tessellate_primitives(&scene.primitives, &text_system, dpr);
            for t in &triangles {
                if t.color != style.selection_fill && t.color != style.selected_text_color {
                    continue;
                }
                for p in &t.points {
                    assert!(
                        p.x >= sl - slack
                            && p.x <= sr + slack
                            && p.y >= st - slack
                            && p.y <= sb + slack,
                        "origin_x {origin_x}: a Selected-pass vertex {p:?} sits more \
                         than one physical pixel outside the GPU-equivalent snapped \
                         boundary [{sl}, {sr}] x [{st}, {sb}] — this is a wider \
                         divergence than the two paths' precision difference alone \
                         can explain"
                    );
                }
            }
        }
    }

    // #267 review follow-up: the public ADR-0006 escape hatch
    // (`tessellate_scene`/`WgpuRenderer::tessellate`) used to skip
    // `PushTransform`/`PopTransform` outright, so a direct caller always
    // saw untransformed, full-size geometry no matter what the scene's
    // own transform scopes said — a real divergence from what the GPU
    // dispatchers draw for the identical scene, since those apply the
    // transform downstream of their own `tessellate_primitives_with_scale`
    // call. These tests exercise the fix entirely on the CPU, with no GPU
    // adapter needed: a scene built with `Scene::push_transform`/
    // `pop_transform` now bakes that transform directly into
    // `GuiTriangle::points`.

    #[test]
    fn transform_scope_at_scale_zero_collapses_every_point_to_the_pivot() {
        let pivot = crate::Point::new(40.0, 40.0);
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        scene.push_transform(crate::types::NodeTransform {
            pivot,
            rotation: 0.0,
            scale: 0.0,
            opacity: 1.0,
        });
        scene.quad(Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 20.0)),
            fill: Color::rgba(1.0, 0.0, 0.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.pop_transform();

        let triangles = tessellate_scene(&scene);
        assert!(!triangles.is_empty(), "a quad must still tessellate to real geometry even under scale 0.0 — only its *baked position* collapses, not its existence");
        for t in &triangles {
            for p in t.points {
                assert_eq!(
                    (p.x, p.y),
                    (pivot.x, pivot.y),
                    "every baked point under an active scale-0.0 transform must collapse to the pivot, matching what the real GPU dispatchers render for the same scene"
                );
            }
            // `local_points` must still carry the real, untransformed
            // geometry — the SDF reference frame survives the collapse
            // even though the baked screen position doesn't.
            assert_ne!(
                t.local_points[0], t.local_points[1],
                "local_points must keep the quad's real local shape, not also collapse to a point"
            );
        }
    }

    #[test]
    fn transform_scope_at_scale_two_bakes_the_affine_into_points_exactly() {
        let pivot = crate::Point::new(5.0, 5.0);
        let node_transform = crate::types::NodeTransform {
            pivot,
            rotation: 0.0,
            scale: 2.0,
            opacity: 1.0,
        };
        let affine = crate::types::Affine2::around_pivot(pivot, 0.0, 2.0);

        let mut scene = Scene::new(Size::new(100.0, 100.0));
        scene.push_transform(node_transform);
        scene.quad(Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0)),
            fill: Color::rgba(0.0, 1.0, 0.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.pop_transform();

        let transformed = tessellate_scene(&scene);
        let untransformed = tessellate_scene(&{
            let mut s = Scene::new(Size::new(100.0, 100.0));
            s.quad(Quad {
                rect: Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0)),
                fill: Color::rgba(0.0, 1.0, 0.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            s
        });

        assert_eq!(transformed.len(), untransformed.len());
        for (t, u) in transformed.iter().zip(untransformed.iter()) {
            assert_eq!(
                t.local_points, u.points,
                "local_points must match an untransformed tessellation of the same quad exactly"
            );
            for i in 0..3 {
                let expected = affine.apply(t.local_points[i]);
                assert_eq!(
                    t.points[i], expected,
                    "baked points[{i}] must equal affine.apply(local_points[{i}]) exactly"
                );
            }
        }
    }

    #[test]
    fn ancestor_clip_pushed_outside_a_scale_scope_still_narrows_in_screen_space() {
        // The clip is pushed *before* (outside) the transform scope, in the
        // outer frame — a `ScrollArea` wrapping a `set_scale` child is
        // exactly this shape. The child quad's local rect is small (so it
        // sits entirely inside the clip rect if tested in local space,
        // the pre-fix bug), but scales up to massively overflow the clip
        // rect in screen space once the active transform is applied.
        let clip_rect = Rect::new(Point::new(0.0, 0.0), Size::new(3.0, 3.0));
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        scene.push_clip(clip_rect);
        scene.push_transform(crate::types::NodeTransform {
            pivot: Point::new(0.0, 0.0),
            rotation: 0.0,
            scale: 10.0,
            opacity: 1.0,
        });
        scene.quad(Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(1.0, 1.0)),
            fill: Color::rgba(1.0, 1.0, 0.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.pop_transform();
        scene.pop_clip();

        let triangles = tessellate_scene(&scene);
        assert!(!triangles.is_empty());
        for t in &triangles {
            for p in t.points {
                assert!(
                    p.x >= clip_rect.origin.x - 1e-4
                        && p.x <= clip_rect.width_end() + 1e-4
                        && p.y >= clip_rect.origin.y - 1e-4
                        && p.y <= clip_rect.height_end() + 1e-4,
                    "baked point {p:?} escapes the ancestor clip rect {clip_rect:?} — \
                     clipping must narrow in screen space, against where the scaled \
                     geometry actually lands, not the quad's small pre-scale local rect"
                );
            }
        }
    }

    #[test]
    fn clip_pushed_inside_a_scale_scope_is_bounded_by_the_transformed_rect() {
        // Here the clip is pushed *inside* the transform scope — `PushClip`
        // itself must map its own rect through the active transform before
        // narrowing, so this clip ends up bounding the same screen-space
        // region a GPU scissor rect built from the same scene would.
        let local_clip = Rect::new(Point::new(0.0, 0.0), Size::new(2.0, 2.0));
        let scale = 5.0;
        let screen_clip = crate::types::Affine2::around_pivot(Point::new(0.0, 0.0), 0.0, scale)
            .transform_rect_bounds(local_clip);

        let mut scene = Scene::new(Size::new(100.0, 100.0));
        scene.push_transform(crate::types::NodeTransform {
            pivot: Point::new(0.0, 0.0),
            rotation: 0.0,
            scale,
            opacity: 1.0,
        });
        scene.push_clip(local_clip);
        scene.quad(Quad {
            rect: Rect::new(Point::new(-10.0, -10.0), Size::new(40.0, 40.0)),
            fill: Color::rgba(0.2, 0.4, 0.8, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.pop_clip();
        scene.pop_transform();

        let triangles = tessellate_scene(&scene);
        assert!(!triangles.is_empty());
        for t in &triangles {
            for p in t.points {
                assert!(
                    p.x >= screen_clip.origin.x - 1e-4
                        && p.x <= screen_clip.width_end() + 1e-4
                        && p.y >= screen_clip.origin.y - 1e-4
                        && p.y <= screen_clip.height_end() + 1e-4,
                    "baked point {p:?} escapes the transformed clip bound {screen_clip:?}"
                );
            }
        }
    }

    #[test]
    fn nested_transform_scopes_compose_their_affine_and_opacity() {
        let outer = crate::types::NodeTransform {
            pivot: Point::new(0.0, 0.0),
            rotation: 0.0,
            scale: 2.0,
            opacity: 1.0,
        };
        let inner = crate::types::NodeTransform {
            pivot: Point::new(0.0, 0.0),
            rotation: 0.0,
            scale: 3.0,
            opacity: 0.5,
        };
        let expected = ActiveTransform::IDENTITY
            .compose_local(outer)
            .compose_local(inner);

        let mut scene = Scene::new(Size::new(100.0, 100.0));
        scene.push_transform(outer);
        scene.push_transform(inner);
        scene.quad(Quad {
            rect: Rect::new(Point::new(1.0, 1.0), Size::new(2.0, 2.0)),
            fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.pop_transform();
        scene.pop_transform();

        let triangles = tessellate_scene(&scene);
        assert!(!triangles.is_empty());
        for t in &triangles {
            assert_eq!(
                t.opacity, expected.opacity,
                "composed opacity must multiply both scopes'"
            );
            for i in 0..3 {
                assert_eq!(
                    t.points[i],
                    expected.affine.apply(t.local_points[i]),
                    "baked points[{i}] must match the two scopes' composed affine"
                );
            }
        }
    }

    #[test]
    fn opacity_on_a_fillstroke_quad_never_touches_color_or_stroke_color() {
        // Round 6's own hard-won rule: folding opacity into `color.a`/
        // `stroke_color.a` directly is exact for `QuadAA::None`/`Fill`, but
        // wrong for `FillStroke`, whose fill-over-stroke compositing is
        // non-linear in its two input alphas. A transform scope's opacity
        // must stay a separate multiplier, not get baked into either color.
        let fill = Color::rgba(0.8, 0.2, 0.1, 1.0);
        let stroke_color = Color::rgba(0.0, 0.0, 0.0, 1.0);

        let mut scene = Scene::new(Size::new(100.0, 100.0));
        scene.push_transform(crate::types::NodeTransform {
            pivot: Point::new(0.0, 0.0),
            rotation: 0.0,
            scale: 1.0,
            opacity: 0.5,
        });
        scene.quad(Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 20.0)),
            fill,
            corner_radii: CornerRadii::all(0.0),
            stroke: Some(Stroke {
                color: stroke_color,
                width: 2.0,
            }),
        });
        scene.pop_transform();

        let triangles = tessellate_scene(&scene);
        let mut saw_fill_stroke = false;
        for t in &triangles {
            assert_eq!(
                t.opacity, 0.5,
                "the active transform's opacity must land on every triangle, unmixed into color"
            );
            assert_eq!(t.color, fill, "color must stay exactly as authored");
            if let QuadAA::FillStroke {
                stroke_color: sc, ..
            } = t.aa
            {
                saw_fill_stroke = true;
                assert_eq!(
                    sc, stroke_color,
                    "stroke_color must stay exactly as authored"
                );
            }
        }
        assert!(
            saw_fill_stroke,
            "a zero-radius quad with a stroke must route through QuadAA::FillStroke (Round 6's fix)"
        );
    }
}
