// #590/#411: named, still-open gaps the parity runner finds every run, keyed
// `${target}/${property}` (no combo suffix; one entry covers every theme x
// width x focus combination). Entries are removed when fixed; a stale entry
// fails the run (see compare-lib.mjs partitionFindings).
//
// #276: the re-audit added bounding boxes, font identity, opacity and
// outline longhands plus the Input Group recipe. The entries below are the
// measured mismatches of that first run, each with its cause.
export const KNOWN_GAPS = {
  "input-group-disabled/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-inline-control/outlineColor":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-inline-control/outlineStyle":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-inline-control/outlineWidth":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-textarea-action/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-addon-block-end/bounds.y":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea-control/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea/bounds.height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-group-textarea/height":
    "Input Group production recipe (crates/web/styles.css .input-group, mikui-core lowering) diverges from the pinned input-group.tsx same-row recipe; the production fix is owned by the Input Group lane (#276).",
  "input-focus-target/outlineColor":
    "mikui text-field focus recipe keeps a transparent 2px outline (forced-colors fallback); pinned shadcn uses outline-style none. Invisible except in forced-colors mode (#276 re-audit).",
  "input-focus-target/outlineStyle":
    "mikui text-field focus recipe keeps a transparent 2px outline (forced-colors fallback); pinned shadcn uses outline-style none. Invisible except in forced-colors mode (#276 re-audit).",
  "input-focus-target/outlineWidth":
    "mikui text-field focus recipe keeps a transparent 2px outline (forced-colors fallback); pinned shadcn uses outline-style none. Invisible except in forced-colors mode (#276 re-audit).",
  "scroll-item (representative)/bounds.width":
    "Native scrollbar gutter, not a text advance: the pinned Radix viewport hides its scrollbar (scrollbar-width: none, ::-webkit-scrollbar display: none) and overlays a custom track, so the row fills the 318px content box; mikui's `.scroll-area` keeps the browser's native overflow-y: auto scrollbar (#328/#395), which on classic-scrollbar platforms (Linux; hosted job 152932038251 ran Chrome 158.0.8127.88) takes a 10px gutter (308px) and on macOS overlay scrollbars takes none (318px). Known only at exactly 308px vs 318px (KNOWN_GAP_VALUE_SCOPES) and tolerated absent only on darwin (PLATFORM_ABSENT_GAPS); a real fix is a production ScrollArea decision (#276 re-audit).",
  // Forced-colors outline rows of the #1150 Input Group production change: the textarea and disabled
  // editors keep a transparent 2px outline. Known only at the values in OUTLINE_SCOPE below.
  "input-group-textarea-control/outlineStyle":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-textarea-control/outlineWidth":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-textarea-control/outlineColor":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-disabled-control/outlineStyle":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-disabled-control/outlineWidth":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
  "input-group-disabled-control/outlineColor":
    "Editor keeps `outline: 2px solid transparent` for forced-colors (crates/web forbids outline:none near :focus-visible); the pinned recipe sets outline-style none. Intentional accessibility difference, not to be fixed (#276).",
};

/**
 * #276: gaps measured with macOS system fonts that do not reproduce on the
 * Ubuntu CI runner (PR #1147: job 152830771361 reported seven stale keys).
 * Each remaining entry is a font-metric effect of a real, unfixed difference.
 * History: sixteen Badge/Button/Card/Toggle Group `bounds.width` entries (five of
 * them here as Linux-absent) described label widths sampled before
 * `document.fonts.ready`; both pages now wait for the faces before reading any
 * style or bounds, the widths are identical on macOS and CI (job
 * 152932038251, daf361c2, reported eleven of them stale on Linux) and the
 * entries were removed as obsolete rather than narrowed.
 * - `input-group-textarea-control/(height|bounds.height)`: mikui's editor has
 *   `line-height: normal`, the pinned textarea 20px, so rows x line height
 *   differ only where the font's normal line height is not 20px (macOS: 67 vs
 *   64 px; Linux: equal).
 * Keyed by the `process.platform` that may omit them. They are still reported
 * as known gaps wherever they appear, and stale-checked on every other
 * platform (macOS must reproduce them), so this is not a global suppression.
 */
export const PLATFORM_ABSENT_GAPS = {
  'input-group-textarea-control/bounds.height': ['linux'],
  'input-group-textarea-control/height': ['linux'],
  // Overlay scrollbars on macOS take no layout space, so the native-scrollbar gutter gap does not exist there
  // (measured 318px vs 318px in all twelve combos); Linux must reproduce it (stale-checked there).
  'scroll-item (representative)/bounds.width': ['darwin'],
};

/**
 * #276: known-gap keys that exist only with the #1150 Input Group production
 * candidate. The list is now empty: #1150 is the branch under test, so its six
 * forced-colors outline rows are ordinary known gaps (OUTLINE_GAP_KEYS below,
 * value-scoped, stale-checked on every run). They were promoted, rather than
 * left candidate-dependent, because the hosted job (run 49793076613, job
 * 153405494069) never sees a stamped candidate: `capture.mjs` rewrites the
 * tracked `screenshots/` before this runner starts, so its evidence is `stale`
 * and the candidate-scoped rows were reported as 72 NEW mismatches (6 keys x
 * 12 combos). Add a key here again only for a candidate that is not yet the
 * code under test.
 */
export const CANDIDATE_DEPENDENT_GAPS = [];

/**
 * #276: the forced-colors outline rows of the #1150 Input Group production
 * change: the textarea and disabled editors keep a transparent 2px outline.
 * Measured on the hosted Linux job above and on macOS: 12 rows per key.
 */
export const OUTLINE_GAP_KEYS = [
  'input-group-textarea-control/outlineStyle',
  'input-group-textarea-control/outlineWidth',
  'input-group-textarea-control/outlineColor',
  'input-group-disabled-control/outlineStyle',
  'input-group-disabled-control/outlineWidth',
  'input-group-disabled-control/outlineColor',
];

/**
 * #276: production `crates/` tree ids of Input Group candidates that carry the
 * change which produces a CANDIDATE_DEPENDENT_GAPS row (none while that list is empty). A run whose
 * (clean) production tree is one of these must reproduce those rows: missing
 * ones are stale, not tolerated. Any other tree (the base, or an unidentified
 * or dirty one) keeps them optional. Add a candidate's tree id when its
 * artifacts are stamped, never by relabelling older artifacts.
 */
export const CANDIDATE_PRODUCTION_TREES = {
  af8bdf6a0aaafd3fecc3bc9fff690cd6bbb43281: '31eb2993dc9c2f4ae0fa1d50f395e1ed7cadfda9',
  '5342c2ad5362dcbd09dc058db525360a5726e2b2': 'c4b7bf66ab9fa108b2bda1a2abca7ad37b59820e',
  f436c96902e70dc08e654bebcdc80797f4e6bb53: 'd1bb95388816ef06d2d3d8cc9ca88522d25bc450',
};

/**
 * #276: the forced-colors outline rows are known only at the values measured
 * on the #1150 candidate (31eb2993): Mikui keeps `outline: 2px solid
 * transparent`, the pinned reference `outline-style: none` with its 3px
 * `outline-ring/50` ring colour per theme. A different Mikui value (for
 * example `dashed`) is a regression, not this gap.
 */
const OUTLINE_SCOPE = {
  outlineStyle: { mikui: ['solid'], shadcn: ['none'] },
  outlineWidth: { mikui: ['2px'], shadcn: ['3px'] },
  outlineColor: { mikui: ['rgba(0, 0, 0, 0)'], shadcn: { light: ['oklab(0.708 0 0 / 0.5)'], dark: ['oklab(0.556 0 0 / 0.5)'] } },
};
export const KNOWN_GAP_VALUE_SCOPES = {
  ...Object.fromEntries(
    OUTLINE_GAP_KEYS.map((key) => [key, { ...OUTLINE_SCOPE[key.split('/')[1]] }]),
  ),
  // #276: the scrollbar-gutter gap is known only at the values measured on the hosted Linux run (job 152932038251:
  // 308px vs 318px in all twelve combos). Any other pair, including a different gutter width or a text-advance
  // difference, is an unknown mismatch, never this gap.
  'scroll-item (representative)/bounds.width': { mikui: ['308px'], shadcn: ['318px'] },
};
