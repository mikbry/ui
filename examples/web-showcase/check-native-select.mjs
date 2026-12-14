import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkNativeSelect({ evaluate, send, origin }) {
  await send('Page.navigate', { url: origin });
  const ready = 'document.querySelectorAll("select[data-slot=native-select]").length === 3';
  const deadline = Date.now() + 30000;
  while (!await evaluate(ready) && Date.now() < deadline) await delay(50);
  assert(await evaluate(ready), 'grouped Native Select examples mounted');
  const setup = await evaluate(`(() => {
    const controls = [...document.querySelectorAll('select[data-slot=native-select]')];
    const [fruit, delivery, region] = controls;
    const form = document.createElement('form');
    fruit.parentNode.before(form);
    controls.forEach(control => form.append(control.parentNode));
    window.fruit = fruit;
    window.changes = [];
    window.commits = [];
    const log = console.log;
    console.log = (...args) => {
      if (String(args[0]).startsWith('Fruit: ')) commits.push(args[0]);
      log(...args);
    };
    fruit.addEventListener('change', event => changes.push([fruit.value, event.isTrusted]));
    fruit.scrollIntoView({block: 'center'});
    fruit.focus();
    region.focus();
    return {
      labels: controls.map(control => control.getAttribute('aria-label')),
      heights: controls.map(control => control.getBoundingClientRect().height),
      groups: [...fruit.querySelectorAll('optgroup')].map(group => group.label),
      disabled: [...fruit.options].filter(option => option.disabled).map(option => option.text),
      required: !form.checkValidity(), focused: document.activeElement === fruit,
      data: [...new FormData(form)]
    };
  })()`);
  assert.deepEqual(setup, {
    labels: ['Fruit', 'Delivery', 'Region'], heights: [36, 32, 36],
    groups: ['Orchard', 'Citrus'], disabled: ['Choose a fruit', 'Pear'],
    required: true, focused: true, data: [['delivery', 'express']],
  });
  const key = async (key, windowsVirtualKeyCode, code = key) => {
    for (const type of ['keyDown', 'keyUp']) {
      await send('Input.dispatchKeyEvent', { type, key, code, windowsVirtualKeyCode, text: type === 'keyDown' && key.length === 1 ? key : '' });
    }
  };
  // Arrow keys may open a host popup on macOS. Typeahead uses the
  // focused control on each platform and must skip the disabled Pear.
  await key('a', 65, 'KeyA');
  await delay(1100);
  await key('p', 80, 'KeyP');
  await key('Escape', 27);
  assert.deepEqual(await evaluate('changes'), [['apple', true], ['plum', true]]);
  assert.deepEqual(await evaluate('commits'), ['Fruit: apple', 'Fruit: plum']);
  assert.deepEqual(await evaluate('[...new FormData(fruit.form)]'),
    [['fruit', 'plum'], ['delivery', 'express']]);
  assert(await evaluate('fruit.form.checkValidity() && document.activeElement === fruit'));
  await evaluate(`fruit.form.addEventListener('reset', e => e.preventDefault(), { once: true });
    fruit.form.reset()`);
  assert(await evaluate('fruit.value === "plum" && commits.length === 2'));
  await evaluate('fruit.form.reset()');
  assert(await evaluate('fruit.selectedIndex === 0 && !fruit.form.checkValidity() && changes.length === 2'));
  // Recommitting the previous value proves that reset reached the shared state.
  await delay(1100);
  await key('p', 80, 'KeyP');
  assert.deepEqual(await evaluate('commits'), ['Fruit: apple', 'Fruit: plum', 'Fruit: plum']);
}
