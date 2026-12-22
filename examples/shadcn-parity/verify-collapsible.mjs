// Exercise actual composed disclosures in each viewer host.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const rows = JSON.parse(await readFile(new URL('./viewer-collapsible-rows.json', import.meta.url)));
const height = rows.reduce((sum, row) => sum + row.height, 0) + 32;
const output = process.env.VIEWER_OUT;
const paths = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };

async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const scope = row => host === 'reference' ? `[data-example="${row}"]` : `.sample-id-${row}`;
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const controls = gpu
    ? () => read("import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_disclosures()))")
    : () => read(`Array.from(document.querySelectorAll('[data-slot="collapsible-trigger"]'), el => ({
        ...el.getBoundingClientRect().toJSON(),
        label: el.ariaLabel || el.textContent.trim(),
        open: el.ariaExpanded === 'true', focused: document.activeElement === el,
        panel: el.getAttribute('aria-controls'),
      })).filter(el => el.height > 0)`);
  async function find(label, which = 0) {
    const control = (await controls()).filter(el => el.label === label)[which];
    assert.ok(control, `${host} lacks visible trigger ${label}`);
    assert.ok(control.x >= -1 && control.x + control.width <= 321, `${host} ${label} overflows (${control.x}, ${control.width})`);
    return control;
  }
  async function click(label, which = 0) {
    const rect = await find(label, which);
    const point = { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
    await delay(120);
  }
  async function key(key, windowsVirtualKeyCode) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode,
        text: type === 'keyDown' && key === 'Enter' ? '\r' : undefined,
      });
    }
    await delay(120);
  }
  async function capture(name) {
    if (!output) return;
    const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(output, `collapsible-${host}-${name}.png`), Buffer.from(data, 'base64'));
  }
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 320, height, mobile: false, deviceScaleFactor: 1 });
  await delay(220);
  assert.equal((await controls()).length, 9, host);
  assert.equal((await find('Toggle details')).open, false, host);
  assert.equal((await find('Toggle details', 1)).open, false, host);
  await click('Toggle details');
  assert.equal((await find('Toggle details')).open, true, host);
  assert.ok((await find('Toggle details')).focused, host);
  if (!gpu) {
    const panel = (await find('Toggle details')).panel;
    assert.ok(panel, `${host} expanded trigger names its panel`);
    assert.ok(await read(`document.getElementById(${JSON.stringify(panel)}).textContent.includes('Shipping address')`));
  }
  await key('Enter', 13);
  assert.equal((await find('Toggle details')).open, false, host);
  await key(' ', 32);
  assert.equal((await find('Toggle details')).open, true, host);
  await click('Product details');
  assert.equal((await find('Product details')).open, true, host);
  const settings = 'Toggle corner radius settings';
  await click(settings);
  assert.equal((await find(settings)).open, true, host);
  if (!gpu) {
    const fields = await read(`Array.from(document.querySelectorAll('${scope('settings')} input'), input => input.offsetHeight > 0)`);
    assert.deepEqual(fields, [true, true, true, true], host);
    const labels = await read(`Array.from(document.querySelectorAll('${scope('settings')} input'), input => {
      const label = input.labels[0];
      if (!label || !label.textContent.trim()) return false;
      const rect = label.getBoundingClientRect();
      return rect.height === 1 && (getComputedStyle(label).clip !== 'auto' || getComputedStyle(label).clipPath === 'inset(50%)') && getComputedStyle(label).position === 'absolute'
        && !label.closest('[aria-hidden=true]');
    })`);
    assert.deepEqual(labels, [true, true, true, true], host + ' accessible radius labels');
  }
  await click('components');
  assert.equal((await find('components')).open, true, host);
  await click('ui');
  assert.equal((await find('ui')).open, true, host);
  if (!gpu) {
    assert.ok(await read(`Array.from(document.querySelectorAll('${scope('file-tree')} button')).some(el => el.textContent.trim() === 'button.tsx' && el.offsetHeight > 0)`));
  }
  await click('lib');
  assert.equal((await find('lib')).open, true, host);
  assert.equal((await find('ui')).open, true, host);
  await click('Toggle details', 1);
  assert.equal((await find('Toggle details', 1)).open, true, host);
  await capture('expanded');
  await click('components');
  assert.equal((await find('components')).open, false, host);
  assert.ok(!(await controls()).some(el => el.label === 'ui'), host);
  console.log('Verified Collapsible', host);
}

try {
  if (output) await mkdir(output, { recursive: true });
  for (const [host, path] of Object.entries(paths)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=collapsible&lang=ar`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
