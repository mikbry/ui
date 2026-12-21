import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const calendar = '[...document.querySelectorAll("[data-slot=calendar]")].find(e => e.getClientRects().length)';
const focus = "import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_focused_control())";
const row = id => `document.querySelector('[data-example="${id}"], .sample-id-${id}')`;

async function press(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      key, type, windowsVirtualKeyCode, code: key, text: key === 'Enter' && type === 'keyDown' ? '\r' : undefined,
    });
  }
}

async function until(cdp, expression) {
  for (let attempt = 0; attempt < 30; attempt++) {
    if (await evaluate(cdp, expression, { awaitPromise: true })) return;
    await delay(50);
  }
  assert.ok(await evaluate(cdp, expression, { awaitPromise: true }), expression);
}

async function open(cdp, id) {
  await evaluate(cdp, `(() => {
    const trigger = ${row(id)}.querySelector('button');
    trigger.focus();
    trigger.click();
  })()`);
  await until(cdp, `!!${calendar}`);
}

async function verify(cdp, host) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 320, height: 820, deviceScaleFactor: 1, mobile: false,
  });
  assert.equal(await evaluate(cdp, 'document.documentElement.dataset.component'), 'date-picker');
  if (host === 'gpu') {
    await evaluate(cdp, 'document.querySelector("canvas").focus()');
    assert.equal(await evaluate(cdp, focus, { awaitPromise: true }), 'Button: Pick a date');
    await press(cdp, 'Enter', 13);
    await until(cdp, `${calendar}?.contains(document.activeElement)`);
    await press(cdp, 'ArrowRight', 39);
    await press(cdp, 'Enter', 13);
    await until(cdp, `!!${calendar}?.querySelector('button[data-day][aria-pressed=true]')`);
    await press(cdp, 'Escape', 27);
    await until(cdp, `!${calendar}`);
    await until(cdp, `${focus}.then(label => label?.startsWith('Button: ') && label !== 'Button: Pick a date')`);
    return;
  }

  for (const id of ['demo', 'basic', 'range', 'dob', 'input', 'time', 'natural-language', 'rtl']) {
    assert.ok(await evaluate(cdp, `!!${row(id)}`), id);
  }
  assert.equal(await evaluate(cdp, `${row('time')}.querySelector('input[type=time]').value`), '10:30:00');
  await open(cdp, 'range');
  assert.equal(await evaluate(cdp, `${calendar}.querySelectorAll('.calendar-month, .rdp-month').length`), 2);
  assert.ok(await evaluate(cdp, `(() => {
    const box = ${calendar}.getBoundingClientRect();
    return box.x >= 0 && box.right <= innerWidth;
  })()`), 'range popup fits the narrow viewport');
  await press(cdp, 'Escape', 27);
  await until(cdp, `!${calendar}`);

  await open(cdp, 'dob');
  const nativeDropdowns = `${calendar}.querySelectorAll('select').length`;
  assert.equal(await evaluate(cdp, nativeDropdowns), 2);
  await press(cdp, 'Escape', 27);
  await until(cdp, `!${calendar}`);

  await evaluate(cdp, `(() => {
    const input = document.getElementById('date-optional');
    input.focus();
    input.select();
  })()`);
  await cdp.send('Input.insertText', { text: 'Tomorrow' });
  await until(cdp, `(() => {
    const tomorrow = new Date();
    tomorrow.setDate(tomorrow.getDate() + 1);
    const formatted = tomorrow.toLocaleDateString('en-US', { year: 'numeric', month: 'long', day: '2-digit' });
    return ${row('natural-language')}.textContent.includes(formatted);
  })()`);
  await press(cdp, 'ArrowDown', 40);
  await until(cdp, `!!${calendar}`);
  await evaluate(cdp, `${calendar}.querySelector('[data-day] button:not([disabled]), button[data-day]:not([disabled])').click()`);
  await until(cdp, `!${calendar}`);
  assert.notEqual(await evaluate(cdp, 'document.getElementById("date-optional").value'), 'Tomorrow');
}

try {
  for (const [host, path] of Object.entries(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=date-picker`, cdp => verify(cdp, host));
    console.log('Verified Date Picker', host);
  }
} finally {
  closeServer();
}
