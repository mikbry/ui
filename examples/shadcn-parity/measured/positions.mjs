// Where an open panel ends up, read on the live reference: the inputs and the
// expected results for a placement function.
//
//   node positions.mjs <system> <name> [--check] [--dir <folder>]
//
// Reads <name>.cases.json: the page, the parts to read and the values of each
// input. Writes <name>.json beside it. --check fails if that file would change.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { fill, open } from './measure.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));

// Runs in the page: the rectangle of the one element of each selector, or null,
// how far each box is scrolled and on which side the panel says it is.
function read(parts, scrolled, panel) {
  const one = selector => {
    const found = document.querySelectorAll(selector);
    if (found.length > 1) throw new Error(`${selector} matches ${found.length} elements`);
    return found[0];
  };
  const round = number => Number(number.toFixed(2)) + 0;
  return {
    ...Object.fromEntries(Object.entries(parts).map(([name, selector]) => {
      const box = one(selector)?.getBoundingClientRect();
      return [name, box ? { x: round(box.x), y: round(box.y), width: round(box.width), height: round(box.height) } : null];
    })),
    scroll: Object.fromEntries(Object.entries(scrolled).map(([name, selector]) => [name, round(one(selector).scrollTop)])),
    side: one(panel).dataset.side,
    viewport: { width: document.documentElement.clientWidth, height: document.documentElement.clientHeight },
  };
}

async function measure(systemName, name, directory) {
  const json = file => JSON.parse(readFileSync(join(directory, systemName, file), 'utf8'));
  const system = json('system.json');
  const config = json(`${name}.cases.json`);
  const { closeServer, evaluate, port, withPage } = await import('../measure-input-text.mjs');
  let inputs = [{}];
  for (const [input, values] of Object.entries(config.inputs)) {
    inputs = inputs.flatMap(one => values.map(value => ({ ...one, [input]: value })));
  }
  const address = (input, dir) => {
    const url = new URL(fill(system.url, { component: config.page, ...system.themes[config.theme], ...system.directions[dir] }),
      `http://127.0.0.1:${port}/`);
    for (const key of config.query) url.searchParams.set(key, input[key]);
    return url.href;
  };
  const settled = 'document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))';
  // One browser for each direction, and a fresh page for each case.
  const column = dir => {
    const found = [];
    return withPage(address(inputs[0], dir), async cdp => {
      await cdp.send('Emulation.setDeviceMetricsOverride', { ...config.viewport, deviceScaleFactor: 1, mobile: false });
      await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] });
      await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
      for (const input of inputs) {
        const url = address(input, dir);
        await cdp.send('Page.navigate', { url: 'about:blank' });
        await cdp.send('Page.navigate', { url });
        for (let attempt = 0; ; attempt++) {
          if (await evaluate(cdp, `location.href === ${JSON.stringify(url)} && document.documentElement?.dataset.smoke === 'pass'`)) break;
          if (attempt === 400) throw new Error(`${url} did not load`);
          await new Promise(done => setTimeout(done, 25));
        }
        await evaluate(cdp, `${settled}.then(() => Object.assign(document.querySelector(${JSON.stringify(config.placed)}).style,
          ${JSON.stringify(config.places[input.place])}))`, { awaitPromise: true });
        await evaluate(cdp, settled, { awaitPromise: true });
        await open(cdp, evaluate, { press: config.parts[config.press], panel: config.parts[config.panel] });
        // The animation is over, and the panel has done what it does after it.
        await evaluate(cdp, `Promise.all(document.getAnimations().map(a => a.finished)).then(() => ${settled})`, { awaitPromise: true });
        found.push({ ...input, dir, ...await evaluate(cdp,
          `(${read})(...${JSON.stringify([config.parts, config.scrolled, config.parts[config.panel]])})`) });
      }
    }).then(() => found);
  };
  try {
    const columns = await Promise.all(Object.keys(system.directions).map(column));
    // One case per line.
    return `{
  "inputs": ${JSON.stringify(config.inputs)},
  "places": ${JSON.stringify(config.places)},
  "cases": [
${columns.flat().map(one => `    ${JSON.stringify(one)}`).join(',\n')}
  ]
}
`;
  } finally {
    closeServer();
  }
}

const { values, positionals: [system, name] } = parseArgs({
  allowPositionals: true,
  options: { check: { type: 'boolean' }, dir: { type: 'string', default: here } },
});
if (!name) throw new Error('usage: node positions.mjs <system> <name> [--check]');
const file = join(values.dir, system, `${name}.json`);
const data = await measure(system, name, values.dir);
if (!values.check) writeFileSync(file, data);
else if (readFileSync(file, 'utf8') !== data) {
  console.error(`${file} differs from a new measurement`);
  process.exitCode = 1;
}
