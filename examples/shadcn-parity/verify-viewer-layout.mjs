// The viewer's header, edges, lines, icon buttons, their placement and fresh
// panes after a rebuild, in real Chrome. VIEWER_OUT retains screenshots, VIEWER_KEEP_GOING=1
// reports every failure, and VIEWER_ROOT serves another copy of the fixture.
// Check names (header, edge, buttons, actions, lines, stale) as arguments limit
// the run.
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readdir, readFile, rm, symlink, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { closeServer, evaluate, withPage } from './measure-input-text.mjs';
import { decodePixels } from './matrix-metrics.mjs';
import { stampBuild } from './stamp-build.mjs';

const root = resolve(process.env.VIEWER_ROOT ?? fileURLToPath(new URL('.', import.meta.url)));
const output = process.env.VIEWER_OUT;
const keepGoing = process.env.VIEWER_KEEP_GOING === '1';
const panes = ['Mik/ui DOM', 'shadcn/ui', 'Mik/ui WebGPU'];
const failures = [];

function check(condition, message) {
  if (condition) return;
  if (!keepGoing) assert.fail(message);
  failures.push(message);
  console.log('  FAIL ' + message);
}

// Behaves like `python3 -m http.server`: Last-Modified, 304 on
// If-Modified-Since, no Cache-Control and no ETag. Files claim to be a month
// old, so that Chrome may reuse them without asking again.
const DAY = 24 * 60 * 60 * 1000;
const builtAt = Math.floor((Date.now() - 30 * DAY) / 1000) * 1000;
const types = {
  '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.mjs': 'text/javascript',
  '.wasm': 'application/wasm', '.json': 'application/json', '.ttf': 'font/ttf',
};

async function serve(directory) {
  const overrides = new Map(); // path without stamp -> { body, mtime }, or null for a missing file
  const requests = [];
  const server = createServer(async (request, response) => {
    const path = decodeURIComponent(new URL(request.url, 'http://localhost').pathname);
    const name = path.replace(/^\/dist\/b\/[^/]+/, '').slice(1);
    const changed = overrides.get(name);
    let body;
    try {
      const file = join(directory, path);
      assert.ok(file.startsWith(directory) && changed !== null);
      body = changed?.body ?? await readFile(file);
    } catch {
      requests.push({ path, name, status: 404 });
      response.writeHead(404).end('not found');
      return;
    }
    const mtime = changed?.mtime ?? builtAt;
    const headers = { 'Content-Type': types[extname(path)] ?? (path === '/' ? 'text/html' : 'application/octet-stream'), 'Last-Modified': new Date(mtime).toUTCString() };
    const status = Date.parse(request.headers['if-modified-since'] ?? '') >= mtime ? 304 : 200;
    requests.push({ path, name, status });
    response.writeHead(status, headers).end(status === 200 ? body : undefined);
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  return {
    base: `http://127.0.0.1:${server.address().port}`, overrides, requests,
    close: () => { server.closeAllConnections(); server.close(); },
  };
}

async function until(probe, message, timeout = 15000) {
  const deadline = Date.now() + timeout;
  let value;
  do {
    try { value = await probe(); } catch (error) {
      // A reload replaces the document between probes.
      if (!/context|navigated/i.test(error.message)) throw error;
      value = false;
    }
    if (value) return value;
    await delay(40);
  } while (Date.now() < deadline);
  assert.fail(message);
}

const settle = cdp => evaluate(cdp, 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 30))))', { awaitPromise: true });
const size = (cdp, width, height) => cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
const panesReady = (cdp, id, theme = 'light') => until(() => evaluate(cdp, `[...document.querySelectorAll('iframe')].every(frame => {
  const element = frame.contentDocument?.documentElement;
  return element?.dataset.component === '${id}' && !!element.dataset.smoke && !frame.dataset.loading &&
    frame.contentDocument.URL.includes('theme=${theme}');
})`), `setup: ${id} ${theme}: panes did not load`, 30000);

async function screenshot(cdp, name) {
  await settle(cdp);
  const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
  const bytes = Buffer.from(data, 'base64');
  if (output && name) await writeFile(join(output, name + '.png'), bytes);
  // A pixel outside the window matches no colour.
  const image = decodePixels(bytes);
  return { ...image, at: (x, y) => image.at(x, y) ?? [Infinity, Infinity, Infinity] };
}

const distance = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
const colour = (cdp, expression) => evaluate(cdp, `(() => {
  const context = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  context.fillStyle = ${expression};
  context.fillRect(0, 0, 1, 1);
  return [...context.getImageData(0, 0, 1, 1).data].slice(0, 3);
})()`);
const token = (cdp, name) => colour(cdp, `getComputedStyle(document.documentElement).getPropertyValue('${name}').trim()`);

const geometry = cdp => evaluate(cdp, `(() => {
  const one = selector => document.querySelector(selector);
  const rect = element => element.getBoundingClientRect().toJSON();
  const all = selector => [...document.querySelectorAll(selector)];
  const scroll = one('.comparison-scroll');
  const head = one('.comparison-head') ?? scroll;
  return {
    wrap: rect(one('.comparison') ?? scroll), head: rect(head), scroll: rect(scroll), board: rect(one('.comparison-board')),
    heads: all('.pane-title').map(title => {
      const cell = title.closest('.pane-head') ?? title;
      return { ...rect(cell), line: cell.clientLeft };
    }),
    cells: all('.frame-cell').map(cell => ({ ...rect(cell), line: cell.clientLeft })),
    frames: all('iframe').map(rect),
    gutter: scroll.offsetWidth - scroll.clientWidth - scroll.clientLeft * 2,
    bar: scroll.offsetHeight - scroll.clientHeight - scroll.clientTop * 2,
    left: scroll.scrollLeft, headLeft: head.scrollLeft, max: scroll.scrollWidth - scroll.clientWidth,
    overflows: scroll.scrollHeight > scroll.clientHeight + 1,
    height: innerHeight,
  };
})()`);

// Real scrollbars take width; without them the header checks prove nothing.
// Hidden ones can still reserve a gutter, so look for the drawn scrollbar too.
async function classicScrollbars(cdp) {
  await cdp.send('Emulation.setScrollbarsHidden', { hidden: false });
  await settle(cdp);
  const { gutter, scroll, overflows } = await geometry(cdp);
  assert.ok(gutter > 0, 'setup: no classic scrollbar, so the header checks would prove nothing');
  if (!overflows) return;
  const image = await screenshot(cdp);
  const x = Math.round(scroll.right - gutter / 2);
  const first = image.at(x, Math.ceil(scroll.y) + 2);
  let drawn = false;
  for (let y = Math.ceil(scroll.y) + 2; y < Math.min(scroll.bottom, image.height) - 20; y++) drawn ||= distance(image.at(x, y), first) > 8;
  assert.ok(drawn, 'setup: the scrollbar is not drawn');
}

const park = cdp => cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 });
async function press(cdp, point) {
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
  }
}
async function key(cdp, key, windowsVirtualKeyCode, { modifiers = 0, code = key, text } = {}) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key, code, windowsVirtualKeyCode, modifiers, text: type === 'keyDown' ? text : undefined,
    });
  }
}
const tab = (cdp, back) => key(cdp, 'Tab', 9, { modifiers: back ? 8 : 0 });

function aligned(state, label) {
  for (const [pane, name] of panes.entries()) {
    const head = state.heads[pane], cell = state.cells[pane], frame = state.frames[pane];
    check(head && Math.abs(head.x - cell.x) <= 0.5 && Math.abs(head.right - cell.right) <= 0.5 &&
      Math.abs(head.x + head.line - frame.x) <= 0.5 && Math.abs(head.right - frame.right) <= 0.5,
    `header: ${label}: ${name} title is not aligned with its pane (${head?.x}..${head?.right} and ${frame.x}..${frame.right})`);
  }
}

async function verifyHeader(cdp) {
  await size(cdp, 1440, 900);
  await panesReady(cdp, 'accordion');
  await classicScrollbars(cdp);
  for (const width of [1024, 1440]) {
    await size(cdp, width, 900);
    for (const viewport of ['desktop', 'narrow']) {
      await evaluate(cdp, `document.querySelector('button[data-viewport="${viewport}"]').click()`);
      await settle(cdp);
      const label = `${width}px ${viewport}`;
      let state = await geometry(cdp);
      check(Math.abs(state.head.x - state.wrap.x - 1) <= 0.5 && Math.abs(state.head.right - state.wrap.right + 1) <= 0.5,
        `header: ${label}: does not span the width of the table`);
      check(Math.abs(state.scroll.y - state.head.bottom) <= 0.5, `header: ${label}: the scrollbar does not start below the header`);
      check(width !== 1024 || state.max > 0, `setup: ${label}: nothing to scroll sideways`);
      if (viewport === 'narrow') check(state.frames.every(frame => frame.width === 320), `header: ${label}: panes are not 320px`);
      for (const [from, position] of [['scroll', 0], ['scroll', 0.5], ['scroll', 1], ['head', 0], ['head', 0.5], ['head', 1]]) {
        const target = Math.round(state.max * position);
        await evaluate(cdp, `(document.querySelector('.comparison-${from}') ?? document.querySelector('.comparison-scroll')).scrollLeft = ${target}`);
        await settle(cdp);
        state = await geometry(cdp);
        check(Math.abs(state.left - target) <= 1 && Math.abs(state.headLeft - target) <= 1,
          `header: ${label}: scrolling the ${from} to ${target} left the body at ${state.left} and the header at ${state.headLeft}`);
        aligned(state, `${label} at ${target}`);
      }
      await evaluate(cdp, "document.querySelector('.comparison-scroll').scrollLeft = 0");
    }
    await screenshot(cdp, `layout-header-${width}-narrow`);
  }
  // Tabbing to a link that is off screen scrolls the header by itself.
  await size(cdp, 700, 900);
  await settle(cdp);
  await evaluate(cdp, "document.querySelector('.comparison-scroll').scrollLeft = 0; document.querySelector('.component-source button').focus()");
  await tab(cdp);
  await delay(100);
  const state = await geometry(cdp);
  check(await evaluate(cdp, "document.activeElement.matches('.documentation a')"), 'header: Tab does not reach the documentation link');
  check(state.left > 0 && Math.abs(state.left - state.headLeft) <= 1,
    `header: focusing an off-screen link left the body at ${state.left} and the header at ${state.headLeft}`);
  aligned(state, 'after focusing an off-screen link');
  check(await evaluate(cdp, "!!document.querySelector('.tooltip:not([hidden])')"), 'buttons: no tooltip on a link that focus scrolled into view');
}

async function verifyEdge(cdp, id, width, height, long) {
  await size(cdp, width, height);
  await panesReady(cdp, id);
  await classicScrollbars(cdp);
  await park(cdp);
  for (const theme of ['light', 'dark']) {
    await evaluate(cdp, `document.querySelector('[data-theme="${theme}"]').click()`);
    await panesReady(cdp, id, theme);
    await settle(cdp);
    if (long) await evaluate(cdp, "(el => el.scrollTop = el.scrollHeight)(document.querySelector('.comparison-scroll'))");
    await settle(cdp);
    const label = `edge: ${long ? 'long' : 'short'} page ${theme}`;
    const state = await geometry(cdp);
    const { wrap } = state;
    const style = await evaluate(cdp, `(style => ({
      borders: ['Top', 'Right', 'Bottom', 'Left'].map(side => parseFloat(style['border' + side + 'Width'])),
      radii: ['TopLeft', 'TopRight', 'BottomRight', 'BottomLeft'].map(corner => parseFloat(style['border' + corner + 'Radius'])),
    }))(getComputedStyle(document.querySelector('.comparison') ?? document.querySelector('.comparison-scroll')))`);
    check(style.borders.every(value => value === 1), `${label}: border widths are ${style.borders}`);
    check(style.radii.every(value => value >= 8), `${label}: corner radii are ${style.radii}`);
    check(state.height - wrap.bottom >= 8, `${label}: ${state.height - wrap.bottom}px below the table`);
    check(state.overflows === long, `setup: ${label}: the comparison ${long ? 'does not scroll' : 'scrolls'}`);
    check(Math.abs(state.board.bottom - (state.scroll.bottom - state.bar)) <= 1,
      `${label}: the border does not end under the last row (${state.board.bottom} and ${state.scroll.bottom - state.bar})`);
    const image = await screenshot(cdp, `layout-edge-${id}-${theme}`);
    const divider = await token(cdp, '--viewer-divider');
    const background = await colour(cdp, 'getComputedStyle(document.body).backgroundColor');
    const middle = Math.round(wrap.x + wrap.width / 2);
    const bottom = Math.floor(wrap.bottom - 0.5);
    check([-1, 0].some(dy => distance(image.at(middle, bottom + dy), divider) < 8), `${label}: no bottom border on screen`);
    check(distance(image.at(middle, bottom + 4), background) < 4, `${label}: no page background below the table`);
    for (const x of [Math.ceil(wrap.x), Math.floor(wrap.right) - 1]) {
      check(distance(image.at(x, bottom), background) < 8, `${label}: the corner at ${x} is not rounded`);
    }
  }
}

// Content-free columns: near both edges and in the centre of a pane.
const columns = rect => [rect.x + 12, rect.x + rect.width / 2 - 4, rect.right - 20]
  .map(start => Array.from({ length: 8 }, (_, i) => Math.round(start) + i));

// A 1px line across every column run, within 1px of the boundary.
const rowLine = (image, rect, boundary) => [0, -1, 1].map(offset => Math.round(boundary) + offset)
  .some(y => columns(rect).every(run => run.every(x => {
    const pixel = image.at(x, y);
    return distance(pixel, image.at(x, y - 2)) >= 8 && distance(pixel, image.at(x, y + 2)) >= 8 &&
      distance(pixel, image.at(run[0], y)) < 3;
  })));

// The line before a column, over the whole visible height of the body.
function columnLine(image, x, top, bottom, divider) {
  return [-1, 0, 1].some(offset => {
    let other = 0;
    for (let y = top; y < bottom; y++) if (distance(image.at(Math.floor(x) + offset, y), divider) > 8) other++;
    return other <= (bottom - top) / 100;
  });
}

async function verifyLinesAt(cdp, label, rows) {
  const divider = await token(cdp, '--viewer-divider');
  const gpuPassed = await evaluate(cdp, "document.querySelector('#webgpu-frame').contentDocument.documentElement.dataset.smoke === 'pass'");
  const columnsSeen = new Set(), panesSeen = new Set();
  let gpuSkipped = false;
  const { max } = await geometry(cdp);
  // Both ends and the middle, so every line and pane is on screen once.
  for (const position of max > 0 ? [0, Math.round(max / 2), max] : [0]) {
    await evaluate(cdp, `document.querySelector('.comparison-scroll').scrollLeft = ${position}`);
    await settle(cdp);
    const state = await geometry(cdp);
    const image = await screenshot(cdp, position === 0 ? 'layout-lines-' + label.replaceAll(' ', '-') : undefined);
    const visible = { x: state.scroll.x, right: state.scroll.right - state.gutter };
    const top = Math.ceil(state.scroll.y) + 1;
    const bottom = Math.floor(Math.min(state.scroll.bottom - state.bar, state.board.bottom, state.height)) - 1;
    for (const [pane, cell] of state.cells.entries()) {
      // With no row titles there is nothing left of the first pane.
      if (pane === 0 && !rows.length) continue;
      if (cell.x - 2 < visible.x || cell.x + 2 > visible.right) continue;
      columnsSeen.add(pane);
      check(columnLine(image, cell.x, top, bottom, divider), `lines: ${label}: no line left of ${panes[pane]} at x=${cell.x}`);
    }
    for (const [pane, frame] of state.frames.entries()) {
      if (!rows.length || frame.x < visible.x - 0.5 || frame.right > visible.right + 0.5) continue;
      if (pane === 2 && !gpuPassed) { gpuSkipped = true; continue; }
      panesSeen.add(pane);
      let y = frame.y;
      const missing = rows.slice(1).filter((row, i) => (y += rows[i].height, y < bottom - 2 && !rowLine(image, frame, y)));
      check(!missing.length, `lines: ${label}: ${panes[pane]}: no row line above ${missing.map(row => row.id).join(', ')}`);
    }
  }
  check(columnsSeen.size === (rows.length ? 3 : 2), `setup: ${label}: not every column line was on screen`);
  if (rows.length) check(panesSeen.size + (gpuSkipped ? 1 : 0) === 3, `setup: ${label}: not every pane was on screen`);
  if (gpuSkipped) console.log(`lines: ${label}: WebGPU pixels unavailable, its row lines not checked`);
  await evaluate(cdp, "document.querySelector('.comparison-scroll').scrollLeft = 0");
}

async function verifyLines(cdp) {
  const rows = JSON.parse(await readFile(join(root, 'viewer-accordion-rows.json')));
  await size(cdp, 1440, 2400);
  await panesReady(cdp, 'accordion');
  await classicScrollbars(cdp);
  await park(cdp);
  for (const theme of ['light', 'dark']) {
    await evaluate(cdp, `document.querySelector('[data-theme="${theme}"]').click()`);
    await panesReady(cdp, 'accordion', theme);
    await delay(300);
    for (const width of [1024, 1440, 1512, 1920]) {
      await size(cdp, width, 2400);
      await settle(cdp);
      await verifyLinesAt(cdp, `${width} ${theme}`, rows);
    }
  }
  // A page without row titles.
  await evaluate(cdp, "document.querySelector('nav [data-component=typography]').click()");
  await panesReady(cdp, 'typography', 'dark');
  await size(cdp, 1512, 900);
  await settle(cdp);
  await verifyLinesAt(cdp, '1512 typography', []);
  const state = await geometry(cdp);
  check(Math.abs(state.cells[0].x - state.scroll.x) <= 0.5 && await evaluate(cdp,
    "getComputedStyle(document.querySelector('.frame-cell')).borderLeftColor === 'rgba(0, 0, 0, 0)'"),
  'lines: a page without rows draws a second line at its left edge');
}

const tooltip = cdp => evaluate(cdp, `(tip => tip && !tip.hidden && getComputedStyle(tip).visibility === 'visible' ? {
  text: tip.textContent, ...tip.getBoundingClientRect().toJSON(), events: getComputedStyle(tip).pointerEvents,
  hidden: tip.getAttribute('aria-hidden'), inside: innerWidth, height: innerHeight,
} : null)(document.querySelector('.tooltip'))`);

const centre = (cdp, selector) => evaluate(cdp, `(el => {
  el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  const box = el.getBoundingClientRect();
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
})(document.querySelector(${JSON.stringify(selector)}))`);

async function verifyTooltip(cdp, selector, name) {
  const info = await evaluate(cdp, `(el => ({ name: el.getAttribute('aria-label'), ...el.getBoundingClientRect().toJSON() }))(document.querySelector(${JSON.stringify(selector)}))`);
  check(info.name === name, `buttons: ${selector} is named ${info.name}`);
  check(info.width >= 24 && info.height >= 24, `buttons: ${name}: smaller than 24px`);
  const shown = async how => {
    const tip = await until(() => tooltip(cdp), `buttons: ${name}: no tooltip on ${how}`, 2000);
    check(tip.text === name && tip.events === 'none' && tip.hidden === 'true', `buttons: ${name}: wrong tooltip on ${how}: ${tip.text}`);
    check(tip.x >= 0 && tip.right <= tip.inside && tip.y >= 0 && tip.bottom <= tip.height, `buttons: ${name}: tooltip leaves the window`);
  };
  const gone = how => until(async () => !(await tooltip(cdp)), `buttons: ${name}: tooltip stays after ${how}`, 2000);
  await park(cdp);
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...await centre(cdp, selector) });
  await shown('hover');
  await park(cdp);
  await gone('the pointer left');
  // Real keys, so the browser treats the focus as keyboard focus.
  await evaluate(cdp, `document.querySelector(${JSON.stringify(selector)}).focus()`);
  await tab(cdp, true);
  await tab(cdp);
  check(await evaluate(cdp, `document.activeElement === document.querySelector(${JSON.stringify(selector)})`), `buttons: ${name}: not reachable with Tab`);
  await shown('keyboard focus');
  const focus = await evaluate(cdp, `(el => ({ visible: el.matches(':focus-visible'), width: parseFloat(getComputedStyle(el).outlineWidth), style: getComputedStyle(el).outlineStyle, ...el.getBoundingClientRect().toJSON() }))(document.activeElement)`);
  check(focus.visible && focus.style !== 'none' && focus.width >= 2, `buttons: ${name}: no focus outline`);
  const image = await screenshot(cdp);
  const outline = await token(cdp, '--viewer-focus');
  check(distance(image.at(Math.round(focus.x) - 3, Math.round(focus.y + focus.height / 2)), outline) < 30, `buttons: ${name}: focus outline is clipped or hidden`);
  await key(cdp, 'Escape', 27);
  await gone('Escape');
}

async function verifyButtons(cdp) {
  await size(cdp, 1440, 900);
  await panesReady(cdp, 'button');
  await classicScrollbars(cdp);
  const links = await evaluate(cdp, `[...document.querySelectorAll('.documentation a')].map(a => ({
    name: a.getAttribute('aria-label'), href: a.href, target: a.target, rel: a.rel, icon: !!a.querySelector('svg[aria-hidden=true]'),
    inHeader: a.closest('.pane-head')?.querySelector('h3')?.textContent,
  }))`);
  const pages = [['Button', 'button'], ['Button Group', 'button-group']];
  check(links.length === 2, `buttons: ${links.length} documentation links for Button`);
  for (const [i, [label, page]] of pages.entries()) {
    const name = `shadcn/ui documentation for ${label} (opens in a new tab)`;
    check(links[i]?.name === name && links[i].href === `https://ui.shadcn.com/docs/components/base/${page}` &&
      links[i].target === '_blank' && links[i].rel === 'noopener' && links[i].icon && links[i].inHeader === 'shadcn/ui',
    `buttons: documentation link ${i} is ${JSON.stringify(links[i])}`);
  }
  await verifyTooltip(cdp, '.documentation a:nth-child(1)', 'shadcn/ui documentation for Button (opens in a new tab)');
  await verifyTooltip(cdp, '.documentation a:nth-child(2)', 'shadcn/ui documentation for Button Group (opens in a new tab)');
  await screenshot(cdp, 'layout-button');
  const open = () => evaluate(cdp, '!!document.querySelector("#source-dialog[open]")');
  for (const [selector, name] of [
    ['.component-source .show-source[data-source="button"]', 'View code for Button'],
    ['.row-headings .show-source[data-source="button/demo"]', 'View code for Button · Preview'],
  ]) {
    await verifyTooltip(cdp, selector, name);
    check(await evaluate(cdp, `document.querySelector('${selector}').getAttribute('aria-haspopup') === 'dialog'`), `buttons: ${name}: no aria-haspopup`);
    for (const [how, activate] of [
      ['a pointer press', async () => press(cdp, await centre(cdp, selector))],
      ['Enter', async () => { await evaluate(cdp, `document.querySelector('${selector}').focus()`); await key(cdp, 'Enter', 13, { text: '\r' }); }],
      ['Space', async () => { await evaluate(cdp, `document.querySelector('${selector}').focus()`); await key(cdp, ' ', 32, { code: 'Space', text: ' ' }); }],
    ]) {
      await activate();
      await until(open, `buttons: ${name}: ${how} did not open the source`, 3000);
      check(!(await tooltip(cdp)), `buttons: ${name}: tooltip stays over the dialog`);
      const dialog = await evaluate(cdp, `(d => [d.querySelector('h2').textContent, [...d.querySelectorAll('section')].map(s => s.querySelectorAll('pre code').length),
        [...d.querySelectorAll('summary')].map(s => s.textContent)])(document.querySelector('#source-dialog'))`);
      check(name.endsWith(dialog[0]) && dialog[1].length === 2 && dialog[1].every(count => count > 0), `buttons: ${name}: dialog shows ${dialog[0]} ${dialog[1]}`);
      check(dialog[2].includes('Example') === selector.includes('/'), `buttons: ${name}: wrong source sections ${dialog[2]}`);
      await key(cdp, 'Escape', 27);
      await until(async () => !(await open()), `buttons: ${name}: source did not close`, 3000);
    }
  }
  // Focus scrolls an off-screen button into view; its tooltip must survive that.
  await size(cdp, 1440, 500);
  await settle(cdp);
  const next = await evaluate(cdp, `(() => {
    const scroll = document.querySelector('.comparison-scroll');
    scroll.scrollTop = 0;
    const buttons = [...document.querySelectorAll('.row-headings .show-source')];
    const index = buttons.findIndex(button => button.getBoundingClientRect().bottom > scroll.getBoundingClientRect().bottom);
    buttons[index - 1].focus({ preventScroll: true });
    return buttons[index].dataset.source;
  })()`);
  // The next row starts with its result button.
  await tab(cdp);
  await delay(300);
  check(await evaluate(cdp, `document.activeElement.dataset.result === '${next}' && document.querySelector('.comparison-scroll').scrollTop > 0`), 'setup: Tab did not scroll to the next row result button');
  check((await tooltip(cdp))?.text.startsWith('Result of Button'), 'buttons: no tooltip on a result button that focus scrolled into view');
  await tab(cdp);
  await delay(300);
  check(await evaluate(cdp, `document.activeElement.dataset.source === '${next}' && document.querySelector('.comparison-scroll').scrollTop > 0`), 'setup: Tab did not scroll to the next row button');
  check((await tooltip(cdp))?.text.startsWith('View code for Button'), 'buttons: no tooltip on a button that focus scrolled into view');
  await evaluate(cdp, "document.querySelector('.comparison-scroll').scrollTop += 40");
  await until(async () => !(await tooltip(cdp)), 'buttons: tooltip stays after scrolling', 2000);
}

// Every title with its actions: the three kinds of place. `edge` is where the
// actions must end: the padding edge of the cell, or the table's right edge.
const titled = cdp => evaluate(cdp, `[...document.querySelectorAll('.titled')].map(group => {
  const title = group.querySelector('.title'), actions = group.querySelector('.actions');
  const head = group.closest('.pane-head'), row = group.closest('.row-heading');
  const cell = head ?? row;
  const range = document.createRange();
  range.selectNodeContents(title);
  const lines = [...range.getClientRects()].filter(r => r.width);
  return {
    place: row ? 'row ' + group.dataset.example : head ? 'column ' + title.textContent.slice(0, 40) : 'component',
    edge: cell ? cell.getBoundingClientRect().right - parseFloat(getComputedStyle(cell).paddingRight) : document.querySelector('.comparison').getBoundingClientRect().right,
    first: lines[0]?.y + lines[0]?.height / 2,
    lines: new Set(lines.map(r => Math.round(r.y))).size,
    textRight: Math.max(...lines.map(r => r.right)),
    actions: actions && { ...actions.getBoundingClientRect().toJSON(), gap: getComputedStyle(actions).columnGap },
    buttons: [...actions?.querySelectorAll('.icon-button') ?? []].map(b => b.getBoundingClientRect().toJSON()),
  };
})`);

function placed(list, label) {
  for (const { place, edge, first, textRight, actions, buttons } of list) {
    if (!buttons.length) continue;
    const at = `actions: ${label}: ${place}`;
    check(Math.abs(buttons.at(-1).right - edge) <= 0.5, `${at}: the icons end at ${buttons.at(-1).right}, not at the right edge ${edge}`);
    check(buttons.every(b => Math.abs(b.y + b.height / 2 - first) <= 0.5), `${at}: centres ${buttons.map(b => b.y + b.height / 2)} are off the title's line ${first}`);
    check(buttons.every(b => b.width === 24 && b.height === 24) && actions.gap === '2px' &&
      buttons.slice(1).every((b, i) => Math.abs(b.x - buttons[i].right - 2) <= 0.5), `${at}: icons differ in size or distance`);
    check(textRight <= actions.x + 0.5, `${at}: the title reaches the icons`);
  }
}

async function verifyActions(cdp) {
  await size(cdp, 1440, 900);
  await panesReady(cdp, 'button');
  await classicScrollbars(cdp);
  const long = 'A title that is much longer than any component has and has to wrap before the icons '.repeat(3);
  for (const theme of ['light', 'dark']) {
    await evaluate(cdp, `document.querySelector('[data-theme="${theme}"]').click()`);
    await panesReady(cdp, 'button', theme);
    for (const viewport of ['desktop', 'narrow']) {
      await evaluate(cdp, `document.querySelector('button[data-viewport="${viewport}"]').click()`);
      await evaluate(cdp, 'document.fonts.ready.then(() => true)', { awaitPromise: true });
      await settle(cdp);
      const label = `${theme} ${viewport}`;
      const list = await titled(cdp);
      const kinds = new Set(list.filter(item => item.buttons.length).map(item => item.place.split(' ')[0]));
      check(kinds.size === 3, `setup: actions: ${label}: icons seen only in ${[...kinds]}`);
      placed(list, label);
      await screenshot(cdp, `layout-actions-${theme}-${viewport}`);
      await evaluate(cdp, `for (const title of document.querySelectorAll('.titled .title')) {
        if (!title.parentElement.querySelector('.icon-button')) continue;
        title.dataset.short = title.textContent;
        title.textContent = ${JSON.stringify(long)};
      }`);
      await settle(cdp);
      const wrapped = await titled(cdp);
      check(wrapped.filter(item => item.buttons.length).every(item => item.lines > 1), `setup: actions: ${label}: a long title did not wrap`);
      placed(wrapped, `${label}, long title`);
      await screenshot(cdp, `layout-actions-${theme}-${viewport}-long`);
      await evaluate(cdp, `for (const title of document.querySelectorAll('[data-short]')) title.textContent = title.dataset.short`);
    }
  }
}

// Tab follows the reading order: a title's actions, then what is below it.
async function verifyOrder(cdp) {
  await size(cdp, 1440, 900);
  await panesReady(cdp, 'alert-dialog');
  await evaluate(cdp, 'document.fonts.ready.then(() => true)', { awaitPromise: true });
  await settle(cdp);
  // The panes come between the column titles and the rows. Which row is cut
  // depends on the fonts, so it is looked up: its code button, the links in the
  // part shown, "More", then the next row. Each row's result button comes first.
  const cut = await evaluate(cdp, `(() => {
    const rows = [...document.querySelectorAll('.row-heading')];
    const index = rows.findIndex((row, i) => i + 1 < rows.length && row.querySelector('.text-more:not([hidden])'));
    const nth = i => '.row-heading:nth-child(' + (i + 1) + ') ';
    return index < 0 ? null : [nth(index) + '.show-result', nth(index) + '.show-source',
      ...[...rows[index].querySelectorAll('.row-text a:not([tabindex="-1"])')].map(a => nth(index) + '.row-text a[href="' + a.href + '"]'),
      nth(index) + '.text-more', nth(index + 1) + '.show-result', nth(index + 1) + '.show-source'];
  })()`);
  assert.ok(cut, 'setup: Tab order: no cut row');
  for (const expected of [['.component-source button', '.documentation a', '.comparison-scroll'], cut]) {
    await evaluate(cdp, `document.querySelector('${expected[0]}').focus()`);
    for (const [i, selector] of expected.entries()) {
      if (i) await tab(cdp);
      const reached = await evaluate(cdp, `document.activeElement.matches(${JSON.stringify(selector)}) ? '' : document.activeElement.outerHTML.slice(0, 120)`);
      check(!reached, `Tab order: expected ${selector}, reached ${reached}`);
    }
  }
}

// A copy of the fixture made of links, so that a "rebuild" never touches it.
async function copyFixture() {
  const copy = await mkdtemp(join(tmpdir(), 'mikui-viewer-'));
  await mkdir(join(copy, 'dist'));
  for (const [directory, skip] of [['', ['dist', 'node_modules', 'target']], ['dist', ['b', 'build.json']]]) {
    for (const name of await readdir(join(root, directory))) {
      if (!skip.includes(name)) await symlink(join(root, directory, name), join(copy, directory, name));
    }
  }
  return copy;
}

// New bytes for each kind of file, still valid for its reader.
function rebuilt(name, body, version) {
  const marker = `build-marker-${version}`;
  if (name.endsWith('.wasm')) {
    // A custom section: its name, then nothing.
    const bytes = Buffer.from(marker);
    return Buffer.concat([body, Buffer.from([0, bytes.length + 1, bytes.length]), bytes]);
  }
  if (name.endsWith('.json')) return Buffer.concat([body, Buffer.from('\n'.repeat(version))]);
  const text = name.endsWith('.html') ? `<meta name="build-marker" content="${version}">`
    : name.endsWith('.css') ? `:root { --build-marker: ${version}; }` : `// ${marker}`;
  return Buffer.concat([body, Buffer.from('\n' + text + '\n')]);
}

async function verifyStale(cdp, server, copy) {
  await size(cdp, 1440, 900);
  await panesReady(cdp, 'marker');
  const kinds = ['mikui.html', 'viewer-reference/index.html', 'webgpu.html', 'viewer-reference/dist/reference.css',
    'viewer-reference/dist/reference.js', 'pkg/shadcn_parity.js', 'pkg/shadcn_parity_bg.wasm',
    'viewer-marker-rows.json', 'viewer.css', 'viewer.mjs',
    'viewer-texts.json', 'viewer-texts.mjs'];
  await delay(500);
  // Without a usable WebGPU adapter the canvas bundle is never fetched.
  const files = [...kinds, ...['pkg-canvas/shadcn_parity.js', 'pkg-canvas/shadcn_parity_bg.wasm']
    .filter(name => server.requests.some(request => request.name === name))];
  const originals = new Map(await Promise.all(files.map(async name => [name, await readFile(join(root, name))])));
  const rebuild = version => {
    for (const [name, body] of originals) {
      server.overrides.set(name, { body: rebuilt(name, body, version), mtime: builtAt + version * DAY });
    }
  };
  const reload = async () => {
    const origin = await evaluate(cdp, 'performance.timeOrigin');
    server.requests.length = 0;
    await cdp.send('Page.reload', { ignoreCache: false });
    await until(() => evaluate(cdp, `performance.timeOrigin !== ${origin} && document.documentElement?.dataset.smoke === 'pass'`), 'stale: reload did not finish', 30000);
    await panesReady(cdp, 'marker');
    await delay(500);
  };

  // Control: the same address after a rebuild leaves old files in use.
  rebuild(1);
  await reload();
  const reused = files.filter(name => !server.requests.some(request => request.name === name));
  check(reused.some(name => !name.startsWith('viewer.')), 'setup: stale: every pane file was fetched again without a new stamp');
  console.log('stale: without a new stamp the browser reused ' + reused.join(', '));

  const stamp = stampBuild(copy);
  rebuild(2);
  await reload();
  for (const name of files) {
    check(server.requests.some(request => request.path === `/dist/b/${stamp}/${name}` && request.status === 200),
      `stale: ${name} was not fetched again after the rebuild`);
  }
  const loaded = await evaluate(cdp, `[...document.querySelectorAll('iframe')].map(frame => ({
    urls: [frame.contentDocument.URL, ...frame.contentWindow.performance.getEntriesByType('resource').map(entry => entry.name)]
      .filter(url => new URL(url).origin === location.origin).map(url => new URL(url).pathname),
    marker: frame.contentDocument.querySelector('meta[name=build-marker]')?.content,
  }))`);
  for (const [pane, { urls, marker }] of loaded.entries()) {
    const old = urls.filter(path => !path.startsWith(`/dist/b/${stamp}/`));
    check(urls.length > 1 && !old.length, `stale: ${panes[pane]} loaded ${old.join(', ') || 'nothing'} outside the new build`);
    check(marker === '2', `stale: ${panes[pane]} still shows the old page`);
  }
  check(loaded[0].urls.includes(`/dist/b/${stamp}/viewer-marker-rows.json`), 'stale: the pane did not load the new rows');
  check(await evaluate(cdp, "getComputedStyle(document.documentElement).getPropertyValue('--build-marker').trim() === '2'"), 'stale: the viewer styles are old');
  check(await evaluate(cdp, "getComputedStyle(document.querySelector('#shadcn-frame').contentDocument.documentElement).getPropertyValue('--build-marker').trim() === '2'"), 'stale: the reference styles are old');

  // A viewer that cannot start says so, and shows no empty table.
  for (const name of ['viewer-catalogue.json', 'viewer.mjs']) {
    server.overrides.clear();
    server.overrides.set(name, null);
    stampBuild(copy);
    await cdp.send('Page.reload', { ignoreCache: false });
    await until(() => evaluate(cdp, `document.documentElement?.dataset.smoke === 'fail'`), `stale: no failure reported without ${name}`, 10000);
    check(await evaluate(cdp, `!document.querySelector('.comparison')?.getClientRects().length &&
      document.querySelector('.viewer-error').getClientRects().length > 0 && document.querySelector('.viewer-error').textContent.includes('viewer') `),
    `stale: the error without ${name} is not shown on its own`);
  }
  server.overrides.clear();
  await cdp.send('Emulation.setScriptExecutionDisabled', { value: true });
  await cdp.send('Page.reload', { ignoreCache: false });
  await until(() => evaluate(cdp, `document.readyState === 'complete' && document.body.innerText.includes('Enable JavaScript') &&
    getComputedStyle(document.body).visibility === 'visible'`), 'stale: the noscript text is not readable', 10000);
}

const site = await serve(root);
const page = (id, run, base = site.base) => withPage(`${base}/index.html?component=${id}`, run, { scrollbars: true });
const tasks = [
  ['header', () => page('accordion', verifyHeader)],
  ['lines', () => page('accordion', verifyLines)],
  ['actions', () => page('button', verifyActions)],
  ['actions', () => page('alert-dialog', verifyOrder)],
  ['buttons', () => page('button', verifyButtons)],
  ['edge', () => page('alert-dialog', cdp => verifyEdge(cdp, 'alert-dialog', 1440, 3200, false))],
  ['edge', () => page('accordion', cdp => verifyEdge(cdp, 'accordion', 1440, 700, true))],
  ['stale', async () => {
    const copy = await copyFixture();
    stampBuild(copy);
    const server = await serve(copy);
    try {
      await page('marker', cdp => verifyStale(cdp, server, copy), server.base);
    } finally {
      server.close();
      // Links only: nothing behind them is removed.
      await rm(copy, { recursive: true, force: true });
    }
  }],
];

try {
  if (output) await mkdir(output, { recursive: true });
  const queue = tasks.filter(([name]) => process.argv.length <= 2 || process.argv.includes(name));
  const errors = [];
  // At most four browsers at a time.
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let task; (task = queue.shift());) {
      const [name, run] = task;
      const started = Date.now();
      try {
        await run();
        console.log(`Checked viewer ${name} (${Math.round((Date.now() - started) / 1000)}s)`);
      } catch (error) {
        errors.push(error);
        console.log(`  FAIL ${name}: ${error.message}`);
      }
    }
  }));
  if (errors.length && !keepGoing) throw errors[0];
  if (errors.length || failures.length) process.exitCode = 1;
} finally {
  site.close();
  closeServer();
}
