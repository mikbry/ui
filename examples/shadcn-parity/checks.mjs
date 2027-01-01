// The browser checks of the parity fixture: one entry per command, run by
// `run-checks.mjs`. CI spreads them over `PARTS` jobs by their measured time.
// `checks.test.mjs` holds this list against the scripts on disk and `ci.yml`.

/** The number of CI jobs, each under 30 minutes of expected time: `shadcn-parity-browser` in `ci.yml` has this matrix. */
export const PARTS = 10;

/** The planned time of an entry that was never measured. */
export const DEFAULT_SECONDS = 120;

// `--no-sandbox`: the CI runner has no user-namespace sandbox for Chrome.
// Headless Linux can report no pointing device, which disables hover styles.
const POINTER = '--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2';
// Chrome's recipe for WebGPU without a GPU: ANGLE's Vulkan backend on the
// Lavapipe driver that CI installs.
const WEBGPU = '--no-sandbox --disable-dev-shm-usage --use-angle=vulkan --enable-features=Vulkan --disable-vulkan-surface --enable-unsafe-webgpu';
// 60 s, against the scripts' own 30 s: Lavapipe is slow on a shared runner.
const WAIT = '60000';

/**
 * `browser` variables describe the CI machine: they are applied only where `CI`
 * is `true`, so that a local run keeps its own. `always` variables are part of
 * what a check asserts.
 */
export const ENVIRONMENTS = {
  none: {},
  // These checks dispatch mouse hover.
  viewer: { browser: { CHROME_EXTRA_ARGS: `--no-sandbox --disable-gpu ${POINTER}` } },
  headless: { browser: { CHROME_EXTRA_ARGS: '--no-sandbox' } },
  webgpu: { browser: { CHROME_EXTRA_ARGS: WEBGPU, WEBGPU_SMOKE_REAL_WAIT_MS: WAIT } },
  'webgpu-pointer': { browser: { CHROME_EXTRA_ARGS: `${WEBGPU} ${POINTER}`, WEBGPU_SMOKE_REAL_WAIT_MS: WAIT } },
  checkbox: {
    browser: { CHROME_EXTRA_ARGS: WEBGPU, WEBGPU_SMOKE_REAL_WAIT_MS: WAIT },
    always: { CHECKBOX_GATE: '1', CHECKBOX_OUT: 'examples/shadcn-parity/dist/checkbox-measurements' },
  },
};

/** The groups of `verify-viewer-comparison.mjs`, each an entry here: all of them in one take too long for one. */
export const COMPARISON_GROUPS = ['panes', 'findings', 'behaviour'];

/** The group that the command line of that script asks for; null for every check. */
export function comparisonGroup(argv) {
  if (!argv.length) return null;
  if (argv.length > 1 || !COMPARISON_GROUPS.includes(argv[0])) throw new Error(`give one of ${COMPARISON_GROUPS.join(', ')}, or nothing for every check`);
  return argv[0];
}

// An entry for each of the `count` slices of a part that takes too long whole.
const sliced = (part, count) => Object.fromEntries(Array.from({ length: count },
  (_, i) => [`motion-${part}-${i + 1}`, [`${part}:${i + 1}/${count}`]]));

/** The parts of `verify-motion.mjs` that each of its entries runs. */
export const MOTION_PARTS = {
  motion: ['switch', 'switch-focus', 'switch-rtl', 'switch-dark', 'trigger', 'still'],
  'motion-list': ['list-below', 'list-above', 'list-below-direct', 'list-above-direct', 'slider', 'slider-dark'],
  'motion-tabs': ['tabs'],
  'motion-button': ['button', 'button-link', 'button-ring-dark'],
  'motion-button-dark': ['button-dark', 'button-still'],
  'motion-button-focus': ['button-focus', 'button-focus-dark'],
  'motion-badge': ['badge', 'badge-dark', 'badge-still'],
  'motion-badge-focus': ['badge-focus', 'badge-focus-dark'],
  ...sliced('input-group', 3),
  ...sliced('input-group-dark', 3),
  ...sliced('input-group-rtl', 3),
  ...sliced('button-group', 2),
  ...sliced('button-group-dark', 2),
  ...sliced('button-group-rtl', 2),
  ...sliced('button-group-dark-direct', 2),
};

/** The themes and directions of `verify-button-mix.mjs`. */
export const BUTTON_MIX = [['light', 'ltr'], ['light', 'rtl'], ['dark', 'ltr'], ['dark', 'rtl']];
/** Each of them is this many entries: together they take too long for one. */
export const BUTTON_MIX_SLICES = 2;

// `script` is relative to this folder; a `.test.mjs` file runs with `node --test`.
const check = (name, seconds, env = 'webgpu', script = `verify-${name}.mjs`, args = []) => ({ name, script, args, env, seconds });
// One entry per component: all of them take about 3 minutes.
const panels = (name, seconds) => check(`panel-placement-${name}`, seconds, 'webgpu-pointer', 'verify-panel-placement.mjs', [name]);
const scroller = (name, seconds, ...args) => check(`message-scroller-${name}`, seconds, 'webgpu', 'verify-message-scroller.mjs', args);

// The reference shows a thumb's ring and a hover only with a pointing device.
const motion = (name, seconds) => check(name, seconds, 'webgpu-pointer', 'verify-motion.mjs', MOTION_PARTS[name]);

// `seconds` is the slowest of several CI runs, or where an entry says so the time
// expected there; a run prints the times in its job summary.
export const CHECKS = [
  check('viewer-tests', 19, 'viewer', 'viewer.test.mjs'),
  check('viewer-results-tests', 11, 'viewer', 'viewer-results.test.mjs'),
  check('viewer', 76, 'viewer'),
  check('viewer-layout', 20, 'viewer'),
  check('viewer-texts', 21, 'viewer'),
  check('viewer-results', 10, 'viewer'),
  check('browser-startup', 75, 'none'),
  check('checkbox-readiness', 15, 'headless'),
  // Gates on the `known-gaps.mjs` allowlist.
  check('computed-styles', 17, 'headless', 'compare-computed-styles.mjs', ['--mode', 'release']),
  // A real gate, never `continue-on-error`: it drives the page over CDP and
  // waits in real time (`--virtual-time-budget` only fast-forwards timers, so
  // it proves nothing about a slow adapter). It logs the time it really waited.
  check('webgpu-smoke', 84, 'webgpu', 'webgpu-smoke.mjs'),

  check('accordion', 29),
  check('text-line-height', 30),
  check('script-fonts', 374),
  check('authored-widths', 98),
  check('hover-effects', 698),
  check('alert-dialog', 37),
  check('alert-dialog-focus', 90),
  check('alert-dialog-panel', 16),
  check('alert-dialog-parity', 51),
  check('attachment', 22),
  check('avatar', 12),
  check('breadcrumb', 11),
  check('bubble', 9),
  check('button-canvas', 24),
  // The reference shows a hover only to a pointer. Expected in CI, from the
  // times of a developer machine.
  ...BUTTON_MIX.flatMap(([theme, dir]) => Array.from({ length: BUTTON_MIX_SLICES }, (_, i) => check(
    `button-mix-${theme}-${dir}-${i + 1}`, i ? 200 : 300, 'webgpu-pointer', 'verify-button-mix.mjs',
    [theme, dir, `${i + 1}/${BUTTON_MIX_SLICES}`]))),
  // Expected in CI, from the time of a developer machine.
  check('button-group-places', 110),
  // It hovers and presses: a mouse, and no GPU.
  check('button-disabled-pointer', 13, 'viewer'),
  // Measured on a developer machine: real keys and clicks, the canvas started for each case.
  check('canvas-focus', 90),
  check('canvas-focus-areas', 40, 'webgpu', 'verify-canvas-focus.mjs', ['areas']),
  check('canvas-focus-caret', 80, 'webgpu', 'verify-canvas-focus.mjs', ['caret']),
  check('canvas-focus-motion', 40, 'webgpu', 'verify-canvas-focus.mjs', ['motion']),
  check('canvas-focus-ends', 60, 'webgpu', 'verify-canvas-focus.mjs', ['ends']),
  check('canvas-focus-layout', 60, 'webgpu', 'verify-canvas-focus.mjs', ['layout']),
  check('canvas-focus-presses', 45, 'webgpu', 'verify-canvas-focus.mjs', ['presses']),
  // Measured on a developer machine: real input methods and keys through DevTools.
  check('canvas-text-input', 18),
  // Measured on a developer machine: the waits between attempts are real time.
  check('device-loss', 60),
  // It hovers a day: the reference shows that only to a mouse.
  check('calendar', 116, 'webgpu-pointer'),
  check('calendar-layout', 60),
  check('card', 11),
  check('carousel', 27),
  check('chart', 7),
  check('checkbox', 9),
  check('code-block', 18),
  check('code-block-reference', 4),
  check('collapsible', 12),
  check('combobox', 8),
  check('command', 8),
  check('context-menu', 28),
  check('data-table', 14),
  check('date-picker', 20),
  check('dialog', 8),
  check('dialog-parity', 189),
  check('viewer-overlays', 54),
  check('modal-backdrop', 189),
  check('direction', 13),
  check('drawer', 41),
  check('drawer-parity', 168),
  check('dropdown-menu', 30),
  check('empty', 26),
  check('field', 28),
  check('field-slider', 15),
  // Measured on a developer machine, the canvas on Chrome's software adapter.
  check('field-text-dom', 60, 'webgpu', 'verify-field-text.mjs', ['--pane', 'dom']),
  check('field-text-gpu', 190, 'webgpu', 'verify-field-text.mjs', ['--pane', 'gpu']),
  check('focus-ring', 90),
  check('hover-card', 14),
  check('input', 13),
  check('input-form', 11),
  check('input-group', 44),
  check('input-otp', 27),
  check('item', 31),
  check('kbd', 17),
  check('label', 18),
  check('marker', 18),
  check('menubar', 36),
  check('message', 34),
  scroller('dom', 84, 'dom'),
  scroller('reference', 83, 'reference'),
  scroller('gpu-ltr', 638, 'gpu', '--dir', 'ltr'),
  scroller('gpu-rtl', 476, 'gpu', '--dir', 'rtl'),
  scroller('motion-dom', 11, 'dom', '--motion'),
  scroller('motion-reference', 10, 'reference', '--motion'),
  scroller('motion-gpu', 109, 'gpu', '--motion'),
  // `ink` on the dark theme is run by hand: README.
  check('invalid', 120, 'webgpu', 'verify-invalid.mjs', ['edges', 'colours', 'ink', 'light']),
  // The CI time of the two as one, shared out by a developer machine's times.
  motion('motion', 230),
  motion('motion-list', 360),
  // Expected in CI, as the others.
  motion('motion-tabs', 180),
  // Expected in CI, from a developer machine's times; `-focus` as CI measured it.
  motion('motion-button', 350),
  motion('motion-button-dark', 340),
  motion('motion-button-focus', 384),
  motion('motion-badge', 120),
  motion('motion-badge-focus', 120),
  // The slices of the two groups, expected in the same way.
  ...Object.keys(MOTION_PARTS).filter(name => /-group.*-\d$/.test(name)).map(name => motion(name, 220)),
  check('native-select', 34),
  check('navigation-menu', 52),
  check('pagination', 29),
  panels('popover', 33),
  panels('dropdown-menu', 18),
  panels('combobox', 29),
  panels('select', 18),
  panels('hover-card', 43),
  panels('date-picker', 45),
  panels('kbd', 20),
  check('popover', 43),
  check('progress', 29),
  check('questionnaire', 267),
  check('radio-group', 31),
  check('resizable', 61),
  check('scroll-area', 72),
  check('scroll-area-bars', 50, 'webgpu-pointer'),
  check('select', 72),
  check('select-behaviour', 60),
  check('select-behaviour-canvas', 90, 'webgpu', 'verify-select-behaviour.mjs', ['webgpu']),
  // Expected: it loads three times the pages of the 25 seconds measured before.
  check('separator', 60),
  check('sheet', 51),
  check('sidebar', 52),
  check('skeleton', 43),
  check('slider', 39),
  check('slider-behaviour', 120, 'webgpu', 'verify-slider-behaviour.mjs', ['dom']),
  check('slider-behaviour-canvas', 120, 'webgpu', 'verify-slider-behaviour.mjs', ['canvas']),
  // Measured on a developer machine.
  check('tabs-behaviour', 105, 'webgpu', 'verify-tabs-behaviour.mjs', ['dom']),
  check('tabs-behaviour-canvas', 120, 'webgpu', 'verify-tabs-behaviour.mjs', ['canvas']),
  check('switch', 57),
  check('spinner', 86),

  // Live DOM pixels and trusted input in all three panes. Some Linux compositor
  // paths return uniform WebGPU crops; the check reports that canvas evidence as
  // unavailable and still gates DOM pixels and input.
  check('checkbox-measure', 46, 'checkbox', 'measure-checkbox.mjs'),
  // Independently decodes the retained real Chrome screenshots, checks the
  // captured identities and rejects blank, wrong-size or displaced controls. It
  // needs no canvas of this run; CI's development Wasm is not claimed to be the
  // captured release Wasm.
  check('checkbox-canvas-retained', 1, 'none', 'verify-checkbox-canvas.mjs', ['--retained']),

  // The tools of the viewer comparison and of the viewer lock.
  check('viewer-diff-tests', 1, 'webgpu-pointer', 'viewer-diff.test.mjs'),
  // One entry per group: all of them take about 37 minutes.
  check('viewer-comparison-panes', 750, 'webgpu-pointer', 'verify-viewer-comparison.mjs', ['panes']),
  check('viewer-comparison-findings', 700, 'webgpu-pointer', 'verify-viewer-comparison.mjs', ['findings']),
  check('viewer-comparison-behaviour', 750, 'webgpu-pointer', 'verify-viewer-comparison.mjs', ['behaviour']),
  check('viewer-example', 25, 'webgpu-pointer'),
  check('viewer-lock-tests', 10, 'webgpu-pointer', 'viewer-lock.test.mjs'),
  check('viewer-lock', 295, 'webgpu-pointer'),

  // Non-gating on pixels: each page's own self-check must pass. It writes over
  // the files in `screenshots/`, so it stays last in the list and in its part.
  check('capture', 33, 'headless', 'capture.mjs'),
];

/** `verify-*.mjs` scripts that another job runs: `{ script, job }`. */
export const RUN_ELSEWHERE = [];

/** `verify-*.mjs` scripts that no CI job runs. */
export const NOT_IN_CI = [
  { script: 'verify-color-scheme.mjs', reason: 'never wired into CI; run by hand (README, #534)' },
  { script: 'verify-checkbox-focus.mjs', reason: 'rechecks capture folders that are made by hand (README, #276)' },
];

/**
 * Splits the entries into `count` parts of about the same time: the longest
 * first, each into the part with the least time so far. A part keeps the order
 * of the list.
 */
export function partition(entries, count) {
  const seconds = entry => entry.seconds ?? DEFAULT_SECONDS;
  const parts = Array.from({ length: count }, () => ({ seconds: 0, names: new Set() }));
  for (const entry of [...entries].sort((a, b) => seconds(b) - seconds(a) || (a.name < b.name ? -1 : 1))) {
    const part = parts.reduce((least, candidate) => (candidate.seconds < least.seconds ? candidate : least));
    part.seconds += seconds(entry);
    part.names.add(entry.name);
  }
  return parts.map(part => ({ seconds: part.seconds, entries: entries.filter(entry => part.names.has(entry.name)) }));
}
