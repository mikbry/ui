import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

// Run with the grouped showcase built, via examples/dialog-dom/check.mjs --menubar.
export async function checkMenubar({ evaluate, send, origin }) {
  const selector = '[role="menubar"][aria-label="Document commands"]';
  await send('Emulation.setDeviceMetricsOverride', {
    width: 1024, height: 820, deviceScaleFactor: 1, mobile: false,
  });
  const navigation = await send('Page.navigate', { url: origin });
  assert(!navigation.errorText, navigation.errorText);
  const end = Date.now() + 10000;
  while (!await evaluate(`!!document.querySelector(${JSON.stringify(selector)})`) && Date.now() < end) {
    await delay(25);
  }
  assert(await evaluate(`!!document.querySelector(${JSON.stringify(selector)})`), 'grouped showcase mounts Menubar');
  await evaluate(`
    window.bar = document.querySelector(${JSON.stringify(selector)});
    window.triggers = [...bar.querySelectorAll('.mikui-menubar-trigger')];
    window.menu = i => document.getElementById(triggers[i].getAttribute('aria-controls'));
    window.row = (i, j) => menu(i).children[j];
    window.before = document.createElement('button');
    window.after = document.createElement('button');
    before.textContent = 'Previous control';
    after.textContent = 'Next control';
    bar.before(before);
    bar.after(after);
    window.commands = [];
    const log = console.log;
    console.log = (...args) => { if (/^Menu \\d/.test(args[0])) commands.push(args[0]); log(...args); };
    window.lastClick = null;
    document.addEventListener('click', event => { window.lastClick = event; }, true);
    bar.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
  `);
  const active = expression => evaluate(`document.activeElement === ${expression}`);
  const open = i => evaluate(`!menu(${i}).hidden && triggers[${i}].getAttribute('aria-expanded') === 'true'`);
  const openCount = () => evaluate('triggers.filter((_, i) => !menu(i).hidden).length');
  const code = { Tab: 9, Enter: 13, Escape: 27, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, ' ': 32 };
  const key = async (value, modifiers = 0, autoRepeat = false) => {
    const args = { key: value, code: value === ' ' ? 'Space' : value, windowsVirtualKeyCode: code[value], modifiers };
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, autoRepeat });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  };
  const pointer = async (expression, click = false) => {
    const { x, y, matches, hit } = await evaluate(`(() => {
      const target = (${expression});
      const r = target.getBoundingClientRect();
      const x = r.x + r.width / 2, y = r.y + r.height / 2;
      const hit = document.elementFromPoint(x, y);
      return { x, y, matches: target.contains(hit), hit: hit?.id || hit?.tagName };
    })()`);
    assert(matches, `${expression} is reachable at (${x}, ${y}); hit ${hit ?? 'outside the viewport'}`);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
    if (click) {
      const args = { x, y, button: 'left', clickCount: 1 };
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...args });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...args });
    }
  };

  assert(await evaluate(`triggers.every((trigger, i) =>
    trigger.getAttribute('aria-haspopup') === 'menu' &&
    menu(i).getAttribute('aria-labelledby') === trigger.id &&
    menu(i).getAttribute('role') === 'menu')`));
  assert.deepEqual(await evaluate('triggers.map(trigger => trigger.tabIndex)'), [0, -1, -1, -1]);
  await evaluate('before.focus()');
  await key('Tab');
  assert(await active('triggers[0]'));
  await key('ArrowLeft');
  assert(await active('triggers[3]'), 'closed bar wraps through its enabled triggers');
  await key('ArrowLeft');
  assert(await active('triggers[1]'), 'disabled trigger is skipped');
  await key('ArrowUp');
  assert(await active('row(1, 1)'), 'Up opens on the last row');
  await key('ArrowLeft');
  assert(await active('row(0, 0)'), 'horizontal movement keeps the bar open');
  assert.equal(await openCount(), 1);
  await key('ArrowUp');
  assert(await active('row(0, 1)'), 'vertical movement wraps past disabled rows');
  await key(' ', 0, true);
  assert(await open(0), 'repeated activation leaves the menu open');
  await key(' ');
  assert(await active('triggers[0]'));
  assert.equal(await openCount(), 0);
  assert.deepEqual(await evaluate('commands'), ['Menu 0, item 1']);
  await key('Enter');
  await key('Tab');
  assert(await active('after'), 'Tab leaves an open menubar');
  assert.equal(await openCount(), 0);
  await key('Tab', 8);
  assert(await active('triggers[0]'));
  await key('Enter');
  await key('Tab', 8);
  assert(await active('before'), 'Shift-Tab leaves an open menubar');
  assert.equal(await openCount(), 0);

  // Keyboard focus can scroll the grouped showcase. Center the bar again
  // and let the scroll reach the compositor before sending viewport input.
  await evaluate(`(async () => {
    bar.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  })()`);
  await pointer('triggers[0]');
  assert.equal(await openCount(), 0, 'hover does not open a closed bar');
  await pointer('triggers[0]', true);
  assert(await evaluate('lastClick?.isTrusted && triggers[0].contains(lastClick.target)'),
    'Chrome delivered a trusted click to the first trigger');
  assert(await open(0), 'click opens the first menu');
  assert(await active('row(0, 0)'), 'click focuses the first enabled row');
  await pointer('triggers[0]', true);
  assert.equal(await openCount(), 0, 'click on the open trigger toggles it closed');
  await pointer('triggers[0]', true);
  await pointer('triggers[1]');
  assert(await open(1), 'hover switches the open menu');
  assert.equal(await openCount(), 1);
  assert(await active('row(1, 0)'));
  await pointer('triggers[2]');
  assert(await open(1), 'disabled trigger does not take pointer ownership');
  await pointer('row(1, 1)', true);
  assert(await active('triggers[1]'));
  assert.deepEqual(await evaluate('commands'), ['Menu 0, item 1', 'Menu 1, item 1']);
  await pointer('triggers[0]', true);
  await pointer('row(0, 2)', true);
  assert(await open(0), 'disabled row does not activate or dismiss');
  assert.equal((await evaluate('commands')).length, 2);
  await key('Escape');
  assert(await active('triggers[0]'));
  assert.equal(await openCount(), 0);
  await key('ArrowDown');
  // The open menu can cover the following control in the grouped preview.
  // Click the preceding control to exercise an actual outside press.
  await pointer('before', true);
  assert.equal(await openCount(), 0);
  assert(await active('before'), 'outside press leaves focus with its target');
  await evaluate('triggers[0].focus()');
  await key('Enter');
  await evaluate('before.focus()');
  assert.equal(await openCount(), 0, 'focus leaving the bar dismisses without stealing it');
  assert(await active('before'));

  // Both controls share the grouped showcase and listen for outside presses.
  await evaluate(`
    window.field = document.querySelector('[role="combobox"][aria-label="Project framework"]');
    window.list = document.getElementById(field.getAttribute('aria-controls'));
    field.focus({ preventScroll: true });
  `);
  assert(await evaluate(`list?.matches('[role="listbox"]') && field.closest('.combobox').contains(list)`),
    'Combobox controls its own listbox');
  await key('ArrowDown');
  await key('ArrowDown');
  assert(await evaluate(`field.getAttribute('aria-expanded') === 'true' &&
    document.getElementById(field.getAttribute('aria-activedescendant')) === list.children[2] &&
    list.children[2].textContent === 'Yew'`),
    'Combobox skips the disabled option and points to Yew');
  assert.equal(await openCount(), 0);
  await pointer('triggers[0]', true);
  assert(await open(0));
  assert(await active('row(0, 0)'));
  assert(await evaluate(`field.getAttribute('aria-expanded') === 'false' &&
    !field.hasAttribute('aria-activedescendant') && field.value === ''`),
    'opening Menubar dismisses Combobox without committing its highlight');
  await evaluate('field.focus()');
  assert.equal(await openCount(), 0);
  assert(await active('field'));
}
