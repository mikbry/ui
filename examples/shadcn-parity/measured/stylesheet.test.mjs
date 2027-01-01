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

test('only a pointer that hovers gives a card its hover fill', async () => {
  // As the reference's own rules. A touch leaves `:hover` on what it pressed.
  const markup = `<div data-mikui-root><label class="field-option" style="display: block">
    <input type="checkbox" role="switch" class="switch" data-size="default" checked> Title</label></div>`;
  await withPage(`http://127.0.0.1:${port}/measured/fixture/page.html?flow=ltr`, async cdp => {
    const css = `${sheet} * { transition: none !important; }`;
    const fills = {};
    for (const hover of ['hover', 'none']) {
      // The emulated media feature is not in every Chrome: ask the rules for it.
      const text = css.replaceAll('(hover: hover)', hover === 'hover' ? 'all' : 'not all');
      await evaluate(cdp, `
        document.head.innerHTML = '<style></style>';
        document.querySelector('style').textContent = ${JSON.stringify(text)};
        document.body.innerHTML = ${JSON.stringify(markup)};`);
      const read = () => evaluate(cdp, `getComputedStyle(document.querySelector('label')).backgroundColor`);
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 700 });
      const rest = await read();
      const { x, y } = await evaluate(cdp, `(({ x, y }) => ({ x: x + 5, y: y + 5 }))(document.querySelector('label').getBoundingClientRect())`);
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
      assert.equal(await evaluate(cdp, `document.querySelector('label').matches(':hover')`), true);
      fills[hover] = [rest, await read()];
    }
    assert.notEqual(fills.hover[1], fills.hover[0]);
    assert.equal(fills.none[1], fills.none[0]);
    assert.equal(fills.none[0], fills.hover[0]);
  });
});

test('both reduced motion settings stop the Tabs trigger and its underline', async () => {
  const markup = '<div data-mikui-root><div class="tabs-list" role="tablist"><button class="tabs-trigger" role="tab">One</button></div></div>';
  await withPage(`http://127.0.0.1:${port}/measured/fixture/page.html?flow=ltr`, async cdp => {
    const motion = value => cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value }] });
    await motion('no-preference');
    await evaluate(cdp, `
      document.head.innerHTML = '<style></style>';
      document.querySelector('style').textContent = ${JSON.stringify(sheet)};
      document.body.innerHTML = ${JSON.stringify(markup)};`);
    const read = () => evaluate(cdp, `['', '::after'].map(pseudo =>
      getComputedStyle(document.querySelector('button'), pseudo).transitionProperty)`);
    const moving = await read();
    assert.deepEqual(moving, ['all', 'opacity']);
    await motion('reduce');
    assert.deepEqual(await read(), ['none', 'none']);
    await motion('no-preference');
    await evaluate(cdp, `document.documentElement.setAttribute('data-mikui-reduced-motion', '')`);
    assert.deepEqual(await read(), ['none', 'none']);
  });
});
