import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

// Run through the shared Chrome driver with --empty.
export async function checkEmpty({ evaluate, send, origin }) {
  const resize = width => send('Emulation.setDeviceMetricsOverride', {
    width, height: 800, deviceScaleFactor: 1, mobile: false,
  });
  await resize(1024);
  await send('Page.navigate', { url: origin });
  const ready = "document.querySelector('#app')?.textContent.includes('Personal workspace')";
  const end = Date.now() + 10000;
  while (!await evaluate(ready) && Date.now() < end) await delay(25);
  assert(await evaluate(ready), 'grouped Empty section mounted');

  const labels = await evaluate(`(() => {
    const title = [...document.querySelectorAll('#app p')].find(p => p.textContent === 'Empty');
    window.states = [...title.nextElementSibling.children];
    window.actions = [...title.parentElement.querySelectorAll('button')];
    window.activations = [];
    window.trusted = [];
    const log = console.log;
    console.log = (...args) => {
      if (args[0]?.startsWith('Empty: ')) activations.push(args[0]);
      log(...args);
    };
    for (const button of actions) {
      button.addEventListener('click', event => trusted.push(event.isTrusted));
    }
    return states.map(state => [...state.querySelectorAll('p, button')].map(el => el.textContent));
  })()`);
  assert.deepEqual(labels, [
    ['No results', 'Try a different search.'],
    ['@', 'No mentions', 'Mentions will appear here.'],
    ['No projects', 'Start a project or import one.', 'Personal workspace', 'New project', 'Import'],
  ]);
  assert(await evaluate(`actions.length === 2 && actions.every(b => b.tabIndex === 0 && !b.disabled && b.offsetHeight >= 36)
    && states.every(s => getComputedStyle(s).alignItems === 'center')`));

  const key = async (key, modifiers = 0) => {
    const windowsVirtualKeyCode = { Tab: 9, Enter: 13, ' ': 32 }[key];
    const args = { key, code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode, modifiers };
    const text = key === 'Enter' ? '\r' : key === ' ' ? ' ' : '';
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, text, unmodifiedText: text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  };
  const focused = i => evaluate(`document.activeElement === actions[${i}]`);
  const point = await evaluate(`(async () => {
    actions[0].scrollIntoView({ block: 'center', behavior: 'instant' });
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const r = actions[0].getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  })()`);
  for (const type of ['mousePressed', 'mouseReleased']) {
    await send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
  }
  assert(await focused(0));
  await key('Tab');
  assert(await focused(1));
  assert(await evaluate("actions[1].matches(':focus-visible')"));
  await key(' ');
  await key('Tab', 8);
  assert(await focused(0));
  await key('Enter');
  assert.deepEqual(await evaluate('trusted'), [true, true, true]);
  assert.deepEqual(await evaluate('activations'), ['Empty: New project', 'Empty: Import', 'Empty: New project']);
  await key('Tab', 8);
  assert(await evaluate('!states.some(s => s.contains(document.activeElement))'));
  await resize(360);
  assert(await evaluate('states.every(s => s.scrollWidth <= s.clientWidth)'), 'narrow states fit');
}
