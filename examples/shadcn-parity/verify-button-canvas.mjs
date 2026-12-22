// Exercise the real GPU pane by itself, including the browser-owned anchor.
// This check requires WebGPU. verify-viewer.mjs also runs with GPU disabled.
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const output = process.env.VIEWER_OUT;
const url = `http://127.0.0.1:${port}/webgpu.html?component=button`;
const login = 'a[data-mikui-canvas-link][href="#"]';

async function verify(cdp) {
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const api = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m => m.${name}())`);
  const menu = async () => JSON.parse(await api('debug_dropdown'));
  const focus = () => api('debug_focused_control');
  const linkFocused = () => read(`document.activeElement.matches('${login}')`);
  async function key(key, windowsVirtualKeyCode, modifiers = 0) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode, modifiers });
    }
  }
  async function click({ x, y, width, height }) {
    const point = { x: x + width / 2, y: y + height / 2 };
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
  }
  async function capture(name) {
    if (!output) return;
    await delay(150);
    const { data } = await cdp.send('Page.captureScreenshot', {
      format: 'png', clip: { x: 0, y: 1120, width: await read('innerWidth'), height: 640, scale: 1 },
    });
    await writeFile(join(output, name + '.png'), Buffer.from(data, 'base64'));
  }
  async function viewport(width) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width, height: 1760, deviceScaleFactor: 1, mobile: false,
    });
    await delay(250);
    assert.equal(await read('innerWidth'), width);
  }
  await viewport(386);
  assert.ok(await read('Number(document.documentElement.dataset.lastFrameSlugBytes) > 0'));
  assert.equal(await read(`document.querySelectorAll('${login}').length`), 1);
  const linkRect = () => read(`document.querySelector('${login}').getBoundingClientRect().toJSON()`);
  const box = await linkRect();
  assert.ok(Math.abs(box.x + box.width / 2 - 193) < 1);
  assert.equal(box.height, 28);
  assert.equal(box.y + box.height / 2, 1542);
  assert.equal(await read(`document.querySelector('${login}').ariaLabel || document.querySelector('${login}').textContent`), 'Login');

  await click((await menu()).trigger);
  const opened = await menu();
  assert.equal(opened.open, true);
  assert.equal(opened.rows.length, 7);
  assert.equal(opened.checked, 0);
  assert.ok(Math.abs(opened.rows[0].x + opened.rows[0].width + 4 -
    (opened.trigger.x + opened.trigger.width)) < 1, 'popup aligns to trigger end');
  assert.equal(await read(`document.elementFromPoint(${box.x + box.width / 2}, 1542).tagName`),
    'CANVAS', 'menu covers the Login hit target');
  await capture('webgpu-menu');
  await key('Escape', 27);
  assert.equal((await menu()).open, false);
  assert.equal(await read('document.activeElement.tagName'), 'CANVAS');
  await key('Enter', 13);
  assert.equal((await menu()).open, true);
  for (let i = 0; i < 5; i++) await key('ArrowDown', 40);
  await key('ArrowRight', 39);
  await key('ArrowDown', 40);
  assert.equal((await menu()).submenu.selected, 1);
  await capture('webgpu-submenu');
  await key('Enter', 13);
  assert.equal((await menu()).open, false);
  assert.equal((await menu()).checked, 1);
  await key('Tab', 9);
  assert.equal(await linkFocused(), true, 'Tab from More Options reaches Login');
  await capture('webgpu-login-focus');
  await key('Tab', 9);
  assert.equal(await focus(), 'Select');
  await key('Tab', 9, 8);
  assert.equal(await linkFocused(), true, 'Shift+Tab from Language reaches Login');
  await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
  await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
  assert.equal(await read("location.href.endsWith('#')"), false);
  await key('Enter', 13);
  assert.ok(await read("location.href.endsWith('#')"));
  await viewport(320);
  const narrow = await linkRect();
  assert.ok(Math.abs(narrow.x + narrow.width / 2 - 160) < 1);
  await click((await menu()).trigger);
  assert.equal((await menu()).checked, 1);
  await click((await menu()).rows[5]);
  const child = (await menu()).submenu;
  assert.equal(child.rows.length, 3);
  assert.ok(child.rows.every(rect => rect.x >= 0 && rect.x + rect.width <= 320));
  await capture('webgpu-submenu-narrow');
  await click(child.rows[2]);
  assert.equal((await menu()).checked, 2);
  assert.equal((await menu()).open, false);
  await click(narrow);
  assert.equal(await linkFocused(), true);
  await key('Tab', 9);
  assert.equal(await focus(), 'Select');
  await key('Tab', 9);
  assert.equal(await focus(), 'Button: زر');
  await capture('webgpu-arabic');
  await key('Tab', 9, 8);
  await key('Enter', 13);
  await key('ArrowDown', 40);
  await key('Enter', 13);
  for (let i = 0; i < 100; i++) {
    await delay(100);
    if (await read("location.search.includes('lang=he') && document.documentElement?.dataset.smoke === 'pass'")) break;
  }
  assert.ok(await read("location.search.includes('lang=he') && document.documentElement.dataset.smoke === 'pass'"));
  await click(await linkRect());
  await key('Tab', 9);
  await key('Tab', 9);
  assert.equal(await focus(), 'Button: כפתור');
  await capture('webgpu-hebrew');
  console.log('Verified WebGPU Button menu, native hyperlink, Arabic and Hebrew controls.');
}

try {
  if (output) await mkdir(output, { recursive: true });
  await withPage(url, verify);
} finally {
  closeServer();
}
