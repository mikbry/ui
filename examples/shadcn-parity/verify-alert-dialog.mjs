// Exercise the eight triggers in the seven documented examples, including RTL.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const domState = `(() => {
  const box = (el) => el?.getBoundingClientRect().toJSON() ?? null;
  const slot = name => Array.from(document.querySelectorAll('[data-slot=alert-dialog-' + name + ']')).find(el => el.getClientRects().length);
  return Array.from(document.querySelectorAll('button[aria-haspopup=dialog]'), button => ({
    trigger: box(button), label: button.textContent.trim(),
    open: button.getAttribute('aria-expanded') === 'true',
    panel: box(slot('content')), link: box(slot('content')?.querySelector('a[href="#"]')),
    cancel: box(slot('cancel')), action: box(slot('action')),
  }));
})()`;
let labels;
async function verify(cdp, host) {
  const state = () => evaluate(cdp, host === 'gpu'
    ? "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_alert_dialogs()))"
    : domState, { awaitPromise: true });
  async function click(rect) {
    assert.ok(rect, host + ' missing target');
    const point = { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
    await delay(270);
  }
  async function key(key, windowsVirtualKeyCode) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key, windowsVirtualKeyCode,
        text: type === 'keyDown' && key === 'Enter' ? '\r' : undefined,
      });
    }
    await delay(270);
  }
  for (const width of [320, 700]) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width, height: 820, deviceScaleFactor: 1, mobile: false,
    });
    await delay(450);
    const triggers = await state();
    assert.equal(triggers.length, 8, host);
    labels ??= triggers.map(t => t.label);
    assert.deepEqual(triggers.map(t => t.label), labels);
    for (const i of width === 320 ? triggers.keys() : [0, 5]) {
      const name = [host, width, i, labels[i]].join(' ');
      await click(triggers[i].trigger);
      const dialogs = await state();
      const { panel, action, cancel, link } = dialogs[i];
      assert.deepEqual(dialogs.map(t => t.open), dialogs.map((_, n) => n === i), name);
      assert.ok(panel && action && cancel, name + ' missing content');
      assert.ok(panel.x >= -1 && panel.x + panel.width <= width + 1, name + ' horizontal overflow');
      assert.ok(panel.y >= 0 && panel.y + panel.height <= 820, name + ' vertical overflow');
      if (i === 5) assert.ok(link?.width > 0, name + ' Settings');
      if (i === 0) {
        await click(action);
        assert.equal((await state())[i].open, true, name + ' action stays open');
      }
      if (i % 2) await key('Escape', 27);
      else await click(cancel);
      assert.ok((await state()).every(t => !t.open), name + ' dismiss');
      if (i === 0) {
        await key('Enter', 13);
        assert.ok((await state())[i].open, name + ' restore trigger focus');
        await key('Escape', 27);
      }
    }
  }
  console.log('Verified Alert Dialog', host);
}

try {
  for (const [host, path] of Object.entries(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=alert-dialog`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
