import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

// Run through examples/dialog-dom/check.mjs --popover.
export async function checkPopover({ evaluate, send, origin }) {
  const key = async (key, windowsVirtualKeyCode) => {
    const code = key === ' ' ? 'Space' : key;
    for (const type of ['keyDown', 'keyUp']) {
      const text = type === 'keyDown' && key === 'Enter' ? '\r' : '';
      await send('Input.dispatchKeyEvent', { type, key, code, windowsVirtualKeyCode, text });
    }
  };
  const click = async target => {
    const point = await evaluate(`(() => {
      const r = (${target}).getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    })()`);
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
  };
  for (const [width, route] of [[1000, '/'], [260, '/?popover']]) {
    await send('Emulation.setDeviceMetricsOverride', { width, height: 660, deviceScaleFactor: 1, mobile: false });
    await send('Page.navigate', { url: origin + route });
    const deadline = Date.now() + 10000;
    while (!await evaluate('!!document.querySelector("[data-slot=popover-trigger]")') && Date.now() < deadline) await delay(40);
    await evaluate(`
      window.triggers = [...document.querySelectorAll('[data-slot=popover-trigger]')];
      window.panels = triggers.map(t => document.getElementById(t.getAttribute('aria-controls')));
      window.field = document.getElementById('layer-width');
      window.trusted = [];
      for (const name of ['keydown', 'pointerdown', 'click']) document.addEventListener(name, e => trusted.push(e.isTrusted), true);
      triggers[0].scrollIntoView({block:'center',behavior:'instant'});
    `);
    await delay(70);
    assert.equal(await evaluate('!!document.querySelector("#toast-preview")'), route === '/');
    assert.equal(await evaluate('!!document.querySelector("#item-preview")'), route === '/');
    assert(await evaluate('panels.length === 2 && panels.every(p => p.hidden)'));
    await click('triggers[0]');
    assert(await evaluate(`document.activeElement === field && triggers[0].ariaExpanded === "true"
      && panels[0].getAttribute('aria-label') === 'Dimensions' && panels[0].role === 'dialog'`));
    assert(await evaluate(`(() => {
      const r = panels[0].getBoundingClientRect();
      const anchor = triggers[0].getBoundingClientRect();
      const left = Math.max(0, Math.min(document.documentElement.clientWidth - r.width, anchor.left + (anchor.width - r.width) / 2));
      const top = anchor.bottom + 4 + r.height <= document.documentElement.clientHeight
        ? anchor.bottom + 4 : Math.max(0, anchor.top - 4 - r.height);
      return Math.abs(r.left - left) < 1 && Math.abs(r.top - top) < 1
        && r.left >= 0 && r.top >= 0 && r.right <= document.documentElement.clientWidth && r.bottom <= document.documentElement.clientHeight;
    })()`));
    assert.deepEqual(await evaluate(`(() => {
      const body = getComputedStyle(panels[0].firstElementChild);
      return [body.display, body.flexDirection, body.gap, body.padding];
    })()`), ['flex', 'column', '8px', '16px']);
    await send('Input.insertText', {text: '7'});
    await key('Tab', 9);
    await key(' ', 32);
    assert(await evaluate('document.getElementById("layer-lock").checked'));
    await key('Tab', 9);
    await key('Enter', 13);
    assert.deepEqual(await evaluate('[panels[1].hidden, document.activeElement.id]'), [false, 'layer-height']);
    await key('Escape', 27);
    assert(await evaluate('panels[1].hidden && !panels[0].hidden && document.activeElement === triggers[1]'));
    await key('Escape', 27);
    assert(await evaluate('panels[0].hidden && document.activeElement === triggers[0]'));
    await key(' ', 32);
    assert(await evaluate('document.activeElement === field && field.value.includes("7")'));
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', { type, x: 1, y: 1, button: 'left', clickCount: 1 });
    }
    assert(await evaluate('panels[0].hidden && trusted.length >= 8 && trusted.every(Boolean)'));
    if (route === '/?popover') {
      // A transformed containing block normally traps and clips fixed descendants.
      // Give Chrome a non-overlay scrollbar even on hosts using overlay scrollbars.
      const [usable, full] = await evaluate(`(() => {
        const style = document.head.appendChild(document.createElement('style'));
        style.textContent = 'html{overflow-y:scroll;scrollbar-gutter:stable}html::-webkit-scrollbar{width:17px}';
        const host = triggers[0].parentElement;
        host.style.cssText = 'position:fixed;bottom:8px;left:8px;transform:translateX(11px) scale(.9);overflow:hidden;width:180px;height:48px;z-index:10';
        return [document.documentElement.clientWidth, innerWidth];
      })()`);
      assert(usable < full, `expected a classic scrollbar, got ${usable}/${full}`);
      await click('triggers[0]');
      assert(await evaluate(`(() => {
        const r = panels[0].getBoundingClientRect();
        const a = triggers[0].getBoundingClientRect();
        const f = field.getBoundingClientRect();
        return a.bottom > innerHeight - 40 && Math.abs(r.bottom + 4 - a.top) < 1
          && r.left >= 0 && r.right <= document.documentElement.clientWidth
          && r.width === document.documentElement.clientWidth && r.top >= 0
          && document.elementFromPoint(f.x + 5, f.y + 5) === field;
      })()`), 'the unclipped panel flips above the transformed trigger and fits the usable viewport');
      await click('field');
      assert(await evaluate('document.activeElement === field && trusted.every(Boolean)'));
      await key('Escape', 27);
      assert(await evaluate('panels[0].hidden && document.activeElement === triggers[0]'));
    }
    if (route === '/') {
      // Dismissing a non-modal panel must leave the Item action in control.
      await click('triggers[0]');
      await evaluate(`
        window.openItem = document.querySelector('#item-preview button');
        openItem.scrollIntoView({block:'center', behavior:'instant'});
      `);
      assert(await evaluate('!panels[0].hidden && document.activeElement === field'));
      await click('openItem');
      assert(await evaluate('panels[0].hidden && document.activeElement === openItem'));
      assert.equal(await evaluate('document.querySelector("#item-status").textContent'), 'Open (1)');
    }
  }
}
