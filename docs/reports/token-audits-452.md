# Destructive fill and scrollbar track audits (#452)

Two finished measurements of translucent theme colours. Their programs were
removed from `examples/` in #1323; this page keeps the conclusions. The sources,
capture scripts, raw recordings and screenshots stay readable at revision
`23a0df24`:

- [`destructive-token-audit`](https://github.com/mikbry/ui/tree/23a0df24552948eef516b9fb7f6c31246b9f12d6/examples/destructive-token-audit): 36 browser screenshots, 72 Metal readbacks
- [`scrollbar-track-audit`](https://github.com/mikbry/ui/tree/23a0df24552948eef516b9fb7f6c31246b9f12d6/examples/scrollbar-track-audit): 12 browser screenshots, 24 Metal readbacks

Both compared flat, text-free fills on an opaque backdrop with shadcn/ui at
`0e5b2e62` and Tailwind 4.1.12, in Chromium 159.0.8154.59 at device scale 1 with
a forced sRGB profile. The browser's WebGPU ran on SwiftShader (a CPU adapter).
Native readbacks came from an Apple M4 Max with Metal and wgpu 30.0.1. They
describe the revisions named below, not later changes to the theme. They measured
fills only: no glyphs, edges, shadows or whole components.

The numbers are sRGB bytes. "Linear sRGB" is an `Rgba8UnormSrgb` target,
"native linear8" is `Rgba8Unorm` storage encoded to sRGB after readback.

## Destructive button, idle

Measured at [`3118d228`](https://github.com/mikbry/ui/commit/3118d228).

**Conclusion: the idle fill visibly differs from CSS, and no change was made.**
The theme multiplies the Destructive colour's alpha by 0.6, which gives 0.6 in
light and 0.552 in dark. CSS uses 1.0 in light and 0.6 in dark. The candidate
below uses the CSS alphas, corrected for linear blending on linear targets.

| Backdrop | CSS idle | Browser, theme | Browser, candidate | Metal, theme: linear sRGB / native linear8 | Metal, candidate: linear sRGB / native linear8 |
| --- | --- | --- | --- | --- | --- |
| light `#ffffff` | 231,0,11 | 241,102,108 | 231,0,11 | 241,170,170 / 241,170,170 | 231,0,10 / 231,0,13 |
| light `#f5f5f5` | 231,0,11 | 237,98,104 | 231,0,11 | 237,163,163 / 237,163,163 | 231,0,10 / 231,0,13 |
| dark `#0a0a0a` | 158,64,66 | 145,60,61 | 157,64,66 | 196,75,78 / 196,75,79 | 164,62,64 / 164,64,64 |
| dark `#171717` | 163,69,71 | 151,65,67 | 162,69,71 | 197,77,79 / 197,77,79 | 172,67,69 / 172,66,69 |

Hover and held were equal to each other in every measurement, and within one
byte of CSS in the browser. On Metal they differ as well:

| Backdrop | CSS hover and held | Metal, theme: linear sRGB / native linear8 | Metal, candidate: linear sRGB / native linear8 |
| --- | --- | --- | --- |
| light `#ffffff` | 234,26,35 | 234,89,90 / 234,90,90 | 232,56,58 / 232,56,59 |
| light `#f5f5f5` | 233,25,34 | 233,85,87 / 233,85,86 | 232,54,56 / 232,53,56 |
| dark `#0a0a0a` | 158,64,66 | 204,78,81 / 203,79,81 | 164,62,64 / 164,64,64 |
| dark `#171717` | 163,69,71 | 204,80,82 / 204,79,83 | 172,67,69 / 172,66,69 |

Why the theme was left alone:

- Changing the shared `destructive` alpha would also change Badge, Toast, invalid
  strokes and authored materials.
- The candidate fixes the browser canvas but not native. One alpha cannot
  reproduce a saturated colour blended in linear space: dark red stays 6 and 9
  too high, and light hover green 30 and 29 too high, before any quantization.
- A real fix needs a recipe for this component alone and a conversion per colour
  channel. Blending the colour into the backdrop beforehand would change how
  layers combine and needs its own design.

## Scrollbar track

Measured at [`2088bde3`](https://github.com/mikbry/ui/commit/2088bde3).

**Conclusion: keep `scrollbar_track` transparent; there is nothing to tune.** The
shadcn/ui track has no background, and both themes already resolve this token to
transparent. A test in `crates/graphics/src/theme.rs`,
`scrollbar_track_is_transparent_and_thumb_matches_border_token`, holds the default
theme to that.

The production track and thumb were drawn, then drawn again without the track.

| Backdrop | CSS | Browser WebGPU | Metal linear sRGB | Metal native linear8 | Metal encoded |
| --- | ---: | ---: | ---: | ---: | ---: |
| light `#ffffff` | 255 | 255 | 255 | 255 | 255 |
| light `#f5f5f5` | 245 | 245 | 245 | 245 | 245 |
| dark `#0a0a0a` | 10 | 10 | 10 | 13 | 10 |
| dark `#171717` | 23 | 23 | 23 | 22 | 23 |

One number stands for three equal channels. The track equals its backdrop in every
mode, and all 4 browser pairs and 12 Metal pairs with and without it are identical
byte for byte. The dark differences under native linear8 are in the backdrop
itself, from 8-bit linear storage, and are not caused by the track. The thumb's
colour was not evaluated.

The inventory that led to both audits is the
[translucent token audit](../../examples/shadcn-parity/translucent-token-audit.md).
