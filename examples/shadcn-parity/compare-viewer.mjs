// #1303: compares every registered viewer example with the reference, on the DOM
// and WebGPU panes. It reports; viewer-lock.mjs gates. Rules: viewer-diff.mjs.
// Run ./build.sh first. Usage: README.md "Compare every viewer example".
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { inflateSync } from 'node:zlib';
import { CANVAS_BACKDROP, trackMessagePaint } from './canvas-paint.mjs';
import { joinRuns, jobSeconds, order, partComponents, shareJoiner, sharesOf } from './compare-parts.mjs';
import { decodePixels } from './matrix-metrics.mjs';
import {
  batchRows, compareRest, compareState, crop, differenceImage, encodePng, isOneColour, layOver, loadRows, MAX_PANE_HEIGHT, notMeasured, openedOutside, PANE_NAMES, record, recordRefusal,
  RENDERERS, renderRecords, renderTable, runKey, sideBySide, THRESHOLDS, UNREAD, WIDTH,
} from './viewer-diff.mjs';
import { bundleIdentity, readBuildStamp } from './provenance.mjs';
import { REPAINT_IMAGES, stillScripts } from './still-page.mjs';
import { documented, paneUrls } from './viewer.mjs';
import { CANVAS_HIDDEN, CANVAS_PANEL, domRows, readPage } from './structure-read.mjs';
import { PANEL_MARK, panelOf, panelSnap } from './panel-read.mjs';
import { compareMotion, comparePanels, FRAME, TIMES } from './viewer-motion.mjs';
import { beyond, compareHeld, compareStructure, exampleRead, otherControl, pairTexts, restated, scrollsIn, structureSection } from './viewer-structure.mjs';
import { compareRowHover, hoverRows, outsideControls } from './viewer-tables.mjs';
import { statusOf, statusWords } from './viewer-results.mjs';
import { compareWalks, focusedIn, nothing } from './viewer-keyboard.mjs';
import { centre, contains, findControl, inOrderControl, squash } from './viewer-pairing.mjs';

const here = resolve(fileURLToPath(import.meta.url), '..');
// Without these a few image pixels are rasterised differently from one repaint to
// the next. Set before measure-input-text.mjs, which reads the variable, loads.
process.env.CHROME_EXTRA_ARGS = `${process.env.CHROME_EXTRA_ARGS ?? ''} --disable-partial-raster --disable-gpu-rasterization --disable-checker-imaging`;
// Headless Linux can report no pointing device, and then no hover style applies.
if (!process.env.CHROME_EXTRA_ARGS.includes('--blink-settings')) {
  process.env.CHROME_EXTRA_ARGS += ' --blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2';
}
const STATES = ['hover', 'focus', 'open'];
const THEMES = ['light', 'dark'];
const RECORDS = ['viewer-comparison.json', 'VIEWER-COMPARISON.md'];
// Committing these does not change what is built.
const NOT_BUILT = [...RECORDS, 'viewer-lock.json', 'viewer-lock-wrong.json', 'viewer-stand-ins.json'];
const PANES = ['reference', ...RENDERERS];
const BUDGET = 'time budget used up';
const DEFAULT_OUT = join(here, 'dist/viewer-comparison');
const STOPPED = 'browser stopped responding';
const TAB_CAP = 90;
const sleep = ms => new Promise(done => setTimeout(done, ms));

/** A reason from a fixed list: error text can hold local paths. */
class PaneError extends Error {}
const reasonOf = (error, where) => {
  if (error instanceof PaneError) return error.message;
  console.warn(where, String(error.stack ?? error).split('\n').slice(0, 3).join('\n'));
  return 'capture failed';
};

// ---- in the page ----

const LOADED = `(async () => {
  const limit = ms => new Promise(done => setTimeout(done, ms));
  for (let i = 0; i < 40 && window.__timers?.size; i++) await limit(50);
  await Promise.race([document.fonts.ready, limit(5000)]);
  await Promise.race([Promise.all([...document.images].map(i => i.decode().catch(() => {}))), limit(5000)]);
  // Base UI does not measure its bars again when an image widens what they scroll: their length would depend
  // on the order in which images load. Only the reference is told to, a stale bar of ours is a fault to report.
  if (/\\/viewer-reference\\/|\\/shadcn\\.html$/.test(location.pathname)) {
    for (const el of document.querySelectorAll('[data-slot="scroll-area-viewport"]')) el.dispatchEvent(new Event('scroll'));
  }
})()`;

const SETTLE = still => `(async () => {
  const frames = () => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
  if (${still}) for (const a of document.getAnimations()) {
    try {
      if (a.effect?.getComputedTiming().iterations !== Infinity) { a.finish(); continue; }
      a.pause();
      a.currentTime = 0;
      // A compositor can keep showing another angle: write the rewound frame into the element.
      if (!a.effect.pseudoElement) { a.commitStyles(); a.cancel(); }
    } catch {}
  }
  window.__clock?.open();
  await frames();
  window.__clock?.shut();
  // Without this a software adapter collects frames faster than it draws them,
  // and the next read of the canvas waits for all of them.
  await Promise.race([window.messagePaintDone?.(), new Promise(done => setTimeout(done, 15000))]);
})()`;

function domControls(ids) {
  const selector = 'button,a[href],input:not([type=hidden]),select,textarea,summary,[role=button],[role=tab],[role=checkbox],'
    + '[role=radio],[role=switch],[role=menuitem],[role=combobox],[role=slider],[tabindex]:not([tabindex="-1"]),[data-slot*="trigger"]';
  window.__controls = [];
  const out = [];
  for (const id of ids) {
    const row = document.querySelector(`[data-example="${id}"], .sample-id-${id}, .button-sample-${id}`);
    for (const el of row?.querySelectorAll(selector) ?? []) {
      const r = el.getBoundingClientRect();
      if (el instanceof SVGElement || r.width <= 4 || r.height <= 4 || el.matches(':disabled,[aria-disabled="true"]') || el.closest('[aria-hidden="true"],[inert]')
        || !el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      const tag = el.localName, role = el.getAttribute('role'), slot = el.dataset.slot ?? '';
      const link = tag === 'a' || role === 'link';
      // What the element is, however it is written: a native checkbox and a span with that role are alike.
      const acts = role ?? (tag === 'input' ? { checkbox: 'checkbox', radio: 'radio', range: 'slider' }[el.type] ?? 'textbox'
        : { a: 'link', select: 'combobox', textarea: 'textbox' }[tag] ?? tag);
      out.push({
        row: id, index: window.__controls.push(el) - 1, acts, slot, native: tag === 'select',
        picker: el.matches('[data-name=language-selector],[id$=language-selector]'),
        focusable: el.tabIndex >= 0,
        label: el.getAttribute('aria-label') || el.textContent.trim() || el.placeholder || el.value || el.title || '',
        kind: role ?? (tag === 'input' ? `input:${el.type}` : tag),
        popup: !link && (el.hasAttribute('aria-haspopup') || el.getAttribute('aria-expanded') === 'false' || slot.includes('trigger')),
        x: r.x, y: r.y, width: r.width, height: r.height,
      });
    }
  }
  return out;
}

const canvasApi = body => `import('./pkg-canvas/shadcn_parity.js').then(api => {
  const at = document.querySelector('canvas').getBoundingClientRect();
  const place = item => ({ ...item, x: item.x + at.x, y: item.y + at.y });
  ${body}
})`;
const CANVAS_ROWS = canvasApi('return JSON.parse(api.debug_example_rows()).map(place);');
const CANVAS_CONTROLS = canvasApi(`return JSON.parse(api.debug_example_controls())
  .filter(c => !['icon', 'image', 'scroll-area'].includes(c.kind) && c.width > 0 && c.height > 0)
  .map(c => place({ kind: c.kind, slot: c.slot, label: c.label || c.text || c.placeholder || '', x: c.x, y: c.y, width: c.width, height: c.height }));`);
const CANVAS_FOCUS = canvasApi(`const c = api.debug_focused_control_center();
  return c.length ? { x: c[0] + at.x, y: c[1] + at.y } : null;`);

// What the canvas page has for its harness, not for a person: never in a picture.
const PAGE_CHROME = '#result,#fallback';

// Whether an element of the page is seen over the canvas, in or near the region.
// One that paints nothing there after all leaves the capture as the canvas has it.
function overCanvas({ x, y, width, height }, chrome) {
  const reach = 64;
  const paints = el => {
    const s = getComputedStyle(el);
    return /^(img|svg|input|textarea|select|video|canvas|iframe)$/.test(el.localName) || s.backgroundColor !== 'rgba(0, 0, 0, 0)' || s.backgroundImage !== 'none'
      || s.boxShadow !== 'none' || (s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0)
      || ['Top', 'Right', 'Bottom', 'Left'].some(side => parseFloat(s[`border${side}Width`]) > 0)
      || [...el.childNodes].some(node => node.nodeType === 3 && node.data.trim());
  };
  const canvas = document.querySelector('canvas');
  return [...document.querySelectorAll('body *')].some(el => {
    if (el === canvas || el.ownerSVGElement || el.closest(chrome) || !el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && r.right > x - reach && r.left < x + width + reach && r.bottom > y - reach && r.top < y + height + reach && paints(el);
  });
}

// For a screenshot of what is over the canvas alone. Opacity, not visibility, keeps the
// focus where it is, and an adopted sheet changes nothing that the page can observe.
const SEE_THROUGH = `(() => {
  const sheet = window.__seeThrough = new CSSStyleSheet();
  sheet.replaceSync('html,body{background:transparent!important}body>canvas,${PAGE_CHROME}{opacity:0!important}'
    + 'html,body,body>canvas,${PAGE_CHROME}{transition:none!important}*{caret-color:transparent!important}');
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
})()`;
const SEE_CANVAS = 'document.adoptedStyleSheets = document.adoptedStyleSheets.filter(sheet => sheet !== window.__seeThrough)';

const CANVAS_REGION = ({ x, y, width, height }) => `(async () => {
  const image = await readMessagePaint(${x}, ${y}, ${width}, ${height});
  const stream = new Blob([image.data]).stream().pipeThrough(new CompressionStream('deflate'));
  const bytes = new Uint8Array(await new Response(stream).arrayBuffer());
  let text = '';
  for (let i = 0; i < bytes.length; i += 32768) text += String.fromCharCode(...bytes.subarray(i, i + 32768));
  return { width: image.width, height: image.height, data: btoa(text), over: (${overCanvas})(${JSON.stringify({ x, y, width, height })}, '${PAGE_CHROME}') };
})()`;

// Examples may move on a timer after mounting (the Progress demo, at 500 ms): the
// pane is read once its short timers have run.
const TRACK_TIMERS = `{
  const pending = window.__timers = new Set();
  const set = setTimeout.bind(window), clear = clearTimeout.bind(window);
  window.setTimeout = (run, ms, ...args) => {
    if (!(ms >= 100 && ms <= 1000) || typeof run !== 'function') return set(run, ms, ...args);
    const id = set(() => { pending.delete(id); run(...args); }, ms);
    pending.add(id);
    return id;
  };
  window.clearTimeout = id => { pending.delete(id); clear(id); };
}`;

const RECORD_ADAPTER = `if (navigator.gpu) {
  const request = navigator.gpu.requestAdapter.bind(navigator.gpu);
  navigator.gpu.requestAdapter = async options => {
    const adapter = await request(options);
    if (adapter?.info) {
      const { vendor, architecture, device, description, isFallbackAdapter } = adapter.info;
      window.__adapter = { vendor, architecture, device, description, isFallbackAdapter };
      window.__maxTexture = adapter.limits.maxTextureDimension2D;
    }
    return adapter;
  };
}`;

// The page's own bar would make a pane narrower than the others.
const NO_PAGE_BAR = `addEventListener('DOMContentLoaded', () => document.head.append(Object.assign(document.createElement('style'),
  { textContent: 'html{scrollbar-width:none!important}' })));`;

const NO_CARET = `addEventListener('DOMContentLoaded', () => document.head.append(Object.assign(document.createElement('style'),
  { textContent: '*{caret-color:transparent!important}' })));`;

const MARK_VISIBLE = `window.__before = new Set([...document.querySelectorAll('body *')]
  .filter(el => el.checkVisibility({ opacityProperty: true, visibilityProperty: true })))`;

// The largest newly visible painted element that does not cover the pane.
const POPUP_BOX = `(() => {
  let best = null;
  for (const el of document.querySelectorAll('body *')) {
    if (window.__before.has(el) || !el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    const s = getComputedStyle(el), r = el.getBoundingClientRect();
    if (s.backgroundColor === 'rgba(0, 0, 0, 0)' && s.boxShadow === 'none' && !parseFloat(s.borderTopWidth)) continue;
    const area = r.width * r.height;
    if (area > 0 && area < 0.9 * innerWidth * innerHeight && area > (best?.area ?? 0)) best = { area, x: Math.floor(r.x), y: Math.floor(r.y), width: Math.ceil(r.width), height: Math.ceil(r.height) };
  }
  return best;
})()`;

// ---- one browser ----

// Asks for bars beside the content, as a system with a mouse draws them: over it
// they take no room, and nothing shows what a page gives them.
const BARS_BESIDE = '--disable-features=OverlayScrollbar,OverlayScrollbars';

// A canvas call of Carousel can take longer than the deadline of the others on a slow machine.
export const SLOW_CALLS = { carousel: { webgpu: 180000 } };
/** How long a call may take while `pane` of `component` is read, where `deadline` is that of the others. */
export const callDeadline = (component, pane, deadline) => Math.max(deadline, SLOW_CALLS[component]?.[pane] ?? 0);

/**
 * With `expired`, nothing more is read of a page once it says so: one control can
 * take a hundred reads, each of them slow on a busy machine. `send` goes on, to clean up.
 * `page.reading` is the `{ component, theme, pane }` that is read, or null; `onCall`
 * is told it and the seconds of each call made while it is set.
 */
export async function openBrowser({ withPage, evaluate }, deadline, { scrollbars = false, expired = () => false, onCall = () => {} } = {}) {
  let release, ready, failed;
  const opened = new Promise((done, fail) => { ready = done; failed = fail; });
  const url = `data:text/html,${encodeURIComponent('<html data-smoke="pass"><body></body></html>')}`;
  const session = withPage(url, cdp => new Promise(done => { release = done; ready(cdp); }), { coldStart: true, scrollbars, args: scrollbars ? [BARS_BESIDE] : [] });
  session.catch(failed);
  const cdp = await opened;
  const page = {
    dead: false,
    // Every call has a deadline: a hung or crashed browser must not hang the run.
    async send(method, params = {}, ms = callDeadline(page.reading?.component, page.reading?.pane, deadline)) {
      if (page.dead) throw new PaneError(STOPPED);
      const reading = page.reading, began = Date.now();
      let timer;
      try {
        return await Promise.race([cdp.send(method, params), new Promise((_, fail) => {
          timer = setTimeout(() => { page.dead = true; fail(new PaneError(STOPPED)); }, ms);
        })]);
      } finally {
        clearTimeout(timer);
        if (reading) onCall(reading, (Date.now() - began) / 1000);
      }
    },
    reading: null,
    async evaluate(expression) {
      if (expired()) throw new PaneError(BUDGET);
      return evaluate(page, expression, { awaitPromise: true });
    },
    on: (method, callback) => cdp.on(method, callback),
    expired,
    scripts: [],
    product: null,
  };
  // Only the local server is reachable.
  cdp.on('Fetch.requestPaused', ({ requestId, request }) => {
    const local = /^(http:\/\/127\.0\.0\.1[:/]|data:|blob:)/.test(request.url);
    page.send(local ? 'Fetch.continueRequest' : 'Fetch.failRequest', local ? { requestId } : { requestId, errorReason: 'BlockedByClient' })
      .catch(() => {});
  });
  const close = () => { release(); return session.catch(() => {}); };
  try {
    await page.send('Fetch.enable', { patterns: [{ urlPattern: '*' }] });
    await page.send('Page.enable');
    await page.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    await page.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    page.product = (await page.send('Browser.getVersion')).product;
  } catch (error) {
    await close();
    throw error;
  }
  return { page, close };
}

// ---- one loaded pane ----

const mouse = (page, type, x, y, extra = {}) => page.send('Input.dispatchMouseEvent', { type, x, y, ...extra });
const park = page => mouse(page, 'mouseMoved', 1, 1);

async function loadPane(context, page, pane, { component, theme, rows: heights, split, window: fixed, bars, clock = false, scale = 1 }) {
  const { options, port, loadTimeout } = context;
  if (context.expired()) throw new PaneError(BUDGET);
  const canvas = pane === 'webgpu';
  page.reading = { component, theme, pane };
  const override = options.panes?.[pane] ?? {};
  const [dom, reference, webgpu] = paneUrls({ component, theme });
  const path = override.url?.(component, theme) ?? { reference, dom, webgpu }[pane];
  for (const identifier of page.scripts.splice(0)) await page.send('Page.removeScriptToEvaluateOnNewDocument', { identifier });
  const sources = canvas ? [CANVAS_BACKDROP, `if (globalThis.GPUDevice) (${trackMessagePaint})();`, RECORD_ADAPTER] : [NO_CARET];
  sources.push(...stillScripts(component), TRACK_TIMERS);
  if (bars) sources.push(NO_PAGE_BAR);
  if (clock && canvas) sources.push(CLOCK);
  if (override.script) sources.push(override.script);
  for (const source of sources) page.scripts.push((await page.send('Page.addScriptToEvaluateOnNewDocument', { source })).identifier);

  const width = options.width;
  // A `fixed` height is that of another pane, for a popup to have the same room in both.
  let height = fixed ?? heights.reduce((sum, row) => sum + row.height, 0);
  const resize = () => page.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: scale, mobile: false });
  await resize();
  await park(page);
  const before = await page.evaluate('performance.timeOrigin');
  const url = new URL(path, `http://127.0.0.1:${port}/`);
  if (split) url.searchParams.set('rows', heights.map(row => row.id).join());
  const { errorText } = await page.send('Page.navigate', { url: url.href });
  if (errorText) throw new PaneError('pane failed to load');
  const deadline = Date.now() + loadTimeout;
  let state;
  for (;;) {
    try {
      state = await page.evaluate(`({ origin: performance.timeOrigin, smoke: document.documentElement?.dataset.smoke ?? null })`);
    } catch (error) {
      if (page.dead || error instanceof PaneError) throw error;
      state = null; // the old context went away during navigation
    }
    if (state && state.origin !== before && state.smoke) break;
    if (Date.now() > deadline) throw new PaneError('pane did not load in time');
    await sleep(40);
  }
  if (state.smoke !== 'pass') {
    throw new PaneError({ unsupported: 'WebGPU unavailable', gap: 'pane reports a gap' }[state.smoke] ?? 'pane failed to load');
  }

  const ids = heights.map(row => row.id);
  const settle = () => page.evaluate(SETTLE(!canvas));
  const readRows = () => page.evaluate(canvas ? CANVAS_ROWS : `(${domRows})(${JSON.stringify(ids)})`);
  await page.evaluate(LOADED);
  await settle();
  let rows = await readRows();
  const bottom = Math.ceil(Math.max(0, ...rows.map(row => row.y + row.height)));
  if (!fixed && bottom > height) {
    height = bottom;
    await resize();
    await settle();
    rows = await readRows();
  }
  // After the page has its full height, which paints it again.
  if (!canvas) {
    await page.evaluate(REPAINT_IMAGES);
    await settle();
  }
  if (canvas) {
    const [w, h, cssW, cssH] = await page.evaluate(`(c => { const r = c.getBoundingClientRect(); return [c.width, c.height, r.width, r.height]; })(document.querySelector('canvas'))`);
    if (cssH * scale > await page.evaluate('window.__maxTexture ?? Infinity')) throw new PaneError("pane taller than the adapter's largest texture");
    if (w !== Math.round(cssW * scale) || h !== Math.round(cssH * scale)) {
      throw new PaneError(`canvas backing size differs from ${scale === 1 ? 'its CSS size' : `${scale} times its CSS size`}`);
    }
    context.adapter ??= await page.evaluate('window.__adapter ?? null');
  }
  if (bars && await page.evaluate('document.documentElement.clientWidth') !== width) throw new PaneError('a scrollbar of the page takes width');
  const broken = await page.evaluate('[...document.images].filter(i => !i.complete || !i.naturalWidth).length');
  if (broken) context.brokenImages.add(`${component} ${PANE_NAMES[pane]}: ${broken}`);

  let unread = 0;
  const screenshot = async region => {
    const shot = await page.send('Page.captureScreenshot', { format: 'png', clip: { ...region, scale: 1 }, optimizeForSpeed: true });
    return decodePixels(Buffer.from(shot.data, 'base64'));
  };
  /** The canvas as read, with the elements of the page over it; `bare` is then the canvas alone. */
  const withPage = async (region, bare) => {
    try {
      await page.evaluate(SEE_THROUGH);
      await page.send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } });
      return { ...layOver(bare, await screenshot(region)), bare };
    } finally {
      if (!page.dead) {
        await page.send('Emulation.setDefaultBackgroundColorOverride');
        await page.evaluate(SEE_CANVAS);
      }
    }
  };
  /** With `alone`, a canvas pane gives its canvas only, as for what is compared over time. */
  const capture = async (region, alone = false) => {
    if (canvas) {
      // A canvas that stays silent must not use up the time of the others.
      if (unread === 2) throw new PaneError(UNREAD);
      let got;
      for (let attempt = 1; !got; attempt++) {
        // A busy software adapter can miss the deadline of one read.
        try { got = await page.evaluate(CANVAS_REGION(region)); }
        catch (error) {
          if (page.dead || !/Timed out reading/.test(error.message)) throw error;
          if (attempt === 3) {
            unread++;
            throw new PaneError(UNREAD);
          }
        }
      }
      const bare = { width: got.width, height: got.height, channels: 4, data: inflateSync(Buffer.from(got.data, 'base64')) };
      return got.over && !alone ? withPage(region, bare) : bare;
    }
    return screenshot(region);
  };
  return {
    page, canvas, width, height, rows, where: `${component} ${theme} ${PANE_NAMES[pane]}:`, picturesOnly: !options.structure,
    settle,
    capture,
    /** Two identical consecutive frames, with a limit. */
    async stable(region) {
      // On a canvas pane this ends what moves in the elements over it: the canvas has no animations of the page.
      const still = () => page.evaluate(SETTLE(true));
      await still();
      let previous = await capture(region);
      for (let attempt = 0; attempt < 8; attempt++) {
        await still();
        const next = await capture(region);
        if (previous.data.equals(next.data)) return next;
        previous = next;
      }
      context.unstable.add(`${component} ${theme} ${PANE_NAMES[pane]}`);
      return previous;
    },
    controls: () => page.evaluate(canvas ? CANVAS_CONTROLS : `(${domControls})(${JSON.stringify(ids)})`),
  };
}

// ---- finding the same control in another pane ----

// The canvas is read as RGBA and a screenshot may be RGB: compare colours, not bytes.
function samePixels(a, b) {
  for (let i = 0, j = 0; i < a.data.length; i += a.channels, j += b.channels) {
    if (a.data[i] !== b.data[j] || a.data[i + 1] !== b.data[j + 1] || a.data[i + 2] !== b.data[j + 2]) return false;
  }
  return true;
}

// On the Tabs page a trigger opens no panel over the page, and the first tab is the selected one,
// which shows no hover: the next one is hovered.
const opensPanel = (component, c) => c.popup && !(component === 'tabs' && c.acts === 'tab');

function targetsOf(component, rows, controls, states) {
  const targets = [];
  for (const row of rows) {
    const own = controls.filter(c => c.row === row.id);
    const tabs = component === 'tabs' ? own.filter(c => c.acts === 'tab') : [];
    const hoverable = tabs.length > 1 ? own.filter(c => c !== tabs[0]) : own;
    const sample = {
      hover: hoverable.filter((c, i) => hoverable.findIndex(other => other.kind === c.kind) === i).slice(0, 2),
      focus: own.filter(c => c.focusable).slice(0, 1),
      open: own.filter(c => opensPanel(component, c)).slice(0, 1),
    };
    for (const state of states) {
      sample[state].forEach((control, n) => targets.push({
        state, n, row, control, index: own.filter(c => squash(c.label) === squash(control.label)).indexOf(control),
      }));
    }
  }
  return targets;
}

/** Where the first popup control of a right-to-left example picks the language, the example's own, opened for structure only. */
const ownPopups = (component, rows, controls) => rows.filter(row => row.id.includes('rtl')).flatMap(row => {
  const own = controls.filter(c => c.row === row.id);
  const popups = own.filter(c => opensPanel(component, c));
  const control = popups[0]?.picker && popups.find(c => !c.picker);
  return control ? [{ state: 'open-own', n: 0, row, control, index: own.filter(c => squash(c.label) === squash(control.label)).indexOf(control) }] : [];
});

/** The control box grown by 10 px, clipped to the pane. */
function regionAround(control, pane) {
  const x = Math.max(0, Math.floor(control.x) - 10), y = Math.max(0, Math.floor(control.y) - 10);
  const right = Math.min(pane.width, Math.ceil(control.x + control.width) + 10);
  const bottom = Math.min(pane.height, Math.ceil(control.y + control.height) + 10);
  return right > x && bottom > y ? { x, y, width: right - x, height: bottom - y } : null;
}

// ---- a panel that the pointer or the focus opens ----

// A tooltip or a hover card opens late, and a busy machine later.
const PANEL_WAIT = 3000;
// The controls that open a panel without a press.
const OPENS_UNPRESSED = /(tooltip|hover-card|navigation-menu)-trigger/;
// Fewer changed pixels than these, away from the control, and nothing has opened.
const OPENED_PIXELS = 400;
// A shadow reaches this far around its panel, and a panel that grows or fades changes this much of
// its inside at its edge. Further in, its content may change on its own. The control's ring of 3 px
// moves too, and under a backdrop its blur of 4 px spreads it three times as far.
const SHADOW = 16, EDGE = 4, RING = 3 + 3 * 4, NEAR = 400;

/** How many pixels of `b` differ from `a`, of those that `keep` takes. */
function changedPixels(a, b, keep) {
  let count = 0;
  for (let y = 0; y < a.height; y++) {
    for (let x = 0; x < a.width; x++) {
      const i = (y * a.width + x) * a.channels, j = (y * b.width + x) * b.channels;
      if ((a.data[i] !== b.data[j] || a.data[i + 1] !== b.data[j + 1] || a.data[i + 2] !== b.data[j + 2]) && keep({ x, y })) count++;
    }
  }
  return count;
}

const grown = ({ x, y, width, height }, by) => ({ x: x - by, y: y - by, width: width + 2 * by, height: height + 2 * by });

/**
 * Looks for the panel that `control` opens in a pane marked with `PANEL_MARK`: `snap` reads it and
 * `shows` says whether it is there, as elements of the page, or over a canvas as the box that the
 * canvas states or as pixels unlike those of `rest` away from the control. With no `own`, no part
 * is left out as the control's.
 */
function panelWatch(pane, control, own, rest) {
  const { page, canvas } = pane;
  const window = { width: pane.width, height: pane.height };
  const beside = at => !own || !contains(grown(own, RING), at);
  // Only around the control: a tall canvas takes long to read, and this is asked again and again.
  const top = Math.max(0, Math.floor(control.y) - NEAR);
  const near = { x: 0, y: top, width: pane.width, height: Math.min(pane.height - top, Math.ceil(control.height) + 2 * NEAR) };
  const before = canvas && crop(rest.bare ?? rest, near.x, near.y, near.width, near.height);
  const snap = async () => ({ parts: await page.evaluate(panelSnap(canvas ? CANVAS_HIDDEN : '')), ...(canvas && { stated: await page.evaluate(CANVAS_PANEL) }) });
  const shows = async (state = null) => {
    state ??= await snap();
    return Boolean(state.stated) || panelOf(state.parts, own, window).panel >= 0
      || (canvas && changedPixels(before, await pane.capture(near, true), at => beside({ x: at.x, y: at.y + top })) > OPENED_PIXELS);
  };
  return { window, beside, near, snap, shows };
}

/** Whether `met` came true within `limit`; it is asked once at least. */
async function until(met, limit) {
  for (const started = Date.now(); ; await sleep(40)) {
    if (await met()) return true;
    if (Date.now() - started >= limit) return false;
  }
}

/** Once the panel of `watch` is there: waits until two reads of it are alike, with its animations ended. */
async function panelStill(pane, watch) {
  let last;
  await until(async () => {
    await pane.page.evaluate(SETTLE(true));
    const now = JSON.stringify(await watch.snap());
    const same = now === last;
    last = now;
    return same;
  }, PANEL_WAIT);
}

/**
 * After the pointer or the focus reached the control of `target`. The reference says whether a panel
 * opens, `target.opens`, and waits for one only where its control or a short timer says so. A pane
 * waits for it up to the limit; one in which none comes is captured as it is.
 */
async function panelShown(pane, target, watch, reference) {
  if (reference) {
    await pane.settle();
    const late = OPENS_UNPRESSED.test(target.control.slot) || await pane.page.evaluate('window.__timers.size > 0');
    target.opens = await until(() => watch.shows(), late ? PANEL_WAIT : 0);
    if (target.opens) await panelStill(pane, watch);
  } else if (target.opens && await until(() => watch.shows(), PANEL_WAIT)) await panelStill(pane, watch);
}

/** A panel still closing would be in the next capture. */
const panelGone = async (target, watch) => { if (target.opens) await until(async () => !await watch.shows(), PANEL_WAIT / 2); };

// ---- hover and focus ----

/** The part of the pane in `box`. */
const clipped = ({ x, y, width, height }, pane) => {
  const [left, top] = [Math.max(0, Math.floor(x)), Math.max(0, Math.floor(y))];
  return { x: left, y: top, width: Math.min(pane.width, Math.ceil(x + width)) - left, height: Math.min(pane.height, Math.ceil(y + height)) - top };
};

/**
 * While the state of `target` holds: what the pane reads, as `pageOf` gives it, with
 * the box `at` of the control or of its field, and the picture to read colours in,
 * `image` of `view`. That is `state`, the pixels of `region`, where they hold the
 * field. `before` is the read at rest. On a canvas pane
 * reading draws a frame again: the picture is taken first.
 */
async function readHeld(pane, { target, control, region }, state, before, reference) {
  if (!before.page) return before;
  // A panel can be anywhere. Else the reference says by how much the field is larger than the control.
  const carried = () => (target.opens ? wholeOf(pane) : target.view && clipped({ x: control.x + target.view.x, y: control.y + target.view.y,
    width: control.width + target.view.width, height: control.height + target.view.height }, pane));
  const picture = view => (view ? pane.capture(view) : state);
  let view = reference ? null : carried(), image = reference ? null : await picture(view);
  const read = await pageOf(pane, before.page, control);
  if (!read.page) return read;
  const { opened, panel, window, ...page } = read.page;
  const at = opened ?? control;
  if (reference) {
    // With the parts around it that draw the state, as the group of an input.
    const margin = grown(read.page.controls.filter(c => contains(c, centre(at)) && restated(c, before.page.controls)).reduce(around, at), 10);
    const { x, y, width, height } = clipped(margin, pane);
    if (!contains(region, { x, y }) || !contains(region, { x: x + width - 1, y: y + height - 1 })) {
      target.view = { x: margin.x - control.x, y: margin.y - control.y, width: margin.width - control.width, height: margin.height - control.height };
    }
    view = carried();
    image = await picture(view);
  }
  return { page: target.opens ? read.page : page, before: target.opens ? before.page : null, at, view: view ?? region, image };
}

/** A read that fails costs no pixel result. */
const heldRead = (pane, ...args) => readHeld(pane, ...args).catch(error => ({ reason: reasonOf(error, pane.where) }));

/** `{ rest, state, held }` or `{ reason }` for every wanted hover and focus target of a loaded pane. */
async function captureStates(context, pane, whole, targets, reference, wanted, before) {
  const { page, canvas, where } = pane;
  const name = PANE_NAMES[reference ? 'reference' : canvas ? 'webgpu' : 'dom'];
  const shots = new Map();
  const controls = reference ? null : await pane.controls();
  const found = [];
  for (const target of targets) {
    const control = reference ? target.control : findControl(target, pane, controls);
    if (!control) { shots.set(target, { reason: `control not found in ${name}` }); continue; }
    // The reference had no part of it in view: nothing to compare with.
    if (!reference && !target.region) { shots.set(target, { reason: 'control outside reference' }); continue; }
    const around = reference ? regionAround(control, pane) : {
      ...target.region,
      x: Math.max(0, Math.min(pane.width - target.region.width, Math.floor(control.x) - target.offset.x)),
      y: Math.max(0, Math.min(pane.height - target.region.height, Math.floor(control.y) - target.offset.y)),
    };
    if (!around) { shots.set(target, { reason: `control outside ${name}` }); continue; }
    if (reference) {
      target.region = around;
      target.offset = { x: Math.floor(control.x) - around.x, y: Math.floor(control.y) - around.y };
    }
    found.push({ target, control, region: around });
  }
  const hoverable = await page.evaluate("matchMedia('(hover: hover)').matches");
  const restOf = region => crop(whole, region.x, region.y, region.width, region.height);
  const walk = [];
  for (const item of found) {
    const { target, control, region } = item;
    if (!wanted(target)) {
      // Tab still goes through it, as when it is captured.
      if (canvas && target.state === 'focus') walk.push({ ...item, skip: true });
      continue;
    }
    if (context.expired()) { shots.set(target, { reason: BUDGET }); continue; }
    // One control that cannot be captured does not cost the others.
    try {
      if (target.state === 'hover') {
        if (!hoverable) { shots.set(target, { reason: `hover media query is false in ${name}` }); continue; }
        const rest = restOf(region);
        const { x, y } = centre(control);
        const watch = panelWatch(pane, control, control, whole);
        let state, held;
        await page.evaluate(MARK_VISIBLE);
        // A busy browser can miss a hover: "nothing changed" is only kept on a second try.
        for (let attempt = 0; attempt < 2 && (!state || samePixels(state, rest)); attempt++) {
          if (attempt) await sleep(300);
          if (reference || target.opens) await page.evaluate(PANEL_MARK);
          await mouse(page, 'mouseMoved', x, y);
          await panelShown(pane, target, watch, reference);
          state = await pane.stable(region);
          // Read where this capture is kept.
          if (attempt || !samePixels(state, rest)) held = await heldRead(pane, item, state, before, reference);
          await park(page);
          await panelGone(target, watch);
        }
        shots.set(target, { rest, state, held });
      } else if (canvas) {
        walk.push({ ...item, rest: restOf(region) });
      } else {
        const rest = restOf(region);
        const watch = panelWatch(pane, control, control, whole);
        if (reference || target.opens) await page.evaluate(PANEL_MARK);
        await page.evaluate(MARK_VISIBLE);
        const reached = await page.evaluate(`(el => { el.focus({ focusVisible: true, preventScroll: true }); return document.activeElement === el; })(window.__controls[${control.index}])`);
        if (!reached) { shots.set(target, { reason: `focus did not reach the control in ${name}` }); continue; }
        await panelShown(pane, target, watch, reference);
        const state = await pane.stable(region);
        shots.set(target, { rest, state, held: await heldRead(pane, item, state, before, reference) });
        await page.evaluate('document.activeElement?.blur()');
        await panelGone(target, watch);
      }
    } catch (error) { shots.set(target, { reason: reasonOf(error, where) }); }
  }
  const waiting = () => walk.some(item => !item.skip);
  if (waiting()) {
    // One walk with Tab, capturing each target as it is reached.
    try {
      await page.evaluate("document.querySelector('canvas').focus({ preventScroll: true })");
      for (let steps = 0; steps < TAB_CAP && waiting() && !context.expired(); steps++) {
        if (walk.some(item => item.target.opens)) await page.evaluate(PANEL_MARK);
        await page.evaluate(MARK_VISIBLE);
        for (const type of ['keyDown', 'keyUp']) await page.send('Input.dispatchKeyEvent', { type, key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
        await pane.settle();
        const at = await page.evaluate(CANVAS_FOCUS);
        for (let i = walk.length - 1; at && i >= 0; i--) {
          if (!contains(walk[i].control, at)) continue;
          if (!walk[i].skip) {
            try {
              await panelShown(pane, walk[i].target, panelWatch(pane, walk[i].control, walk[i].control, whole), false);
              const state = await pane.stable(walk[i].region);
              shots.set(walk[i].target, { rest: walk[i].rest, state, held: await heldRead(pane, walk[i], state, before, false) });
            }
            catch (error) { shots.set(walk[i].target, { reason: reasonOf(error, where) }); }
          }
          walk.splice(i, 1);
          steps = -1;
        }
      }
    } catch (error) {
      // What was captured before the time was up stays.
      if (!context.expired()) throw error;
    }
    for (const { target } of walk.filter(item => !item.skip)) shots.set(target, { reason: context.expired() ? BUDGET : `focus did not reach the control in ${name}` });
  }
  return shots;
}

/**
 * With the pointer on a row of a table, for each example that has one: what the
 * reference and each pane show of all its rows. `read` is that of the pane at
 * rest. A pane puts the pointer on the partner of the
 * reference's text. `targets` is filled by the reference.
 */
async function captureRows(context, pane, { page: read }, targets, reference, wanted) {
  const shots = new Map();
  if (!read) return shots;
  const name = PANE_NAMES[reference ? 'reference' : pane.canvas ? 'webgpu' : 'dom'];
  if (reference) {
    for (const row of pane.rows) {
      const own = exampleRead(read, row.id);
      for (const target of own ? hoverRows(own) : []) targets.push({ ...target, example: row.id, read: own });
    }
  }
  for (const target of targets) {
    if (!wanted(target)) continue;
    if (context.expired()) { shots.set(target, { reason: BUDGET }); continue; }
    try {
      const own = reference ? target.read : exampleRead(read, target.example);
      const row = read.rows.find(r => r.id === target.example);
      if (!own || !row) { shots.set(target, { reason: `row missing in ${name}` }); continue; }
      const pairs = reference ? null : pairTexts(target.read.texts, own.texts, own.canvas, () => {}).pairs;
      const text = reference ? target.texts[0] : outsideControls(own, pairs.filter(([a]) => target.texts.includes(a)).map(([, b]) => b))[0];
      const region = clipped(row, pane);
      const shot = { read: own, pairs, row, region };
      if (!text) { shots.set(target, { ...shot, untold: 'no text of a table row is free of controls, to put the pointer on' }); continue; }
      if (!await pane.page.evaluate("matchMedia('(hover: hover)').matches")) { shots.set(target, { reason: `hover media query is false in ${name}` }); continue; }
      // Taken now: what the states of controls left, as a focus ring, is in both pictures.
      await park(pane.page);
      await pane.settle();
      shot.rest = await pane.stable(region);
      // A busy browser can miss a hover: "nothing changed" is only kept on a second try.
      for (let attempt = 0; attempt < 2 && (!shot.hover || samePixels(shot.hover, shot.rest)); attempt++) {
        if (attempt) await sleep(300);
        await mouse(pane.page, 'mouseMoved', row.x + centre(text).x, row.y + centre(text).y);
        await pane.settle();
        shot.hover = await pane.stable(region);
        await park(pane.page);
        await pane.settle();
      }
      shots.set(target, shot);
    } catch (error) { shots.set(target, { reason: reasonOf(error, pane.where) }); }
  }
  return shots;
}

/** What one side of `captureRows` shows, against the reference's. */
function rowHover(target, expected, own) {
  const failed = expected?.reason ?? own?.reason ?? (expected && own ? null : 'not reached');
  if (failed) return { reason: failed };
  const untold = expected.untold ?? own.untold;
  if (untold) return { findings: [], notCompared: [{ reason: untold, count: 1 }] };
  const sides = [expected, own];
  // Each picture is of its example's row, from where the clipped region begins.
  const placed = key => sides.map(({ [key]: image, row, region }) => ({ image, origin: { x: row.x - region.x, y: row.y - region.y } }));
  return compareRowHover([target.read, own.read], own.pairs, target, { scale: 1, rest: placed('rest'), hover: placed('hover') });
}

/** Whether the control opens its panel at the pointer, with the right button. */
const atPointer = (component, control) => component === 'context-menu' || Boolean(control.slot?.includes('context-menu'));

export async function openControl(pane, component, control, rest) {
  const { page } = pane;
  const { x, y } = centre(control);
  // A hover card opens under the pointer, late.
  if (component === 'hover-card' || control.slot?.includes('hover-card')) {
    const watch = panelWatch(pane, control, control, rest);
    await page.evaluate(PANEL_MARK);
    await mouse(page, 'mouseMoved', x, y);
    if (await until(() => watch.shows(), PANEL_WAIT)) await panelStill(pane, watch);
    return;
  }
  await mouse(page, 'mouseMoved', x, y);
  const right = atPointer(component, control);
  const button = right ? 'right' : 'left';
  // Both are sent at once: a busy run would make a long press of it, and a Select, whose list
  // opens under the pointer, takes a release after 400 ms as a choice and closes.
  await Promise.all([
    mouse(page, 'mousePressed', x, y, { button, buttons: right ? 2 : 1, clickCount: 1 }),
    mouse(page, 'mouseReleased', x, y, { button, buttons: 0, clickCount: 1 }),
  ]);
  await sleep(150);
}

/** The pane after opening. A busy browser can open late: until then only the control itself has changed. */
async function openedPane(pane, component, control, rest) {
  await openControl(pane, component, control, rest);
  let state = await pane.stable(wholeOf(pane));
  for (const wait of [500, 1500]) {
    if (openedOutside(rest, state, control)) break;
    await sleep(wait);
    state = await pane.stable(wholeOf(pane));
  }
  return state;
}

// ---- a change in time ----

// The canvas takes its time from the page: it stands still from `hold` and moves when told.
// `asked` counts the frames that are still to come. While it stands they run only between
// `open` and `shut`, as the tool waits: a canvas that waits for a delay asks for one after
// another, and a software adapter would be behind by all those equal pictures.
const CLOCK = `{
  const real = performance.now.bind(performance), frame = requestAnimationFrame.bind(window), cancel = cancelAnimationFrame.bind(window);
  const waiting = new Set(), kept = new Map();
  let held = null, from = 0, ahead = 0, closed = false;
  // By our own id: a frame that is kept is asked for again.
  const asked = new Map();
  let last = 0;
  const ask = (id, run) => frame(() => {
    if (held !== null && closed) { kept.set(id, run); return; }
    waiting.delete(id);
    asked.delete(id);
    run(performance.now());
  });
  const open = () => {
    closed = false;
    for (const [id, run] of kept) asked.set(id, ask(id, run));
    kept.clear();
  };
  performance.now = () => held ?? real() + ahead;
  window.requestAnimationFrame = run => {
    const id = ++last;
    waiting.add(id);
    asked.set(id, ask(id, run));
    return id;
  };
  window.cancelAnimationFrame = id => { waiting.delete(id); kept.delete(id); cancel(asked.get(id)); asked.delete(id); };
  window.__clock = {
    asked: () => waiting.size,
    open, shut() { closed = true; },
    hold() { held = from = performance.now(); closed = true; },
    at(ms) { held = from + ms; },
    release() { if (held !== null) ahead = held - real(); held = null; open(); },
  };
}`;

const FRAMES = '(window.__clock?.open(), new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))).then(() => window.__clock?.shut()))';
// Whether an animation ends: one that follows a scroll position has no time, one can repeat for ever.
const TIMED = `(a => a.timeline instanceof DocumentTimeline && a.effect?.getComputedTiming().iterations !== Infinity)`;
// Each animation that started since the click, `ms` after it, or after the step that first saw it.
// One that is over is finished: a page can wait for that before it removes what closed, and a paused
// animation past its end is neither finished nor listed.
// Says how many it moved or finished: with none, the page is as it was.
const ANIMATIONS_AT = ms => `(() => {
  const seen = window.__motion ??= new Map();
  for (const a of document.getAnimations()) if (!seen.has(a) && ${TIMED}(a)) seen.set(a, ${ms});
  let moved = 0;
  for (const [a, from] of seen) {
    if (a.playState === 'finished') continue;
    moved++;
    if (${ms} - from >= a.effect?.getComputedTiming().endTime) a.finish();
    else { a.pause(); a.currentTime = ${ms} - from; }
  }
  return moved;
})()`;
const ANIMATIONS_END = `(async () => {
  for (let i = 0; i < 5; i++) {
    for (const a of [...window.__motion?.keys() ?? [], ...document.getAnimations()]) if (${TIMED}(a)) a.finish();
    await ${FRAMES};
  }
  window.__motion = null;
})()`;

// What a control does where it stands, or that it opens a panel over the page.
const CHANGES = index => `(el => {
  const is = name => el.getAttribute(name), role = is('role');
  // The panel of a navigation menu opens under the pointer, before any click.
  if ((is('aria-haspopup') && is('aria-haspopup') !== 'false') || /^(navigation-menu|tooltip|hover-card|context-menu)-trigger$/.test(el.dataset.slot)) return { panel: true };
  const kind = role === 'switch' || role === 'checkbox' || el.type === 'checkbox' ? role ?? 'checkbox'
    : role === 'radio' || el.type === 'radio' ? !(el.checked || is('aria-checked') === 'true') && 'radio'
    : role === 'tab' ? is('aria-selected') !== 'true' && 'tab'
    : is('aria-pressed') !== null ? 'toggle'
    : is('aria-expanded') !== null || el.localName === 'summary' || /(accordion|collapsible)-trigger/.test(el.dataset.slot ?? '') ? 'disclosure' : null;
  return { kind: kind || null };
})(window.__controls[${index}])`;

const CLOSING = 'closing a panel is not compared over time';

/**
 * What `pane` shows of the example `id` before the click on `control`, at each of
 * `TIMES` after it and at the end, with a clock that only moves here. `{ reason }`
 * where the clock does not reach what changes.
 */
async function framesOf(pane, id, control) {
  const { page, canvas } = pane;
  const at = centre(control);
  let point = null;
  const read = async () => {
    const page = await readPage(pane, pane.rows, null, { motion: true });
    const got = exampleRead(page, id);
    if (!got) throw new PaneError('row missing');
    const row = page.rows.find(r => r.id === id);
    point ??= { x: at.x - row.x, y: at.y - row.y };
    return got;
  };
  const wait = () => (canvas ? pane.settle() : page.evaluate(FRAMES));
  const { x, y } = at;
  await mouse(page, 'mouseMoved', x, y);
  await sleep(60);
  await pane.settle();
  const before = await read();
  try {
    await (canvas ? page.evaluate('window.__clock.hold()') : page.send('Animation.setPlaybackRate', { playbackRate: 0 }));
    for (const [type, buttons] of [['mousePressed', 1], ['mouseReleased', 0]]) await mouse(page, type, x, y, { button: 'left', buttons, clickCount: 1 });
    await wait();
    // What a timer of the page's scripts changes would be read as motion, at whatever time the run is
    // slow enough to meet it: the clock stands until the short timers have run.
    const still = async () => JSON.stringify([await read(), canvas ? 0 : await page.evaluate('document.getAnimations().length')]);
    const clicked = await still();
    await sleep(100);
    for (let i = 0; i < 18 && await page.evaluate('window.__timers.size'); i++) await sleep(50);
    await wait();
    if (await still() !== clicked) return { reason: SCRIPTED };
    // With nothing left that the clock moves, a read would only repeat the one before.
    const frames = [];
    for (const ms of TIMES) {
      const moves = await page.evaluate(canvas ? `window.__clock.at(${ms}), window.__clock.asked()` : ANIMATIONS_AT(ms));
      if (moves || !ms) await wait();
      frames.push(moves || !ms ? await read() : frames.at(-1));
    }
    await (canvas ? page.evaluate('window.__clock.at(5000)') : page.evaluate(ANIMATIONS_END));
    await wait();
    const end = await read();
    // What a timer of the page's scripts still changes, the clock does not reach.
    await sleep(SCRIPT_WAIT);
    await wait();
    if (JSON.stringify(await read()) !== JSON.stringify(end)) return { reason: SCRIPTED };
    return { before, frames, end, clicked: point };
  } finally {
    await (canvas ? page.evaluate('window.__clock.release()') : page.send('Animation.setPlaybackRate', { playbackRate: 1 }));
    await park(page);
  }
}
const SCRIPT_WAIT = 300;
const SCRIPTED = 'the change is driven by script timers that the test clock does not reach';

/** How a panel is opened: under the pointer, by a press, or both where it may be either. */
const openedBy = (component, control) => (['tooltip', 'hover-card'].includes(component) || /tooltip|hover-card/.test(control.slot) ? 'hover'
  : control.slot === 'navigation-menu-trigger' ? 'menu' : atPointer(component, control) ? 'right' : 'press');

// Six frames: a delay of 700 ms takes 8 steps and at most 6 more, in place of 44.
const LOOK = 6 * FRAME;
const NO_PANEL = 'no panel opened with the clock held';
const PAINTED_ON_THE_WAY = 'the canvas paints a panel otherwise on the way than it states';

/**
 * The panel and backdrop that `control` opens, at each of `TIMES` after they appear and at the end,
 * as `{ before, frames, end }` of `{ panel, backdrop }`. `{ reason }` where that cannot be told.
 * The clocks of the canvas and of the page's animations both stand before the pointer moves.
 *
 * A canvas paints all of itself at each step of its clock, which on a software adapter takes
 * seconds: a panel with a delay is looked for in steps of `LOOK` first. The result is then
 * `{ after }`, the last step without it: a new load goes on from there, one frame at a time.
 */
async function panelFramesOf(pane, control, by, after = null) {
  const { page, canvas } = pane;
  const { x, y } = centre(control);
  // A menu at the pointer opens inside its control. Any other control changes on its own, as by the
  // fade of its focus ring, which is not its panel.
  const own = by === 'right' ? null : control;
  await park(page);
  await pane.settle();
  await page.evaluate(PANEL_MARK);
  const rest = canvas ? await pane.capture(wholeOf(pane), true) : null;
  const wait = () => (canvas ? pane.settle() : page.evaluate(FRAMES));
  const { window, beside, near, snap, shows } = panelWatch(pane, control, own, rest);
  const shot = async state => (canvas ? { ...state, image: await pane.capture(wholeOf(pane), true) } : state);
  const press = async () => {
    const button = by === 'right' ? 'right' : 'left';
    await mouse(page, 'mousePressed', x, y, { button, buttons: by === 'right' ? 2 : 1, clickCount: 1 });
    await mouse(page, 'mouseReleased', x, y, { button, buttons: 0, clickCount: 1 });
  };
  try {
    if (canvas) await page.evaluate('window.__clock.hold()');
    await page.send('Animation.setPlaybackRate', { playbackRate: 0 });
    await mouse(page, 'mouseMoved', x, y);
    if (by === 'press' || by === 'right') await press();
    // A delay before opening can run by a script timer or by the canvas's time, which moves here
    // until the panel is there: the times are counted from then.
    let from = 0, found = false;
    for (const started = Date.now(); !found && (Date.now() - started < 2500 || (canvas && from < 1500));) {
      await wait();
      found = await shows(await snap());
      if (found) break;
      if (canvas) {
        from = after === null ? from + LOOK : from < after ? after : from + FRAME;
        await page.evaluate(`window.__clock.at(${from})`);
      }
      await sleep(50);
      if (by === 'menu' && Date.now() - started > 800) { by = 'press'; await press(); }
    }
    if (!found) return { reason: NO_PANEL };
    if (from && after === null) return { after: from - LOOK };
    await wait();
    const still = async () => JSON.stringify(await snap());
    const first = await still();
    await sleep(100);
    for (let i = 0; i < 18 && await page.evaluate('window.__timers.size'); i++) await sleep(50);
    await wait();
    if (await still() !== first) return { reason: SCRIPTED };
    const frames = [];
    for (const ms of TIMES) {
      let moves = await page.evaluate(ANIMATIONS_AT(ms));
      if (canvas) moves += await page.evaluate(`window.__clock.at(${from + ms}), window.__clock.asked()`);
      if (moves || !ms) await wait();
      frames.push(moves || !ms ? await shot(await snap()) : frames.at(-1));
    }
    if (canvas) await page.evaluate(`window.__clock.at(${from + 5000})`);
    await page.evaluate(ANIMATIONS_END);
    await wait();
    const end = await shot(await snap());
    await sleep(SCRIPT_WAIT);
    await wait();
    if (await still() !== JSON.stringify({ parts: end.parts, ...(canvas && { stated: end.stated }) })) return { reason: SCRIPTED };
    return panelRead({ frames, end }, own, window, rest, { beside, near });
  } finally {
    if (canvas) await page.evaluate('window.__clock.release()');
    await page.send('Animation.setPlaybackRate', { playbackRate: 1 });
    await park(page);
  }
}

/** The panel and backdrop of the reads of `panelFramesOf`, as `comparePanels` takes them. */
function panelRead({ frames, end }, control, window, rest, { beside, near }) {
  const chosen = panelOf(end.parts, control, window);
  const box = ({ around, alpha, ...own }) => own;
  const of = state => ({ ...(state.parts[chosen.panel] && { panel: box(state.parts[chosen.panel]) }),
    ...(state.parts[chosen.backdrop] && { backdrop: { opacity: shade(state.parts[chosen.backdrop]) } }) });
  // A backdrop may fade by the alpha of its colour too.
  const shade = ({ opacity, alpha }) => Math.round((opacity * alpha / end.parts[chosen.backdrop].alpha) * 1000) / 1000;
  const done = (at, last) => ({ before: {}, frames: at, end: last });
  // A panel that is elements of the page is read from them, also over a canvas.
  if (!rest || (!end.stated && chosen.panel >= 0)) return done(frames.map(of), of(end));
  // The canvas states a box and no opacity: what it paints says whether anything is on the way.
  const around = end.stated && grown(end.stated, SHADOW);
  // Most of what is around the panel changed: it lies on a backdrop.
  const outside = at => !contains(around, at);
  const covered = around && changedPixels(rest, end.image, outside) > 0.5 * (end.image.width * end.image.height - around.width * around.height);
  const inside = around && grown(end.stated, -EDGE);
  // Where the panel and what is behind it would show it on the way.
  const watched = at => beside(at) && (!around ? contains(near, at) : contains(around, at) ? !contains(inside, at) : covered);
  if (frames.every(frame => !changedPixels(end.image, frame.image, watched))) {
    const last = { panel: { ...end.stated, opacity: 1 }, ...(covered && { backdrop: { opacity: 1 } }) };
    return done(frames.map(() => last), last);
  }
  if (!end.stated) return { reason: 'the canvas states no box of a panel, and paints something on the way' };
  if (frames.every(frame => JSON.stringify(frame.stated) === JSON.stringify(end.stated))) return { reason: PAINTED_ON_THE_WAY };
  return done(frames.map(frame => ({ ...(frame.stated && { panel: frame.stated }) })), { panel: end.stated });
}

/** One result of an example that has a control of each kind: in place, and with a panel. */
function mergedMotion(parts) {
  // The run counts as out of time by the reason of a result.
  const late = parts.find(part => part.reason?.endsWith(BUDGET));
  if (late || parts.length === 1 || parts.every(part => part.reason)) return late ?? parts[0];
  const reasons = new Map();
  for (const { reason, count } of parts.flatMap(part => part.notCompared ?? [{ reason: part.reason, count: 1 }])) reasons.set(reason, (reasons.get(reason) ?? 0) + count);
  return { findings: parts.flatMap(part => part.findings ?? []), notCompared: [...reasons].map(([reason, count]) => ({ reason, count })) };
}

/**
 * The first control of each of the job's `examples` that changes in place, clicked, in the light
 * theme: one load of each pane. Then the first that opens a panel, each in a load of its own: what is open covers the rest.
 */
async function motionJob(context, worker, job, out) {
  const { component, theme, renderers, rows, examples } = job;
  const wanted = (renderer, id) => context.wants(renderer, component, id, theme, 'rest');
  const targets = [], frames = new Map(), results = new Map();
  const state = (renderer, id, result) => {
    const key = JSON.stringify([renderer, id]);
    if (!results.has(key)) results.set(key, []);
    results.get(key).push(result);
  };
  try {
    for (const pane of ['reference', ...renderers]) {
      const reference = pane === 'reference';
      const todo = reference ? targets : targets.filter(t => wanted(pane, t.row.id) && !frames.get(t).reason);
      if (!reference && !todo.length) continue;
      const page = await worker.page();
      // Motion is reduced in every other read, and again once this one is done.
      const motion = value => page.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value }] });
      try {
        await motion('no-preference');
        let loaded = null;
        const load = async window => loadPane(context, page, pane, { ...job, clock: true, window });
        const failed = (error, list) => {
          const reason = reasonOf(error, `${component} ${PANE_NAMES[pane]} ${MOTION}:`);
          if (reference) for (const renderer of renderers) for (const id of examples) { if (wanted(renderer, id)) state(renderer, id, { reason: `reference: ${reason}` }); }
          else for (const t of list) state(pane, t.row.id, { reason });
        };
        try { loaded = await load(); }
        catch (error) {
          failed(error, todo);
          if (reference) return;
          continue;
        }
        if (reference) {
          const controls = await loaded.controls();
          // The pane has every row, so that places are those of the whole.
          for (const row of loaded.rows.filter(r => examples.includes(r.id))) {
            const own = controls.filter(c => c.row === row.id);
            const found = {};
            for (const control of own) {
              const { kind, panel } = await page.evaluate(CHANGES(control.index));
              // A tooltip or a hover card may be on a control that names no panel.
              const opens = panel || (['tooltip', 'hover-card'].includes(component) && !control.picker);
              const slot = opens ? 'panel' : kind && 'inPlace';
              // The panel of a language picker is the viewer's: the example's own comes first.
              if (!slot || (found[slot] && !(found[slot].control.picker && !control.picker))) continue;
              const alike = own.filter(c => c.acts === control.acts);
              found[slot] = { row, control, panel: Boolean(opens), index: own.filter(c => squash(c.label) === squash(control.label)).indexOf(control), acts: control.acts, nth: alike.indexOf(control), of: alike.length };
            }
            targets.push(...Object.values(found));
          }
        }
        const find = async target => {
          // An example that opened above it has moved the rows.
          loaded.rows = (await readPage(loaded, loaded.rows)).rows;
          const controls = await loaded.controls();
          return findControl(target, loaded, controls) ?? inOrderControl(target, loaded, controls);
        };
        // What changes in place is all read from the first load.
        for (const target of [...todo].sort((a, b) => a.panel - b.panel)) {
          const id = target.row.id;
          const began = Date.now();
          if (context.expired()) {
            if (reference) frames.set(target, { reason: BUDGET });
            else state(pane, id, { reason: BUDGET });
            continue;
          }
          let got;
          try {
            const ready = async () => {
              // A panel has the reference's window, to have the same room.
              if (target.panel) loaded = await load(target.window);
              let control = await find(target);
              // An example that opened above it, or a lower window, can push it out.
              if (!control || centre(control).y >= loaded.height) {
                loaded = await load();
                control = await find(target);
              }
              if (!control) throw new PaneError(`control not found in ${PANE_NAMES[pane]}`);
              return control;
            };
            const control = await ready();
            if (target.panel && control.native) throw new PaneError('a native select opens outside the page');
            if (!target.panel) got = await framesOf(loaded, id, control);
            else {
              const by = openedBy(component, target.control);
              const opened = async at => {
                const read = await panelFramesOf(loaded, at, by);
                if (read.after === undefined) return read;
                const again = await ready();
                return panelFramesOf(loaded, again, by, read.after);
              };
              got = await opened(control);
              // A slow machine can lose a click: only a panel that stays shut in a new load too does not open.
              if (got.reason === NO_PANEL && !context.expired()) got = await opened(await ready());
            }
            // That of the load that was read: `ready` can load again.
            if (reference) target.window = loaded.height;
          } catch (error) { got = { reason: reasonOf(error, loaded.where) }; }
          const what = target.panel ? `${MOTION}-panel` : MOTION;
          context.reads.push({ name: `${component} ${id} ${what} ${PANE_NAMES[pane]}`, seconds: (Date.now() - began) / 1000 });
          if (context.options.reads && !got.reason) out.reads.set(`${component}/${id}-${theme}-${what}-${pane}`, { component, example: id, theme, state: MOTION, pane, ...got });
          if (reference) frames.set(target, got);
          else if (got.reason) state(pane, id, { reason: got.reason });
          else if (!target.panel) state(pane, id, compareMotion(frames.get(target), got));
          else {
            const { findings, notCompared } = comparePanels(frames.get(target), got);
            state(pane, id, { findings, notCompared: [...notCompared, { reason: CLOSING, count: 1 }] });
          }
        }
        if (reference) {
          for (const [target, got] of frames) {
            if (got.reason) for (const renderer of renderers) { if (wanted(renderer, target.row.id)) state(renderer, target.row.id, { reason: `reference: ${got.reason}` }); }
          }
        }
      } finally { if (!page.dead) await motion('reduce'); }
    }
  } finally {
    for (const [key, parts] of results) {
      const [renderer, id] = JSON.parse(key);
      out.structure.push({ component, example: id, theme, renderer, state: MOTION, ...mergedMotion(parts) });
    }
  }
}

// ---- the walk with the Tab key ----

// Lower than most pages of examples, so that the walk has to scroll, and higher than any one control.
const KEYBOARD_WINDOW = 500;
// A walk that goes on finding new stops is cut here.
const KEYBOARD_STEPS = 600;

// What has the focus of a DOM pane, and its box in the window: as it is, and as far as what scrolls
// around it leaves it. `control` counts in the controls read at rest, `other` what is not among them.
const DOM_FOCUS = `(() => {
  const el = document.activeElement;
  if (!el || el === document.body || el === document.documentElement) return null;
  const seen = window.__seen ??= [];
  if (!seen.includes(el)) seen.push(el);
  const box = ({ x, y, width, height }) => ({ x, y, width, height });
  const rect = el.getBoundingClientRect();
  let shown = box(rect), position = 'static';
  for (let node = el; node && node !== document.body && node !== document.documentElement; node = node.parentElement) {
    const s = getComputedStyle(node);
    if (position === 'fixed') break;
    if (position === 'absolute' && s.position === 'static' && s.transform === 'none') continue;
    position = s.position;
    if (node === el || (s.overflowX === 'visible' && s.overflowY === 'visible')) continue;
    const c = node.getBoundingClientRect(), x = Math.max(shown.x, c.left), y = Math.max(shown.y, c.top);
    shown = { x, y, width: Math.max(0, Math.min(shown.x + shown.width, c.right) - x), height: Math.max(0, Math.min(shown.y + shown.height, c.bottom) - y) };
  }
  const named = (el.getAttribute('aria-labelledby') ?? '').split(' ').map(id => document.getElementById(id)?.textContent ?? '').join(' ').trim();
  // A control that is a plain element has its name in its label.
  const name = el.getAttribute('aria-label') || el.textContent.trim() || named || el.labels?.[0]?.textContent.trim()
    || (el.id && document.querySelector('label[for="' + CSS.escape(el.id) + '"]')?.textContent.trim()) || el.placeholder || el.title || el.localName;
  const sample = el.closest('[data-example], [class*="sample-id-"]');
  const row = sample?.dataset.example ?? sample?.className.match(/sample-id-([\\w-]+)/)?.[1];
  return { control: (window.__controls ?? []).indexOf(el), other: seen.indexOf(el), row, name: name.slice(0, 80), box: box(rect), shown, scroll: Math.round(scrollY) };
})()`;

// The controls of a canvas, and what it says has the focus: itself, or an element of the page over it.
const CANVAS_WALK = canvasApi(`
  const controls = JSON.parse(api.debug_example_controls())
    .filter(c => !['icon', 'image'].includes(c.kind) && !c.hidden && c.width > 0 && c.height > 0)
    .map(c => place({ kind: c.kind, slot: c.slot ?? '', label: c.label || c.text || c.placeholder || '', x: c.x, y: c.y, width: c.width, height: c.height }));
  const el = document.activeElement;
  if (!el || el === document.body || el === document.documentElement) return { controls, focus: null };
  const c = api.debug_focused_control_center();
  let holder = null;
  if (el !== document.querySelector('canvas')) {
    const r = el.getBoundingClientRect();
    const seen = r.width > 4 && r.height > 4 && el.checkVisibility({ opacityProperty: true, visibilityProperty: true });
    holder = { tag: el.localName, name: el.getAttribute('aria-label') || el.textContent.trim().slice(0, 80) || el.localName,
      ...(seen && { box: { x: r.x, y: r.y, width: r.width, height: r.height } }) };
  }
  return { controls, focus: { name: api.debug_focused_control(), at: c.length ? { x: c[0] + at.x, y: c[1] + at.y } : null,
    canvas: c.length ? { x: Math.round(c[0]), y: Math.round(c[1]) } : null, holder }, scroll: Math.round(scrollY) };`);

/** What the focus of a canvas is on, as a step of a walk. `rest` are the controls as read before it. */
function canvasStep({ controls, focus, scroll }, rest) {
  if (!focus) return null;
  const { at, holder } = focus;
  const here = at ? controls.filter(c => Math.abs(centre(c).x - at.x) < 0.5 && Math.abs(centre(c).y - at.y) < 0.5) : [];
  const kind = { Button: 'button', TextField: 'input', 'Invalid TextField': 'input', ScrollArea: 'scroll-area' }[focus.name.split(':')[0]];
  const found = here.find(c => c.kind === kind) ?? here.find(c => !['text', 'scroll-area'].includes(c.kind)) ?? here[0];
  // What it is among all that are alike keeps when something scrolls.
  const alike = (list, c) => list.filter(o => o.kind === c.kind && squash(o.label) === squash(c.label));
  const control = found ? rest.indexOf(alike(rest, found)[alike(controls, found).indexOf(found)]) : -1;
  // A DOM element that a person sees has its own box; an unseen one stands for what is painted.
  const box = holder?.box ?? (found && { x: found.x, y: found.y, width: found.width, height: found.height });
  // `at` is where it is with the page not scrolled, as the controls and rows of a walk are.
  if (!box) return { control: -1, other: `${focus.name}@${focus.canvas?.x},${focus.canvas?.y}`, name: focus.name, scroll, ...(at && { at: { x: at.x, y: at.y + scroll } }), ...(holder && { holder: holder.tag }) };
  // The canvas states no ancestors: a scroll area cuts the control whose middle is in it.
  let shown = box;
  for (const area of controls.filter(c => c.kind === 'scroll-area' && c !== found && contains(c, centre(box)))) {
    const x = Math.max(shown.x, area.x), y = Math.max(shown.y, area.y);
    shown = { x, y, width: Math.max(0, Math.min(shown.x + shown.width, area.x + area.width) - x), height: Math.max(0, Math.min(shown.y + shown.height, area.y + area.height) - y) };
  }
  return { control, other: `${focus.name}@${focus.canvas?.x},${focus.canvas?.y}`, name: found?.label || focus.name, box, shown, scroll, ...(holder && { holder: holder.tag }) };
}

async function pressTab(page) {
  for (const type of ['keyDown', 'keyUp']) await page.send('Input.dispatchKeyEvent', { type, key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
}

// Scrolling to the focus may be smooth, or late: two reads apart must agree.
async function still(settle, read) {
  let step, before;
  for (let i = 0; i < 20; i++) {
    await settle();
    step = await read();
    const now = JSON.stringify(step);
    if (now === before) break;
    before = now;
    await sleep(60);
  }
  return step;
}

/** Tab with real keys from the start of the page, until it leaves, comes round or finds nothing new. */
async function walkOf(context, loaded) {
  const { page, canvas } = loaded;
  const controls = canvas ? (await page.evaluate(CANVAS_WALK)).controls : await loaded.controls();
  await page.evaluate("document.body.tabIndex = -1; document.body.focus({ preventScroll: true }); document.body.removeAttribute('tabindex'); scrollTo(0, 0)");
  const read = async () => (canvas ? canvasStep(await page.evaluate(CANVAS_WALK), controls) : page.evaluate(DOM_FOCUS));
  const steps = [], seen = new Set();
  let ended = 'cap', last = null;
  for (let idle = 0; idle < TAB_CAP && steps.length < KEYBOARD_STEPS; idle++) {
    if (context.expired()) throw new PaneError(BUDGET);
    await pressTab(page);
    const step = await still(loaded.settle, read);
    if (!step) { ended = 'left'; break; }
    const key = focusedIn(step);
    steps.push(step);
    // A date input holds the focus for several presses: that is no round.
    if (key !== last) {
      if (seen.has(key)) { ended = 'round'; break; }
      idle = -1;
    }
    seen.add(key);
    last = key;
  }
  const height = await page.evaluate('document.documentElement.scrollHeight');
  return { canvas, window: { width: loaded.width, height: loaded.height }, height, rows: loaded.rows, controls, steps, ended };
}

/** The walk of each pane in a low window, in the light theme, at rest: one load of each. */
async function keyboardJob(context, worker, job, out) {
  const { component, theme, renderers, rows, split } = job;
  const wanted = (renderer, id) => context.wants(renderer, component, id, theme, 'rest');
  let expected = null;
  for (const pane of ['reference', ...renderers]) {
    let walk, reason;
    try {
      const loaded = await loadPane(context, await worker.page(), pane, { ...job, window: KEYBOARD_WINDOW });
      // A page that the window holds has nothing to scroll to.
      if (pane === 'reference' && await loaded.page.evaluate('document.documentElement.scrollHeight') <= KEYBOARD_WINDOW) walk = null;
      else walk = await walkOf(context, loaded);
    } catch (error) { reason = reasonOf(error, `${component} ${theme} ${PANE_NAMES[pane]} ${KEYBOARD}:`); }
    if (context.options.reads && walk) out.reads.set(`${component}/${split ? `${rows[0].id}-` : ''}${theme}-${KEYBOARD}-${pane}`, { component, theme, state: KEYBOARD, pane, ...walk });
    if (pane === 'reference') { expected = { walk, reason }; if (walk === null) break; continue; }
    const own = reason ?? (expected.reason && `reference: ${expected.reason}`);
    const results = own ? null : compareWalks(expected.walk, walk);
    for (const { id } of rows) if (wanted(pane, id)) out.structure.push({ component, example: id, theme, renderer: pane, state: KEYBOARD, ...(own ? { reason: own } : results.get(id) ?? nothing('the reference focuses nothing in it')) });
  }
  if (expected.walk === null) {
    for (const renderer of renderers) for (const { id } of rows) if (wanted(renderer, id)) out.structure.push({ component, example: id, theme, renderer, state: KEYBOARD, ...nothing('the page is not higher than the window') });
  }
}

// ---- the walk with the Tab key from pane to pane, in the viewer ----

// A screen on which the three panes are side by side in one scroller.
const VIEWER_WINDOW = { width: 1440, height: 900 };
// The panes as the viewer has them from the left, with their frames.
const VIEWER_FRAMES = [['dom', 'mikui-frame'], ['reference', 'shadcn-frame'], ['webgpu', 'webgpu-frame']];
// Presses of Tab to get into a pane, and stops read in it at most.
const ENTER_PRESSES = 12;
const PANE_STEPS = 40;

// Puts the focus on the last thing before a pane that takes the Tab key, in the frames `before`, the
// nearest first, or else on the scroller, and scrolls the comparison to its end, where a person leaves a pane.
const LEAVE_BEFORE = before => `(() => {
  const scroller = document.querySelector('.comparison-scroll');
  const found = ${JSON.stringify(before)}.some(id => {
    const frame = document.getElementById(id), page = frame.contentDocument;
    return [...page?.querySelectorAll('a[href],button,input,select,textarea,summary,[tabindex],[contenteditable]') ?? []].reverse()
      .some(el => {
        if (el.tabIndex < 0 || el.matches(':disabled') || el.closest('[inert]') || !el.checkVisibility({ visibilityProperty: true })) return false;
        frame.contentWindow.focus();
        el.focus({ preventScroll: true });
        return page.activeElement === el;
      });
  });
  if (!found) scroller.focus({ preventScroll: true });
  scroller.scrollTop = scroller.scrollHeight;
})()`;

// Where the focus is in the viewer, and what of its window shows the panes.
const VIEWER_AT = `(() => {
  const scroller = document.querySelector('.comparison-scroll');
  const box = scroller.getBoundingClientRect();
  const x = Math.max(0, box.x + scroller.clientLeft), y = Math.max(0, box.y + scroller.clientTop);
  const frames = {}, active = document.activeElement, passed = [];
  for (const frame of scroller.querySelectorAll('iframe')) {
    const r = frame.getBoundingClientRect();
    frames[frame.id] = { x: r.x - x, y: r.y - y, width: r.width, height: r.height };
    // The focus is on something after the frame: a later pane, or a button beside the rows.
    if (active && frame.compareDocumentPosition(active) === Node.DOCUMENT_POSITION_FOLLOWING) passed.push(frame.id);
  }
  return { focus: active?.id ?? '', passed, frames, scrolls: scroller.scrollHeight > scroller.clientHeight,
    window: { width: Math.min(innerWidth, box.x + scroller.clientLeft + scroller.clientWidth) - x,
      height: Math.min(innerHeight, box.y + scroller.clientTop + scroller.clientHeight) - y } };
})()`;

/** A step of a pane in the window of the viewer: its boxes moved by the place of the frame, which cuts them too. */
function inViewer(step, frame) {
  const move = box => ({ ...box, x: box.x + frame.x, y: box.y + frame.y });
  const box = move(step.box), shown = move(step.shown);
  const x = Math.max(shown.x, frame.x), y = Math.max(shown.y, frame.y);
  return { ...step, box, shown: { x, y, width: Math.max(0, Math.min(shown.x + shown.width, frame.x + frame.width) - x),
    height: Math.max(0, Math.min(shown.y + shown.height, frame.y + frame.height) - y) } };
}

/** For each frame of the page, what evaluates in the document that is in it now. */
async function frameContexts(page) {
  if (!page.frames) {
    const contexts = page.frames = new Map();
    page.on('Runtime.executionContextCreated', ({ context }) => { if (context.auxData?.isDefault) contexts.set(context.auxData.frameId, context.id); });
    await page.send('Runtime.enable');
  }
  return async id => {
    const { result } = await page.send('Runtime.evaluate', { expression: `document.getElementById('${id}')` });
    const { node } = await page.send('DOM.describeNode', { objectId: result.objectId });
    return async expression => {
      if (page.expired()) throw new PaneError(BUDGET);
      const { result, exceptionDetails } = await page.send('Runtime.evaluate',
        { expression, contextId: page.frames.get(node.frameId), returnByValue: true, awaitPromise: true });
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      return result.value;
    };
  };
}

/** One load of the viewer, with `replaced` panes of a run in their frames. */
async function loadViewer(context, page, component, theme) {
  const { options, port, loadTimeout } = context;
  if (context.expired()) throw new PaneError(BUDGET);
  for (const identifier of page.scripts.splice(0)) await page.send('Page.removeScriptToEvaluateOnNewDocument', { identifier });
  const only = (id, source) => `if (window.frameElement?.id === '${id}') {\n${source}\n}`;
  const sources = [...stillScripts(component), TRACK_TIMERS];
  for (const [pane, id] of VIEWER_FRAMES) {
    for (const source of pane === 'webgpu' ? [CANVAS_BACKDROP, `if (globalThis.GPUDevice) (${trackMessagePaint})();`] : [NO_CARET]) sources.push(only(id, source));
    if (options.panes?.[pane]?.script) sources.push(only(id, options.panes[pane].script));
  }
  for (const source of sources) page.scripts.push((await page.send('Page.addScriptToEvaluateOnNewDocument', { source })).identifier);
  await page.send('Emulation.setDeviceMetricsOverride', { ...VIEWER_WINDOW, deviceScaleFactor: 1, mobile: false });
  await park(page);
  const frameOf = await frameContexts(page);
  const before = await page.evaluate('performance.timeOrigin');
  const url = new URL('index.html', `http://127.0.0.1:${port}/`);
  url.search = new URLSearchParams({ component, theme });
  const { errorText } = await page.send('Page.navigate', { url: url.href });
  if (errorText) throw new PaneError('the viewer failed to load');
  const deadline = Date.now() + loadTimeout;
  const wait = async (expression, late) => {
    for (;;) {
      let got;
      try { got = await page.evaluate(expression); }
      catch (error) { if (page.dead || error instanceof PaneError) throw error; }
      if (got) return got;
      if (Date.now() > deadline) throw new PaneError(late);
      await sleep(40);
    }
  };
  await wait(`performance.timeOrigin !== ${before} && !!document.documentElement?.dataset.smoke`, 'the viewer did not load in time');
  const paths = VIEWER_FRAMES.flatMap(([pane, id]) => (options.panes?.[pane]?.url ? [[id, options.panes[pane].url(component, theme)]] : []));
  // A replaced pane is beside the viewer's own, as its DOM pane is.
  const base = await page.evaluate("document.getElementById('mikui-frame').src");
  for (const [id, path] of paths) {
    await page.evaluate(`new Promise(done => { const frame = document.getElementById('${id}'); frame.addEventListener('load', done, { once: true });
      frame.src = ${JSON.stringify(new URL(path, base).href)}; })`);
  }
  const panes = {};
  for (const [pane, id] of VIEWER_FRAMES) {
    page.reading = { component, theme, pane };
    try {
      const smoke = await wait(`(frame => !frame.dataset.loading && frame.contentDocument?.documentElement.dataset.component === '${component}'
        && frame.contentDocument.documentElement.dataset.smoke)(document.getElementById('${id}'))`, 'pane did not load in time');
      if (smoke !== 'pass') throw new PaneError({ unsupported: 'WebGPU unavailable', gap: 'pane reports a gap' }[smoke] ?? 'pane failed to load');
      panes[pane] = { evaluate: await frameOf(id) };
    } catch (error) { panes[pane] = { reason: reasonOf(error, `${component} ${PANE_NAMES[pane]} in the viewer:`) }; }
  }
  page.reading = null;
  return panes;
}

/** Tab from the end of what is before a pane into it, and on until more than a screen below where it came in. */
async function paneWalk(context, page, pane, { evaluate }, ids) {
  const at = VIEWER_FRAMES.findIndex(([name]) => name === pane);
  const [, frame] = VIEWER_FRAMES[at];
  const canvas = pane === 'webgpu';
  const settle = async () => {
    await evaluate(SETTLE(!canvas));
    await page.evaluate('new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))');
  };
  await evaluate(LOADED);
  await settle();
  const rows = await evaluate(canvas ? CANVAS_ROWS : `(${domRows})(${JSON.stringify(ids)})`);
  const controls = canvas ? (await evaluate(CANVAS_WALK)).controls : await evaluate(`(${domControls})(${JSON.stringify(ids)})`);
  await evaluate('window.__seen = []');
  await page.evaluate(LEAVE_BEFORE(VIEWER_FRAMES.slice(0, at).map(([, id]) => id).reverse()));
  const read = async () => {
    const viewer = await page.evaluate(VIEWER_AT);
    if (viewer.focus !== frame) return { viewer };
    const step = canvas ? canvasStep(await evaluate(CANVAS_WALK), controls) : await evaluate(DOM_FOCUS);
    return { viewer, step };
  };
  const steps = [], seen = new Set();
  let ended = 'cap', last = null, window, top, scrolls;
  for (let presses = 0; steps.length < PANE_STEPS; presses++) {
    if (context.expired()) throw new PaneError(BUDGET);
    if (!steps.length && presses === ENTER_PRESSES) return { reason: `${ENTER_PRESSES} presses of Tab do not get into the pane`, stuck: true };
    await pressTab(page);
    const { viewer, step } = await still(settle, read);
    ({ window, scrolls } = viewer);
    if (!step) {
      // Out of the pane again, or past it with nothing in it that takes the focus.
      if (steps.length || viewer.passed.includes(frame)) { ended = 'left'; break; }
      continue;
    }
    const key = focusedIn(step);
    steps.push(step.box ? inViewer(step, viewer.frames[frame]) : step);
    if (key !== last && seen.has(key)) { ended = 'round'; break; }
    seen.add(key);
    last = key;
    // In the pane's own document, which does not move with the scroller.
    if (step.box) {
      top ??= step.box.y;
      if (step.box.y - top > window.height) break;
    }
  }
  return { canvas, entered: true, window, scrolls, rows, controls, steps, ended };
}

/** The walk of each pane in the viewer, against that of the reference's: one load for a component. */
async function viewerKeyboardJob(context, worker, job, out) {
  const { component, theme, renderers, rows } = job;
  const wanted = (renderer, id) => context.wants(renderer, component, id, theme, 'rest');
  const page = await worker.page();
  const panes = await loadViewer(context, page, component, theme);
  const walks = {}, stuck = new Set();
  for (const [pane] of VIEWER_FRAMES) {
    if (pane !== 'reference' && !renderers.includes(pane)) continue;
    let { reason } = panes[pane];
    if (!reason) {
      page.reading = { component, theme, pane };
      try {
        const walk = await paneWalk(context, page, pane, panes[pane], rows.map(row => row.id));
        if (walk.reason) {
          reason = walk.reason;
          if (walk.stuck) stuck.add(pane);
        } else {
          walks[pane] = walk;
          if (context.options.reads) out.reads.set(`${component}/${theme}-${VIEWER_KEYBOARD}-${pane}`, { component, theme, state: VIEWER_KEYBOARD, pane, ...walk });
        }
      } catch (error) { reason = reasonOf(error, `${component} ${PANE_NAMES[pane]} ${VIEWER_KEYBOARD}:`); }
    }
    panes[pane] = { reason };
    page.reading = null;
  }
  const empty = walks.reference?.steps.length === 0;
  for (const renderer of renderers) {
    // Where the reference focuses nothing, there is nothing that a pane has to be entered for;
    // one that is entered all the same has to show what it focuses.
    const own = (empty && stuck.has(renderer) ? undefined : panes[renderer].reason) ?? (panes.reference.reason && `reference: ${panes.reference.reason}`);
    const results = own || !walks[renderer] ? null : compareWalks(walks.reference, walks[renderer]);
    for (const { id } of rows) {
      if (!wanted(renderer, id)) continue;
      out.structure.push({ component, example: id, theme, renderer, state: VIEWER_KEYBOARD,
        ...(own ? { reason: own } : results?.get(id) ?? nothing(empty ? 'the reference focuses nothing in it'
          : walks.reference.scrolls ? 'the short walk in the viewer does not reach it' : 'the comparison has nothing to scroll')) });
    }
  }
}

// ---- jobs ----

const kindOf = job => job.run.name.replace('Job', '');

/** What a result about every control in a job's pane is filed under. */
const wholePane = ({ component, theme, rows, split, examples }) => ({ component, example: '*', theme,
  ...((split || (examples && examples.length < rows.length)) && { examples: examples ?? rows.map(row => row.id) }) });

const wholeOf = pane => ({ x: 0, y: 0, width: pane.width, height: pane.height });

/** reference | DOM | WebGPU in one file, and the difference of each renderer beside it. */
function saveImages(context, [component, name, images, differences]) {
  const dir = join(context.options.outDir, 'images', context.id, component);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, `${name}.png`), encodePng(sideBySide(images)));
  const present = images.filter(Boolean);
  context.pictures[`${component}/${name}`] = [Math.max(...present.map(i => i.width)), Math.max(...present.map(i => i.height))];
  // Made only here: most results are never pictured.
  for (const [renderer, image] of Object.entries(differences)) writeFileSync(join(dir, `${name}-${renderer}-diff.png`), encodePng(image()));
  context.differences[`${component}/${name}`] = Object.keys(differences);
}

/** Whether a picture is wanted of these results. */
const pictured = (context, results) => results.some(result => (context.options.pictures === 'measured' ? result.status === 'measured' : result.differs));

// ---- structure and text ----

/** `{ page }` or `{ reason }`: a read that fails costs no pixel result. `control` is the one that was opened. */
async function pageOf(pane, before = null, control = null, options = {}) {
  if (pane.picturesOnly) return { reason: 'only pictures are compared' };
  try { return { page: await readPage(pane, pane.rows, control, options), before }; }
  catch (error) { return { reason: reasonOf(error, pane.where) }; }
}

/**
 * Compares what the reference and `renderer` read of one example in one state.
 * Each read is as `pageOf` gives it, with `before`, the page before opening. With
 * `ink`, `{ scale, images, only }` of the two panes, the ink of texts and the edges
 * of parts are compared.
 */
function structureOf(context, out, job, example, state, renderer, reference, pane, ink = null, open = null) {
  if (!context.options.structure) return;
  const { component, theme } = job;
  const entry = { ...(example === '*' ? wholePane(job) : { component, example, theme }), renderer, state };
  const reads = [reference, pane].map(read => read.page && exampleRead(read.page, example, read.before));
  const reason = reference.reason ? `reference: ${reference.reason}` : pane.reason
    ?? (reads[0] ? (reads[1] ? null : `row missing in ${PANE_NAMES[renderer]}`) : 'row missing in reference');
  // The window of an opened pane, and that of the pane where it is another.
  const [had, has] = [reference, pane].map(read => read.page?.window);
  const windows = had && { window: had, ...(has && (has.width !== had.width || has.height !== had.height) && { paneWindow: has }) };
  const kind = reference.page?.barKind;
  // Where the row is in each picture of `sides`, from which the read is placed.
  const rowOf = read => read.page.rows.find(row => row.id === example);
  const pictures = (sides, images, views) => sides.map((read, i) => {
    const { x, y } = rowOf(read);
    return { image: images[i], origin: { x: x - (views?.[i].x ?? 0), y: y - (views?.[i].y ?? 0) } };
  });
  const placed = shown => shown && { ...shown, images: pictures([reference, pane], shown.images, shown.views) };
  const compare = () => {
    if (!open?.rest) return compareStructure(...reads, placed(ink), placed(open));
    const sides = [reference, pane];
    const boxes = sides.map(read => ({ ...read.at, x: read.at.x - rowOf(read).x, y: read.at.y - rowOf(read).y }));
    // As where one label is that of an input's button: nothing was done to the input.
    if (otherControl(reads, boxes)) return { reason: `another control is taken for this one in ${PANE_NAMES[renderer]}` };
    // The control, in either pane.
    const at = around(...boxes);
    const rest = { reads: open.rest.reads.map(read => exampleRead(read.page, example)), images: pictures(open.rest.reads, open.rest.images, open.views) };
    return compareHeld(...reads, { ...placed(open), held: { at, rest } });
  };
  out.structure.push({ ...entry, ...windows, ...(kind && { barKind: kind }), ...(reason ? { reason } : compare()) });
  if (!context.options.reads) return;
  ['reference', renderer].forEach((name, i) => reads[i] && out.reads.set(`${component}/${example}-${theme}-${state}-${name}`,
    { component, example, theme, state, pane: name, ...reads[i] }));
}

/** The box that holds both. */
const around = (a, b) => {
  const x = Math.min(a.x, b.x), y = Math.min(a.y, b.y);
  return { x, y, width: Math.max(a.x + a.width, b.x + b.width) - x, height: Math.max(a.y + a.height, b.y + b.height) - y };
};

const KEYS = { ArrowDown: { code: 'ArrowDown', windowsVirtualKeyCode: 40 }, Enter: { code: 'Enter', windowsVirtualKeyCode: 13, text: '\r' } };
const NO_OPTIONS = `![...document.querySelectorAll('[role=option]')].some(el => el.checkVisibility({ opacityProperty: true, visibilityProperty: true }))`;

/** With a list open: chooses the next option, leaves the control, and reads. */
async function chosenOf(pane, before) {
  try {
    for (const [key, event] of Object.entries(KEYS)) {
      for (const type of ['keyDown', 'keyUp']) await pane.page.send('Input.dispatchKeyEvent', { type, key, ...event });
      await pane.settle();
    }
    await park(pane.page);
    await pane.page.evaluate('document.activeElement?.blur()');
    // A colour must not be read in its transition, nor a list that is closing.
    for (let attempt = 0; attempt < 10; attempt++) {
      await sleep(150);
      await pane.settle();
      if (await pane.page.evaluate(NO_OPTIONS)) break;
    }
    return pageOf(pane, before);
  } catch (error) { return { reason: reasonOf(error, pane.where) }; }
}

/** Whether what opened is a list to choose from. Not asked of an RTL example: its first control picks the language. */
const isList = (example, { page, before }) => !example.includes('rtl')
  && Boolean(page && exampleRead(page, example, before)?.controls.some(c => c.kind === 'option'));

// ---- jobs of a pane ----

/** Rows at rest, hover and focus of one component in one theme. */
async function restJob(context, worker, job, out) {
  const { component, theme, rows } = job;
  const { renderers } = job;
  const states = job.states.filter(state => state !== 'open');
  const records = Object.fromEntries(renderers.map(renderer => [renderer, new Map(rows.map(row => {
    const item = { component, example: row.id, theme, renderer, result: notMeasured('not reached') };
    if (context.wants(renderer, component, row.id, theme, 'rest')) out.rows.push(item);
    return [row.id, item];
  }))]));
  const crops = {}, shots = {}, rowShots = {}, rowTargets = [];
  let targets = [], referenceReason = null, expectedPage = null;
  // The read at rest of each pane, and its picture.
  const atRest = {};
  let expectedImage = null;
  const structure = (renderer, read, image) => {
    const ink = image && expectedImage && { scale: 1, images: [expectedImage, image] };
    for (const row of rows) if (context.wants(renderer, component, row.id, theme, 'rest')) structureOf(context, out, job, row.id, 'rest', renderer, expectedPage, read, ink);
  };
  // What something can be scrolled in, by the reference or a pane, is read again with scrollbars.
  const noteScrolls = ({ page }) => {
    for (const row of rows) if (page && scrollsIn(page, row.id) && renderers.some(r => context.wants(r, component, row.id, theme, 'rest'))) out.scrolls.add(row.id);
  };

  const wants = (renderer, { row, state, n }) => context.wants(renderer, component, row.id, theme, `${state}-${n}`);

  for (const pane of ['reference', ...renderers]) {
    const reference = pane === 'reference';
    crops[pane] = new Map();
    if (referenceReason) break;
    let loaded = null, whole = null;
    try {
      loaded = await loadPane(context, await worker.page(), pane, job);
      whole = await loaded.stable(wholeOf(loaded));
      if (loaded.canvas && isOneColour(whole.bare ?? whole)) throw new PaneError('canvas capture is blank');
      for (const row of rows) {
        const box = loaded.rows.find(r => r.id === row.id);
        const image = box && crop(whole, 0, Math.round(box.y), whole.width, Math.min(row.height, whole.height - Math.round(box.y)));
        if (image) crops[pane].set(row.id, { image, height: box.height });
        if (reference) continue;
        const item = records[pane].get(row.id);
        const expected = crops.reference.get(row.id);
        if (!expected) item.result = notMeasured('row missing in reference');
        else if (!image) item.result = notMeasured(`row missing in ${PANE_NAMES[pane]}`);
        else {
          item.result = compareRest(expected.image, image);
          if (item.result.status === 'measured' && Math.abs(box.height - row.height) > 0.5) {
            Object.assign(item.result, { differs: true, height: { expected: row.height, actual: box.height } });
          }
        }
      }
    } catch (error) {
      const reason = reasonOf(error, `${component} ${theme} ${PANE_NAMES[pane]}:`);
      if (reference) referenceReason = `reference: ${reason}`;
      else for (const item of records[pane].values()) item.result = notMeasured(reason);
      shots[pane] = { reason: reference ? referenceReason : reason };
      if (reference) expectedPage = { reason };
      else structure(pane, { reason });
      continue;
    }
    const read = await pageOf(loaded);
    atRest[pane] = { read, whole };
    noteScrolls(read);
    if (reference) [expectedPage, expectedImage] = [read, whole];
    else structure(pane, read, whole);
    if (!states.length) continue;
    try {
      if (reference) {
        targets = targetsOf(component, loaded.rows, await loaded.controls(), states);
      }
      const wanted = target => (reference ? renderers : [pane]).some(renderer => wants(renderer, target));
      shots[pane] = { map: await captureStates(context, loaded, whole, targets, reference, wanted, read) };
      if (states.includes('hover')) {
        const wantedRow = ({ example, n }) => (reference ? renderers : [pane]).some(r => context.wants(r, component, example, theme, `hover-row-${n}`));
        rowShots[pane] = await captureRows(context, loaded, read, rowTargets, reference, wantedRow);
      }
    } catch (error) {
      const reason = reasonOf(error, loaded.where);
      shots[pane] = { reason: reference ? `reference: ${reason}` : reason };
    }
  }

  if (referenceReason) {
    for (const renderer of renderers) {
      for (const item of records[renderer].values()) item.result = notMeasured(referenceReason);
      structure(renderer, {});
      if (states.length) out.states.push({ ...wholePane(job), renderer, state: states.join('+'), n: 0, result: notMeasured(referenceReason) });
    }
    return;
  }

  for (const row of rows) {
    const measured = renderers.filter(r => context.wants(r, component, row.id, theme, 'rest') && records[r].get(row.id).result.status === 'measured');
    if (!pictured(context, measured.map(r => records[r].get(row.id).result))) continue;
    const image = pane => crops[pane]?.get(row.id)?.image;
    out.images.push([component, `${row.id}-${theme}`, PANES.map(image),
      Object.fromEntries(measured.map(r => [r, () => differenceImage('rest', image('reference'), image(r))]))]);
  }
  if (states.length && !shots.reference?.map) {
    for (const renderer of renderers) {
      out.states.push({ ...wholePane(job), renderer, state: states.join('+'), n: 0, result: notMeasured(shots.reference?.reason ?? 'not reached') });
    }
    return;
  }
  if (context.options.structure) {
    for (const target of rowTargets) {
      const { example, n } = target;
      for (const renderer of renderers.filter(r => context.wants(r, component, example, theme, `hover-row-${n}`))) {
        const result = rowHover(target, rowShots.reference?.get(target), shots[renderer]?.reason ? shots[renderer] : rowShots[renderer]?.get(target));
        out.structure.push({ component, example, theme, renderer, state: `hover-row-${n}`, ...result });
      }
    }
  }
  for (const target of targets) {
    const { state, n, row } = target;
    const expected = shots.reference.map.get(target);
    const measured = [], differences = {};
    for (const renderer of renderers.filter(r => wants(r, target))) {
      const own = shots[renderer]?.map?.get(target);
      const reason = expected?.reason ?? shots[renderer]?.reason ?? own?.reason ?? (own ? null : 'not reached');
      const result = reason ? notMeasured(reason) : compareState(state, expected, own);
      if (result.status === 'measured') {
        measured.push(result);
        differences[renderer] = () => differenceImage(state, expected, own);
      }
      out.states.push({ component, example: row.id, theme, renderer, state, n, result });
      const slot = `${state}-${n}`;
      if (reason) {
        if (context.options.structure) out.structure.push({ component, example: row.id, theme, renderer, state: slot, reason });
        continue;
      }
      const sides = [['reference', expected], [renderer, own]];
      // A pane that could not be read says why.
      const held = sides.every(([, shot]) => shot.held.page) && {
        scale: 1, images: sides.map(([, shot]) => shot.held.image), views: sides.map(([, shot]) => shot.held.view),
        rest: { reads: sides.map(([name]) => atRest[name].read), images: sides.map(([name, shot]) => crop(atRest[name].whole, shot.held.view.x, shot.held.view.y, shot.held.view.width, shot.held.view.height)) },
      };
      structureOf(context, out, job, row.id, slot, renderer, expected.held, own.held, null, held || null);
    }
    if (pictured(context, measured)) out.images.push([component, `${row.id}-${theme}-${state}-${n}`, PANES.map(pane => shots[pane]?.map?.get(target)?.state), differences]);
  }
}

/**
 * The examples that scroll, at rest, in a browser that shows its own scrollbars:
 * their bars, and what the bars change of boxes, borders and texts. No pictures.
 */
async function barsJob(context, worker, job, out) {
  const { component, theme, renderers, examples } = job;
  let expected = null;
  for (const pane of ['reference', ...renderers]) {
    let read;
    try {
      const loaded = await loadPane(context, await worker.page(), pane, { ...job, bars: true });
      context.barLoads++;
      read = await pageOf(loaded, null, null, { bars: true });
    } catch (error) { read = { reason: reasonOf(error, `${component} ${theme} ${PANE_NAMES[pane]} scrollbars:`) }; }
    if (pane === 'reference') expected = read;
    else for (const id of examples) if (context.wants(pane, component, id, theme, 'rest')) structureOf(context, out, job, id, 'scrollbars', pane, expected, read);
  }
}

/** The state of a read at this scale: at rest, in the light theme, for ink and edges alone. */
const INK_SCALE = 2;
const INK_STATE = `rest-${INK_SCALE}x`;
/** The state of a read over time, after a click: at rest, in the light theme, without pictures. */
const MOTION = 'motion';
/** The state of the walk with the Tab key: at rest, in the light theme, without pictures. */
const KEYBOARD = 'keyboard';
const VIEWER_KEYBOARD = 'keyboard-viewer';

/** Rows at rest at two device pixels per CSS pixel: one more load of each pane, and no pictures. */
async function inkJob(context, worker, job, out) {
  const { component, theme, renderers, rows } = job;
  let expected = null;
  for (const pane of ['reference', ...renderers]) {
    let read, image = null;
    try {
      const loaded = await loadPane(context, await worker.page(), pane, { ...job, scale: INK_SCALE });
      image = await loaded.stable(wholeOf(loaded));
      if (image.width !== loaded.width * INK_SCALE) throw new PaneError(`capture is not at ${INK_SCALE}x`);
      if (loaded.canvas && isOneColour(image.bare ?? image)) throw new PaneError('canvas capture is blank');
      read = await pageOf(loaded);
    } catch (error) { read = { reason: reasonOf(error, `${component} ${theme} ${PANE_NAMES[pane]} ${INK_SCALE}x:`) }; }
    if (pane === 'reference') expected = { read, image };
    else {
      const ink = { scale: INK_SCALE, images: [expected.image, image], only: true };
      for (const { id } of rows) if (context.wants(pane, component, id, theme, 'rest')) structureOf(context, out, job, id, INK_STATE, pane, expected.read, read, ink);
    }
  }
}

/** Popups and disclosures: whole panes, and a reload after each one. */
async function openJob(context, worker, job, out) {
  const { component, theme, examples } = job;
  const where = `${component} ${theme} open:`;
  const push = (example, renderer, result) => out.states.push({ component, example, theme, renderer, state: 'open', n: 0, result });
  const load = async (pane, window) => loadPane(context, await worker.page(), pane, { ...job, window });
  let targets, loaded;
  try {
    loaded = await load('reference');
    const controls = await loaded.controls();
    targets = [...targetsOf(component, loaded.rows, controls, ['open']), ...ownPopups(component, loaded.rows, controls)].filter(t => examples.includes(t.row.id));
  } catch (error) {
    const reason = reasonOf(error, where);
    for (const renderer of job.renderers) {
      out.states.push({ ...wholePane(job), renderer, state: 'open', n: 0, result: notMeasured(`reference: ${reason}`) });
      structureOf(context, out, job, '*', 'open', renderer, { reason }, {});
    }
    return;
  }
  for (const target of targets) {
    const id = target.row.id;
    const renderers = job.renderers.filter(renderer => context.wants(renderer, component, id, theme, 'open-0'));
    if (!renderers.length) continue;
    // The example's own popup of a right-to-left example has no pixel result.
    const measures = target.state === 'open';
    let reference, popup, height, expectedOpen, expectedChosen = null;
    try {
      if (!loaded) loaded = await load('reference');
      const controls = await loaded.controls();
      const control = findControl(target, loaded, controls);
      if (!control) throw new PaneError('control not found after reload');
      await loaded.page.evaluate(MARK_VISIBLE);
      const rest = await loaded.stable(wholeOf(loaded));
      const before = await pageOf(loaded);
      reference = { rest, state: await openedPane(loaded, component, control, rest) };
      popup = await loaded.page.evaluate(POPUP_BOX);
      height = loaded.height;
      expectedOpen = before.reason ? before : await pageOf(loaded, before.page, { ...control, atPointer: atPointer(component, control) });
    } catch (error) {
      const reason = reasonOf(error, where);
      for (const renderer of renderers) {
        if (measures) push(id, renderer, notMeasured(`reference: ${reason}`));
        structureOf(context, out, job, id, target.state, renderer, { reason }, {});
      }
      loaded = null;
      continue;
    }
    // Nothing opened in the reference: the panes need no run.
    const opened = compareState('open', reference, reference);
    if (opened.status !== 'not-applicable' && isList(id, expectedOpen)) expectedChosen = await chosenOf(loaded, expectedOpen.before);
    loaded = null;
    if (opened.status === 'not-applicable') {
      if (measures) for (const renderer of renderers) push(id, renderer, opened);
      continue;
    }
    const images = { reference: reference.state };
    const measured = [], differences = {};
    for (const renderer of renderers) {
      let result, pane = null, read = null, before = null;
      try {
        pane = await load(renderer, height);
        let control = findControl(target, pane, await pane.controls());
        // Below that window it cannot be pressed: the pane has its own, and the panels are not compared.
        if (control && centre(control).y >= pane.height) {
          pane = await load(renderer);
          control = findControl(target, pane, await pane.controls());
        }
        if (!control) throw new PaneError(`control not found in ${PANE_NAMES[renderer]}`);
        // The browser draws this popup outside the page: no capture can show it.
        if (control.native) throw new PaneError('a native select opens outside the page');
        const fit = image => crop(image, 0, 0, reference.rest.width, reference.rest.height);
        await pane.page.evaluate(MARK_VISIBLE);
        const rest = await pane.stable(wholeOf(pane));
        if (pane.canvas && isOneColour(rest.bare ?? rest)) throw new PaneError('canvas capture is blank');
        before = await pageOf(pane);
        const state = fit(await openedPane(pane, component, control, rest));
        read = before.reason ? before : await pageOf(pane, before.page, { ...control, atPointer: atPointer(component, control) });
        images[renderer] = state;
        const own = { rest: fit(rest), state };
        result = compareState('open', reference, own, popup);
        if (result.status === 'measured') {
          measured.push(result);
          differences[renderer] = () => differenceImage('open', reference, own);
        }
      } catch (error) {
        result = notMeasured(reasonOf(error, where));
      }
      if (measures) push(id, renderer, result);
      // A pane that could not be opened says so in place of its read.
      read ??= { reason: result.reason ?? 'not reached' };
      const shown = images[renderer] && { scale: 1, images: [images.reference, images[renderer]], open: true };
      structureOf(context, out, job, id, target.state, renderer, expectedOpen, read, null, shown);
      if (expectedChosen) structureOf(context, out, job, id, 'chosen', renderer, expectedChosen, read.page ? await chosenOf(pane, before.page) : read);
    }
    if (measures && pictured(context, measured)) out.images.push([component, `${id}-${theme}-open-0`, PANES.map(pane => images[pane]), differences]);
  }
}

function revisionOf(dir) {
  const git = (...args) => execFileSync('git', args, { cwd: dir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  const quietly = run => { try { return run(); } catch { return null; } };
  const root = quietly(() => git('rev-parse', '--show-toplevel'));
  const own = root && relative(root, here);
  const sources = [':/crates', `:/${own}`, ...NOT_BUILT.map(name => `:(exclude,top)${own}/${name}`)];
  const status = quietly(() => git('status', '--porcelain', '--', ...sources));
  // The viewer served is the one build.sh made from these sources.
  const stamp = readBuildStamp(dir);
  const measured = Boolean(stamp?.source?.head) && stamp.bundle?.digest === bundleIdentity(dir).digest;
  const built = measured
    && ['production', 'fixture'].every(part => stamp.source[part].dirtyPaths.every(path => NOT_BUILT.some(name => path === `${own}/${name}`)))
    && quietly(() => git('diff', '--name-only', stamp.source.head, 'HEAD', '--', ...sources)) === '';
  return {
    head: quietly(() => git('rev-parse', 'HEAD')),
    dirty: status === null ? null : status !== '',
    built,
    // What was measured: the commit can have moved on since the build.
    ...(measured && { build: { head: stamp.source.head, dirty: ['production', 'fixture', 'workspace'].some(part => stamp.source[part].dirty !== false) } }),
    mergeBase: quietly(() => git('merge-base', 'HEAD', 'origin/main')),
    // CI checks out a temporary merge commit: keep the two commits it was made of.
    merged: quietly(() => git('log', '-1', '--format=%s').match(/^Merge ([0-9a-f]{40}) into ([0-9a-f]{40})$/)?.slice(1)) ?? null,
  };
}

// A run without the canvas pane still says which adapter it was on.
const ADAPTER = `navigator.gpu?.requestAdapter().then(adapter => {
  if (!adapter?.info) return null;
  const { vendor, architecture, device, description, isFallbackAdapter } = adapter.info;
  return { vendor, architecture, device, description, isFallbackAdapter };
}) ?? null`;

async function adapterOf(context, browser) {
  const session = await openBrowser(browser, Math.max(30000, context.loadTimeout));
  try {
    await session.page.send('Page.navigate', { url: `http://127.0.0.1:${context.port}/viewer-catalogue.json` });
    for (let i = 0; i < 100 && !await session.page.evaluate("location.protocol === 'http:' && document.readyState === 'complete'").catch(() => false); i++) await sleep(50);
    return await session.page.evaluate(ADAPTER);
  } finally { await session.close(); }
}

/** Whether the time budget ended before all was read. */
export const outOfTime = ({ rows, states, structure }) => [...rows.map(r => r.result), ...states.map(r => r.result), ...structure]
  .some(({ reason }) => reason?.endsWith(BUDGET));

/**
 * Runs the comparison and returns the run (also written by the command).
 * `panes.<reference|dom|webgpu>` may override `url(component, theme)` and add a
 * `script` that runs before the page's own. `renderers` and `only` (a Set of
 * `renderer/component/example/theme/rest|state-n` keys) select what is run.
 * `reads` writes what was read of each example to `<outDir>/reads/`.
 * `structure: false` compares pictures alone: nothing is read of the panes, and
 * the jobs that only read (2x ink, motion, keyboard, scrollbars) do not run.
 */
export async function runComparison(input = {}) {
  const options = {
    components: documented, themes: THEMES, states: STATES, width: WIDTH, jobs: 4, budgetMinutes: 0,
    outDir: DEFAULT_OUT, log: console.log, pictures: 'differing', keepImages: null, structure: true, ...input,
  };
  const at = new Date().toISOString();
  // Files edited since the build are not what its stamp describes.
  const stamp = readBuildStamp(here);
  const source = stamp?.bundle?.digest === bundleIdentity(here).digest ? stamp.source?.digest : undefined;
  const id = randomUUID();
  const rows = loadRows(here, options.components);
  if (!rows.length) throw new Error('no rows to compare');
  // Imported here: it starts the server and needs a built viewer.
  const { withPage, evaluate, port } = await import('./measure-input-text.mjs');
  pruneImages(options.outDir, options.keepImages);
  if (options.reads) rmSync(join(options.outDir, 'reads'), { recursive: true, force: true });
  mkdirSync(options.outDir, { recursive: true });
  const revision = revisionOf(here);
  const end = options.budgetMinutes ? Date.now() + options.budgetMinutes * 60000 : Infinity;
  const renderers = options.renderers ?? RENDERERS;
  const context = {
    wants: (renderer, component, example, theme, slot) => renderers.includes(renderer)
      && (!options.only || options.only.has(`${renderer}/${component}/${example}/${theme}/${slot}`)),
    id, options, port, adapter: null, browser: null, rows: [], states: [], structure: [], brokenImages: new Set(), unstable: new Set(),
    pictures: {}, differences: {}, barLoads: 0, reads: [], canvasCalls: [],
    loadTimeout: options.loadTimeout ?? Number(process.env.WEBGPU_SMOKE_REAL_WAIT_MS ?? 30000),
    expired: () => Date.now() > end,
  };

  // The longest single calls while a canvas pane was read, for the log.
  const onCall = ({ component, theme, pane }, seconds) => {
    if (pane !== 'webgpu') return;
    context.canvasCalls.push({ name: `${component} ${theme}`, seconds });
    context.canvasCalls.sort((a, b) => b.seconds - a.seconds).splice(5);
  };

  const jobs = [];
  for (const run of options.states.includes('open') ? [restJob, openJob] : [restJob]) {
    for (const component of options.components) {
      // A component taller than a WebGPU texture is compared in batches of rows, the same in all three panes.
      const batches = batchRows(rows.filter(r => r.component === component));
      for (const theme of options.themes) {
        for (const batch of batches) {
          // Only the renderers and states something is wanted of; the rows of the pane stay the same.
          const slots = run === openJob ? ['open-0'] : ['rest', 'hover-0', 'hover-1', 'hover-row-0', 'hover-row-1', 'focus-0'];
          for (const examples of run === openJob ? sharesOf(batch) : [null]) {
            const want = (renderer, slot) => (examples ?? batch.map(row => row.id)).some(id => context.wants(renderer, component, id, theme, slot));
            const wanted = renderers.filter(renderer => slots.some(slot => want(renderer, slot)));
            const states = options.states.filter(state => slots.some(slot => slot.startsWith(state) && wanted.some(renderer => want(renderer, slot))));
            if (wanted.length) jobs.push({ run, component, theme, rows: batch, split: batches.length > 1, renderers: wanted, states, ...(examples && { examples }) });
          }
        }
      }
    }
  }
  // The ink of texts once more at 2x, in one theme: a pane is half as high there.
  if (options.structure && options.themes.includes('light')) {
    for (const component of options.components) {
      const batches = batchRows(rows.filter(r => r.component === component), MAX_PANE_HEIGHT / INK_SCALE);
      for (const batch of batches) {
        const wanted = renderers.filter(renderer => batch.some(row => context.wants(renderer, component, row.id, 'light', 'rest')));
        if (wanted.length) jobs.push({ run: inkJob, component, theme: 'light', rows: batch, split: batches.length > 1, renderers: wanted, states: [] });
      }
      // The viewer has all examples of a component in one page: one job, also where the panes alone have several.
      const all = rows.filter(r => r.component === component);
      const inViewerOf = renderers.filter(renderer => all.some(row => context.wants(renderer, component, row.id, 'light', 'rest')));
      if (inViewerOf.length) jobs.push({ run: viewerKeyboardJob, component, theme: 'light', rows: all, split: false, renderers: inViewerOf, states: [] });
      for (const batch of batchRows(all)) {
        for (const run of [motionJob, keyboardJob]) {
          for (const examples of run === motionJob ? sharesOf(batch) : [null]) {
            const wanted = renderers.filter(renderer => (examples ?? batch.map(row => row.id)).some(id => context.wants(renderer, component, id, 'light', 'rest')));
            if (wanted.length) jobs.push({ run, component, theme: 'light', rows: batch, split: batches.length > 1, renderers: wanted, states: [], ...(examples && { examples }) });
          }
        }
      }
    }
  }
  // The longest first, so that none is left for one worker at the end.
  const examplesOf = Object.fromEntries(options.components.map(c => [c, rows.filter(r => r.component === c).length]));
  const estimate = job => jobSeconds(job.component, kindOf(job), (job.examples ?? job.rows).length / examplesOf[job.component]);
  const longestFirst = list => list.sort((a, b) => estimate(b) - estimate(a));
  longestFirst(jobs);
  const times = [];
  const remaining = Object.fromEntries(options.components.map(c => [c, jobs.filter(j => j.component === c).length]));
  const report = component => {
    if (--remaining[component]) return;
    const of = renderer => {
      const own = context.rows.filter(r => r.component === component && r.renderer === renderer);
      const states = context.states.filter(r => r.component === component && r.renderer === renderer && r.result.status === 'measured');
      return `${PANE_NAMES[renderer]} ${own.filter(r => r.result.differs).length}/${own.filter(r => r.result.status === 'measured').length} rows, `
        + `${states.filter(r => r.result.differs).length}/${states.length} states differ`;
    };
    options.log(`${component}: ${RENDERERS.map(of).join('; ')}`);
  };

  // Seconds per component, summed over the workers: what `WEIGHTS` estimates.
  const spent = {};
  const joined = shareJoiner();
  // Of those, the walks with the Tab key.
  const walked = {};
  const walkedViewer = {};
  // The examples that scroll, to be read once all panes at rest have said which.
  const scrolling = [];
  const worker = async (queue, browser) => {
    let session = null;
    const own = {
      async page() {
        if (session?.page.dead) { await session.close(); session = null; }
        for (let attempt = 1; !session; attempt++) {
          // A launch can fail once on a busy machine.
          try { session = await openBrowser({ withPage, evaluate }, Math.max(30000, context.loadTimeout), { ...browser, expired: context.expired, onCall }); }
          catch (error) {
            reasonOf(error, 'browser start:');
            if (attempt === 3) throw new PaneError('browser did not start');
          }
        }
        context.browser ??= session.page.product;
        // One browser serves many jobs: what the last one read must not set the deadline of this one.
        session.page.reading = null;
        return session.page;
      },
    };
    try {
      for (let job = queue.shift(); job; job = queue.shift()) {
        let out;
        const began = Date.now();
        for (let attempt = 1; ; attempt++) {
          out = { rows: [], states: [], images: [], structure: [], reads: new Map(), scrolls: new Set() };
          try { await job.run(context, own, job, out); }
          catch (error) {
            // The job itself failed: whatever it did not fill stays "not measured".
            const result = notMeasured(reasonOf(error, `${job.component} ${job.theme}:`));
            const state = job.states.filter(s => (s === 'open') === (job.run === openJob)).join('+');
            const own = job.run === inkJob ? INK_STATE : job.run === motionJob ? MOTION : job.run === keyboardJob ? KEYBOARD : job.run === viewerKeyboardJob ? VIEWER_KEYBOARD : null;
            if (state) for (const renderer of job.renderers) out.states.push({ ...wholePane(job), renderer, state, n: 0, result });
            if (own) for (const renderer of job.renderers) out.structure.push({ ...wholePane(job), renderer, state: own, reason: result.reason });
          }
          // Once more in a new browser when this one stopped.
          const stopped = [...out.rows, ...out.states].some(r => r.result.reason?.endsWith(STOPPED)) || out.structure.some(r => ['scrollbars', INK_STATE, MOTION, KEYBOARD, VIEWER_KEYBOARD].includes(r.state) && r.reason?.endsWith(STOPPED));
          if (attempt === 2 || context.expired() || !stopped) break;
        }
        context.rows.push(...out.rows);
        context.states.push(...joined(out.states, job));
        // With scrollbars, only what the pane at rest did not show is said again.
        const atRest = ({ component, example, theme, renderer }) => context.structure.find(r => r.state === 'rest'
          && r.component === component && r.example === example && r.theme === theme && r.renderer === renderer);
        context.structure.push(...joined(out.structure, job).map(r => (r.state === 'scrollbars' ? beyond(r, atRest(r)) : r)));
        if (out.scrolls.size) scrolling.push({ ...job, run: barsJob, states: [], examples: job.rows.map(row => row.id).filter(id => out.scrolls.has(id)) });
        for (const image of out.images) saveImages(context, image);
        for (const [name, read] of out.reads) {
          const file = join(options.outDir, 'reads', `${name}.json`);
          mkdirSync(dirname(file), { recursive: true });
          writeFileSync(file, `${JSON.stringify(read)}\n`);
        }
        const seconds = (Date.now() - began) / 1000;
        times.push({ name: `${job.component} ${job.theme} ${kindOf(job)}${job.examples && job.run !== barsJob ? ` from ${job.examples[0]}` : ''}`, seconds });
        spent[job.component] = (spent[job.component] ?? 0) + seconds;
        if (job.run === keyboardJob) walked[job.component] = (walked[job.component] ?? 0) + seconds;
        if (job.run === viewerKeyboardJob) walkedViewer[job.component] = seconds;
        if (job.run !== barsJob) report(job.component);
      }
    } finally { await session?.close(); }
  };
  await Promise.all(Array.from({ length: options.jobs }, () => worker(jobs)));
  if (scrolling.length) {
    longestFirst(scrolling);
    const count = scrolling.reduce((n, job) => n + job.examples.length, 0);
    await Promise.all(Array.from({ length: Math.min(options.jobs, scrolling.length) }, () => worker(scrolling, { scrollbars: true })));
    const kinds = [...new Set(context.structure.flatMap(r => r.barKind ?? []))].join(', ') || 'unknown';
    options.log(`scrollbars: ${count} reads of an example that scrolls, ${context.barLoads} page loads, browser bars: ${kinds}`);
  }
  if ((options.renderers || options.only) && !context.adapter) {
    try { context.adapter = await adapterOf(context, { withPage, evaluate }); }
    catch (error) { reasonOf(error, 'adapter:'); }
  }

  const partial = [];
  if (options.components.length !== documented.length || documented.some(c => !options.components.includes(c))) partial.push('components');
  if (options.themes.length !== THEMES.length) partial.push('themes');
  if (options.states.length !== STATES.length) partial.push('states');
  if (outOfTime(context)) partial.push('time budget');
  if (options.panes) partial.push('replaced panes');
  if (options.renderers || options.only) partial.push('selection');
  if (!options.structure) partial.push('structure');

  options.log(`seconds per component: ${options.components.map(c => `${c} ${Math.round(spent[c] ?? 0)}`).join(', ')}`);
  options.log(`longest jobs, seconds: ${times.sort((a, b) => b.seconds - a.seconds).slice(0, 5).map(t => `${t.name} ${Math.round(t.seconds)}`).join(', ')}`);
  if (context.reads.length) options.log(`longest reads over time, seconds: ${context.reads.sort((a, b) => b.seconds - a.seconds).slice(0, 8).map(t => `${t.name} ${Math.round(t.seconds)}`).join(', ')}`);
  if (context.canvasCalls.length) options.log(`longest single canvas calls, seconds: ${context.canvasCalls.map(c => `${c.name} ${c.seconds.toFixed(1)}`).join(', ')}`);
  options.log(`processor: ${cpus()[0]?.model ?? 'unknown'}, ${cpus().length} processors`);
  if (Object.keys(walked).length) options.log(`seconds of those in the walks with the Tab key: ${Object.entries(walked).map(([c, n]) => `${c} ${Math.round(n)}`).join(', ')}`);
  if (Object.keys(walkedViewer).length) options.log(`seconds of those in the walks from pane to pane: ${Object.entries(walkedViewer).map(([c, n]) => `${c} ${Math.round(n)}`).join(', ')}`);
  if (context.brokenImages.size) options.log(`images that did not load: ${[...context.brokenImages].sort().join(', ')}`);
  if (context.unstable.size) options.log(`frames that never held still: ${[...context.unstable].sort().join(', ')}`);
  return {
    schema: 'mikui-viewer-comparison/1', id, revision, browser: context.browser, adapter: context.adapter,
    platform: process.platform, date: new Date().toISOString().slice(0, 10), width: options.width, thresholds: THRESHOLDS,
    at, source, partial, themes: options.themes, stateKinds: options.states, pictures: context.pictures, differences: context.differences,
    registered: Object.fromEntries(options.components.map(c => [c, rows.filter(r => r.component === c).map(r => r.id)])),
    rows: context.rows.sort(order), states: context.states.sort(order), structure: context.structure.sort(order),
    unstable: [...context.unstable].sort(), brokenImages: [...context.brokenImages].sort(),
  };
}

const readRecords = () => {
  const file = join(here, RECORDS[0]);
  return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : { runs: {} };
};

/** Writes the run under its run key, and regenerates the markdown from all of them. */
export function recordRun(run, dir = here) {
  const refusal = recordRefusal(run);
  if (refusal) throw new Error(`not recorded: ${refusal}`);
  const file = join(dir, RECORDS[0]);
  const records = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : { runs: {} };
  records.runs[runKey(run)] = record(run);
  writeFileSync(file, `${JSON.stringify(records, null, 1)}\n`);
  writeFileSync(join(dir, RECORDS[1]), renderRecords(records));
}

// ---- the local results, which the viewer reads ----

const INDEX = 'index.json';
const exampleDir = (dir, key) => join(dir, 'examples', ...key.split('/'));

/** `{ runs: { full, "<component>/<id>" } }`; a damaged file counts as empty. */
export function readIndex(dir) {
  try {
    const { runs } = JSON.parse(readFileSync(join(dir, INDEX), 'utf8'));
    if (runs && typeof runs === 'object' && !Array.isArray(runs)) return { runs };
  } catch { /* Missing or damaged: replaced. */ }
  return { runs: {} };
}

function writeIndex(dir, index) {
  mkdirSync(dir, { recursive: true });
  const file = join(dir, INDEX);
  writeFileSync(`${file}.tmp`, `${JSON.stringify(index)}\n`);
  renameSync(`${file}.tmp`, file);
}

/** Each run has its own folder of pictures; only that of `keep` stays. */
function pruneImages(dir, keep) {
  const images = join(dir, 'images');
  if (!existsSync(images)) return;
  for (const name of readdirSync(images)) if (name !== keep) rmSync(join(images, name), { recursive: true, force: true });
}

/** The results about `example` alone, of a run that had the other rows in its panes. */
export function narrowRun(run, example) {
  const [component, id] = example.split('/');
  const own = list => list
    .filter(r => r.component === component && (r.example === id || (r.example === '*' && (!r.examples || r.examples.includes(id)))))
    .map(r => (r.example === '*' ? { ...r, examples: [id] } : r));
  return { ...run, registered: { [component]: [id] }, rows: own(run.rows), states: own(run.states), structure: own(run.structure ?? []) };
}

/**
 * Lists a run in `<dir>/index.json`. A run that the viewer cannot show changes
 * nothing there, so the earlier result stays. Returns why not, or null.
 */
export function writeLocal(dir, run, example = null) {
  const key = example ?? 'full';
  // A run of some components or of one example is still complete for those.
  const lacking = run.partial.filter(part => part !== 'components' && !(example && part === 'selection'));
  if (run.width !== WIDTH) lacking.push('width');
  const kept = example ? narrowRun(run, example) : run;
  if (![...kept.rows, ...kept.states].some(r => r.result.status === 'measured')) lacking.push('nothing was measured');
  if (lacking.length) return lacking.join(', ');
  const index = readIndex(dir);
  const { id, at, pictures, differences } = run;
  const own = object => Object.fromEntries(Object.entries(object).filter(([name]) => !example || name.startsWith(`${example}-`)));
  index.runs[key] = { ...record(kept), id, at, pictures: own(pictures), differences: own(differences), ...(example && { example }) };
  const replaced = example ? [] : Object.keys(index.runs).filter(name => {
    const [component, row] = name.split('/');
    return /^[a-z0-9-]+\/[a-z0-9-]+$/.test(name) && run.registered[component]?.includes(row) && !(index.runs[name]?.at >= at);
  });
  for (const name of replaced) delete index.runs[name];
  writeIndex(dir, index);
  for (const name of replaced) rmSync(exampleDir(dir, name), { recursive: true, force: true });
  pruneImages(example ? exampleDir(dir, example) : dir, id);
  return null;
}

/** `--example`: the pane, its batches and the sampling are those of a full run. */
export function exampleOptions(example, options) {
  const rows = loadRows(here);
  if (!rows.some(row => `${row.component}/${row.id}` === example)) {
    const near = rows.filter(row => row.component === example.split('/')[0]).map(row => row.id);
    throw new Error(`--example: no registered example "${example}"; ${near.length ? `rows of that component: ${near.join(', ')}` : 'give <component>/<id>'}`);
  }
  const [component] = example.split('/');
  const only = new Set(RENDERERS.flatMap(renderer => THEMES.flatMap(theme => ['rest', 'hover-0', 'hover-1', 'hover-row-0', 'hover-row-1', 'focus-0', 'open-0']
    .map(slot => `${renderer}/${example}/${theme}/${slot}`))));
  return { ...options, components: [component], only, pictures: 'measured', outDir: exampleDir(options.outDir, example), log: () => {} };
}

const verdict = (run, example) => {
  const [component, id] = example.split('/');
  const entry = record(narrowRun(run, example));
  const sides = RENDERERS.map(renderer => ({ name: PANE_NAMES[renderer], ...statusOf(entry, renderer, component, id) }));
  return [sides.map(side => `${side.name}: ${statusWords(side)}`).join('; '), ...sides.filter(side => side.reason).map(side => `  ${side.name}: ${side.reason}`)].join('\n');
};

// ---- parts ----

/** `--join`: the parts that are in `folders`, as one run written to `outDir`. */
export function joinFolders(folders, outDir, { components = documented } = {}) {
  const parts = folders.map(folder => {
    const file = join(folder, 'result.json');
    if (!existsSync(file)) throw new Error(`${folder} has no result.json: that part produced no result`);
    return JSON.parse(readFileSync(file, 'utf8'));
  });
  const run = joinRuns(parts, { components, documented });
  if (folders.includes(outDir)) throw new Error('--out cannot be the folder of a part');
  // Each part has its own folder of pictures; the names in them are unique.
  pruneImages(outDir, readIndex(outDir).runs.full?.id);
  mkdirSync(outDir, { recursive: true });
  folders.forEach((folder, i) => {
    const images = join(folder, 'images', parts[i].id);
    if (existsSync(images)) cpSync(images, join(outDir, 'images', run.id), { recursive: true });
  });
  return run;
}

/** Writes `result.json`, `table.md` and the local index, and prints the table. */
function writeRun(run, outDir) {
  const key = runKey(run);
  // No change against the record for a renderer that did not run. The run says
  // so itself, so that joined parts of one renderer are covered too.
  const table = renderTable(run, key && !run.partial.includes('selection') ? readRecords().runs[key] ?? null : null) + structureSection(run.structure);
  writeFileSync(join(outDir, 'result.json'), `${JSON.stringify(run)}\n`);
  writeFileSync(join(outDir, 'table.md'), table);
  console.log(`\n${table}`);
  return () => {
    const unshown = writeLocal(outDir, run);
    if (unshown) console.log(`the viewer does not show this run (${unshown})`);
    if (![...run.rows, ...run.states].some(r => r.result.status === 'measured')) throw new Error('nothing was measured');
  };
}

function arguments_(argv) {
  const { values, positionals } = parseArgs({
    args: argv,
    allowPositionals: true,
    options: Object.fromEntries(['components', 'themes', 'states', 'renderers', 'width', 'jobs', 'budget-minutes', 'out', 'from', 'example', 'pictures', 'part'].map(name => [name, { type: 'string' }])
      .concat([['record', { type: 'boolean' }], ['reads', { type: 'boolean' }], ['join', { type: 'string', multiple: true }]])),
  });
  if (positionals.length && !values.join) throw new Error(`unexpected argument ${positionals[0]}`);
  if (values.join) {
    const clash = Object.keys(values).filter(name => !['join', 'out', 'record'].includes(name));
    if (clash.length) throw new Error(`--join cannot be combined with ${clash.map(name => `--${name}`).join(', ')}`);
  }
  let part;
  if (values.part !== undefined) {
    const clash = ['components', 'example', 'from', 'record'].filter(name => values[name] !== undefined);
    if (clash.length) throw new Error(`--part cannot be combined with ${clash.map(name => `--${name}`).join(', ')}`);
    const match = /^([1-9]\d*)\/([1-9]\d*)$/.exec(values.part);
    part = match && { index: Number(match[1]), of: Number(match[2]) };
    if (!part || part.index > part.of || part.of > documented.length) throw new Error('--part needs i/N with 1 <= i <= N');
  }
  if (values.example !== undefined) {
    const clash = ['components', 'themes', 'states', 'renderers', 'width', 'record', 'from', 'pictures'].filter(name => values[name] !== undefined);
    if (clash.length) throw new Error(`--example cannot be combined with ${clash.map(name => `--${name}`).join(', ')}`);
  }
  const list = (name, known, fallback) => {
    if (values[name] === undefined) return fallback;
    const items = [...new Set(values[name].split(',').filter(Boolean))];
    const unknown = items.filter(item => !known.includes(item));
    if (unknown.length || !items.length) throw new Error(`--${name}: unknown value ${unknown.join(', ') || '(empty)'}`);
    return items;
  };
  const number = (name, fallback) => {
    if (values[name] === undefined) return fallback;
    const n = Number(values[name]);
    if (!(n > 0)) throw new Error(`--${name} needs a positive number`);
    return n;
  };
  return {
    record: values.record, from: values.from, example: values.example, part,
    folders: values.join && [...values.join, ...positionals],
    options: {
      components: part ? partComponents(documented, part.index, part.of) : list('components', documented, documented),
      themes: list('themes', THEMES, THEMES),
      states: values.states === 'none' ? [] : list('states', STATES, STATES),
      renderers: list('renderers', RENDERERS, undefined),
      width: Math.round(number('width', WIDTH)),
      jobs: Math.round(number('jobs', 4)),
      budgetMinutes: number('budget-minutes', 0),
      outDir: resolve(values.out ?? (part ? `${DEFAULT_OUT}-part-${part.index}` : DEFAULT_OUT)),
      pictures: list('pictures', ['measured', 'differing'], ['measured'])[0],
      reads: values.reads,
    },
  };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const { record: keep, from, example, part, folders, options } = arguments_(process.argv.slice(2));
    if (folders) {
      const run = joinFolders(folders.map(folder => resolve(folder)), options.outDir);
      writeRun(run, options.outDir)();
      if (run.partial.length) console.log(`${process.env.GITHUB_ACTIONS === 'true' ? '::warning::' : ''}not one complete run: ${run.partial.join(', ')}`);
      if (keep) recordRun(run);
    } else if (example !== undefined) {
      const selected = exampleOptions(example, options);
      const run = await runComparison({ ...selected, keepImages: readIndex(options.outDir).runs[example]?.id });
      (await import('./measure-input-text.mjs')).closeServer();
      const kept = narrowRun(run, example);
      writeFileSync(join(selected.outDir, 'result.json'), `${JSON.stringify(kept)}\n`);
      const unshown = writeLocal(options.outDir, run, example);
      console.log(`${example}: ${verdict(run, example)}`);
      const read = options.outDir === DEFAULT_OUT ? 'reload the viewer to see it' : 'the viewer reads only dist/viewer-comparison';
      console.log(unshown ? `the viewer does not show this run (${unshown})` : read);
      if (![...kept.rows, ...kept.states].some(r => r.result.status === 'measured')) throw new Error('nothing was measured');
    } else if (from) {
      if (!keep) throw new Error('--from needs --record');
      recordRun(JSON.parse(readFileSync(from, 'utf8')));
      console.log(`recorded in ${RECORDS.join(' and ')}`);
    } else {
      const started = Date.now();
      const run = await runComparison({ ...options, keepImages: readIndex(options.outDir).runs.full?.id });
      (await import('./measure-input-text.mjs')).closeServer();
      if (part) run.part = part;
      const finish = writeRun(run, options.outDir);
      console.log(`took ${Math.round((Date.now() - started) / 1000)} s; written to ${relative(process.cwd(), options.outDir) || '.'}`);
      finish();
      if (keep) recordRun(run);
    }
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
