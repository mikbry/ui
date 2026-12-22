// Exercise all three hosts through trusted Chrome pointer and keyboard events.
// This is the GPU lane. verify-viewer.mjs also runs with GPU disabled.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const rows = JSON.parse(await readFile(new URL('./viewer-accordion-rows.json', import.meta.url)));
const height = rows.reduce((sum, row) => sum + row.height, 0);
const output = process.env.VIEWER_OUT;
const trigger = '[data-slot="accordion-trigger"]';
const initial = Array.from({ length: 21 }, (_, i) => i % 3 === 0 && i !== 9);
const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
let labels;

async function verify(cdp, host) {
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const state = () => read(host === 'gpu'
    ? "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_disclosures()))"
    : `Array.from(document.querySelectorAll('${trigger}'), el => ({
        ...el.getBoundingClientRect().toJSON(),
        label: el.textContent.trim(),
        open: el.getAttribute('aria-expanded') === 'true',
        disabled: el.disabled || el.getAttribute('aria-disabled') === 'true',
      }))`);
  async function capture(name) {
    if (!output) return;
    const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(output, 'accordion-' + host + '-' + name + '.png'), Buffer.from(data, 'base64'));
  }
  async function click(index) {
    const { x, y, width, height } = (await state())[index];
    const point = { x: x + width / 2, y: y + height / 2 };
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
    await delay(240);
  }
  async function key(key, windowsVirtualKeyCode) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, text: type === 'keyDown' && key === 'Enter' ? '\r' : undefined, code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode,
      });
    }
    await delay(240);
  }
  const check = async (group, ...open) => {
    const items = (await state()).slice(group * 3, group * 3 + 3);
    assert.deepEqual(items.map(item => item.open), [0, 1, 2].map(i => open.includes(i)),
      host + ' ' + rows[group].label);
    const bottom = rows.slice(0, group + 1).reduce((sum, row) => sum + row.height, 0);
    for (const item of items) {
      assert.ok(item.y >= bottom - rows[group].height && item.y + item.height <= bottom,
        host + ' ' + item.label + ' must fit its row');
    }
  };
  async function viewport(width) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width, height, deviceScaleFactor: 1, mobile: false,
    });
    await delay(350);
  }
  await viewport(320);
  const items = await state();
  assert.equal(items.length, 21, host);
  const titles = items.map(t => t.label);
  labels ??= titles;
  assert.deepEqual(titles, labels);
  assert.deepEqual(items.map(t => t.open), initial);
  assert.deepEqual(items.map(t => t.disabled), items.map((_, i) => i === 10));
  for (const item of items) assert.ok(item.x >= 0 && item.x + item.width <= 320.01);
  await capture('initial');
  await click(1);
  await check(0, 1);
  await key('Enter', 13);
  await check(0);
  await key(' ', 32);
  await check(0, 1);
  await click(5);
  await check(1, 2);
  await click(7);
  await click(8);
  await check(2, 0, 1, 2);
  await click(10);
  await check(3);
  await click(9);
  await key('Tab', 9);
  await key('Enter', 13);
  await check(3, 0); // Base UI keeps disabled headings discoverable by keyboard.
  await key('Tab', 9);
  await key('Enter', 13);
  await check(3, 2);
  await click(13);
  await check(4, 1);
  await click(16);
  await check(5, 1);
  await click(20);
  await check(6, 2);
  await capture('expanded');
  await viewport(700);
  await check(2, 0, 1, 2);
  await check(6, 2);
  console.log('Verified Accordion', host);
}

try {
  if (output) await mkdir(output, { recursive: true });
  for (const [host, path] of Object.entries(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=accordion`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
