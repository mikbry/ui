// What the library's stylesheet draws where no measured value says it.
// Needs Chrome: node --test stylesheet.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test, { after } from 'node:test';
import { closeServer, evaluate, port, withPage } from '../measure-input-text.mjs';

after(closeServer);

const sheet = readFileSync(new URL('../../../crates/web/styles.css', import.meta.url), 'utf8');

test('forced colours give the Switch the browser\'s own control', async () => {
  const control = (id, attributes) => `<input id="${id}" type="checkbox" role="switch" class="switch" data-size="default" ${attributes}>`;
  const markup = theme => `<div class="${theme}" data-mikui-root>
    ${control('off', '')}${control('on', 'checked')}${control('small', 'checked disabled')}${control('invalid', 'aria-invalid="true"')}
  </div>`;
  await withPage(`http://127.0.0.1:${port}/measured/fixture/page.html?flow=ltr`, async cdp => {
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    const read = () => evaluate(cdp, `[...document.querySelectorAll('input')].map(e => {
      e.focus({ focusVisible: true });
      const s = getComputedStyle(e);
      return { id: e.id, appearance: s.appearance, thumb: getComputedStyle(e, '::before').content,
        outline: e.disabled ? '' : s.outlineStyle + ' ' + s.outlineWidth };
    })`);
    for (const theme of ['light', 'dark']) {
      await evaluate(cdp, `
        document.head.innerHTML = '<style></style>';
        document.querySelector('style').textContent = ${JSON.stringify(sheet + "* { transition: none !important; }")};
        document.body.innerHTML = ${JSON.stringify(markup(theme))};`);
      for (const forced of ['none', 'active']) {
        await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: forced }] });
        const controls = await read();
        assert.equal(controls.length, 4);
        for (const { id, appearance, thumb, outline } of controls) {
          const at = `${theme}, forced colours ${forced}, ${id}`;
          if (forced === 'active') {
            assert.equal(appearance, 'auto', at);
            assert.equal(thumb, 'none', at);
            if (outline) assert.equal(outline, 'solid 2px', at);
          } else {
            assert.equal(appearance, 'none', at);
            assert.equal(thumb, '""', at);
          }
        }
      }
    }
  });
});

test('the reduced motion mark stops the Switch and its thumb', async () => {
  const markup = '<div data-mikui-root><input type="checkbox" role="switch" class="switch" data-size="default"></div>';
  await withPage(`http://127.0.0.1:${port}/measured/fixture/page.html?flow=ltr`, async cdp => {
    await evaluate(cdp, `
      document.head.innerHTML = '<style></style>';
      document.querySelector('style').textContent = ${JSON.stringify(sheet)};
      document.body.innerHTML = ${JSON.stringify(markup)};`);
    const read = () => evaluate(cdp, `['', '::before'].map(pseudo =>
      getComputedStyle(document.querySelector('input'), pseudo).transitionProperty)`);
    for (const property of await read()) assert.notEqual(property, 'none');
    await evaluate(cdp, `document.documentElement.setAttribute('data-mikui-reduced-motion', '')`);
    assert.deepEqual(await read(), ['none', 'none']);
  });
});

test('a focused card stays ringed in forced colours', async () => {
  const card = (id, input) => `<label id="${id}" class="field-option">${input} Title</label>`;
  const markup = `<div data-mikui-root>${card('switch', '<input type="checkbox" role="switch" class="switch" data-size="default">')}${card('checkbox', '<input type="checkbox" class="checkbox">')}</div>`;
  await withPage(`http://127.0.0.1:${port}/measured/fixture/page.html?flow=ltr`, async cdp => {
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
    await evaluate(cdp, `
      document.head.innerHTML = '<style></style>';
      document.querySelector('style').textContent = ${JSON.stringify(sheet + "* { transition: none !important; }")};
      document.body.innerHTML = ${JSON.stringify(markup)};`);
    const rings = await evaluate(cdp, `[...document.querySelectorAll('label')].map(card => {
      const read = () => getComputedStyle(card).outlineStyle + ' ' + getComputedStyle(card).outlineWidth;
      const before = read().split(' ')[0];
      card.querySelector('input').focus({ focusVisible: true });
      const after = read();
      card.querySelector('input').blur();
      return { id: card.id, before, after };
    })`);
    assert.deepEqual(rings, ['switch', 'checkbox'].map(id => ({ id, before: 'none', after: 'solid 2px' })));
  });
});
