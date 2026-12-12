# Opt-in native plain-font preference — #204

This advances [#204](https://github.com/mikbry/ui/issues/204) after the reversible
DOM preference [#772](https://github.com/mikbry/ui/pull/772). Base:
`fe979a14d19db418cda4053effdc87ae8ee21f46`, measured 2026-12-12 on macOS arm64.
It supplies one explicit application-wide native font policy, with no default
font changes, dependency additions or automatic font discovery.

## Integration and ownership

[`WgpuApp::enable_plain_font`](../../../crates/wgpu/src/app_plain_font.rs)
captures the current registered regular/bold/medium choices, including absent
weights and the bitmap default. Supply an already registered plain face set
and a `FontPreference::default()` handle. Clone that handle into application
Button callbacks or settings, then call `select(FontMode::Plain)` or
`select(FontMode::Authored)`. The default handle requests Authored.

```rust,ignore
use mikui_wgpu::app::{FontFaces, FontMode, FontPreference};
let preference = FontPreference::default();
// First register both face sets on the app's retained text system and select
// its authored regular/bold/medium faces with the existing setters.
app.enable_plain_font(
    FontFaces { regular: body, bold: Some(body_bold), medium: Some(body_medium) },
    preference.clone(),
)?;
// Capture preference.clone() in a real Button::on_press callback:
preference.select(FontMode::Plain);
// Later, without remounting:
preference.select(FontMode::Authored);
```

Configure once, on a declarative app, after installing its text system and
authored faces. Keep those low-level choices/system unchanged thereafter;
this intentionally small policy does not arbitrate concurrent direct font
setters or text-system replacement. Raw Scene-only apps reject installation.
The handle belongs to the owner thread; it neither persists across process
restart nor wakes an idle event loop by itself. A Button callback already runs
inside an event; an external producer must wake the owner as documented by
`request_redraw`. Embedded hosts still own their renderer font synchronization
and frame submission through the existing interfaces.

The next `update_frame`, rebuild, owned `about_to_wait` tick or redraw consumes
a changed request. The policy reuses all three existing weight-aware font
setters to clear `WalkCache`, marks the retained tree dirty and schedules a
redraw. When an owned renderer already exists, it receives the corresponding
existing `Renderer::set_slug_font{,_bold,_medium}` calls too. Previously the
low-level app setters only transferred paint choices at renderer construction;
the new policy synchronizes live selection without reconstructing the window.
Both directions preserve runtime nodes, handlers and current keyboard focus.
Selecting an already applied mode leaves a clean tree idle.

This is an app-wide choice over the current renderer font slots, not a new
per-leaf font-role system. Use it for an owned app whose display typography is
eligible for replacement. Fixed clipping/height assumptions and separately
owned custom geometry remain the application's responsibility.

## Demo and two text paths

[`plain_font`](../../../crates/wgpu/examples/plain_font.rs) has real toolkit
Buttons for explicit selection and restoration, a disabled action, ordinary
Text and rich positioned Text. Tab + Space/Enter and pointer activation use
the existing app input machinery. The shared
[fixture](../../../crates/wgpu/examples/plain_font/fixture.rs) registers the
existing licensed Abel display face and Lato Regular/Bold/Medium body fixtures
only inside this opt-in example/test. All three authored slots point to Abel;
Plain selects the three distinct body faces. No fonts are bundled into library
code. Shadcn parity, native-showcase and HUD defaults are unchanged;
`examples/host-embed-wgpu/src/main.rs` is untouched while #203 remains active.

```sh
cargo run -p mikui-wgpu --example plain_font --locked
cargo run -p mikui-wgpu --example plain_font --locked -- --scale=2
cargo test -p mikui-wgpu --locked --lib app::plain_font::tests -- --nocapture
```

The CPU integration proof uses the same fixture, at physical size 640×960,
OS scale 1, and the established `set_ui_scale(1.0)` / `set_ui_scale(2.0)` path.
The paragraph container is 272 logical pixels wide; the smaller logical
viewport at 2× still contains all controls. The measured Text rect includes
the existing layout tolerance (272.05px). Each scale has the same logical
font metrics, so the 2× physical dimensions double as expected.

| UI scale | Ordinary paragraph lines, authored → plain | Height, logical px | First action top, logical px | First action top, physical px |
| --- | --- | --- | --- | --- |
| 1 | 4 → 5 | 80 → 100 | 172 → 212 | 172 → 212 |
| 2 | 4 → 5 | 80 → 100 | 172 → 212 | 344 → 424 |

The rich positioned paragraph also changes its wrapped height, accounting for
the action's total 40px movement in this keyboard-focused route. At each scale
the proof checks:

- Ordinary `Primitive::Text` with regular, bold and medium styles expands to
  visible Slug glyphs using the selected slots. Whitespace-only bitmap
  fallback is allowed; visible ASCII does not silently degrade to bitmap.
- Rich `Primitive::PositionedText` carries resolved regular/bold SFNT identity
  into paint, plus the missing-glyph bitmap run. It is not re-laid out by the
  renderer under a different primary font.
- A real Button's Space release selects Plain. The focused complete NodeId,
  retained targets and handlers survive. Reversal through the settings handle
  preserves focus and restores the exact authored Scene, all three choices
  and hit rectangles, catching stale cached subtree geometry.
- Press/release dispatch at fresh physical centers reaches selection and
  restoration Buttons after reflow. Focus-ring hit extensions can share a
  NodeId, so the test identifies controls by focus order rather than assuming
  one hit entry per control. Bounds fit the logical viewport; Tab traverses
  the two actions and skips the disabled action.
- The owned event-loop tick consumes an external selection, dirties layout
  once and leaves repeated identical selection idle. A separate case restores
  an originally bitmap app exactly.

## Real Metal readback

The explicit, non-skipping readback test passed on **Apple M4 Max / Metal**.
It uses the existing `OffscreenRenderer` and one persistent `EmbeddedRenderer`
with its glyph cache retained across all selections and both scales. The test
sets the existing regular/bold/medium renderer interfaces from the selected
app slots, submits actual GPU work, maps the target and compares RGBA bytes.
The owned-window policy's live synchronization uses the corresponding existing
`Renderer` setters; no new renderer interface is introduced.

Each text path is also rendered alone, so changed button chrome or the other
text path cannot satisfy the pixel-change assertion:

| UI scale | Ordinary Text, changed pixels | Positioned Text, changed pixels |
| --- | --- | --- |
| 1 | 13,127 | 3,102 |
| 2 | 42,028 | 9,787 |

The complete restored image is byte-identical to the original at each scale,
with the same warm renderer/cache. A bitmap-only app visibly paints through
the same GPU harness; attempting to configure the bitmap ID as a plain SFNT
face fails and leaves its readback bytes unchanged. The crab's visible boxed
placeholder remains present in the mixed positioned text.

Retained idle-focus readbacks: [authored 1×](1-authored.png),
[plain 1×](1-plain.png), [authored 2×](2-authored.png),
[plain 2×](2-plain.png). The table above measures the keyboard-focused CPU
integration route; these independent GPU captures start without keyboard
focus. They are offscreen GPU output, not owned-window screenshots or a
physical keyboard/VoiceOver session. Focus and scaled pointer dispatch are
executed through the real app's input helpers in the CPU integration test.

```sh
cargo test -p mikui-wgpu --locked --features offscreen --lib \
  app::plain_font::tests::metal_readback_changes_both_text_lanes_and_restores_pixels \
  -- --ignored --nocapture
```

The Metal test is explicitly ignored in ordinary test runs so a displayless
or non-Metal host is not silently required to provide this adapter. Running
it explicitly fails on adapter/readback errors. Set
`MIKUI_PLAIN_FONT_CAPTURE_DIR` to an absolute directory to retain PNGs.
The test adds no font/image/rendering dependency.

## Unsupported fonts and fallback boundaries

The configuration validates every supplied ID (and captured authored SFNT
ID) through the existing `TextSystem::sfnt_face` interface before installing
anything. Missing/unregistered and bitmap-only IDs fail with an initialization
error; no partial weight change or dirty/redraw side effect occurs. A
bitmap-only text system cannot accept a registered SFNT preference. No
silent substitution is advertised for an unavailable requested plain face.

A valid SFNT face with an unmapped scalar retains the existing composite
fallback policy. The fixture's crab scalar is unmapped in both selected
families and remains exactly one bitmap placeholder run with its original
`fallback_char`, alongside visible SFNT glyphs. The preference neither adds
an OS fallback search nor changes ordered registered fallback chains.
Existing extraction failures likewise keep the renderer's bitmap degradation.

Absent bold/medium slots preserve existing behavior: ordinary component text
uses the regular face; rich inline strong/emphasis may resolve an available
same-family registered variant. The separate omitted-weight test confirms
that behavior and exact bitmap restoration. Supplying explicit weight faces,
as the main demo does, makes the desired choices unambiguous. There is no
new synthesis, shaping or script-coverage guarantee.

With `--no-default-features`, the native preference API and SFNT demo are
unavailable because `slug` is disabled. The demo prints that capability
boundary, and the existing bitmap renderer/fonts remain unchanged.

## Validation and scope

All **51 distinct commands passed**. Exact commands/results are recorded in
[`validation.json`](validation.json), focused output in
[`measurements.json`](measurements.json), and input hashes in
[`source-sha256.json`](source-sha256.json); logs and
optional readback captures live under `target/native-plain-font-validation`.
The isolated Cargo target uses two build jobs, no incremental compilation and
no dev/test debug information. No shared cache, private ref, commit, push or
public state write is needed.

- Locked full workspace tests (including doctests), build, strict all-target
  Clippy, formatting and strict no-dependency rustdoc passed. Aggregate
  commands exclude console/web/native showcases to avoid backend feature
  unification and exclude Python to match the macOS scope. Each showcase and
  default Python test/build/strict Clippy passed separately.
- Separate feature suites passed for core/runtime/text/web/console/vector
  crates, C console/web, bridge no-backend/console/web/WGPU bitmap/WGPU Slug,
  WGPU bitmap and native-showcase bitmap. WGPU bitmap build and strict
  all-target Clippy also passed. The Python interpreter-linked suite ran;
  its macOS-excluded parity case remains platform-excluded.
- WGPU all-features tests compiled with `--no-run`; Vulkan/Lavapipe GPU
  execution is not claimed. The ignored Metal test was separately executed,
  including the bitmap-only readback. The opt-in demo built, and its
  no-default-feature executable printed the unsupported-feature boundary.
- Wasm DOM/WebGPU library builds and strict Clippy passed, including strict
  web all-target lint, web-showcase builds/lint and the recipe's library lint.
  This native slice does not rerun browser DOM interaction suites.
- Final-source workspace test/build/strict Clippy and formatting were replayed
  after strengthening the readback tests, along with all-features compilation,
  focused integration/Metal tests and demo build/capability execution.

Cargo reports the existing unused `ratatui` workspace dependency warning.
The host linker also prints denied `xcrun` cache-path diagnostics, while its
commands complete successfully. These did not require a source lint allowance.
No Windows/Linux GPU, MSRV or physical assistive-technology execution is claimed.

Native accessibility attachment and assistive-technology execution remain in
[#605](https://github.com/mikbry/ui/issues/605). No screen-reader navigation or
announcement claim follows from font, focus or rendering tests. DOM #772's
storage/CSS policy remains independent. #204 is still open; this slice does
not establish all P0 screens, high-contrast acceptance or native AT attachment.
