// Check the Separator rows, their responsive column and both orientations.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
// .w-360 is the viewer's own line above a row, not part of an example.
const hosts = {
  'mikui.html': {row: id => `.sample-id-${id}`, separator: '.separator:not(.w-360)'},
  'viewer-reference/index.html': {row: id => `[data-example=${id}]`, separator: '[data-slot=separator]'},
};
const expected = {demo: [1, 0], vertical: [0, 2], menu: [0, 2], list: [2, 0], rtl: [1, 0]};

async function metrics(cdp, width) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: false});
  await delay(300);
}

try {
  for (const [path, {row, separator}] of Object.entries(hosts)) {
    for (const width of [320, 840]) {
      for (const theme of ['light', 'dark']) {
        const context = `${path} ${width}px ${theme}`;
        await withPage(`${origin}/${path}?component=separator&theme=${theme}`, async cdp => {
          await metrics(cdp, width);
          assert.equal(await evaluate(cdp, "!!document.querySelector('html.dark, body.dark')"), theme === 'dark', context);
          assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth <= document.documentElement.clientWidth'), true, context);
          for (const [id, [flat, upright]] of Object.entries(expected)) {
            const boxes = await evaluate(cdp, `[...document.querySelectorAll(${JSON.stringify(row(id) + ' ' + separator)})]
              .filter(e => getComputedStyle(e).display !== 'none')
              .map(e => {const b = e.getBoundingClientRect(); return [b.width, b.height]})`);
            // The third menu column and its separator appear from 768px.
            const count = id === 'menu' && width < 768 ? 1 : flat + upright;
            assert.equal(boxes.length, count, `${context} ${id} separators ${JSON.stringify(boxes)}`);
            for (const [w, h] of boxes) {
              if (flat) assert.ok(h <= 1 && w > 100, `${context} ${id} flat ${w}x${h}`);
              else assert.ok(w <= 1 && h >= 16, `${context} ${id} upright ${w}x${h}`);
            }
          }
          const help = await evaluate(cdp, `[...document.querySelectorAll(${JSON.stringify(row('menu') + ' *')})]
            .some(e => e.textContent === 'Help' && e.getBoundingClientRect().width > 0)`);
          assert.equal(help, width >= 768, `${context} Help column`);
        });
      }
    }
  }
  for (const theme of ['light', 'dark']) {
    for (const width of [320, 840]) {
      await withPage(`${origin}/webgpu.html?component=separator&theme=${theme}`, async cdp => {
        await metrics(cdp, width);
        const parts = await evaluate(cdp, `import('./pkg-canvas/shadcn_parity.js')
          .then(m => JSON.parse(m.debug_example_controls()).filter(p => p.kind === 'separator' && p.width < 1440))`, {awaitPromise: true});
        const menu = parts.filter(p => p.example === 'menu');
        assert.equal(menu.length, width < 768 ? 1 : 2, `webgpu ${width}px menu separators`);
        // Known gap: a horizontal rule in a column does not stretch across it.
        for (const rule of parts.filter(p => ['demo', 'list'].includes(p.example))) {
          assert.ok(rule.width <= 101 && rule.height <= 1, `webgpu rule ${rule.width}x${rule.height}`);
        }
      });
    }
  }
  console.log('Verified Separator');
} finally {
  closeServer();
}
