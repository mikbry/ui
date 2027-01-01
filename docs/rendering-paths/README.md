# Rendering paths of the Graphics renderer

This document lists every path the Graphics renderer (`crates/graphics`,
crate `mikui-graphics`) can take to draw a primitive. It is an inventory of
the code as it is. It changes no rendering behaviour. It exists so that
painters can be moved later with the full list in hand (issue #1212).

It describes `main` at `b496bfe17`, whose `crates` git tree is
`aa6d7f373c538750ef9764f0054870f2fc8dc656` (`git rev-parse b496bfe17:crates`).
If `git rev-parse HEAD:crates` prints another tree, check the rows again.

Words follow [ADR 0018](../architecture/0018-vocabulary-and-layers.md):
*renderer*, *primitive*, *scene*, *component*, *platform*, *surface*.
Bitmap labels and Slug labels are covered by
[ADR 0008](../architecture/0008-bitmap-vs-slug-labels.md).

Two layers make a path:

1. **Painter fork.** A component or the walker decides which primitive to
   put in the scene (for example a `Quad` or a `VectorPath`). Many of these
   forks are gated on the `slug` cargo feature.
2. **Renderer lane.** `classify_primitive` (`render_command.rs`) puts each
   primitive on a lane. The renderer draws each lane with its own pipeline.
   Three dispatchers draw the lanes: the windowed `Renderer`
   (`render/mod.rs`), the `EmbeddedRenderer` (`render/embedded.rs`), which
   draws into a GPU device and target owned by the embedding application,
   and the capture path (`render/capture.rs`, built on `EmbeddedRenderer`).

The table below has one row per path. Rows R1 to R41 are renderer paths
(primitive to GPU). Rows P1 to P16 are painter forks (a component or the
walker picks the primitive). R40, R41, P15 and P16 sit next to the rows they
belong with, so the numbers are not in order. "Slug on" and "Slug off" mean
the `slug` cargo feature.

## Table

Abbreviations: *Windowed* = `SurfaceRenderer::render`; `render::Renderer`
and `AppKitRenderer` are both this type.
*Embedded* = `EmbeddedRenderer::render_into` and its variants.
*Capture* = `capture_scene_rgba` (an `EmbeddedRenderer` pass at one sample,
linear target, plus a second draw of every image, R20). *SDF* = signed-distance
function evaluated per fragment. "Intended path" means the row is not a
fallback.

| # | Primitive or painter | Path | Trigger | Implementation | Fallback reason | Source |
|---|-----------|------|---------|----------------|-----------------|--------|
| R1 | Quad, fill only | Hard rectangle | `stroke: None` and all corner radii clamp to 0 | Two triangles, `QuadAA::None`, no coverage ramp. Edges come from triangle rasterisation (4x MSAA on Windowed when supported, one sample on Embedded and Capture). | Intended path. The code says a fill-only quad has no second draw to overlap, so a plain rect is safe. | `tessellation.rs: tessellate_quad`, `push_rect` |
| R2 | Quad, fill only | Rounded fill SDF | `stroke: None`, any radius above 0 | One padded bounding quad (`QUAD_AA_FEATHER_PX`, grown for DPR below 1 or node scale below 1), `QuadAA::Fill`. `quad_color` in `ui_triangles.wgsl` ramps coverage over about one pixel from the rounded-box SDF. | Intended path. It replaced a faceted polygon (#212, #496). | `tessellation.rs: push_rounded_rect_fill`; `render/ui_triangles.wgsl: quad_color` |
| R3 | Quad with stroke | Combined fill and stroke SDF | `stroke: Some`, any radii, including 0 | One padded bounding quad, `QuadAA::FillStroke`. The stroke width is `max(width, 1.0)` and is clamped to half the shorter side. The stroke composites over the fill in premultiplied space, then the outer coverage applies once. | Intended path. One draw avoids double-compositing the shared edge (#502 review, #267). Zero-radius strokes were routed here for the same reason. | `tessellation.rs: tessellate_quad`, `push_rounded_rect_fill_and_stroke` |
| R4 | Quad, any | Opacity applied after compositing | Active `PushTransform` with opacity below 1 | `opacity` rides on each vertex and multiplies the final alpha in the fragment stage. | Intended path. Scaling fill and stroke alpha first would give 0.75 instead of 0.5 for an opaque fill plus stroke at opacity 0.5. | `tessellation.rs: tessellate_primitives_with_scale`; `ui_triangles.wgsl: fs_ui_triangles` |
| R5 | Triangle, Slug, Shadow and Image lanes | Linear vs encoded target | Windowed and Capture: linear target. Embedded: the embedding application's `EmbeddedColorSpace`. | Each lane picks its fragment entry point from the colour space. Triangles: `fs_ui_triangles_clip_masked` or `fs_ui_triangles_clip_masked_encode_srgb`. Slug lane: `fs_slug_text_clip_masked` (`Linear`, with the text coverage curve of R41) or `fs_slug_encode_srgb_clip_masked`. Shadow and image have the same pair. The encoded entry points blend in gamma space. Every dispatcher builds the clip-masked variants and binds an empty mask when no rounded clip is active. | Reason for the gamma-space blend: inserting a linear intermediate would be the extra texture copy the embedding contract rules out. | `render/embedded.rs: ColorSpaceEntryPoints` and module docs; `render/ui_triangles.wgsl`; `vector2d-wgpu/src/slug.wgsl` |
| R6 | Shadow | Analytic shadow SDF | Any `Primitive::Shadow` through the ordered dispatch (Windowed, Embedded, Capture), whatever the `slug` setting | Own lane. One quad per shadow, one blurred rounded-box SDF per fragment in `shadow.wgsl`. No texture. Spread, blur extent (`BLUR_EXTENT_PER_RADIUS`, 0.7 x blur radius) and offset ride on the vertex. The falloff is a linear ramp that starts at the spread edge. The painted alpha is the colour's alpha x 0.6. | Intended path. It replaced the layered ring and core approximation that showed a seam (#481 round 8) and a corner-radius-blind lane (#488). The Card compensates for the ramp and for the 0.6 factor before it emits the primitive (P16); the other painters do not. | `render_command.rs: classify_primitive`; `render/shadow.rs: shadow_vertices`, `BLUR_EXTENT_PER_RADIUS`; `render/shadow.wgsl` |
| R7 | Shadow, BackdropWithShadow | Banded CPU shadow | Only a caller of `tessellate_scene`, `tessellate_scene_with_text` or `tessellate_primitives` (the low-level public API) | Eight concentric bands of triangles. With zero blur, one rounded fill. The outer band uses `QuadAA::Fill`. Colour alpha is multiplied by 0.6. | Restored for callers that bypass the ordered dispatch (#481 round 10: no regression against main). The GPU path never reaches it. | `tessellation.rs: tessellate_shadow` |
| R8 | Backdrop, BackdropWithShadow | Windowed blur | Windowed renderer, either backdrop primitive | Own lane. The open pass closes, then two passes: horizontal blur into a scratch texture, then vertical blur plus tint drawn over a **triangle fan** of the rounded-rect boundary (`rounded_rect_boundary`, `CORNER_ARC_SEGMENTS` per corner). Blending is off: the draw replaces pixels inside the polygon. With MSAA, pass 2 draws into the live multisample attachment. `BackdropWithShadow` samples the backdrop first, draws its shadow, then composites the blur over the shadow. A plain `Backdrop` receives **no affine**: under `PushTransform` it draws at its authored rectangle. `BackdropWithShadow` receives the active affine and both target ratios (x and y). | Intended path. The polygon boundary is the same one a rounded Quad used before the SDF, so the corners come from geometry, not a shader mask. An active rounded clip cuts these passes with a hard discard (R22). Why the plain variant ignores the transform is not stated in the code. | `render/mod.rs` (`RenderCommand::Backdrop` arm); `render/backdrop.rs: composite`, `composite_vertices`; `render/backdrop.wgsl` |
| R9 | Backdrop | Embedded, no snapshot | `EmbeddedRenderer::render_into` or `render_into_timed` (and so Capture) | The backdrop interior is skipped. The shadow of `BackdropWithShadow` is still drawn through the shadow lane. | The old entry points have no embedding-application snapshot to sample. The code points to `GlassMode::Solid` as the explicit fallback. | `render/embedded.rs` (module docs, `RenderCommand::Shadow \| Backdrop` arm); `render/capture.rs` module docs |
| R10 | Backdrop, BackdropWithShadow | Embedded, full-frame blur | `render_into_with_backdrop`, or `render_into_with_backdrop_policy` when no other tier takes the pane. Needs a separate source and destination texture and a linear target | Same two-pass blur and triangle fan as R8, sampling the embedding application's snapshot. The transform rule is the one of R8: a plain `Backdrop` gets no affine and one target ratio; `BackdropWithShadow` gets the active affine and both ratios. Every pane samples the same snapshot, so a pane never shows interface drawn earlier in the same call. | Intended path for this entry point. Exterior-halo panes always use it. | `render/embedded.rs` (`RenderCommand::Shadow \| RenderCommand::Backdrop` arm: "Match standalone coverage"); `render/embedded_backdrop.rs`; `render/backdrop.rs: composite` |
| R11 | Backdrop | Embedded, reduced blur | `EmbeddedBackdropPolicy::HalfResolutionLargeRadius`: even physical size from 1920x1080 to 3840x2160, matching RGBA8/BGRA8 source and output, uniform DPR 1 to 4, a visible plain `Backdrop` outside any `PushTransform`, physical radius 64 to 128, **and the same physical radius as the first eligible pane of the call** | One half-resolution blur chain per call, built for the first eligible radius in scene order and reconstructed at full-resolution pane coverage. `try_composite_reduced` rejects a later pane of another radius, which then draws through R10. So with mixed radii, scene order decides which panes get the reduced blur. | Opt-in speed tier. The code notes it can differ visibly from the full kernel on periodic content. Other panes and inputs fall back to R10. | `render/backdrop_reduced.rs: try_composite_reduced`; `render/embedded_backdrop.rs: half_resolution_target` |
| R12 | Backdrop | Embedded, regional blur | `EmbeddedBackdropPolicy::MetalM4Max4kRegions`: Metal, adapter name `Apple M4 Max`, exactly 3840x2160 Rgba8Unorm, DPR 1 or 4, plain `Backdrop`, physical radius 64 or 128, footprint under half the frame | The R10 path with a scissor on the horizontal pass, so only the rows and columns the pane reads are blurred. The test looks at the affine the pane received, and a plain `Backdrop` never receives one (R8), so a plain pane inside a `PushTransform` can still take this tier. R11 rejects it. | Opt-in tier measured on one adapter. Every other adapter, format, extent or pane uses R10. | `render/embedded_backdrop.rs: measured_adapter`, `exact_4k_target`; `render/backdrop.rs: composite`, `host_region_bounds` |
| R13 | Backdrop panel (glass component) | Blur vs solid | `GlassMode::Blur` or `GlassMode::Solid`, for `glass_panel` and `glass_panel_with_exterior_halo` | Blur, `glass_panel`: a `Shadow`, a plain `Backdrop` (no affine under `PushTransform`, R8), then a Quad border. Blur, `glass_panel_with_exterior_halo`: one `BackdropWithShadow` (active affine and both target ratios), then the Quad border. Solid: an ordinary `panel`, for both. | Solid mode is the accessibility and low-quality fallback and costs what a plain panel costs. The halo variant samples the backdrop before it draws the halo, so the blur does not pick the halo up. The border stays a Quad because a curve-coverage border could expose a fringe where the backdrop pass replaces pixels only inside its polygon. | `components/panel.rs: draw_glass_panel` |
| R14 | VectorPath, VectorPathWithBorder | Slug path lane, baseline coverage | `slug` feature on. Every fill, every bordered fill, and every stroke that R40 does not take | Own lane on the `mikui-vector2d-wgpu` coverage pipeline. Fill and stroke become ordered paints (`vector_path_paints`). A stroke is encoded as curve coverage records. A bordered fill composites its two paints, then applies opacity. Paths never carry the text flag, so the text coverage curve (R41) never applies to them. A path under a collapsed transform scale is skipped. | Intended path. The variants do not exist without `slug`, so there is no vector path to fall back from. For strokes it is also the fallback of R40. | `render_command.rs: classify_primitive`; `render/mod.rs: vector_path_paints`; `vector2d-wgpu/src/lib.rs: prepare_vector_paints`, `prepare_rotated_path_paints` |
| R40 | VectorPath with a stroke | Analytic quadratic stroke | `slug` on, no rounded clip mask active, and a solid-colour stroke that passes every limit: straight and quadratic segments only (no cubic), at least one real curve, butt or round caps, round joins if the contour is closed or has more than one segment, a transform that keeps the pen circular, at most 128 path commands, at most 128 pieces after subdivision and dashing, coordinates and stroke radius within 65,536. Dashes: open contours only, an even number of intervals (at most 128), none near zero, at most 512 dash steps. Butt caps also need gentle curvature and turning near the caps | A separate pipeline (`quadratic_stroke.wgsl`). One quad per stroke; the fragment computes the distance to each quadratic piece and takes the largest coverage, so joins and self-crossings blend once. `SlugAdapter::prepare_vector_paints` splits the paint list, so the scene order of analytic and baseline paints is kept. Windowed calls it directly. Embedded (and so Capture) reaches it through `SlugDrawList::paths`. The entry point is `fs_stroke`, or `fs_stroke_srgb` on an encoded target. | Intended path for eligible strokes. Any failed limit falls back to baseline coverage (R14). A rounded clip falls back through R15. The in-tree painters do not reach it today: the spinner arc and the button border keep the default miter join, and the chart line has no curve. An icon document or a caller of the public primitive can. | `vector2d-wgpu/src/lib.rs: prepare_vector_paints`; `vector2d-wgpu/src/draw_list.rs: paths`; `vector2d-wgpu/src/quadratic_stroke.rs`; `vector2d-wgpu/src/quadratic_stroke.wgsl`; tests in `render/quadratic_stroke_gpu.rs` |
| R15 | VectorPath | Path under a rounded clip | Path drawn while a rounded clip mask is active | Windowed calls `prepare_rotated_path_paints` instead of `prepare_vector_paints`. Embedded passes `masked = true` to `SlugDrawList::paths`. Both draw every paint, strokes included, with baseline coverage (R14) and the clip-masked shader. | The analytic stroke pipeline (R40) binds no clip mask. `draw_clipped` states that for an analytic stroke "the supplied mask must be the renderer's no-op mask". Rectangular clips are a scissor, so they work with both. | `render/mod.rs` and `render/embedded.rs` (`RenderCommand::VectorPath` arms); `vector2d-wgpu/src/lib.rs: draw_clipped`, `draw_quadratic` |
| R16 | Text, PositionedText | Bitmap lane | `slug` off. With `slug` on, for a `Text`: no face selected for its weight (bold and medium use the regular face when they have none of their own), no Slug run in its layout, or a layout wider than its box. For a `PositionedText`: its run's class is not Slug. Also single glyphs and runs inside a Slug text: a glyph whose outline extraction fails, and a run the text system itself routed to bitmap | Own `BitmapText` command that coalesces with the triangle lane. The bitmap scale is an integer multiple of the reference size. The 5x7 glyph is rasterized at that scale first, so one lit source texel becomes scale x scale image pixels. Each non-empty image pixel then draws two hard rectangles (R1): first a fringe, the 1 x 1 cell grown by 0.2 on every side at 16% of the text's alpha, then the solid 1 x 1 cell on top. A fringe also overlaps the neighbouring cells, including those of the same source texel. Each glyph origin is snapped to the physical pixel grid. The built-in glyph image is binary (every texel is empty or full), so the text coverage curve (R41) is not applied. The fringe is painted alpha, not coverage. | Intended separate lane ([ADR 0008](../architecture/0008-bitmap-vs-slug-labels.md), variant B). Also the permanent fallback and regression oracle for the Slug lane. | `tessellation.rs: tessellate_text_run`, `push_text_cell`; `slug_text.rs: expand_slug_text`, `expand_text_primitive`; `rich_text.rs: for_weight`; `crates/text/src/bitmap.rs` |
| R17 | Text, PositionedText | Slug glyph lane | `slug` on, and either a `Text` whose weight has a face (its own, or the regular one), or a `PositionedText` whose run already has `render_class == Slug`. The second needs no font selection on the renderer: `has_positioned_slug_text` alone turns the expansion on | `expand_slug_text` rewrites the text into `SlugGlyph` before classification, in both the Windowed and the Embedded dispatcher. Own lane, one dilated quad per glyph, per-fragment curve coverage, then the coverage curve of R41 on a linear target. Text under a small cap height (below 16 px) or flagged `snap_baseline` gets its baseline snapped to the physical grid. A glyph under a collapsed transform scale is skipped. | Intended path for outline text. The fallback to R16 is per primitive (no face, too wide), per run, or per glyph (outline extraction failed), so one label can use both lanes. | `slug_text.rs: expand_slug_text`, `place_slug_run`, `has_positioned_slug_text`; `render/mod.rs: scene_slug_glyphs`; `vector2d-wgpu/src/lib.rs: prepare` |
| R41 | SlugGlyph | Text coverage curve vs raw coverage | Curve: a target that blends in linear light (Windowed, Capture, Embedded with `EmbeddedColorSpace::Linear`). Raw: `EmbeddedColorSpace::EncodedUnorm` | Glyphs carry `TEXT_COVERAGE_FLAG` in their instance data. `fs_slug_text` and `fs_slug_text_clip_masked` reshape the coverage of flagged glyphs with `text_coverage_curve`; the `fs_slug_encode_srgb*` entry points ignore the flag. The curve takes coverage times the colour's alpha, so translucent text matches an sRGB blend inside a glyph too. Of opaque text only the anti-aliased edge changes. Dark text gains coverage, light text loses it. No glyph moves. Vector paths and strokes share the lane without the flag. | A linear blend of the raw coverage made dark text too thin and light text too heavy next to an sRGB blend (#1278). An encoded target already blends on sRGB channels. The page behind the text is not known where coverage is computed, so it is assumed from the text's luminance (dark text on white, light text on near-black). | `crates/color/src/text_coverage.rs: text_coverage_for_linear_blend`; `vector2d-wgpu/src/slug.wgsl: text_coverage_curve`; `render/mod.rs: NativeFrame`; `render/embedded.rs: slug_fragment_entry_point` |
| R18 | Icon (primitive) | Placeholder bitmap glyph | Any `Primitive::Icon` | A character from a 28-entry table, drawn through the bitmap text path. An id outside the table draws a hollow box. | No icon artwork pipeline exists for this primitive. The walker does not emit it (see P13); only direct callers and tests do. | `tessellation.rs: tessellate_icon`, `icon_glyph_for_id` |
| R19 | Image | Textured quad | Any `Primitive::Image` | Own lane and pipeline (`image.wgsl`). Rounded corners from one SDF per fragment. `Contain` letterbox renders transparent outside UV 0..1. A decode failure or unregistered image handle skips that image. | Intended path. | `render/image.rs`; `render/image.wgsl`; `render/mod.rs` (`RenderCommand::Image` arm) |
| R20 | Image | Capture: drawn twice | Capture only, any image that decodes | `capture_scene_rgba_with_slug_weights` hands the scene to `EmbeddedRenderer::render_into`, whose image arm draws each image in scene order (R19). It then calls `draw_images`, which draws every image again, in one pass, on top of everything else. The second draw replays the same clips and transforms. | The module docs describe only the second pass, as an accepted simplification, and say `render_into` does not draw images. It does, so the first draw is not accounted for. Effects: an image covers content that should be above it, and a translucent image or a partly covered edge pixel blends twice. | `render/capture.rs: capture_scene_rgba_with_slug_weights`, `draw_images`; `render/embedded.rs` (`RenderCommand::Image` arm) |
| R21 | PushClip | Rectangular clip, outward rounded | `PushClip` | Logical edges intersect with the ancestor's logical edges first. If non-empty, the near edge floors and the far edge ceils to physical pixels, then a hard GPU scissor applies. The edge is not anti-aliased and can grow up to one pixel at fractional bounds. | Intended path. The code says a clip must never shave a device pixel off content that is genuinely unclipped. Rounding after intersecting avoids a spurious overlap of disjoint clips. | `render/mod.rs: apply_clip_primitive`, `outward_round_edges` |
| R22 | PushClipRounded | Rounded clip: scissor plus mask | `PushClipRounded` | The rectangular part is R21. The radii feed a separate mask stack (`ClipMask`, a storage buffer). Triangles, Slug, image and shadow multiply their alpha by `clip_mask_coverage`: a rounded-box SDF ramp of about one physical pixel. **Backdrop passes do not ramp:** `backdrop.wgsl` and `backdrop_reduced.wgsl` test `clip_mask_excludes` and discard every fragment outside the SDF, so glass under a rounded clip has a hard, aliased edge. A rounded clip under rotation uses the axis-aligned bounds of the rectangle. | Intended path. The backdrop passes run with blending off and replace the destination pixel, so a fractional alpha would write a half-transparent pixel over the content instead of blending with it. The clipping captures below show quads only. They do not show glass under a clip. | `render/mod.rs: apply_clip_mask_primitive`, `build_clip_mask_bind_group`; `render/ui_triangles.wgsl: clip_mask_coverage`; `render/backdrop.wgsl: clip_mask_excludes`; `render/backdrop_reduced.wgsl` |
| R23 | PushClipRounded (CPU entry point) | Rounded clip as rectangle | Caller of `tessellate_primitives*` with the unsplit primitive list | The radii are ignored. The clip narrows as a rectangle in exact `f32` logical space. | Disclosed over-approximation. The code says the real render pipeline never hands clip markers to this function. | `tessellation.rs: tessellate_primitives_with_scale` |
| R24 | PushSelectionPass | Selection pass boxes | `PushSelectionPass` (text-field selection, five passes) | The highlight's four edges snap once with the pixel-centre rule `ceil(v * dpr - 0.5)`. Each pass builds its box from the ancestor's physical edge and the shared snapped edges, so passes tile exactly. | Intended path. Not `round` and not floor/ceil: those disagree with the highlight fill at `.5` device boundaries. | `render/mod.rs: snap_highlight`, `snap_to_pixel_center`, `selection_pass_box` |
| R25 | PushTransform | Transform scope | `PushTransform` | Rotation and uniform scale compose into an `ActiveTransform`. Triangles bake it into screen-space points on the CPU (the SDF keeps pre-transform local points). Slug glyphs and paths take position, scale and rotation. Shadows and images transform too. A plain `Backdrop` does not (R8). Opacity goes to the shader (R4). A clip under rotation uses axis-aligned bounds. | Intended path. The scissor can only be axis-aligned, so the bounding box is a disclosed approximation. | `render/mod.rs: apply_transform_primitive`; `types.rs: Affine2::transform_rect_bounds` |
| R26 | PushLayer, PopLayer | Windowed layer composite, one sample | Windowed, chosen sample count 1 | Children draw into a transparent scratch layer. At `PopLayer` the layer composites over a backdrop snapshot (`copy_texture_to_texture`) with the group opacity, by `disabled_layer_1x.wgsl`. | Intended path (group opacity as CSS `opacity`, #533). | `render/disabled_layer.rs`; `disabled_layer_1x.wgsl` |
| R27 | PushLayer, PopLayer | Windowed layer composite, MSAA | Windowed, sample count above 1 | Children draw into a multisampled layer. A draw pass snapshots the multisampled backdrop into a scissor-sized texture, then `fs_composite_msaa` composites per sample. | Separate shader module per sample count so each validates on its own adapter. | `render/disabled_layer.rs`; `disabled_layer_msaa.wgsl` |
| R28 | PushLayer, PopLayer | Embedded layer scopes | Embedded renderer; the outcome depends on the target and the entry point | **Encoded target** (`EncodedUnorm`): `render_into` composites the layer, and `try_render_into` accepts it. The contents paint into transparent scratch, then blend once, premultiplied. **Linear target, `render_into_with_layers`** (native only, copyable RGBA8 texture): the layer composites from a live backdrop snapshot. **Linear target, direct view:** `render_into` ignores the markers and draws the contents at full strength; `try_render_into` returns `EmbeddedLayerError::ReadableTargetRequired`. `render_into_with_backdrop` is linear only and ignores the markers too. | The embedding application owns its target. A linear group composite needs to read that target, so the snapshot is opt-in. Malformed scopes (R29) are ignored by `render_into` on any target and refused by the two checked entry points. | `render/embedded.rs: render_into_internal`, `DisabledLayer`; `render/embedded_layers.rs: try_render_into`, `render_into_with_layers` |
| R29 | Layer span | Layer content restrictions | `PushLayer` span containing another `PushLayer`, a `Backdrop` or a `BackdropWithShadow`, or an unbalanced marker | `validate_layer_primitives` rejects it. Windowed returns an error before it acquires a frame. For Embedded see R28. | Both the blur composite and the layer composite need to sample and write the same intermediate target at once. | `render/mod.rs: validate_layer_primitives` |
| R30 | Frame target (Windowed) | MSAA vs one sample | Adapter supports `preferred = 4` samples for the target format and per-sample shading | `pick_sample_count` returns 4, else 1. Capture and Embedded always use one sample. | The probe avoids a pipeline-creation failure on adapters without 4x MSAA. | `render/mod.rs: pick_sample_count`; `render/embedded.rs` (`sample_count: 1`) |
| R31 | Frame target (Windowed) | Intermediate storage format | Opaque surface, opaque alpha mode, SDR colour space, 8-bit RGBA/BGRA surface, required usages and blend/filter flags, sample count supported, and one sample or Metal with resolve | `Rgba8UnormSrgb` storage. Otherwise `Rgba8Unorm` linear storage. | The sRGB storage keeps near-black precision. Transparent windows and adapters that cannot run the full frame at the sample count keep linear storage. | `render/mod.rs: pick_intermediate_format` |
| R32 | Frame target (Windowed, browser canvas) | Present pass | Every windowed frame. In a browser, only the canvas's `CanvasRenderMode::ReadableSrgb` mode | `present.wgsl` has three outcomes. (1) **sRGB attachment, and the window is opaque or the pixel's alpha is 1:** the sampled value is returned unchanged and the attachment encodes on write. (2) **UNORM attachment:** the shader unpremultiplies, encodes sRGB and re-premultiplies. (3) **sRGB attachment, transparent window, fractional alpha:** the shader computes the bytes of case 2, then decodes them, so the attachment's own encode gives those bytes back. In cases 2 and 3, alpha 0 writes zero. Opaque windows prefer an sRGB surface format and transparent windows a UNORM one. Transparent windows pick `PostMultiplied` on Metal, `PreMultiplied` elsewhere. The browser mode presents its own sRGB attachment as opaque. | Intended path. Case 3 exists because an sRGB attachment would otherwise encode the premultiplied colour. | `render/present.wgsl: fs_present`; `render/mod.rs: present_flags_bytes`, `pick_surface_format`, `transparent_alpha_mode_for`; `render/browser_present.rs: OpaqueSrgbPresent` |
| R33 | Frame target (Capture) | CPU sRGB encode | Capture | Draws in linear light, then encodes sRGB on the CPU (un-premultiplying first). | Capture has no present pass. | `render/capture.rs: encode_srgb_in_place` |
| R34 | Triangle lane (Embedded) | Cached triangle geometry | Checked on the primitives **after** text expansion (R17): at most 512 primitives; at most 16 KiB of bitmap text; only `Text`, quad, shadow, icon, clip, transform, layer, backdrop, Slug glyph and vector path primitives; at least one non-empty `Text` or one Slug glyph. A `PositionedText` left unexpanded (bitmap class, or the bitmap fallback of a Slug one) or an image makes the scene ineligible. `bitmap_geometry_revision()` of the text system must return `Some`. The vertex buffers must total at most 4 MiB. Reuse needs an unchanged scene key, viewport, target size and revision | Reuses the previous frame's vertex buffers. Slug glyphs and paths are prepared again every frame; they only mark run boundaries in the key. | Bounded so the renderer never retains arbitrary allocations. The trait's default revision is `None`: a text system that does not version its bitmap output is tessellated every frame. | `render/embedded.rs: eligible`, `render_into_internal`; `crates/text/src/system.rs: bitmap_geometry_revision` |
| R35 | Pixel-snap rule | Whole vs fractional bounds in the renderer | Any bounds | Quad, Shadow, Image and Backdrop geometry is **not** snapped. Fill and stroke edges come from SDF coverage ramps. Only clip edges (R21, R24) and bitmap glyph origins (R16) snap. Slug paths use their own placement and coverage. | Reason not stated in the code. | `tessellation.rs`; `render/mod.rs` |
| R36 | Scene order | Interleaving of lanes | Any scene | Adjacent primitives of one lane coalesce into one command. Paint order is kept exactly. Each lane change flushes the open triangle run, so a pipeline switch happens at each boundary. | Intended path. | `render_command.rs: build_render_commands` |
| R37 | Slug text | Face selection in Capture and Embedded | `slug` on | `EmbeddedRenderer::set_slug_font`, `set_slug_font_bold`, `set_slug_font_medium` select faces, one per weight. A bold or medium run with no face of its own uses the regular face. A regular run with no regular face does not borrow another; it stays bitmap. Windowed has the same three setters. | Documented regular-face fallback. | `render/embedded.rs`; `rich_text.rs: for_weight`; `render/capture.rs: capture_scene_rgba_with_slug_weights` |
| R38 | Backdrop | Capture | Capture | `Primitive::Backdrop` is not drawn (same as R9). | No captured component emitted one when the capture path was written. | `render/capture.rs` module docs |
| R39 | Image, Backdrop, Layer | Wasm and browser | `wasm32` | Only the Embedded renderer exists there. `Renderer`, `MSAA_SAMPLE_COUNT_PREF`, the intermediate formats and `render_into_with_layers` are native-only (`cfg(not(target_arch = "wasm32"))`). `OpaqueSrgbPresent` exists only on `wasm32`. By default (`mount`, which passes `CanvasRenderMode::Direct`) the canvas draws straight into its surface. Only a caller that asks for `ReadableSrgb` through `mount_with_render_mode` gets the sRGB attachment that R32 presents. Such a canvas falls back to direct drawing in three cases. (1) For the whole life of the canvas, when `supports_readable_srgb` fails at mount: the surface is not opaque or `Auto` alpha, not sRGB or `Auto` colour space, or not `Bgra8Unorm`/`Rgba8Unorm`, or the sRGB attachment lacks the usages, blending or filtering. (2) For a frame, when the theme's surface alpha is not 1; a theme change can switch a mounted canvas either way. (3) For a frame, when the scene has layer markers: the tree is walked again in the direct blend space. | The windowed shell needs a native window. The sRGB mode presents an opaque canvas from its own attachment, so it needs an opaque surface and those capabilities. Linear group opacity is native-only, so the canvas goes back to direct drawing for it. | `render/mod.rs` (`cfg` gates); `render/browser_present.rs`; `crates/web/src/canvas.rs: supports_readable_srgb`, `CanvasRenderMode`, `mount_with_render_mode` |
| P1 | `panel`, `toggle` track, not its thumb (`emit_whole_pixel_chrome`) | Whole-pixel vector chrome | `slug` on, and a stroke, and x, y, width, height all finite with no fractional part, width and height above 0, finite radius and stroke width, finite colours with alpha in 0..1, and fill alpha or stroke alpha above 0 | `emit_rounded_chrome`: `VectorPathWithBorder` (fill path plus inset border annulus) when the fill is visible, else a border-only `VectorPath`. The border inset is `max(stroke width, 1)` clamped to half the shorter side, the same clamp as R3. | Intended path for whole bounds. At fractional bounds it falls back to the analytic Quad (R2, R3): the code says the Slug adapter "has shown backend differences" there. | `components/rounded_chrome.rs: emit_whole_pixel_chrome` |
| P2 | `panel`, `toggle` track | Fractional or unqualified chrome | `slug` on, but any condition of P1 fails | A single `Quad` (R2, R3). | See P1. | same |
| P3 | `panel`, `toggle` track, with `slug` off | Chrome as Quad | `slug` off | `scene.quad` always. The faceted-polygon edge of #212 is gone. The Quad is R2 or R3. | The `slug` feature is the opt-out. `--no-default-features` keeps the original triangulated Quad behaviour as the debug fallback and regression oracle (ADR 0002 in the Cargo.toml note). | `components/rounded_chrome.rs`; `crates/graphics/Cargo.toml` |
| P4 | `emit_rounded_chrome` callers: toggle **thumb**, badge, tooltip, kbd, segmented select, toggle group, counter chip, scrollbar, progress bar, swatch, slider | Vector chrome without a whole-pixel check | `slug` on. Guarded callers (badge, tooltip, segmented select, scrollbar, slider): finite bounds, width and height above 0, and their own extra tests (the slider needs width and height of at least 1 and not an unbordered square fill; the scrollbar needs fill alpha above 0). The toggle thumb, kbd, toggle group, counter chip, progress bar and swatch call the helper directly, with no guard | `VectorPathWithBorder` or `VectorPath`, as in P1. **No whole-pixel test**: fractional bounds take the vector path here. So a toggle at fractional bounds draws its track as a Quad (P2) and its thumb as a vector path. The helper uses the top-left radius for all four corners. Tabs shares the segmented select's painter but always keeps Quads. | The guarded callers keep geometry the helper cannot draw on the legacy Quad (the slider drops non-finite bounds). For the unguarded ones the helper draws nothing when a bound is not finite or a side is 0 or less. Why these callers have no fractional guard is not stated in the code. | `components/rounded_chrome.rs: emit_rounded_chrome`; `components/toggle.rs: toggle`; the other callers in `components/*.rs` |
| P5 | `emit_rounded_chrome` callers, `slug` off | Chrome as Quad | `slug` off | `scene.quad` (R2, R3). | Feature opt-out. | `components/rounded_chrome.rs` |
| P6 | Text field and toast chrome (`emit_input_toast_chrome`) | Qualified vector chrome | `slug` on, integer bounds, a stroke, integer stroke width (`max(width, 1)` has no fraction), fill alpha exactly 1 (or fill alpha 0 with an opaque stroke), stroke alpha above 0, and no open clip, selection-pass, transform or layer scope around the quad | `emit_rounded_chrome` (as P1). | Bounded port: the legacy Quad is kept when its compositing or coordinate context is not qualified. Selection partitions and rounded masks must not change coverage. | `components/rounded_chrome.rs: emit_input_toast_chrome`, `input_toast_supported` |
| P7 | Text field and toast chrome | Quad | Any condition of P6 fails, or `slug` off | `scene.quad` (R2, R3). | See P6. | same |
| P8 | `card` | Card vector lane | `slug` on | A fill `VectorPath`, plus a separate border annulus `VectorPath` when the stroke width is above 0. No whole-pixel test. The radius is the style's: the Card element takes it from the recipe in `mikui-style` (`mikui_style::card`, 14 px), other callers from the `radius_card` token. Shadows are emitted first (P16). | Intended path ("true curve"). | `components/card.rs: card_vector`; `theme.rs: card_elevated`; `crates/style/src/card.rs: card` |
| P9 | `card`, `slug` off | Card Quad | `slug` off | One `Quad` (R2, R3), with the same radius and shadows as P8. | Feature opt-out. | `components/card.rs: card_triangulated` |
| P16 | `card` shadow | CSS shadow vs tonal overlay | `CardStyle::shadow` is set: by `WgpuTheme::card_elevated`, which the Card element uses, only when a theme's `card_shadow` has an alpha (none has by default), and always for a popover's body. List rows, the ScrollArea container and `WgpuTheme::card` have none. The theme's surface luminance decides the colour: 0.5 or above gives black layers, below gives white ones | Two `Shadow` primitives (R6), the same with Slug on and off. **Black layers** are CSS shadows. `painter_falloff` maps CSS blur and spread onto the painter's linear ramp, centred on the CSS edge. The theme divides the alpha by 0.6, so the painted alpha is the CSS one. The walker then solves the alpha for the target: on a linear target over an opaque page, `card_shadow_for_blend_space` replaces it with the linear alpha that gives the sRGB composite. On an sRGB-blending target, or over a page that is not opaque, it stays the CSS alpha. **White layers** (the dark theme's tonal overlay) keep their own calibrated alpha and falloff. | The painter's ramp and its 0.6 factor made the CSS numbers read too dark at the edge and too wide (#1270). A black shadow does not show on a near-black page, so a dark theme lightens instead (#442). A direct caller of `card` with `card_elevated` gets the falloff mapping but not the blend-space solve, which only the walker does. | `components/card.rs: card`, `painter_falloff`; `theme.rs: elevation_shadow_color`, `is_css_shadow_layer`, `card_shadow_for_blend_space`; `walker.rs: resolve_card_colors` |
| P10 | `button` (component) | Button chrome | `slug` on: a fill-only `VectorPath` at the full rect plus a separate stroke-only path on an inset centreline. `slug` off: one combined `Quad`. The walker's themed Button always emits one combined `Quad`. | See trigger. | The vector lane draws fill and border as two paints where the Quad draws one combined shape. The disabled-dim code carries a `StrokeDrawShape` switch (`Combined` or `SeparateCrossDraw`) for the difference. No other reason is stated. | `components/button.rs: emit_chrome` |
| P15 | Disabled button, text field, textarea, command query, slider | Offscreen group vs dimmed paint | `disabled`, then the layer capability. `button_with`: the caller's `supports_disabled_layers`. Walker (`render_button`): the same flag, or an sRGB-blending target (`BlendSpace::SrgbDirect`) with the Outline variant. The text field, textarea, command query and slider need the flag **and** a translucent current background (alpha below 1). The flag is true in two walks: `WgpuApp` when it owns its window renderer, and `AppKitTextWindow` (`appkit.rs`). It is false in every public walk, on the web, and for a `WgpuApp` drawn by `AppKitHost`. Separately, an attachment image in a conversation that is uploading, processing or in error (`render_image`) always opens a layer at opacity 0.6, with no capability check | **Group:** chrome and label (and `button_with`'s focus ring) paint at full strength inside `PushLayer`/`PopLayer`, composited once (R26 to R28) at opacity 0.5 for the button and slider, 0.45 for the text field, textarea and command query. **Dimmed:** `disabled_dim` and `disabled_stroke_color` compute each button colour on the CPU against a known backdrop colour, and the usual primitives draw it (P10). The other controls dim their own style colours. `button_with` always dims for a linear target; the walker uses the real blend space. The walker also has a third path for an sRGB-blending target: it draws the Quad at its enabled colours inside a `PushTransform` with opacity 0.5, which scales the alpha of the composited fill and border. It needs no layer and a visible border. | A group is exact over any content. Without a compositor the group cannot be isolated, so colours are dimmed ahead of the draw. Dimming fill and border separately is wrong where the shader mixes them at the border's inner edge; scaling the composited alpha is exact there, but only when the target blends in sRGB. Today Outline is the only variant with a visible border and it takes the group on such a target, so no built-in variant reaches the third path. | `components/button.rs: button_with`, `disabled_dim`, `disabled_stroke_color`; `walker.rs: render_button`, `button_colors`, `render_text_field`, `render_image`; `bridge.rs: TextareaRenderer`, `CommandQueryRenderer`, `SliderRenderer`; `appkit_host.rs: AppKitHost` |
| P11 | ScrollArea container; scrollbar track and thumb | Vector or Quad | Container: always `card` (P8, P9). Track and thumb: `scrollbar`, each decided on its own by fill alpha above 0 and finite, positive bounds | **Container**, `slug` on: a fill `VectorPath` (transparent in the built-in themes) plus a border annulus. `slug` off: one Quad. It has no shadow and uses the `radius_card` token. **Track and thumb** have `stroke: None`, so with `slug` on each visible pill is a single fill `VectorPath`, no annulus. A transparent track, the default, keeps its Quad. `slug` off: two Quads. | Feature opt-out. The scrollbar keeps invisible or unsupported paint as its authored Quad in place. | `walker.rs: render_scroll_area`; `components/scroll_area.rs: scroll_area`; `components/scrollbar.rs: scrollbar`, `emit_chrome` |
| P12 | Spinner arc, chart curve | Vector or sampled Quads | `slug` on: `VectorPath` (spinner: 8 segments, round caps). `slug` off: 49 overlapping round Quads for the spinner arc, and for the chart vertical strips for fills plus a stroke per segment under a `PushTransform`. | See trigger. | "Bitmap has no path pipeline" (chart code comment). | `components/spinner.rs: arc`; `components/chart.rs: curve` |
| P13 | Icon element (`NodeKind::Icon`) | Icon layers | `slug` on: each fill and each stroke of the icon document whose paint is a solid colour or `currentColor`. `slug` off: status icons only | `slug` on: one `VectorPath` per such fill or stroke, scaled to the node box. `currentColor` takes the text or role colour; a solid colour keeps its own. **A gradient paint is skipped:** `build_layers` returns no layer for `Paint::Gradient`, so that fill or stroke is missing from the icon. `slug` off: status icons draw as circle Quads. **Other icons draw nothing.** The walker does not emit `Primitive::Icon` (R18). | No vector lane without `slug`. Gradients: the module docs say an icon takes one colour, from the text or a token. | `walker/icon.rs: render_icon`, `build_layers`, `push_status_quads` |
| P14 | Glass panel | See R13 | `GlassMode::Blur` or `Solid` | See R13. | See R13. | `components/panel.rs` |

## What "Slug on" and "Slug off" mean here

"Slug" means the **`slug` cargo feature of `mikui-graphics`**. It is on by
default. `--no-default-features` turns it off. The feature:

- adds the `SlugGlyph`, `VectorPath` and `VectorPathWithBorder` primitives
  and the Slug lane (R14, R15, R17, R40, R41),
- gates the rounded-chrome painter (P1 to P7) and the painter forks P8 to
  P13. P14 to P16 fork on other conditions, but the chrome they draw follows
  the rows above,
- turns on text expansion into Slug glyphs.

Font selection is a second, runtime switch, and it works per weight.
Clearing the regular face (`set_slug_font_id(None)`, or never selecting one)
does **not** put every label on the bitmap lane when the feature is on:

- bold and medium text still use their own faces if those are selected,
- a `PositionedText` run already marked Slug expands into glyphs without any
  font selected on the renderer,
- in the other direction, a label on the Slug lane can still draw single
  glyphs as bitmaps when their outline cannot be extracted.

All labels are bitmap only when no face is selected for any weight and the
scene has no Slug-class run (R16, R17). The capture matrix does not use this
switch. It uses the cargo feature only.

`wgpu-screenshot` builds the same way. Default features enable
`mikui-graphics/slug`. `--no-default-features --features offscreen` builds the
Slug-off variant.

## Captures

Eight PNGs per Slug setting are in `captures/slug-on/` and
`captures/slug-off/`. Each directory has a `run.json`, written by the capture
binary: the source revision and `crates` tree the binary was built from, the
count of uncommitted build paths, the adapter, the backend, the command and
the file list. `captures/manifest.json` collects both runs and the cell
layouts. Read the provenance there; it is not repeated here.

The binary uses `OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, ..)`,
so the backend is whatever the machine has. CI Lavapipe output can differ in
anti-aliasing.

Each cell shows a 120 x 60 shape at whole bounds, or a 120.5 x 60.5 shape at
fractional bounds. The viewport has device pixel ratio 1.

| Layout | Captures | Cell | Whole bounds | Fractional bounds |
|--------|----------|------|--------------|-------------------|
| Compact | `clipping-*`, `borders-*` | 140 x 80 | x=10, y=10 | x=10.5, y=10.25 |
| Padded | `shadows-*`, `translucent-*` | 180 x 120 | x=30, y=30 | x=30.5, y=30.25 |

The padded layout leaves room for the whole shadow falloff: in every capture
the halo returns to the background before the cell edge on all four sides.
The compact cases draw nothing outside their shape.

What the captures do not show:

- the windowed 4x MSAA paths (R8, R26, R27, R30): every capture goes through
  the Embedded dispatch at one sample,
- glass under a rounded clip (R22): the clipping scenes contain quads only,
- text (R16, R17, R41; see also ADR 0008),
- the Card and its shadow (P8, P16): the shadow scenes use `panel` and a plain
  `Shadow` primitive.

| Capture | Cells (left to right, top to bottom) |
|---------|--------------------------------------|
| `clipping-*` | Blue quad cut by a rounded clip (radius 16). Orange quad cut by a rectangular clip. Both quads extend 8 px past the clip. |
| `borders-*` | The `panel` component with an opaque fill and a 2 px stroke (R3, P1). The same shape authored as a plain `Quad`. |
| `shadows-*` | `Primitive::Shadow` (blur 16, offset y 4) plus a plain fill quad. The `panel` component with the same shadow. |
| `translucent-*` | Over vertical stripes: a translucent `Quad` with a translucent stroke. A `panel` with a half-transparent fill. A glass panel (`GlassMode::Blur`, R10). A translucent fill-only `Quad`. |

### What the captures show

Numbers are from comparing the PNGs pixel by pixel. "Max difference" is the
largest per-channel difference out of 255.

**Clipping.** No visible difference between Slug on and off (the two sets are
byte-identical), because clipping is not gated on `slug`. Between whole and
fractional bounds:

- The rectangular clip (R21) paints whole pixels in both. At fractional bounds
  its edge grows outward to the next whole pixel: columns 150 to 270 and rows
  10 to 70 are fully orange, where whole bounds give columns 150 to 269 and
  rows 10 to 69. The edge stays hard.
- The rounded clip (R22) keeps a fractional edge as a partial-coverage pixel.
  At fractional bounds the first column (edge at x=10.5) is a half-coverage
  blend, and the top and bottom rows (edges at y=10.25 and y=70.75) are
  three-quarter-coverage blends, so the ramp follows the real fractional edge.
  At whole bounds the edge is a clean hard edge. The corner arcs show the same
  ramp.
- So at fractional bounds a rounded clip and a rectangular clip of the same
  rectangle disagree by up to one pixel on each edge.

**Borders.** At fractional bounds the Slug-on and Slug-off captures are
byte-identical: both draw the analytic Quad (P2). At whole bounds Slug on
draws the `panel` through the Slug lane (P1). The difference from Slug off is
116 pixels, all inside an 11 px square at each corner, with a max difference
of 25. The straight edges, the 2 px border and the fill match exactly. The
plain `Quad` cell is the same in every capture. Between whole and fractional
bounds, the 2 px border goes from two solid pixels to partial, solid, partial
pixels on the left edge (189, 28, 189 on a 255 background), in both Slug
settings. This is the SDF coverage at work, not a defect.

**Shadows.** The shadow lane is the same with Slug on and off, so the shadow
halo has no Slug difference. The only difference between the Slug-on and
Slug-off whole-bounds captures is the `panel` chrome corners (116 pixels,
max difference 21). At fractional bounds the two settings are
byte-identical. Between whole and fractional bounds the shadow and the shape
shift by a fraction of a pixel. No seam or step was seen in the PNGs. At whole
bounds the visible halo ends 12 px left and right of the shape, 8 px above and
16 px below: the 11.2 px blur extent (R6) moved down by the 4 px offset.

**Translucent panels.** At fractional bounds Slug on and off are
byte-identical. At whole bounds the only difference is the `panel` cell's
rounded corners (112 pixels, max difference 23). The translucent `Quad` cells
show the stripes through the fill. The glass cell (R10) shows the stripes
softened to a faint tan hatch inside the Quad border, and is byte-identical
with Slug on and off at both bounds. Its border is a clean 1 px line at whole
bounds (left edge pixel 229) and a two-pixel ramp at fractional bounds (left
edge pixels 221 and 217, red channel). The glass theme's shadow (blur 24)
darkens the stripes around that cell for up to 17 px. These captures were
taken with `render_into_with_backdrop` because `capture_scene_rgba` skips the
interior of backdrop primitives (R9, R38).

Summary of Slug on versus off: the only differing path here is the whole-bounds
rounded chrome (P1), and only at corner pixels. Everything else in these
captures does not depend on the `slug` feature.

### How to regenerate

Run both commands from the repository root, on a clean tree at the commit the
captures should be attributed to. The machine needs a real GPU adapter.

```sh
# Slug on (default features)
cargo run -p wgpu-screenshot --release --features offscreen \
  --bin rendering-paths-screenshot -- --out docs/rendering-paths/captures/slug-on \
  --manifest docs/rendering-paths/captures/manifest.json

# Slug off
cargo run -p wgpu-screenshot --release --no-default-features --features offscreen \
  --bin rendering-paths-screenshot -- --out docs/rendering-paths/captures/slug-off \
  --manifest docs/rendering-paths/captures/manifest.json
```

Each run writes its eight PNGs, then `run.json` beside them, then rewrites
`manifest.json` from the `run.json` of both settings. Do not edit either JSON
file by hand. Commit the PNGs, both `run.json` files and the manifest together.

- `commit` and `cratesTree` are stamped into the binary when it is built
  (`MIKUI_BUILD_HEAD` and `MIKUI_BUILD_PRODUCTION_TREE` in
  `examples/wgpu-screenshot/build.rs`). The build script runs on every build,
  so `cargo run` cannot reuse an old stamp.
- `dirtyPaths` counts uncommitted files among the build inputs. It must be
  `0`; otherwise `commit` does not fully describe the source.
- `adapter`, `backend` and `deviceType` come from the adapter that drew the
  images.
- Each run keeps its own values. Regenerating one setting does not relabel the
  other. Regenerate both when a change can affect both.

Another adapter or backend can shift anti-aliasing, so check those fields in
the manifest before comparing PNGs.

## Observed while taking the inventory

These are observations only. Nothing was changed.

1. **Doc of the rounded clip is right for glass only.** The doc comment on
   `Primitive::PushClipRounded` (`types.rs`) says the mask is a "hard
   per-fragment signed-distance discard in every pipeline", "not an
   anti-aliased coverage ramp". That is true for the backdrop passes. The
   triangle, Slug, image and shadow pipelines use a ramp of about one pixel
   (`ui_triangles.wgsl: clip_mask_coverage`), and the captures show it. So
   glass and its Quad border do not get the same edge under one rounded clip
   (R22).
2. **Fractional policy differs between callers of the same helper.** `panel`
   and the toggle track use `emit_whole_pixel_chrome` (vector path only at
   whole bounds). The toggle thumb, badge, tooltip, kbd, segmented select,
   toggle group, counter chip, scrollbar, progress bar, swatch and slider call
   `emit_rounded_chrome` with no whole-pixel test, so they take the vector path
   at fractional bounds. A toggle at fractional bounds therefore mixes both: a
   Quad track and a vector thumb. The reason given for the panel guard (backend
   differences at fractional bounds) is not applied to the others (P4). `card`
   and `button` have no whole-pixel test either (P8, P10).
3. **Icons vanish with `slug` off.** The Icon element draws one vector path
   per supported layer under `slug`. Without it only status icons draw (circle
   Quads). Every other icon draws nothing (P13).
4. **`Primitive::Icon` has no producer in the walker.** It still has a
   placeholder bitmap-glyph path (R18). Its doc comment says no icon artwork
   pipeline exists. The Icon element no longer uses this path (P13).
5. **Clip edges differ for the two clip kinds at fractional bounds.** The
   rectangular clip grows to whole pixels (R21). The rounded mask uses the
   real fractional edge with a one-pixel ramp (R22). A rounded clip and a
   rectangular clip of the same rectangle do not meet exactly.
6. **Capture skips glass and draws images twice.** `capture_scene_rgba`
   silently skips backdrop interiors (R38), so a scene with glass captured
   through it shows no panel interior. It draws every decodable image once in
   scene order and once more on top of everything (R20). The module docs of
   `render/capture.rs` still say that `EmbeddedRenderer::render_into` does not
   draw images.
7. **Stale docs on rounded-corner facets.** The module docs of
   `components/card.rs` and `components/button.rs`, and the doc comment of
   `components/button.rs: emit_chrome` (Slug-off lane), say the tessellator
   facets a rounded corner into a many-sided polygon (#212). Since #496 a
   rounded Quad is an analytic SDF fill (R2, R3), so these comments no longer
   match the code.
8. **A plain glass panel does not follow its transform.** Under
   `PushTransform`, the shadow and the Quad border of `glass_panel` move, scale
   and rotate, but its `Backdrop` draws at the authored rectangle, in both
   dispatchers. `glass_panel_with_exterior_halo` transforms all parts (R8,
   R10, R13). The transform's opacity reaches neither blur pane.
9. **Toggle group corners with `slug` on.** `components/toggle_group.rs` sets a
   radius per corner so that joined items are square where they meet.
   `emit_rounded_chrome` reads only the top-left radius. By the code, a
   highlighted first item is rounded on all four corners and a highlighted last
   item on none. With `slug` off the Quad keeps the four radii (P4). No capture
   shows this.
10. **Only the Card compensates for the shadow painter.** The Card maps CSS
    blur and spread onto the painter's ramp, undoes its 0.6 alpha factor and
    solves the alpha for the blend space (P16). `panel`, both glass panels and
    the toast pass their theme's shadow straight through, so the same CSS
    numbers paint a different shadow there (R6).
11. **A disabled-button path no built-in variant reaches.** The walker's
    composited-alpha path (P15) needs a visible border and no layer on an
    sRGB-blending target. Outline is the only bordered variant, and it always
    takes a layer there.
12. **The analytic stroke pipeline has no in-tree painter.** The spinner arc
    is made of quadratic segments with round caps, but keeps the default miter
    join, so R40 rejects it and baseline coverage draws it. The button border
    is rejected for the same reason.
13. **Gradient icon paints disappear.** `build_layers` skips them without a
    log or a fallback colour (P13).
14. **`AppKitHost` does not use layers for disabled controls.** It draws a
    `WgpuApp` with `AppKitRenderer`, which composites layers. But the walk
    enables them only when the app owns its window renderer, so disabled
    controls take the dimmed path there (P15). This comes from reading the
    code; no capture shows it.
15. **The attachment image fade has no fallback.** `walker.rs: render_image`
    opens its layer without checking that the renderer can composite it. An
    `EmbeddedRenderer::render_into` pass on a linear target ignores the
    markers (R28), so there the image draws at full strength (P15). This also
    comes from reading the code only.
