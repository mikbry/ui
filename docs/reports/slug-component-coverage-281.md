# WGPU component coverage for issue #281

The original tracker asked for rounded chrome beyond Button, Card and Dot,
coverage or an explicit fallback for every listed component, and byte-identical
no-Slug output within each migration's validation scope.

| Component | Slug coverage and reference |
| --- | --- |
| Badge | Fill and optional outline from [#777](https://github.com/mikbry/ui/pull/777). Ghost and Link have transparent chrome. The Badge matrix covers all six variants, both sizes and unsupported bounds. |
| ChipGroup | Each chip delegates fill, border and label to Button. The component test compares the entire primitive sequence with direct Button calls for selected and idle chips, plus the original hit regions. |
| CounterChip | The count pill and inline tooltip bubble use rounded paths from [#740](https://github.com/mikbry/ui/pull/740). The reference cases cover alpha, clipping, the icon and text. |
| Dialog | Dialog and titled Dialog use Panel after the full-viewport square scrim. The Panel matrix checks scrim, shadow, surface and title order. |
| InfoList | The list uses compact Panel chrome. The delegation test covers both themes, integer and fractional origins, the exact shadow and surface prefix, and the following title and body rows. |
| Panel | Ordinary and titled panels reuse [#819](https://github.com/mikbry/ui/pull/819). Solid glass now delegates to the same painter and joins the independent legacy primitive, vertex and frame matrix. |
| ProgressBar | Track, inset border and fill are covered by [#794](https://github.com/mikbry/ui/pull/794), including empty, tight, and full progress. |
| ScrollArea | The container uses Card, and ScrollArea delegates its track and thumb to Scrollbar. The delegation test compares complete scenes for the theme's transparent track and a visible track at a nonzero offset. The walker suite covers the container, content clip and focus. |
| Scrollbar | Pill track and thumb independently select a path under [#803](https://github.com/mikbry/ui/pull/803). The default transparent track and unsupported bounds keep the authored Quad. |
| SegmentedSelect | Track and selected segment from [#788](https://github.com/mikbry/ui/pull/788). The matrix covers single-option and tight geometry, including a highlight consumed by its inset. Tabs use their own paint policy. |
| Slider | Track, fill and thumb landed in [#993](https://github.com/mikbry/ui/pull/993). Its registered-renderer tests cover default, disabled, pressed and host-focused states, plus exact legacy frames for square and subpixel fills. |
| Swatch | Rounded fill and inset border from [#728](https://github.com/mikbry/ui/pull/728), with transparency, clipping and opacity cases. |
| TextField | Base chrome follows [#860](https://github.com/mikbry/ui/pull/860). The reference matrix includes active clip, transform, selection and layer scopes that require the Quad path. |
| Toast | Row surface and inset border follow [#860](https://github.com/mikbry/ui/pull/860). The row shadow is analytic, the controls are text, and history uses titled Panel. The reference covers variants, minimized rows, placement and shadow order. |
| Toggle | The thumb landed in [#715](https://github.com/mikbry/ui/pull/715). The track now uses the combined fill-and-border path at eligible whole-pixel bounds. Tests cover both states and themes, translucent paint, thumb order, and exact fallback for fractional and invisible tracks. |
| Tooltip | The bubble uses rounded fill and inset border from [#758](https://github.com/mikbry/ui/pull/758). The reference sweeps clamped radii, alpha and label order. |

## Primitive fallbacks

- Panel and Toggle retain authored Quads for fractional bounds, nonpositive
  sizes, unsupported paint, and fully transparent chrome. The whole-pixel
  guard uses the existing Panel policy, which observed different Metal and
  Lavapipe coverage for the same fractional edge. The Quad keeps authored coordinates.
  TextField and Toast also retain their existing alpha, inset-width and active
  scope restrictions from #860.
- Glass blur replaces pixels inside a tessellated silhouette using a sampled
  backdrop. A curve-coverage border has a different edge from that polygon.
  Both blur entry points preserve the backdrop and the Quad border in order,
  including the combined exterior-halo primitive. Solid glass uses no sampled
  backdrop and takes the ordinary Panel path.
- Panel, Dialog, InfoList and Toast retain their analytic Shadow. #481 replaced
  #279's stacked VectorPath approximation with a continuous signed-distance
  falloff. The scene tests inspect the authored shadow and the existing GPU
  cases remove it as a negative control.
- The Dialog scrim and the TextField caret and IME underline are square. The
  TextField's oversized selection Quad relies on its snapped selection scissor
  to define the painted box. The independent TextField oracle compares these
  primitives in both configurations.
- TextField's outset focus halo and ScrollArea's inset halo are separate
  shared focus painters. Their alpha and exact boundaries matter at
  fractional positions and against ancestor clips, where the base chrome
  qualification does not establish equivalent coverage. The walker tests
  exercise focus fade, invalid color, transparent paint and nested clips.

## Acceptance

- Rounded chrome uses Slug beyond Button, Card and Dot. The existing ports
  plus the newly qualified Toggle track and solid glass surface cover this.
- The inventory covers every original component. The three delegated
  components compare their output directly against their painters.
- The legacy oracles compare complete no-Slug scenes, with exact tessellated
  vertices and RGBA where the reference includes those checks. Solid glass
  joins the existing Panel matrix against independently authored Shadow and
  Quad primitives. Toggle asserts legacy scene equality and its offscreen case
  requires full RGBA equality in the bitmap lane, plus exact fractional-track
  fallback against the same thumb in the Slug lane.

The real-device checks reuse the Toggle and Panel component suites and the
registered Slider and rounded component suites from #993. On a Metal host,
set `MIKUI_TOGGLE_GPU_BACKEND=metal` and `MIKUI_PANEL_GPU_BACKEND=metal`.
Run each command with both `--features gpu-tests` and
`--no-default-features --features gpu-tests`.

```sh
cargo test --locked -p mikui-wgpu --features gpu-tests --lib components::toggle::chrome_tests
cargo test --locked -p mikui-wgpu --features gpu-tests --lib components::panel::chrome_tests
cargo test --locked -p mikui-wgpu --features gpu-tests --lib app::slider_chrome_tests
cargo test --locked -p mikui-wgpu --features gpu-tests --test rounded_component_chrome_gpu
```

## Local validation

Locked all-target workspace testing separated the three backend-pinned
showcases and ran the Python bindings as a separate macOS leg. WGPU unit tests
passed in both configurations (1,392 Slug and 1,313 bitmap, with three
existing ignored tests per lane). The only failing workspace and standalone
bitmap test targets were the WGPU `macos_embedded_titlebar` and
`macos_vibrancy` probes. AppKit reported
`Connection Invalid error for service com.apple.hiservices-xpcservice` after
the `_LSModifyNotification` failure. Both probes timed out after 15 seconds
(exit 124). The AppKit input and accessibility probes passed.

The locked workspace release build, doctests, strict Clippy and strict rustdoc
passed. The bitmap WGPU Clippy leg passed. Bitmap WGPU rustdoc reported the
existing broken link to the Slug-only `WgpuApp::set_slug_font_id` at
`crates/wgpu/src/app.rs:1393`. Cargo also reported unused dependency warnings
in the existing manifests.

Console, web and native showcase all-target tests, strict Clippy, strict
rustdoc and release builds passed separately. The native showcase also passed
those four checks in bitmap mode. The Python bindings passed their separate
all-target, strict Clippy and release gates.

The wasm32 builds passed for WGPU with and without Slug, the WebGPU renderer,
Web Showcase and shadcn WebGPU canvas. Strict wasm32 Clippy passed for bitmap
WGPU and WebGPU with the rustup compiler and Clippy driver.

The component, Slider and rounded component Metal suites in both feature
lanes reached adapter initialization and reported
`AdapterUnavailable` with `metal found no adapters`. A host rerun could not
start because the approval request failed. Docker could not connect to its
daemon socket for the Lavapipe lane, and approval for access also failed.
The new offscreen frame comparisons therefore still need a real adapter run.
