// The DOM pane's parts against the positions measured on the reference: every
// case of <data>.json, loaded at its size, relative to its first part.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { evaluate, port, withPage } from '../measure-input-text.mjs';
import { fill } from './measure.mjs';

// How far a box may be from the measured one, in CSS pixels.
const NEAR = 0.5;

// Runs in the page.
function read(parts) {
  const rect = element => {
    const { x, y, width, height } = element.getBoundingClientRect();
    return { x, y, width, height };
  };
  return Object.fromEntries(Object.entries(parts).map(([name, selector]) => [name, Array.isArray(selector)
    ? [...document.querySelectorAll(selector[0])].map(rect) : rect(document.querySelector(selector))]));
}

// Differences as lines, and the number of cases compared.
export async function verifyPositions(system, folder, { data, parts, exactly = {} }) {
  const json = file => JSON.parse(readFileSync(join(folder, file), 'utf8'));
  const { cases } = json(`${data}.json`);
  const config = json(`${data}.cases.json`);
  const names = Object.keys(parts);
  const relative = found => {
    const origin = found[names[0]];
    return names.flatMap(name => [found[name]].flat().map((box, i) => [`${name}${Array.isArray(found[name]) ? ` ${i}` : ''}`,
      { x: box.x - origin.x, y: box.y - origin.y, width: box.width, height: box.height }]));
  };
  const differences = [];
  let compared = 0;
  await Promise.all(Object.keys(system.directions).map(dir => {
    const mine = cases.filter(one => one.dir === dir);
    const start = `http://127.0.0.1:${port}/mikui.html?component=${config.page}`;
    return withPage(start, async cdp => {
      await cdp.send('Emulation.setDeviceMetricsOverride', { ...config.viewport, deviceScaleFactor: 1, mobile: false });
      for (const one of mine) {
        const url = new URL(fill(system.url, { component: config.page, ...system.themes[config.theme], ...system.directions[dir] }),
          `http://127.0.0.1:${port}/`);
        url.pathname = '/mikui.html';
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
        const ours = relative(await evaluate(cdp, `(${read})(${JSON.stringify(parts)})`));
        const theirs = relative(one);
        const at = `${one.values} ${one.orientation} ${one.width ?? one.height} ${dir}`;
        compared++;
        if (ours.length !== theirs.length) differences.push(`${at}: expected ${theirs.length} parts, found ${ours.length}`);
        theirs.forEach(([name, want], i) => {
          const found = ours[i]?.[1];
          if (found && Object.keys(want).some(side => !(Math.abs(want[side] - found[side]) <= NEAR))) {
            differences.push(`${at} ${name}: expected ${JSON.stringify(want)}, found ${JSON.stringify(found)}`);
          }
        });
      }
    });
  }));
  return { differences, compared, cases: cases.length };
}
