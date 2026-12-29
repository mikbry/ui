// Check the focus ring of the first focusable control of each case against the
// reference, in this run, light and dark:
// - DOM: the resolved ring shadow, the colour of the control's 1px line and any
//   visible outline. Sizes, radii and a field's own drop shadow are not held.
// - WebGPU: pixels in the middle of the control's top edge: 2px outside (the
//   ring), on the line, and 5px outside (the page). The canvas is read back from
//   its own texture, which also works on a software adapter.
// Run `./build.sh` first.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_BACKDROP, trackMessagePaint} from './canvas-paint.mjs';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const pages = {reference: 'viewer-reference/index.html', dom: 'mikui.html', canvas: 'webgpu.html'};
const themes = ['light', 'dark'];
const domOnly = ['reference', 'dom'];
const cases = [
  ['button', 'outline'], ['button', 'ghost'], ['button', 'destructive'], ['accordion', 'demo'],
  ['checkbox', 'basic'], ['card', 'spacing'], ['item', 'link'], ['item', 'image'], ['pagination', 'demo'],
  ['radio-group', 'demo'], ['combobox', 'demo'], ['breadcrumb', 'demo'],
  // The scroller is focusable through its overflow alone, so it is named.
  ['scroll-area', 'demo', {panes: domOnly, reference: '[data-slot=scroll-area-viewport]', dom: '.scroll-area-viewport'}],
  ['sheet', 'demo', {panes: domOnly}], ['spinner', 'empty'], ['input-group', 'demo'],
].map(([component, row, options]) => ({component, row, id: `${component}/${row}`, panes: Object.keys(pages), ...options}));

// Differences that are known, as `pane theme case aspect` to the reason. An
// entry that no longer applies fails the check.
const EXCEPTIONS = {};

// Channel levels out of 255: of a computed colour, and of a canvas pixel.
const COLOUR_TOLERANCE = 3;
const PIXEL_TOLERANCE = 6;
// `inner` is read for the mix in `lineOf` only, and is not compared.
const OFFSETS = {ring: -2, line: 0, page: -5, inner: 2};
const viewport = {width: 900, height: 900, deviceScaleFactor: 1, mobile: false};
const still = {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]};

async function until(read, label) {
  // Lavapipe is slow on a shared runner.
  const deadline = Date.now() + 60000;
  do {
    const value = await read();
    if (value) return value;
    await delay(50);
  } while (Date.now() < deadline);
  assert.fail(`timed out: ${label}`);
}

// Runs in the DOM panes: focuses the control and returns what rings it.
async function focusRing(row, selector) {
  const still = document.createElement('style');
  still.textContent = '*,*::before,*::after{transition:none!important;animation:none!important;caret-color:transparent!important}';
  document.head.append(still);
  const host = document.querySelector(`[data-example="${row}"], .sample-id-${row}, .button-sample-${row}`);
  const control = [...host?.querySelectorAll(selector ?? 'button,a[href],input:not([type=hidden]),select,textarea,[tabindex]') ?? []]
    .find(element => (selector || element.tabIndex >= 0) && !element.matches(':disabled,[aria-disabled=true]')
      && element.getBoundingClientRect().width > 4 && element.checkVisibility({visibilityProperty: true}));
  if (!control) return null;
  control.scrollIntoView({block: 'center', inline: 'nearest'});
  control.focus({focusVisible: true, preventScroll: true});
  if (document.activeElement !== control) return null;
  await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
  const context = Object.assign(document.createElement('canvas'), {width: 1, height: 1})
    .getContext('2d', {willReadFrequently: true});
  // A colour over white and over black, which also tells a transparent one.
  const colour = value => {
    const seen = ['#fff', '#000'].flatMap(under => {
      for (const fill of [under, value]) {
        context.fillStyle = fill;
        context.fillRect(0, 0, 1, 1);
      }
      return [...context.getImageData(0, 0, 1, 1).data].slice(0, 3);
    });
    return seen.slice(0, 3).every((channel, i) => channel - seen[i + 3] >= 254) ? null : seen;
  };
  const read = element => {
    const style = getComputedStyle(element);
    const shadows = style.boxShadow.split(/,(?![^(]*\))/).flatMap(part => {
      const found = /(?:rgba?|oklab|oklch|color)\([^)]*\)/.exec(part)?.[0];
      const [x, y, blur, spread] = part.replace(found, '').match(/-?[\d.]+px/g)?.map(parseFloat) ?? [];
      const seen = found && !x && !y && !blur && spread > 0 && colour(found);
      return seen ? [{inset: part.includes('inset'), spread, colour: seen}] : [];
    });
    const outline = style.outlineStyle !== 'none' && (style.outlineStyle === 'auto' || parseFloat(style.outlineWidth))
      && colour(style.outlineColor);
    return {
      ring: shadows.filter(s => !s.inset).map(({spread, colour}) => ({spread, colour})),
      outline: outline ? {style: style.outlineStyle, colour: outline} : null,
      line: parseFloat(style.borderTopWidth) ? colour(style.borderTopColor)
        : shadows.find(s => s.inset && s.spread === 1)?.colour ?? null,
    };
  };
  // The ring may be on the control, on a part of it or on a field around it.
  const around = [control, ...control.children];
  for (let e = control.parentElement; e && e !== host && around.length < control.children.length + 4; e = e.parentElement) around.push(e);
  const bearer = around.find(e => {
    const found = read(e);
    return found.ring.length || found.outline;
  }) ?? control;
  const box = bearer.getBoundingClientRect();
  return {...read(bearer), box: [box.x, box.y, box.width, box.height]};
}

// The pixels at the three offsets from the top edge of `box`, in its middle.
const sample = box => ({x: Math.floor(box[0] + box[2] / 2) - 2, y: Math.round(box[1]) - 5, width: 5, height: 8});
const rowsOf = (data, width) => Object.fromEntries(Object.entries(OFFSETS).map(([name, offset]) => {
  const row = offset - OFFSETS.page;
  // The middle column: further out a circle already curves away.
  const at = (row * width + (width >> 1)) * 4;
  return [name, data.slice(at, at + 3)];
}));

async function referencePixels(cdp, box) {
  const clip = sample(box);
  const scroll = await evaluate(cdp, '[scrollX, scrollY]');
  const {data} = await cdp.send('Page.captureScreenshot', {format: 'png',
    clip: {...clip, x: clip.x + scroll[0], y: clip.y + scroll[1], scale: 1}});
  const pixels = await evaluate(cdp, `(async () => {
    const image = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
    const context = new OffscreenCanvas(image.width, image.height).getContext('2d');
    context.drawImage(image, 0, 0);
    return [...context.getImageData(0, 0, image.width, image.height).data];
  })()`, {awaitPromise: true});
  return rowsOf(pixels, clip.width);
}

const canvasCall = body => `import('./pkg-canvas/shadcn_parity.js').then(api => {
  const at = document.querySelector('canvas').getBoundingClientRect();
  ${body}
})`;

// Tabs into the case's row, and reads the pixels around the box that is closest
// in size to the reference's ringed element.
async function canvasPixels(cdp, {row}, size) {
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const frames = () => read('new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))');
  let previous;
  await until(async () => {
    const now = await read(canvasCall('return api.debug_example_rows() + JSON.parse(api.debug_example_controls()).length;'));
    const same = now === previous && !now.startsWith('[]');
    previous = now;
    if (!same) await delay(100);
    return same;
  }, `${row} canvas layout`);
  await read("document.querySelector('canvas').focus({preventScroll: true})");
  let found = null;
  for (let tabs = 0; tabs < 40 && !found; tabs++) {
    // Focusing the canvas can already focus its first field.
    for (const type of tabs ? ['keyDown', 'keyUp'] : []) {
      await cdp.send('Input.dispatchKeyEvent', {type, key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9});
    }
    await frames();
    found = await read(canvasCall(`
      const controls = JSON.parse(api.debug_example_controls());
      // A text field is focused without being a control of its own.
      const field = controls.find(c => c.focused);
      const centre = field ? [field.x + field.width / 2, field.y + field.height / 2] : api.debug_focused_control_center();
      const own = JSON.parse(api.debug_example_rows()).find(r => r.id === ${JSON.stringify(row)});
      const inside = ([x, y, w, h], [px, py]) => px >= x && px <= x + w && py >= y && py <= y + h;
      if (!own || !centre.length || !inside([own.x, own.y, own.width, own.height], centre)) return null;
      // Containers are in the example's boxes; a button row has only controls.
      const boxes = controls.map(c => [c.x, c.y, c.width, c.height]);
      const walk = node => { if (node.box) boxes.push(node.box); node.children.forEach(walk); };
      JSON.parse(api.debug_example_boxes()).forEach(e => walk(e.example));
      const holding = boxes.filter(box => inside(box, centre)).sort((a, b) => a[2] * a[3] - b[2] * b[3]);
      // A part of the focused control can carry the ring, as a radio's circle
      // does: it stands on the control's own line.
      const parts = boxes.filter(box => Math.abs(box[1] + box[3] / 2 - centre[1]) <= 2
        && inside([own.x, own.y, own.width, own.height], [box[0], box[1]]));
      const off = box => Math.abs(box[2] - ${size[0]}) + Math.abs(box[3] - ${size[1]});
      const best = [...holding, ...parts].sort((a, b) => off(a) - off(b))[0];
      return best && [best[0] + at.x, best[1] + at.y, best[2], best[3]];`));
  }
  if (!found) return null;
  const {x, y, width, height} = sample(found);
  const paint = `readMessagePaint(${x}, ${y}, ${width}, ${height}).then(image => [...image.data])`;
  let last;
  const pixels = await until(async () => {
    await frames();
    // A software adapter can take longer than one read waits for.
    const now = await read(paint).catch(error => {
      if (!/Timed out reading the canvas texture/.test(error.message)) throw error;
    });
    if (!now) return null;
    const same = JSON.stringify(now) === last;
    last = JSON.stringify(now);
    if (!same) await delay(80);
    return same && now;
  }, `${row} canvas paint`);
  return {...rowsOf(pixels, width), top: found[1]};
}

// One browser for a pane in a theme, over the cases `mine`. `reference` holds a
// promise for each case's reference, which the canvas waits for.
async function collect(pane, theme, mine, reference) {
  const found = {};
  const url = component => `${origin}/${pages[pane]}?component=${component}&theme=${theme}`
    + (pane === 'canvas' ? '&canvasRenderMode=readable' : '');
  await withPage(url(mine[0].component), async cdp => {
    await cdp.send('Page.enable');
    await cdp.send('Emulation.setFocusEmulationEnabled', {enabled: true});
    await cdp.send('Emulation.setDeviceMetricsOverride', viewport);
    await cdp.send('Emulation.setEmulatedMedia', still);
    if (pane === 'canvas') {
      for (const source of [CANVAS_BACKDROP, `if (globalThis.GPUDevice) (${trackMessagePaint})()`]) {
        await cdp.send('Page.addScriptToEvaluateOnNewDocument', {source});
      }
    }
    for (const item of mine) {
      // The canvas is measured where the reference's ring is.
      const size = pane === 'canvas' ? (await reference[item.id].promise)?.box.slice(2) : null;
      const previous = await evaluate(cdp, 'performance.timeOrigin');
      await cdp.send('Page.navigate', {url: url(item.component)});
      await waitForPaneReload(cdp, previous);
      if (pane === 'canvas') {
        found[item.id] = size && await canvasPixels(cdp, item, size);
        continue;
      }
      await evaluate(cdp, 'document.fonts.ready.then(() => true)', {awaitPromise: true});
      const ring = await evaluate(cdp, `(${focusRing})(${JSON.stringify(item.row)}, ${JSON.stringify(item[pane] ?? null)})`,
        {awaitPromise: true});
      found[item.id] = ring && pane === 'reference' && item.panes.includes('canvas')
        ? {...ring, pixels: await referencePixels(cdp, ring.box)} : ring;
      if (pane === 'reference') reference[item.id].resolve(found[item.id]);
    }
  });
  return found;
}

const close = (a, b, tolerance) => a === b || !!a && !!b && a.every((v, i) => Math.abs(v - b[i]) <= tolerance);
// A computed colour is stored over white and over black.
const shown = value => value ? `rgb ${value.slice(0, 3)} on white, ${value.slice(3)} on black` : 'none';
const ringText = ring => ring.map(r => `${r.spread}px ${shown(r.colour)}`).join(' + ') || 'none';
const outlineText = outline => outline ? `${outline.style} ${shown(outline.colour)}` : 'none';

// The browser moves a line to whole pixels. The canvas paints it where the
// layout puts it, so at a fractional position it covers a part of its row and
// the ring or the inside shows through the rest, mixed in linear light.
const toLinear = v => (v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
const toLevel = v => Math.round(255 * (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055));
function lineOf(expected, got) {
  const off = got.top - Math.round(got.top);
  const beside = off < 0 ? got.inner : expected.ring;
  return expected.line.map((v, i) => toLevel(toLinear(v) * (1 - Math.abs(off)) + toLinear(beside[i]) * Math.abs(off)));
}

function differences(pane, expected, got) {
  if (pane === 'canvas') {
    const wanted = {...expected.pixels, line: lineOf(expected.pixels, got)};
    return ['ring', 'line', 'page'].filter(name => !close(wanted[name], got[name], PIXEL_TOLERANCE))
      .map(name => [name, `${got[name]}, expected ${wanted[name]}, reference ${expected.pixels[name]}`]);
  }
  const found = [];
  if (expected.ring.length !== got.ring.length || expected.ring.some((r, i) => r.spread !== got.ring[i].spread
    || !close(r.colour, got.ring[i].colour, COLOUR_TOLERANCE))) {
    found.push(['ring', `${ringText(got.ring)}, reference ${ringText(expected.ring)}`]);
  }
  if (expected.outline?.style !== got.outline?.style
    || !close(expected.outline?.colour ?? null, got.outline?.colour ?? null, COLOUR_TOLERANCE)) {
    found.push(['outline', `${outlineText(got.outline)}, reference ${outlineText(expected.outline)}`]);
  }
  // Without a ring the reference has no line to compare.
  if (expected.ring.length && expected.line && !close(expected.line, got.line, COLOUR_TOLERANCE)) {
    found.push(['line', `${shown(got.line)}, reference ${shown(expected.line)}`]);
  }
  return found;
}

const failures = [];
try {
  await Promise.all(themes.map(async theme => {
    const reference = Object.fromEntries(cases.map(c => [c.id, Promise.withResolvers()]));
    const of = pane => cases.filter(c => c.panes.includes(pane));
    // One browser draws the canvas of a theme: on a software adapter more of
    // them only slow each other down.
    const [expected, dom, canvas] = await Promise.all([
      collect('reference', theme, of('reference'), reference),
      collect('dom', theme, of('dom')),
      collect('canvas', theme, of('canvas'), reference),
    ]);
    for (const item of cases) {
      const ringed = expected[item.id];
      // A reference that shows nothing would pass any pane that shows nothing.
      if (!ringed || !ringed.ring.length && !ringed.outline) {
        failures.push(['reference', 'control', `${theme} ${item.id}: no focused control with a ring`]);
        continue;
      }
      for (const [pane, got] of Object.entries({dom, canvas})) {
        if (!item.panes.includes(pane)) continue;
        if (!got[item.id]) failures.push([pane, 'control', `${theme} ${item.id}: the control was not found or not focused`]);
        else for (const [aspect, text] of differences(pane, ringed, got[item.id])) failures.push([pane, aspect, `${theme} ${item.id}: ${text}`]);
      }
    }
  }));
  const unused = new Set(Object.keys(EXCEPTIONS));
  const open = failures.filter(([pane, aspect, text]) => {
    const key = `${pane} ${text.slice(0, text.indexOf(':'))} ${aspect}`;
    unused.delete(key);
    return !(key in EXCEPTIONS);
  });
  for (const key of unused) open.push(['exception', 'stale', `${key} no longer differs: ${EXCEPTIONS[key]}`]);
  const causes = Object.entries(Object.groupBy(open, ([pane, aspect]) => `${pane} ${aspect}`))
    .map(([cause, list]) => `${cause} (${list.length})\n  ${list.map(([, , text]) => text).sort().join('\n  ')}`);
  assert.equal(open.length, 0, `${open.length} failure(s):\n${causes.sort().join('\n')}`);
  console.log('Verified the focus ring');
} finally {
  closeServer();
}
