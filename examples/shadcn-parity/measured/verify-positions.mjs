// A pane's parts against the positions measured on the reference: every case of
// <data>.json, loaded at its size, relative to its first part. "parts" names the
// DOM pane's elements; on the WebGPU pane they are the parts of the same names
// that the canvas export named by "painted" reports. With "boxes" a part is
// where it is laid out; else one that nothing is painted for has no size.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API } from '../canvas-paint.mjs';
import { evaluate, port, withPage } from '../measure-input-text.mjs';
import { fill } from './measure.mjs';

// How far a box may be from the measured one, in CSS pixels.
const NEAR = 0.5;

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
  const rect = (part, painted) => {
    if (!part) return null;
    const { box: [x, y, width, height], shapes } = part;
    // What has a size is painted at its box.
    const drawn = boxes || !painted || !width || !height || shapes.some(shape => shape.fill?.[3] > 0
      && shape.rect.every((v, i) => Math.abs(v - [x, y, width, height][i]) <= 0.05));
    return drawn ? { x, y, width, height } : { x, y, width: 0, height: 0 };
  };
  return Object.fromEntries(names.map(name => [name, Array.isArray(found[name])
    ? found[name].map(part => rect(part, true)) : rect(found[name], name !== 'control')]));
}

// Differences as lines, and the number of cases compared. Each browser is
// opened under the caller's limit.
export async function verifyPositions(system, folder, { data, parts, painted, boxes = false, exactly = {} }, renderer, pooled) {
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
  let compared = 0;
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
        const at = [...config.query.filter(key => key in one).map(key => `${key}=${one[key]}`), dir].join(' ');
        compared++;
        // Absent on both sides is no difference; on one side it is.
        for (const name of new Set([...theirs.keys(), ...ours.keys()])) {
          const want = theirs.get(name), found = ours.get(name);
          if (!want && !found) continue;
          if (!want || !found || Object.keys(want).some(side => !(Math.abs(want[side] - found[side]) <= NEAR))) {
            differences.push(`${at} ${name}: expected ${JSON.stringify(want ?? null)}, found ${JSON.stringify(found ?? null)}`);
          }
        }
      }
    }));
  }));
  return { differences, compared, cases: cases.length };
}
