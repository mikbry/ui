// Compare the line height of every matched text with the viewer reference, by
// geometry: a software WebGPU adapter returns blank captures.
// Usage: node verify-text-line-height.mjs [component...]
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

// component: fewest texts that must be matched. `boxes` also compares the top
// (and the height, if the pane reports the same box) of every box of that slot,
// so one extra pixel per line shows up in everything below it.
const components = {
  // The DOM card has a 1px border where the reference draws a ring.
  accordion: { matched: 8, boxes: 'accordion-trigger', heights: true, dom: { boxes: ['card'] } },
  alert: { matched: 14, boxes: 'alert', heights: true },
  item: { matched: 30 },
  card: { matched: 15 },
  // Its headings are legends and its description is split around a link.
  field: { matched: 30, skip: ['group'] },
  // Its DOM description is wider and fits on one line.
  empty: { matched: 14, dom: { rows: ['background'] } },
  'data-table': { matched: 8 },
};
const panes = { gpu: 'webgpu.html', dom: 'mikui.html' };
// The canvas has its own Arabic face and the reference the system's, so a text
// can wrap to another number of lines: count whole lines there, also in the
// height of a box and in its distance from the first box of the row.
const wrapsApart = (pane, id) => pane === 'gpu' && id === 'rtl';
const chosen = process.argv.slice(2);
for (const id of chosen) assert.ok(components[id], 'unknown component ' + id);

const boxesOf = slot => [...document.querySelectorAll(`[data-slot="${slot}"]`)]
  .map(el => {
    const { x, y, height } = el.getBoundingClientRect();
    // The canvas counts the divider under a closed item in its trigger.
    const item = el.getAttribute('aria-expanded') === 'false' && el.closest('[data-slot="accordion-item"]');
    return { x, y, height, withDivider: item ? item.getBoundingClientRect().height : height };
  });
const collect = rows => {
  const out = {};
  for (const id of rows) {
    const row = document.querySelector(`[data-example="${id}"], .sample-id-${id}`);
    out[id] = [...row.querySelectorAll('*')].flatMap(el => {
      const nodes = [...el.childNodes].filter(node => node.nodeType === 3 && node.nodeValue.trim());
      const style = getComputedStyle(el);
      const line = parseFloat(style.lineHeight);
      // Button text has the line of the button recipe, in a fixed height.
      if (!nodes.length || el.closest('.btn') || !line || style.visibility !== 'visible') return [];
      const rects = nodes.flatMap(node => {
        const range = document.createRange();
        range.selectNodeContents(node);
        return [...range.getClientRects()].filter(rect => rect.width > 0.5);
      });
      if (!rects.length) return [];
      const lines = new Set(rects.map(rect => Math.round(rect.top / 4))).size;
      return [{ text: nodes.map(node => node.nodeValue).join(' '), line, lines }];
    });
  }
  return out;
};
// A pane must keep every height when its page sets another line height.
const pageHeights = rows => Object.fromEntries([1, 1.5, 2].map(line => {
  document.body.style.lineHeight = line;
  return [line, rows.flatMap(id => [...document.querySelectorAll(`.sample-id-${id} *`)].map(el =>
    [id, el.tagName, el.className?.baseVal ?? el.className, +el.getBoundingClientRect().height.toFixed(2)].join('|')))];
}));
const normal = text => text.trim().replace(/\s+/g, ' ');

async function read(component, page, script) {
  const rows = JSON.parse(await readFile(new URL(`./viewer-${component}-rows.json`, import.meta.url)));
  const height = rows.reduce((sum, row) => sum + row.height, 0);
  let result;
  await withPage(`http://127.0.0.1:${port}/${page}?component=${component}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 640, height, deviceScaleFactor: 1, mobile: false });
    await evaluate(cdp, 'document.fonts.ready.then(() => new Promise(done => setTimeout(done, 350)))', { awaitPromise: true });
    result = await evaluate(cdp, script(rows), { awaitPromise: true });
  });
  return { rows, result };
}

const dom = slot => rows => `({texts: (${collect})(${JSON.stringify(rows.map(row => row.id))}),
  boxes: (${boxesOf})(${JSON.stringify(slot)}),
  pages: (${pageHeights})(${JSON.stringify(rows.map(row => row.id))})})`;
const canvas = slot => () => `import('./pkg-canvas/shadcn_parity.js').then(m => ({
  texts: JSON.parse(m.debug_example_elements()),
  boxes: ${slot === 'accordion-trigger' ? 'JSON.parse(m.debug_disclosures())'
    : `JSON.parse(m.debug_example_controls()).filter(el => el.kind === ${JSON.stringify(slot)})`},
}))`;
const failures = [];
try {
  for (const [component, { matched, boxes, heights, skip = [], ...own }] of Object.entries(components)) {
    if (chosen.length && !chosen.includes(component)) continue;
    const [reference, ...drawn] = await Promise.all([
      read(component, 'viewer-reference/index.html', dom(boxes)),
      ...Object.entries(panes).map(([pane, page]) => read(component, page, (pane === 'gpu' ? canvas : dom)(boxes))),
    ]);
    for (const [index, pane] of Object.keys(panes).entries()) {
      const { result } = drawn[index];
      let top = 0, pairs = 0;
      const before = failures.length, firstBox = {};
      for (const { id, height } of reference.rows) {
        const actual = pane !== 'gpu' ? result.texts[id] : result.texts
          .filter(el => el.kind === 'text' && el.y >= top && el.y < top + height)
          .map(el => ({ text: el.text, height: el.height }));
        top += height;
        if (skip.includes(id) || own[pane]?.rows?.includes(id)) continue;
        for (const text of new Set(reference.result.texts[id].map(el => normal(el.text)))) {
          const expected = reference.result.texts[id].filter(el => normal(el.text) === text);
          const matches = actual.filter(el => normal(el.text) === text);
          if (expected.length !== matches.length) continue;
          expected.forEach((want, index) => {
            const got = matches[index];
            const wanted = want.line * want.lines, found = got.height ?? got.line * got.lines;
            pairs += 1;
            const where = `${component}/${id} ${pane} "${text.slice(0, 40)}"`;
            const lines = Math.max(1, Math.round(found / want.line));
            if (Math.abs((wrapsApart(pane, id) ? lines * want.line : wanted) - found) > 0.3)
              failures.push(`${where}: ${want.lines} line(s) of ${want.line}px are ${wanted}px in the reference, ${found}px here`);
          });
        }
      }
      const wantedBoxes = reference.result.boxes;
      if (boxes && (!wantedBoxes.length || wantedBoxes.length !== result.boxes.length))
        failures.push(`${component} ${pane}: ${result.boxes.length} ${boxes} boxes, ${wantedBoxes.length} in the reference`);
      else if (boxes) wantedBoxes.forEach((want, index) => {
        const got = result.boxes[index];
        let end = 0;
        const row = reference.rows.find(({ height }) => want.y < (end += height)).id;
        if (own[pane]?.boxes?.includes(row)) return;
        const apart = wrapsApart(pane, row);
        const where = `${component}/${row} ${pane} ${boxes} ${index + 1}`;
        const line = reference.result.texts[row][0].line;
        const whole = (want, got) => apart ? want + Math.round((got - want) / line) * line : want;
        const first = apart ? firstBox[row] ??= { want: want.y, got: got.y } : { want: 0, got: 0 };
        const start = whole(want.y - first.want, got.y - first.got);
        if (Math.abs(start - (got.y - first.got)) > 0.6)
          failures.push(`${where}: starts at ${start}px in the reference, ${got.y - first.got}px here${apart ? ', from the first box' : ''}`);
        const wanted = pane === 'gpu' ? want.withDivider : want.height;
        const tall = whole(wanted, got.height);
        if (heights && Math.abs(tall - got.height) > 0.6)
          failures.push(`${where}: ${tall}px tall in the reference, ${got.height}px here`);
      });
      for (const line of pane === 'dom' ? [1, 2] : []) {
        const [expected, actual] = [result.pages[1.5], result.pages[line]];
        const changed = expected.flatMap((want, index) => want === actual[index] ? [] : [`${want} -> ${actual[index].split('|').at(-1)}`]);
        if (changed.length) failures.push(`${component} ${pane}: a page with line-height ${line} changes ${changed.length} heights: ${changed.slice(0, 4).join('; ')}`);
      }
      if (pairs < matched) failures.push(`${component} ${pane}: only ${pairs} texts matched, expected at least ${matched}`);
      console.log(`${component} ${pane}: ${pairs} texts matched, ${failures.length - before} failure(s)`);
    }
  }
} finally {
  closeServer();
}
assert.equal(failures.length, 0, '\n' + failures.join('\n'));
