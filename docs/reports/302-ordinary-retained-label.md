# #302: bounded ordinary retained WGPU Label/Text after #823

The explicit `mikui_wgpu::retained_label::walk_root_label` entry accepts an
ordinary noneditable `Label` or plain `Text` directly under the synthetic root.
It preserves #823's isolated root, identity transform, DPR=1, no-hinting and
no-clip drawing contract. Ordinary walks and default widgets are unchanged.
There is no AppKit ingress, editable text, Panel or provider installation change.

The later native host entry is documented in [Retained WGPU text in nested Views](302-retained-view-label.md).

## Measurement and paint

The root must have its default resolved style and exactly one plain Text leaf.
Both root and leaf must have identity transforms (including opacity). Admitted
leaf style fields are text size, `leading-none`, foreground and padding.
Every other resolved field, including unknown/responsive classes, geometry,
font weight, tracking, border and state overrides, selects complete fallback.
Nested containers, siblings, rich text and editable nodes also select fallback.

The entry uses #823's existing whole-source candidates, repertoire, bidi planner,
source maps, outline preflight and verified-space policy without modification.
The ordinary Text variant/classes supply font size and leading. The private
per-walk preparation supplies the immutable measured run to the normal leaf
measurement and its paint counterpart to `render_text`; neither path reshapes
or reconstructs scalars. Paint elides only independently verified U+0020 ink,
retaining its advance and mapping in measurement. Like the ordinary WGPU Text
measurer, a bounded leaf reports its offered box width, while intrinsic width
and block height come from the prepared run.

After normal layout, the entry requires the complete logical line to fit the
actual available content width, excluding layout's 0.05px legacy recovery slack.
It then checks actual outline ink at the final padded origin against #823's
two-pixel viewport reserve. Finally, the **entire** ordinary paint scene must
equal the guarded isolated root scene, including runs, origin, color and absence
of extra primitives or scopes. This requires no relaxation or repair of shared
primitive isolation. An unsupported request reruns the original ordinary walk,
returning both its original measurement/snapshot and paint, with `shaped=None`.
No partial shaped result escapes. Bitmap-only builds always take this fallback.

The text system in `WalkOptions` must be the same concrete object held by the
supplied `Arc<CompositeTextSystem>`. Data-address comparison deliberately ignores
trait-object vtables, which Rust may duplicate across codegen units. A separate
instance with identical FontIds still refuses. Registry selection/revisions and
source nodes are never mutated.

```rust,ignore
let output = mikui_wgpu::retained_label::walk_root_label(
    app.tree(), &registry, &options, system.clone(), &[latin_face, arabic_face],
    ParagraphDirection::Auto, RootLabelScope::default(),
)?;
// The host must actually use the declared scope: isolated root, identity,
// DPR=1, no hinting or clipping, with the same system. Never splice the scene.
let scene = output.walk.scene;
// output.snapshot.layout feeds the existing source-based accessibility tree.
```

This is an opt-in root projection, not general widget/embedded scene support.
Non-Start alignment, wrapping, unsupported fonts/scripts/controls/ink, clipping,
hinting or nondefault scopes keep the entire original legacy result. Legacy
bitmap degradation remains visible but does not claim Arabic shaping.

## Failure fixed and independent evidence

The preserved attempt's two ordinary-label positives initially refused at the
text-system identity guard: full trait-object pointer equality included the
vtable. Comparing concrete data addresses restores the intended instance check
without weakening registry identity. The next assertion exposed a fixture error:
14px ordinary Text uses 21px leading, not the input field's 20px. The test oracle
now reads raw pinned SFNT metrics with the correct existing ordinary leading;
production typography policy is unchanged.

Lavapipe additionally exposed three RGBA bytes differing by one in the original
ordinary-size reference. Summing integer font-unit advances/offsets before
scaling reassociated floating-point arithmetic relative to retained placement.
The ordinary reference now accumulates independently pinned scaled advances in
`f32`, adds the box origin/pen/offset in the retained contract's order, and emits
absolute zero-offset reference glyphs. CPU tests require exact final origins;
the existing raw font-unit geometry assertions remain. Neither expected IDs nor
positions come from bridge output. Both GPU backends retain byte-exact RGBA
assertions; no tolerance, renderer change or scope relaxation was introduced.

`crates/wgpu/tests/bidi_text_bridge.rs` verifies:

- Ordinary `Label` (including `for_id`) and `TextVariant::Label` at 14/24/36px
  share all measured/painted nonspace glyphs, source identity and accessible
  node ID/bounds. Every ID, cluster, advance and offset matches the existing
  independent C++ HarfBuzz fixtures; baseline uses raw SFNT table metrics.
- Plain Body Text exercises Latin ligatures, invisible bidi isolates,
  separate padding axes, leading and foreground. Original byte/scalar ranges
  stay contiguous and complete, including controls that emit no glyphs.
- Unsupported styles, fonts, sources, topology, root/child transforms/opacity,
  DPR, hinting, any clip, insufficient geometry and a different text-system
  instance return the exact complete ordinary walk/snapshot. A dedicated
  sub-0.05px overflow check prevents accepting legacy width recovery slack.
- Actual ordinary-label GPU readbacks match independently positioned zero-offset
  reference glyphs byte for byte for both mixed/mirrored sources at three normal
  sizes: six positive comparisons per backend. Removing/reversing/doubling mark
  offsets changes pixels. Existing retained/direct mixed-reference and Latin
  bridge tests also execute, with visible whole-source bitmap controls in both
  feature lanes.

The original licensed Amiri fixture and HarfBuzz/ICU provenance remain in
[the fixture README](../../crates/text/tests/fixtures/amiri/README.md).
No oracle or font bytes change. This is bounded fixture evidence, not general
Arabic, browser GPU or live accessibility-host coverage.

[The Node/Wasm probe](302-retained-label-probe.py) executes actual ordinary
Label/Text entry, original source accessibility, independently pinned mixed
advance/mark values, control mapping and complete fallback in both feature lanes.
It processes real wasm-bindgen Node bindings without stubbing imports.

See the [validation ledger](302-ordinary-retained-label-commands.md) for final
Metal/Lavapipe adapters, locked workspace and separated suites, strict Clippy,
Rust 1.87, Wasm, and any exact optional baseline diagnostics.
