# Sheet DOM comparison for #276

Measured on 2026-12-12 after [#767](https://github.com/mikbry/ui/pull/767),
at repository base `62fcf642`. Eight paired cases passed: left/right edges,
light/dark themes, 800×600 and 360×480, DPR 1. This advances
[#276](https://github.com/mikbry/ui/issues/276) with a standalone DOM smoke;
it makes no native, WebGPU canvas, Console, motion or screen-reader claim.

The fixture reuses `examples/sheet-dom` and its actual owned `WebSheet`.
The reference mounts the unmodified public
[Sheet source at 0e5b2e6](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/sheet.tsx)
with React/Radix. Its source, globals and MIT license are archived with
[public URLs and SHA-256 digests](../../../examples/sheet-dom/reference/sources.json).
The build checks those digests. Both panes receive the same archived upstream
light/dark variables. Compiled bundle/CSS/WASM hashes, rectangles, computed
styles, pixels and input records are in [report.json](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/report.json).

The panel labels are identical: “right settings” or “left settings”, “Name”,
“Ada”, “Keep editing”, “Unavailable”, “Scrollable Sheet content” and “Close”.
Both contain the same 1000px-tall paragraph. Mikui keeps the existing 320px
extent, native controls, host CSS and markup order. The reference keeps its
actual Sheet sizing, Close, shadow, animation and overflow classes. It uses
SheetTitle and ordinary fixture controls; its Tailwind baseline differs from
Mikui's native HTML baseline. This is a Sheet comparison, not a separate
Input/Button/heading typography parity result.

## Geometry

Coordinates are CSS pixels, in `(x, y, width, height)` order. Themes give the
same geometry. The delta is Mikui minus reference.

| Viewport | Edge | Mikui panel | shadcn panel | Delta |
| --- | --- | --- | --- | --- |
| 800×600 | right | (480, 0, 320, 600) | (416, 0, 384, 600) | (+64, 0, −64, 0) |
| 800×600 | left | (0, 0, 320, 600) | (0, 0, 384, 600) | (0, 0, −64, 0) |
| 360×480 | right | (40, 0, 320, 480) | (90, 0, 270, 480) | (−50, 0, +50, 0) |
| 360×480 | left | (0, 0, 320, 480) | (0, 0, 270, 480) | (0, 0, +50, 0) |

Both align exactly to the chosen physical edge and span the viewport height.
Mikui has 24px panel padding and four 1px borders. The reference has zero
panel padding, one 1px inner-edge border, and its default shadow. Its width
is 75% with a 384px cap above the `sm` breakpoint; Mikui respects the
explicit extent supplied by this existing fixture.

Mikui's text Close measures 54.094×35px, 29px from the panel's left/top.
The reference icon Close is 16×16px at y=16, near the far right corner.
At 800px/right its x is 768 versus Mikui's 509. Their size delta is
(+38.094, +19)px; y differs by +13px. These are different chrome designs.
The complete left/narrow Close positions are recorded in the JSON.

## Scroll and focus

In both themes and on both edges, a trusted wheel input of `deltaY=400`
changes Mikui's panel `scrollTop` from 0 to 400. Reference `scrollTop`
stays 0. Both documents stay at `(scrollX, scrollY)=(0,0)`.
Mikui's overflow is `auto`; the unmodified reference's overflow is `visible`.
At 800×600 the respective `clientHeight/scrollHeight` pairs are 598/1273
and 600/1158; at 360×480 they are 478/1273 and 480/1158. Overflowing
reference content is not made reachable by the default recipe in this test;
there is no extra scroll wrapper added to conceal that difference.

| Behavior | Mikui | shadcn reference |
| --- | --- | --- |
| Initial focus | Close | Name input |
| Forward cycle | Close → Name → Keep editing → Close | Name → Keep editing → Close → Name |
| Reverse cycle | Close → Keep editing → Name → Close | Name → Close → Keep editing → Name |
| Disabled Unavailable | Skipped | Skipped |
| Escape | Closes; restores opener | Closes; restores opener |
| Reopen then pointer Close | Closes; restores opener | Closes; restores opener |
| Modal AX | Named dialog; background Before excluded | Named dialog; background Before excluded |

The opener is reached with trusted Tab and activated/reopened with Enter.
All 260 recorded keydown/click/wheel events across 16 pane runs have
`isTrusted=true`. There are no synthetic DOM key/click dispatches, scripted
focus assignments or browser error logs in the paired run. The separate
[original semantic smoke](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/semantics.json) also passed its four-edge, outside
press, disabled/absent/removed trigger, resize, lifecycle and traversal checks.

## Focus ring and colors

Both Close controls are keyboard focused with `:focus-visible` when captured.
Mikui retains the example's 3px solid `rgb(21,89,192)` outline and 2px offset.
The reference uses its real 2px themed ring, 2px background offset, 0.7 opacity
and no painted outline. Ring samples are taken at the Close's horizontal
center, 3px above its top edge; the crops include the complete ring.

| Sample (RGB) | Mikui light | Reference light | Mikui dark | Reference dark |
| --- | --- | --- | --- | --- |
| Panel fill | 255,255,255 | 255,255,255 | 10,10,10 | 10,10,10 |
| Scrim over blank page | 127,127,127 | 127,127,127 | 5,5,5 | 5,5,5 |
| Inner border | 229,229,229 | 229,229,229 | 34,35,35 | 34,35,35 |
| Focus ring | 21,89,192 | 188,188,188 | 21,89,192 | 83,83,83 |

The maximum RGB channel delta for panel/scrim/inner-border sample points is
zero in all eight pairs. The Close ring's maximum channel delta is 167 in
light and 109 in dark. This is sparse sampling, not whole-image equality:
the padding, widths, shadow, Close chrome and typography visibly differ.
Panel foreground computed colors match: `oklch(0 0 0)` in light and
`oklch(0.985 0 0)` in dark. Mikui's native Close keeps the host's default
light control fill in both themes; the reference Close is transparent.

| 800×600, right edge | Mikui | Reference |
| --- | --- | --- |
| Light | [Mikui light](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/mikui-right-light-800.png) | [Reference light](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/shadcn-right-light-800.png) |
| Dark | [Mikui dark](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/mikui-right-dark-800.png) | [Reference dark](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/shadcn-right-dark-800.png) |
| Dark Close crop | [Mikui Close](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/mikui-right-dark-800-close.png) | [Reference Close](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/shadcn-right-dark-800-close.png) |

All 16 full screenshots and 16 Close crops are archived alongside the report,
including both widths and both edges. Each full screenshot's digest is in
the corresponding pane record.

## Design decision and reproduction

No production styling or interaction behavior changes. The measured sizing
follows the documented extent API; changing it to responsive CSS would alter
the caller's requested geometry. The Close treatment, host focus outline and
initial focus follow the existing example's markup/style choices. Mikui's
scroll containment is useful with this tall content. These findings do not
justify changing the user-visible design within a bounded measurement task.

Follow the [standalone reproduction commands](../../../examples/sheet-dom/README.md#bounded-shadcn-comparison-276-after-767).
No `.github` workflow, `examples/shadcn-parity` file or existing Checkbox
provenance archive was edited. No commit, push or remote state write was made.

Chrome headless shell 159.0.8154.59 supplied real DOM/compositor and trusted
CDP input. Normal multiprocess startup was denied by macOS Mach registration,
including an elevated retry; the passing runs used the existing cached shell
with `CHROME_EXTRA_ARGS='--no-sandbox --single-process --in-process-gpu'`.
Measurements cover this Chrome/DPR/theme/viewport set. Rust validation and its
additional pre-existing GPU-feature Clippy failure are recorded in
[validation.md](validation.md).
