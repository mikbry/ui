# #302: bounded mixed-direction retained measurement and paint after #812

Base `0090bae3` (#812), retaining #804's guarded Latin seam. #302 remains
open: this is an explicit single-paragraph root-scene bridge, not a default
`TextSystem` provider or widget integration.

`mikui-text/opentype-shaping` exposes `layout_bidi_line`. It consumes the
existing `plan_bidi_text` result once, preserving its exact source, logical
UTF-8 clusters, paragraph/run directions, resolved levels and visual order in
an immutable `BidiLayout`. `source_ranges()` maps each logical byte range to
its full original scalar range; retained glyphs carry that scalar **start**,
including multi-scalar ligatures and marks. Glyph ordinals never become source
indices. Invisible controls retain ranges without emitting glyphs. Neither
cluster endpoints nor these ranges are editing or wrapping boundaries.

The conversion emits one retained `LayoutRun` in physical left-to-right paint
order. It preserves HarfRust's glyph order inside each cluster, copies advances
and x offsets, and converts y-down to the existing y-up offset convention once.
`TextLayout::from_runs` measures these exact glyphs; offsets affect ink only.
Explicit candidates select one face for the complete original input, overriding
`LayoutSpec.font_id`. Failed shaping/outline candidates contribute no glyphs
or metrics. The selected face supplies the shared Latin bridge's verified-space
metric template and baseline/leading policy. Registry fallback chains/revisions
and default providers are unchanged.

`mikui-wgpu::bidi_text::prepare_bidi_text`, under the existing forwarded gate,
binds the layout to an `Arc<CompositeTextSystem>`. It shares #804's actual Slug
extraction preflight and ink bounds, then returns `GuardedBidiText`. Its
`scene()` emits existing retained `PositionedText` primitives from the measured
runs, eliding only independently verified single U+0020 ink. Those spaces keep
their advances and logical ranges in measurement. No scalar reconstruction is
allowed for a failed shaped glyph. Callers must render with `bridge.system()`.

For an application that explicitly owns this root scene:

```rust,ignore
let bridge = mikui_wgpu::bidi_text::prepare_bidi_text(
    system, source, &spec, None, None, &[primary_face, arabic_face],
    mikui_text::shaping::opentype::bidi::ParagraphDirection::Auto,
)?;
let width = bridge.layout().measured().logical_width_px;
let scene = bridge.scene(origin, viewport, color)?;
// Submit `scene` using `bridge.system()` at DPR=1 and identity transform.
```

## Boundary and fallback

The [planner repertoire, source/control/bracket caps and refusal policy](302-bidi-shaped-line-planner.md)
are unchanged, including refusal of Arabic joining across independent control
buffers. Static faces, default shaping features, `und`, bounded Latin/Arabic,
and whole-input candidates remain the only shaping policy. No dependencies or
Cargo feature defaults change.

The bridge accepts one nonempty, unwrapped paragraph without CR/LF/U+2029.
Every supplied width, line limit, non-Start alignment, hint, generation,
variation or synthesis is refused using the Latin spec guards. Multiline,
empty and all-control requests are refused; all-space requests have measurable
advances but fail the drawing seam's finite-ink guard. NBSP/other inkless glyphs
remain refused by paint unless they meet the existing single-U+0020 rule.

Drawing is restricted to an isolated root scene, identity transform, DPR=1,
no clipping, no parent transform/opacity scopes, and enough viewport space for
actual outline ink plus the existing two-pixel reserve. Logical advance width
is not an ink clipping bound, especially for marks. Do not splice the scene
into another scene or measure through scalar `ShapedText`. Geometry or Slug
encoding failure rejects the entire request; it never exposes partial paint.

The bitmap-only WGPU lane deterministically returns `Renderer`. All refusals
leave the original source/spec and registry intact. Callers can explicitly
choose `system.layout(original_source, &LayoutSpec::default(), width)` to
degrade the whole string. This remains visible legacy bitmap output, including
placeholders for unsupported scalars, and is not a claim of correct Arabic or
Hebrew bitmap shaping. No per-script or per-mark repair is introduced.

Locale, line breaking, wrapping/reshaping, rich text, selection/carets,
provider installation, general widgets, Panel chrome, embedded opacity and
app-owned canvas parity remain outside this change.

## Evidence

The [existing licensed Amiri fixture and independent recipes](../../crates/text/tests/fixtures/amiri/README.md)
pin the font bytes, C++ HarfBuzz 11.2.1 and ICU 76.1. No expected glyph IDs,
positions or bidi permutations are generated from the bridge output.

`crates/text/tests/bidi_layout.rs` verifies all glyph IDs, original logical
UTF-8/scalar ranges, advances, offsets, actual pen/mark positions, selected-face
metrics and measured extents at 11, 23 and 47.5 px for `éffi (سَلَام) 12 z`
and `س(ب) 12 z`. The latter exercises mirrored brackets and mixed number/Latin
spans. All 33 pinned ICU source/base-direction cases traverse the retained
conversion, including neutral resolution, trailing spaces, isolates,
embeddings, overrides and invisible source identity. Whole-input Lato-to-Amiri
fallback and corruption of contextual Arabic glyph 1919 verify complete retries.
Legacy wrapping and bitmap output remain unchanged.

`crates/wgpu/tests/bidi_text_bridge.rs` verifies actual `place_slug_run`
origins against independently positioned zero-offset reference glyphs and
checks that every painted glyph equals its measured counterpart. GPU readbacks
compare the guarded retained and direct consumers to that reference for both
sources at 31.25 and 62.5 px (exact binary font scales). Offset
removal/reversal/doubling and wrong visual
ordering must change pixels; legacy scalar rendering must differ. Both text
feature lanes execute a visible whole-source bitmap degradation control.
The existing Latin bridge tests also run to protect the shared guards and
nonzero vertical mark offsets.

See the [exact validation ledger](302-bidi-retained-text-bridge-commands.md)
for executed backends, locked test/build/strict Clippy suites, Rust 1.87,
Wasm runtime checks and any exact baseline failures. This is bounded engineering
fixture evidence, not general Arabic coverage or a visual-language review.
