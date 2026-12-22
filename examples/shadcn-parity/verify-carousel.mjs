// Exercise the same controls through real pointer input in each rendering host.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };

function readCarousels() {
  function center(el) {
    const {x, y, width, height} = el.getBoundingClientRect();
    return { x: x + width / 2, y: y + height / 2 };
  }
  return Array.from(document.querySelectorAll('[data-slot=carousel]'), el => {
    const viewport = el.querySelector('[data-slot=carousel-content]');
    const clip = viewport.getBoundingClientRect();
    const slides = [...el.querySelectorAll('[aria-roledescription=slide]')];
    const visible = slides.filter(slide => {
      const {x,y} = center(slide);
      return x > clip.left && x < clip.right && y > clip.top && y < clip.bottom;
    });
    return {
      back: center(el.querySelector('[data-slot=carousel-previous]')),
      next: center(el.querySelector('[data-slot=carousel-next]')),
      track: center(viewport),
      index: el.hasAttribute('data-selected') ? Number(el.dataset.selected) : slides.indexOf(visible[0]),
      visible: visible.length,
    };
  });
}

async function verify(cdp, host) {
  const size = width => cdp.send('Emulation.setDeviceMetricsOverride', {
    width, height: 2900, deviceScaleFactor: 1, mobile: false,
  });
  const read = () => evaluate(cdp, host === 'gpu'
    ? "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_carousels()))"
    : '(' + readCarousels + ')()', { awaitPromise: true });
  const mouse = (type, point, buttons = 0) => cdp.send('Input.dispatchMouseEvent',
    { type, ...point, button: 'left', buttons, clickCount: 1 });
  async function click(point) {
    await mouse('mouseMoved', point);
    await mouse('mousePressed', point, 1);
    await mouse('mouseReleased', point);
  }
  const settle = () => delay(host === 'reference' ? 850 : 180);
  await size(320);
  await settle();
  const rows = await read();
  assert.deepEqual(rows.map(row => row.visible), [1,2,2,2,1,1,1], host + ' narrow');
  const indices = async expected => {
    await settle();
    const state = await read();
    assert.deepEqual(state.filter((_, i) => i !== 5).map(row => row.index), expected, host);
    if (host !== 'gpu') {
      assert.ok(await evaluate(cdp, "document.body.textContent.includes('Slide " + (expected[4]+1) + " of 5')"));
    }
  };
  for (const [i,row] of rows.entries()) if (i !== 5) await click(row.next);
  await indices([1,1,1,1,1,1]);
  for (const [i,row] of rows.entries()) if (i !== 5) await click(row.back);
  await indices([0,0,0,0,0,0]);
  const {y} = rows[0].track;
  const x = rows[0].track.x + 65;
  await mouse('mousePressed', {x,y}, 1);
  for (let i=1; i<=14; i++) {
    await mouse('mouseMoved', {x:x-10*i,y}, 1);
    await delay(22);
  }
  await delay(180);
  await mouse('mouseReleased', {x:x-140,y});
  await indices([1,0,0,0,0,0]);
  const start = (await read())[5].index;
  await delay(2250);
  assert.notEqual((await read())[5].index, start, host + ' autoplay');
  await size(1100);
  await settle();
  assert.deepEqual((await read()).map(row => row.visible), [1,3,3,2,1,1,1], host + ' wide');
  console.log('Verified Carousel', host);
}

try {
  for (const [host, path] of Object.entries(hosts)) {
    await withPage('http://127.0.0.1:' + port + '/' + path + '?component=carousel', cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
