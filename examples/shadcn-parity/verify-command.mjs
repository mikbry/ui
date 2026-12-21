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
    await until(cdp, `${dialog}?.querySelector('[role=combobox]') === document.activeElement`);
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
