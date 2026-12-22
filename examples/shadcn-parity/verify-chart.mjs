import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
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

async function verify(cdp, host) {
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
    await withPage(`http://127.0.0.1:${port}/${files[host]}?component=chart`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
