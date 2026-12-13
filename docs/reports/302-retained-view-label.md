# Retained WGPU text inside one View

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

To opt in every eligible child of the same View, call
`app.set_retained_view_labels(Some(RetainedViewLabels { system, candidates,
direction, scope }))`. This replaces any previous selection.
`app.shaped_view_labels()` returns the successfully shaped nodes in View child
order. Each entry holds the measurement and source map for that node's own
original string. The singular accessor returns an entry when exactly one label
shaped in the committed scene.

The synthetic root contains exactly one ordinary View with an identity
transform. Its children are plain, identity-transform Text leaves, including
Label. The View admits padding, foreground, gap, and column layout. Leaves
admit normal Text size and leading, foreground, and padding. The supported
host target is a native host-owned surface at effective DPR 1 with no hinting,
clip, external transform, or opacity. Draw the complete scene on the reported
target with the app's exact text-system instance.

The selected leaf uses the positioned run's intrinsic width and block height
in layout and paints that same run at its settled padded origin. Siblings use
their ordinary measurement and paint. The leaf must fit in one unwrapped line
at its allocated content width, and actual outline ink must fit the viewport
with a two-pixel reserve. In the multiple-label mode, a plain child with
unsupported input, failed font preparation, or insufficient room uses
ordinary measurement and paint. The walk checks the remaining shaped children
at their settled positions after fallback layout. Each fallback child is absent
from the source map. Rich text, editing, scroll containers, wider nesting,
unsupported styles, and bitmap-only builds use the host's complete ordinary
walk.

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
paint. Candidate exhaustion runs the ordinary host projection, leaving its
legacy bitmap provider available.

The retained host tests use the pinned Amiri/HarfBuzz mixed-direction fixture.
They compare the run's glyph IDs, advances, mark offsets, and original ranges
with the independent oracle, compare sibling geometry and paint with an
ordinary frame, and exercise exact fallback after changes to the host scope.
The offscreen GPU test compares the full scene to an independently positioned
reference and checks that the sibling's pixels match the ordinary frame.
