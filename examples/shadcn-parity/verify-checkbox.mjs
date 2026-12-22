import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const rows = JSON.parse(await readFile(new URL('./viewer-checkbox-rows.json', import.meta.url), 'utf8'));
const tableTop = rows.slice(0, rows.findIndex(row => row.id === 'table')).reduce((y, row) => y + row.height, 0);

async function press(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key, windowsVirtualKeyCode, code: key === ' ' ? 'Space' : key,
      text: key === ' ' && type === 'keyDown' ? ' ' : undefined,
    });
  }
}

async function verifyDom(cdp, host) {
  const values = () => evaluate(cdp, `(() => {
    const checked = el => el.getAttribute('aria-checked') === 'true' || el.checked === true;
    const table = document.querySelector('table');
    const boxes = [...table.querySelectorAll('[aria-label^="Select "]')];
    const invalid = document.querySelector('#terms-checkbox-invalid[aria-invalid], [data-example=invalid] [role=checkbox][aria-invalid]');
    const disabled = document.querySelector('#toggle-checkbox-disabled');
    return {
      table: boxes.map(checked),
      mixed: boxes[0].indeterminate === true || boxes[0].getAttribute('aria-checked') === 'mixed',
      selected: table.querySelectorAll('tr[data-state=selected]').length,
      invalid: invalid?.getAttribute('aria-invalid'),
      disabled: disabled?.disabled === true || disabled?.getAttribute('aria-disabled') === 'true',
      basic: checked(document.querySelector('#terms-checkbox-basic')),
      option: checked(document.querySelector('#toggle-checkbox-2')),
    };
  })()`);
  const initial = await values();
  assert.deepEqual(initial, {
    table: [false, true, false, false, false], mixed: false, selected: 1,
    invalid: 'true', disabled: true, basic: false, option: false,
  }, host);
  await evaluate(cdp, `document.querySelector('label[for=terms-checkbox-basic]').click()`);
  await evaluate(cdp, `document.querySelector('#toggle-checkbox-2').closest('label').click()`);
  await delay(80);
  const fields = await values();
  assert.ok(fields.basic && fields.option, host + ' label and whole card activate');
  for (const [selector, expected] of [
    ['#select-all-checkbox', [true, true, true, true, true]],
    ['#row-3-checkbox', [false, true, true, false, true]],
    ['#select-all-checkbox', [true, true, true, true, true]],
    ['#select-all-checkbox', [false, false, false, false, false]],
  ]) {
    await evaluate(cdp, `document.querySelector('${selector}').click()`);
    await delay(80);
    const state = await values();
    assert.deepEqual(state.table, expected, host);
    assert.equal(state.mixed, false, host + ' uses a binary select-all header');
    assert.equal(state.selected, expected.slice(1).filter(Boolean).length, host);
  }
  assert.ok(await evaluate(cdp, "document.body.innerText.includes('قبول الشروط والأحكام')"), host);
}

async function verifyCanvas(cdp) {
  const focus = () => evaluate(cdp, `import('./pkg-canvas/shadcn_parity.js').then(m => ({
    name: m.debug_focused_control(), center: Array.from(m.debug_focused_control_center()),
  }))`, { awaitPromise: true });
  await evaluate(cdp, 'document.querySelector("canvas").focus()');
  assert.match((await focus()).name, /^Checkbox: unchecked/);
  const [x, y] = (await focus()).center;
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', { type, x: x + 36, y, button: 'left', clickCount: 1 });
  }
  assert.match((await focus()).name, /^Checkbox: checked/, 'canvas field label click');
  for (let count = 0; count < 17 && (await focus()).center[1] < tableTop; count++) {
    await press(cdp, 'Tab', 9);
  }
  // The keyboard-scrollable viewport precedes the select-all checkbox.
  assert.equal((await focus()).name, 'Horizontal scroll');
  await press(cdp, 'Tab', 9);
  const header = await focus();
  assert.ok(header.center[1] > tableTop && header.center[1] < tableTop + 100);
  assert.match(header.name, /^Checkbox: unchecked/);
  await press(cdp, ' ', 32);
  assert.match((await focus()).name, /^Checkbox: checked/, 'canvas select all');
  for (let i = 0; i < 4; i++) {
    await press(cdp, 'Tab', 9);
    assert.match((await focus()).name, /^Checkbox: checked/, 'canvas row selection');
  }
  await press(cdp, ' ', 32);
  assert.match((await focus()).name, /^Checkbox: unchecked/, 'canvas clear single row');
}

try {
  for (const [host, path] of Object.entries(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=checkbox`, async cdp => {
      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width: 320, height: 820, deviceScaleFactor: 1, mobile: false,
      });
      await delay(350);
      assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth'), 320, host);
      if (host === 'gpu') await verifyCanvas(cdp);
      else await verifyDom(cdp, host);
      console.log('Verified Checkbox', host);
    });
  }
} finally {
  closeServer();
}
