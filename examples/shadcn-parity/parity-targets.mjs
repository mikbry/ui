// Shared target/property definitions for #406's automated DOM-vs-shadcn
// computed-style diff. Imported by both mikui.html/shadcn.html (in-browser,
// to capture each page's own report) and compare-computed-styles.mjs
// (Node, to label the diff output) — one definition, not three, so a future
// fixture change (a renamed class, an added component) only has to update
// this file for both the capture and the comparison to stay in sync.
//
// Each target names exactly one element per page via an explicit selector
// pair, never a shared `.parity-*` class matched by document order: three
// of this fixture's own elements have no `.parity-*` counterpart on one
// side (the card's title/description/content slots are `data-slot`-only on
// the shadcn side, see README.md), and index-based matching would silently
// pair the wrong two elements if a target were ever inserted or removed
// without updating every list in lockstep. `captureReport` below asserts
// each selector matches exactly one element for the same reason: a renamed
// class must fail loudly, not silently drop coverage.

/** Longhand-only: shorthand properties (`padding`, `border-radius`, ...)
 * resolve inconsistently across engines when the four sides/corners
 * differ, and per-corner `border-radius` is explicitly what #406 asks for. */
export const PROPERTIES = [
  'fontSize',
  'lineHeight',
  'paddingTop',
  'paddingRight',
  'paddingBottom',
  'paddingLeft',
  'borderTopLeftRadius',
  'borderTopRightRadius',
  'borderBottomRightRadius',
  'borderBottomLeftRadius',
  'height',
  'borderTopWidth',
  'borderRightWidth',
  'borderBottomWidth',
  'borderLeftWidth',
  'borderTopColor',
  'borderRightColor',
  'borderBottomColor',
  'borderLeftColor',
  'boxShadow',
  'backgroundColor',
  'color',
];

/**
 * `focusMode`, when set, names which `?focus=` run this target's
 * `:focus-visible` state is captured under — `captureReport` hard-fails if
 * the element doesn't actually match `:focus-visible` during that run
 * (asserting unfocused values under a mismatched focus mode would silently
 * report a false "match" instead of no data at all). Omitted for targets
 * with no focus-visible recipe of their own.
 */
export const TARGETS = [
  { name: 'card', mikui: '.parity-card', shadcn: '[data-slot="card"]' },
  { name: 'card-header', mikui: '.parity-card-header', shadcn: '[data-slot="card-header"]' },
  { name: 'card-title', mikui: '.parity-card-title', shadcn: '[data-slot="card-title"]' },
  {
    name: 'card-description',
    mikui: '.parity-card-description',
    shadcn: '[data-slot="card-description"]',
  },
  { name: 'card-content', mikui: '.parity-card-content', shadcn: '[data-slot="card-content"]' },
  { name: 'card-footer', mikui: '.parity-card-footer', shadcn: '[data-slot="card-footer"]' },
  {
    name: 'card-footer-cancel (button, outline)',
    mikui: '.parity-card-footer > button:nth-child(1)',
    shadcn: '[data-slot="card-footer"] > button:nth-child(1)',
  },
  {
    name: 'card-footer-invite (button, default)',
    mikui: '.parity-card-footer > button:nth-child(2)',
    shadcn: '[data-slot="card-footer"] > button:nth-child(2)',
  },
  {
    name: 'button-default',
    mikui: '.parity-button-row > button:nth-child(1)',
    shadcn: '.parity-button-row > button:nth-child(1)',
  },
  {
    name: 'button-outline',
    mikui: '.parity-button-row > button:nth-child(2)',
    shadcn: '.parity-button-row > button:nth-child(2)',
  },
  {
    name: 'button-disabled',
    mikui: '.parity-button-row > button:nth-child(3)',
    shadcn: '.parity-button-row > button:nth-child(3)',
  },
  {
    name: 'button-focus-target',
    mikui: '.parity-btn-focus-target',
    shadcn: '#focus-target',
    focusMode: 'button',
  },
  { name: 'input-default', mikui: '.parity-input-default', shadcn: '.parity-input-default' },
  { name: 'input-disabled', mikui: '.parity-input-disabled', shadcn: '.parity-input-disabled' },
  { name: 'input-invalid', mikui: '.parity-input-invalid', shadcn: '.parity-input-invalid' },
  {
    name: 'input-focus-target',
    mikui: '.parity-input-focus-target',
    shadcn: '#input-focus-target',
    focusMode: 'input',
  },
  { name: 'scroll-area', mikui: '.parity-scroll', shadcn: '[data-slot="scroll-area"]' },
  // Representative only: all ten rows share the same class/recipe on both
  // pages (see src/lib.rs's `scroll_area()` / shadcn.html's markup), so
  // capturing the rest would repeat this one row's values ten times over.
  {
    name: 'scroll-item (representative)',
    mikui: '.parity-scroll-item:first-child',
    shadcn: '.parity-scroll-item:first-child',
  },
];

/** Named, not silently skipped: mikui-web's `ScrollArea` is a single native-
 * scrollbar `<div>` (README.md's "structural difference, not expected to
 * converge"), so there is no mikui DOM node to pair with shadcn's custom
 * `scroll-area-scrollbar`/`scroll-area-thumb` divs, and `getComputedStyle`
 * doesn't reliably read `::-webkit-scrollbar` pseudo-elements either way. */
export const NOT_COMPARABLE = [
  {
    name: 'scroll-area-scrollbar/thumb',
    reason:
      "mikui-web's ScrollArea has no scrollbar/thumb DOM node (native scrollbar) to pair " +
      "with shadcn's data-slot=\"scroll-area-scrollbar\"/\"scroll-area-thumb\" divs — a " +
      'structural difference, not a CSS gap (see README.md comparison table).',
  },
];

/**
 * Settle-poll tuning for #406's focus-ring capture (review round 3 on
 * PR #412): a longer fixed wait before reading `getComputedStyle` back is
 * still a guess, not a verification, no matter how generous the margin.
 * This instead polls the focused element's own `boxShadow`/
 * `borderTopColor` — the two properties mikui.css's `.btn:focus-visible`
 * rule and shadcn's `focus-visible:border-ring`/`focus-visible:ring-*`
 * utilities both actually drive through a real CSS `transition` (see
 * mikui.css's `.btn.parity-btn` rule and button.tsx's/input.tsx's own
 * `transition-all`/`transition-[color,box-shadow]`) — until
 * `SETTLE_STABLE_READS` consecutive reads, `SETTLE_POLL_INTERVAL_MS` apart,
 * come back byte-identical. Not `document.getAnimations()[...].finished`:
 * verified (see mikui.html's/shadcn.html's own module doc) that it hangs
 * forever under headless Chrome's `--virtual-time-budget` clock — this
 * reads computed style values directly in a loop instead, which depends
 * on no browser API that clock breaks. `SETTLE_MAX_WAIT_MS` is only a
 * last-resort cap so a genuinely stuck page can't hang the capture
 * forever; it is not what does the verifying, so a run that hits it still
 * returns whatever the last read was rather than throwing — a stuck page
 * is already a correctness problem this poll can't solve by waiting
 * longer, and the regression assertions in mikui.html/shadcn.html (not
 * this function) are what actually catch a value that never settled.
 */
export const SETTLE_POLL_INTERVAL_MS = 20;
const SETTLE_STABLE_READS = 5;
const SETTLE_MAX_WAIT_MS = 1500;

/** Covers both of this fixture's actual focus-ring recipes: mikui.css's
 * `.btn:focus-visible` rule (button-focus-target) changes `box-shadow`/
 * `border-color` under a real `transition`, but `crates/web/styles.css`'s
 * `.text-field:focus-visible`/`.scroll-area:focus-visible` rules
 * (input-focus-target) change `outline` instead — with no `transition`
 * property on `.text-field` at all. Reading only box-shadow/border-color
 * would never show a difference for an input-focus-target run, making the
 * "actually changed" regression assertion in mikui.html/shadcn.html
 * falsely fail even though the (outline) ring genuinely did paint —
 * reading both covers whichever property this run's target actually uses.
 * Exported so mikui.html/shadcn.html can capture an unfocused baseline
 * with the exact same signature `waitForStyleSettle` polls for. */
export function focusRingSignature(el) {
  const style = getComputedStyle(el);
  return [
    style.boxShadow,
    style.borderTopColor,
    style.outlineColor,
    style.outlineWidth,
    style.outlineStyle,
  ].join('|');
}

/**
 * Resolves once `el`'s `focusRingSignature` has read identically
 * `SETTLE_STABLE_READS` times in a row (or `SETTLE_MAX_WAIT_MS` has
 * elapsed), returning that signature. Call on the page's current focus
 * target before `captureReport`, so its box-shadow/border-color are read
 * back only once the focus-ring transition has actually finished, not
 * guessed-finished.
 *
 * KNOWN GAP (#406 review round 4, PR #412, not fixed — see the PR thread
 * for the investigation and the decision on how to proceed): instrumenting
 * this poll with `document.timeline.currentTime` showed that this sandbox's
 * headless Chrome, run with `--dump-dom --virtual-time-budget`, can freeze
 * the animation/transition clock indefinitely (observed up to the full
 * `SETTLE_MAX_WAIT_MS`), independent of `performance.now()`/`setTimeout`,
 * which keep advancing normally. When that happens, this function
 * correctly polls N-stable-reads of a value that is actually still at (or
 * near) its pre-focus starting frame, not the true final value — and
 * returns it as if settled, because repeated-identical reads can't tell
 * "finished" from "frozen." Measured for shadcn.html's button-focus-target
 * at desktop width: roughly 1 in 3 runs. The existing regression
 * assertions in mikui.html/shadcn.html mostly don't catch this (a frozen
 * mid-transition frame usually serializes differently from the literal
 * pre-focus baseline, so "differs from baseline" still passes; the frozen
 * value has already been stable far longer than the 100ms recheck
 * window). Racing the poll against `requestAnimationFrame` made the freeze
 * *more* frequent, not less, which points at the browser's own rendering
 * pipeline rather than anything pollable from script. The fixes that would
 * actually close this (disabling the transition for the capture, or
 * force-finishing it via the Web Animations API) change what this
 * mechanism verifies, so they're left for a deliberate decision rather
 * than applied here.
 */
export async function waitForStyleSettle(el) {
  let last = null;
  let stableCount = 0;
  const start = performance.now();
  for (;;) {
    const current = focusRingSignature(el);
    if (current === last) {
      stableCount += 1;
      if (stableCount >= SETTLE_STABLE_READS) return current;
    } else {
      stableCount = 0;
    }
    last = current;
    if (performance.now() - start >= SETTLE_MAX_WAIT_MS) return current;
    await new Promise((resolve) => setTimeout(resolve, SETTLE_POLL_INTERVAL_MS));
  }
}

/**
 * Captures `PROPERTIES` for every `TARGETS` entry on whichever side this
 * page is (`side`: `'mikui'` or `'shadcn'`), under the page's current
 * `?focus=` mode. Call only after the page's own self-check has already
 * passed and `waitForStyleSettle` above has resolved on the current focus
 * target, so no Tailwind `transition-all`/`transition-[color,box-shadow]`
 * is still mid-flight.
 *
 * Hard-fails (throws) on a selector matching zero or more than one element,
 * or on a `focusMode` target that doesn't actually match `:focus-visible`
 * when `focusMode` is the page's current run — see the module doc above
 * for why both would otherwise silently under-report.
 */
export function captureReport(side, currentFocusMode) {
  const report = {};
  for (const target of TARGETS) {
    const selector = target[side];
    const matches = document.querySelectorAll(selector);
    if (matches.length !== 1) {
      throw new Error(
        `target "${target.name}" (${side}): selector "${selector}" matched ${matches.length} elements, expected 1`,
      );
    }
    const el = matches[0];
    if (target.focusMode === currentFocusMode && !el.matches(':focus-visible')) {
      throw new Error(
        `target "${target.name}" (${side}): expected to match :focus-visible under focus=${currentFocusMode}, but did not`,
      );
    }
    const style = getComputedStyle(el);
    const values = {};
    for (const prop of PROPERTIES) values[prop] = style[prop];
    report[target.name] = values;
  }
  return report;
}
