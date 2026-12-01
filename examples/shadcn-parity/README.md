# shadcn/ui parity fixture (#277, #278, #353)

A runnable, side-by-side comparison of the production `mikui-web` DOM
renderer against a pinned public shadcn/ui reference: `Card` and `Button`
(#278), widened to `Input` and `Scroll Area` (#353) — every component
that's been promoted into the shared `NodeKind` contract with a direct
shadcn/ui equivalent. The DOM/shadcn panes are a pure DOM/CSS fixture,
buildable and screenshottable independently of the wgpu backend. A third,
opt-in pane (#277) renders the *same* fixture through `mikui-wgpu`'s
pipeline inside a WebGPU `<canvas>`, falling back to a plain message in a
browser without WebGPU — see `mikui_web::canvas`'s module docs for what
that path does and doesn't cover yet.

- `index.html` — the human-facing side-by-side viewer (three `<iframe>`s,
  theme + viewport toggles). Open this to look at the comparison live.
- `mikui.html` — the `mikui-web` pane. Mounts `src/lib.rs`'s fixture through
  `mikui_web::Mikui`.
- `shadcn.html` — the shadcn/ui reference pane. Static markup using the
  pinned component source's own class strings and `data-slot` attributes,
  compiled with the project's locked Tailwind 4.
- `webgpu.html` (#277) — the WebGPU canvas pane. Feature-detects
  `navigator.gpu` before importing its own wasm build at all; mounts the
  same fixture through `mikui_web::canvas::mount` (`canvas_start`, built
  with the `webgpu-canvas` Cargo feature into a separate `pkg-canvas/`
  artifact so the DOM pane's `pkg/` stays wgpu-free).
- `capture.mjs` — the screenshot workflow (below). Covers the DOM/shadcn
  panes only — the canvas pane's own browser smoke test is
  `webgpu-smoke.mjs`.

## Pinned reference

Component source and design tokens are pinned to a single commit so the
comparison doesn't silently drift as shadcn/ui's registry changes:

- Commit: `shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`
- Style: `new-york-v4`, base color: `neutral`
- `Button`: `apps/v4/registry/new-york-v4/ui/button.tsx`
- `Card`: `apps/v4/registry/new-york-v4/ui/card.tsx`
- `Input` (#353): `apps/v4/registry/new-york-v4/ui/input.tsx`
- `Scroll Area` (#353): `apps/v4/registry/new-york-v4/ui/scroll-area.tsx`
- Design tokens: `apps/v4/registry/themes.ts` (the `"neutral"` theme's
  `cssVars`) + the `@theme inline` radius/color mapping from
  `apps/v4/app/globals.css`, with the docs-site-only utilities (code
  blocks, `steps`, etc.) stripped — see `tokens.css` and
  `shadcn-source.css`.

`button.tsx`'s and `card.tsx`'s exact Tailwind class strings and
`data-slot`/`data-variant`/`data-size` attributes are reproduced verbatim
in `shadcn.html`; nothing here was written from memory of what shadcn/ui
"usually" looks like. `input.tsx`'s class string (its three `cn(...)`
fragments, concatenated) is reproduced the same way. `scroll-area.tsx` is a
thin wrapper around Radix UI's `ScrollArea` primitive — `shadcn.html`
reproduces that file's own JSX verbatim (the `Root`/`Viewport`/`ScrollBar`/
`ScrollAreaThumb` `data-slot`s and class strings). #362 closed the one gap
that verbatim-JSX approach couldn't cover on its own: Radix's own
`ResizeObserver`-driven sizing of the thumb isn't in `scroll-area.tsx`'s
source (it's Radix's internal runtime), so `shadcn.html` pairs the real
markup with a small, hand-written vanilla-JS routine that sizes/positions
the thumb proportionally to the content/viewport ratio — see "Behavior and
accessibility comparison" below for exactly what that does and doesn't
cover.

## Build

```sh
npm ci --prefix examples/web-showcase   # once, for the locked Tailwind 4 CLI
examples/shadcn-parity/build.sh
```

This builds the `mikui-web` wasm module (`pkg/`, via `wasm-pack`), the
WebGPU canvas pane's own wasm module (`pkg-canvas/`, `--features
webgpu-canvas`), and compiles the shadcn reference pane's CSS
(`dist/shadcn.css`, via the Tailwind 4 CLI already locked in
`examples/web-showcase/node_modules` — `shadcn-source.css`'s `@import
"tailwindcss"` resolves against a `node_modules` symlink `build.sh`
creates and never commits; see `.gitignore`). Set `TAILWIND_NODE_MODULES`
to use a different install.

## Run

```sh
python3 -m http.server 8000 --directory examples/shadcn-parity
```

Open `http://localhost:8000/index.html`. Toggle theme (light/dark) and
viewport (desktop/narrow) above the panes; all three update together. The
third pane needs a browser with WebGPU (recent Chrome/Edge); anything else
shows its fallback message instead of a blank canvas.

## Screenshot workflow

```sh
node examples/shadcn-parity/capture.mjs
```

Zero additional npm dependencies: it serves this directory with a small
`node:http` server, drives headless Chrome directly (the same
`--screenshot`/`--dump-dom` pattern as
`examples/web-recipe-smoke/check-cascade.mjs`), and writes 24 PNGs plus a
`manifest.json` into `screenshots/`:

- `{mikui,shadcn}-{light,dark}-{desktop,narrow}.png` — the button row's
  fourth button focused (`?focus=button`, the default; #278's original 8).
- `{mikui,shadcn}-{light,dark}-{desktop,narrow}-input-focus.png` — the same
  8 shots again, but with `?focus=input` instead: the input row's fourth
  field focused, the button row's left unfocused (#353's "focused" state).
  Exactly one element is ever focused per page load, never both — see
  "focuses" below.
- `{mikui,shadcn}-{light,dark}-{desktop,narrow}-invalid-focus.png` — the
  same 8 shots again, but with `?focus=invalid` instead: the input row's
  *third* field (the invalid one) focused — the invalid-and-focused
  combination #394's root-cause report said no screenshot ever covered.

`desktop` is 1280px wide. `narrow` is 500px, not the 375px a phone would
use — this Chrome build clamps `--window-size`'s headless viewport to a
500px-wide minimum (verified empirically: `window.innerWidth` reports 500
for every requested width ≤ 500). True mobile-width emulation needs the
DevTools Protocol's `Emulation.setDeviceMetricsOverride`; deferred (see
"Deferred" below), since 500px already exercises the responsive layout
meaningfully against the 1280px desktop baseline.

Each capture is verified two ways before it's accepted: the screenshot
itself, and a separate `--dump-dom` pass asserting the page's own
in-browser self-check (embedded in `mikui.html`/`shadcn.html`, same
`data-smoke` pattern as `web-recipe-smoke`) reports `data-smoke="pass"`.
That self-check asserts, on both panes: the focus target and the disabled
button are both plain `button[type="button"]`; the disabled button carries
the native `disabled` attribute and 50% opacity; the card's border is
present; the disabled input is a plain `input[type="text"]` with the
native `disabled` attribute and 50% opacity; the invalid input sets
`aria-invalid="true"`; and the scroll area's content actually overflows
its bounded height (`scrollHeight > clientHeight`) — the assertion that
proves "bounded height" is real, not just a screenshot that happens to
look right. Re-run `capture.mjs` any time the fixture or CSS changes — the
committed PNGs in `screenshots/` are this example's regression baseline,
reviewable across runs via git's own image diff, on this same machine/
Chrome version (recorded in `screenshots/manifest.json`); a different
machine or Chrome version can shift anti-aliasing and should be judged by
re-running the self-check, not by a raw pixel diff against the baseline.

`capture.mjs` always focuses exactly one element via `.focus()` before
capturing — the button row's fourth button
(`.parity-btn-focus-target` / `#focus-target`, `?focus=button`, the
default), the input row's fourth field
(`.parity-input-focus-target` / `#input-focus-target`, `?focus=input`,
#353), or the input row's *third* field, the invalid one
(`.parity-input-invalid`, `?focus=invalid`, #394) — never more than one of
the three, so every screenshot already shows a `:focus-visible` ring
somewhere. A real, trusted `Tab` keypress is a manual check — open
`mikui.html`/`shadcn.html` directly (not through `index.html`, which has no
`?focus=` toggle of its own and always loads its `<iframe>`s at
`?theme=light` with no `focus` param, so a plain `.focus()`-ed button) —
click into the page, then `Tab`; `.focus()` is this fixture's reproducible
stand-in for CI/headless use, consistent with how `.click()` stands in for
a trusted click in `web-recipe-smoke`.

## Host-side contract test

`src/lib.rs`'s `#[cfg(test)]` module asserts the fixture's shape against
the shared `mikui-core` `AppTree` directly — one `Card`, six `Button`s,
exactly one disabled, the expected label/variant/disabled combinations,
four `TextField`s (default/disabled/invalid, matching
`examples/showcase-common`'s own matrix, plus a fourth "Keyboard focus"
field mirroring the button row's), and one `ScrollArea` with ten rows —
with no browser, as part of `cargo test --workspace`.

## Behavior and accessibility comparison

| Check | mikui-web | shadcn/ui (pinned) |
|---|---|---|
| Button element | `<button type="button">` | `<button data-slot="button" data-variant="…" data-size="…" type="button">` (same native semantics; shadcn additionally exposes variant/size as data attributes for styling hooks, mikui-web does not) |
| Disabled semantics | Native `disabled` attribute. `opacity: 0.5`. | Native `disabled` attribute. `opacity: 0.5`. |
| Disabled + overlap (**intentional difference**, see `crates/web/styles.css`) | `pointer-events: auto` — the painted (dimmed) button still blocks clicks to anything beneath it. | `disabled:pointer-events-none` — clicks pass through to whatever is underneath. |
| Keyboard focus | `:focus-visible` → `border-color` + `0 0 0 3px` ring in `--ring` at 50% opacity (hand-matched in `mikui.css`). | `focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50` (same visual recipe, Tailwind-generated). |
| Tab order | Native; no `tabindex` set. | Native; no `tabindex` set. |
| Card DOM structure (**known gap**, tracked in #276) | One flat `<div class="card">`; header/description/content/footer are plain nested `<div>`/`<p>` this fixture's own classes target — no dedicated sub-component API. | `data-slot="card"` plus distinct `card-header`/`card-title`/`card-description`/`card-content`/`card-footer` slot elements, each independently stylable. |
| Card corner radius | Reads `--radius` directly (`crates/web/styles.css`'s `DEFAULT_COMPONENT_CSS`): `0.625rem`. | Tailwind's `rounded-xl`, mapped to `--radius-xl: calc(var(--radius) * 1.4)` = `0.875rem`. |
| Button chrome CSS | `mikui-web` ships none (`DEFAULT_COMPONENT_CSS` only covers `Card` + disabled opacity, see `crates/web/styles.css`) — this fixture's `mikui.css` is a hand-matched approximation of the pinned recipe below, not generated from it. | Generated by Tailwind 4 from `button.tsx`'s `cva` string, compiled via `shadcn-source.css`. |
| Button dark-mode outline fill (#376) | `.dark .btn-outline.parity-btn` in `mikui.css` mirrors the pinned recipe: `color-mix(in oklab, var(--input) 30%, transparent)` fill (50% on hover), `border-color: var(--input)`. | `dark:border-input dark:bg-input/30 dark:hover:bg-input/50` gives the outline variant a faint fill in dark mode that `light` mode doesn't have. |
| Theming mechanism | `mikui_web::WebApp` applies its own `dark` class to `<body>` from `ThemeMode::System`/`prefers-color-scheme` *during* wasm init, before this fixture's page script runs — `mikui.html`'s `setTheme()` re-applies the requested `?theme=`/`postMessage` value to `<body>` *after* `init()` resolves so it wins the cascade. See the comment in `mikui.html`. | Plain `.dark` class on `<html>`, toggled directly by this fixture's own script; no competing framework-level logic. |
| Input element (#353) | `<input type="text" class="text-field …">` — native `disabled` attribute, `aria-invalid="true"` on invalid. | `<input data-slot="input" type="text" class="…">` (same native semantics; shadcn additionally exposes a `data-slot` styling hook, mikui-web does not). |
| Input chrome CSS (#353) | `mikui_web::DEFAULT_COMPONENT_CSS`'s `.text-field` recipe: `border-radius: var(--radius)` (0.625rem), `padding: 0.375rem 0.75rem`, no explicit height (padding+line-height-derived), one border color/opacity, placeholder color inherited from the browser default (no `::placeholder` rule), no dark-mode-specific fill — this fixture's `mikui.css` overrides `.text-field.parity-input` with `height: 2.25rem` and `border-radius: var(--radius-md)` to match shadcn's `h-9`/`rounded-md` (#399), the same way it already overrides font-size (#393); `crates/web/styles.css`'s own recipe still takes no height or radius-scale opinion of its own, deliberately. | Tailwind-generated from `input.tsx`'s `cn(...)` string: `h-9` (36px), `rounded-md` (0.5rem), `px-3 py-1`, `shadow-xs`, `placeholder:text-muted-foreground`, `dark:bg-input/30` fill, and `16px` text below the `md:` breakpoint, `14px` at/above it (this fixture's `mikui.css` mirrors the same breakpoint on `.text-field.parity-input` as of #393 — `crates/web/styles.css`'s own `.text-field` recipe still takes no font-size opinion of its own, deliberately). |
| Input keyboard focus (#353, fixed by #394) | `:focus-visible` → `border-color` + `0 0 0 3px` ring in `--ring` at 50% opacity, plus a transparent `2px solid` `outline` (invisible in normal rendering, present for `forced-colors: active` to recolor — see "Accessibility" note below) (`crates/web/styles.css`'s `.text-field:focus-visible`, same recipe `mikui.css`'s `.btn.parity-btn:focus-visible` already hand-matched for Button). Previously this row documented a solid, fully-opaque 2px `outline` — visibly darker/heavier than shadcn's translucent ring even at the same `--ring` color; #394 switched the technique to match. | `focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50` (same visual recipe Button uses, Tailwind-generated). Both panes' screenshots show this on the input row's fourth field at `?focus=input` (default/omitted: the button row's fourth button instead — see "Screenshot workflow" above). |
| Input invalid state (#353, fixed by #394) | `border-color: var(--destructive)` unconditionally while `aria-invalid="true"`; a `:where(.text-field:focus-visible[aria-invalid="true"])` rule also switches the ring itself to `--destructive` at 20% opacity once focused, brightened to 40% under `.dark` via a `:where(.dark .text-field:focus-visible[aria-invalid="true"])` rule (`crates/web/styles.css`) — previously this combination painted the ordinary `--ring`-colored ring on top of the red border, since no focus-aware override existed at all. First combination with real committed-screenshot coverage via `?focus=invalid` (see "Screenshot workflow" above), rather than this issue's manual repro alone. | `aria-invalid:border-destructive` unconditionally, `aria-invalid:ring-destructive/20` (`dark:aria-invalid:ring-destructive/40`) once also `focus-visible:ring-[3px]` applies. Unfocused, both panes show only a destructive border; `?focus=invalid`'s screenshots are the first to show the ring on it. |
| Input disabled + overlap (**intentional difference**, same rationale as Button's row above) | `pointer-events: auto` — the dimmed input still blocks clicks to anything beneath it. | `disabled:pointer-events-none disabled:cursor-not-allowed` — clicks pass through, cursor signals non-interactivity. |
| Scroll Area DOM structure (**structural difference**, #353 — not expected to converge) | A single `div.scroll-area` — both the scroll container and the viewport are the same element; the browser's native `overflow-y: auto` does the scrolling. | `data-slot="scroll-area"` (a plain `position: relative` wrapper) around a separate `data-slot="scroll-area-viewport"` (the actual `overflow` box) — Radix's `Root`/`Viewport` split, reproduced here per `scroll-area.tsx`'s own JSX. mikui-web's single-`<div>` shape mirrors `Card`'s existing (#276) flat structure; there's no plan to split it into a root/viewport pair just to match Radix's internal composition. |
| Scroll Area scrollbar chrome (#362) | Browser-native scrollbar on the `.scroll-area` box. | `data-slot="scroll-area-scrollbar"`/`scroll-area-thumb` divs (`scroll-area.tsx`'s own class strings), sized and positioned by a small, hand-written vanilla-JS routine in `shadcn.html` — no React/Radix runtime dependency, just the same `scrollHeight`/`clientHeight`/`scrollTop` inputs Radix's own `ResizeObserver`-driven JS reads, fed into the same proportional-thumb formula, re-run on `scroll` and on `ResizeObserver`. The native scrollbar is hidden on the viewport (`scrollbar-width: none` + a `::-webkit-scrollbar` rule — see `shadcn.html`'s comment) so only the custom thumb paints, same as real Radix. **Not** reproduced (out of scope per #362, intentionally): Radix's `type`/`scrollHideDelay` hover-driven show/hide — this fixture's thumb is always visible rather than fading in/out. No `data-slot="scroll-area-corner"` div either: with this fixture's content only ever overflowing vertically, real Radix's `Corner` renders no DOM node under those conditions (it only appears when both scrollbars are visible at once), so omitting it here is the faithful choice, not a cut corner. Moot for the committed screenshots either way: `capture.mjs` passes Chrome `--hide-scrollbars`, which only affects the *native* scrollbar (already hidden on the shadcn pane regardless) — the custom thumb is an ordinary styled `<div>`, unaffected by that flag, and shows in every shot. |
| Scroll Area `Tab` reachability (#353) | Reachable. | Reachable. Both sides report `element.tabIndex === -1` and set no explicit `tabindex` anywhere, yet both are genuinely included in the real sequential `Tab` order — confirmed empirically with a CDP-driven walk of actual dispatched `Tab` keypresses (not just a script `.focus()` call) on both pages, landing on the scroll box right after the input row on each. This is Chrome's "[keyboard-focusable scrollers](https://developer.chrome.com/blog/keyboard-focusable-scrollers)" feature (shipped ~Chrome 132): any scrollable overflow box with no focusable descendant becomes a `Tab` stop by default, *regardless* of its reported `tabIndex`. A `-1` does **not** exclude it here — an earlier draft of this table asserted the opposite without checking real keyboard navigation, which this re-verification corrected. |
| Scroll Area focus ring once `Tab`-reached (#353, fixed by #387, ring technique updated by #394) | Visible — paints a themed `--ring`-colored ring via the `:where(.scroll-area:focus-visible)` rule in `DEFAULT_COMPONENT_CSS` (`crates/web/styles.css`), the same `border-color` + `0 0 0 3px` box-shadow ring at 50% opacity recipe `.text-field:focus-visible` uses, plus a transparent `2px solid` `outline` (invisible normally, a required fallback for `forced-colors: active`/Windows High Contrast, which strips `box-shadow` entirely — not `outline: none`, which would leave keyboard users there with no focus indicator at all). #387 originally gave this rule a solid, fully-opaque 2px `outline`; #394 switched both `.scroll-area` and `.text-field` from that `outline` recipe to the translucent box-shadow ring (keeping a transparent outline alongside it), since a solid opaque outline reads visibly darker/heavier than shadcn's `ring-ring/50`. Previously this row documented the browser's own default blue outline painting instead, since `.scroll-area` carried no override at all. The underlying `Tab`-reachability mechanism (confirmed via a real screenshot in the row above) is unchanged — only the ring's technique/color changed — but this specific row hasn't been re-verified with a fresh `Tab`-plus-screenshot walk since #394 landed; treat it as expected-from-the-CSS-change until that re-capture happens. | Not visible, despite `scroll-area-viewport` carrying `focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:outline-1` in its own pinned class string — confirmed via the same real-`Tab`-plus-screenshot method: the box looks identical to its unfocused state. `getComputedStyle`/`:matches(':focus-visible')` read back inconsistently for this specific focus path in headless Chrome (even on elements a real screenshot confirms *do* show a ring), so this row is screenshot-verified, not computed-style-verified. Likely cause: real Radix sets its own explicit `tabIndex` on the mounted viewport at runtime (Chromium's focus-visible heuristic treats an explicitly-tabindexed keyboard focus differently than the browser's own native scroller-focusability fallback this static reproduction falls back to) — not visible in `scroll-area.tsx`'s own source, so not something this fixture's "pin the file's own JSX verbatim" approach would ever reproduce without running real Radix. **Net effect of #387**: this reference pane's own blank ring is unrelated to and unaffected by #387's mikui-web-side fix, so the two panes now diverge on this row — mikui-web paints a visible themed ring, this reference pane still paints none — the opposite of #387's goal of visually matching this pane. Re-verify both sides together on the next screenshot-capture run before treating this as settled. |

Record further intentional differences you notice here as you extend this
fixture — this table, not a follow-up issue, is the source of truth for
"the two sides disagree here on purpose."

## WebGPU canvas pane (#277)

`webgpu.html` renders the *same* `card()`/`buttons()`/`inputs()`/
`scroll_area()` fixture the other two panes show, through `mikui-wgpu`'s
pipeline (`mikui_web::canvas::mount`, ADR 0012's host-owned-GPU path —
the same one `examples/host-embed-wgpu` drives natively) inside a
WebGPU-backed `<canvas>`. It responds to `index.html`'s theme toggle in
real time (its own `postMessage` listener, wired by `canvas_start` itself)
and to the width toggle (a `window` `resize` listener re-reads the
canvas's layout box + `devicePixelRatio` and reconfigures the WebGPU
surface — the HiDPI/resize half of #277's acceptance criteria). Pointer
input (hover, click, wheel-scroll) routes through the same backend-neutral
state machines (`PointerState`, `ScrollState`) the native `InputRouter`
(#176) is itself built from — see `crates/web/src/canvas.rs`'s module docs
for exactly what is and isn't reused, and why.

**Known gaps** (named explicitly, not hidden): no `Backdrop` blur or
`Image` primitive lane yet (#250); no Slug/vector-glyph text lane — this
pane depends on `mikui-wgpu` with `default-features = false`, so text is
bitmap-rendered, same as any other `--no-default-features` consumer;
typing into the canvas pane's `TextField` is not wired up (it renders,
and is hit-testable, but doesn't accept keyboard text edits yet). None of
these affect the DOM or shadcn/ui panes. The real-device acceptance
criteria in #180 are a separate, explicit prerequisite before recommending
this path for production mobile — not evaluated here.

### Browser smoke test

```sh
node examples/shadcn-parity/webgpu-smoke.mjs
```

Same `node:http` + headless-Chrome pattern as `capture.mjs`/
`web-recipe-smoke/check-cascade.mjs` — deliberately *not* `--disable-gpu`
(every other pure-DOM/CSS smoke test in this repo passes that; this one
needs the opposite). Each check below is its own headless Chrome launch,
retried with a larger `--virtual-time-budget` if the page hasn't settled
yet — real WebGPU adapter/device negotiation is cross-process IPC to the
GPU process, and under load (several of these launches back to back) it
can occasionally outrun one budget window with nothing actually wrong:

1. **WebGPU available** (the default on a recent headless Chrome): the
   canvas pane reports `data-smoke="pass"` with a positive canvas
   backing-store size.
2. **`?simulateUnsupportedWebgpu=1`** (`webgpu.html`'s own deterministic
   override — see its comment on why this is a query param rather than a
   Chrome flag or a CDP init script): the fallback message renders and the
   page reports `data-smoke="unsupported"`.
3. **HiDPI**: the "available" check again at `deviceScaleFactor: 2`,
   confirming the canvas's backing store actually scales with it (1x
   width/height strictly smaller than 2x), not just that the page still
   mounts.
4. **Pointer-input edge cases** (`?testInput=1`): a synthetic tap
   (`pointerdown`+`pointerup`) dispatched with no preceding `pointermove`
   still arms correctly, and a synthetic non-primary-button
   (`button: 2`) press never arms anything — both asserted via
   `debug_is_armed()`, a test-only introspection export (see
   `mikui_web::canvas::CanvasHandle::debug_is_armed`'s doc), since a WebGPU
   canvas's actual pixels aren't a reliable thing to read back from outside
   the page (`toDataURL`/`drawImage`-based copies of this exact pane came
   back blank in manual testing even on a frame that visibly rendered).
5. **`DOM_DELTA_PAGE` wheel-scroll regression** (`?testWheel=zero` /
   `quarter` / `full`, at a short `--window-size` so the fixture's
   `ScrollArea` actually overflows): a zero `deltaY` scrolls nothing, and a
   quarter-page `deltaY` scrolls a proportional quarter — not a full page —
   asserted via `debug_scroll_offset_sum()`, the same test-only-export
   pattern as `debug_is_armed()` above. `crates/web/src/canvas.rs` also has
   `#[wasm_bindgen_test]` unit coverage of the pure conversion
   (`CanvasApp::wheel_delta`) directly; this script's version is the one
   that's actually *run* in this sandbox (no chromedriver available here
   for `wasm-pack test --headless --chrome`) and is what caught the
   original bug when deliberately reintroduced: a `f64::signum()`-based
   "round up to whole pages" conversion scrolled a full page on both a zero
   delta (`signum(0.0) == 1.0`, never `0.0`) and a quarter-page delta
   (`.max(1.0)` rounds every nonzero fraction up to one whole page).

**Verified manually, not by this script**: the canvas's `ResizeObserver`
(container-driven resizes with no `window` resize event, e.g. an
`<iframe>` whose `width` attribute a host page toggles — exactly
`index.html`'s own viewport-toggle scenario). Real, confirmed-working
behavior — re-confirmed against this exact iframe-attribute scenario,
twice, end to end: an iframe's `width` shrunk from 1200 to 500 with no
window resize, and the canvas's backing store followed — but its
browser-internal callback timing is gated to real rendering-step
opportunities that `--virtual-time-budget`'s virtualized clock doesn't
reliably drive in headless Chrome: an automated check here flaked (timed
out) in roughly half of repeated local runs even with a 30s budget, which
would just make CI noisy without catching a real regression. Not wired
in; a future CDP-driven (not `--dump-dom`-driven) smoke test could cover
it properly.

## Deferred

Out of scope for #278's acceptance criteria, filed as follow-up candidates
rather than blocking this PR:

- Automated pixel diffing between `screenshots/` runs (today: self-check
  assertions + manual visual review).
- Wiring `capture.mjs` into CI (today: a local, documented, reproducible
  command).
- True mobile-width (375px) viewport emulation via the DevTools Protocol,
  instead of headless Chrome's 500px `--window-size` floor.

Out of scope for #353, deferred for the same "ship the load-bearing
minimum" reason, since resolved by #362 (see the comparison table row
above for what shipped and what's still intentionally not reproduced):

- ~~Reproducing Radix's `ScrollArea` scrollbar/thumb markup with real
  `ResizeObserver`-driven sizing~~ — done in #362 with a hand-written
  vanilla-JS sizing routine.
- A live `?focus=` toggle in `index.html` (today: only `mikui.html`/
  `shadcn.html` read it directly; `index.html`'s iframes always load at
  the `?focus=button` default). `capture.mjs` and the host test cover all
  three focus states without it.

Out of scope for #277, filed as #372:

- Keyboard text editing on the canvas pane's `TextField` (`TextEditState`
  ↔ `AppTree` sync) — the control renders and is hit-testable, but typing
  into it does nothing today.
- A wasm32-shaped adapter for `mikui-wgpu`'s `InputRouter` (#176) — this
  pane composes the lower-level `PointerState`/`ScrollState` primitives
  directly instead, since it has no dialog/modal surface for
  `InputRouter`'s Tab-focus-trap contract to apply to; a future canvas
  host that *does* want a modal (a HUD confirm dialog, say) would want
  that adapter rather than re-deriving this pane's approach.

Out of scope for #277, unrelated to this pane specifically:

- `Primitive::Backdrop`/`Primitive::Image` support in
  `EmbeddedRenderer::render_into` — already tracked by #250.
- Wiring `webgpu-smoke.mjs` into CI, same status as `capture.mjs` above.
