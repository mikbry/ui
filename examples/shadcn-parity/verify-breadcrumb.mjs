// Confirm each linked destination and all three dropdowns at narrow width.
// Use the live layout for pointer coordinates, including the canvas target.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
let targets;
let links;
async function verify(cdp, host) {
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 320, height: 820, deviceScaleFactor: 1, mobile: false,
  });
  await delay(350);
  const destinations = await read(`Array.from(document.querySelectorAll('a[href]'))
    .filter(el => el.getBoundingClientRect().width > 0).map(el => el.getAttribute('href'))`);
  assert.equal(destinations.length, 12, host);
  links ??= destinations;
  assert.deepEqual(destinations, links);
  if (host !== 'gpu') {
    const pages = await read(`Array.from(document.querySelectorAll('nav [aria-current=page]'), el => el.textContent)`);
    assert.deepEqual(pages, [...Array(6).fill('Breadcrumb'), 'مسار التنقل']);
  }
  const points = host === 'gpu' ? targets : await read(`Array.from(document.querySelectorAll('nav button'), el => {
    const {x,y,width,height} = el.getBoundingClientRect();
    return { x: x + width / 2, y: y + height / 2 };
  })`);
  assert.equal(points.length, 3, host);
  targets ??= points;
  const items = () => read(host === 'gpu'
    ? "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_dropdown()).rows?.length ?? 0)"
    : "Array.from(document.querySelectorAll('[role=menuitem]')).filter(el => el.getClientRects().length).length");
  for (const point of points) {
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
    await delay(250);
    assert.equal(await items(), 3, host + ' open at ' + point.y);
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    }
    await delay(250);
    assert.equal(await items(), 0, host + ' close at ' + point.y);
  }
  console.log('Verified Breadcrumb', host);
}

try {
  for (const [host, path] of Object.entries(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=breadcrumb`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
