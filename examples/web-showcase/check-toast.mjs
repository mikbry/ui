// Reuse the grouped showcase server and Chrome session with check-resizable.mjs --toast.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkToast({ send, evaluate, origin }) {
  const until = async (test, message) => {
    const end = Date.now() + 6000;
    while (Date.now() < end) {
      if (await evaluate(test)) return;
      await delay(25);
    }
    assert.fail(message);
  };
  const key = async (key, modifiers = 0) => {
    const [code, windowsVirtualKeyCode, text = ''] = {
      Tab: ['Tab', 9], Enter: ['Enter', 13, '\r'], ' ': ['Space', 32, ' '],
      Escape: ['Escape', 27],
    }[key];
    const args = { key, code, windowsVirtualKeyCode, modifiers };
    await send('Input.dispatchKeyEvent', { ...args, type: 'keyDown', text, unmodifiedText: text });
    await send('Input.dispatchKeyEvent', { ...args, type: 'keyUp' });
  };
  const click = async target => {
    const point = await evaluate(`(() => {
      const el = ${target};
      const {x, y, width, height} = el.getBoundingClientRect();
      const p = { x: x + width / 2, y: y + height / 2 };
      return document.elementFromPoint(p.x, p.y) === el && p;
    })()`);
    assert(point, `hittable ${target}`);
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', { ...point, type, button: 'left', clickCount: 1 });
    }
  };

  await send('Emulation.setEmulatedMedia', {
    features: [{ name: 'prefers-reduced-motion', value: 'reduce' }],
  });
  await send('Page.navigate', { url: origin });
  await until('!!document.querySelector("#toast-example [role=log]")', 'Toast mounted');
  await evaluate(`
    window.group = document.querySelector('#toast-preview');
    window.show = document.querySelector('#toast-show');
    window.timed = document.querySelector('#toast-timed');
    window.corner = document.querySelector('#toast-corner');
    window.list = () => group.querySelector('ol');
    window.log = () => group.querySelector('[role=log]');
    window.row = () => list().firstElementChild;
    window.control = i => row().querySelectorAll('button')[i];
    window.focused = el => document.activeElement === el;
    window.trusted = [];
    for (const type of ['keydown', 'pointerdown', 'click']) {
      group.addEventListener(type, e => trusted.push([type, e.isTrusted]), true);
    }
    // Track pending host wakes without changing deadlines or faking time.
    window.wakes = new Set();
    const later = window.setTimeout.bind(window), cancel = window.clearTimeout.bind(window);
    window.setTimeout = (fn, ms, ...args) => {
      if (ms < 2900 || ms > 3000) return later(fn, ms, ...args);
      const id = later(() => { wakes.delete(id); fn(...args); }, ms);
      wakes.add(id);
      return id;
    };
    window.clearTimeout = id => { wakes.delete(id); cancel(id); };
    group.scrollIntoView({block:'center', behavior:'instant'});
  `);
  assert(await evaluate('!log().childElementCount && !list().childElementCount'));
  await click('show');
  assert(await evaluate('focused(show) && !wakes.size'));
  assert(await evaluate(`row().getBoundingClientRect().top === 12 &&
    row().getBoundingClientRect().right === document.documentElement.clientWidth - 12`));
  await evaluate('window.first = row(); window.entry = log().firstElementChild;');
  await key('Escape');
  assert(await evaluate('focused(show) && row() === first'), 'host Escape stays outside the list');
  const { nodes } = await send('Accessibility.getFullAXTree');
  const named = (role, name) => nodes.find(n => n.role.value === role && n.name?.value === name);
  const live = named('log', 'Notifications');
  assert(live && named('list', 'Notifications'));
  for (const [name, value] of [['live', 'polite'], ['atomic', false], ['relevant', 'additions']]) {
    assert.equal(live.properties.find(p => p.name === name)?.value.value, value);
  }
  for (const label of ['Mark read', 'Minimise', 'Dismiss']) assert(named('button', label));
  await key('Tab');
  assert(await evaluate('focused(timed)'));
  await key('Tab');
  assert(await evaluate('focused(control(0))'));
  await key('Enter');
  assert(await evaluate('control(0).disabled && focused(control(2))'));
  await key('Tab');
  assert(await evaluate('focused(document.querySelector("#resizable-preview summary"))'), 'Tab leaves the stack');
  await key('Tab', 8);
  await key('Tab', 8);
  await key(' ');
  assert(await evaluate(`control(1).textContent === 'Restore' && control(1).ariaExpanded === 'false'`));
  await click('control(1)');
  assert(await evaluate(`control(1).textContent === 'Minimise' && row() === first &&
    log().firstElementChild === entry && log().childElementCount === 1`));
  await key('Escape', 2);
  assert(await evaluate('row() === first'));
  await key('Escape');
  assert(await evaluate('focused(show) && !row() && !log().childElementCount'));

  await evaluate(`corner.value = 'bottom'; corner.dispatchEvent(new Event('change'))`);
  await until('corner.value === "bottom" && !!list()', 'bottom corner mounted');
  await click('show');
  await evaluate('window.older = row()');
  await click('timed');
  await click('timed');
  assert(await evaluate(`focused(timed) && wakes.size === 1 && row().getBoundingClientRect().bottom === document.documentElement.clientHeight - 12 &&
    older.getBoundingClientRect().bottom < row().getBoundingClientRect().top`));
  await click('control(2)');
  assert(await evaluate('focused(control(2)) && wakes.size === 1'));
  await evaluate('show.focus()');
  await until('row() === older && wakes.size === 0', 'unfocused expiry, no idle wake');
  assert(await evaluate('focused(show) && log().childElementCount === 1'));
  await click('timed');
  await click('control(2)');
  assert(await evaluate('!wakes.size && row() === older'));
  await click('timed');
  await evaluate('window.stale = list(); window.oldLog = log()');
  await click('group.querySelector("summary")');
  await until('!list() && !stale.isConnected && !oldLog.isConnected && !wakes.size', 'scope disposal');
  const { result } = await send('Runtime.evaluate', { expression: 'stale' });
  const { listeners } = await send('DOMDebugger.getEventListeners', { objectId: result.objectId });
  assert.equal(listeners.length, 0);
  await click('group.querySelector("summary")');
  await until('list() && list() !== stale && !row() && !log().childElementCount', 'fresh preview');
  await click('show');
  await send('Emulation.setDeviceMetricsOverride', {
    width: 320, height: 600, deviceScaleFactor: 1, mobile: false,
  });
  assert(await evaluate(`row().getBoundingClientRect().left === 12 &&
    row().getBoundingClientRect().right === document.documentElement.clientWidth - 12 &&
    list().scrollWidth === list().clientWidth`), 'narrow viewport fits both gutters');
  const events = await evaluate('trusted');
  for (const kind of ['keydown', 'pointerdown', 'click']) {
    assert(events.some(([type, trusted]) => type === kind && trusted));
  }
  console.log('PASS Toast placement, trusted keys and pointer, accessibility tree, retention, expiry, disposal and reentry');
}
