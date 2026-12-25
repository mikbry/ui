// Exercise the Resizable splits through Chrome's real keyboard and pointer input.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const rows = JSON.parse(readFileSync(new URL('./viewer-resizable-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 24;
const codes = {Tab: 9, Home: 36, End: 35, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40};
// Separator count, primary share and axis of each split in document order.
const splits = {
  demo: [['horizontal', 50], ['vertical', 25]],
  vertical: [['vertical', 25]],
  handle: [['horizontal', 25]],
  rtl: [['horizontal', 50], ['vertical', 25]],
};
const paneText = {
  demo: ['One', 'Two', 'Three'], vertical: ['Header', 'Content'], handle: ['Sidebar', 'Content'],
};
const rtlText = {ar: ['واحد', 'اثنان', 'ثلاثة'], en: ['One', 'Two', 'Three'], he: ['אחד', 'שניים', 'שלושה']};

const hosts = {
  dom: {path: 'mikui.html', row: id => `.sample-id-${id}`},
  reference: {path: 'viewer-reference/index.html', row: id => `[data-example=${id}]`},
};

async function verify(cdp, name, width, theme) {
  const context = `${name} ${width}px ${theme}`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const row = id => hosts[name].row(id);
  const separators = id => `document.querySelectorAll(${JSON.stringify(row(id) + ' [role=separator]')})`;
  const state = (id, index) => read(`(() => {
    const s = ${separators(id)}[${index}];
    const box = s.getBoundingClientRect();
    return {value: Number(s.getAttribute('aria-valuenow')), axis: s.getAttribute('aria-orientation'),
      x: box.x + box.width / 2, y: box.y + box.height / 2, focused: document.activeElement === s};
  })()`);
  const settle = () => delay(120);
  async function key(value) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {type, key: value, code: value, windowsVirtualKeyCode: codes[value]});
    }
    await settle();
  }
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  await delay(200);
  assert.equal(await read(`!!document.querySelector('html.dark, body.dark')`), theme === 'dark', context);
  assert.equal(await read(`document.documentElement.scrollWidth <= document.documentElement.clientWidth`), true, context + ' overflow');

  for (const [id, expected] of Object.entries(splits)) {
    assert.equal(await read(`${separators(id)}.length`), expected.length, context + ' ' + id);
    for (const [index, [axis, primary]] of expected.entries()) {
      const now = await state(id, index);
      // The separator runs across the split's layout axis.
      assert.equal(now.axis, axis === 'horizontal' ? 'vertical' : 'horizontal', context + ' ' + id);
      assert.ok(Math.abs(now.value - primary) < 1.5, `${context} ${id} share ${now.value}`);
    }
    const text = await read(`document.querySelector(${JSON.stringify(row(id))}).textContent`);
    for (const label of paneText[id] ?? rtlText.ar) assert.ok(text.includes(label), context + ' ' + id + ' ' + label);
  }

  // Keyboard: Tab reaches the next separator, arrows move along the axis only.
  await read(`${separators('demo')}[0].focus()`);
  await key('Tab');
  if (name === 'dom') {
    // Known gap: the 24px separator track leaves the 25% pane shorter than its
    // padded content, so Chrome makes that pane a tab stop of its own.
    assert.equal(await read(`(() => {const e = document.activeElement;
      return e.classList.contains('mikui-resizable-panel') && e.scrollHeight > e.clientHeight})()`), true, context + ' pane stop');
    await key('Tab');
  }
  assert.equal((await state('demo', 1)).focused, true, context + ' tab order');
  const observed = {};
  for (const [id, index] of [['demo', 0], ['demo', 1], ['vertical', 0], ['handle', 0], ['rtl', 0]]) {
    await read(`${separators(id)}[${index}].focus()`);
    assert.equal((await state(id, index)).focused, true, context);
    const [axis] = splits[id][index];
    // Upstream difference: the pinned reference mirrors the RTL layout but not
    // its arrow keys or pointer drag. Mik/ui mirrors both.
    const rtl = name === 'dom' && id === 'rtl' && axis === 'horizontal';
    const grow = axis === 'vertical' ? 'ArrowDown' : rtl ? 'ArrowLeft' : 'ArrowRight';
    const shrink = axis === 'vertical' ? 'ArrowUp' : rtl ? 'ArrowRight' : 'ArrowLeft';
    const other = axis === 'vertical' ? 'ArrowRight' : 'ArrowDown';
    const start = (await state(id, index)).value;
    await key(other);
    assert.equal((await state(id, index)).value, start, `${context} ${id} cross-axis key`);
    await key(grow);
    const grown = (await state(id, index)).value;
    assert.ok(grown > start, `${context} ${id} ${grow} ${start} -> ${grown}`);
    await key(shrink);
    assert.ok(Math.abs((await state(id, index)).value - start) < 1.5, `${context} ${id} ${shrink}`);
    await key('Home');
    assert.ok((await state(id, index)).value < 1, `${context} ${id} Home`);
    await key('End');
    assert.ok((await state(id, index)).value > 99, `${context} ${id} End`);
    observed[axis] = Math.round(grown - start);
  }
  return observed;
}

async function verifyDrag(cdp, name, width) {
  const row = hosts[name].row;
  const share = (id, index) => evaluate(cdp, `Number(document.querySelectorAll(${JSON.stringify(row(id) + ' [role=separator]')})[${index}].getAttribute('aria-valuenow'))`);
  const point = (id, index) => evaluate(cdp, `(() => {
    const b = document.querySelectorAll(${JSON.stringify(row(id) + ' [role=separator]')})[${index}].getBoundingClientRect();
    return {x: b.x + b.width / 2, y: b.y + b.height / 2};
  })()`);
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  await delay(200);
  for (const [id, index, dx, dy, sign] of [['demo', 0, 40, 0, 1], ['vertical', 0, 0, 40, 1], ['rtl', 0, 40, 0, name === 'dom' ? -1 : 1]]) {
    const before = await share(id, index);
    const {x, y} = await point(id, index);
    const mouse = (type, px, py, buttons) => cdp.send('Input.dispatchMouseEvent',
      {type, x: px, y: py, button: 'left', buttons, clickCount: 1});
    await mouse('mouseMoved', x, y, 0);
    await mouse('mousePressed', x, y, 1);
    for (let step = 1; step <= 4; step++) {
      await mouse('mouseMoved', x + dx * step / 4, y + dy * step / 4, 1);
      await delay(20);
    }
    await mouse('mouseReleased', x + dx, y + dy, 0);
    await delay(120);
    const after = await share(id, index);
    assert.ok((after - before) * sign > 5, `${name} ${width}px ${id} drag ${before} -> ${after}`);
  }
}

try {
  const steps = {};
  for (const [name, {path}] of Object.entries(hosts)) {
    for (const width of [320, 840]) {
      for (const theme of ['light', 'dark']) {
        await withPage(`${origin}/${path}?component=resizable&theme=${theme}`, async cdp => {
          await delay(350);
          steps[name] = await verify(cdp, name, width, theme);
        });
      }
      await withPage(`${origin}/${path}?component=resizable`, async cdp => {
        await delay(350);
        await verifyDrag(cdp, name, width);
      });
    }
  }

  // The language picker remounts both splits with translated panes.
  for (const lang of ['en', 'he', 'ar']) {
    await withPage(`${origin}/mikui.html?component=resizable&lang=${lang}`, async cdp => {
      await delay(350);
      const result = await evaluate(cdp, `(() => {
        const row = document.querySelector('.sample-id-rtl');
        const root = row.querySelector('.mikui-resizable');
        return [row.textContent, getComputedStyle(root).direction, row.querySelectorAll('[role=separator]').length];
      })()`);
      for (const label of rtlText[lang]) assert.ok(result[0].includes(label), lang + ' ' + label);
      assert.deepEqual(result.slice(1), [lang === 'en' ? 'ltr' : 'rtl', 2], lang);
    });
  }
  await withPage(`${origin}/mikui.html?component=resizable`, async cdp => {
    await delay(350);
    const previous = await evaluate(cdp, 'performance.timeOrigin');
    await evaluate(cdp, `(() => {
      const select = document.querySelector('.sample-id-rtl select');
      select.value = 'en';
      select.dispatchEvent(new Event('change', {bubbles: true}));
    })()`);
    await waitForPaneReload(cdp, previous, 'en');
    assert.equal(await evaluate(cdp, `document.querySelector('.sample-id-rtl').textContent.includes('Three')`), true);
  });

  // The canvas host has no split to mount, and says so. A gap page never
  // reports a pass, so read it from the three-pane viewer.
  for (const theme of ['light', 'dark']) {
    await withPage(`${origin}/index.html?component=resizable&theme=${theme}`, async cdp => {
      let pane;
      for (let attempt = 0; attempt < 100 && !pane?.[1]; attempt++) {
        await delay(100);
        pane = await evaluate(cdp, `(() => {
          const doc = document.querySelectorAll('iframe')[2]?.contentDocument;
          return [doc?.documentElement?.dataset.smoke, doc?.querySelector('[data-gap=resizable]')?.textContent ?? ''];
        })()`);
      }
      assert.equal(pane[0], 'gap');
      assert.match(pane[1], /no Resizable mount/);
    });
  }
  console.log('Verified Resizable; arrow steps in percent', JSON.stringify(steps));
} finally {
  closeServer();
}
