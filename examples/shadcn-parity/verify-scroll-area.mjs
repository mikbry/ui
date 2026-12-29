// Exercise the Scroll Area rows with Chrome's real wheel and keyboard input.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const viewports = {
  'mikui.html': id => `.sample-id-${id} .scroll-area-viewport`,
  'viewer-reference/index.html': id => `[data-example=${id}] [data-slot=scroll-area-viewport]`,
};
const codes = {Tab: 9, PageDown: 34, End: 35, ArrowRight: 39, ArrowDown: 40};

async function input(cdp) {
  return {
    async wheel(x, y, deltaX, deltaY) {
      await cdp.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x, y, deltaX, deltaY});
      await delay(300);
    },
    async key(key) {
      for (const type of ['keyDown', 'keyUp']) {
        await cdp.send('Input.dispatchKeyEvent', {type, key, code: key, windowsVirtualKeyCode: codes[key]});
      }
      await delay(300);
    },
  };
}

async function verifyDom(cdp, path, width, theme) {
  const context = `${path} ${width}px ${theme}`;
  const {wheel, key} = await input(cdp);
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 1200, deviceScaleFactor: 1, mobile: false});
  await delay(250);
  assert.equal(await evaluate(cdp, "!!document.querySelector('html.dark, body.dark')"), theme === 'dark', context);
  assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth <= document.documentElement.clientWidth'), true, context);
  for (const [id, axis] of [['demo', 'y'], ['horizontal-demo', 'x'], ['rtl', 'y']]) {
    const selector = JSON.stringify(viewports[path](id));
    const measure = () => evaluate(cdp, `(() => {
      const e = document.querySelector(${selector});
      e.scrollIntoView({block: 'center'});
      const b = e.getBoundingClientRect();
      return {x: b.x + b.width / 2, y: b.y + b.height / 2, top: e.scrollTop, left: e.scrollLeft,
        overY: e.scrollHeight - e.clientHeight, overX: e.scrollWidth - e.clientWidth,
        focused: document.activeElement === e};
    })()`);
    const offset = box => Math.abs(axis === 'y' ? box.top : box.left);
    let box = await measure();
    assert.ok((axis === 'y' ? box.overY : box.overX) > 100, `${context} ${id} overflows`);
    await wheel(box.x, box.y, axis === 'x' ? 100 : 0, axis === 'y' ? 100 : 0);
    box = await measure();
    assert.ok(offset(box) > 50, `${context} ${id} wheel ${offset(box)}`);
    await evaluate(cdp, `(() => {const e = document.querySelector(${selector}); e.scrollTo(0, 0); e.focus();})()`);
    assert.equal((await measure()).focused, true, `${context} ${id} focus`);
    await key(axis === 'y' ? 'PageDown' : 'ArrowRight');
    assert.ok(offset(await measure()) > 0, `${context} ${id} keyboard`);
  }
}

async function verifyCanvas(cdp, width, theme) {
  const context = `webgpu ${width}px ${theme}`;
  const {wheel, key} = await input(cdp);
  const probe = name => evaluate(cdp, `import('./pkg-canvas/shadcn_parity.js').then(m => String(m.${name}()))`, {awaitPromise: true});
  const area = async example => JSON.parse(await probe('debug_example_controls'))
    .find(part => part.kind === 'scroll-area' && part.example === example);
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 1200, deviceScaleFactor: 1, mobile: false});
  await delay(350);
  await wheel(width / 2, 172, 0, 100);
  assert.equal((await area('demo')).offset, 100, context + ' vertical wheel');
  await wheel(width / 2, 560, 100, 0);
  const x = (await area('horizontal-demo')).offsetX;
  assert.notEqual(x, null, context + ' horizontal wheel: the canvas states no x offset');
  assert.equal(x, 100, context + ' horizontal wheel');
  await wheel(width / 2, 1040, 0, 100);
  assert.equal((await area('rtl')).offset, 100, context + ' RTL wheel');
  await key('Tab');
  assert.equal(await probe('debug_focused_control'), 'ScrollArea', context + ' focus');
  // The focused area is the first one.
  const focused = async () => Number((await area('demo')).offset);
  const before = await focused();
  await key('PageDown');
  assert.ok(await focused() > before, context + ' PageDown scrolls the focused area');
}

try {
  for (const width of [320, 840]) {
    for (const theme of ['light', 'dark']) {
      for (const path of Object.keys(viewports)) {
        await withPage(`${origin}/${path}?component=scroll-area&theme=${theme}`, async cdp => {
          await delay(300);
          await verifyDom(cdp, path, width, theme);
        });
      }
      await withPage(`${origin}/webgpu.html?component=scroll-area&theme=${theme}`, async cdp => {
        await verifyCanvas(cdp, width, theme);
      });
    }
  }
  for (const [lang, heading] of [['en', 'Tags'], ['he', 'תגיות'], ['ar', 'العلامات']]) {
    for (const path of Object.keys(viewports)) {
      // The reference picker keeps its own state and starts in Arabic.
      if (path !== 'mikui.html' && lang !== 'ar') continue;
      await withPage(`${origin}/${path}?component=scroll-area&lang=${lang}`, async cdp => {
        await delay(300);
        assert.ok((await evaluate(cdp, 'document.body.textContent')).includes(heading), path + ' ' + lang);
      });
    }
  }
  console.log('Verified Scroll Area');
} finally {
  closeServer();
}
