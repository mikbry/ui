# wgpu screenshot capture (#354)

An automated, headless screenshot pipeline for `mikui-wgpu`: drives
`examples/showcase-common`'s gallery sections through #106's offscreen
Lavapipe/Metal/DX12 harness instead of a real window, reads the result back,
and encodes it to PNG. This closes ADR 0006's deferred "Visual regression /
screenshot diff infrastructure" gap and replaces
`examples/component-gallery`'s README section that told operators to
screenshot the window by hand with OS tools (`screencapture`/
`gnome-screenshot`).

For the four components that have a real shadcn/ui equivalent — Button,
Card, Input, Scroll Area — this also compares the captured native screenshot
against the *same* pinned shadcn/ui reference commit
`examples/shadcn-parity` uses. Unlike that fixture, this is **not** a
pixel-diff gate: `mikui-wgpu` is a GPU-rasterized native renderer, shadcn/ui
is browser DOM/CSS — a different rendering stack entirely, so the two were
never going to be byte-identical. The comparison below is a side-by-side
visual/behavioral review with a documented differences table, the same
shape `examples/shadcn-parity`'s own README already uses for Button/Card.

Image has no shadcn/ui equivalent — it gets a self-contained golden
screenshot only, primarily exercising this capture pipeline's own
`Primitive::Image` pass rather than producing a comparison.

## Pinned reference

Same commit, style, and base color `examples/shadcn-parity` pins, so both
fixtures stay comparable with each other as shadcn/ui's registry changes:

- Commit: `shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`
- Style: `new-york-v4`, base color: `neutral`
- `Button`: `apps/v4/registry/new-york-v4/ui/button.tsx`
- `Card`: `apps/v4/registry/new-york-v4/ui/card.tsx`
- `Input`: `apps/v4/registry/new-york-v4/ui/input.tsx`
- `Scroll Area`: `apps/v4/registry/new-york-v4/ui/scroll-area.tsx`

Every Tailwind class string and `data-slot` attribute quoted in the table
below is reproduced verbatim from that commit — fetched directly for this
comparison, not written from memory of what shadcn/ui "usually" looks like.

## Build and run

```sh
cargo run -p wgpu-screenshot --release --features offscreen
```

Needs the `offscreen` feature (off by default — see `Cargo.toml`'s own doc
comment on why: unlike `slug`, it needs a real GPU adapter at *run* time,
with no silent skip) and whatever GPU backend the local machine actually
has — `OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, …)` picks
Metal on macOS, Vulkan/Lavapipe in CI, DX12 on Windows. This is a
deliberate difference from the library's own `gpu-tests` acceptance suite,
which pins Vulkan+CPU specifically for cross-machine determinism (see
`crates/wgpu/src/render/offscreen.rs`'s module docs) — a screenshot tool
should run wherever a developer is sitting, not only on the CI runner.

`--no-default-features --features offscreen` is the bitmap-fallback opt-out
(no Lato/Slug font — see #568, which swapped this capture's embedded Slug
face from Abel to Lato), mirroring `examples/component-gallery`'s own
`wgpu`/`slug` feature split.

Writes five PNGs plus `manifest.json` into `screenshots/`:

- `component-gallery-{button,card,input,scroll-area,image}.png`

Each capture builds an isolated `mikui_core::components::Mikui` tree holding
just that one gallery section (not the whole scrollable page — see
`src/main.rs`'s `capture_section`), at a fixed, documented canvas size
chosen to comfortably fit that section's content with no clipping and no
scrolling. `manifest.json` records each PNG's adapter/backend/device type
(mirroring `examples/shadcn-parity/screenshots/manifest.json`'s own shape)
— goldens here are adapter-specific the same way shadcn-parity's are
Chrome-version-specific: a different machine or backend can shift
anti-aliasing, and the manifest is what tells "different adapter, expected
drift" from "same adapter, something actually regressed." The committed
PNGs in `screenshots/` were captured on Metal (Apple Silicon); re-running on
Lavapipe (CI) or DX12 is expected to shift anti-aliasing slightly.

## Host-side contract test

`crates/wgpu/src/render/capture.rs`'s own `#[cfg(all(test, feature =
"gpu-tests"))]` GPU acceptance test asserts `capture_scene_rgba` against a
hand-built `Scene` (a pure-red `Quad`, a pure-blue decoded-bytes `Image`,
and the background clear color) directly on #106's harness — no window, as
part of the dedicated `gpu-offscreen` CI job. `examples/showcase-common`'s
own `#[cfg(test)]` module separately asserts each gallery section's shape
(variant counts, disabled/invalid states, overflowing row count) against a
backend-free `AppTree`, as part of `cargo test --workspace`.

## Comparison: native wgpu vs. shadcn/ui (pinned)

| Check | `mikui-wgpu` (native) | shadcn/ui (pinned) |
|---|---|---|
| Rendering stack | GPU-rasterized triangles/text via `mikui-wgpu`'s own pipeline — no DOM, no CSS, no browser. | Browser DOM + Tailwind-generated CSS. |
| Button corner radius | `8px` (`SpacingTokens::radius_card`, shared with Card — `crates/wgpu/src/theme.rs`). | `rounded-md` = `6px` (plain Tailwind scale, not the `--radius` token system Card's `rounded-xl` uses). |
| Card corner radius | `8px` (`radius_card`). | `rounded-xl`, mapped to `--radius-xl: calc(var(--radius) * 1.4)` = `14px` (same gap `examples/shadcn-parity`'s own table already notes for the web comparison). |
| Button variant → style mapping | `ButtonVariant::{Primary,Secondary,Destructive,Outline,Ghost,Link}` → `ButtonStyle` (fill/text/border per variant, `crates/wgpu/src/theme.rs`). | `cva` class map: `default`/`secondary`/`destructive`/`outline`/`ghost`/`link`, plus a `size` axis (`default`/`xs`/`sm`/`lg`/`icon*`) this gallery doesn't exercise. |
| Disabled semantics | `ButtonProps::disabled` dims fill/text in `ButtonStyle::resolve` and the button no longer fires `on_press`; no native "disabled" concept to rely on (no DOM). | Native `disabled` attribute, `disabled:opacity-50 disabled:pointer-events-none`. |
| Card DOM/node structure | One `NodeKind::Card` plus whatever children are pushed into it directly — no dedicated header/footer sub-component, same flat shape `examples/shadcn-parity`'s README already flags as mikui-web's own known gap (#276). | `data-slot="card"` plus distinct `card-header`/`card-title`/`card-description`/`card-content`/`card-footer` slot elements. |
| Input corner radius / border | `TextFieldStyle` border + `corner_radius` (resolved per theme, `crates/wgpu/src/theme.rs`); invalid state swaps the border to a destructive-red `Stroke`, always visible once `invalid(true)` is set. | `rounded-md border border-input`; `aria-invalid:border-destructive aria-invalid:ring-destructive/20` — a ring, not a solid border swap, and only while `aria-invalid` is set. |
| Input disabled semantics | `TextFieldProps::disabled` dims the field and the caret/selection input routing no longer arms (no native `disabled` concept). | Native `disabled` attribute, `disabled:opacity-50 disabled:cursor-not-allowed disabled:pointer-events-none`. |
| Scrollbar visibility | `render_scroll_area` (#328) always paints the track + thumb chrome, every frame, regardless of hover or active scrolling — there is no auto-hide state. | Radix `ScrollAreaScrollbar` fades in on hover/scroll and out otherwise (the default `ScrollArea` behavior); this capture's static screenshot necessarily shows the always-visible mikui chrome, not shadcn's resting (faded) state. |
| Scrollbar thumb sizing | Sized to the real content:viewport ratio via a fresh `ScrollState` built from the frame's own computed rects (`render_scroll_area`'s own doc comment). | CSS-driven thumb sizing via the Radix primitive's own internal ratio calculation — same intent, different mechanism. |
| Scroll interaction captured here | None — this is a static render of one scroll offset (`0.0`); wheel/drag/keyboard scrolling (#335/#348) is real on this backend but out of this issue's scope (see "Out of scope" below). | N/A — same limitation applies to any static screenshot of either side. |
| Theming mechanism | A single baked-in `WgpuTheme` (`crates/wgpu/src/theme.rs`'s default token set — `WgpuTheme::light()` as of #549) — no runtime light/dark toggle exercised by this pipeline. | `new-york-v4`/`neutral`'s light and dark CSS variable sets, toggled via a `.dark` class. |
| Button hover/press feedback (#366) | Every enabled button variant paints `ButtonStyle::active_fill`/`active_stroke`/`active_label` while hovered or pressed (`PointerState::armed` → `WalkOptions::armed_node` → `render_button`), unless a `hover:` class override is declared, which still wins. A static screenshot captures only the idle state — this capture pipeline has no live cursor to demonstrate the hover/press look. | `hover:bg-primary/90`-style Tailwind utility classes baked into each variant's `cva` definition; same idle-only limitation for a static screenshot. |

Record further intentional differences you notice here as you extend this
fixture — this table, not a follow-up issue, is the source of truth for
"the two sides disagree here on purpose" (same convention
`examples/shadcn-parity`'s own README already established).

## Native screenshot of the shadcn-parity fixture (#542)

A second binary in this same crate, `shadcn-parity-screenshot`, captures
`examples/shadcn-parity`'s own canvas-pane fixture — the *exact* Card/
Button/Input/ScrollArea tree and Lato font registration
`canvas_demo::canvas_start` mounts into the real WebGPU canvas pane
(`webgpu.html`), not a gallery section of its own. Unlike the rest of this
tool, this one is a direct rendering-path comparison: every other "ground
truth" screenshot of that fixture goes through headless Chrome + WASM +
swiftshader software Vulkan (`capture.mjs`/`webgpu-smoke.mjs`); this binary
instead drives the same `OffscreenRenderer`/`capture_scene_rgba` pipeline
above against a *real* native GPU adapter directly — no browser, no WASM —
so a native-GPU-vs-browser rendering divergence (the #512 disabled-opacity
saga's own category of bug) is something a developer can screenshot and
compare, not just suspect.

```sh
cargo run -p wgpu-screenshot --release --features offscreen --bin shadcn-parity-screenshot
```

Writes `shadcn-parity-{light,dark}.png` plus a `manifest.json` (same
adapter/backend/device-type shape as this crate's own, above) into
`screenshots/shadcn-parity/`. Width is 1280 CSS px —
`examples/shadcn-parity/index.html`'s own default canvas-pane width (the
"Desktop (1280px)" toggle); height is this tree's own natural content
height (`mikui_wgpu::natural_content_height`), the same auto-height-to-
content measurement the real wasm canvas path already uses
(`crates/web/src/canvas.rs`'s `CanvasApp::rebuild_and_render`) — not a
guessed fixed size.

Like this crate's own gallery sections above (#549: both now clear to the
app's own `theme().tokens.surface` explicitly, rather than `WgpuApp`'s
fixed, theme-independent `native_clear_color` of old — there is no "page"
behind a real native window), this binary clears to — and bakes disabled-dim
composites against (`WalkOptions::root_backdrop`) — each theme's own
`tokens.surface`, forced opaque: the exact sRGB conversion of shadcn's real
`tokens.css` `--background` for that mode. That is the one background color
this native capture and a real browser canvas pane's own page can actually
agree on, so a side-by-side comparison isn't fighting an unrelated native-
window chrome color on top of whatever real rendering differences it's
meant to surface.

This is a developer-facing capture tool, same bar this crate's own
component-gallery capture started at (#354) — not a pixel-diff gate against
`shadcn.html` or the browser WebGPU capture (comparing them is a manual/
follow-up step) and not wired into CI.

## Scope decisions (#354)

- **Shipped**: the automated capture pipeline itself (`crates/wgpu/src/
  render/capture.rs`'s `capture_scene_rgba`, built on #106's
  `OffscreenRenderer` + #175/#234's `EmbeddedRenderer` + a small dedicated
  `Primitive::Image` pass); one PNG per gallery section for all five
  components the issue names; the Button/Card/Input/Scroll-Area comparison
  table above; `examples/showcase-common`'s new Input/Scroll-Area/Image
  gallery sections.
- **Deferred, not shipped** (the issue's own "Out of scope" section, plus
  one more found while implementing):
  - A strict pixel-diff CI gate — this is a human-reviewable comparison,
    not a blocking check (the issue's own explicit scope boundary).
    `screenshots/manifest.json`'s adapter/backend record is what a future
    pixel-diff gate would need to judge "expected drift" vs. "regression";
    it does not itself gate anything today.
  - Wiring this capture into CI (today: a local, documented, reproducible
    command — same deferral `examples/shadcn-parity`'s own `capture.mjs`
    took for the same reason).
  - A light/dark theme toggle for the native side (`mikui-wgpu` bakes in one
    theme today; see the table's "Theming mechanism" row) and the matching
    narrow/desktop viewport matrix `examples/shadcn-parity` exercises for
    the web side — out of this issue's stated scope, and each gallery
    section is already captured at a size chosen to fit its own content
    rather than a shared breakpoint grid.
  - Live scroll interaction (wheel/drag/keyboard) in the capture itself —
    the issue's own "Out of scope" section rules this out explicitly
    ("a static render of each component's state variants… is in scope;
    live interaction sequences are not").
