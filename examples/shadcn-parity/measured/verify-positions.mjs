// A pane's parts against the positions measured on the reference: every case of
// <data>.json, loaded at its size, relative to its first part. "parts" names the
// DOM pane's elements; on the WebGPU pane they are the parts of the same names
// that the canvas export named by "painted" reports. With "boxes" a part is
// where it is laid out; else one that nothing is painted for has no size. The
// canvas has no inline box around a text: of the parts in "centred" it compares
// the start, the width and the middle.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API } from '../canvas-paint.mjs';
import { evaluate, port, withPage } from '../measure-input-text.mjs';
import { fill } from './measure.mjs';

// How far a box may be from the measured one, in CSS pixels.
const NEAR = 0.5;

// "ours" lists the boxes that ours mirrors on purpose in one direction: they
// are expected at the mirror, in the first part, of the other direction's.
// Whether `ours` mirrors this box, which is as measured in the other direction.
function mirrors(entry, name, box, one, other, origin) {
  if (name.split(' ')[0] !== entry.part || Object.entries(entry.when ?? {}).some(([key, value]) => one[key] !== value)) return false;
  if (!entry.startOf) return true;
  // A text that starts its holder, not one that ends it.
  return [other[entry.startOf]].flat().some(holder => {
    const x = holder.x - origin.x, y = holder.y - origin.y;
    return box.x >= x && box.x + box.width <= x + holder.width && box.y >= y && box.y + box.height <= y + holder.height
      && box.x - x <= x + holder.width - box.x - box.width + NEAR;
  });
}

// Runs in the page.
function read(parts) {
  // A part that the page does not have is null.
  const rect = element => {
    if (!element) return null;
    const { x, y, width, height } = element.getBoundingClientRect();
    return { x, y, width, height };
  };
  return Object.fromEntries(Object.entries(parts).map(([name, selector]) => [name, Array.isArray(selector)
    ? [...document.querySelectorAll(selector[0])].map(rect) : rect(document.querySelector(selector))]));
}

// Runs in the canvas page.
async function readPainted(api, report, names, boxes) {
  const [found] = JSON.parse(api[report]());
  // A text's node is as wide as its column: its box is that of its lines.
  const lines = names.includes('texts') && api.debug_texts ? JSON.parse(api.debug_texts()) : [];
  const inked = part => {
    const [x, y, width, height] = part.box;
    const text = lines.find(one => [[one.x, x], [one.y, y], [one.width, width], [one.height, height]]
      .every(([a, b]) => Math.abs(a - b) <= 0.5));
    if (!text?.lines.length) return part;
    const left = Math.min(...text.lines.map(line => line[1]));
    return { box: [left, y, Math.max(...text.lines.map(line => line[2])) - left, height] };
  };
  const rect = (part, painted) => {
    if (!part) return null;
    const { box: [x, y, width, height], shapes } = part;
    // What has a size is painted at its box; a part reported without shapes
    // paints nothing of its own.
    const drawn = boxes || !painted || !shapes || !width || !height || shapes.some(shape => shape.fill?.[3] > 0
      && shape.rect.every((v, i) => Math.abs(v - [x, y, width, height][i]) <= 0.05));
    return drawn ? { x, y, width, height } : { x, y, width: 0, height: 0 };
  };
  return Object.fromEntries(names.map(name => [name, Array.isArray(found[name])
    ? found[name].map(part => rect(name === 'texts' ? inked(part) : part, true)) : rect(found[name], name !== 'control')]));
}

// Differences as lines, and the number of cases compared. Each browser is
// opened under the caller's limit.
export async function verifyPositions(system, folder, { data, parts, painted, boxes = false, centred = [], exactly = {}, ours: mirrored = [] }, renderer, pooled) {
  const used = new Set();
  const pane = renderer === 'dom' ? 'mikui.html' : 'webgpu.html';
  const json = file => JSON.parse(readFileSync(join(folder, file), 'utf8'));
  const { cases } = json(`${data}.json`);
  const config = json(`${data}.cases.json`);
  const names = Object.keys(parts);
  const relative = found => {
    const origin = found[names[0]];
    // A part that is not there is null.
    return new Map(names.flatMap(name => [found[name]].flat().map((box, i) => [`${name}${Array.isArray(found[name]) ? ` ${i}` : ''}`,
      box && origin && { x: box.x - origin.x, y: box.y - origin.y, width: box.width, height: box.height }])));
  };
  const differences = [];
  let compared = 0, largest = 0;
  await Promise.all(Object.keys(system.directions).map(dir => {
    const mine = cases.filter(one => one.dir === dir);
    const start = `http://127.0.0.1:${port}/${pane}?component=${config.page}`;
    return pooled(() => withPage(start, async cdp => {
      await cdp.send('Emulation.setDeviceMetricsOverride', { ...config.viewport, deviceScaleFactor: 1, mobile: false });
      for (const one of mine) {
        const url = new URL(fill(system.url, { component: config.page, ...system.themes[config.theme], ...system.directions[dir] }),
          `http://127.0.0.1:${port}/`);
        url.pathname = `/${pane}`;
        for (const key of config.query) if (key in one) url.searchParams.set(key, one[key]);
        // A value the reference keeps off its step, which ours snaps.
        for (const [key, [from, to]] of Object.entries(exactly)) {
          if (one[key] === from) url.searchParams.set(key, to);
        }
        await cdp.send('Page.navigate', { url: 'about:blank' });
        await cdp.send('Page.navigate', { url: url.href });
        const ready = `location.href === ${JSON.stringify(url.href)} && document.documentElement?.dataset.smoke === 'pass'`;
        for (let attempt = 0; !await evaluate(cdp, ready).catch(() => false); attempt++) {
          if (attempt === 1200) throw new Error(`${url.href} did not load`);
          await delay(25);
        }
        await evaluate(cdp, 'document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))', { awaitPromise: true });
        const ours = relative(renderer === 'dom' ? await evaluate(cdp, `(${read})(${JSON.stringify(parts)})`)
          : await evaluate(cdp, `(async () => (${readPainted})(${CANVAS_API}, ${JSON.stringify(painted)}, ${JSON.stringify(names)}, ${boxes}))()`, { awaitPromise: true }));
        const theirs = relative(one);
        for (const entry of mirrored.filter(entry => entry.dir === dir)) {
          const other = cases.find(c => c.dir !== dir && config.query.every(key => c[key] === one[key]));
          const first = theirs.get(names[0]);
          for (const [name, box] of relative(other)) {
            if (!box || !mirrors(entry, name, box, one, other, other[names[0]])) continue;
            theirs.set(name, { ...box, x: first.width - box.x - box.width });
            used.add(entry);
          }
        }
        const at = [...config.query.filter(key => key in one).map(key => `${key}=${one[key]}`), dir].join(' ');
        compared++;
        // Absent on both sides is no difference; on one side it is.
        for (const name of new Set([...theirs.keys(), ...ours.keys()])) {
          const want = theirs.get(name), found = ours.get(name);
          if (!want && !found) continue;
          const halved = renderer === 'webgpu' && centred.includes(name.split(' ')[0]);
          const compare = box => halved ? { x: box.x, width: box.width, middle: box.y + box.height / 2 } : box;
          const [a, b] = [want && compare(want), found && compare(found)];
          if (want && found) largest = Math.max(largest, ...Object.keys(a).map(side => Math.abs(a[side] - b[side])));
          if (!want || !found || Object.keys(a).some(side => !(Math.abs(a[side] - b[side]) <= NEAR))) {
            differences.push(`${at} ${name}: expected ${JSON.stringify(want ?? null)}, found ${JSON.stringify(found ?? null)}`);
          }
        }
      }
    }));
  }));
  for (const entry of mirrored.filter(entry => !used.has(entry))) {
    differences.push(`ours mirrors no box of ${entry.part} in ${entry.dir}`);
  }
  return { differences, compared, largest, cases: cases.length, mirrored, centred: renderer === 'webgpu' ? centred : [] };
}
