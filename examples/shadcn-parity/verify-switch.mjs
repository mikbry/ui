// Toggle every Switch with real pointer and keyboard input in all three panes.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const rows = JSON.parse(readFileSync(new URL('./viewer-switch-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 32;
const initial = {demo: [false], description: [false], 'choice-card': [false, true], disabled: [false],
  invalid: [false], sizes: [false, false], rtl: [false]};

async function verify(cdp, path, width, theme) {
  const context = `${path} ${width}px ${theme}`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  async function key(name) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {type, key: name, code: 'Space', windowsVirtualKeyCode: 32,
        ...(type === 'keyDown' ? {text: ' '} : {})});
    }
    await delay(120);
  }
  async function click(rect) {
    const point = {x: rect.x + rect.width / 2, y: rect.y + rect.height / 2};
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
    }
    await delay(150);
  }
  const switches = {
    'mikui.html': id => `[...document.querySelectorAll('.sample-id-${id} input[role=switch]')]
      .map(e => ({checked: e.checked, disabled: e.disabled, invalid: e.getAttribute('aria-invalid') === 'true',
        name: e.labels?.[0]?.textContent ?? e.getAttribute('aria-label') ?? '', rect: e.getBoundingClientRect().toJSON()}))`,
    'viewer-reference/index.html': id => `[...document.querySelectorAll('[data-example=${id}] [data-slot=switch]')]
      .map(e => ({checked: e.getAttribute('aria-checked') === 'true', disabled: e.hasAttribute('data-disabled'),
        invalid: e.getAttribute('aria-invalid') === 'true', name: e.getAttribute('aria-labelledby') ?? '',
        rect: e.getBoundingClientRect().toJSON()}))`,
    // The canvas switch paints at the start of its node, before any label.
    'webgpu.html': id => `import('./pkg-canvas/shadcn_parity.js').then(m => {
      const origin = document.querySelector('canvas').getBoundingClientRect();
      return JSON.parse(m.debug_example_controls()).filter(p => p.kind === 'toggle' && p.example === '${id}')
        .map(p => ({checked: p.checked, disabled: !!p.disabled,
          rect: {x: p.x + origin.x, y: p.y + origin.y, width: Math.min(p.width, 44), height: p.height}}));
    })`,
  }[path];
  const state = async id => {
    await read(`(document.querySelector('.sample-id-${id}, [data-example=${id}]'))?.scrollIntoView({block: 'center'})`);
    return read(switches(id));
  };
  const checked = async id => (await state(id)).map(s => s.checked);

  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  await delay(500);
  if (path !== 'webgpu.html') {
    assert.equal(await read("!!document.querySelector('html.dark, body.dark')"), theme === 'dark', context);
  }
  assert.equal(await read('document.documentElement.scrollWidth <= document.documentElement.clientWidth'), true, context);
  for (const [id, expected] of Object.entries(initial)) {
    const found = await state(id);
    assert.deepEqual(found.map(s => s.checked), expected, `${context} ${id}`);
    for (const s of found) {
      assert.equal(s.disabled, id === 'disabled', `${context} ${id} disabled`);
      if (path !== 'webgpu.html') assert.equal(s.invalid, id === 'invalid', `${context} ${id} invalid`);
      if (path === 'mikui.html') assert.ok(s.name, `${context} ${id} name`);
      assert.ok(s.rect.x >= 0 && s.rect.x + s.rect.width <= width + 1, `${context} ${id} fits`);
    }
  }
  for (const id of Object.keys(initial)) {
    const before = await checked(id);
    await click((await state(id)).at(-1).rect);
    const after = [...before];
    if (id !== 'disabled') after[after.length - 1] = !after.at(-1);
    assert.deepEqual(await checked(id), after, `${context} ${id} pointer`);
  }
  // The reference thumb stays inside its track and travels to the other edge,
  // rightwards in left-to-right rows and leftwards in right-to-left rows.
  if (path === 'viewer-reference/index.html') {
    for (const [id, direction] of [['demo', 1], ['rtl', -1]]) {
      const thumb = () => read(`(() => {const t = document.querySelector('[data-example=${id}] [data-slot=switch]');
        t.scrollIntoView({block: 'center'});
        const a = t.getBoundingClientRect(), b = t.querySelector('[data-slot=switch-thumb]').getBoundingClientRect();
        return {checked: t.getAttribute('aria-checked') === 'true', left: b.left - a.left, right: a.right - b.right,
          x: b.x - a.x, direction: getComputedStyle(t).direction}})()`);
      const seen = {};
      for (let step = 0; step < 2; step++) {
        const now = await thumb();
        assert.equal(now.direction, direction > 0 ? 'ltr' : 'rtl', `${context} ${id} direction`);
        assert.ok(now.left >= 0 && now.right >= 0, `${context} ${id} thumb inside ${JSON.stringify(now)}`);
        seen[now.checked] = now.x;
        await click((await state(id))[0].rect);
        await delay(300);
      }
      assert.ok((seen.true - seen.false) * direction > 10, `${context} ${id} travel ${JSON.stringify(seen)}`);
    }
  }
  // Space toggles the focused switch back.
  await click((await state('demo'))[0].rect);
  const focused = await checked('demo');
  await key(' ');
  assert.deepEqual(await checked('demo'), [!focused[0]], `${context} Space`);
  const [rtl] = await state('rtl');
  // The switch follows its text in a right-to-left row.
  assert.ok(rtl.rect.x + rtl.rect.width / 2 < width / 2, `${context} rtl side ${rtl.rect.x}`);
}

try {
  for (const path of ['mikui.html', 'viewer-reference/index.html', 'webgpu.html']) {
    for (const width of [320, 840]) {
      for (const theme of ['light', 'dark']) {
        await withPage(`${origin}/${path}?component=switch&theme=${theme}`, cdp => verify(cdp, path, width, theme));
      }
    }
  }
  // A label press toggles, and a language change keeps the RTL state.
  await withPage(`${origin}/mikui.html?component=switch`, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    const input = id => `document.querySelector('.sample-id-${id} input[role=switch]')`;
    await read(`${input('demo')}.labels[0].querySelector('span').click()`);
    assert.equal(await read(`${input('demo')}.checked`), true);
    await read(`${input('rtl')}.click()`);
    const previous = await read('performance.timeOrigin');
    await read(`(() => {const s = document.querySelector('#language-selector select');
      s.value = 'he'; s.dispatchEvent(new Event('change', {bubbles: true}));})()`);
    await waitForPaneReload(cdp, previous, 'he');
    assert.equal(await read(`${input('rtl')}.checked`), true);
  });
  console.log('Verified Switch');
} finally {
  closeServer();
}
