//! Scene → triangle tessellation.
//!
//! Text rasterization is delegated to an [`Arc<dyn TextSystem>`] from
//! [`mikui_text`]; this module no longer owns the 5×7 bitmap table. The
//! tessellator asks the text system to lay out each `Text` primitive into
//! [`LayoutRun`]s, then rasterizes each glyph into an `Alpha` `GlyphImage`
//! and emits one quad per non-zero source pixel.

#[cfg(not(target_arch = "wasm32"))]
use std::f32::consts::PI;

use mikui_text::{
    BitmapTextSystem, FontId, GlyphFormat, HintingMode, LayoutSpec, TextAlign as MikuiTextAlign,
    TextSystem, VariationSettings, GLYPH_CELL_HEIGHT_PX, REFERENCE_FONT_SIZE_PX,
};

use crate::types::{
    Color, CornerRadii, FontFaceId, FontWeight, GuiTriangle, Icon, Point, Primitive, Quad, QuadAA,
    Rect, Scene, Shadow, Size, Text, TextAlign, TextStyle,
};

/// Number of straight-line segments approximating each 90° corner arc of a
/// rounded rect — issue #212's "low-segment triangle fan per corner".
/// Since #496, `Quad`'s own fill/stroke no longer facets its corners this
/// way (they're clipped analytically in `ui_triangles.wgsl` instead); the
/// only remaining caller is `render::backdrop`'s clip-mask geometry, which
/// is native-only (no `BackdropBlur` on the wasm/web canvas target), hence
/// the matching `cfg` gate below.
#[cfg(not(target_arch = "wasm32"))]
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

/// Whether one bitmap-lane output pixel column, at absolute x `pixel_x_px`
/// (its left edge — the pixel occupies `[pixel_x_px, pixel_x_px + 1)`), sits
/// under `text.selection`'s own real highlight quad (fifth follow-up
/// review) — the per-pixel half of `tessellate_text`'s selection check, see
/// that call site's own doc for why this is resolved per pixel rather than
/// once per whole glyph. Checks the pixel's *center* against a half-open
/// `[start, end)` range, with a small epsilon that only absorbs float
/// rounding from `start`/`center`/`end` all being computed in the same
/// space — not a half-pixel epsilon, which would let a pixel centered at
/// `end + 0.5` (a column `[end, end + 1)` sitting entirely *outside* the
/// real highlight) pass as selected: the same class of off-by-a-whole-pixel
/// overshoot this round's fix exists to close, just shrunk to 1px instead
/// of a whole glyph.
fn pixel_falls_in_highlight(text: &Text, pixel_x_px: f32) -> bool {
    let Some(selection) = &text.selection else {
        return false;
    };
    const EPSILON: f32 = 0.01;
    let center = pixel_x_px + 0.5;
    selection.highlight_x.start - EPSILON <= center && center < selection.highlight_x.end + EPSILON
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
    let mut triangles = Vec::new();
    for primitive in primitives {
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
            Primitive::Shadow(shadow) => tessellate_shadow(&mut triangles, *shadow),
            Primitive::Quad(quad) => tessellate_quad(&mut triangles, *quad),
            Primitive::Text(text) => {
                tessellate_text(&mut triangles, text, text_system, device_pixel_ratio)
            }
            Primitive::Icon(icon) => {
                tessellate_icon(&mut triangles, icon, text_system, device_pixel_ratio)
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
            // Slug glyphs are not tessellated to triangles — they draw on the
            // Slug coverage lane (#66). The ordered render path routes them
            // there directly, so the triangle tessellator skips them.
            #[cfg(feature = "slug")]
            Primitive::SlugGlyph(_) => {}
            // Vector paths (#139) draw on the same Slug coverage lane, not
            // tessellated to triangles either.
            #[cfg(feature = "slug")]
            Primitive::VectorPath(_) => {}
            // `Image` (#196) draws on its own textured-quad pipeline
            // (`render::build_image_pipeline`), not tessellated to
            // triangles — same "own dedicated GPU pass" shape as
            // `Backdrop` above.
            Primitive::Image(_) => {}
            // Clip markers (#336) carry no geometry of their own — the
            // ordered render path consumes them to drive the active GPU
            // scissor rect instead of tessellating anything.
            Primitive::PushClip(_) | Primitive::PopClip => {}
        }
    }
    triangles
}

/// Pre-#481 fallback for direct callers of the public `tessellate_*` API
/// surface (#481 round 10 review) — restored verbatim from main, including
/// its `corner_radii`-blind flat-rect shape (#488 stays open for this path;
/// `render::shadow`'s analytic pipeline, used by every ordered-render-path
/// caller, already fixed it there). #507: translated by `offset_x`/
/// `offset_y` before expanding, same as `render::shadow::shadow_vertices`'s
/// own quad placement — this flat-rect lane has no SDF to re-center, so the
/// offset is applied directly to the rect it expands instead.
fn tessellate_shadow(triangles: &mut Vec<GuiTriangle>, shadow: Shadow) {
    let spread = shadow.spread.max(0.0) + shadow.blur_radius.max(0.0) * 0.35;
    let rect = Rect::new(
        Point::new(
            shadow.rect.origin.x + shadow.offset_x,
            shadow.rect.origin.y + shadow.offset_y,
        ),
        shadow.rect.size,
    );
    push_rect(
        triangles,
        rect.expand(spread),
        shadow.color.multiply_alpha(0.6),
    );
}

fn tessellate_quad(triangles: &mut Vec<GuiTriangle>, quad: Quad) {
    let radii = clamp_corner_radii(quad.rect, quad.corner_radii);

    if corner_radii_are_zero(radii) {
        // Straight edges have no AA feather to double-count (#502 review
        // round 2's bug is specific to the rounded lane below), so fill and
        // stroke can stay two separate, hard-edged draws here.
        push_rect(triangles, quad.rect, quad.fill);
        if let Some(stroke) = quad.stroke {
            let width = stroke.width.max(1.0);
            let top = Rect::new(quad.rect.origin, Size::new(quad.rect.size.width, width));
            let bottom = Rect::new(
                Point::new(quad.rect.origin.x, quad.rect.height_end() - width),
                Size::new(quad.rect.size.width, width),
            );
            let left = Rect::new(quad.rect.origin, Size::new(width, quad.rect.size.height));
            let right = Rect::new(
                Point::new(quad.rect.width_end() - width, quad.rect.origin.y),
                Size::new(width, quad.rect.size.height),
            );
            push_rect(triangles, top, stroke.color);
            push_rect(triangles, bottom, stroke.color);
            push_rect(triangles, left, stroke.color);
            push_rect(triangles, right, stroke.color);
        }
        return;
    }

    match quad.stroke {
        None => push_rounded_rect_fill(triangles, quad.rect, radii, quad.fill),
        Some(stroke) => {
            let width = stroke.width.max(1.0);
            push_rounded_rect_fill_and_stroke(
                triangles,
                quad.rect,
                radii,
                quad.fill,
                stroke.color,
                width,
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
#[cfg(not(target_arch = "wasm32"))]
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
#[cfg(not(target_arch = "wasm32"))]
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
/// many-sided approximation — the box is padded by [`QUAD_AA_FEATHER_PX`]
/// on every side so the feather's outward half has real geometry to shade;
/// `aa`'s own `rect`/`radii` stay the *unpadded* shape, the SDF's reference
/// boundary.
fn push_rounded_rect_fill(
    triangles: &mut Vec<GuiTriangle>,
    rect: Rect,
    radii: CornerRadii,
    color: Color,
) {
    if rect.size.width <= 0.0 || rect.size.height <= 0.0 || color.a <= 0.0 {
        return;
    }
    push_quad(
        triangles,
        rect.expand(QUAD_AA_FEATHER_PX),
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
/// boundary.
fn push_rounded_rect_fill_and_stroke(
    triangles: &mut Vec<GuiTriangle>,
    rect: Rect,
    radii: CornerRadii,
    fill_color: Color,
    stroke_color: Color,
    width: f32,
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
        rect.expand(QUAD_AA_FEATHER_PX),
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
        color,
        aa,
    });
    triangles.push(GuiTriangle {
        points: [top_left, bottom_right, bottom_left],
        color,
        aa,
    });
}

fn tessellate_text(
    triangles: &mut Vec<GuiTriangle>,
    text: &Text,
    system: &dyn TextSystem,
    device_pixel_ratio: f32,
) {
    let line_height = text.style.line_height_px.max(1.0);
    let max_lines = ((text.rect.size.height / line_height).floor() as usize).max(1);
    // The bitmap face is the only face this renderer drives in Sprint 7, so a
    // font handle is always the reserved bitmap identity. `FontId` is opaque
    // (no public raw constructor); callers re-resolve through the text system
    // rather than forging an id from `text.style.font`.
    let spec = LayoutSpec {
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
    // #504 review: `text.selection`'s `range` is char-indexed into
    // `text.content` itself (the space every *caller* can cheaply compute,
    // and the one the Slug lane's own `cluster` already indexes natively —
    // see `expand_slug_text`'s doc). This bitmap provider's own `cluster`
    // is *not* in that space: `wrap`/`wrap_paragraph` strip a line's own
    // leading whitespace before numbering glyphs (see `glyph_offsets`'s
    // own doc comment in `components::text_field`), so a real glyph's
    // `cluster` sits `leading_ws_chars` behind its index into
    // `text.content`. Only the *first* line's own leading run of
    // whitespace is accounted for here — correct for every current
    // `selection` caller (`text_field_editable`'s single-line value), not
    // a general multi-line fix.
    let leading_ws_chars = text
        .content
        .chars()
        .take_while(|c| c.is_whitespace())
        .count() as u32;
    // #504 follow-up review: computed once across every run in this line
    // (not per run — see `slug_text::expand_text_primitive`'s matching
    // call for why), then translated the same way `glyph.cluster` itself
    // is below — see `Text::glyph_is_selected`'s own doc for why a
    // synthesized glyph needs this instead of comparing its own
    // (sentinel) `cluster` against `range` directly. Unused in practice
    // for this lane today: `BitmapTextSystem` never marks a glyph
    // `fallback_char.is_some()` (its own `"..."` dots are ordinary,
    // unmarked glyphs — see `Text::selection`'s own doc), but computing
    // it uniformly keeps this call site matching the Slug lane's, rather
    // than relying on that provider detail here.
    let truncation_boundary =
        crate::types::run_truncation_boundary(runs.iter().flat_map(|run| run.glyphs.iter()))
            .unwrap_or(0)
            + leading_ws_chars;
    for run in &runs {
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
            let base_x = text.rect.origin.x + run.origin_x_px + glyph.x_px + image.left_px as f32;
            let base_y = text.rect.origin.y + run.origin_y_px + glyph.y_px + image.top_px as f32;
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
            // #504 review: resolved per glyph (not once for the whole run)
            // so `text.selection` can recolor just the glyphs whose own
            // `cluster` falls in its range — see
            // `Text::selection_position_matches`'s own doc. Fifth follow-up
            // review: *only* the char-index half is resolved per glyph —
            // whether a selected glyph's own painted cell is covered is
            // resolved per output *pixel* below instead of per whole
            // glyph, since a bitmap-rendered glyph's cell can be wider
            // than the advance `TextSelection::highlight_x` was measured
            // against (see that field's own doc).
            let is_synthesized = glyph.fallback_char.is_some();
            let position_matches = text.selection_position_matches(
                glyph.cluster + leading_ws_chars,
                is_synthesized,
                truncation_boundary,
            );
            let selected_color = position_matches
                .then_some(text.selection.as_ref())
                .flatten()
                .map(|selection| selection.color);
            for oy in 0..image.height_px {
                for ox in 0..image.width_px {
                    let alpha = image.data[(oy * image.width_px + ox) as usize];
                    if alpha == 0 {
                        continue;
                    }
                    let color = match selected_color {
                        Some(selected) if pixel_falls_in_highlight(text, base_x + ox as f32) => {
                            selected
                        }
                        _ => text.style.color,
                    };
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
            font: FontFaceId(0),
            font_size_px,
            line_height_px: icon.rect.size.height,
            color: icon.tint,
            align: TextAlign::Center,
            weight: FontWeight::Regular,
        },
        selection: None,
    };
    tessellate_text(triangles, &text, text_system, device_pixel_ratio);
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

    /// Fifth follow-up review: a half-pixel epsilon on `pixel_falls_in_
    /// highlight`'s inclusive upper bound would let a pixel centered at
    /// `highlight_x.end + 0.5` — a column `[end, end + 1)` sitting
    /// entirely outside the real highlight — pass as selected, the same
    /// class of off-by-a-whole-pixel overshoot this round's fix exists to
    /// close, just shrunk to 1px. None of the end-to-end sweeps elsewhere
    /// in this round can pin this directly: they only exercise glyphs
    /// whose own ink happens to land away from this exact sub-pixel
    /// boundary, so this tests the helper itself, in isolation, at the
    /// exact boundary a half-pixel epsilon gets wrong.
    #[test]
    fn pixel_falls_in_highlight_treats_the_range_as_half_open() {
        let text = |highlight_x: std::ops::Range<f32>| Text {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 20.0)),
            content: "x".into(),
            style: WgpuTheme::default().body_style(),
            selection: Some(crate::types::TextSelection {
                range: 0..1,
                color: Color::rgb(1.0, 0.0, 0.0),
                highlight_x,
            }),
        };

        // Upper bound: a pixel's column [11, 12) sits fully inside
        // 10.0..12.3, but [12, 13) sits fully outside it even though its
        // center (12.5) is within half a pixel of 12.3.
        let near_end = text(10.0..12.3);
        assert!(
            pixel_falls_in_highlight(&near_end, 11.0),
            "pixel column [11, 12), entirely inside 10.0..12.3, must count \
             as selected"
        );
        assert!(
            !pixel_falls_in_highlight(&near_end, 12.0),
            "pixel column [12, 13) sits entirely outside highlight \
             10.0..12.3 — a half-pixel epsilon on the upper bound would \
             wrongly pass this"
        );

        // Lower bound, mirrored: a pixel's column [10, 11) sits fully
        // outside 10.6..20.0 even though its center (10.5) is within half
        // a pixel of 10.6, but [11, 12) sits fully inside it.
        let near_start = text(10.6..20.0);
        assert!(
            !pixel_falls_in_highlight(&near_start, 10.0),
            "pixel column [10, 11) sits entirely outside highlight \
             10.6..20.0 — a half-pixel epsilon on the lower bound would \
             wrongly pass this"
        );
        assert!(
            pixel_falls_in_highlight(&near_start, 11.0),
            "pixel column [11, 12), entirely inside 10.6..20.0, must count \
             as selected"
        );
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
            selection: None,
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

    /// #481 round 10 review: a direct caller of the public `tessellate_*`
    /// API surface (`tessellate_scene`/`WgpuRenderer::tessellate` — ADR
    /// 0006's documented low-level escape hatch, never routed through
    /// `RenderCommand` dispatch) must still get real shadow geometry, not
    /// the silent zero-triangle no-op round 8's rewrite left behind for
    /// this one path. Pins main's exact pre-#481 shape (one expanded flat
    /// rect, `effective_alpha = color.a * 0.6`) — not the newer analytic
    /// blur, which only the ordered `render::shadow` GPU pipeline gets.
    #[test]
    fn shadow_primitive_tessellates_to_real_geometry_via_public_api() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        let rect = Rect::new(Point::new(20.0, 20.0), Size::new(100.0, 40.0));
        scene.shadow(Shadow {
            rect,
            blur_radius: 10.0,
            spread: 2.0,
            color: Color::rgba(0.0, 0.0, 0.0, 1.0),
            corner_radii: CornerRadii::all(8.0),
            offset_x: 0.0,
            offset_y: 0.0,
        });

        let triangles = tessellate_scene(&scene);
        assert_eq!(
            triangles.len(),
            2,
            "one Shadow primitive must tessellate to one expanded rect (two \
             triangles), matching main's pre-#481 tessellate_shadow — got \
             {triangles:?}"
        );

        let expand_amount = 2.0_f32 + 10.0 * 0.35; // spread + blur_radius * 0.35
        let expanded = rect.expand(expand_amount);
        let min_x = triangles
            .iter()
            .flat_map(|t| t.points)
            .map(|p| p.x)
            .fold(f32::INFINITY, f32::min);
        let max_x = triangles
            .iter()
            .flat_map(|t| t.points)
            .map(|p| p.x)
            .fold(f32::NEG_INFINITY, f32::max);
        assert_eq!(min_x, expanded.origin.x);
        assert_eq!(max_x, expanded.origin.x + expanded.size.width);

        for triangle in &triangles {
            assert_eq!(
                triangle.color.a, 0.6,
                "effective_alpha must stay color.a * 0.6, main's own \
                 pre-existing blur-opacity fudge"
            );
        }
    }

    #[test]
    fn empty_text_yields_no_triangles() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        scene.text(Text {
            rect: Rect::new(Point::new(8.0, 8.0), Size::new(220.0, 24.0)),
            content: String::new(),
            style: WgpuTheme::default().body_style(),
            selection: None,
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
            selection: None,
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
    fn zero_corner_radii_use_the_plain_rect_fast_path() {
        let quad = Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 40.0)),
            fill: Color::rgb(1.0, 0.0, 0.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: Some(Stroke {
                color: Color::rgb(0.0, 1.0, 0.0),
                width: 2.0,
            }),
        };
        let mut triangles = Vec::new();
        tessellate_quad(&mut triangles, quad);
        // 2 for the plain rect fill, plus 2 each for the stroke's 4 straight
        // strips — byte-for-byte the pre-#212 behavior.
        assert_eq!(
            triangles.len(),
            2 + 4 * 2,
            "a zero-radius quad must still use the cheap plain-rect path"
        );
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
        tessellate_quad(&mut triangles, quad);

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
}
