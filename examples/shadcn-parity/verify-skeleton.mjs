// Compare every placeholder's box with the pinned reference, wide and narrow.
// Skeletons take no input, so size, order, direction and theme are the checks.
import assert from 'node:assert/strict';
import {isDeepStrictEqual} from 'node:util';
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_API, CANVAS_BACKDROP, trackMessagePaint} from './canvas-paint.mjs';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const ids = ['demo', 'avatar', 'card', 'text', 'form', 'table', 'rtl'];
// The pixels a reference box covers: its area less what its corners cut off.
const covered = ({width, height, radius}) => {
  const r = Math.min(parseFloat(radius), width / 2, height / 2);
  return width * height - (4 - Math.PI) * r * r;
};
// Every difference of the run, reported together.
const differences = [];
const same = (ours, theirs, context) => {
  if (!isDeepStrictEqual(ours, theirs)) differences.push(`${context}: ${JSON.stringify(ours)}, reference ${JSON.stringify(theirs)}`);
};

async function measure(path, width, theme, language) {
  let result;
  const query = `component=skeleton&theme=${theme}${language ? '&lang=' + language : ''}`;
  await withPage(`${origin}/${path}?${query}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: false});
    // The pulse would change the fill under the check.
    await cdp.send('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]});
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
        same(ours.map(b => b.fill), theirs.map(b => b.fill), `${context} ${id} fill`);
        same(ours.map(b => b.radius), theirs.map(b => b.radius), `${context} ${id} radius`);
        same(ours.map(b => [b.width, b.height]), theirs.map(b => [b.width, b.height]), `${context} ${id} size`);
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
  for (const [width, theme] of [840, 320].flatMap(width => ['light', 'dark'].map(theme => [width, theme]))) {
    const context = `webgpu ${width}px ${theme}`;
    const reference = await measure('viewer-reference/index.html', width, theme);
    await withPage(`${origin}/webgpu.html?component=skeleton&theme=${theme}`, async cdp => {
      assert.equal(await evaluate(cdp, 'document.documentElement.dataset.smoke'), 'pass', context);
      // A started page proves no paint. Count the pixels of the plain muted fill
      // in each row against what the reference's boxes cover. A square avatar is
      // more than 3% away. A sum can hide a wrong bar, so each quad's size is
      // compared too.
      await cdp.send('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]});
      await evaluate(cdp, CANVAS_BACKDROP);
      await evaluate(cdp, `(${trackMessagePaint})()`);
      // The attachment is tracked from the next resize on.
      await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 1600, deviceScaleFactor: 1, mobile: false});
      await delay(500);
      const {found: painted, placeholders} = await evaluate(cdp, `(async () => {
        const api = ${CANVAS_API};
        const canvas = document.querySelector('canvas').getBoundingClientRect(), found = {};
        const swatch = new OffscreenCanvas(1, 1).getContext('2d');
        swatch.fillStyle = ${JSON.stringify(reference.rows[0][0].fill)};
        swatch.fillRect(0, 0, 1, 1);
        const fill = swatch.getImageData(0, 0, 1, 1).data;
        for (const row of JSON.parse(api.debug_example_rows())) {
          const {data} = await readMessagePaint(canvas.x + row.x, canvas.y + row.y, row.width, row.height);
          found[row.id] = 0;
          for (let i = 0; i < data.length; i += 4) {
            // One step of rounding is left to the adapter.
            if ([0, 1, 2].every(c => Math.abs(data[i + c] - fill[c]) <= 1)) found[row.id]++;
          }
        }
        const placeholders = {};
        for (const node of JSON.parse(api.debug_painted_nodes()).nodes) {
          if (node.kind !== 'skeleton') continue;
          const sizes = node.quads.map(({rect: [, , width, height]}) => [width, height])
            .filter(([width, height]) => width > 0 && height > 0);
          (placeholders[node.example] ??= []).push(...sizes);
        }
        return {found, placeholders};
      })()`, {awaitPromise: true});
      ids.forEach((id, index) => {
        const boxes = reference.rows[index];
        const quads = placeholders[id] ?? [];
        same(quads.length, boxes.length, `${context} ${id} placeholders`);
        boxes.forEach((box, at) => {
          const [quadWidth, quadHeight] = quads[at] ?? [];
          if (!(Math.abs(quadWidth - box.width) <= 1 && Math.abs(quadHeight - box.height) <= 1)) {
            differences.push(`${context} ${id} placeholder ${at}: ${quadWidth}x${quadHeight}, reference ${box.width}x${box.height}`);
          }
        });
        const expected = Math.round(boxes.reduce((sum, box) => sum + covered(box), 0));
        if (!(Math.abs(painted[id] - expected) <= 0.03 * expected)) {
          differences.push(`${context} ${id}: ${painted[id]} pixels painted, the reference covers ${expected}`);
        }
      });
    });
  }
  assert.equal(differences.length, 0, differences.join('\n'));
  console.log('Verified Skeleton');
} finally {
  closeServer();
}
