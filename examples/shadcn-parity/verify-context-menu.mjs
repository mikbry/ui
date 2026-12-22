// Exercise the rich context menus through real Chrome pointer, touch and keyboard input.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const rows = JSON.parse(await readFile(new URL('./viewer-context-menu-rows.json', import.meta.url)));
const height = rows.reduce((sum, row) => sum + row.height, 0) + 32;
const output = process.env.VIEWER_OUT;
const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };

async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const api = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.${name}()))`);
  const triggers = gpu
    ? async () => (await api('debug_context_menu')).contexts
    : () => read(`Array.from(document.querySelectorAll('[data-slot="context-menu-trigger"]'), el => ({
       ...el.getBoundingClientRect().toJSON(), label: (el.ariaLabel || el.innerText).trim(),
    }))`);
  async function menu() {
    if (gpu) {
      const state = await api('debug_dropdown');
      return { open: state.open, items: state.rows?.map((row, i) => ({...row, ...state.entries[i]})),
        submenu: state.submenu?.rows };
    }
    return read(`(() => {
      const panels = Array.from(document.querySelectorAll('[role=menu]')).filter(el => !el.hidden && el.getBoundingClientRect().height > 0);
      if (!panels.length) return {open:false};
      const rows = panel => Array.from(panel.querySelectorAll('[role^=menuitem]')).filter(el => el.closest('[role=menu]') === panel).map(el => {
        const copy = el.cloneNode(true);
        copy.querySelectorAll('svg,[data-slot$=shortcut]').forEach(node => node.remove());
        return {...el.getBoundingClientRect().toJSON(), label: copy.textContent.trim(), checked: el.ariaChecked === 'true',
          disabled: el.ariaDisabled === 'true' || el.hasAttribute('data-disabled'), destructive: el.dataset.variant === 'destructive',
          shortcut: el.querySelector('[data-slot$=shortcut]')?.textContent };
      });
      return {open:true, items:rows(panels[0]), submenu:panels[1] && rows(panels[1])};
    })()`);
  }
  async function input(rect, button = 'left', moveOnly = false) {
    assert.ok(rect, `${host} missing interaction geometry`);
    const point = { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    if (!moveOnly) {
      for (const type of ['mousePressed', 'mouseReleased']) {
        await cdp.send('Input.dispatchMouseEvent', { type, ...point, button, clickCount: 1 });
      }
    }
    await delay(240);
  }
  async function key(key, windowsVirtualKeyCode) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key, windowsVirtualKeyCode,
        text: type === 'keyDown' && key === 'Enter' ? '\r' : undefined,
      });
    }
    await delay(140);
  }
  async function capture(name, rect) {
    if (!output) return;
    const y = Math.max(0, rect.y - 36);
    const { data } = await cdp.send('Page.captureScreenshot', { format: 'png', clip: {
      x: 0, y, width: 320, height: Math.min(350, height - y), scale: 1,
    }});
    await writeFile(join(output, `context-menu-${host}-${name}.png`), Buffer.from(data, 'base64'));
  }
  async function open(index) {
    const trigger = (await triggers())[index];
    await input(trigger, 'right');
    const state = await menu();
    assert.ok(state.open, `${host} opens surface ${index}`);
    assert.ok(state.items.every(item => item.x >= -1 && item.x + item.width <= 321), `${host} fits the popup viewport`);
    return state;
  }
  async function item(label) {
    const row = (await menu()).items.find(entry => entry.label === label);
    assert.ok(row, `${host} has item ${label}`);
    return row;
  }
  await cdp.send('Emulation.setDeviceMetricsOverride', {width: 320, height, mobile: false, deviceScaleFactor: 1});
  await delay(330);
  const surfaces = await triggers();
  assert.equal(surfaces.length, 14, host);
  assert.ok(surfaces.every(rect => rect.x >= -1 && rect.x + rect.width <= 321), `${host} trigger geometry`);
  await open(0);
  assert.equal((await item('Back')).shortcut, '⌘[', host);
  assert.equal((await item('Forward')).disabled, true, host);
  await key('ArrowDown', 40);
  assert.ok((await menu()).open, host);
  await input(await item('More Tools'), 'left', true);
  assert.ok((await menu()).submenu?.length >= 5, `${host} opens a submenu on hover`);
  await capture('submenu', surfaces[0]);
  await key('Escape', 27);
  if ((await menu()).open) await key('Escape', 27);
  assert.equal((await menu()).open, false, host);
  await open(6);
  assert.equal((await item('Show Full URLs')).checked, false, host);
  await input(await item('Show Full URLs'));
  assert.equal((await item('Show Full URLs')).checked, true, host);
  await key('Escape', 27);
  await open(6);
  assert.equal((await item('Show Full URLs')).checked, false, host);
  await key('Escape', 27);
  await open(7);
  await input(await item('Colm Tuite'));
  await input(await item('Dark'));
  assert.equal((await item('Colm Tuite')).checked, true, host);
  assert.equal((await item('Pedro Duarte')).checked, false, host);
  assert.equal((await item('Dark')).checked, true, host);
  assert.equal((await item('Light')).checked, false, host);
  await key('Escape', 27);
  await open(8);
  assert.equal((await item('Delete')).destructive, true, host);
  await input(await item('Delete'));
  assert.equal((await menu()).open, false, host);
  for (const index of [9, 10, 11, 12]) {
    await open(index);
    await key('Escape', 27);
  }
  await open(13);
  await input(await item('التنقل'), 'left', true);
  assert.ok((await menu()).submenu?.length >= 3, `${host} opens an RTL submenu`);
  await capture('rtl', surfaces[13]);
  await key('Escape', 27);
  if ((await menu()).open) await key('Escape', 27);
  const touch = surfaces[1];
  await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 1 });
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{x: touch.x + touch.width / 2, y: touch.y + touch.height / 2}] });
  await delay(850);
  assert.ok((await menu()).open, `${host} opens on touch hold`);
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await delay(120);
  assert.ok((await menu()).open, `${host} keeps the menu open when touch ends`);
  console.log('Verified Context Menu', host);
}

try {
  if (output) await mkdir(output, { recursive: true });
  for (const [host, path] of Object.entries(hosts)) {
    if (process.env.VIEWER_HOST && host !== process.env.VIEWER_HOST) continue;
    await withPage(`http://127.0.0.1:${port}/${path}?component=context-menu&lang=ar`, cdp => verify(cdp, host));
  }
} finally { closeServer(); }
