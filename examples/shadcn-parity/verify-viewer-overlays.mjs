// Row titles and "Code" buttons must never be drawn over the panes' overlays.
// Runs where WebGPU works. VIEWER_OUT retains screenshots and
// VIEWER_KEEP_GOING=1 reports every failure before exiting.
// Component ids as arguments limit the run to those components.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';
import { decodePixels } from './matrix-metrics.mjs';
import { hideCaretForCapture } from './parity-targets.mjs';

const output = process.env.VIEWER_OUT;
const keepGoing = process.env.VIEWER_KEEP_GOING === '1';
const panes = ['Mik/ui DOM', 'shadcn/ui', 'Mik/ui WebGPU'];
const cases = {
  dialog: { modal: true, panel: 'dialog[open], [data-slot=dialog-content]' },
  'alert-dialog': { modal: true, panel: '[data-slot=alert-dialog-content]' },
  drawer: { modal: true, panel: '[data-slot=drawer-popup], [data-slot=dialog-content], dialog[data-mikui-floating-view]' },
  popover: { panel: '[data-slot=popover-content]' },
  'dropdown-menu': { panel: '[role=menu]' },
  combobox: { panel: '[data-slot=combobox-content], [role=listbox]', trigger: 'input[role=combobox]' },
  // The canvas pane's calendar is a DOM element too.
  'date-picker': { panel: '.date-picker-popup, [data-slot=popover-content]', domOnCanvas: true },
};
const failures = [];

function check(condition, message) {
  if (condition) return;
  if (!keepGoing) assert.fail(message);
  failures.push(message);
  console.log('  FAIL ' + message);
}

async function until(probe, message, timeout = 5000) {
  const deadline = Date.now() + timeout;
  let value;
  do {
    value = await probe();
    if (value) return value;
    await delay(50);
  } while (Date.now() < deadline);
  assert.fail(message);
}

const frameRects = cdp => evaluate(cdp, `[...document.querySelectorAll('iframe')].map(f => f.getBoundingClientRect().toJSON())`);
const inPane = (cdp, pane, body) => evaluate(cdp,
  `(doc => { ${body} })(document.querySelectorAll('iframe')[${pane}].contentDocument)`);

async function screenshot(cdp, name) {
  await evaluate(cdp, 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))', { awaitPromise: true });
  const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
  const bytes = Buffer.from(data, 'base64');
  if (output && name) await writeFile(join(output, name + '.png'), bytes);
  return decodePixels(bytes);
}

async function withoutLayer(cdp, name) {
  const set = value => evaluate(cdp, `document.querySelector('.row-headings').style.visibility = '${value}'`);
  await set('hidden');
  try { return await screenshot(cdp, name); } finally { await set(''); }
}

// Whole pixels of a pane, inset so that neighbours cannot leak in.
const crop = r => ({ x0: Math.ceil(r.x) + 1, x1: Math.floor(r.right) - 1, y0: Math.ceil(r.y), y1: Math.floor(r.bottom) });
const distance = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
// Captures of an unchanged page can differ by a few levels at antialiased edges
// (16 seen); a divider on white is 45 away.
const NOISE = 24;
function changes(a, b, rect) {
  const { x0, x1, y0, y1 } = crop(rect);
  let count = 0, left = x1, right = x0, top = y1, bottom = y0;
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) {
    if (distance(a.at(x, y), b.at(x, y)) <= NOISE) continue;
    count++;
    left = Math.min(left, x); right = Math.max(right, x + 1);
    top = Math.min(top, y); bottom = Math.max(bottom, y + 1);
  }
  return { count, area: Math.max(0, right - left) * Math.max(0, bottom - top) };
}

function singleColour(image, rect) {
  const { x0, x1, y0, y1 } = crop(rect);
  const first = image.at(x0, y0);
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) if (distance(image.at(x, y), first)) return false;
  return true;
}

// Content-free columns: near both edges and in the centre of a pane.
function columns(rect) {
  const starts = [rect.x + 12, rect.x + rect.width / 2 - 4, rect.right - 20];
  return starts.map(start => Array.from({ length: 8 }, (_, i) => Math.round(start) + i));
}

// The y of a 1px line across every column run, within 1px of the boundary.
function findLine(image, rect, boundary) {
  return [0, -1, 1].map(offset => Math.round(boundary) + offset).find(y => columns(rect).every(run => run.every(x => {
    const pixel = image.at(x, y);
    return distance(pixel, image.at(x, y - 2)) >= 8 && distance(pixel, image.at(x, y + 2)) >= 8 &&
      distance(pixel, image.at(run[0], y)) < 3;
  })));
}

async function press(cdp, point) {
  await move(cdp, point);
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
  }
}
const move = (cdp, point) => cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
const park = cdp => move(cdp, { x: 1, y: 1 });
async function key(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key, code: key, windowsVirtualKeyCode, text: key === 'Enter' && type === 'keyDown' ? '\r' : undefined,
    });
  }
}

// Frame-relative box of the shown panel, plus whether it still moves; null once
// the panel and any reference backdrop are gone.
const panelState = (cdp, pane, selector) => inPane(cdp, pane, `
  const shown = el => el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden' && !el.closest('[hidden]');
  const panel = [...doc.querySelectorAll(${JSON.stringify(selector)})].find(shown);
  const overlay = [...doc.querySelectorAll('[data-slot$="-overlay"]')].some(shown);
  if (!panel) return overlay ? { overlay } : null;
  const moving = !!panel.closest('[data-starting-style], [data-ending-style]') ||
    // Scroll-driven animations always report "running".
    doc.getAnimations().some(a => a.playState === 'running' && a.timeline instanceof doc.defaultView.DocumentTimeline);
  return { box: panel.getBoundingClientRect().toJSON(), moving };`);

// Retried while the pane still settles; a layer always differs. Nothing in a
// pane may blink: captures can stay in step with it through every attempt.
async function samePair(cdp, rect, take) {
  for (let attempt = 0; attempt < 8; attempt++) {
    const [a, b] = await take();
    if (!changes(a, b, rect).count) return b;
    await delay(130);
  }
  return null;
}

async function verifyClosed(cdp, id, rows, gpuPixels) {
  const found = await evaluate(cdp, `[...document.querySelectorAll('.row-headings h4[data-example]')].map(title => {
    const codes = [...document.querySelectorAll('.row-headings .show-source[data-source="${id}/' + title.dataset.example + '"]')];
    return { id: title.dataset.example, box: title.closest('.row-heading').getBoundingClientRect().toJSON(), codes: codes.map(c => c.getBoundingClientRect().toJSON()) };
  })`);
  check(found.length === rows.length, `titles: ${id}: ${found.length} titles for ${rows.length} rows`);
  const rects = await frameRects(cdp);
  let offset = 0;
  for (const row of rows) {
    const title = found.find(item => item.id === row.id);
    check(title?.codes.length === 1, `titles: ${id} ${row.id}: missing title or "Code" button`);
    for (const [pane, rect] of rects.entries()) {
      if (title) check(Math.abs(title.box.y - rect.y - offset) <= 1 && Math.abs(title.box.bottom - rect.y - offset - row.height) <= 1,
        `titles: ${id} ${panes[pane]} ${row.id}: title is not level with its row`);
    }
    offset += row.height;
  }
  const image = await withoutLayer(cdp, id + '-closed-panes');
  for (const [pane, rect] of rects.entries()) {
    if (pane === 2 && !gpuPixels) continue;
    let y = rect.y;
    const missing = rows.slice(1).filter((row, i) => (y += rows[i].height, findLine(image, rect, y) === undefined));
    check(!missing.length, `lines: ${id} ${panes[pane]}: no row line of its own above ${missing.map(row => row.id).join(', ')}`);
  }
  const boxes = found.flatMap(title => [title.box, ...title.codes]);
  for (const [pane, frame] of rects.entries()) {
    const count = boxes.filter(box => Math.min(box.right, frame.right) - Math.max(box.x, frame.x) > 0.5 &&
      Math.min(box.bottom, frame.bottom) - Math.max(box.y, frame.y) > 0.5).length;
    check(!count, `geometry: ${id} ${panes[pane]}: ${count} title or button boxes intersect the pane`);
  }
}

// Line pixels of the closed pane against the same pixels with the overlay open.
function verifyCovered(id, pane, { modal }, rows, rect, box, closed, open) {
  const panel = { x: rect.x + box.x, y: rect.y + box.y, right: rect.x + box.right, bottom: rect.y + box.bottom };
  const third = (panel.right - panel.x) / 3;
  const xs = Array.from({ length: Math.floor(third) }, (_, i) => Math.ceil(panel.x + third) + i);
  const through = [], unshaded = [];
  let y = rect.y, crossing = 0, backdrop = 0;
  for (const [i, row] of rows.slice(1).entries()) {
    y += rows[i].height;
    const found = findLine(closed, rect, y), line = found ?? Math.round(y);
    if (modal) {
      for (const x of columns(rect).flat()) {
        if (x > panel.x - 4 && x < panel.right + 4 && line > panel.y - 4 && line < panel.bottom + 4) continue;
        backdrop++;
        if (distance(open.at(x, line), closed.at(x, line)) < 3 && !unshaded.includes(row.id)) unshaded.push(row.id);
      }
    }
    if (line < panel.y + 8 || line > panel.bottom - 8) continue;
    crossing++;
    if (found === undefined) continue; // no closed line to compare with; reported above
    const colour = closed.at(Math.round(rect.x) + 12, line);
    if ([-1, 0, 1].some(dy => xs.filter(x => distance(open.at(x, line + dy), colour) < 4).length >= xs.length * 0.9)) through.push(row.id);
  }
  const name = `${id} ${panes[pane]}`;
  if (modal) check(backdrop && !unshaded.length, `layer: ${name}: line not under the backdrop above ${unshaded.join(', ') || '(no sample)'}`);
  // A modal drawer may sit below every boundary; its backdrop is then the check.
  check(crossing || modal, `setup: ${name}: no row boundary crosses the panel ${JSON.stringify(box)}`);
  check(!through.length, `layer: ${name}: row line drawn across the panel above ${through.join(', ')}`);
}

async function verifyOverlays(cdp, id, rows, gpuPixels) {
  const setup = cases[id];
  const trigger = `:is([data-example=demo], .sample-id-demo) ${setup.trigger ?? 'button'}`;
  let domBox, offset;
  for (const [pane, name] of panes.entries()) {
    const canvas = pane === 2;
    if (canvas && !gpuPixels) continue;
    const domPanel = !canvas || setup.domOnCanvas;
    const label = `open/close: ${id} ${name}`;
    try {
      const rect = (await frameRects(cdp))[pane];
      await park(cdp);
      await delay(250);
      const closed = await screenshot(cdp);
      const bare = await withoutLayer(cdp);
      const at = canvas ? offset : await inPane(cdp, pane, `const box = doc.querySelector('${trigger}')?.getBoundingClientRect();
        return box && { x: box.x + box.width / 2, y: box.y + box.height / 2 };`);
      assert.ok(at, `${label}: no trigger position`);
      if (pane === 0) offset = at;
      await press(cdp, { x: rect.x + at.x, y: rect.y + at.y });
      await park(cdp);
      let box = domBox;
      if (domPanel) {
        box = (await until(async () => {
          const state = await panelState(cdp, pane, setup.panel);
          return state?.box && !state.moving && state;
        }, `${label}: did not open`)).box;
        if (pane === 0) domBox = box;
      }
      assert.ok(box, `${label}: no panel box from the DOM pane`);
      const area = box.width * box.height;
      if (canvas) await until(async () => changes(bare, await withoutLayer(cdp), rect).area >= area / 2,
        `${label}: pixels did not change over a large area`);
      const settled = await until(() => samePair(cdp, rect, async () => [await screenshot(cdp), await screenshot(cdp)]),
        `${label}: did not settle`, 8000);
      if (output) await screenshot(cdp, `${id}-${['dom', 'reference', 'webgpu'][pane]}-open`);
      check(await samePair(cdp, rect, async () => [await withoutLayer(cdp), await screenshot(cdp)]),
        `layer: ${id} ${name}: hiding .row-headings changes the open pane`);
      verifyCovered(id, pane, setup, rows, rect, box, closed, settled);
      await key(cdp, 'Escape', 27);
      await until(async () => domPanel ? !(await panelState(cdp, pane, setup.panel))
        : changes(bare, await withoutLayer(cdp), rect).count < area / 10, `${label}: did not close with Escape`);
    } catch (error) {
      if (!keepGoing) throw error;
      check(false, error.message.startsWith(label) ? error.message : `${label}: ${error.message}`);
      await key(cdp, 'Escape', 27);
    }
  }
}

async function verifyCodeButtons(cdp, id, rows) {
  const open = () => evaluate(cdp, '!!document.querySelector("#source-dialog[open]")');
  const closed = async () => !(await open());
  for (const row of rows) {
    const label = `code: ${id} ${row.id}`;
    const button = `document.querySelector('.row-headings .show-source[data-source="${id}/${row.id}"]')`;
    const point = await evaluate(cdp, `(button => {
      button.scrollIntoView({ block: 'nearest' });
      const box = button.getBoundingClientRect();
      const x = box.x + box.width / 2, y = box.y + box.height / 2;
      return { x, y, top: document.elementFromPoint(x, y) === button };
    })(${button})`);
    check(point.top, `${label}: button is covered at its centre`);
    for (const activate of [
      () => press(cdp, { x: point.x, y: point.y }),
      async () => { await evaluate(cdp, `${button}.focus()`); await key(cdp, 'Enter', 13); },
    ]) {
      await activate();
      await until(open, `${label}: source did not open`);
      await key(cdp, 'Escape', 27);
      await until(closed, `${label}: source did not close`);
    }
  }
}

async function verify(cdp, id) {
  const rows = JSON.parse(await readFile(new URL(`./viewer-${id}-rows.json`, import.meta.url)));
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 2048, deviceScaleFactor: 1, mobile: false });
  await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
  for (const [pane, name] of panes.entries()) {
    await until(() => inPane(cdp, pane, `const root = doc?.documentElement;
      return root?.dataset.component === '${id}' && root.dataset.smoke === 'pass';`), `setup: ${id} ${name}: never passed`, 30000);
    // An open combobox keeps its input focused, so its caret blinks.
    await evaluate(cdp, `document.querySelectorAll('iframe')[${pane}].contentWindow.eval(${JSON.stringify(`(${hideCaretForCapture})()`)})`);
  }
  await delay(500);
  await park(cdp);
  const gpu = (await frameRects(cdp))[2];
  const gpuPixels = !singleColour(await withoutLayer(cdp, id + '-closed-bare'), gpu);
  if (!gpuPixels) console.log(`${id}: WebGPU pixels unavailable`);
  await screenshot(cdp, id + '-closed');
  await verifyClosed(cdp, id, rows, gpuPixels);
  await verifyOverlays(cdp, id, rows, gpuPixels);
  await verifyCodeButtons(cdp, id, rows);
}

try {
  if (output) await mkdir(output, { recursive: true });
  for (const id of process.argv.length > 2 ? process.argv.slice(2) : Object.keys(cases)) {
    const before = failures.length;
    try {
      await withPage(`http://127.0.0.1:${port}/index.html?component=${id}`, cdp => verify(cdp, id));
    } catch (error) {
      if (!keepGoing) throw error;
      check(false, `${id}: ${error.message.split('\n')[0]}`);
    }
    console.log(failures.length === before ? `Verified viewer overlays ${id}` : `${id}: ${failures.length - before} failures`);
  }
} finally {
  closeServer();
}
if (failures.length) process.exitCode = 1;
