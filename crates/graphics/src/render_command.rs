//! Ordered render commands derived from `Scene::primitives` (#66).
//!
//! Sprint 5's renderer flattened the whole scene into one triangle stream and
//! issued a single draw. The Slug glyph lane (#66) needs a *second* pipeline
//! interleaved with the UI/bitmap triangles **without** reordering the scene's
//! semantic paint order — so a Slug glyph drawn after a panel must composite on
//! top of it, and a panel drawn after a glyph must cover it.
//!
//! [`build_render_commands`] walks `Scene::primitives` once and produces an
//! ordered [`RenderCommand`] list with these invariants:
//!
//! - **Paint order is preserved exactly.** The commands visit primitives in
//!   `Scene::primitives` index order; no global regrouping by pipeline or
//!   material is performed.
//! - **Only adjacent same-lane primitives coalesce.** A run of primitives that
//!   map to the same [`RenderLane`] becomes one command; the run ends the
//!   moment the lane changes. `UI, Slug, UI` therefore yields *three* commands,
//!   never two — a pipeline switch happens at every command boundary.
//! - **Each command is a contiguous half-open index range** into
//!   `Scene::primitives`, so the renderer can re-tessellate or re-pack exactly
//!   that slice.
//!
//! Alpha blending stays load/store compatible across commands: every command
//! draws into the same render pass with the same blend state, so a later
//! command composites over an earlier one (ADR 0006 §"single-pass ordered
//! lanes").

use std::ops::Range;

use crate::types::Primitive;

/// Which GPU pipeline / lane a primitive is drawn through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderLane {
    /// Tessellated UI geometry (quads, shadows, icons) on the UI triangle
    /// pipeline.
    UiTriangles,
    /// Bitmap-rasterized text, currently tessellated onto the UI triangle
    /// pipeline (its own command so a future bitmap-specific pipeline can split
    /// cleanly).
    BitmapText,
    /// Slug vector glyphs on the `mikui-vector2d-wgpu` coverage pipeline.
    SlugGlyphs,
    /// Arbitrary vector path fills/strokes (#139) on the same
    /// `mikui-vector2d-wgpu` coverage pipeline as [`RenderLane::SlugGlyphs`].
    VectorPath,
    /// Real backdrop blur (#187) on the dedicated `render::backdrop` pass —
    /// samples the frame itself, so (unlike every other lane) the renderer
    /// must close its open triangle render pass before drawing this command
    /// and reopen a fresh one after. Not feature-gated: glass chrome has no
    /// vector-pipeline dependency.
    Backdrop,
    /// GPU-texture or decoded-bytes image content (#196) on its own
    /// textured-quad pipeline (`render::build_image_pipeline`). Not
    /// feature-gated: texture sampling has no vector-pipeline dependency,
    /// just a dedicated pipeline/shader.
    Image,
    /// `Primitive::Shadow` (#481 round 8) on its own analytic signed-
    /// distance pipeline (`render::shadow::build_shadow_pipeline`) — one
    /// continuous per-fragment blurred-rounded-rect coverage calculation,
    /// no vector-path tessellation or compositing of multiple layers. Not
    /// feature-gated, and wired into both `render::Renderer` and
    /// `render::embedded::EmbeddedRenderer` (unlike `Image`/`Backdrop`,
    /// still native-only): a shadow is drawn the same way regardless of
    /// the `slug` feature or host, which also closes #488 (the
    /// triangulated lane's old `tessellate_shadow` was `corner_radii`-
    /// blind; this lane never was, since every shadow always goes through
    /// it now).
    Shadow,
    /// `Primitive::PushClip`/`Primitive::PopClip` markers (#336). Carries no
    /// geometry of its own — the renderer updates its active clip-rect
    /// stack from these instead of drawing anything, then scissors every
    /// later drawable lane's draw calls to the result.
    Clip,
    /// `Primitive::PushTransform`/`Primitive::PopTransform` markers (#267).
    /// Same "carries no geometry, forces a run boundary" shape as `Clip`:
    /// the renderer updates its active rotation/scale/opacity stack from
    /// these instead of drawing anything, then applies the result to every
    /// later drawable lane's geometry/alpha until the matching
    /// `PopTransform`.
    Transform,
    /// `Primitive::PushLayer`/`Primitive::PopLayer` markers (#533). Carries
    /// no geometry of its own, like `Clip` — the native renderer redirects
    /// every drawable lane between the two markers into an offscreen
    /// scratch layer instead of drawing anything itself, then composites
    /// that whole layer back at `PopLayer`. See [`crate::types::
    /// DisabledLayerMarker`].
    Layer,
    /// [`Primitive::Scrim`]: its own passes over the live target.
    Scrim,
}

/// One ordered draw command: a lane plus the contiguous `Scene::primitives`
/// index range it covers. Variant payloads are the half-open primitive range so
/// the renderer can re-derive geometry for exactly that slice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderCommand {
    /// UI triangles for `primitives[range]`.
    UiTriangles(Range<usize>),
    /// Bitmap text for `primitives[range]`.
    BitmapText(Range<usize>),
    /// Slug glyphs for `primitives[range]`.
    SlugGlyphs(Range<usize>),
    /// Vector path fills/strokes (#139) for `primitives[range]`.
    VectorPath(Range<usize>),
    /// Backdrop blur primitives (#187) for `primitives[range]`.
    Backdrop(Range<usize>),
    /// Image primitives (#196) for `primitives[range]`.
    Image(Range<usize>),
    /// Shadow primitives (#481 round 8) for `primitives[range]`.
    Shadow(Range<usize>),
    /// Clip markers (#336) for `primitives[range]`.
    Clip(Range<usize>),
    /// Transform markers (#267) for `primitives[range]`.
    Transform(Range<usize>),
    /// Layer markers (#533) for `primitives[range]`.
    Layer(Range<usize>),
    /// Scrims for `primitives[range]`.
    Scrim(Range<usize>),
}

impl RenderCommand {
    /// The lane this command draws through.
    pub fn lane(&self) -> RenderLane {
        match self {
            RenderCommand::UiTriangles(_) => RenderLane::UiTriangles,
            RenderCommand::BitmapText(_) => RenderLane::BitmapText,
            RenderCommand::SlugGlyphs(_) => RenderLane::SlugGlyphs,
            RenderCommand::VectorPath(_) => RenderLane::VectorPath,
            RenderCommand::Backdrop(_) => RenderLane::Backdrop,
            RenderCommand::Image(_) => RenderLane::Image,
            RenderCommand::Shadow(_) => RenderLane::Shadow,
            RenderCommand::Clip(_) => RenderLane::Clip,
            RenderCommand::Transform(_) => RenderLane::Transform,
            RenderCommand::Layer(_) => RenderLane::Layer,
            RenderCommand::Scrim(_) => RenderLane::Scrim,
        }
    }

    /// The half-open `Scene::primitives` index range this command covers.
    pub fn primitives(&self) -> Range<usize> {
        match self {
            RenderCommand::UiTriangles(r)
            | RenderCommand::BitmapText(r)
            | RenderCommand::SlugGlyphs(r)
            | RenderCommand::VectorPath(r)
            | RenderCommand::Backdrop(r)
            | RenderCommand::Image(r)
            | RenderCommand::Shadow(r)
            | RenderCommand::Clip(r)
            | RenderCommand::Transform(r)
            | RenderCommand::Layer(r)
            | RenderCommand::Scrim(r) => r.clone(),
        }
    }

    fn from_lane(lane: RenderLane, range: Range<usize>) -> Self {
        match lane {
            RenderLane::UiTriangles => RenderCommand::UiTriangles(range),
            RenderLane::BitmapText => RenderCommand::BitmapText(range),
            RenderLane::SlugGlyphs => RenderCommand::SlugGlyphs(range),
            RenderLane::VectorPath => RenderCommand::VectorPath(range),
            RenderLane::Backdrop => RenderCommand::Backdrop(range),
            RenderLane::Image => RenderCommand::Image(range),
            RenderLane::Shadow => RenderCommand::Shadow(range),
            RenderLane::Clip => RenderCommand::Clip(range),
            RenderLane::Transform => RenderCommand::Transform(range),
            RenderLane::Layer => RenderCommand::Layer(range),
            RenderLane::Scrim => RenderCommand::Scrim(range),
        }
    }
}

/// Default lane assignment: text routes to [`RenderLane::BitmapText`], every
/// other primitive to [`RenderLane::UiTriangles`].
///
/// This is the #66 native default — there is no Slug font provider yet (that is
/// #67), so no scene primitive classifies as [`RenderLane::SlugGlyphs`] through
/// this function. Callers that own a composite text system able to resolve a
/// Slug-class face pass their own classifier to [`build_render_commands`].
pub fn classify_primitive(primitive: &Primitive) -> RenderLane {
    match primitive {
        Primitive::Text(_) | Primitive::PositionedText { .. } => RenderLane::BitmapText,
        #[cfg(feature = "slug")]
        Primitive::SlugGlyph(_) => RenderLane::SlugGlyphs,
        #[cfg(feature = "slug")]
        Primitive::VectorPath(_) | Primitive::VectorPathWithBorder { .. } => RenderLane::VectorPath,
        // Tessellated UI geometry — listed explicitly (not a wildcard) so a
        // future `Primitive` variant that forgets a match arm here fails to
        // compile instead of silently tessellating as a triangle (the #119
        // stubbed-seam bug class this issue's exhaustive-match discipline
        // guards against).
        Primitive::Quad(_) | Primitive::Icon(_) => RenderLane::UiTriangles,
        // Real backdrop blur (#187) always gets its own lane — unlike
        // Slug/VectorPath this is not feature-gated, since it has no
        // vector-pipeline dependency, just a dedicated GPU pass.
        Primitive::Backdrop(_) | Primitive::BackdropWithShadow { .. } => RenderLane::Backdrop,
        // Image (#196) always gets its own lane too, same reasoning as
        // Backdrop: a dedicated textured-quad pipeline, no vector-pipeline
        // dependency.
        Primitive::Image(_) => RenderLane::Image,
        // Shadow (#481 round 8) always gets its own lane too: a dedicated
        // analytic signed-distance pipeline, no vector-pipeline dependency
        // and no triangulation — see `RenderLane::Shadow`'s own doc.
        Primitive::Shadow(_) => RenderLane::Shadow,
        // No geometry, and no run of their own: they only mean something to
        // the text expansion.
        Primitive::PushTextSmoothing(_) | Primitive::PopTextSmoothing => RenderLane::UiTriangles,
        // Clip markers (#336) are never tessellated or drawn — they only
        // drive the renderer's active scissor rect — so they get their own
        // lane rather than silently riding along with `UiTriangles`.
        // `PushSelectionPass` (#504 sixth follow-up review, fourth round)
        // differs only in how its box is computed, which
        // `render::apply_clip_primitive` resolves downstream of this lane
        // assignment — it must land in the same `Clip` lane as `PushClip`.
        Primitive::PushClip(_)
        | Primitive::PushSelectionPass(_, _)
        | Primitive::PushClipRounded(_, _)
        | Primitive::PopClip => RenderLane::Clip,
        // Transform markers (#267) get their own lane for the same reason
        // Clip markers do: they carry no geometry of their own, and giving
        // them a dedicated lane forces a run boundary at every transform
        // change, so a drawable lane's coalesced primitive range is never
        // pushed/popped mid-range — see `RenderLane::Transform`'s own doc.
        Primitive::PushTransform(_) | Primitive::PopTransform => RenderLane::Transform,
        // Layer markers (#533) are never tessellated or drawn either — they
        // only drive which pass target the renderer draws into between
        // them — so they get their own lane rather than riding along with
        // `UiTriangles` or `Clip`.
        Primitive::PushLayer(_) | Primitive::PopLayer => RenderLane::Layer,
        // A scrim samples what was painted before it, so it splits the
        // frame. A renderer that cannot sample its target classifies it as
        // `UiTriangles` instead, where it tessellates to its fallback quad.
        Primitive::Scrim(_) => RenderLane::Scrim,
    }
}

/// Build the ordered command list for `primitives`, assigning each primitive a
/// lane via `classify` and coalescing only **adjacent** same-lane primitives.
///
/// The result preserves `primitives` order exactly and never regroups globally
/// by lane — see the module docs for the full invariant list.
pub fn build_render_commands(
    primitives: &[Primitive],
    classify: impl Fn(&Primitive) -> RenderLane,
) -> Vec<RenderCommand> {
    let mut commands = Vec::new();
    let mut run_start = 0usize;
    let mut run_lane: Option<RenderLane> = None;

    for (idx, primitive) in primitives.iter().enumerate() {
        let lane = classify(primitive);
        match run_lane {
            Some(current) if current == lane => {
                // Same lane as the open run — extend it.
            }
            Some(current) => {
                // Lane changed: close the open run, open a fresh one. This is
                // the pipeline-switch boundary.
                commands.push(RenderCommand::from_lane(current, run_start..idx));
                run_start = idx;
                run_lane = Some(lane);
            }
            None => {
                run_start = idx;
                run_lane = Some(lane);
            }
        }
    }

    if let Some(current) = run_lane {
        commands.push(RenderCommand::from_lane(
            current,
            run_start..primitives.len(),
        ));
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WgpuTheme;
    use crate::types::{Color, CornerRadii, Point, Quad, Rect, Size, Text};

    fn quad() -> Primitive {
        Primitive::Quad(Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0)),
            fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        })
    }

    fn text() -> Primitive {
        Primitive::Text(Text {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(50.0, 10.0)),
            content: "hi".to_string(),
            style: WgpuTheme::default().body_style(),
        })
    }

    #[test]
    fn empty_scene_yields_no_commands() {
        assert!(build_render_commands(&[], classify_primitive).is_empty());
    }

    #[test]
    fn single_lane_run_coalesces_into_one_command() {
        let prims = vec![quad(), quad(), quad()];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(cmds, vec![RenderCommand::UiTriangles(0..3)]);
    }

    #[test]
    fn adjacent_text_coalesces_separately_from_quads() {
        let prims = vec![quad(), text(), text(), quad()];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(
            cmds,
            vec![
                RenderCommand::UiTriangles(0..1),
                RenderCommand::BitmapText(1..3),
                RenderCommand::UiTriangles(3..4),
            ]
        );
    }

    #[test]
    fn non_adjacent_same_lane_is_not_globally_regrouped() {
        // UI, Slug, UI must stay three commands — never merged into two by
        // pulling the two UI runs together. This is the core no-global-regroup
        // invariant that keeps paint order intact.
        let prims = vec![quad(), text(), quad()];
        let classify = |p: &Primitive| match p {
            Primitive::Text(_) => RenderLane::SlugGlyphs,
            _ => RenderLane::UiTriangles,
        };
        let cmds = build_render_commands(&prims, classify);
        assert_eq!(
            cmds,
            vec![
                RenderCommand::UiTriangles(0..1),
                RenderCommand::SlugGlyphs(1..2),
                RenderCommand::UiTriangles(2..3),
            ]
        );
    }

    #[test]
    fn commands_cover_every_primitive_in_order() {
        let prims = vec![quad(), text(), quad(), quad(), text()];
        let cmds = build_render_commands(&prims, classify_primitive);
        // The concatenated ranges must tile [0, len) with no gaps or overlap.
        let mut next = 0;
        for cmd in &cmds {
            let r = cmd.primitives();
            assert_eq!(r.start, next, "ranges must be contiguous and ordered");
            next = r.end;
        }
        assert_eq!(next, prims.len(), "ranges must cover every primitive");
    }

    #[test]
    fn lane_and_primitives_accessors_agree_with_variant() {
        let cmd = RenderCommand::SlugGlyphs(2..5);
        assert_eq!(cmd.lane(), RenderLane::SlugGlyphs);
        assert_eq!(cmd.primitives(), 2..5);

        let cmd = RenderCommand::VectorPath(3..7);
        assert_eq!(cmd.lane(), RenderLane::VectorPath);
        assert_eq!(cmd.primitives(), 3..7);
    }

    #[test]
    fn classify_routes_text_to_bitmap_and_rest_to_ui() {
        assert_eq!(classify_primitive(&text()), RenderLane::BitmapText);
        assert_eq!(classify_primitive(&quad()), RenderLane::UiTriangles);
    }

    fn backdrop() -> Primitive {
        Primitive::Backdrop(crate::types::Backdrop {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0)),
            corner_radii: CornerRadii::all(8.0),
            blur_radius: 24.0,
            tint: Color::rgba(0.0, 0.0, 0.0, 0.4),
        })
    }

    #[test]
    fn classify_routes_backdrop_to_its_own_lane() {
        assert_eq!(classify_primitive(&backdrop()), RenderLane::Backdrop);
    }

    fn shadow() -> Primitive {
        Primitive::Shadow(crate::types::Shadow {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0)),
            blur_radius: 8.0,
            spread: 2.0,
            color: Color::rgba(0.0, 0.0, 0.0, 0.3),
            corner_radii: CornerRadii::all(8.0),
            offset_x: 0.0,
            offset_y: 0.0,
        })
    }

    #[test]
    fn classify_routes_shadow_to_its_own_lane() {
        assert_eq!(classify_primitive(&shadow()), RenderLane::Shadow);
    }

    #[test]
    fn shadow_primitive_routes_to_its_own_lane_preserving_paint_order() {
        // UI, Shadow, UI — same no-global-regroup invariant as every other
        // lane above, and not feature-gated (#481 round 8).
        let prims = vec![quad(), shadow(), quad()];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(
            cmds,
            vec![
                RenderCommand::UiTriangles(0..1),
                RenderCommand::Shadow(1..2),
                RenderCommand::UiTriangles(2..3),
            ]
        );
    }

    #[test]
    fn shadow_lane_and_primitives_accessors_agree_with_variant() {
        let cmd = RenderCommand::Shadow(5..7);
        assert_eq!(cmd.lane(), RenderLane::Shadow);
        assert_eq!(cmd.primitives(), 5..7);
    }

    fn push_clip() -> Primitive {
        Primitive::PushClip(Rect::new(Point::new(0.0, 0.0), Size::new(64.0, 64.0)))
    }

    #[test]
    fn classify_routes_clip_markers_to_their_own_lane() {
        assert_eq!(classify_primitive(&push_clip()), RenderLane::Clip);
        assert_eq!(classify_primitive(&Primitive::PopClip), RenderLane::Clip);
    }

    #[test]
    fn clip_markers_route_to_their_own_lane_preserving_paint_order() {
        // UI, Clip, UI, Clip, UI — same no-global-regroup invariant as every
        // other lane above: a `ScrollArea`'s `PushClip`/`PopClip` bracket
        // must not get merged with an unrelated triangle run on either side.
        let prims = vec![quad(), push_clip(), quad(), Primitive::PopClip, quad()];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(
            cmds,
            vec![
                RenderCommand::UiTriangles(0..1),
                RenderCommand::Clip(1..2),
                RenderCommand::UiTriangles(2..3),
                RenderCommand::Clip(3..4),
                RenderCommand::UiTriangles(4..5),
            ]
        );
    }

    #[test]
    fn adjacent_clip_markers_coalesce_into_one_command() {
        let prims = vec![push_clip(), Primitive::PopClip];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(cmds, vec![RenderCommand::Clip(0..2)]);
    }

    #[test]
    fn clip_lane_and_primitives_accessors_agree_with_variant() {
        let cmd = RenderCommand::Clip(6..8);
        assert_eq!(cmd.lane(), RenderLane::Clip);
        assert_eq!(cmd.primitives(), 6..8);
    }

    fn push_layer() -> Primitive {
        Primitive::PushLayer(crate::types::DisabledLayerMarker {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(64.0, 32.0)),
            opacity: 0.5,
        })
    }

    #[test]
    fn classify_routes_layer_markers_to_their_own_lane() {
        assert_eq!(classify_primitive(&push_layer()), RenderLane::Layer);
        assert_eq!(classify_primitive(&Primitive::PopLayer), RenderLane::Layer);
    }

    #[test]
    fn layer_markers_route_to_their_own_lane_preserving_paint_order() {
        // UI, Layer(push), UI, Text, Layer(pop), UI — same no-global-regroup
        // invariant as every other lane above: a disabled button's own
        // `PushLayer`/`PopLayer` span must not get merged with an unrelated
        // triangle run on either side.
        let prims = vec![
            quad(),
            push_layer(),
            quad(),
            text(),
            Primitive::PopLayer,
            quad(),
        ];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(
            cmds,
            vec![
                RenderCommand::UiTriangles(0..1),
                RenderCommand::Layer(1..2),
                RenderCommand::UiTriangles(2..3),
                RenderCommand::BitmapText(3..4),
                RenderCommand::Layer(4..5),
                RenderCommand::UiTriangles(5..6),
            ]
        );
    }

    #[test]
    fn adjacent_layer_markers_coalesce_into_one_command() {
        let prims = vec![push_layer(), Primitive::PopLayer];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(cmds, vec![RenderCommand::Layer(0..2)]);
    }

    #[test]
    fn layer_lane_and_primitives_accessors_agree_with_variant() {
        let cmd = RenderCommand::Layer(9..11);
        assert_eq!(cmd.lane(), RenderLane::Layer);
        assert_eq!(cmd.primitives(), 9..11);
    }

    #[test]
    fn backdrop_primitive_routes_to_its_own_lane_preserving_paint_order() {
        // UI, Backdrop, UI — same no-global-regroup invariant as the Slug
        // glyph / vector path lanes above, and not feature-gated.
        let prims = vec![quad(), backdrop(), quad()];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(
            cmds,
            vec![
                RenderCommand::UiTriangles(0..1),
                RenderCommand::Backdrop(1..2),
                RenderCommand::UiTriangles(2..3),
            ]
        );
    }

    #[test]
    fn backdrop_lane_and_primitives_accessors_agree_with_variant() {
        let cmd = RenderCommand::Backdrop(4..9);
        assert_eq!(cmd.lane(), RenderLane::Backdrop);
        assert_eq!(cmd.primitives(), 4..9);
    }

    #[cfg(feature = "slug")]
    #[test]
    fn slug_glyph_primitive_routes_to_slug_lane_preserving_paint_order() {
        use mikui_vector::Vec2;
        use mikui_vector2d_wgpu::{FillRule, GlyphBounds, PlacedSlugGlyph, SlugCurve, SlugGlyph};
        use std::sync::Arc;

        let slug = || {
            Primitive::SlugGlyph(PlacedSlugGlyph {
                blob: Arc::new(SlugGlyph {
                    revision: 1,
                    fill_rule: FillRule::NonZero,
                    bounds: GlyphBounds {
                        x_min: 0.0,
                        y_min: 0.0,
                        x_max: 1.0,
                        y_max: 1.0,
                    },
                    curves: vec![SlugCurve {
                        p0: Vec2::new(0.0, 0.0),
                        p1: Vec2::new(1.0, 1.0),
                        p2: Vec2::new(1.0, 1.0),
                    }],
                    horizontal_bands: Vec::new(),
                    horizontal_curve_indices: Vec::new(),
                    vertical_bands: Vec::new(),
                    vertical_curve_indices: Vec::new(),
                }),
                origin_px: [0.0, 0.0],
                scale_px_per_unit: 1.0,
                color: [1.0, 1.0, 1.0, 1.0],
                cap_height_px: f32::INFINITY,
                snap_pen_x: false,
                snap_baseline: false,
                rotation: 0.0,
            })
        };

        // UI, Slug, UI — the real scene-carried variant must produce three
        // ordered commands on two distinct lanes, never collapsing the two UI
        // runs across the Slug command.
        let prims = vec![quad(), slug(), quad()];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(
            cmds,
            vec![
                RenderCommand::UiTriangles(0..1),
                RenderCommand::SlugGlyphs(1..2),
                RenderCommand::UiTriangles(2..3),
            ]
        );
    }

    #[cfg(feature = "slug")]
    fn vector_path() -> Primitive {
        use crate::types::PlacedVectorPath;
        use mikui_vector2d_wgpu::{Bounds, FillRule, PathCommand, Vec2, VectorPath};
        use std::sync::Arc;

        Primitive::VectorPath(PlacedVectorPath {
            path: Arc::new(VectorPath::new(
                vec![
                    PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
                    PathCommand::LineTo(Vec2::new(1.0, 0.0)),
                    PathCommand::LineTo(Vec2::new(0.0, 1.0)),
                    PathCommand::Close,
                ],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::ZERO),
            )),
            stroke: None,
            stroke_color: Color::rgba(0.0, 0.0, 0.0, 1.0),
            fill_color: Some(Color::rgba(1.0, 1.0, 1.0, 1.0)),
            origin_px: [0.0, 0.0],
            scale_px_per_unit: 1.0,
        })
    }

    #[cfg(feature = "slug")]
    #[test]
    fn vector_path_primitive_routes_to_vector_path_lane_preserving_paint_order() {
        // UI, VectorPath, UI — same no-global-regroup invariant as the Slug
        // glyph test above, proven for the #139 lane.
        let prims = vec![quad(), vector_path(), quad()];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(
            cmds,
            vec![
                RenderCommand::UiTriangles(0..1),
                RenderCommand::VectorPath(1..2),
                RenderCommand::UiTriangles(2..3),
            ]
        );
    }

    #[cfg(feature = "slug")]
    #[test]
    fn vector_path_and_slug_glyph_are_distinct_adjacent_lanes() {
        use mikui_vector::Vec2;
        use mikui_vector2d_wgpu::{FillRule, GlyphBounds, PlacedSlugGlyph, SlugCurve, SlugGlyph};
        use std::sync::Arc;

        let slug = Primitive::SlugGlyph(PlacedSlugGlyph {
            blob: Arc::new(SlugGlyph {
                revision: 1,
                fill_rule: FillRule::NonZero,
                bounds: GlyphBounds {
                    x_min: 0.0,
                    y_min: 0.0,
                    x_max: 1.0,
                    y_max: 1.0,
                },
                curves: vec![SlugCurve {
                    p0: Vec2::new(0.0, 0.0),
                    p1: Vec2::new(1.0, 1.0),
                    p2: Vec2::new(1.0, 1.0),
                }],
                horizontal_bands: Vec::new(),
                horizontal_curve_indices: Vec::new(),
                vertical_bands: Vec::new(),
                vertical_curve_indices: Vec::new(),
            }),
            origin_px: [0.0, 0.0],
            scale_px_per_unit: 1.0,
            color: [1.0, 1.0, 1.0, 1.0],
            cap_height_px: f32::INFINITY,
            snap_pen_x: false,
            snap_baseline: false,
            rotation: 0.0,
        });

        // UI, VectorPath, SlugGlyph, VectorPath, UI — five ordered commands on
        // three distinct lanes. Two different Slug-pipeline lanes (VectorPath,
        // SlugGlyphs) sitting adjacent to each other must still split into
        // separate commands — same pipeline is not a reason to coalesce
        // across a lane boundary (only *identical* adjacent lanes coalesce).
        let prims = vec![quad(), vector_path(), slug.clone(), vector_path(), quad()];
        let cmds = build_render_commands(&prims, classify_primitive);
        assert_eq!(
            cmds,
            vec![
                RenderCommand::UiTriangles(0..1),
                RenderCommand::VectorPath(1..2),
                RenderCommand::SlugGlyphs(2..3),
                RenderCommand::VectorPath(3..4),
                RenderCommand::UiTriangles(4..5),
            ]
        );

        // Non-adjacent same-lane runs (VectorPath, Slug, VectorPath) must not
        // be globally regrouped into one VectorPath command either.
        let prims_ab_a = vec![vector_path(), slug, vector_path()];
        let cmds_ab_a = build_render_commands(&prims_ab_a, classify_primitive);
        assert_eq!(
            cmds_ab_a,
            vec![
                RenderCommand::VectorPath(0..1),
                RenderCommand::SlugGlyphs(1..2),
                RenderCommand::VectorPath(2..3),
            ]
        );
    }
}
