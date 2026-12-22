import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkNativeSelect({ evaluate, send, origin }) {
  for (const direct of [false, true]) {
    await send('Page.navigate', { url: 'about:blank' });
    await send('Page.navigate', { url: direct ? origin + '/#native-select-preview' : origin });
    await exercise(evaluate, send, direct);
  }
}

async function exercise(evaluate, send, direct) {
  const key = async (key, windowsVirtualKeyCode, code = key) => {
    const text = key === 'Enter' ? '\r' : key.length === 1 ? key : '';
    for (const type of ['keyDown', 'keyUp']) {
      await send('Input.dispatchKeyEvent', { type, key, code, windowsVirtualKeyCode, text: type === 'keyDown' ? text : '' });
    }
  };
  const ready = 'document.querySelectorAll("select[data-slot=native-select]").length === 3';
  const deadline = Date.now() + 30000;
  while (!await evaluate(ready) && Date.now() < deadline) await delay(50);
  assert(await evaluate(ready), 'grouped Native Select examples mounted');
  if (!direct) {
    await evaluate(`window.entry = document.querySelector('#navigation-menu-example a[href="#native-select-preview"]');
      entry.closest('.mikui-navigation-item').querySelector('button').focus()`);
    await key('Enter', 13);
    for (let i = 0; i < 4; i++) await key('Tab', 9);
    assert(await evaluate('document.activeElement.hash === "#item-preview"'));
    await key('Tab', 9);
    assert(await evaluate('document.activeElement.hash === "#field-preview"'));
    await key('Tab', 9);
    assert(await evaluate('document.activeElement.hash === "#hover-card-preview"'));
    await key('Tab', 9);
    assert(await evaluate('document.activeElement === entry'));
    await key('Enter', 13);
    assert(await evaluate('document.activeElement.id === "native-select-preview"'));
    await key('Tab', 9);
    assert(await evaluate('document.activeElement.name === "fruit"'));
  }
  assert(await evaluate('location.hash === "#native-select-preview"'));
  const setup = await evaluate(`(() => {
    const controls = [...document.querySelectorAll('select[data-slot=native-select]')];
    const [fruit, delivery, region] = controls;
    const form = document.querySelector('#native-select-example');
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
      sizes: controls.map(control => control.dataset.size),
      heights: controls.map(control => control.getBoundingClientRect().height),
      groups: [...fruit.querySelectorAll('optgroup')].map(group => group.label),
      disabled: [...fruit.options].filter(option => option.disabled).map(option => option.text),
      required: !form.checkValidity(), focused: document.activeElement === fruit,
      data: [...new FormData(form)]
    };
  })()`);
  assert.deepEqual(setup, {
    labels: ['Fruit', 'Delivery', 'Region'],
    // The pinned Native Select uses h-8 by default and h-7 for small.
    sizes: ['default', 'sm', 'default'], heights: [32, 28, 32],
    groups: ['Orchard', 'Citrus'], disabled: ['Choose a fruit', 'Pear'],
    required: true, focused: true, data: [['delivery', 'express']],
  });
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
  await delay(50);
  await evaluate('fruit.form.reset()');
  await delay(50);
  assert(await evaluate('fruit.selectedIndex === 0 && !fruit.form.checkValidity() && changes.length === 2'));
  // Recommitting the previous value proves that reset reached the shared state.
  await delay(1100);
  await key('p', 80, 'KeyP');
  assert.deepEqual(await evaluate('commits'), ['Fruit: apple', 'Fruit: plum', 'Fruit: plum']);

  // Move the committed control without another change. Replaying Plum
  // distinguishes a silent model reset from the browser's own DOM reset.
  await evaluate(`
    window.a = fruit.form;
    window.b = document.body.appendChild(document.createElement('form'));
    b.id = 'external-fruit';
    window.replay = () => {
      fruit.value = 'plum';
      fruit.dispatchEvent(new Event('change'));
      return commits.length;
    };
    b.appendChild(fruit);
    a.reset();
  `);
  assert(await evaluate('fruit.form === b && fruit.value === "plum"'));
  assert.equal(await evaluate('replay()'), 3, 'former owner must not reset Plum');
  await evaluate('b.reset()');
  await delay(50);
  assert(await evaluate('fruit.selectedIndex === 0 && commits.length === 3'));
  assert.equal(await evaluate('replay()'), 4, 'new owner resets the model');

  // The explicit owner takes precedence over the containing form.
  await evaluate(`a.appendChild(fruit); fruit.setAttribute('form', b.id); a.reset()`);
  await delay(50);
  assert(await evaluate('fruit.form === b && fruit.value === "plum"'));
  assert.equal(await evaluate('replay()'), 4);
  await evaluate(`b.reset(); fruit.removeAttribute('form')`);
  assert(await evaluate('fruit.form === a && fruit.selectedIndex === 0'));
  assert.equal(await evaluate('replay()'), 4, 'ignore a deferred reset after reassociation');
  await evaluate(`fruit.setAttribute('form', b.id); b.reset()`);
  await delay(50);
  assert(await evaluate('fruit.selectedIndex === 0 && commits.length === 4'));
  assert.equal(await evaluate('replay()'), 5, 'external owner resets the model');

  // A real reset button dispatches reset from the browser, so a microtask
  // would run before the form's own cancelling listener.
  await evaluate(`window.rb = b.appendChild(document.createElement('button'));
    rb.type = 'reset'; rb.textContent = 'Reset'; rb.style.cssText = 'position:fixed;left:0;top:0;width:80px;height:30px;z-index:99999';
    fruit.value = 'plum'; fruit.dispatchEvent(new Event('change'));
    b.addEventListener('reset', e => e.preventDefault(), { once: true })`);
  const at = { x: 20, y: 15, button: 'left', clickCount: 1 };
  for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, ...at });
  await delay(100);
  assert(await evaluate('fruit.value === "plum"'), 'cancelled button reset keeps DOM');
  const before = await evaluate('commits.length');
  assert.equal(await evaluate('replay()'), before, 'cancelled reset keeps the model on Plum');
  for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, ...at });
  await delay(100);
  assert(await evaluate('fruit.selectedIndex === 0'), 'uncancelled button reset restores DOM');
  assert.equal(await evaluate('replay()'), before + 1, 'uncancelled reset resets the model');
}
