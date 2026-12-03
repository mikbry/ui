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
 * Captures `PROPERTIES` for every `TARGETS` entry on whichever side this
 * page is (`side`: `'mikui'` or `'shadcn'`), under the page's current
 * `?focus=` mode. Call only after the page's own self-check has already
 * passed and `document.getAnimations()` has settled, so no Tailwind
 * `transition-all`/`transition-[color,box-shadow]` is still mid-flight.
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
