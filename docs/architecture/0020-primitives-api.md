# ADR 0020 — Primitives API: the scene module of mikui-graphics, and backend crates

## Status

Proposed, 2026-12-19. Records the maintainer's decisions of 2026-12-19
(issue #1185); awaiting the maintainer's confirmation of the API before any
code moves.

## Context

[ADR 0018](0018-vocabulary-and-layers.md) defines the primitive (an item of a
scene in the Graphics renderer), the scene (the ordered primitives of one frame
of one window) and the backend (what a renderer outputs through). It also plans
a crate, `mikui-primitives`, for primitives and the scene, and a later backend
crate `mikui-wgpu`. Step 5 of the refactoring epic (#1166) is written on that
plan.

The code does not look like that plan. Today:

- `Scene { viewport: Size, primitives: Vec<Primitive> }` and `Primitive` are in
  `crates/graphics/src/types.rs`, next to renderer-internal types, in a crate
  that depends on `wgpu` and `bytemuck`.
- wgpu is used across the application shell (`crates/graphics/src/app.rs`,
  `appkit*.rs`), in `render/` and in the pipelines. `mikui-graphics` is not
  engine-agnostic.
- `Primitive` is not free of GPU-adjacent crates under the `slug` feature:
  `SlugGlyph(mikui_vector2d_wgpu::PlacedSlugGlyph)`,
  `VectorPathWithBorder { border: Arc<mikui_vector2d_wgpu::VectorPath>, .. }`,
  and `PlacedVectorPath` (in `types.rs`) holds
  `Arc<mikui_vector2d_wgpu::VectorPath>` and `mikui_vector2d_wgpu::Stroke`.
  `VectorPath`, `Stroke` and `SlugGlyph` are only re-exports of `mikui_vector2d`
  types (`crates/vector2d-wgpu/src/lib.rs`): they name the wrong crate but hold
  no GPU handle. `PlacedSlugGlyph`, `PlacedVectorPath`, `PlacedStroke` and
  `PathPaint` are defined in `mikui-vector2d-wgpu` and hold plain data.
- There is no backend trait. `crates/graphics/src/renderer.rs` has a concrete
  `WgpuRenderer` with `tessellate(&Scene) -> Vec<GuiTriangle>`; the drawing is
  in `render/` (`Renderer::render`, `EmbeddedRenderer::render_into`,
  `register_texture`).
- SVG is parsed in three places: `mikui-core`'s Icon
  (`crates/core/src/components/icon.rs`, `Icon::svg` parses once to validate
  and keeps the source `String`), the Web renderer
  (`crates/web/src/render/icon.rs`, re-parses at render time) and the Graphics
  walker (`crates/graphics/src/walker/icon.rs`, re-parses at render time).
- Crate dependencies are tangled: `mikui-vector2d-wgpu` depends on
  `mikui-vector2d-svg` (its `gradient.rs` uses svg's `Color`, `Gradient`,
  `GradientKind`, `Paint`, `Shape`); `mikui-core` depends on
  `mikui-vector2d-svg` and not on `mikui-vector2d`; `mikui-web` depends on both.

The issue (#1185) asked for three constraints on the primitives API: no GPU
type, a `Scene` that can be sent to another thread, and a base on the vector
crate.

## Decision

Terms are those of [ADR 0018](0018-vocabulary-and-layers.md).

### 1. A `scene` module, not a crate

There is no `mikui-primitives` crate. Primitives, `Scene` and the backend trait
are a module, `scene`, of `mikui-graphics`. The scene is the Graphics
renderer's own output; a module is enough.

### 2. `mikui-graphics` has no GPU dependency

`mikui-graphics` abstracts wgpu away entirely. The Graphics renderer turns the
tree into a `Scene`; it does not draw. The compiler enforces this, because the
crate does not depend on wgpu (engine-agnostic).

### 3. Each backend is its own crate

A backend crate depends on `mikui-graphics` (for `Scene`, the primitives and the
backend trait), never the reverse. The application or the platform picks the
backend. wgpu comes first; Metal, D3D12, Vulkan, PDF and PNG come later, each as
a separate crate. A PDF or PNG backend therefore pulls in no GPU stack.

The proposed name of the wgpu backend crate is **`mikui-wgpu`**, the name of
the original plan. The name is for the maintainer to confirm. Caution for
readers: ADRs 0004, 0006, 0009 and 0012 wrote `mkui-wgpu` / `mikui-wgpu` for
the crate that is today `mikui-graphics`. In those ADRs the name does not mean
the backend crate proposed here.

### 4. What the `scene` module holds

From `crates/graphics/src/types.rs` (the list of public types was read on
2026-12-19; the split is a proposal for the move pull request to check):

| Group | Types | Goes to |
|---|---|---|
| Primitives | `Primitive` and the structs it wraps: `Shadow`, `Quad`, `Text`, `Icon`, `PlacedImage`, `Backdrop`, `PlacedVectorPath`; `Primitive::PositionedText` | `scene` |
| Clip, transform and layer scopes | `PushClip`/`PushClipRounded`/`PushSelectionPass`/`PopClip` (with `SelectionPass`), `PushTransform`/`PopTransform` (with `NodeTransform`), `PushLayer`/`PopLayer` (with `DisabledLayerMarker`; the backdrop and opacity scopes are `Backdrop`, `BackdropWithShadow` and the opacity of `NodeTransform`) | `scene` |
| The scene | `Scene` | `scene` |
| Value types used by primitives | `Point`, `Size`, `Rect`, `Insets`, `CornerRadii`, `Color`, `FontFaceId`, `IconId`, `GlyphKey`, `Stroke`, `TextStyle` (with `TextAlign` and `FontWeight`, which `Text::style` exposes), `ImageSource`, `ImageEncoding`, `Affine2`, `ActiveTransform` | `scene` (geometry already in `mikui-vector` is not copied, see 5c) |
| Slug placements under the `slug` feature | `PlacedSlugGlyph`, `PlacedStroke`, `PathPaint`, `PlacedGradientPath` (all plain data, defined today in `mikui-vector2d-wgpu`) | `scene`, or `mikui-vector` where the data is pure vector data |
| Renderer-internal | `GuiTriangle` (tessellation output), `QuadAA`, `GlyphPlacement`, `AtlasRect`, `RasterizedGlyph`, `IconMask`, and the layout helpers (`Constraints`, `StackStyle`, `PanelLayout`, `HitRegion`) | stay in `mikui-graphics` (outside `scene`) or go to the backend crate; decided per type in the move pull request |

Points to settle in that pull request: `Affine2` is defined twice, in
`mikui-graphics` and in `mikui-vector2d`; the scene module uses the vector
crate's. `ImageSource::Host(u64)` is an opaque handle id registered by a
backend, not a GPU type; the backend maps it to its texture. `Primitive::PositionedText`
holds `Arc<mikui_text::LayoutRun>`, so the scene module depends on `mikui-text`
as well as on the vector crate.

### 5. The three constraints, and how each is checked

a. **No GPU type.** Once wgpu leaves `mikui-graphics`, the dependency graph
   enforces it: the crate cannot name a wgpu type. Until the move is done, a
   test (or CI step) fails if any file of the `scene` module names `wgpu` or
   `mikui_vector2d_wgpu`. A source check is not enough on its own: a dependency
   can re-export a GPU type or pull in the GPU stack without the name
   appearing. After the split, a CI check also reads the resolved dependency
   tree of `mikui-graphics` (for example `cargo tree -p mikui-graphics -e
   normal,build`, for each supported target and feature set) and fails if `wgpu` or
   any other GPU crate appears in it.

b. **A `Scene` can be sent to another thread.** A compile-time assertion that
   `Scene` and `Primitive` are `Send + Sync`:

   ```rust
   // Sketch, not compiled.
   const _: fn() = || {
       fn assert<T: Send + Sync>() {}
       assert::<Scene>();
       assert::<Primitive>();
   };
   ```

c. **Built on the vector crate.** The module's geometry types (paths, strokes,
   transforms, paints) are `mikui-vector` types, not copies.

### 6. Recipes and primitives

Recipes produce style values, not primitives; primitives stay Graphics-only
(decided 2026-12-18). Web and Console have no scene.

### 7. A sketch of the backend trait

No backend trait exists yet. This is a sketch, with ADR 0018's word "backend":

```rust
// Sketch, not compiled.
pub trait Backend {
    /// Where the backend presents: a window's drawable, a canvas, a file.
    type Target;

    /// Register image content once; `ImageSource::Host` carries the handle.
    fn register_image(&mut self, image: ImageData) -> ImageHandle;

    /// Draw one scene onto a target.
    fn draw(&mut self, scene: &Scene, target: &mut Self::Target) -> Result<(), BackendError>;
}
```

A fixed `Target` type does not cover the embedded case of
[ADR 0012](0012-host-owned-gpu-embedding.md): there one persistent backend
draws many frames, each into a fresh borrow of the host's command encoder and
texture view, with one submission per frame. The trait must keep that, either
with a frame target that carries a lifetime (for example
`type Frame<'a>` and `fn draw<'a>(&mut self, scene: &Scene, frame: Self::Frame<'a>)`)
or with an embedded entry point of its own. The sketch leaves the choice open.
Under either design the public `EmbeddedRenderer` entry point (`render_into`)
stays, as ADR 0012 makes it permanent: a lifetime-aware `draw` may sit behind
it, never replace it.

The trait does not create windows, run an event loop or read input: those are
the platform's ([ADR 0022](0022-application-core.md)). The sketch is
provisional: the maintainer approves the trait's name and signature before the
first pull request that cuts a backend crate, as a prerequisite of that pull
request.

### 8. The vector crates

- `mikui-vector2d-wgpu` is folded into the wgpu backend crate as its Slug lane.
  It is not kept as a crate of its own.
- `mikui-vector2d` becomes **`mikui-vector`**, outside `mikui-graphics`, because
  `mikui-core` (the Icon element) and `mikui-web` use it. It holds the vector
  model only: paths, curves, transforms, paints and colours, stroke caps and
  joins, and the Slug glyph encoder. **It parses nothing.** Its external
  dependencies are none beyond `thiserror` (ADR 0019's errors exception); its
  one internal dependency is `mikui-text`, because the Slug glyph encoder reads
  glyph outlines (`sfnt_bridge.rs`, `outline.rs`).
- **All SVG parsing happens in a new crate, proposed as `mikui-svg`**: reading
  files, the XML document, the sanitizing subset, and the SVG value parsers
  (path data, transforms, colours, paints). It produces `mikui-vector` data.
  Today's `mikui-vector2d-svg` becomes `mikui-svg`. No other crate parses SVG.
  The name `mikui-svg` is for the maintainer to confirm.
- **`mikui-core` does not depend on `mikui-svg`, only on `mikui-vector`**: core
  does no I/O and holds data models only. The Icon element takes already-parsed
  `mikui-vector` data. The Icon API change itself is a later pull request.
- The XML dependency `roxmltree` moves into `mikui-svg` with the parsing. It
  is flagged against [ADR 0019](0019-own-the-stack.md) (own the stack): either
  an exception with an exit, or replaced by an owned XML reader. **The
  maintainer decides; this ADR only flags it.**

Where today's `mikui-vector2d-svg` modules go (each read on 2026-12-19):

| Module | Content | Goes to |
|---|---|---|
| `arc` | `arc_to_cubics`: elliptical arc to cubic segments, geometry | `mikui-vector` |
| `gradient` | `Gradient`, `GradientKind`, `Stop`, `normalize_stops`: data | `mikui-vector` |
| `color` | `Color` type; `parse_color` | splits: `Color` to `mikui-vector` (the vector crate has no colour type of its own today); `parse_color` stays |
| `paint` | `Paint`, `PaintRef`; `parse_paint_ref` | splits: `Paint` (a resolved paint) to `mikui-vector`; `PaintRef` (an unresolved `url(#id)` reference, a parsing intermediate) and `parse_paint_ref` stay |
| `transform` | `compose`; `parse_transform_list` | splits: `compose` to `mikui-vector`; the parser stays |
| `document` | `Document`, `Shape`, `ViewBox`; `parse_svg`, the `roxmltree` walk, the sanitizing allowlist | splits: the data types to `mikui-vector`; the rest stays |
| `number`, `path_data`, `error` (`SvgError`) | scanners, path data parser, error | `mikui-svg` |

### 9. From an SVG file to an Icon, in the new layout

1. The application reads the file (core does no I/O).
2. It calls the parser in `mikui-svg` (today `parse_svg(&str) -> Result<Document, SvgError>`).
3. It passes the resulting `mikui-vector` document to the Icon element when it
   builds the tree.
4. Both renderers read that data. None of them parses. A convenience helper may
   live in `mikui-svg`, never in core.

The renderers do not read the core `Icon`: `Icon::lower_to_tree` stores
`mikui_runtime::IconProps` in the retained tree, and its payload (and its
snapshot form) carries the SVG source text today. The later Icon change
therefore also changes that payload and its snapshot representation to carry
the parsed `mikui-vector` data, so the parsed data reaches both renderers
through the shared tree. Storing a parsed document in `IconProps` adds a
`mikui-runtime` → `mikui-vector` edge, and `IconProps` and `NodeKind` derive
`Eq`, `Serialize` and `Deserialize`, which the float-based vector document does
not provide. The Icon change therefore chooses, and states, either a tree
representation of its own for the parsed data or a revision of the vector and
tree contracts, and it keeps the cross-binding snapshot parity of
[ADR 0005](0005-mkui-runtime-portable-substrate.md).

The built-in status icons (`Icon::status`, `Icon::status_with_halo`) have no
application-supplied file: core builds them from embedded SVG strings today,
and the Graphics renderer without the `slug` feature recognizes those strings
(`status_circles`) to draw its rounded-quad fallback. Without the parser in
core, they need a typed built-in form (for example the circles as
`mikui-vector` data, or a status variant), which keeps that fallback. The later
Icon change defines it; it changes no behaviour.

```rust
// Sketch, not compiled.
let source = std::fs::read_to_string("check.svg")?;
let document: mikui_vector::Document = mikui_svg::parse_svg(&source)?;
let icon = Icon::from_document(document, "Done");
```

The Icon API change is a later pull request.

### 10. How the moves are made

Today's code is not agnostic yet. Moving wgpu out of `mikui-graphics` is a
series of later pull requests under step 5 of the refactoring epic (#1166),
**one move per pull request**, each followed by the epic's comparisons and
measurements. This ADR changes no code.

## Consequences

- **Step 5 of #1166 changes.** There is no `mikui-primitives` crate to extract.
  Instead the wgpu code moves out of `mikui-graphics` into the backend crate.
  The epic is not edited here.
- Crate graph after the moves: `mikui-vector` (on `mikui-text`) is below
  `mikui-core`, `mikui-web`, `mikui-graphics` and `mikui-svg`; `mikui-wgpu`
  sits above `mikui-graphics`. `mikui-vector2d-wgpu`'s dependency on the SVG
  crate goes away, because gradient, paint and shape types move to
  `mikui-vector`.
- SVG is parsed once, in `mikui-svg`; Icon construction no longer validates by
  parsing, so validation moves to the helper or the caller.
- The application or platform now names the backend crate; `mikui-graphics`
  alone cannot draw. Examples and the public `mikui` crate must wire one.
- Costs: several renames and a dependency reshuffle over many pull requests,
  an `Affine2` merge, and a decision on `roxmltree`.
- Until the move is done, the `slug`-feature variants still name
  `mikui_vector2d_wgpu` types; the interim test of 5a fails on them, so the
  first pull request re-points them to the vector crate.

### Records this ADR does not edit

The pull request that adds this ADR lists them for the maintainer.

- ADR 0018, Consequences: plans `mikui-primitives` and a recreated `mikui-wgpu`
  built on `mikui-vector2d`. (Revised on 2026-12-22 to follow this ADR.)
- ADR 0007: its decision is `mikui-vector2d-wgpu` as a crate of its own;
  folding it reverses that.
- ADR 0019: names `mikui-vector2d-wgpu` and `mikui-vector2d-svg`; its exit for
  `roxmltree` is "none planned".
- The root README's crate table.
- ADRs 0004, 0006, 0009, 0012: `mkui-wgpu` meant today's `mikui-graphics`.

## Alternatives considered

**A separate `mikui-primitives` crate** (the original plan in ADR 0018 and
#1166). Rejected by the maintainer: the scene is the Graphics renderer's own
output, a module is enough, and the dependency rule is enforced by keeping wgpu
out of `mikui-graphics`.

**wgpu staying inside `mikui-graphics`, with backends as modules behind
features.** Rejected: the "no GPU type" constraint would then rest on review,
not on the compiler, and a PDF or PNG backend would pull in a GPU stack.

**Keeping `mikui-vector2d-wgpu` as its own crate** (ADR 0007's split).
Rejected: it exists only to serve the wgpu backend and its GPU half belongs
there; its CPU data types move to the scene module or `mikui-vector`.

**SVG parsing kept in the vector crate, or in core for the Icon.** Rejected:
core does no I/O and holds data models only, and keeping parsing in one crate
puts the one external XML dependency in one place.
