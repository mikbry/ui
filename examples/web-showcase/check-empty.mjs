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
    const title = [...document.querySelectorAll('#app h2')].find(h => h.textContent === 'Empty');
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
    return states.map(state => [...state.querySelectorAll('h3, p, button')].map(el => el.textContent));
  })()`);
  assert.deepEqual(labels, [
    ['No results', 'Try a different search.'],
    ['No mentions', 'Mentions will appear here.'],
    ['No projects', 'Create or import a project.', 'Personal workspace', 'New project', 'Import'],
  ]);
  // The media icon is a decorative inline SVG, hidden from assistive technology.
  assert.deepEqual(await evaluate(`states.map(s => [...s.querySelectorAll('.mikui-icon')]
    .map(i => [i.getAttribute('aria-hidden'), !!i.querySelector('svg path')]))`),
    [[], [['true', true]], []]);
  assert.deepEqual(await evaluate("states.map(s => s.querySelector('h3')?.textContent)"),
    ['No results', 'No mentions', 'No projects']);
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
  for (const width of [1024, 360]) {
    await resize(width);
    // Let responsive layout settle before scrolling and the compositor
    // catch up with the scroll before dispatching viewport coordinates.
    const point = await evaluate(`(async () => {
      trusted.length = activations.length = 0;
      const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
      await frame();
      actions[0].scrollIntoView({ block: 'center', behavior: 'instant' });
      await frame();
      await frame();
      const r = actions[0].getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    })()`);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    assert(await evaluate(`innerWidth === ${width} && states.every(s => s.scrollWidth <= s.clientWidth)
      && actions.every(b => {
        const r = b.getBoundingClientRect();
        return r.left >= 0 && r.right <= innerWidth && r.top >= 0 && r.bottom <= innerHeight
          && b.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
      })`), `visible Empty controls at ${width}px`);
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
    assert(await focused(0), `click focused New project at ${width}px`);
    await key('Tab');
    assert(await focused(1));
    assert(await evaluate("actions[1].matches(':focus-visible')"));
    await key(' ');
    await key('Tab', 8);
    assert(await focused(0));
    await key('Enter');
    assert.deepEqual(await evaluate('trusted'), [true, true, true]);
    assert.deepEqual(await evaluate('activations'), ['Empty: New project', 'Empty: Import', 'Empty: New project']);
  }
  // Spinner is passive. Shift+Tab returns to Document after both widths
  // so keyboard scrolling cannot move the next click target.
  await key('Tab', 8);
  assert(await evaluate("document.activeElement === document.querySelector('.context-menu-trigger')"));
  await key('Tab');
  assert(await focused(0));
}
