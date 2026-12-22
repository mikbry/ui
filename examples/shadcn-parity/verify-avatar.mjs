// Check all three Avatar panes with trusted Chrome input.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const rows = JSON.parse(await readFile(new URL('./viewer-avatar-rows.json', import.meta.url)));
const height = rows.reduce((sum, row) => sum + row.height, 0) + 32;
const output = process.env.VIEWER_OUT;
const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const commands = ['Profile', 'Billing', 'Settings', 'Log out'];
const trigger = 'button[aria-label="Account menu"]';

async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const api = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m => m.${name}())`);
  const menuSelector = host === 'reference' ? '[data-slot="dropdown-menu-content"]' : '[data-slot="dropdown-content"]';
  const state = gpu
    ? async () => JSON.parse(await api('debug_dropdown'))
    : () => read(`(() => {
      const trigger = document.querySelector('${trigger}');
      const popup = document.querySelector('${menuSelector}:not([hidden])');
      const rows = Array.from(popup?.querySelectorAll('[role="menuitem"]') ?? [], item => ({
        ...item.getBoundingClientRect().toJSON(), label: item.textContent.trim(),
        destructive: item.dataset.variant === 'destructive',
      }));
      return { trigger: trigger.getBoundingClientRect().toJSON(), open: trigger.ariaExpanded === 'true', rows,
        selected: rows.findIndex(row => row.label === document.activeElement?.textContent?.trim()),
        separators: popup?.querySelectorAll('[role="separator"]').length };
    })()`);
  async function capture(name) {
    if (!output) return;
    const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(output, `avatar-${host}-${name}.png`), Buffer.from(data, 'base64'));
  }
  async function click({ x, y, width, height }) {
    const point = { x: x + width / 2, y: y + height / 2 };
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
    await delay(160);
  }
  async function key(key, windowsVirtualKeyCode) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key, windowsVirtualKeyCode,
        text: type === 'keyDown' && key === 'Enter' ? '\r' : undefined,
      });
    }
    await delay(160);
  }
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 320, height, deviceScaleFactor: 1, mobile: false,
  });
  await delay(300);
  if (gpu) {
    assert.ok(await read('Number(document.documentElement.dataset.lastFrameSlugBytes) > 0'));
  } else {
    const sizesRow = host === 'reference' ? '[data-example="sizes"]' : '.sample-id-sizes';
    const rtlRow = host === 'reference' ? '[data-example="rtl"]' : '.sample-id-rtl';
    const assets = await read(`Array.from(document.querySelectorAll('[data-slot="avatar-image"]'), img => ({
      alt: img.alt, loaded: img.complete && img.naturalWidth > 0,
    }))`);
    assert.equal(assets.length, 26, host);
    assert.ok(assets.every(asset => asset.alt && asset.loaded), host);
    assert.deepEqual(await read(`Array.from(document.querySelectorAll('${sizesRow} [data-slot="avatar"]'),
      e => e.getBoundingClientRect().width)`), [24, 32, 40], host);
    assert.equal(await read(`document.querySelector('${rtlRow} [data-slot="avatar-group-count"]').textContent`), '+٣', host);
    const positions = await read(`Array.from(document.querySelectorAll('${rtlRow} [data-slot="avatar-group"] > *'),
      e => e.getBoundingClientRect().x)`);
    assert.deepEqual(positions.slice(1).map((x, i) => x - positions[i]), [-24, -24, -24], host);
  }
  await capture('initial');
  const initial = await state();
  assert.equal(initial.trigger.width, 32, host);
  assert.equal(initial.open, false, host);
  await click(initial.trigger);
  const opened = await state();
  assert.equal(opened.open, true, host);
  assert.equal(opened.rows.length, 4, host);
  for (const row of opened.rows) {
    assert.ok(row.x >= 0 && row.x + row.width <= 320, `${host} menu item fits viewport`);
  }
  if (!gpu) {
    assert.deepEqual(opened.rows.map(row => row.label), commands, host);
    assert.equal(opened.rows[3].destructive, true, host);
    assert.equal(opened.separators, 1, host);
  }
  await capture('menu');
  await key('Escape', 27);
  assert.equal((await state()).open, false, host);
  if (gpu) {
    const center = await read("import('./pkg-canvas/shadcn_parity.js').then(m => Array.from(m.debug_focused_control_center()))");
    assert.deepEqual(center, [initial.trigger.x + initial.trigger.width / 2, initial.trigger.y + initial.trigger.height / 2]);
  } else {
    assert.equal(await read("document.activeElement.getAttribute('aria-label')"), 'Account menu', host);
  }
  await key('ArrowDown', 40);
  assert.equal((await state()).open, true, host);
  assert.equal((await state()).selected, 0, host);
  await key('ArrowDown', 40);
  assert.equal((await state()).selected, 1, host);
  await key('Enter', 13);
  assert.equal((await state()).open, false, host);
  await click(initial.trigger);
  await click((await state()).rows[3]);
  assert.equal((await state()).open, false, host);
  console.log('Verified Avatar', host);
}

try {
  if (output) await mkdir(output, { recursive: true });
  for (const [host, path] of Object.entries(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=avatar&lang=ar`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
