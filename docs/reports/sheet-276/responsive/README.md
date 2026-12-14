# Responsive owned DOM Sheet for #276

Follow-up to [#787](https://github.com/mikbry/ui/pull/787), at base `4feb8cfe`.
The optional horizontal host presentation now matches the pinned shadcn Sheet's
width and Close rectangle at both measured viewports. Keyboard focus-ring
samples match; complete Close crops differ only at a few narrow-view ring
corner pixels. Public fixed-extent defaults and modal/scroll policy are preserved.

This changes only the owned DOM adapter's extent-update API and its standalone
host recipe. It does not change headless Sheet/Overlay policy, shared Overlay,
canvas, native, Console or the shared Checkbox parity harness. The actual pinned
React/Radix Sheet source and provenance remain unchanged.

## Design boundary

`WebSheet::new` still uses the caller's fixed extent (320px by default), text
Close and browser initial focus. Changing that default would discard an explicit
host geometry contract. The standalone recipe opts in with
`/?presentation=responsive`; the paired comparison selects that presentation.
`WebSheet::set_extent` applies the existing headless validation/clamping, then
refreshes panel and open overlay bounds together. It does not create an
open/close transition, change callbacks, move focus or set body overflow.

The host supplies 75% of the layout viewport, capped at 384px when the viewport
is at least 640px wide. Its resize listener is retained and removed with the
owners. The same owned native Close button keeps its listener, accessible
“Close” name and first position in DOM/focus order. Its optional X icon is
16×16px, 16px from the top/right padding edge, with a 2px themed keyboard ring,
2px background offset, 2px radius and 0.7 idle opacity. Single inner-edge
borders give the same positioning box as the reference. All of these visual
rules are scoped to this horizontal host presentation.

## Measured geometry and focus paint

CSS pixels, DPR 1; light/dark give the same rectangles. Both implementations
produce every rectangle in this table (delta zero).

| Viewport | Edge | Panel (x, y, width, height) | Close (x, y, width, height) |
| --- | --- | --- | --- |
| 800×600 | right | (416, 0, 384, 600) | (768, 16, 16, 16) |
| 800×600 | left | (0, 0, 384, 600) | (351, 16, 16, 16) |
| 360×480 | right | (90, 0, 270, 480) | (328, 16, 16, 16) |
| 360×480 | left | (0, 0, 270, 480) | (237, 16, 16, 16) |

#787's width differences (−64px desktop, +50px narrow) are zero in all eight
pairs. Each open instance is also resized through widths 639, 640, 511, 512,
240 and back to its starting width. The measured widths are respectively
479.25, 384, 383.25, 384 and 180px before returning. Physical edge alignment
and keyboard focus survive every resize.

Panel, scrim, inner-border and focus-ring sample RGB deltas are zero in all
eight pairs. The 26×26px Close crops include the complete 4px outer focus
ring plus a 1px margin. Desktop crops are pixel identical. Narrow crops have
2–5 changed pixels at the antialiased outer ring corners, with a maximum RGB
channel difference of 9; glyph and straight-edge paint match. The gate permits
at most eight changed pixels, maximum channel difference 10, with differences
over one confined to ring corners. A previous 8px-margin crop included the
reference's neighboring form border at y=38; that host content is outside the
Close gate and remains visible in full screenshots.

Both panes use the archived upstream light/dark variables. This does not claim
whole-panel pixel equality: host content styling, spacing, shadow and motion
still differ.

| 800×600, right edge | Mikui responsive recipe | Pinned shadcn |
| --- | --- | --- |
| Light | [Mikui light](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/mikui-right-light-800.png) | [Reference light](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/shadcn-right-light-800.png) |
| Dark | [Mikui dark](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/mikui-right-dark-800.png) | [Reference dark](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/shadcn-right-dark-800.png) |
| Dark focused Close | [Mikui Close](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/mikui-right-dark-800-close.png) | [Reference Close](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/shadcn-right-dark-800-close.png) |

All 16 full screenshots and 16 Close crops are retained. Their hashes, computed
styles, rectangles, wheel outcomes and trusted-input records are in
[report.json](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/report.json).
All 484 recorded keydown/click/wheel events in the paired run are trusted.

## Preserved behavior and remaining differences

| Behavior | Mikui responsive recipe | Pinned shadcn |
| --- | --- | --- |
| Initial focus | Close | Name input |
| Forward cycle | Close → Name → Keep editing → Close | Name → Keep editing → Close → Name |
| Reverse cycle | Close → Keep editing → Name → Close | Name → Close → Keep editing → Name |
| Disabled control | Skipped | Skipped |
| Enter/Space on Close | Closes and restores opener | Closes and restores opener |
| Escape / pointer Close / reopen | Pass; restores opener | Pass; restores opener |
| Named modal AX / background exclusion | Pass | Pass |
| Wheel inside tall panel (`deltaY=400`) | Panel scrollTop 400; document stays 0 | Panel scrollTop 0; document stays 0 |
| Wheel on scrim over tall host (`deltaY=400`) | Body scrollY 400, overflow visible | Body scrollY 0, overflow hidden |
| Content padding | 24px | 0 |
| Heading/form baseline | Existing native host CSS | Existing Tailwind/reference host CSS |
| Shadow/motion | Existing static square panel | Default shadow and entry/exit animation |

Panel `overflow:auto` keeps Mikui's tall content reachable. The reference keeps
its actual `overflow:visible` and has no added scroll wrapper. Native dialog
modality makes the background inert but does not impose Radix's body scroll
lock. Both host overflow values restore after close; this work deliberately
keeps the existing body-scroll policy. These differences are independently
measured rather than inferred from CSS alone.

The host's ring remains keyboard-only (`:focus-visible`); upstream uses
`:focus`. Focus order is preserved because moving Close after the content
would change initial focus and the public traversal contract. Top/bottom remain
fixed extent; no content-height, motion, Drawer or other-backend parity is claimed.

[Original fixed smoke](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/semantics-fixed.json) and
[responsive smoke](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/semantics-responsive.json) both pass all existing four-edge
cases: trusted pointer/keyboard, editing, outside dismissal/no click-through,
Tab/Shift+Tab wrap, native traversal comparisons, disabled/absent/removed
triggers, resize/scroll, reopen, focus restoration and drop/listener/ARIA cleanup.
The paired run adds keyboard Enter/Space Close activation, live breakpoint
resizing, full Close crops and separate tall-body wheel probes. Paired input
is entirely trusted; there are no scripted focus assignments in those cases.

## Browser and validation limits

The measurements use full **Chrome for Testing 159.0.8154.59** (`Chrome/159`,
not `chrome-headless-shell`). The report identifies the executable and SHA-256,
browser revision, delivery mode and launch flags. macOS denied multiprocess
Mach registration; single-process HTTP navigation also stalled. The passing
runs explicitly inline the actual fixture/bundle/WASM resources into data
URLs and use single-process/in-process GPU operation with vsync/frame-rate
limiting/site isolation disabled. Layout, accessibility, input and screenshots
come from the actual full Chrome browser. A separate full Chrome 158
multiprocess run over loopback HTTP passed both interaction smokes and all
eight paired cases. Its [artifact hashes and per-case measurements](loopback-verification.json)
document the normal delivery path. Screen-reader speech remains unverified.

The [validation record](validation.md) lists the full locked tests/build/strict
Clippy matrix, separated showcases and feature suites: 78 passing commands and
the unchanged optional WGPU all-feature lint failure already recorded by #787.
No WGPU baseline or lint level was changed to conceal it. All builds used two
jobs maximum, compatible task-scoped caches, no incremental compilation and no
debug information. Formatting, source hashes and JS syntax checks passed.

Follow the [reproduction instructions](../../../../examples/sheet-dom/README.md).
No commit, push or public write was made. Reports contain only repository-relative
artifact paths and public upstream provenance.
