// Compare the line height of every matched text with the viewer reference, and
// where asked its font size, by geometry and painted text data: a software
// WebGPU adapter returns blank captures.
// Usage: node verify-text-line-height.mjs [component...]
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

// component: fewest texts that must be matched. `boxes` also compares the top
// (and the height, if the pane reports the same box) of every box of that slot,
// so one extra pixel per line shows up in everything below it. `sizes` also
// compares the font size, since a pane can get a line right and the size wrong.
// `languages` reads the `rtl` row again in each, and `sized` reads the DOM pane
// again with larger text on the page: the viewer's 14px there would otherwise
// stand in for the size a container has to pass on.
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
  // The pages open in Arabic.
  separator: { matched: 19, sizes: true, languages: { he: 3 }, sized: [16, 20] },
};
const panes = { gpu: 'webgpu.html', dom: 'mikui.html' };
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
      return [{ text: nodes.map(node => node.nodeValue).join(' '), line, lines, size: parseFloat(style.fontSize) }];
    });
  }
  return out;
};
// The font size and height of every text under a container with a text size,
// with each of `bodies` as the page's text size.
const sizedTexts = (rows, bodies) => {
  const own = document.body.style.fontSize;
  const found = [null, ...bodies].map(body => {
    document.body.style.fontSize = body ? body + 'px' : own;
    return {
      body: parseFloat(getComputedStyle(document.body).fontSize),
      texts: rows.flatMap(id => [...document.querySelectorAll(`.sample-id-${id} *`)].flatMap(el => {
        if (!el.parentElement.closest('.text-xs, .text-sm, .text-base, .text-lg')
          || ![...el.childNodes].some(node => node.nodeType === 3 && node.nodeValue.trim())) return [];
        return [`${id} "${el.textContent.slice(0, 40)}": ${getComputedStyle(el).fontSize}, ${+el.getBoundingClientRect().height.toFixed(2)}px tall`];
      })),
    };
  });
  document.body.style.fontSize = own;
  return found;
};
// A pane must keep every height when its page sets another line height.
const pageHeights = rows => Object.fromEntries([1, 1.5, 2].map(line => {
  document.body.style.lineHeight = line;
  return [line, rows.flatMap(id => [...document.querySelectorAll(`.sample-id-${id} *`)].map(el =>
    [id, el.tagName, el.className?.baseVal ?? el.className, +el.getBoundingClientRect().height.toFixed(2)].join('|')))];
}));
const normal = text => text.trim().replace(/\s+/g, ' ');

async function read(component, page, script, language) {
  const rows = JSON.parse(await readFile(new URL(`./viewer-${component}-rows.json`, import.meta.url)));
  const height = rows.reduce((sum, row) => sum + row.height, 0);
  let result;
  const query = `component=${component}` + (language ? `&lang=${language}` : '');
  await withPage(`http://127.0.0.1:${port}/${page}?${query}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 640, height, deviceScaleFactor: 1, mobile: false });
    await evaluate(cdp, 'document.fonts.ready.then(() => new Promise(done => setTimeout(done, 350)))', { awaitPromise: true });
    result = await evaluate(cdp, script(rows), { awaitPromise: true });
  });
  return { rows, result };
}

const dom = (slot, sized = []) => rows => `({texts: (${collect})(${JSON.stringify(rows.map(row => row.id))}),
  boxes: (${boxesOf})(${JSON.stringify(slot)}),
  sized: (${sizedTexts})(${JSON.stringify(rows.map(row => row.id))}, ${JSON.stringify(sized)}),
  pages: (${pageHeights})(${JSON.stringify(rows.map(row => row.id))})})`;
// The elements have the laid-out heights, the painted texts the font sizes.
const canvas = (slot, sizes) => () => `import('./pkg-canvas/shadcn_parity.js').then(m => ({
  texts: JSON.parse(m.debug_example_elements()),
  painted: ${sizes ? 'JSON.parse(m.debug_texts())' : '[]'},
  boxes: ${slot === 'accordion-trigger' ? 'JSON.parse(m.debug_disclosures())'
    : `JSON.parse(m.debug_example_controls()).filter(el => el.kind === ${JSON.stringify(slot)})`},
}))`;
const failures = [];
try {
  for (const [component, { matched, boxes, heights, sizes, sized, languages = {}, skip = [], ...own }] of Object.entries(components)) {
    if (chosen.length && !chosen.includes(component)) continue;
    const readAll = language => Promise.all([
      read(component, 'viewer-reference/index.html', dom(boxes), language),
      ...Object.entries(panes).map(([pane, page]) =>
        read(component, page, pane === 'gpu' ? canvas(boxes, sizes) : dom(boxes, sized), language)),
    ]);
    const [[reference, ...drawn], ...others] = await Promise.all([undefined, ...Object.keys(languages)].map(readAll));
    // Compare the texts of the rows that `wants` picks, and count them.
    const compare = (pane, reference, result, label, wants) => {
      let top = 0, pairs = 0;
      for (const { id, height } of reference.rows) {
        const actual = pane !== 'gpu' ? result.texts[id] : result.texts
          .filter(el => el.kind === 'text' && el.y >= top && el.y < top + height)
          .map(el => {
            const near = sizes && result.painted.filter(text => text.text === el.text && Math.abs(text.y - el.y) < 2
              && Math.abs(text.x - el.x) < 2);
            return { text: el.text, height: el.height, size: near?.[0]?.size };
          });
        top += height;
        if (!wants(id) || skip.includes(id) || own[pane]?.rows?.includes(id)) continue;
        for (const text of new Set(reference.result.texts[id].map(el => normal(el.text)))) {
          const expected = reference.result.texts[id].filter(el => normal(el.text) === text);
          const matches = actual.filter(el => normal(el.text) === text);
          if (expected.length !== matches.length) continue;
          expected.forEach((want, index) => {
            const got = matches[index];
            const wanted = want.line * want.lines, found = got.height ?? got.line * got.lines;
            pairs += 1;
            const where = `${component}/${id} ${label} "${text.slice(0, 40)}"`;
            if (Math.abs(wanted - found) > 0.3)
              failures.push(`${where}: ${want.lines} line(s) of ${want.line}px are ${wanted}px in the reference, ${found}px here`);
            if (sizes && !(Math.abs(want.size - got.size) <= 0.1))
              failures.push(`${where}: ${want.size}px type in the reference, ${got.size}px here`);
          });
        }
      }
      return pairs;
    };
    for (const [index, pane] of Object.keys(panes).entries()) {
      const { result } = drawn[index];
      const before = failures.length;
      const pairs = compare(pane, reference, result, pane, () => true);
      Object.entries(languages).forEach(([language, least], at) => {
        const [theirs, ...ours] = others[at];
        const found = compare(pane, theirs, ours[index].result, `${pane} ${language}`, id => id === 'rtl');
        if (found < least) failures.push(`${component} ${pane} ${language}: only ${found} texts matched, expected at least ${least}`);
      });
      if (pane === 'dom' && sized) {
        const [asIs, ...larger] = result.sized;
        if (asIs.texts.length < matched) failures.push(`${component} ${pane}: only ${asIs.texts.length} texts under a sized container`);
        larger.forEach(({ body, texts }, at) => {
          if (body !== sized[at]) failures.push(`${component} ${pane}: the page's text is ${body}px, not ${sized[at]}px`);
          const changed = asIs.texts.flatMap((want, index) => want === texts[index] ? [] : [`${want} -> ${texts[index].split(': ').at(-1)}`]);
          if (changed.length) failures.push(`${component} ${pane}: a page with ${sized[at]}px text changes ${changed.length} texts: ${changed.slice(0, 4).join('; ')}`);
        });
      }
      const wantedBoxes = reference.result.boxes;
      if (boxes && (!wantedBoxes.length || wantedBoxes.length !== result.boxes.length))
        failures.push(`${component} ${pane}: ${result.boxes.length} ${boxes} boxes, ${wantedBoxes.length} in the reference`);
      else if (boxes) wantedBoxes.forEach((want, index) => {
        const got = result.boxes[index];
        let end = 0;
        const row = reference.rows.find(({ height }) => want.y < (end += height)).id;
        if (own[pane]?.boxes?.includes(row)) return;
        const where = `${component}/${row} ${pane} ${boxes} ${index + 1}`;
        if (Math.abs(want.y - got.y) > 0.6)
          failures.push(`${where}: starts at ${want.y}px in the reference, ${got.y}px here`);
        const tall = pane === 'gpu' ? want.withDivider : want.height;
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
