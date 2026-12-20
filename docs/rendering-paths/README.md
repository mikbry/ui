# Rendering paths of the Graphics renderer

This document lists every path the Graphics renderer (`crates/graphics`,
crate `mikui-graphics`) can take to draw a primitive. It is an inventory of
the code as it is. It changes no rendering behaviour. It exists so that
painters can be moved later with the full list in hand (issue #1212).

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

The table below has one row per path. Rows R1 to R39 are renderer paths (primitive to GPU). Rows P1 to P14 are painter forks (a component or the walker picks the primitive). "Slug on" and "Slug off" mean the `slug` cargo feature.

## Table

Abbreviations: *Windowed* = `render::Renderer` (`SurfaceRenderer::render`).
*Embedded* = `EmbeddedRenderer::render_into` and its variants.
*Capture* = `capture_scene_rgba` (an `EmbeddedRenderer` pass at one sample,
linear target, plus a second pass for images). *SDF* = signed-distance
function evaluated per fragment. "Intended path" means the row is not a
fallback.

| # | Primitive or painter | Path | Trigger | Implementation | Fallback reason | Source |
|---|-----------|------|---------|----------------|-----------------|--------|
| R1 | Quad, fill only | Hard rectangle | `stroke: None` and all corner radii clamp to 0 | Two triangles, `QuadAA::None`, no coverage ramp. Edges come from triangle rasterisation (4x MSAA on Windowed when supported, one sample on Embedded and Capture). | Intended path. The code says a fill-only quad has no second draw to overlap, so a plain rect is safe. | `tessellation.rs: tessellate_quad`, `push_rect` |
| R2 | Quad, fill only | Rounded fill SDF | `stroke: None`, any radius above 0 | One padded bounding quad (`QUAD_AA_FEATHER_PX`, grown for DPR below 1 or node scale below 1), `QuadAA::Fill`. `quad_color` in `ui_triangles.wgsl` ramps coverage over about one pixel from the rounded-box SDF. | Intended path. It replaced a faceted polygon (#212, #496). | `tessellation.rs: push_rounded_rect_fill`; `render/ui_triangles.wgsl: quad_color` |
| R3 | Quad with stroke | Combined fill and stroke SDF | `stroke: Some`, any radii, including 0 | One padded bounding quad, `QuadAA::FillStroke`. The stroke width is `max(width, 1.0)` and is clamped to half the shorter side. The stroke composites over the fill in premultiplied space, then the outer coverage applies once. | Intended path. One draw avoids double-compositing the shared edge (#502 review, #267). Zero-radius strokes were routed here for the same reason. | `tessellation.rs: tessellate_quad`, `push_rounded_rect_fill_and_stroke` |
| R4 | Quad, any | Opacity applied after compositing | Active `PushTransform` with opacity below 1 | `opacity` rides on each vertex and multiplies the final alpha in the fragment stage. | Intended path. Scaling fill and stroke alpha first would give 0.75 instead of 0.5 for an opaque fill plus stroke at opacity 0.5. | `tessellation.rs: tessellate_primitives_with_scale`; `ui_triangles.wgsl: fs_ui_triangles` |
| R5 | Quad, Text, Icon (triangle lane) | Linear vs encoded target | Windowed and Capture: linear target. Embedded: the embedding application's `EmbeddedColorSpace`. | `Linear` uses `fs_ui_triangles`. `EncodedUnorm` uses `fs_ui_triangles_encode_srgb`, which blends in gamma space. Clip-masked variants exist for both. | Reason for the gamma-space blend: inserting a linear intermediate would be the extra texture copy the embedding contract rules out. | `render/embedded.rs` module docs; `ui_triangles.wgsl` |
| R6 | Shadow | Analytic shadow SDF | Any `Primitive::Shadow` through the ordered dispatch (Windowed, Embedded, Capture), whatever the `slug` setting | Own lane. One quad per shadow, one blurred rounded-box SDF per fragment in `shadow.wgsl`. No bind group, no texture. Spread, blur extent (0.7 x blur radius) and offset ride on the vertex. | Intended path. It replaced the layered ring and core approximation that showed a seam (#481 round 8) and a corner-radius-blind lane (#488). | `render_command.rs: classify_primitive`; `render/shadow.rs: shadow_vertices`; `render/shadow.wgsl` |
| R7 | Shadow, BackdropWithShadow | Banded CPU shadow | Only a caller of `tessellate_scene`, `tessellate_scene_with_text` or `tessellate_primitives` (the low-level public API) | Eight concentric bands of triangles. With zero blur, one rounded fill. The outer band uses `QuadAA::Fill`. Colour alpha is multiplied by 0.6. | Restored for callers that bypass the ordered dispatch (#481 round 10: no regression against main). The GPU path never reaches it. | `tessellation.rs: tessellate_shadow` |
| R8 | Backdrop, BackdropWithShadow | Windowed blur | Windowed renderer, `Primitive::Backdrop` | Own lane. The open pass closes, then two passes: horizontal blur into a scratch texture, then vertical blur plus tint drawn over a **triangle fan** of the rounded-rect boundary (`rounded_rect_boundary`, `CORNER_ARC_SEGMENTS` per corner). Blending is off: the draw replaces pixels inside the polygon. With MSAA, pass 2 draws into the live multisample attachment. `BackdropWithShadow` samples the backdrop first and composites the blur over the shadow. | Intended path. The polygon boundary is the same one a rounded Quad used before the SDF, so the corners come from geometry, not a shader mask. Rounded-clip masks apply in the shader. | `render/backdrop.rs: BackdropBlur::composite`, `composite_vertices`; `render/backdrop.wgsl` |
| R9 | Backdrop | Embedded, no snapshot | `EmbeddedRenderer::render_into` or `render_into_timed` (and so Capture) | The backdrop interior is skipped. The shadow of `BackdropWithShadow` is still drawn through the shadow lane. | The old entry points have no embedding-application snapshot to sample. The code points to `GlassMode::Solid` as the explicit fallback. | `render/embedded.rs` (module docs, `RenderCommand::Shadow \| Backdrop` arm); `render/capture.rs` module docs |
| R10 | Backdrop | Embedded, full-frame blur | `render_into_with_backdrop` with a separate source and destination texture, default policy, untransformed or transformed pane | Same two-pass blur and triangle fan as R8, sampling the embedding-application snapshot. Transformed panes and exterior-halo panes always use this full path. | Intended path for this entry point. | `render/embedded_backdrop.rs`; `render/backdrop.rs: composite` |
| R11 | Backdrop | Embedded, reduced blur | `EmbeddedBackdropPolicy::HalfResolutionLargeRadius`: even physical size from 1920x1080 to 3840x2160, matching RGBA8/BGRA8 source and output, uniform DPR 1 to 4, untransformed screen-space pane, physical radius 64 to 128 | One shared half-resolution blur chain per call, reconstructed at full-resolution pane coverage. | Opt-in speed tier. The code notes it can differ visibly from the full kernel on periodic content. Other panes and inputs fall back to R10. | `render/backdrop_reduced.rs`; `embedded_backdrop.rs: half_resolution_target` |
| R12 | Backdrop | Embedded, regional blur | `EmbeddedBackdropPolicy::MetalM4Max4kRegions`: Metal, adapter name `Apple M4 Max`, exactly 3840x2160 Rgba8Unorm, DPR 1 or 4, radius 64 or 128, footprint under half the frame | Regional blur draws instead of one full-frame horizontal pass. | Opt-in tier measured on one adapter. Every other adapter, format, extent or pane uses R10. | `render/embedded_backdrop.rs: measured_adapter`, `exact_4k_target` |
| R13 | Backdrop panel (glass component) | Blur vs solid | `GlassMode::Blur` emits `Backdrop` plus a Quad border. `GlassMode::Solid` emits an ordinary `panel`. | Blur mode keeps a Quad border beside the tessellated backdrop silhouette. | Solid mode is the accessibility and low-quality fallback and costs what a plain panel costs. The border stays a Quad because a curve-coverage border could expose a fringe where the backdrop pass replaces pixels only inside its polygon. | `components/panel.rs: draw_glass_panel` |
| R14 | VectorPath, VectorPathWithBorder | Slug path lane | `slug` feature on | Own lane on the `mikui-vector2d-wgpu` coverage pipeline. Fill and stroke become ordered paints (`vector_path_paints`). A bordered fill composites its two paints, then applies opacity. | Intended path. The variants do not exist without `slug`, so there is no vector path to fall back from. | `render_command.rs`; `render/mod.rs: vector_path_paints`; `vector2d-wgpu/src/lib.rs` |
| R15 | VectorPath | Path under a rounded clip | Path drawn while a rounded clip mask is active | `prepare_rotated_path_paints` instead of `prepare_vector_paints`. | Reason not stated in the code. | `render/mod.rs` (`RenderCommand::VectorPath` arm) |
| R16 | Text, PositionedText | Bitmap lane | `slug` off, or no Slug font selected for the run's weight, or the run's class is not Slug | Own `BitmapText` command that coalesces with the triangle lane. Each lit texel of the 5x7 bitmap glyph is a small cell of triangles. Each glyph origin is snapped to the physical pixel grid. The bitmap scale is an integer multiple of the reference size. | Intended separate lane ([ADR 0008](../architecture/0008-bitmap-vs-slug-labels.md), variant B). Also the permanent fallback and regression oracle for the Slug lane. | `tessellation.rs: tessellate_text_run`; `slug_text.rs: expand_slug_text` |
| R17 | Text, PositionedText | Slug glyph lane | `slug` on and a Slug font id selected (`set_slug_font_id`, `with_slug_font`) for the run's weight, or a `PositionedText` run with `render_class == Slug` | `expand_slug_text` rewrites `Text` into `SlugGlyph` before classification. Own lane, one dilated quad per glyph, per-fragment curve coverage. Text under a small cap height (below 16 px) or flagged `snap_baseline` gets its baseline snapped to the physical grid. A glyph under a collapsed transform scale is skipped. | Intended path for outline text. A weight with no registered face falls through to the bitmap lane (R16). | `slug_text.rs: expand_slug_text`, `expand_text_primitive`; `render/mod.rs: scene_slug_glyphs`; `vector2d-wgpu/src/lib.rs` |
| R18 | Icon (primitive) | Placeholder bitmap glyph | Any `Primitive::Icon` | A character from a 28-entry table, drawn through the bitmap text path. An id outside the table draws a hollow box. | No icon artwork pipeline exists for this primitive. The walker does not emit it (see P13); only direct callers and tests do. | `tessellation.rs: tessellate_icon`, `icon_glyph_for_id` |
| R19 | Image | Textured quad | Any `Primitive::Image` | Own lane and pipeline (`image.wgsl`). Rounded corners from one SDF per fragment. `Contain` letterbox renders transparent outside UV 0..1. A decode failure or unregistered image handle skips that image. | Intended path. | `render/image.rs`; `render/image.wgsl`; `render/mod.rs` (`RenderCommand::Image` arm) |
| R20 | Image | Capture: second pass | Capture only | Every image draws in one pass after every triangle and text draw. It is not interleaved with scene order. | Accepted simplification: no captured section overlaps an image with other content. | `render/capture.rs: draw_images` |
| R21 | PushClip | Rectangular clip, outward rounded | `PushClip` | Logical edges intersect with the ancestor's logical edges first. If non-empty, the near edge floors and the far edge ceils to physical pixels, then a hard GPU scissor applies. The edge is not anti-aliased and can grow up to one pixel at fractional bounds. | Intended path. The code says a clip must never shave a device pixel off content that is genuinely unclipped. Rounding after intersecting avoids a spurious overlap of disjoint clips. | `render/mod.rs: apply_clip_primitive`, `outward_round_edges` |
| R22 | PushClipRounded | Rounded clip: scissor plus mask | `PushClipRounded` | The rectangular part is R21. The radii feed a separate mask stack (`ClipMask`, a storage buffer). Every drawable pipeline (triangles, Slug, image, shadow, backdrop) multiplies its alpha by `clip_mask_coverage`: a rounded-box SDF ramp of about one physical pixel. A rounded clip under rotation uses the axis-aligned bounds of the rectangle. | Intended path. | `render/mod.rs: apply_clip_mask_primitive`, `build_clip_mask_bind_group`; `ui_triangles.wgsl: clip_mask_coverage` |
| R23 | PushClipRounded (CPU entry point) | Rounded clip as rectangle | Caller of `tessellate_primitives*` with the unsplit primitive list | The radii are ignored. The clip narrows as a rectangle in exact `f32` logical space. | Disclosed over-approximation. The code says the real render pipeline never hands clip markers to this function. | `tessellation.rs: tessellate_primitives_with_scale` |
| R24 | PushSelectionPass | Selection pass boxes | `PushSelectionPass` (text-field selection, five passes) | The highlight's four edges snap once with the pixel-centre rule `ceil(v * dpr - 0.5)`. Each pass builds its box from the ancestor's physical edge and the shared snapped edges, so passes tile exactly. | Intended path. Not `round` and not floor/ceil: those disagree with the highlight fill at `.5` device boundaries. | `render/mod.rs: snap_highlight`, `snap_to_pixel_center`, `selection_pass_box` |
| R25 | PushTransform | Transform scope | `PushTransform` | Rotation and uniform scale compose into an `ActiveTransform`. Triangles bake it into screen-space points on the CPU (the SDF keeps pre-transform local points). Slug glyphs and paths take position, scale and rotation. Opacity goes to the shader (R4). A clip under rotation uses axis-aligned bounds. | Intended path. The scissor can only be axis-aligned, so the bounding box is a disclosed approximation. | `render/mod.rs: apply_transform_primitive`; `types.rs: Affine2::transform_rect_bounds` |
| R26 | PushLayer, PopLayer | Windowed layer composite, one sample | Windowed, chosen sample count 1 | Children draw into a transparent scratch layer. At `PopLayer` the layer composites over a backdrop snapshot (`copy_texture_to_texture`) with the group opacity, by `disabled_layer_1x.wgsl`. | Intended path (group opacity as CSS `opacity`, #533). | `render/disabled_layer.rs`; `disabled_layer_1x.wgsl` |
| R27 | PushLayer, PopLayer | Windowed layer composite, MSAA | Windowed, sample count above 1 | Children draw into a multisampled layer. A draw pass snapshots the multisampled backdrop into a scissor-sized texture, then `fs_composite_msaa` composites per sample. | Separate shader module per sample count so each validates on its own adapter. | `render/disabled_layer.rs`; `disabled_layer_msaa.wgsl` |
| R28 | PushLayer, PopLayer | Embedded layer scopes | Embedded renderer. Three cases: a native linear RGBA8 or sRGB target owned by the embedding application, calling `render_into_with_layers` with a copyable texture; an encoded-UNORM target; the legacy view entry points. | Linear target with a copyable texture: the layer composites from a live backdrop snapshot. Encoded-UNORM target: the contents paint into transparent scratch, then blend once, premultiplied. Legacy view entry points: the markers are ignored. `try_render_into` refuses these scopes with a typed error. | The embedding application owns its target, so the snapshot is opt-in. | `render/embedded.rs`; `render/embedded_layers.rs` |
| R29 | Layer span | Layer content restrictions | `PushLayer` span containing another `PushLayer`, a `Backdrop` or a `BackdropWithShadow` | Rejected by `validate_layer_primitives`. | Both the blur composite and the layer composite need to sample and write the same intermediate target at once. | `render/mod.rs: validate_layer_primitives` |
| R30 | Frame target (Windowed) | MSAA vs one sample | Adapter supports `preferred = 4` samples for the target format and per-sample shading | `pick_sample_count` returns 4, else 1. Capture and Embedded always use one sample. | The probe avoids a pipeline-creation failure on adapters without 4x MSAA. | `render/mod.rs: pick_sample_count`; `render/embedded.rs` (`sample_count: 1`) |
| R31 | Frame target (Windowed) | Intermediate storage format | Opaque surface, opaque alpha mode, SDR colour space, 8-bit RGBA/BGRA surface, required usages and blend/filter flags, sample count supported, and one sample or Metal with resolve | `Rgba8UnormSrgb` storage. Otherwise `Rgba8Unorm` linear storage. | The sRGB storage keeps near-black precision. Transparent windows and adapters that cannot run the full frame at the sample count keep linear storage. | `render/mod.rs: pick_intermediate_format` |
| R32 | Frame target (Windowed) | Present pass | Every windowed frame | `present.wgsl` unpremultiplies, encodes sRGB, re-premultiplies into the surface. Transparent windows pick `PostMultiplied` on Metal, `PreMultiplied` elsewhere. | Intended path. | `render/mod.rs: transparent_alpha_mode_for`; `present.wgsl` |
| R33 | Frame target (Capture) | CPU sRGB encode | Capture | Draws in linear light, then encodes sRGB on the CPU (un-premultiplying first). | Capture has no present pass. | `render/capture.rs: encode_srgb_in_place` |
| R34 | Triangle lane (Embedded) | Cached triangle geometry | At most 512 primitives, at most 16 KiB of bitmap text, only quad, shadow, icon, clip, transform, layer, backdrop, Slug glyph and vector path primitives, and at least one text primitive (any other primitive, such as an image, makes the scene ineligible), and unchanged scene key, target size and font registry revision | Reuses the previous frame's vertex buffers. | Bounded so the renderer never retains arbitrary allocations. | `render/embedded.rs: TriangleGeometry::eligible` |
| R35 | Pixel-snap rule | Whole vs fractional bounds in the renderer | Any bounds | Quad, Shadow, Image and Backdrop geometry is **not** snapped. Fill and stroke edges come from SDF coverage ramps. Only clip edges (R21, R24) and bitmap glyph origins (R16) snap. Slug paths use their own placement and coverage. | Reason not stated in the code. | `tessellation.rs`; `render/mod.rs` |
| R36 | Scene order | Interleaving of lanes | Any scene | Adjacent primitives of one lane coalesce into one command. Paint order is kept exactly. Each lane change flushes the open triangle run, so a pipeline switch happens at each boundary. | Intended path. | `render_command.rs: build_render_commands` |
| R37 | Slug text, Slug path | Slug lane in Capture and Embedded | `slug` on | `EmbeddedRenderer::set_slug_font`, `set_slug_font_bold`, `set_slug_font_medium` select faces. A bold or medium run with no face of its own uses the regular face. | Documented regular-face fallback. | `render/embedded.rs`; `render/capture.rs: capture_scene_rgba_with_slug_weights` |
| R38 | Backdrop | Capture | Capture | `Primitive::Backdrop` is not drawn (same as R9). | No captured component emitted one when the capture path was written. | `render/capture.rs` module docs |
| R39 | Image, Backdrop, Layer | Wasm and browser | `wasm32` | Only the Embedded renderer exists there. `Renderer`, `MSAA_SAMPLE_COUNT_PREF` and the intermediate formats are native-only (`cfg(not(target_arch = "wasm32"))`). | The windowed shell needs a native window. | `render/mod.rs` (`cfg` gates); `lib.rs` |
| P1 | `panel`, `toggle` track (`emit_whole_pixel_chrome`) | Whole-pixel vector chrome | `slug` on, and a stroke, and x, y, width, height all finite with no fractional part, width and height above 0, finite radius and stroke width, finite colours with alpha in 0..1, and fill alpha or stroke alpha above 0 | `emit_rounded_chrome`: `VectorPathWithBorder` (fill path plus inset border annulus) when the fill is visible, else a border-only `VectorPath`. The border inset is `max(stroke width, 1)` clamped to half the shorter side, the same clamp as R3. | Intended path for whole bounds. At fractional bounds it falls back to the analytic Quad (R2, R3): the code says the Slug adapter "has shown backend differences" there. | `components/rounded_chrome.rs: emit_whole_pixel_chrome` |
| P2 | `panel`, `toggle` track | Fractional or unqualified chrome | `slug` on, but any condition of P1 fails | A single `Quad` (R2, R3). | See P1. | same |
| P3 | `panel`, `toggle` track, with `slug` off | Chrome as Quad | `slug` off | `scene.quad` always. The faceted-polygon edge of #212 is gone. The Quad is R2 or R3. | The `slug` feature is the opt-out. `--no-default-features` keeps the original triangulated Quad behaviour as the debug fallback and regression oracle (ADR 0002 in the Cargo.toml note). | `components/rounded_chrome.rs`; `crates/graphics/Cargo.toml` |
| P4 | `emit_rounded_chrome` callers: badge, tooltip, kbd, segmented select, toggle group, counter chip, scrollbar, progress bar, swatch, slider | Vector chrome without a whole-pixel check | `slug` on and the caller's own guard passes (finite bounds, width and height above 0, and for the slider width and height at least 1 and not an unbordered square fill; scrollbar needs fill alpha above 0) | `VectorPathWithBorder` or `VectorPath`, as in P1. **No whole-pixel test**: fractional bounds take the vector path here. | Guards keep authored geometry the helper cannot draw (it returns without drawing for width or height at or below 0) on the legacy Quad. Why these callers have no fractional guard is not stated in the code. | `components/rounded_chrome.rs: emit_rounded_chrome`; callers in `components/*.rs` |
| P5 | `emit_rounded_chrome` callers, `slug` off | Chrome as Quad | `slug` off | `scene.quad` (R2, R3). | Feature opt-out. | `components/rounded_chrome.rs` |
| P6 | Text field and toast chrome (`emit_input_toast_chrome`) | Qualified vector chrome | `slug` on, integer bounds, a stroke, integer stroke width (`max(width, 1)` has no fraction), fill alpha exactly 1 (or fill alpha 0 with an opaque stroke), stroke alpha above 0, and no open clip, selection-pass, transform or layer scope around the quad | `emit_rounded_chrome` (as P1). | Bounded port: the legacy Quad is kept when its compositing or coordinate context is not qualified. Selection partitions and rounded masks must not change coverage. | `components/rounded_chrome.rs: emit_input_toast_chrome`, `input_toast_supported` |
| P7 | Text field and toast chrome | Quad | Any condition of P6 fails, or `slug` off | `scene.quad` (R2, R3). | See P6. | same |
| P8 | `card` | Card vector lane | `slug` on | A fill `VectorPath`, plus a separate border annulus `VectorPath` when the stroke width is above 0. No whole-pixel test. | Intended path ("true curve"). | `components/card.rs: card_vector` |
| P9 | `card`, `slug` off | Card Quad | `slug` off | One `Quad` (R2, R3). | Feature opt-out. | `components/card.rs: card_triangulated` |
| P10 | `button` (component) | Button chrome | `slug` on: a fill-only `VectorPath` at the full rect plus a separate stroke-only path on an inset centreline. `slug` off: one combined `Quad`. The walker's themed Button always emits one combined `Quad`. | See trigger. | The vector lane draws fill and border as two paints where the Quad draws one combined shape. The disabled-dim code carries a `StrokeDrawShape` switch (`Combined` or `SeparateCrossDraw`) for the difference. No other reason is stated. | `components/button.rs: emit_chrome` |
| P11 | ScrollArea container chrome and scrollbar thumb | Vector or Quad | `slug` on: `VectorPath` pair (fill and border annulus). `slug` off: Quad. The transparent track stays a Quad in both. | See trigger. | Feature opt-out. | `components/scroll_area.rs`; `walker.rs` tests (#505) |
| P12 | Spinner arc, chart curve | Vector or sampled Quads | `slug` on: `VectorPath` (spinner: 8 segments, round caps). `slug` off: 49 overlapping round Quads for the spinner arc, and for the chart vertical strips for fills plus a stroke per segment under a `PushTransform`. | See trigger. | "Bitmap has no path pipeline" (chart code comment). | `components/spinner.rs: arc`; `components/chart.rs: curve` |
| P13 | Icon element (`NodeKind::Icon`) | Icon layers | `slug` on: one `VectorPath` per fill and per stroke of the icon document, scaled to the node box. `slug` off: only status icons draw (circle Quads). **Other icons draw nothing.** The walker does not emit `Primitive::Icon` (R18). | See trigger. | No vector lane without `slug`. | `walker/icon.rs: render_icon` |
| P14 | Glass panel | See R13 | `GlassMode::Blur` or `Solid` | See R13. | See R13. | `components/panel.rs` |

## What "Slug on" and "Slug off" mean here

"Slug" means the **`slug` cargo feature of `mikui-graphics`**. It is on by
default. `--no-default-features` turns it off. The feature:

- adds the `SlugGlyph`, `VectorPath` and `VectorPathWithBorder` primitives
  and the Slug lane (R14, R17),
- gates the rounded-chrome painter (P1 to P7) and the other painter forks
  (P8 to P13),
- turns on text expansion into Slug glyphs.

A runtime switch also matters for text. `set_slug_font_id(None)` (or never
selecting a font) keeps every label on the bitmap lane even with the feature
on (R16). The capture matrix does not use it. It uses the cargo feature only.

`wgpu-screenshot` builds the same way. Default features enable
`mikui-graphics/slug`. `--no-default-features --features offscreen` builds the
Slug-off variant.

## Captures

Eight PNGs per Slug setting are in `captures/slug-on/` and
`captures/slug-off/`. `captures/manifest.json` records the commit, the
adapter, the backend, the commands and the file list.

| Field | Value |
|-------|-------|
| Base commit | `917a5337d` (`origin/main`). This change adds only the capture binary, this document and the captures. No rendering code changed. |
| Adapter | Apple M4 Max |
| Backend | Metal (`IntegratedGpu`) |
| Capture path | `OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, ..)`, so the backend is whatever the machine has. CI Lavapipe output can differ in anti-aliasing. |

Each capture shows a 120 x 60 shape per cell. Whole bounds are
`x=10, y=10, w=120, h=60`. Fractional bounds are
`x=10.5, y=10.25, w=120.5, h=60.5`. Cells are 140 x 80 px. The viewport has
device pixel ratio 1. Every capture goes through the Embedded dispatch at one sample (R30), so the windowed 4x MSAA paths (R8 windowed fan, R26, R27, R30) are not shown. The captures contain no text. The text lanes are listed
in R16, R17 and ADR 0008.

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
  At fractional bounds the first column (edge at x=10.5) is a half-coverage blend, and the top and bottom rows (edges at y=10.25 and y=70.75) are three-quarter-coverage blends, so the ramp follows the real fractional edge. At whole bounds the edge is
  a clean hard edge. The corner arcs show the same ramp.
- So at fractional bounds a rounded clip and a rectangular clip of the same
  rectangle disagree by up to one pixel on each edge.

**Borders.** At fractional bounds the Slug-on and Slug-off captures are
byte-identical: both draw the analytic Quad (P2). At whole bounds Slug on
draws the `panel` through the Slug lane (P1). The difference from Slug off is
116 pixels, all within 14 px of a corner, with a max difference of 25. The
straight edges, the 2 px border and the fill match exactly. The plain `Quad`
cell is the same in every capture. Between whole and fractional bounds, the 2 px border goes from two solid pixels to partial, solid, partial pixels on the left and top edges (for example 189, 28, 189 on a 255 background), in both Slug settings.
This is the SDF coverage at work, not a defect.

**Shadows.** The shadow lane is the same with Slug on and off, so the shadow
halo has no Slug difference. The only difference between the Slug-on and
Slug-off whole-bounds captures is the `panel` chrome corners (116 pixels,
max difference 21). At fractional bounds the two settings are
byte-identical. Between whole and fractional bounds the shadow and the shape
shift by a fraction of a pixel. No seam or step was seen in the PNGs.

**Translucent panels.** At fractional bounds Slug on and off are
byte-identical. At whole bounds the only difference is the `panel` cell's
rounded corners (86 pixels, max difference 23). The glass cell (R10) shows the stripes softened to a faint tan hatch, with a bordered Quad edge. The translucent
`Quad` cells show the stripes through the fill. Slug on and off are byte-identical in the glass cell at both bounds. Between whole and fractional bounds, the glass border is a clean 1 px line at whole bounds (left edge pixel 229) and a two-pixel ramp at fractional bounds (left edge pixels 213 and 217). The blurred interior does not leak stripe colour at the probed edges. At the corner arcs a few pixels are slightly yellower than the blurred interior at fractional bounds (for example `(222, 209, 155)` next to the interior `(213, 203, 166)`). That is consistent with the hard-edged triangle fan meeting the ramped border Quad (R8, R13) at a fractional corner. It is a one-pixel effect and was not measured further. These
captures were taken with `render_into_with_backdrop` because
`capture_scene_rgba` skips `Primitive::Backdrop` (R9, R38).

Summary of Slug on versus off: the only differing path here is the whole-bounds
rounded chrome (P1), and only at corner pixels. Everything else in these
captures does not depend on the `slug` feature.

### How to regenerate

Run from the repository root. Build the binary once per Slug setting.

```sh
# Slug on (default features)
cargo run -p wgpu-screenshot --release --features offscreen \
  --bin rendering-paths-screenshot -- --out docs/rendering-paths/captures/slug-on

# Slug off
cargo run -p wgpu-screenshot --release --no-default-features --features offscreen \
  --bin rendering-paths-screenshot -- --out docs/rendering-paths/captures/slug-off
```

The binary prints the adapter, backend and device type, and writes a
`run.json` next to the PNGs. `captures/manifest.json` was assembled from the two
`run.json` files and the commit; the `run.json` files are not committed. It needs a real GPU adapter. Re-running on
another adapter or backend can shift anti-aliasing, so compare against the
manifest first.

## Observed while taking the inventory

These are observations only. Nothing was changed.

1. **Stale doc on the rounded clip.** The doc comment on
   `Primitive::PushClipRounded` (`types.rs`) says the mask is "a hard
   per-fragment signed-distance discard ... not an anti-aliased coverage
   ramp". `ui_triangles.wgsl: clip_mask_coverage` says the opposite: a ramp
   of about one pixel, and "a hard cut here was tried and rejected". The
   captures agree with the shader (see Clipping above).
2. **Fractional policy differs between callers of the same helper.** `panel`
   and the toggle track use `emit_whole_pixel_chrome` (vector path only at
   whole bounds). Badge, tooltip, kbd, segmented select, toggle group, counter
   chip, scrollbar, progress bar, swatch and slider call `emit_rounded_chrome`
   with no whole-pixel test, so they take the vector path at fractional
   bounds. The reason given for the panel guard (backend differences at
   fractional bounds) is not applied to them (P4).
3. **Icons vanish with `slug` off.** The Icon element draws one vector path
   per layer under `slug`. Without it only status icons draw (circle Quads).
   Every other icon draws nothing (P13).
4. **`Primitive::Icon` has no producer in the walker.** It still has a
   placeholder bitmap-glyph path (R18). Its doc comment says no icon artwork pipeline exists. The Icon element no longer uses this path (P13).
5. **Clip edges differ for the two clip kinds at fractional bounds.** The
   rectangular clip grows to whole pixels (R21). The rounded mask uses the
   real fractional edge with a one-pixel ramp (R22). A rounded clip and a
   rectangular clip of the same rectangle do not meet exactly.
6. **Capture skips glass.** `capture_scene_rgba` silently skips
   `Primitive::Backdrop` (R38). A scene with glass captured through it shows
   no panel interior. The same call also draws images after all other lanes
   (R20), so overlapping image and shape order is not preserved.
7. **Stale docs on rounded-corner facets.** The module docs of
   `components/card.rs` and the doc comment of `components/button.rs:
   emit_chrome` (Slug-off lane) say `tessellate_quad` facets a rounded corner
   into a many-sided polygon with hard edges (#212). Since #496 a rounded
   Quad is an analytic SDF fill (R2, R3), so these comments no longer match
   the code. Same class as item 1.
