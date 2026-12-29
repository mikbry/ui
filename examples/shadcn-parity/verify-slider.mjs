// Drive every Slider with real pointer and keyboard input in all three panes.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const rows = JSON.parse(readFileSync(new URL('./viewer-slider-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 32;
const values = {demo: [75], range: [25, 50], multiple: [10, 20, 70], vertical: [50, 25],
  controlled: [0.3, 0.7], disabled: [50], rtl: [75]};
const codes = {PageUp: 33, End: 35, Home: 36, ArrowLeft: 37, ArrowRight: 39};
const near = (actual, expected) => Math.abs(Number(actual) - expected) < 1e-4;

async function verify(cdp, path, width, theme) {
  const context = `${path} ${width}px ${theme}`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  async function key(key) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {type, key, code: key, windowsVirtualKeyCode: codes[key]});
    }
    await delay(80);
  }
  async function drag(rect, from, to) {
    const y = rect.y + rect.height / 2;
    const x = fraction => rect.x + rect.width * fraction;
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: x(from), y});
    await cdp.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: x(from), y, button: 'left', clickCount: 1});
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: x(to), y, button: 'left', buttons: 1});
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: x(to), y, button: 'left', clickCount: 1});
    await delay(150);
  }
  // Each pane reports an example's thumbs, with the one that has the focus.
  const thumbs = {
    // Each thumb holds one native range input, which alone is the slider to
    // assistive technology. The pointer works the control around the thumbs.
    'mikui.html': id => `[...document.querySelectorAll('.sample-id-${id} .slider-thumb')].map(t => {
      const inputs = t.querySelectorAll('input[type=range]');
      if (inputs.length !== 1 || t.hasAttribute('role') || t.hasAttribute('tabindex') ||
          document.querySelectorAll('.sample-id-${id} [role=slider]').length) throw Error('thumb structure');
      const e = inputs[0];
      return {value: +e.value, disabled: e.disabled, focused: e === document.activeElement, thumb: t.getBoundingClientRect().toJSON(),
        rect: t.closest('.slider-control').getBoundingClientRect().toJSON()};
    })`,
    'viewer-reference/index.html': id => `[...document.querySelectorAll('[data-example=${id}] [data-slot=slider]')]
      .flatMap(s => [...s.querySelectorAll('[data-slot=slider-thumb]')].map(t => {
        const inputs = t.querySelectorAll('input[type=range]');
        if (inputs.length !== 1 || t.hasAttribute('role') || t.hasAttribute('tabindex') ||
            document.querySelectorAll('[data-example=${id}] [role=slider]').length) throw Error('thumb structure');
        const e = inputs[0];
        return {value: +e.value, disabled: e.disabled, focused: e === document.activeElement, thumb: t.getBoundingClientRect().toJSON(),
          rect: s.getBoundingClientRect().toJSON()};
      }))`,
    // The painted thumbs; each has one native range input over it for
    // assistive technology. The track spans the control around them.
    'webgpu.html': id => `import('./pkg-canvas/shadcn_parity.js').then(m => {
      const origin = document.querySelector('canvas').getBoundingClientRect();
      const nodes = JSON.parse(m.debug_example_controls());
      const inputs = document.querySelectorAll('input[type=range][data-mikui-canvas-slider]').length;
      if (inputs !== nodes.filter(p => p.slot === 'slider-thumb').length) throw Error('thumb structure ' + inputs);
      const mine = nodes.filter(p => p.example === '${id}');
      const box = p => ({x: p.x + origin.x, y: p.y + origin.y, width: p.width, height: p.height});
      // A thumb's track is the nearest one: Vertical has two Sliders.
      const off = (a, b) => Math.hypot(a.x + a.width / 2 - b.x - b.width / 2, a.y + a.height / 2 - b.y - b.height / 2);
      const tracks = mine.filter(p => p.slot === 'slider-track');
      return mine.filter(p => p.slot === 'slider-thumb').sort((a, b) => a.index - b.index)
        .map(p => ({value: +p.value, disabled: !!p.disabled, focused: !!p.focused, thumb: box(p),
          rect: box(tracks.reduce((best, track) => off(track, p) < off(best, p) ? track : best))}));
    })`,
  }[path];
  const state = async id => {
    await read(`(document.querySelector('.sample-id-${id}, [data-example=${id}]'))?.scrollIntoView({block: 'center'})`);
    return read(thumbs(id));
  };

  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  await delay(500);
  assert.equal(await read("!!document.querySelector('html.dark, body.dark')"), theme === 'dark', context);
  assert.equal(await read('document.documentElement.scrollWidth <= document.documentElement.clientWidth'), true, context);
  for (const [id, expected] of Object.entries(values)) {
    const found = await state(id);
    assert.equal(found.length, expected.length, `${context} ${id} thumbs`);
    found.forEach((thumb, i) => {
      assert.ok(near(thumb.value, expected[i]), `${context} ${id} value ${thumb.value}`);
      assert.equal(thumb.disabled, id === 'disabled', `${context} ${id} disabled`);
      assert.ok(thumb.rect.x >= 0 && thumb.rect.x + thumb.rect.width <= width + 1, `${context} ${id} fits`);
    });
    // One Slider holds its thumbs, except Vertical's two, which stand side by side.
    const tracks = [...new Map(found.map(({rect}) => [`${rect.x} ${rect.y}`, rect])).values()];
    assert.equal(tracks.length, id === 'vertical' ? 2 : 1, `${context} ${id} Sliders`);
    for (const rect of tracks) {
      assert.equal(rect.height > rect.width, id === 'vertical', `${context} ${id} direction`);
    }
    if (id === 'vertical') assert.ok(near(tracks[0].y, tracks[1].y), `${context} vertical side by side`);
  }
  const value = async id => (await state(id))[0].value;
  const pair = async id => (await state(id)).map(t => Math.round(t.value * 10) / 10);
  const click = async ({rect: area, thumb}) => {
    const rect = thumb ?? area;
    const point = {x: rect.x + rect.width / 2, y: rect.y + rect.height / 2};
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
    }
    await delay(120);
  };
  // The reference focuses a pressed thumb some time after the press. A key sent
  // before that goes to the page.
  const focused = async (id, index) => {
    const deadline = Date.now() + 10000;
    do {
      if ((await state(id))[index].focused) return;
      await delay(30);
    } while (Date.now() < deadline);
    assert.fail(`${context} ${id} thumb ${index} does not take the focus`);
  };
  // Two thumbs stay ordered; the Controlled readout follows them.
  await click((await state('range'))[0]);
  await focused('range', 0);
  await key('ArrowRight');
  assert.deepEqual(await pair('range'), [30, 50], `${context} range step`);
  await key('End');
  assert.deepEqual(await pair('range'), [50, 50], `${context} range stays ordered`);
  await click((await state('controlled'))[1]);
  await focused('controlled', 1);
  await key('ArrowRight');
  assert.deepEqual(await pair('controlled'), [0.3, 0.8], `${context} controlled step`);
  const readout = await read({
    'mikui.html': "document.querySelector('.sample-id-controlled [role=group]').textContent",
    'viewer-reference/index.html': "document.querySelector('[data-example=controlled]').textContent",
    'webgpu.html': "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_example_elements())" +
      ".filter(e => e.kind === 'text').map(e => e.text).find(text => /^[\\d.]+, [\\d.]+$/.test(text)))",
  }[path]);
  assert.match(readout, /0\.3, 0\.8/, context);
  let [demo] = await state('demo');
  await drag(demo.rect, 0.5, 0.2);
  // Hosts inset the thumb path differently, so the pointer mapping is near.
  assert.ok(Math.abs(await value('demo') - 20) <= 5, `${context} drag ${await value('demo')}`);
  // The pointer press focused the thumb; arrows move by one step, pages by ten.
  await focused('demo', 0);
  const start = await value('demo');
  await key('ArrowRight');
  assert.ok(near(await value('demo'), start + 1), `${context} ArrowRight ${await value('demo')}`);
  await key('PageUp');
  assert.ok(near(await value('demo'), start + 11), `${context} PageUp ${await value('demo')}`);
  await key('Home');
  assert.equal(await value('demo'), 0, context);
  await key('End');
  assert.equal(await value('demo'), 100, context);
  const [disabled] = await state('disabled');
  await drag(disabled.rect, 0.5, 0.9);
  assert.equal(await value('disabled'), 50, `${context} disabled ignores input`);
  // A right-to-left track grows towards the left.
  const [rtl] = await state('rtl');
  await drag(rtl.rect, 0.5, 0.2);
  const mirrored = await value('rtl');
  assert.ok(Math.abs(mirrored - 80) <= 6, `${context} rtl ${mirrored}`);
  return {mirrored, readout};
}

try {
  const observed = {};
  for (const path of ['mikui.html', 'viewer-reference/index.html', 'webgpu.html']) {
    for (const width of [320, 840]) {
      for (const theme of ['light', 'dark']) {
        await withPage(`${origin}/${path}?component=slider&theme=${theme}`, async cdp => {
          observed[path] = await verify(cdp, path, width, theme);
        });
      }
    }
  }
  console.log('Verified Slider', JSON.stringify(observed));
} finally {
  closeServer();
}
