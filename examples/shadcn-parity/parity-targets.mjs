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

/** The pinned shadcn/ui reference of this fixture (README.md "Pinned reference"). */
export const SHADCN_PIN = 'shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4';
export const SHADCN_STYLE = 'new-york-v4';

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
  // #276: font identity, opacity and the outline longhands, so a
  // fixture-only difference in any of them is a finding. Flex gaps are not
  // listed: `normal` vs `8px` is invisible on single-child elements, and the
  // gaps that matter show up in the bounding boxes below.
  'fontFamily',
  'fontWeight',
  'opacity',
  'outlineStyle',
  'outlineWidth',
  'outlineColor',
];

/** #276: bounding-box fields compared per target (px, `LENGTH_EPSILON_PX`
 * tolerance in compare-lib.mjs). `x`/`y` are only compared for targets that
 * name a `boundsRoot` — the two pages' absolute page offsets legitimately
 * differ (each page lists a different set of rows), so position is only
 * meaningful relative to a shared ancestor. `width`/`height` are always
 * compared. */
export const BOUNDS_FIELDS = ['x', 'y', 'width', 'height'];

/**
 * `focusMode`, when set, names which `?focus=` run this target's
 * `:focus-visible` state is captured under — `captureReport` hard-fails if
 * the element doesn't actually match `:focus-visible` during that run
 * (asserting unfocused values under a mismatched focus mode would silently
 * report a false "match" instead of no data at all). Omitted for targets
 * with no focus-visible recipe of their own.
 */

// #276: Input Group — the production `InputGroup` DOM recipe against the
// pinned input-group.tsx. Selectors share the `.parity-input-groups`
// wrapper (fixture layout only); every other hook is a `data-slot`/
// `data-align` attribute both sides really carry. mikui-core's lowering
// puts a plain add-on straight under the inline row and renders an action
// as a bare `<button>`; shadcn wraps an inline action in its own
// `input-group-addon` div, so the inline-end add-on selector differs per
// side by design. Block add-ons compare the *footer/header box*: shadcn's
// single block addon (label and button together, the pinned same-row
// composition) against mikui's `.input-group-start`/`.input-group-end` row
// when the production recipe lowers one, else the bare block `<p>` it
// lowers on older bases (a real structural finding there, not a fixture
// mismatch). The inline-end addon is the one mikui `<p>` against shadcn's
// text addon (same box semantics: padding included).
const IG = '.parity-input-groups > [data-slot="input-group"]';
function inputGroupTargets() {
  const t = (name, state, mikui, shadcn, extra = {}) => ({
    name, component: 'input-group', state, mikui, shadcn, boundsRoot: null, ...extra,
  });
  return [
    t('input-group-inline', 'idle', `${IG}:nth-child(1)`, `${IG}:nth-child(1)`, { boundsRoot: '.parity-input-groups' }),
    t('input-group-inline-control', 'idle', `${IG}:nth-child(1) [data-slot="input-group-control"]`, `${IG}:nth-child(1) [data-slot="input-group-control"]`, { boundsRoot: `${IG}:nth-child(1)` }),
    t('input-group-inline-addon-start', 'idle', `${IG}:nth-child(1) [data-slot="input-group-addon"][data-align="inline-start"]`, `${IG}:nth-child(1) [data-slot="input-group-addon"][data-align="inline-start"]`, { boundsRoot: `${IG}:nth-child(1)` }),
    t('input-group-inline-addon-end', 'idle', `${IG}:nth-child(1) [data-slot="input-group-addon"][data-align="inline-end"]`, `${IG}:nth-child(1) > [data-align="inline-end"]:nth-of-type(2)`, { boundsRoot: `${IG}:nth-child(1)` }),
    t('input-group-inline-action', 'idle', `${IG}:nth-child(1) button`, `${IG}:nth-child(1) button`, { boundsRoot: `${IG}:nth-child(1)` }),
    t('input-group-textarea', 'idle', `${IG}:nth-child(2)`, `${IG}:nth-child(2)`, { boundsRoot: '.parity-input-groups' }),
    t('input-group-textarea-control', 'idle', `${IG}:nth-child(2) [data-slot="input-group-control"]`, `${IG}:nth-child(2) [data-slot="input-group-control"]`, { boundsRoot: `${IG}:nth-child(2)` }),
    t('input-group-textarea-addon-block-start', 'idle', `${IG}:nth-child(2) > :is(.input-group-start, p[data-align="block-start"])`, `${IG}:nth-child(2) > [data-slot="input-group-addon"][data-align="block-start"]`, { boundsRoot: `${IG}:nth-child(2)` }),
    t('input-group-textarea-addon-block-end', 'idle', `${IG}:nth-child(2) > :is(.input-group-end, p[data-align="block-end"])`, `${IG}:nth-child(2) > [data-slot="input-group-addon"][data-align="block-end"]`, { boundsRoot: `${IG}:nth-child(2)` }),
    t('input-group-textarea-action', 'idle', `${IG}:nth-child(2) button`, `${IG}:nth-child(2) button`, { boundsRoot: `${IG}:nth-child(2)` }),
    t('input-group-disabled', 'disabled', `${IG}:nth-child(3)`, `${IG}:nth-child(3)`, { boundsRoot: '.parity-input-groups' }),
    t('input-group-disabled-control', 'disabled', `${IG}:nth-child(3) [data-slot="input-group-control"]`, `${IG}:nth-child(3) [data-slot="input-group-control"]`, { boundsRoot: `${IG}:nth-child(3)` }),
    t('input-group-disabled-addon', 'disabled', `${IG}:nth-child(3) [data-slot="input-group-addon"][data-align="inline-start"]`, `${IG}:nth-child(3) [data-slot="input-group-addon"][data-align="inline-start"]`, { boundsRoot: `${IG}:nth-child(3)` }),
    // The ring is on the group, while `:focus-visible` matches the editor
    // inside it — `focusWithin` makes captureReport assert that instead.
    t('input-group-focus-ring', 'focus-visible', `${IG}:nth-child(1)`, `${IG}:nth-child(1)`, { focusMode: 'input-group', focusWithin: true, boundsRoot: '.parity-input-groups' }),
  ];
}

/** Selector of the element that receives real keyboard focus under
 * `?focus=input-group` (both pages) — the first group's editor. */
export const INPUT_GROUP_FOCUS_SELECTOR = `${IG}:nth-child(1) [data-slot="input-group-control"]`;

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
  // Badge (#580/#598): both pages render a plain `<span>` per variant (see
  // src/lib.rs's `badges()` / shadcn.html's markup), so — unlike Switch/
  // Slider below — this is a real same-element-type comparison, not a
  // structural divergence. Each variant gets its own entry (not
  // representative-collapsed like scroll-item above): the six recipes
  // genuinely differ in backgroundColor/color/borderColor, which is
  // exactly what this diff exists to catch.
  {
    name: 'badge-default',
    mikui: '.parity-badge-row > span:nth-child(1)',
    shadcn: '.parity-badge-row > span:nth-child(1)',
  },
  {
    name: 'badge-secondary',
    mikui: '.parity-badge-row > span:nth-child(2)',
    shadcn: '.parity-badge-row > span:nth-child(2)',
  },
  {
    name: 'badge-destructive',
    mikui: '.parity-badge-row > span:nth-child(3)',
    shadcn: '.parity-badge-row > span:nth-child(3)',
  },
  {
    name: 'badge-outline',
    mikui: '.parity-badge-row > span:nth-child(4)',
    shadcn: '.parity-badge-row > span:nth-child(4)',
  },
  {
    name: 'badge-ghost',
    mikui: '.parity-badge-row > span:nth-child(5)',
    shadcn: '.parity-badge-row > span:nth-child(5)',
  },
  {
    name: 'badge-link',
    mikui: '.parity-badge-row > span:nth-child(6)',
    shadcn: '.parity-badge-row > span:nth-child(6)',
  },
  // Toggle Group / segmented-select (#580/#598): both pages render a plain
  // `<button>` per option (mikui: `.segmented-select-option`; shadcn:
  // `data-slot="toggle-group-item"`), so this is comparable the same way
  // Badge is. All three items from the enabled group: `data-[spacing=0]`'s
  // `first`/`last` variants give the first and third items different
  // border-radius than the middle one, so collapsing to one representative
  // item would hide that. Plus one item from the disabled group, for the
  // disabled recipe (opacity/pointer-events) neither of the other two
  // capture.
  {
    name: 'toggle-group-item-1-selected (list)',
    mikui: '.parity-toggle-group > button:nth-child(1)',
    shadcn: '.parity-toggle-group > button:nth-child(1)',
  },
  {
    name: 'toggle-group-item-2 (board)',
    mikui: '.parity-toggle-group > button:nth-child(2)',
    shadcn: '.parity-toggle-group > button:nth-child(2)',
  },
  {
    name: 'toggle-group-item-3 (table)',
    mikui: '.parity-toggle-group > button:nth-child(3)',
    shadcn: '.parity-toggle-group > button:nth-child(3)',
  },
  {
    name: 'toggle-group-item-disabled',
    mikui: '.parity-toggle-group-disabled > button:nth-child(1)',
    shadcn: '.parity-toggle-group-disabled > button:nth-child(1)',
  },
  ...inputGroupTargets(),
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
  {
    name: 'switch (#580/#598)',
    reason:
      'mikui-web renders Toggle as a native `<input type="checkbox" role="switch">` — ' +
      "no track/thumb DOM nodes to pair with shadcn's span-based " +
      '`Primitive.button`/`Primitive.span` pair, and a native checkbox\'s box-model ' +
      "computed values (height/width/border-radius) reflect the browser's own native " +
      "widget chrome, not this fixture's CSS — the same native-vs-custom-primitive " +
      'divergence `scroll-area-scrollbar/thumb` above documents, not a CSS gap ' +
      '(see README.md comparison table).',
  },
  {
    name: 'slider (#580/#598)',
    reason:
      'mikui-web renders Slider as a native `<input type="range">` — no separate ' +
      "track/range/thumb DOM nodes to pair with shadcn's three-`<span>` structure, and " +
      "a native range input's box-model computed values are the browser's own widget " +
      'chrome, not this fixture\'s CSS — same reasoning as `switch` above (see ' +
      'README.md comparison table).',
  },
];

/** Covers both of this fixture's actual focus-ring recipes: mikui.css's
 * `.btn:focus-visible` rule (button-focus-target) changes `box-shadow`/
 * `border-color`, but `crates/web/styles.css`'s `.text-field:focus-visible`/
 * `.scroll-area:focus-visible` rules (input-focus-target) change `outline`
 * instead. Reading only box-shadow/border-color would never show a
 * difference for an input-focus-target run, making the "actually changed"
 * regression assertion in mikui.html/shadcn.html falsely fail even though
 * the (outline) ring genuinely did paint — reading both covers whichever
 * property this run's target actually uses. Exported so mikui.html/
 * shadcn.html can capture an unfocused baseline, and read the focused
 * value back, with one shared definition of what "the focus ring" means. */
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
 * Injects a document-wide `transition: none !important; animation: none
 * !important` override and forces a style flush on `el` — review round 5's
 * (#406, PR #412) fix for a problem rounds 3-4's settle-poll
 * (`waitForStyleSettle`, removed in round 5) could never fully rule out:
 * under headless Chrome's `--virtual-time-budget` clock, a CSS transition
 * can freeze at an arbitrary intermediate frame, and polling the same
 * (frozen, non-final) value twice in a row is indistinguishable from "the
 * transition genuinely finished" — no amount of extra poll time fixes
 * that, since the clock itself might not be advancing. Disabling every
 * transition/animation before `.focus()` removes the thing being guessed
 * about instead of guessing harder: the computed value read immediately
 * after `.focus()` already *is* the final value, under any clock
 * behavior, because there is no transition left to finish.
 *
 * Call only in the `?computed=1` capture path, before `.focus()` — never
 * in the plain screenshot path, which still wants the real transition for
 * what gets screenshotted. The override is `*`-wide and `!important` so it
 * wins regardless of specificity, but it only affects *this capture step's
 * own measurement reliability*: `PROPERTIES` above never reads a
 * `transition-*` property, so it can't mask the real, separately-tracked
 * gap #427 covers (mikui-web's text-field/scroll-area CSS having no
 * transitions at all) — if a `transition-*` property is ever added to
 * `PROPERTIES`, it must be captured before this override runs, or this
 * comment's claim stops holding.
 */
export function disableTransitionsForCapture(el) {
  const style = document.createElement('style');
  style.textContent = '*, *::before, *::after { transition: none !important; animation: none !important; }';
  document.head.appendChild(style);
  // Force Chrome to actually resolve style under the override before the
  // caller proceeds to `.focus()` — reading any computed value back forces
  // that resolution; the specific property read doesn't matter.
  void getComputedStyle(el).boxShadow;
}

/**
 * #1214: matrix captures only. The caret of a focused field stands in the
 * measured text line, where it would count as ink. The Graphics tool leaves
 * it out with `--hide-caret`. Focus and the ring are unchanged.
 */
export function hideCaretForCapture() {
  const style = document.createElement('style');
  style.textContent = '* { caret-color: transparent !important; }';
  document.head.appendChild(style);
}

/**
 * Independently-authored focus-ring recipes for the "equals the actual
 * expected value" check below — not derived from the element being
 * tested, so a regression in its real CSS/markup shows up as a mismatch
 * instead of trivially matching itself (the failure mode a same-element
 * clone would have: changing mikui.css's `3px` to `2px` would change what
 * a clone of that same element computes too, so clone-vs-real could never
 * catch it — the exact reasoning that ruled out a clone-based oracle
 * before one was ever built).
 *
 * mikui: a literal copy of mikui.css's `.btn.parity-btn:focus-visible` and
 * crates/web/styles.css's `.text-field:focus-visible` declarations —
 * `var(--ring)`/`color-mix()` still resolve live against whichever theme
 * is active; only the selector/pseudo-class matching is bypassed.
 *
 * shadcn: not a hand-reconstructed box-shadow formula. Reading
 * dist/shadcn.css directly (not guessed from memory of Tailwind's ring
 * technique — the exact kind of guess this directory's README documents
 * going wrong before #406) showed `.shadow-xs` and the three
 * `focus-visible:ring-*`/`border-ring` utilities all write into the *same*
 * composite `box-shadow: var(--tw-inset-shadow), var(--tw-inset-ring-shadow),
 * var(--tw-ring-offset-shadow), var(--tw-ring-shadow), var(--tw-shadow)`
 * expression, so input.tsx's `shadow-xs` layers into the exact property
 * the ring utilities do — a hand-derived formula that missed this would
 * silently drop that layer for the input recipe alone. Only the utility
 * classes `dist/shadcn.css` shows actually feed `boxShadow`/`borderColor`
 * are listed below, not the full class string, so an unrelated class
 * change elsewhere (padding, color) can't make this list stale.
 */
const EXPECTED_FOCUS_RING = {
  mikui: {
    button:
      'outline: none; border-color: var(--ring); ' +
      'box-shadow: 0 0 0 3px color-mix(in oklab, var(--ring) 50%, transparent);',
    // #647: the `shadow-xs` layer from the base `.text-field` rule stays
    // alongside the ring on focus (mirrored below), same as shadcn's own
    // composite — see this module's doc above. Ring before shadow-xs,
    // matching crates/web/styles.css's own ordering comment.
    input:
      'border-color: var(--ring, #3b82f6); outline: 2px solid transparent; outline-offset: 2px; ' +
      'box-shadow: 0 0 0 3px color-mix(in oklab, var(--ring, #3b82f6) 50%, transparent), ' +
      '0 1px 2px 0 rgb(0 0 0 / 0.05);',
  },
  shadcn: {
    button: ['outline-none', 'focus-visible:border-ring', 'focus-visible:ring-[3px]', 'focus-visible:ring-ring/50'],
    // Same three ring utilities as button, plus `shadow-xs` — see this
    // module's doc above for why that needs including too.
    input: [
      'outline-none',
      'shadow-xs',
      'focus-visible:border-ring',
      'focus-visible:ring-[3px]',
      'focus-visible:ring-ring/50',
    ],
  },
};

/**
 * Returns the known-correct `focusRingSignature` for `side`'s `mode`
 * recipe (`null` if this `(side, mode)` isn't covered — today, only
 * `'button'`/`'input'`, matching the two modes `compare-computed-
 * styles.mjs` actually drives; `'invalid'`'s extra aria-invalid-ring
 * interaction is deliberately not covered, see its mikui.html/shadcn.html
 * call site), via a disposable probe element of the same tag as `el`,
 * appended to `document.body` so theme-scoped custom properties
 * (`--ring`, `.dark`) resolve the same way they would for the real
 * element.
 *
 * mikui's probe is never focused — its recipe is applied directly as
 * inline style, so there's nothing to steal `document.activeElement` away
 * from. shadcn's probe *is* given real focus, since its ring composite
 * depends on several `--tw-ring-*` custom properties that only a real
 * `:focus-visible` match sets (see the module doc above: reading
 * dist/shadcn.css showed a hand-derived formula would also have to
 * replicate the `shadow-xs` layer for the input recipe, not just the ring
 * utilities — real focus gets both for free from the same compiled CSS).
 * Call only
 * *after* `captureReport` has already read the real focus target —
 * focusing this probe moves `document.activeElement` away from it, which
 * would make a `focusMode`-matching target in `TARGETS` stop matching
 * `:focus-visible` mid-capture, the exact "steals focus" bug an earlier
 * draft of this mechanism hit (see the PR thread).
 *
 * `outlineColor` (one of `focusRingSignature`'s five fields) resolves to
 * `currentColor` whenever a recipe's `outline` is `none`/unset rather than
 * an explicit color (mikui's button recipe; shadcn's `outline-none`
 * utility only sets `outline-style`, not `outline-color` — confirmed by
 * reading dist/shadcn.css), so it tracks the element's inherited `color`,
 * which has nothing to do with the focus ring itself. A bare probe with no
 * other styling resolves a *different* `color` than the real target (a
 * white button label vs. this probe's default near-black), which would
 * fail the signature comparison below over a property neither recipe
 * actually varies by focus state. Copying the real element's own resolved
 * `color` onto the probe — not any part of its focus-ring recipe —
 * neutralizes that, without affecting the box-shadow/border-color
 * comparison this function actually exists to verify.
 */
export function captureExpectedFocusRingSignature(side, mode, el) {
  const recipe = EXPECTED_FOCUS_RING[side]?.[mode];
  if (!recipe) return null;

  const probe = document.createElement(el.tagName);
  document.body.appendChild(probe);
  probe.style.color = getComputedStyle(el).color;
  if (typeof recipe === 'string') {
    probe.style.cssText += `;${recipe}`;
  } else {
    probe.classList.add(...recipe);
    probe.focus();
  }
  probe.style.position = 'fixed';
  probe.style.top = '-9999px';
  probe.style.left = '-9999px';
  const signature = focusRingSignature(probe);
  probe.remove();
  return signature;
}

/**
 * Captures `PROPERTIES` for every `TARGETS` entry on whichever side this
 * page is (`side`: `'mikui'` or `'shadcn'`), under the page's current
 * `?focus=` mode. Call only after the page's own self-check has already
 * passed and, in `?computed=1` mode, after `disableTransitionsForCapture`
 * has run and `.focus()` has fired — see that function's doc above for why
 * this capture path disables transitions outright rather than waiting for
 * one to finish.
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
    const focused = target.focusWithin ? el.querySelector(':focus-visible') !== null : el.matches(':focus-visible');
    if (target.focusMode === currentFocusMode && !focused) {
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

/**
 * #276: bounding boxes for every `TARGETS` entry, in a shape separate from
 * `captureReport`'s style values (so `oracle/web-report.json`'s
 * `shadcn_raw` consumers are unaffected). `x`/`y` are relative to the
 * target's `boundsRoot` top-left when it names one, otherwise `null`
 * (size-only comparison, see `BOUNDS_FIELDS`).
 */
export function captureBounds(side) {
  const report = {};
  for (const target of TARGETS) {
    const el = document.querySelector(target[side]);
    if (!el) throw new Error(`target "${target.name}" (${side}): selector matched nothing`);
    const rect = el.getBoundingClientRect();
    let x = null;
    let y = null;
    if (target.boundsRoot) {
      const root = document.querySelector(target.boundsRoot)?.getBoundingClientRect();
      if (!root) throw new Error(`target "${target.name}" (${side}): boundsRoot "${target.boundsRoot}" matched nothing`);
      x = rect.left - root.left;
      y = rect.top - root.top;
    }
    report[target.name] = { x, y, width: rect.width, height: rect.height };
  }
  return report;
}

/**
 * #276: comparisons this runner does not (yet) perform, recorded as
 * `unverified` in the result contract instead of being silently absent.
 * Each entry names the component, the missing dimension and why.
 */
export const UNVERIFIED = [
  {
    component: 'popover-overlay',
    backend: 'dom',
    state: 'open',
    reason:
      'No shared Popover on main (draft #1132); Dialog/Tooltip/Dropdown need an opened portalled ' +
      'overlay on both pages, which this fixture does not mount yet.',
  },
  { component: 'button', backend: 'native-wgpu', state: 'all', reason: 'Native capture comparison is not part of the browser runner; conformance snapshot (#590) covers resolved tokens only.' },
  { component: 'text-field', backend: 'native-wgpu', state: 'all', reason: 'Same as button: no rendered-capture comparison yet.' },
  { component: 'input-group', backend: 'native-wgpu', state: 'all', reason: 'Same as button: no rendered-capture comparison yet.' },
  { component: 'button', backend: 'dom', state: 'rtl', reason: 'Fixture pages have no direction switch yet.' },
  { component: 'text-field', backend: 'dom', state: 'rtl', reason: 'Fixture pages have no direction switch yet.' },
  { component: 'input-group', backend: 'dom', state: 'rtl', reason: 'Fixture pages have no direction switch yet.' },
  {
    component: 'input-group',
    backend: 'dom',
    state: 'split-footer',
    reason:
      'Two separate block-end add-ons (the pinned docs composition) have no mikui-core counterpart: ' +
      '`InputGroup` lowers every BlockEnd slot into one footer row. Only the same-row footer is compared.',
  },
  { component: 'input-group', backend: 'dom', state: 'invalid', reason: 'Production recipe has an aria-invalid rule; fixture has no invalid group row yet.' },
  { component: 'button', backend: 'console', state: 'all', reason: 'Console interaction and semantics are tracked in their own evidence column.' },
];

/**
 * #276: Catalogue pages (shadcn registry slugs) that have no fixture targets
 * yet. `compare-computed-styles.mjs --component <id>` answers these with a
 * structured `unverified` result (exit 0) before opening Chrome, so the app
 * can explain the missing coverage; an id in neither this list nor the
 * supported set is an error. Keep in step with the Catalogue registry.
 */
export const PLANNED_COMPONENTS = [
  'accordion', 'alert', 'alert-dialog', 'aspect-ratio', 'attachment', 'avatar', 'breadcrumb',
  'bubble', 'button-group', 'calendar', 'carousel', 'chart', 'checkbox', 'collapsible',
  'combobox', 'command', 'context-menu', 'data-table', 'date-picker', 'dialog', 'direction',
  'drawer', 'dropdown-menu', 'empty', 'field', 'form', 'hover-card', 'input-otp', 'item',
  'kbd', 'label', 'marker', 'menubar', 'message', 'message-scroller', 'native-select',
  'navigation-menu', 'pagination', 'popover', 'progress', 'radio-group', 'resizable',
  'select', 'separator', 'sheet', 'sidebar', 'skeleton', 'slider', 'sonner', 'spinner',
  'switch', 'table', 'tabs', 'textarea', 'toast', 'toggle', 'tooltip', 'typography',
];

/**
 * #1214: the capture matrix, one row per compared family (key: the runner's
 * component name). `states` are the captured states and the `?focus=` mode
 * that produces each one (`focus`): the page always focuses something, so a
 * family's idle state focuses a control that the shot then hides. `wrapper`
 * isolates the family; `box` is the measured box (corner curvature) and `text`
 * the measured text line, per page (the Graphics renderer's counterpart is
 * `examples/wgpu-screenshot/src/shadcn_parity_measure.rs`). `height` is the
 * window height of all three sources and `sheetWidth` the part of it (from
 * x = 0) a contact sheet shows. `border` marks a bordered box: its width and
 * how far inside the box a row is still clear of text.
 */
const both = (selector) => ({ mikui: selector, shadcn: selector });
export const MATRIX_FAMILIES = {
  card: {
    focus: { idle: 'button' },
    height: 300,
    sheetWidth: 440,
    wrapper: '.parity-card',
    border: { width: 1, clear: 20 },
    box: both('.parity-card'),
    text: { mikui: '.parity-card-title', shadcn: '[data-slot="card-title"]' },
    string: 'Team members',
  },
  button: {
    focus: { idle: 'input', 'focus-visible': 'button' },
    height: 140,
    sheetWidth: 520,
    wrapper: '.parity-button-row',
    box: { mikui: '.parity-btn-focus-target', shadcn: '#focus-target' },
    text: { mikui: '.parity-btn-focus-target', shadcn: '#focus-target' },
    string: 'Keyboard focus',
  },
  input: {
    focus: { idle: 'button', 'focus-visible': 'input' },
    height: 260,
    sheetWidth: 380,
    wrapper: '.parity-input-row',
    border: { width: 1, clear: 12 },
    box: { mikui: '.parity-input-focus-target', shadcn: '#input-focus-target' },
    text: { mikui: '.parity-input-focus-target', shadcn: '#input-focus-target' },
    string: 'Keyboard focus',
    placeholder: true,
  },
  badge: {
    focus: { idle: 'button' },
    height: 100,
    sheetWidth: 440,
    wrapper: '.parity-badge-row',
    box: both('.parity-badge-row > span:nth-child(1)'),
    text: both('.parity-badge-row > span:nth-child(1)'),
    string: 'New',
  },
  scroll: {
    focus: { idle: 'button' },
    height: 290,
    sheetWidth: 380,
    wrapper: '.parity-scroll',
    box: both('.parity-scroll'),
    text: both('.parity-scroll-item:first-child'),
    string: 'Item 01',
  },
  toggle: {
    focus: { idle: 'button' },
    height: 120,
    sheetWidth: 520,
    wrapper: '.parity-toggle-group-row',
    box: both('.parity-toggle-group > button:nth-child(1)'),
    text: both('.parity-toggle-group > button:nth-child(1)'),
    string: 'List',
  },
};

/**
 * #276: components whose paired reference/Mikui screenshots the runner can
 * write (`--out-dir`). `selector` is the wrapper both pages share, `focus`
 * maps each captured state to the `?focus=` mode that produces it (the same
 * scripted modes the measured styles use) and `height` is the window height
 * that fits the isolated component at every captured viewport.
 */
export const SHOT_TARGETS = {
  // #1214: the six compared families, derived from the one matrix table.
  ...Object.fromEntries(Object.entries(MATRIX_FAMILIES).map(([name, f]) => [
    name,
    { selector: f.wrapper, focus: f.focus, height: f.height },
  ])),
  'input-group': {
    selector: '.parity-input-groups',
    focus: { idle: 'button', 'focus-visible': 'input-group' },
    height: 420,
  },
};

/** The family whose wrapper a `?shot=` selector names, or `null`. */
export const matrixFamilyOf = (selector) => Object.keys(MATRIX_FAMILIES).find((name) => MATRIX_FAMILIES[name].wrapper === selector) ?? null;

/** Selectors of mikui.css rules that restyle Button and Badge themselves. */
const FIXTURE_SKIN = /\.(btn|badge)(-[a-z]+)?\.parity-(btn|badge)(?![-\w])/;
/** The Input rules mix layout (`width`, kept) with these properties of the Input itself. */
const FIXTURE_INPUT = '.text-field.parity-input';
const FIXTURE_INPUT_SKIN = ['height', 'border-radius', 'font-size', 'line-height'];

/**
 * #1214: matrix captures only (`?matrix=1`). Removes from the loaded
 * stylesheets every rule that restyles Button or Badge, and the properties that
 * restyle Input, so a capture shows the renderer rather than the fixture's own
 * stylesheet. Returns what was removed (for Input, selector and properties) and
 * fails when either is not found.
 */
export async function removeFixtureSkinRules() {
  const links = [...document.querySelectorAll('link[rel="stylesheet"]')];
  await Promise.all(links.map((link) => link.sheet ?? new Promise((done, fail) => {
    link.addEventListener('load', done, { once: true });
    link.addEventListener('error', () => fail(new Error(`stylesheet ${link.href} did not load`)), { once: true });
  })));
  const removed = [];
  const strip = (owner) => {
    for (let i = owner.cssRules.length - 1; i >= 0; i -= 1) {
      const rule = owner.cssRules[i];
      if (rule.selectorText !== undefined && rule.selectorText.split(',').every((part) => FIXTURE_SKIN.test(part))) {
        removed.unshift(rule.selectorText);
        owner.deleteRule(i);
      } else if (rule.selectorText === FIXTURE_INPUT) {
        const present = FIXTURE_INPUT_SKIN.filter((name) => rule.style.getPropertyValue(name) !== '');
        for (const name of present) rule.style.removeProperty(name);
        if (present.length) removed.unshift(`${FIXTURE_INPUT} { ${present.join(', ')} }`);
      } else if (rule.cssRules?.length) strip(rule);
    }
  };
  for (const sheet of document.styleSheets) strip(sheet);
  if (!removed.some((rule) => FIXTURE_SKIN.test(rule))) throw new Error('matrix: found no Button or Badge fixture rule to remove');
  if (!removed.some((rule) => rule.startsWith(FIXTURE_INPUT))) throw new Error('matrix: found no Input fixture rule to remove');
  return removed;
}

/**
 * Screenshot mode (`?shot=<selector>` on either page): after the page's own
 * self-check passed, hide everything outside `selector` so the capture shows
 * only that component, at the same position on both pages. Done last so the
 * scripted focus and every measured value are unaffected; an element hidden
 * here simply loses focus, which is how the `idle` state drops the focus
 * ring of the (otherwise unrelated) button focus target.
 */
export function isolateForShot(selector, dir = null, side = 'mikui', removedRules = []) {
  const target = document.querySelector(selector);
  if (!target) throw new Error(`shot: selector "${selector}" matched nothing`);
  // #276: `?dir=rtl|ltr` scopes the component like the shared Direction
  // provider (a `dir` attribute on its wrapper).
  if (dir === 'rtl' || dir === 'ltr') target.setAttribute('dir', dir);
  for (let node = target; node !== document.body; node = node.parentElement) {
    for (const sibling of node.parentElement.children) {
      if (sibling !== node) sibling.style.display = 'none';
    }
  }
  // What this very page instance observes, recomputed on demand so the runner
  // can read it after it has set the viewport and just before the screenshot
  // of the same instance (no separate probe launch).
  const family = matrixFamilyOf(selector);
  if (family) {
    window.__shotReport = () => familyShotReport(family, side, removedRules);
    return;
  }
  const named = (name) => document.querySelector(TARGETS.find((t) => t.name === name)[side]);
  const rect = (el) => {
    const r = el.getBoundingClientRect();
    return { x: r.x, y: r.y, width: r.width, height: r.height };
  };
  window.__shotReport = () => {
    const group = named('input-group-inline');
    const editor = named('input-group-inline-control');
    const start = rect(named('input-group-inline-addon-start'));
    const end = rect(named('input-group-inline-addon-end'));
    const active = document.activeElement;
    return {
      ready: document.documentElement.dataset.smoke === 'pass',
      viewport: { width: innerWidth, height: innerHeight, dpr: devicePixelRatio },
      group: rect(group),
      direction: { group: getComputedStyle(group).direction, editor: getComputedStyle(editor).direction },
      placement: { startBeforeEnd: start.x < end.x, startX: start.x, endX: end.x },
      focus: {
        withinGroup: group.contains(active) && active.matches(':focus-visible'),
        // The editor itself, not any focusable descendant such as the action.
        editorFocused: active === editor && active.matches(':focus-visible'),
        active: active ? active.tagName : null,
      },
      editorFamily: getComputedStyle(editor).fontFamily,
      fonts: captureFonts(),
    };
  };
}

const rectOf = (r) => ({ x: r.x, y: r.y, width: r.width, height: r.height });

const only = (selector) => {
  const found = document.querySelectorAll(selector);
  if (found.length !== 1) throw new Error(`shot: selector "${selector}" matched ${found.length} elements, expected 1`);
  return found[0];
};

/** Any computed CSS colour as sRGB bytes, painted over `under`. */
function paintedColor(colors) {
  const canvas = document.createElement('canvas');
  canvas.width = 1;
  canvas.height = 1;
  const context = canvas.getContext('2d', { willReadFrequently: true });
  for (const color of colors) {
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
  }
  return [...context.getImageData(0, 0, 1, 1).data].slice(0, 3);
}

/** Background colours from the page down to `el`, painted in order. */
function backgroundsOf(el) {
  const chain = [];
  for (let node = el; node; node = node.parentElement) chain.unshift(getComputedStyle(node).backgroundColor);
  return ['#fff', ...chain];
}

/** The style that paints the measured glyphs: a placeholder has its own, which the field's does not show. */
const glyphStyle = (el, placeholder) => getComputedStyle(el, placeholder ? '::placeholder' : null);

/** The measured text line: its bounds, string, line count and colours. */
function textLine(el, placeholder) {
  const style = glyphStyle(el, placeholder);
  let bounds;
  let lineCount;
  let string;
  if (placeholder) {
    // A placeholder has no text node: its line is laid out in the content box.
    const box = el.getBoundingClientRect();
    const own = getComputedStyle(el);
    const context = document.createElement('canvas').getContext('2d');
    context.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
    string = el.placeholder;
    const px = (v) => parseFloat(v) || 0;
    const left = box.x + px(own.borderLeftWidth) + px(own.paddingLeft);
    const height = px(own.lineHeight) || px(own.fontSize) * 1.2;
    bounds = { x: left, y: box.y + (box.height - height) / 2, width: context.measureText(string).width, height };
    lineCount = 1;
  } else {
    const range = document.createRange();
    range.selectNodeContents(el);
    const rects = [...range.getClientRects()];
    bounds = rectOf(range.getBoundingClientRect());
    lineCount = new Set(rects.map((r) => Math.round(r.top))).size;
    string = el.textContent.trim();
  }
  const background = paintedColor(backgroundsOf(el));
  const color = paintedColor([`rgb(${background.join(' ')})`, style.color]);
  return { bounds, string, lineCount, color, background, fontWeight: style.fontWeight };
}

/**
 * #1214: what this page observes for one matrix family, read just before the
 * screenshot of the same page instance.
 */
export function familyShotReport(family, side, removedRules = []) {
  const entry = MATRIX_FAMILIES[family];
  const wrapper = only(entry.wrapper);
  const box = only(entry.box[side]);
  const textElement = only(entry.text[side]);
  const active = document.activeElement;
  const state = box.matches(':focus-visible') ? 'focus-visible' : wrapper.contains(active) || wrapper.matches(':focus-within') ? 'focus-elsewhere' : 'idle';
  return {
    component: family,
    ready: document.documentElement.dataset.smoke === 'pass',
    theme: box.closest('.dark') ? 'dark' : 'light',
    state,
    direction: getComputedStyle(box).direction,
    viewport: { width: innerWidth, height: innerHeight, dpr: devicePixelRatio },
    editorFamily: glyphStyle(textElement, Boolean(entry.placeholder)).fontFamily,
    fonts: captureFonts(),
    box: rectOf(box.getBoundingClientRect()),
    text: textLine(textElement, Boolean(entry.placeholder)),
    removedRules,
  };
}

/**
 * #276: which font the page actually used, not just what it declared. The
 * fixture's Lato override comes from tokens.css (`--font-sans` with three
 * `@font-face` files); `faces` is the document's FontFace list with its real
 * load status, `declared` the computed family of the page body.
 */
export function captureFonts() {
  const faces = [...document.fonts].map((f) => ({ family: f.family.replace(/^"|"$/g, ''), weight: f.weight, status: f.status }));
  return {
    declared: getComputedStyle(document.body).fontFamily,
    override: getComputedStyle(document.documentElement).getPropertyValue('--font-sans').trim() || null,
    latoChecks: { regular: document.fonts.check('400 14px Lato'), medium: document.fonts.check('500 14px Lato'), bold: document.fonts.check('700 14px Lato') },
    faces,
  };
}

/**
 * #276: the requested measurement scenario. `?dir=rtl|ltr` scopes the Input
 * Group wrapper (the DOM equivalent of the shared Direction provider) before
 * any style or bounds are read; `?groupWidth=<px>` is already applied by the
 * pages as a CSS cap. Returns what the page actually resolved, so the runner
 * checks the measured case really is the requested one.
 */
export function applyScenario(params) {
  const wrapper = document.querySelector('.parity-input-groups');
  const dir = params.get('dir');
  if (wrapper && (dir === 'rtl' || dir === 'ltr')) wrapper.setAttribute('dir', dir);
  return {
    requested: { dir: dir ?? null, groupWidth: params.get('groupWidth') ?? null },
    direction: wrapper ? getComputedStyle(wrapper).direction : null,
    groupWidth: wrapper ? wrapper.getBoundingClientRect().width : null,
    wrapper: Boolean(wrapper),
  };
}
