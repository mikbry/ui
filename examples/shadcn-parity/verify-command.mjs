import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const examples = ['basic', 'shortcuts', 'groups', 'scrollable'];
const dialog = 'document.querySelector("dialog[open], [role=dialog][data-open]")';
const focus = "import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_focused_control())";

async function press(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key, windowsVirtualKeyCode, code: key.length === 1 ? `Key${key.toUpperCase()}` : key,
      text: key.length === 1 && type === 'keyDown' ? key : undefined,
    });
  }
}

async function until(cdp, expression) {
  for (let attempt = 0; attempt < 25; attempt++) {
    if (await evaluate(cdp, expression, { awaitPromise: true })) return;
    await delay(50);
  }
  assert.ok(await evaluate(cdp, expression, { awaitPromise: true }), expression);
}

// The reference moves the focus into its dialog in an animation frame. In the
// first seconds of a CI job that took longer than `until` waits, in 2 of 3 runs.
// A late focus is said in the log; one that never comes says what holds it.
const FOCUS_MS = 10000;
async function untilFocused(cdp, host, id) {
  const focused = `${dialog}?.querySelector('[role=combobox]') === document.activeElement`;
  const started = Date.now();
  await evaluate(cdp, `(() => {
    const seen = window.__frames = { count: 0, on: true };
    const next = () => { seen.count++; if (seen.on) requestAnimationFrame(next); };
    requestAnimationFrame(next);
  })()`);
  let ok;
  while (!(ok = await evaluate(cdp, focused)) && Date.now() - started < FOCUS_MS) await delay(50);
  const ms = Date.now() - started;
  const state = await evaluate(cdp, `(() => {
    const name = e => e && [e.tagName, e.getAttribute('role'), e.textContent.trim().slice(0, 40)].join(' ');
    window.__frames.on = false;
    return JSON.stringify({
      frames: window.__frames.count, pageHasFocus: document.hasFocus(), active: name(document.activeElement),
      dialogs: [...document.querySelectorAll('dialog, [role=dialog]')].map(e =>
        [...e.attributes].filter(a => a.name === 'open' || a.name.startsWith('data-')).map(a => a.name).join(' ')),
    });
  })()`);
  assert.ok(ok, `${host} ${id}: no focus in the search field of the dialog after ${ms} ms: ${state}`);
  if (ms > 1000) console.log(`${host} ${id}: the focus came after ${ms} ms: ${state}`);
}

async function verify(cdp, host) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 320, height: 820, deviceScaleFactor: 1, mobile: false,
  });
  const canvas = host === 'gpu';
  const selector = id => `[data-example="${id}"], .sample-id-${id}`;
  if (canvas) {
    await evaluate(cdp, 'document.querySelector("canvas").focus()');
    assert.equal(await evaluate(cdp, focus, { awaitPromise: true }), 'Command: ');
    await press(cdp, 'z', 90);
    assert.equal(await evaluate(cdp, focus, { awaitPromise: true }), 'Command: z');
    await press(cdp, 'Backspace', 8);
  } else {
    await evaluate(cdp, `document.querySelector('${selector('demo')}').querySelector('[role=combobox]').focus()`);
    await cdp.send('Input.insertText', { text: 'billing' });
    await until(cdp, `[...document.querySelector('${selector('demo')}').querySelectorAll('[role=option]')].filter(e => e.getClientRects().length).length === 1`);
  }

  for (const id of examples) {
    if (canvas) {
      await press(cdp, 'Tab', 9);
      await until(cdp, `${focus}.then(label => label === 'Button: Open Menu')`);
      await press(cdp, 'Enter', 13);
    } else {
      await evaluate(cdp, `(() => {
        const button = document.querySelector('${selector(id)}').querySelector('button');
        button.focus();
        button.click();
      })()`);
    }
    await untilFocused(cdp, host, id);
    const labels = await evaluate(cdp, `[...${dialog}.querySelectorAll('[role=option]')].map(e => e.textContent.trim())`);
    assert.equal(labels.length, id === 'groups' ? 6 : id === 'scrollable' ? 23 : 3, host);
    if (id === 'scrollable') {
      assert.ok(await evaluate(cdp, `(() => {
        const list = ${dialog}.querySelector('[role=listbox]');
        return list.scrollHeight > list.clientHeight;
      })()`), host);
      await cdp.send('Input.insertText', { text: 'Editor' });
      await until(cdp, `[...${dialog}.querySelectorAll('[role=option]')].filter(e => e.getClientRects().length).length === 2`);
      await press(cdp, 'ArrowDown', 40);
      const selected = await evaluate(cdp, `${dialog}.querySelector('[role=option][aria-selected=true]')?.textContent.trim()`);
      assert.match(selected, /Editor/, host);
    }
    await press(cdp, 'Escape', 27);
    await until(cdp, `${dialog} === null`);
    if (canvas) {
      await until(cdp, `${focus}.then(label => label === 'Button: Open Menu')`);
    } else {
      await until(cdp, 'document.activeElement?.textContent.trim() === "Open Menu"');
    }
  }
  console.log('Verified Command', host);
}

try {
  for (const [host, path] of Object.entries(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=command`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
