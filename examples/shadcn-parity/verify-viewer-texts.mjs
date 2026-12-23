// The viewer's component descriptions and row texts, in real Chrome: what each
// page and row says, where a text is cut, and the panel with the whole text.
// VIEWER_OUT retains screenshots, VIEWER_KEEP_GOING=1 reports every failure and
// VIEWER_ROOT serves another copy of the fixture. The expected texts are always
// read from beside this script. Check names (content, geometry, input) as
// arguments limit the run.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname, join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { closeServer, evaluate, withPage } from './measure-input-text.mjs';
import { documented, pendingExamples } from './viewer.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const root = resolve(process.env.VIEWER_ROOT ?? here);
const output = process.env.VIEWER_OUT;
const keepGoing = process.env.VIEWER_KEEP_GOING === '1';
const read = async file => JSON.parse(await readFile(join(here, file)));
const entries = await read('viewer-catalogue.json');
const { components } = await read('viewer-texts.json');
const rowsOf = Object.fromEntries(await Promise.all(documented.map(async id => [id, await read(`viewer-${id}-rows.json`)])));
const failures = [];

function check(condition, message) {
  if (condition) return;
  if (!keepGoing) assert.fail(message);
  failures.push(message);
  console.log('  FAIL ' + message);
}

// The text of each row, in row order: the page's order without pending rows.
function expectedTexts(component) {
  const pending = (pendingExamples[component] ?? []).map(({ id }) => component + '-' + id);
  return components[component].examples.filter(({ name }) => !pending.includes(name)).map(({ text }) => text);
}

// What a stored text reads as, worked out apart from the viewer's own parser.
function reading(text, component) {
  const code = [], links = [];
  const plain = text
    .replace(/`([^`]+)`/g, (_, value) => `\u0001${code.push(value) - 1}\u0001`)
    .replace(/\[([^\]]+)\]\(((?:[^()]|\([^()]*\))+)\)/g, (_, label, href) => {
      links.push(new URL(href, 'https://ui.shadcn.com/docs/components/base/' + component).href);
      return label;
    })
    .replace(/\*\*/g, '');
  return {
    lines: plain.split('\n').filter(Boolean).map(line => line.replace(/^(-|\d+\.) /, '').replace(/\u0001(\d+)\u0001/g, (_, i) => code[i])),
    code, links,
  };
}

const types = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.mjs': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json', '.ttf': 'font/ttf' };
const server = createServer(async (request, response) => {
  const file = join(root, decodeURIComponent(new URL(request.url, 'http://localhost').pathname));
  try {
    assert.ok(file.startsWith(root));
    const body = await readFile(file);
    response.writeHead(200, { 'Content-Type': types[extname(file)] ?? 'application/octet-stream' }).end(body);
  } catch {
    response.writeHead(404).end('not found');
  }
});
await new Promise(done => server.listen(0, '127.0.0.1', done));
const base = `http://127.0.0.1:${server.address().port}`;

async function until(probe, message, timeout = 30000) {
  const deadline = Date.now() + timeout;
  do {
    if (await probe()) return;
    await delay(30);
  } while (Date.now() < deadline);
  assert.fail(message);
}

const settle = cdp => evaluate(cdp, 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 30))))', { awaitPromise: true });
const size = (cdp, width, height) => cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
const click = selector => `document.querySelector(${JSON.stringify(selector)}).click()`;
const panesReady = (cdp, id, theme) => until(() => evaluate(cdp, `[...document.querySelectorAll('iframe')].every(frame => {
  const element = frame.contentDocument?.documentElement;
  return element?.dataset.component === '${id}' && !!element.dataset.smoke && !frame.dataset.loading &&
    frame.contentDocument.URL.includes('theme=${theme}');
})`), `setup: ${id} ${theme}: panes did not load`);

async function screenshot(cdp, name) {
  if (!output) return;
  await settle(cdp);
  const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
  await writeFile(join(output, name + '.png'), Buffer.from(data, 'base64'));
}

async function point(cdp, selector) {
  return evaluate(cdp, `(el => {
    el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    const box = el.getBoundingClientRect();
    const x = box.x + box.width / 2, y = box.y + box.height / 2;
    return { x, y, hit: el.contains(document.elementFromPoint(x, y)) };
  })(document.querySelector(${JSON.stringify(selector)}))`);
}
async function press(cdp, { x, y }) {
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
  }
}
async function key(cdp, key, windowsVirtualKeyCode, text) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode, text: type === 'keyDown' ? text : undefined });
  }
}

// What the page says, read right after a selection.
const spoken = `(() => {
  const leaves = element => element && [...element.querySelectorAll('p:not(.text-panel-title), li')].map(node => node.textContent);
  const said = element => element && {
    lines: leaves(element),
    code: [...element.querySelectorAll('code')].map(node => node.textContent),
    links: [...element.querySelectorAll('a')].map(a => a.target === '_blank' && a.rel === 'noopener' ? a.href : 'wrong target'),
    stray: [...element.querySelectorAll('*')].map(node => node.localName).filter(name => !['p', 'ul', 'ol', 'li', 'code', 'strong', 'a'].includes(name)),
  };
  const description = document.querySelector('.component-description');
  const title = document.querySelector('#component-title').getBoundingClientRect();
  const box = description.getBoundingClientRect();
  return {
    component: document.querySelector('nav [aria-current]').dataset.component,
    description: said(description),
    shown: box.height > 0 && box.y >= title.bottom - 1 && getComputedStyle(description).visibility === 'visible',
    rows: [...document.querySelectorAll('.row-headings > *')].map(row => ({
      id: row.querySelector('h4[data-example]')?.dataset.example,
      children: [...row.children].map(child => child.className.split(' ')[0]),
      text: said(row.querySelector('.row-text')),
      panel: said(row.querySelector('.text-panel')),
    })),
  };
})()`;

async function verifyContent(cdp) {
  await size(cdp, 1440, 900);
  const matches = (actual, text, component) => {
    const want = reading(text, component);
    return !!actual && JSON.stringify([actual.lines, actual.code, actual.links]) === JSON.stringify([want.lines, want.code, want.links]) && !actual.stray.length;
  };
  let explained = 0, silent = 0;
  for (const { id } of entries) {
    await evaluate(cdp, click(`nav [data-component="${id}"]`));
    const page = await evaluate(cdp, spoken);
    check(page.component === id && page.shown && matches(page.description, components[id].description, id),
      `content: ${id}: the description is not shown: ${JSON.stringify(page.description?.lines)}`);
    const rows = rowsOf[id] ?? [];
    check(JSON.stringify(page.rows.map(row => row.id)) === JSON.stringify(rows.map(row => row.id)), `content: ${id}: wrong rows`);
    const texts = rows.length ? expectedTexts(id) : [];
    for (const [index, row] of page.rows.entries()) {
      const text = texts[index];
      if (text) {
        explained++;
        check(matches(row.text, text, id), `content: ${id} ${row.id}: the row reads ${JSON.stringify(row.text?.lines)}`);
        check(matches(row.panel, text, id), `content: ${id} ${row.id}: the panel reads ${JSON.stringify(row.panel?.lines)}`);
      } else {
        silent++;
        check(row.children.join() === 'titled', `content: ${id} ${row.id}: a row without a text shows ${row.children}`);
      }
    }
  }
  check(explained > 0 && silent > 0, 'setup: content: rows with and without a text were not both seen');
  console.log(`content: ${entries.length} descriptions, ${explained} rows with a text, ${silent} without`);
}

// Boxes of everything opening a panel must not move.
const positions = cdp => evaluate(cdp, `(() => {
  const boxes = selector => [...document.querySelectorAll(selector)].map(el => el.getBoundingClientRect().toJSON());
  return { panes: boxes('iframe'), rows: boxes('.row-heading'), head: boxes('.pane-head'), more: boxes('.text-more'),
    inside: [...document.querySelectorAll('iframe')].slice(0, 2).map(f => [...f.contentDocument.querySelectorAll('[data-example]')].map(el => [el.getBoundingClientRect().top, el.offsetHeight])),
    scroll: (s => [s.scrollLeft, s.scrollTop])(document.querySelector('.comparison-scroll')) };
})()`);

// Whether a text is cut is judged from an unclamped copy, not from the viewer.
const measureRows = cdp => evaluate(cdp, `[...document.querySelectorAll('.row-heading')].map(row => {
  const box = row.getBoundingClientRect();
  const out = { id: row.querySelector('h4').dataset.example, top: box.y, height: box.height, wanted: parseFloat(row.style.getPropertyValue('--row-height')) };
  const text = row.querySelector('.row-text');
  if (!text) return out;
  const limit = box.bottom - parseFloat(getComputedStyle(row).paddingBottom);
  const more = row.querySelector('.text-more');
  const copy = text.cloneNode(true);
  copy.classList.remove('cut');
  copy.removeAttribute('style');
  text.after(copy);
  const shownText = text.getBoundingClientRect();
  text.style.display = 'none';
  more.style.display = 'none';
  const full = copy.getBoundingClientRect();
  out.cut = full.bottom > limit + 0.5;
  copy.remove();
  text.style.removeProperty('display');
  more.style.removeProperty('display');
  const view = text.getBoundingClientRect();
  const range = document.createRange();
  range.selectNodeContents(text);
  const lines = [...range.getClientRects()];
  Object.assign(out, {
    textBottom: shownText.bottom, bottom: limit, wide: text.scrollWidth - text.clientWidth,
    clamp: getComputedStyle(text).webkitLineClamp,
    halved: lines.filter(line => line.height && line.top < view.bottom - 3 && line.bottom > view.bottom + 3).length,
    visibleLines: lines.filter(line => line.bottom <= view.bottom + 1).length,
    more: !!more.getClientRects().length, moreBottom: more.getBoundingClientRect().bottom,
    links: [...text.querySelectorAll('a')].map(a => ({ below: [...a.getClientRects()].some(r => r.bottom > view.bottom + 1), tab: a.tabIndex })),
  });
  return out;
})`);

const panelState = (cdp, index) => evaluate(cdp, `(row => {
  const panel = row.querySelector('.text-panel'), more = row.querySelector('.text-more');
  const box = panel.getBoundingClientRect();
  return {
    open: panel.matches(':popover-open'), expanded: more.getAttribute('aria-expanded'), controls: more.getAttribute('aria-controls') === panel.id,
    title: panel.querySelector('.text-panel-title').textContent,
    lines: [...panel.querySelectorAll('p:not(.text-panel-title), li')].map(node => node.textContent),
    box: box.toJSON(), width: document.documentElement.clientWidth, height: innerHeight,
    scrolls: panel.scrollHeight > panel.clientHeight + 1, overflow: getComputedStyle(panel).overflowY,
    wide: panel.scrollWidth - panel.clientWidth, focused: document.activeElement === more,
  };
})(document.querySelectorAll('.row-heading')[${index}])`);

const inside = state => state.box.width > 0 && state.box.x >= 0 && state.box.y >= 0 &&
  state.box.right <= state.width && state.box.bottom <= state.height;
const moreSelector = index => `.row-heading:nth-child(${index + 1}) .text-more`;
const panelSelector = index => `.row-heading:nth-child(${index + 1}) .text-panel`;
const isOpen = (cdp, index) => evaluate(cdp, `document.querySelector('${panelSelector(index)}').matches(':popover-open')`);

async function verifyGeometry(cdp, id, seen) {
  await size(cdp, 1440, 900);
  await cdp.send('Emulation.setScrollbarsHidden', { hidden: false });
  const texts = expectedTexts(id);
  for (const theme of ['light', 'dark']) {
    await evaluate(cdp, click(`[data-theme="${theme}"]`));
    await panesReady(cdp, id, theme);
    for (const viewport of ['desktop', 'narrow']) {
      await evaluate(cdp, click(`button[data-viewport="${viewport}"]`));
      await evaluate(cdp, 'document.fonts.ready.then(() => true)', { awaitPromise: true });
      await settle(cdp);
      const label = `geometry: ${id} ${theme} ${viewport}`;
      const { sideways, gutter } = await evaluate(cdp, `(s => ({ sideways: s.scrollWidth - s.clientWidth, gutter: s.offsetWidth - s.clientWidth }))(document.querySelector('.comparison-scroll'))`);
      // The width check means something only with a scrollbar that takes room.
      assert.ok(gutter > 2, `setup: ${label}: no classic scrollbar`);
      check(viewport !== 'desktop' || sideways <= 0, `${label}: the three panes need ${sideways}px of sideways scrolling`);
      const rows = await measureRows(cdp);
      const before = await positions(cdp);
      for (const [index, row] of rows.entries()) {
        const at = `${label} ${row.id}`;
        check(Math.abs(row.height - row.wanted) <= 0.5 && row.wanted === rowsOf[id][index].height, `${at}: the row is ${row.height}px high, not ${rowsOf[id][index].height}`);
        for (const [pane, list] of before.inside.entries()) {
          const frame = before.panes[pane];
          check(list[index] && Math.abs(frame.y + list[index][0] - row.top) <= 1 && Math.abs(list[index][1] - row.height) <= 1, `${at}: the title cell is not level with pane ${pane}`);
        }
        if (!texts[index]) continue;
        seen[row.cut ? 'cut' : 'whole']++;
        check(row.textBottom <= row.bottom + 0.5 && row.wide <= 0, `${at}: the text leaves its row`);
        check(row.more === row.cut, `${at}: "More" is ${row.more ? 'shown for a whole text' : 'missing for a cut text'}`);
        check(!row.more || row.moreBottom <= row.bottom + 0.5, `${at}: "More" leaves its row`);
        check(!row.halved, `${at}: a line is cut in half`);
        check(!row.cut || (row.clamp !== 'none' && row.visibleLines >= 1), `${at}: the cut text has no ellipsis (line clamp ${row.clamp})`);
        check(row.links.every(link => link.tab === (link.below ? -1 : 0)), `${at}: Tab reaches a hidden link: ${JSON.stringify(row.links)}`);
      }
      await screenshot(cdp, `texts-${id}-${theme}-${viewport}`);
      let shot = false;
      for (const [index, row] of rows.entries()) {
        if (!row.cut || !row.more) continue;
        const at = `${label} ${row.id}`;
        const target = await point(cdp, moreSelector(index));
        check(target.hit, `${at}: "More" is covered`);
        await settle(cdp);
        const closed = await positions(cdp);
        await press(cdp, target);
        await until(() => isOpen(cdp, index), `${at}: a click did not open the panel`, 3000);
        await settle(cdp);
        const state = await panelState(cdp, index);
        check(state.expanded === 'true' && state.controls, `${at}: the button does not say it is expanded`);
        check(JSON.stringify(state.lines) === JSON.stringify(reading(texts[index], id).lines) && state.title.endsWith(rowsOf[id][index].label),
          `${at}: the panel does not show the whole text: ${JSON.stringify(state.lines)}`);
        check(inside(state) && state.wide <= 0 && (!state.scrolls || state.overflow === 'auto'), `${at}: the panel is not all inside the window`);
        check(JSON.stringify(await positions(cdp)) === JSON.stringify(closed), `${at}: opening moved something`);
        if (!shot) await screenshot(cdp, `texts-${id}-${theme}-${viewport}-panel`);
        shot = true;
        await key(cdp, 'Escape', 27);
        await until(async () => !(await isOpen(cdp, index)), `${at}: Escape did not close the panel`, 3000);
        const after = await panelState(cdp, index);
        check(after.expanded === 'false' && after.focused, `${at}: focus did not stay with the button`);
        check(JSON.stringify(await positions(cdp)) === JSON.stringify(closed), `${at}: closing moved something`);
      }
      await evaluate(cdp, `(s => s.scrollTo(0, 0))(document.querySelector('.comparison-scroll'))`);
    }
  }
}

// Keyboard and pointer, on the first cut row of Alert Dialog.
async function verifyInput(cdp) {
  await size(cdp, 1440, 900);
  await panesReady(cdp, 'alert-dialog', 'light');
  await settle(cdp);
  const index = await evaluate(cdp, `[...document.querySelectorAll('.row-heading')].findIndex(row => row.querySelector('.text-more:not([hidden])'))`);
  assert.ok(index >= 0, 'setup: input: no cut row');
  const open = () => isOpen(cdp, index);
  const opened = how => until(open, `input: ${how} did not open the panel`, 3000);
  const closed = how => until(async () => !(await open()), `input: ${how} did not close the panel`, 3000);
  const focused = selector => evaluate(cdp, `document.activeElement === document.querySelector('${selector}')`);

  await evaluate(cdp, `document.querySelectorAll('.row-heading .show-source')[${index}].focus()`);
  for (let tabs = 0; tabs < 4 && !await focused(moreSelector(index)); tabs++) await key(cdp, 'Tab', 9);
  check(await focused(moreSelector(index)), 'input: Tab does not reach "More" after the row\'s code button');
  for (const [how, code, windows, text] of [['Enter', 'Enter', 13, '\r'], ['Space', ' ', 32, ' ']]) {
    await key(cdp, code, windows, text);
    await opened(how);
    await key(cdp, 'Tab', 9);
    check(await focused(panelSelector(index)), `input: Tab does not move from "More" into the panel after ${how}`);
    await key(cdp, 'Escape', 27);
    await closed(`Escape after ${how}`);
    check(await focused(moreSelector(index)), `input: focus does not return to the button after ${how}`);
  }

  for (const [how, where] of [
    ['a click elsewhere', async () => press(cdp, await point(cdp, '.top-bar h1'))],
    ['a click into a pane', async () => press(cdp, await evaluate(cdp, `(box => ({ x: box.right - 30, y: box.y + 30 }))(document.querySelectorAll('iframe')[1].getBoundingClientRect())`))],
    ['a second press on "More"', async () => press(cdp, await point(cdp, moreSelector(index)))],
  ]) {
    await press(cdp, await point(cdp, moreSelector(index)));
    await opened('a click');
    await where();
    await closed(how);
  }

  // A low window: the panel stays inside it and scrolls, also by keyboard.
  await size(cdp, 1440, 260);
  await settle(cdp);
  // Lengthened while closed, as a long stored text would be.
  await evaluate(cdp, `(panel => { for (let i = 0; i < 6; i++) panel.append(panel.lastElementChild.cloneNode(true)); })(document.querySelector('${panelSelector(index)}'))`);
  await press(cdp, await point(cdp, moreSelector(index)));
  await opened('a click in a low window');
  await settle(cdp);
  const state = await panelState(cdp, index);
  check(inside(state) && state.scrolls && state.overflow === 'auto', `input: a long text does not scroll inside the window: ${JSON.stringify(state.box)}`);
  await key(cdp, 'Tab', 9);
  await key(cdp, 'End', 35);
  await until(() => evaluate(cdp, `document.querySelector('${panelSelector(index)}').scrollTop > 0`), 'input: the keyboard does not scroll the panel', 3000);

  // Another component, chosen without a click the panel would see.
  await evaluate(cdp, click('nav [data-component="button"]'));
  check(await evaluate(cdp, `!document.querySelector('.text-panel:popover-open')`), 'input: a panel stays open on another component');
}

// Five components in four browsers: the short ones share one.
const page = (id, run) => withPage(`${base}/index.html?component=${id}`, run, { scrollbars: true });
const seen = { cut: 0, whole: 0 };
const tasks = [
  ['geometry', () => page('field', cdp => verifyGeometry(cdp, 'field', seen))],
  ['geometry', () => page('message-scroller', cdp => verifyGeometry(cdp, 'message-scroller', seen))],
  ['geometry', () => page('button', cdp => verifyGeometry(cdp, 'button', seen))],
  ['geometry', () => page('chart', cdp => verifyGeometry(cdp, 'chart', seen))],
  ['content', () => page('button', verifyContent)],
  ['geometry', () => page('alert-dialog', cdp => verifyGeometry(cdp, 'alert-dialog', seen))],
  ['input', () => page('alert-dialog', verifyInput)],
];

try {
  if (output) await mkdir(output, { recursive: true });
  const queue = tasks.filter(([name]) => process.argv.length <= 2 || process.argv.includes(name));
  const geometry = queue.filter(([name]) => name === 'geometry').length;
  const errors = [];
  // At most four browsers at a time.
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let task; (task = queue.shift());) {
      const [name, run] = task;
      const started = Date.now();
      try {
        await run();
        console.log(`Checked viewer texts ${name} (${Math.round((Date.now() - started) / 1000)}s)`);
      } catch (error) {
        errors.push(error);
        console.log(`  FAIL ${name}: ${error.message}`);
      }
    }
  }));
  if (geometry === 5) check(seen.cut > 0 && seen.whole > 0, `setup: geometry: ${seen.cut} cut and ${seen.whole} whole texts, both are needed`);
  if (errors.length && !keepGoing) throw errors[0];
  if (errors.length || failures.length) process.exitCode = 1;
} finally {
  server.closeAllConnections();
  server.close();
  closeServer();
}
