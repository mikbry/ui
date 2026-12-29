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
      // Five pixels from the window's edge, as the reference; a panel without room for them stays inside.
      const room = document.documentElement.clientWidth - r.width;
      const left = Math.max(0, Math.min(room, Math.max(5, Math.min(room - 5, anchor.left + (anchor.width - r.width) / 2))));
      const top = anchor.bottom + 4 + r.height <= document.documentElement.clientHeight
        ? anchor.bottom + 4 : Math.max(0, anchor.top - 4 - r.height);
      return Math.abs(r.left - left) < 1 && Math.abs(r.top - top) < 1
        && r.left >= 0 && r.top >= 0 && r.right <= document.documentElement.clientWidth && r.bottom <= document.documentElement.clientHeight;
    })()`), `the panel stands below or above its trigger, inside the window at ${width}px`);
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
    await click('triggers[1]');
    assert(await evaluate('panels.every(p => p.matches(":popover-open"))'));
    // A real focusable target also sends focusin after pointerdown.
    await evaluate(`
      window.outside = document.body.appendChild(document.createElement('button'));
      outside.style.cssText = 'position:fixed;left:1px;top:1px;width:24px;height:24px;z-index:9999';
      window.presses = [];
      outside.onpointerdown = e => presses.push([e.isTrusted, ...panels.map(p => p.hidden)]);
    `);
    await click('outside');
    assert.deepEqual(await evaluate('presses'), [[true, false, true]]);
    assert(await evaluate('!panels[0].hidden && panels[1].hidden && document.activeElement === outside'));
    await click('outside');
    assert.deepEqual(await evaluate('presses[1]'), [true, true, true]);
    await evaluate('outside.remove()');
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
  await checkVisualViewport({ evaluate, send, origin, click });
}

async function checkVisualViewport({ evaluate, send, origin, click }) {
  await send('Emulation.setDeviceMetricsOverride', {
    width: 480, height: 760, deviceScaleFactor: 1, mobile: true,
  });
  await send('Page.navigate', { url: origin + '/?popover' });
  const until = async expression => {
    const end = Date.now() + 5000;
    while (!await evaluate(expression) && Date.now() < end) await delay(30);
    assert(await evaluate(expression), expression);
  };
  await until('!!document.querySelector("[data-slot=popover-trigger]")');
  await evaluate(`
    window.trigger = document.querySelector('[data-slot=popover-trigger]');
    window.panel = document.getElementById(trigger.getAttribute('aria-controls'));
    trigger.parentElement.style.cssText = 'position:fixed;left:100px;top:324px;z-index:10';
    document.body.style.height = '2000px';
    window.scrollTo({top:200, behavior:'instant'});
    window.v = visualViewport;
    window.events = [];
    for (const name of ['scroll', 'resize']) v.addEventListener(name, e => events.push([name, e.isTrusted]));
    trigger.onpointerdown = e => events.push(['press', e.isTrusted]);
    window.bounds = () => panel.getBoundingClientRect();
    window.anchor = () => trigger.getBoundingClientRect();
    window.near = (a,b) => Math.abs(a-b) < 1;
  `);
  await until('scrollY === 200');
  await click('trigger');
  assert(await evaluate('events.some(([name]) => name === "press") && near(bounds().top, anchor().bottom + 4)'));
  // Resize only the visual viewport with the panel already open.
  await send('Emulation.setPageScaleFactor', { pageScaleFactor: 4 });
  await until('v.scale === 4 && v.width < innerWidth && v.height < innerHeight && near(bounds().width,v.width) && near(bounds().height,v.height)');
  await send('Emulation.setPageScaleFactor', { pageScaleFactor: 2 });
  await until('v.scale === 2 && near(bounds().width,v.width) && near(bounds().bottom,anchor().top - 4)');
  // Pan without moving the layout viewport. The same anchor now fits below.
  await send('Input.synthesizeScrollGesture', {
    x: 10, y: 15, xDistance: -90, yDistance: -272, gestureSourceType: 'mouse', preventFling: true,
  });
  await until(`v.offsetLeft > 0 && v.offsetTop > 0 && scrollY === 200 &&
    near(bounds().left + scrollX, v.pageLeft) && near(bounds().width, v.width) &&
    near(bounds().top, anchor().bottom + 4) && bounds().bottom + scrollY <= v.pageTop + v.height`);
  assert(await evaluate(`events.every(([,trusted]) => trusted) &&
    ['resize','scroll'].every(type => events.some(([name]) => name === type))`));
  console.log('Zoom and pan', await evaluate(`({
    scale:v.scale, page:[v.pageLeft,v.pageTop], scroll:[scrollX,scrollY],
    visible:[v.width,v.height], panel:bounds().toJSON()
  })`));
}

// The Dialog fixture can mount independent renderer roots in either order.
export async function checkPopupOwners({ evaluate, click, press }) {
  const outside = async () => {
    await press('mousePressed');
    await press('mouseReleased');
  };
  const counts = () => evaluate(`[window,document,visualViewport].map(target =>
    registrations.filter(r => r.active && r.target === target).length)`);
  const baseline = await counts();
  await evaluate(`
    window.mountSettings = (parent, id) => {
      const root = recipe.mount_popover(parent);
      root.id = id;
      return { root, trigger:root.querySelector('[data-slot=popover-trigger]'),
        panel:root.querySelector('[data-slot=popover-content]') };
    };
    window.a = mountSettings(document.body,'first');
    window.b = mountSettings(document.body,'second');
    window.popupStates = () => [a.panel.hidden,b.panel.hidden];
    window.outsidePresses = [];
    document.onpointerdown = e => outsidePresses.push(e.isTrusted);
  `);
  // Programmatic setup keeps both siblings open. Reversing the open order
  // with the same listeners must reverse which one gets the trusted press.
  for (const [first, last] of [['a','b'], ['b','a']]) {
    await evaluate(`${first}.trigger.click(); ${last}.trigger.click()`);
    assert.deepEqual(await evaluate('popupStates()'), [false,false]);
    await outside();
    assert.deepEqual(await evaluate('popupStates()'), [last === 'a', last === 'b']);
    await outside();
    assert.deepEqual(await evaluate('popupStates()'), [true,true]);
  }
  // Update the older editor while the newer panel is open. Filtering
  // must not promote the Combobox or give it the next outside press.
  await evaluate(`
    a.trigger.click();
    window.editor = a.panel.querySelector('[role=combobox]');
    editor.click();
    b.trigger.click();
    editor.value = 'Pe';
    editor.dispatchEvent(new InputEvent('input', {bubbles:true}));
  `);
  const editing = '!a.panel.querySelector(".combobox-popup").hidden';
  assert(await evaluate(editing));
  await outside();
  assert.deepEqual(await evaluate('popupStates()'), [false,true]);
  assert(await evaluate(editing));
  await outside();
  assert(!await evaluate(editing));
  assert(await evaluate('!a.panel.hidden'));
  await outside();
  await evaluate('recipe.unmount_popup(b.root)');
  await click('#first [data-slot=popover-trigger]');
  // Install the child after the parent so the parent's document listener
  // runs first, the reverse of the ordinary declarative showcase tree.
  await evaluate("window.b = mountSettings(a.panel,'child')");
  await click('#child [data-slot=popover-trigger]');
  await click('#child [role=combobox]');
  assert(await evaluate('!b.panel.querySelector(".combobox-popup").hidden'));
  await outside();
  assert(await evaluate('b.panel.querySelector(".combobox-popup").hidden'));
  assert.deepEqual(await evaluate('popupStates()'), [false,false]);
  await outside();
  assert.deepEqual(await evaluate('popupStates()'), [false,true]);
  await click('#child [data-slot=popover-trigger]');
  await evaluate(`window.addEventListener("pointerdown", function retire() {
    window.removeEventListener("pointerdown", retire, true);
    recipe.unmount_popup(b.root);
  }, true)`);
  await outside();
  assert(await evaluate('!b.root.isConnected && !a.panel.hidden'));
  await outside();
  assert(await evaluate('a.panel.hidden && outsidePresses.length >= 11 && outsidePresses.every(Boolean)'));
  await evaluate('document.onpointerdown = null; recipe.unmount_popup(a.root)');
  assert.deepEqual(await counts(), baseline, 'all popup listeners retired, including visual viewport');

  // Exercise an absent API separately from the real zoom and pan checks.
  await evaluate(`
    window.viewportDescriptor = Object.getOwnPropertyDescriptor(window, 'visualViewport');
    Object.defineProperty(window, 'visualViewport', {configurable:true, value:undefined});
    window.fallback = mountSettings(document.body,'fallback');
  `);
  await click('#fallback [data-slot=popover-trigger]');
  assert(await evaluate(`fallback.panel.matches(':popover-open') &&
    parseFloat(fallback.panel.style.maxWidth) === document.documentElement.clientWidth &&
    parseFloat(fallback.panel.style.maxHeight) === document.documentElement.clientHeight`));
  await evaluate(`
    recipe.unmount_popup(fallback.root);
    if (viewportDescriptor) void Object.defineProperty(window, 'visualViewport', viewportDescriptor);
    else delete window.visualViewport;
  `);
  assert.deepEqual(await counts(), baseline);
}
