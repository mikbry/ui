// Compare every placeholder's box with the pinned reference, wide and narrow.
// Skeletons take no input, so size, order, direction and theme are the checks.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_BACKDROP, trackMessagePaint} from './canvas-paint.mjs';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const ids = ['demo', 'avatar', 'card', 'text', 'form', 'table', 'rtl'];
// Least pixels of the plain fill per row on WebGPU, without the antialiased corners.
// Avatars count as circles: they are painted square today (a known gap), and a
// round one must pass too.
const fills = [8866, 5113, 4656, 4656, 12048, 21360, 8866];

async function measure(path, width, theme, language) {
  let result;
  const query = `component=skeleton&theme=${theme}${language ? '&lang=' + language : ''}`;
  await withPage(`${origin}/${path}?${query}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: false});
    await delay(500);
    result = await evaluate(cdp, `(() => {
      const dom = !!document.querySelector('.sample-id-demo');
      return {
        dark: !!document.querySelector('html.dark, body.dark'),
        overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        rows: ${JSON.stringify(ids)}.map(id => {
          const row = document.querySelector(dom ? '.sample-id-' + id : '[data-example=' + id + ']');
          return [...row.querySelectorAll(dom ? '.skeleton' : '[data-slot=skeleton]')].map(e => {
            const b = e.getBoundingClientRect();
            return {x: Math.round(b.x), y: Math.round(b.y), width: Math.round(b.width), height: Math.round(b.height),
              fill: getComputedStyle(e).backgroundColor, radius: getComputedStyle(e).borderTopLeftRadius};
          });
        }),
      };
    })()`);
  });
  return result;
}

try {
  for (const width of [320, 840]) {
    for (const theme of ['light', 'dark']) {
      const context = `${width}px ${theme}`;
      const mik = await measure('mikui.html', width, theme);
      const reference = await measure('viewer-reference/index.html', width, theme);
      assert.equal(mik.dark, theme === 'dark', context);
      assert.equal(reference.dark, theme === 'dark', context);
      assert.equal(mik.overflow, 0, context);
      ids.forEach((id, index) => {
        const ours = mik.rows[index], theirs = reference.rows[index];
        assert.equal(ours.length, theirs.length, `${context} ${id}`);
        assert.deepEqual(ours.map(b => b.fill), theirs.map(b => b.fill), `${context} ${id}`);
        // Known gap: this pane has no `rounded-full` utility, so a circle
        // keeps the default radius.
        const plain = theirs.find(b => parseFloat(b.radius) < 1e6).radius;
        assert.deepEqual(ours.map(b => b.radius), ours.map(() => plain), `${context} ${id}`);
        assert.deepEqual(ours.map(b => [b.width, b.height]), theirs.map(b => [b.width, b.height]), `${context} ${id}`);
      });
    }
  }
  // RTL places the circle after its lines; English restores the order.
  for (const path of ['mikui.html', 'viewer-reference/index.html']) {
    for (const [language, mirrored] of [['ar', true], ['he', true], ['en', false]]) {
      const boxes = (await measure(path, 840, 'light', language)).rows[ids.indexOf('rtl')];
      assert.equal(boxes[0].x > boxes[1].x, mirrored, `${path} ${language}`);
    }
  }
  for (const theme of ['light', 'dark']) {
    await withPage(`${origin}/webgpu.html?component=skeleton&theme=${theme}`, async cdp => {
      assert.equal(await evaluate(cdp, 'document.documentElement.dataset.smoke'), 'pass', theme);
      // A started page proves no paint. Count the pixels of the muted fill in
      // each row. The smallest placeholder is worth more than what a square
      // avatar adds plus the 3% of tolerance, so a single missing one fails.
      await evaluate(cdp, CANVAS_BACKDROP);
      await evaluate(cdp, `(${trackMessagePaint})()`);
      // The attachment is tracked from the next resize on.
      await cdp.send('Emulation.setDeviceMetricsOverride', {width: 840, height: 1600, deviceScaleFactor: 1, mobile: false});
      await delay(500);
      const painted = await evaluate(cdp, `(async () => {
        const api = await import('./pkg-canvas/shadcn_parity.js');
        const canvas = document.querySelector('canvas').getBoundingClientRect(), found = {}, fill = ${theme === 'dark' ? 0x26 : 0xf5};
        for (const row of JSON.parse(api.debug_example_rows())) {
          const {data} = await readMessagePaint(canvas.x + row.x, canvas.y + row.y, row.width, row.height);
          found[row.id] = 0;
          for (let i = 0; i < data.length; i += 4) {
            // One step of rounding is left to the adapter.
            if ([0, 1, 2].every(c => Math.abs(data[i + c] - fill) <= 1)) found[row.id]++;
          }
        }
        return found;
      })()`, {awaitPromise: true});
      ids.forEach((id, index) => {
        assert.ok(painted[id] >= 0.97 * fills[index], `webgpu ${theme} ${id}: ${painted[id]} of ${fills[index]} pixels painted`);
      });
    });
  }
  console.log('Verified Skeleton');
} finally {
  closeServer();
}
