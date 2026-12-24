import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_BACKDROP, trackMessagePaint } from './canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const files = { dom: 'mikui.html', ref: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const canvasCharts = "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_charts()))";
const row = id => `:is(.sample-id-${id},[data-example="${id}"])`;

async function waitFor(cdp, expression, expected, message) {
  for (let attempt = 0; attempt < 30; attempt++) {
    if (await evaluate(cdp, expression, { awaitPromise: true }) === expected) return;
    await delay(50);
  }
  assert.equal(await evaluate(cdp, expression, { awaitPromise: true }), expected, message);
}

async function pointer(cdp, point, click = false) {
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
  if (click) {
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
  }
}

async function key(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode });
  }
}

function domPoint(cdp, selector, fraction = 0.5) {
  return evaluate(cdp, `(() => {
    const el = document.querySelector(${JSON.stringify(selector)});
    if (!el) return null;
    el.scrollIntoView({block:'center'});
    const rect = el.getBoundingClientRect();
    return {x: rect.x + rect.width * ${fraction}, y: rect.y + rect.height * 0.5};
  })()`);
}

function gpuPoint(cdp, index, field, fraction) {
  return evaluate(cdp, `${canvasCharts}.then(charts => {
    const rect = charts.at(${index})?.[${JSON.stringify(field)}];
    if (!rect) return null;
    const canvas = document.querySelector('canvas');
    const y = rect.y + rect.height * 0.5;
    scrollBy(0, y + canvas.getBoundingClientRect().y - innerHeight / 2);
    const bounds = canvas.getBoundingClientRect();
    return {x: bounds.x + rect.x + rect.width * ${fraction}, y: bounds.y + y};
  })`, { awaitPromise: true });
}

// The chart's box with a margin around it, where a focus ring would be.
const ringMargin = 6;
function chartPaint(cdp) {
  return evaluate(cdp, `${canvasCharts}.then(async charts => {
    await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    const rect = charts.at(4).plot;
    const bounds = document.querySelector('canvas').getBoundingClientRect();
    const image = await window.readMessagePaint(bounds.x + rect.x - ${ringMargin}, bounds.y + rect.y - ${ringMargin},
      rect.width + ${2 * ringMargin}, rect.height + ${2 * ringMargin});
    let edge = '', all = '';
    for (let y = 0; y < image.height; y++) for (let x = 0; x < image.width; x++) {
      const pixel = String.fromCharCode(...image.data.subarray((y * image.width + x) * 4, (y * image.width + x) * 4 + 4));
      all += pixel;
      if (x < ${ringMargin} - 1 || y < ${ringMargin} - 1 || x > image.width - ${ringMargin} || y > image.height - ${ringMargin}) edge += pixel;
    }
    return {edge, all};
  })`, { awaitPromise: true });
}

// A chart focused by a click keeps its cursor and tooltip when the pointer
// leaves it, and shows no focus ring.
async function verifyClickFocus(cdp) {
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 });
  const point = await gpuPoint(cdp, 4, 'plot', 0.25);
  await pointer(cdp, { x: 1, y: 1 });
  const idle = await chartPaint(cdp);
  await pointer(cdp, point, true);
  await waitFor(cdp, `${canvasCharts}.then(charts => charts[4].row)`, 'February', 'Canvas click selects February');
  const hovered = await chartPaint(cdp);
  assert.notEqual(hovered.all, idle.all, 'Canvas paints a cursor and tooltip under the pointer');
  await pointer(cdp, { x: 1, y: 1 });
  const left = await chartPaint(cdp);
  assert.ok(left.all === hovered.all, 'Canvas keeps the cursor and tooltip of a chart focused by a click');
  assert.ok(left.edge === idle.edge, 'Canvas shows no focus ring around a chart focused by a click');
}

async function verify(cdp, host) {
  if (host === 'gpu') {
    await evaluate(cdp, CANVAS_BACKDROP);
    await evaluate(cdp, `(${trackMessagePaint})()`);
  }
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 360, height: 820, deviceScaleFactor: 1, mobile: false,
  });
  if (host === 'gpu') {
    assert.equal(await evaluate(cdp, `${canvasCharts}.then(charts => charts.length)`, { awaitPromise: true }), 7);
    const picker = await gpuPoint(cdp, 0, 'picker', 0.75);
    assert.ok(picker, 'Canvas series picker has painted geometry');
    await pointer(cdp, picker, true);
    await waitFor(cdp, `${canvasCharts}.then(charts => charts[0].activeSeries)`, 1, 'Canvas switches to Mobile');
    await key(cdp, 'ArrowUp', 38);
    await waitFor(cdp, `${canvasCharts}.then(charts => charts[0].activeSeries)`, 0, 'Canvas keyboard switches to Desktop');
    await key(cdp, 'ArrowRight', 39);
    await waitFor(cdp, `${canvasCharts}.then(charts => charts[0].selected)`, 1, 'Canvas keyboard traverses days');
    await pointer(cdp, await gpuPoint(cdp, 4, 'plot', 0.25));
    await waitFor(cdp, `${canvasCharts}.then(charts => charts[4].row)`, 'February', 'Canvas tooltip selects the hovered month');
    assert.equal(await evaluate(cdp, `${canvasCharts}.then(charts => charts.at(-1).rtl)`, { awaitPromise: true }), true);
    await pointer(cdp, await gpuPoint(cdp, -1, 'plot', 0.92));
    await waitFor(cdp, `${canvasCharts}.then(charts => charts.at(-1).row)`, 'يناير', 'Canvas puts Arabic January at the right edge');
    await verifyClickFocus(cdp);
  } else {
    const mobile = `${row('demo')} button:nth-child(2)`;
    const picker = await domPoint(cdp, mobile);
    assert.ok(picker, `${host} series picker is present`);
    await pointer(cdp, picker, true);
    const active = host === 'ref' ? 'data-active' : 'aria-pressed';
    await waitFor(cdp, `document.querySelector(${JSON.stringify(mobile)}).getAttribute('${active}')`, 'true', `${host} switches to Mobile`);
    const point = await domPoint(cdp, `${row('tooltip')} svg`, 0.25);
    assert.ok(point, `${host} chart plot is present`);
    await pointer(cdp, point);
    const tooltip = host === 'ref' ? '.recharts-tooltip-wrapper' : '[data-slot=chart-tooltip-box]';
    const text = label => `[...document.querySelectorAll(${JSON.stringify(tooltip)})].some(el => el.getClientRects().length > 0 && getComputedStyle(el).visibility === 'visible' && el.textContent.includes(${JSON.stringify(label)}))`;
    await waitFor(cdp, text('February'), true, `${host} shows February in the tooltip`);
    const rtl = await domPoint(cdp, `${row('rtl')} svg.recharts-surface`, 0.92) ?? await domPoint(cdp, `${row('rtl')} [data-slot=chart-stage] svg`, 0.92);
    assert.ok(rtl, `${host} RTL plot is present`);
    await pointer(cdp, rtl);
    await waitFor(cdp, text('يناير'), true, `${host} puts Arabic January at the right edge`);
  }
  assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth'), 360, `${host} fits narrow pane`);
  console.log('Verified Chart', host);
}

try {
  const hosts = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(files);
  for (const host of hosts) {
    const mode = host === 'gpu' ? '&canvasRenderMode=readable' : '';
    await withPage(`http://127.0.0.1:${port}/${files[host]}?component=chart${mode}`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
