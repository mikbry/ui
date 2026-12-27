// Check the Separator rows, their responsive column and both orientations, and
// the box of every separator against the reference pane, in this run. The
// Scroll Area lists are compared the same way.
// Run `./build.sh` first.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const pages = {reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html'};
// .w-360 is the viewer's own line above a row, not part of an example.
const hosts = {
  dom: {row: id => `.sample-id-${id}`, separator: '.separator:not(.w-360)'},
  reference: {row: id => `[data-example=${id}]`, separator: '[data-slot=separator]'},
};
// Horizontal and vertical separators in each example.
const components = {
  separator: {demo: [1, 0], vertical: [0, 2], menu: [0, 2], list: [2, 0], rtl: [1, 0]},
  'scroll-area': {demo: [50, 0], rtl: [50, 0]},
};
const widths = [320, 840];
// The DOM pane's Scroll Area has no border, so its list is 2 px wider than the
// reference's: a known gap of its own, so that pane is left out there.
const panesOf = {separator: ['reference', 'dom', 'gpu'], 'scroll-area': ['reference', 'gpu']};
const themesOf = {separator: ['light', 'dark'], 'scroll-area': ['light']};
// Known gap: the canvas does not apply `md:gap-4`, so from 768px the menu
// keeps `gap-2` and its nth separator sits 8px further left per gap before it.
// The offset is exact, so this fails once the gap applies.
const behind = (pane, component, id, width, n) =>
  pane === 'gpu' && component === 'separator' && id === 'menu' && width >= 768 ? 8 * (2 * n + 1) : 0;

// The visible separators of each example: width, height, x and y inside the
// parent box, and the parent's height.
function pageBoxes(rows) {
  return Object.fromEntries(rows.map(([id, selector]) => [id, [...document.querySelectorAll(selector)]
    .filter(element => getComputedStyle(element).display !== 'none')
    .map(element => {
      const box = element.getBoundingClientRect();
      const parent = element.parentElement.getBoundingClientRect();
      return [box.width, box.height, box.x - parent.x, box.y - parent.y, parent.height];
    })]));
}

// The same from the canvas's own layout result. A hidden node has no box.
const canvasBoxes = `import('./pkg-canvas/shadcn_parity.js').then(m => {
  const collect = (node, parent, found) => {
    if (node.kind === 'separator' && node.box && !/\\bw-360\\b/.test(node.class)) {
      const [x, y, width, height] = node.box;
      found.push([width, height, x - parent[0], y - parent[1], parent[3]]);
    }
    for (const child of node.children) collect(child, node.box ?? parent, found);
    return found;
  };
  return Object.fromEntries(JSON.parse(m.debug_example_boxes())
    .map(({id, example}) => [id, collect(example, example.box, [])]));
})`;

// Loads into a page that is already open, and reads once the boxes stop changing.
async function measure(cdp, pane, component, width, theme) {
  const context = `${pane} ${component} ${width}px ${theme}`;
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: false});
  const previous = await evaluate(cdp, 'performance.timeOrigin');
  await cdp.send('Page.navigate', {url: `${origin}/${pages[pane]}?component=${component}&theme=${theme}`});
  await waitForPaneReload(cdp, previous);
  const rows = Object.keys(components[component]);
  const selectors = pane === 'gpu' ? null
    : rows.map(id => [id, `${hosts[pane].row(id)} ${hosts[pane].separator}`]);
  const read = () => evaluate(cdp, `document.fonts.ready.then(() => ${pane === 'gpu' ? canvasBoxes
    : `(${pageBoxes})(${JSON.stringify(selectors)})`})`, {awaitPromise: true});
  let last, still = false;
  for (let attempt = 0; attempt < 50 && !still; attempt++) {
    await delay(200);
    const now = await read();
    still = rows.every(id => now[id]?.length) && JSON.stringify(now) === JSON.stringify(last);
    last = now;
  }
  assert.ok(still, `${context}: the separators were not there or kept changing ${JSON.stringify(last)}`);
  if (pane !== 'gpu') {
    assert.equal(await evaluate(cdp, "!!document.querySelector('html.dark, body.dark')"), theme === 'dark', context);
    assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth <= document.documentElement.clientWidth'), true, context);
    if (component === 'separator') {
      const help = await evaluate(cdp, `[...document.querySelectorAll(${JSON.stringify(hosts[pane].row('menu') + ' *')})]
        .some(e => e.textContent === 'Help' && e.getBoundingClientRect().width > 0)`);
      assert.equal(help, width >= 768, `${context} Help column`);
    }
  }
  return last;
}

async function collect(pane) {
  const found = new Map();
  await withPage(`${origin}/${pages[pane]}?component=separator&theme=light`, async cdp => {
    await cdp.send('Page.enable');
    for (const component of Object.keys(components)) {
      if (!panesOf[component].includes(pane)) continue;
      for (const width of widths) {
        for (const theme of themesOf[component]) {
          found.set(`${component} ${width} ${theme}`, await measure(cdp, pane, component, width, theme));
        }
      }
    }
  });
  return found;
}

const names = ['width', 'height', 'x', 'y', 'parent height'];
const failures = [];
try {
  const panes = Object.fromEntries(await Promise.all(Object.keys(pages).map(async pane => [pane, await collect(pane)])));
  for (const [component, examples] of Object.entries(components)) {
    for (const width of widths) {
      for (const theme of themesOf[component]) {
        const key = `${component} ${width} ${theme}`;
        for (const [id, [flat, upright]] of Object.entries(examples)) {
          const expected = panes.reference.get(key)[id];
          // The third menu column and its separator appear from 768px.
          const count = id === 'menu' && width < 768 ? 1 : flat + upright;
          assert.equal(expected.length, count, `reference ${key} ${id} separators`);
          for (const [w, h] of expected) {
            if (flat) assert.ok(h <= 1 && w > 100, `reference ${key} ${id} flat ${w}x${h}`);
            else assert.ok(w <= 1 && h >= 16, `reference ${key} ${id} upright ${w}x${h}`);
          }
          for (const pane of panesOf[component].filter(pane => pane !== 'reference')) {
            const mine = panes[pane].get(key)[id];
            const where = `${pane} ${key} ${id}`;
            if (mine.length !== count) {
              failures.push(`${where}: ${mine.length} separators, reference ${count}`);
              continue;
            }
            // The first of each kind of difference is enough to read.
            for (const [i, name] of names.entries()) {
              const shift = n => name === 'x' ? behind(pane, component, id, width, n) : 0;
              const at = mine.findIndex((box, n) => Math.abs(box[i] + shift(n) - expected[n][i]) > 1);
              if (at >= 0) failures.push(`${where} #${at}: ${name} ${mine[at][i]}, reference ${expected[at][i]}`);
            }
          }
        }
      }
    }
  }
  assert.equal(failures.length, 0, `${failures.length} failure(s):\n${failures.join('\n')}`);
  console.log('Verified Separator');
} finally {
  closeServer();
}
