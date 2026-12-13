# Retained WGPU text in nested Views

A native host can opt a single noneditable Label or plain Text into
mixed-direction shaping using `WgpuApp::set_retained_view_label`. Enable
`mikui-wgpu/opentype-shaping` and the default `slug` feature, install an
`Arc<CompositeTextSystem>` with registered SFNT faces on the app, and report
the physical render target with `set_surface_size`.

```rust,ignore
app.set_surface_size(physical_width, physical_height, scale_factor);
app.set_retained_view_label(Some(RetainedViewLabel {
    node: label_id,
    system: system.clone(),
    candidates: vec![preferred_face, alternate_face],
    direction: ParagraphDirection::Auto,
    scope: RootLabelScope::default(),
}));
if app.update_frame() {
    // Render app.scene() as the complete scene using app.text_system().
    // Inspect app.shaped_view_label() for the selected node and its source map.
}
```

`update_owner_frame` also returns the layout snapshot for the same committed
scene. The accessibility projection continues to use the node's original
source and the retained layout bounds. Pass `None` to queue a return to
ordinary measurement and paint.

To opt in every eligible descendant of the outer View, call
`app.set_retained_view_labels(Some(RetainedViewLabels { system, candidates,
direction, scope }))`. This replaces any previous selection.
`app.shaped_view_labels()` returns the successfully shaped nodes in depth-first
paint order. Each entry holds the measurement and source map for that node's own
original string. The singular accessor returns an entry when exactly one label
shaped in the committed scene.

The synthetic root contains exactly one ordinary View. It can contain
transparent nested Views and plain Text leaves, including Label. Each View
admits padding, foreground, gap, and column layout. Leaves admit normal Text
size and leading, foreground, and padding. All nodes in the tree use identity
transforms. The supported target is a native host-owned surface at effective
DPR 1 with no hinting, clip, external transform, or opacity. Draw the complete
scene on the reported target with the app's exact text-system instance.

A shaped leaf's positioned run supplies its intrinsic width and block height
for layout and paints at the leaf's settled padded origin. Each leaf must fit
in one unwrapped line, with actual outline ink inside the viewport and a
two-pixel reserve. A leaf with unsupported input, failed font preparation, or
insufficient room uses ordinary measurement and paint. Each fallback leaf is
absent from the source map. The height of each nested View reflects its
children's final heights, including wrapped fallback leaves, so later
siblings are checked at their settled positions. Rich text, editing,
scroll containers, row layout, unsupported styles, and bitmap-only builds
use the host's complete ordinary walk.

## Scripts, source clusters, and faces

The supported repertoire is the existing bounded Latin and Arabic planner.
It resolves a single line in Auto, LTR, or RTL paragraph direction, with
script-specific ligatures, combining marks, and Arabic contextual forms.
The planner documents exact code points and refusals.
[Mixed-direction planner contract](302-bidi-shaped-line-planner.md)

Source ranges are half-open UTF-8 byte and Unicode scalar ranges in logical
order over the original string. Positioned glyphs are in visual order and
carry the original scalar start of their cluster. A merged ligature or mark
sequence retains the full source range, and directional controls retain ranges
even when they emit no glyph. These ranges describe noneditable text.

Candidates are tried in order. One registered static SFNT face must shape
and outline the entire line. A candidate failure discards that candidate's
entire result before the next is tried. Verified empty outlines for U+0020
spaces keep their measured advances and source ranges while contributing no
paint. Candidate exhaustion and entirely inkless lines use the ordinary host
projection, leaving its legacy bitmap provider available.

## Issue #302 acceptance

- **Measurement and paint.** The opt-in OpenType adapter shapes against the
  registered faces in `CompositeTextSystem`. Its positioned runs drive both
  production WGPU layout and paint. The retained result exposes paragraph
  direction and logical source clusters. The production walk checks paint
  against the final padded layout origin before publishing the frame.
- **Fixtures.** The pinned Amiri/HarfBuzz mixed-direction fixtures cover an
  `ffi` ligature, Arabic combining marks, and both paragraph directions.
  Retained tests compare glyph IDs, advances, mark offsets, and source ranges
  with the oracle. The nested offscreen test compares the full scene to an
  independently positioned reference and includes a sibling using the
  ordinary provider.
- **Font behavior.** The tests exercise whole-line candidate retry,
  advancing spaces omitted from paint, and ordinary fallback for unsupported
  content, bounds, and tree styles. The bitmap-only gate compares the
  complete ordinary scene and its pixels.
- **Documented scope.** The supported contract is bounded single-line Latin
  and Arabic in the explicit WGPU APIs. Default `TextSystem` calls continue
  through their ordinary providers. Editing, shaped wrapping, additional
  scripts, and other renderer integrations are outside this contract.
