// Open every Sheet with real pointer input and check its edge, focus and dismissal.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const codes = {Tab: 9, Escape: 27};
const row = id => `[data-example=${id}], .sample-id-${id}`;
// Row, button position in that row and the edge it opens from.
const sheets = [
  ['demo', 0, 'right'], ['side', 0, 'top'], ['side', 1, 'right'], ['side', 2, 'bottom'],
  ['side', 3, 'left'], ['no-close-button', 0, 'right'], ['rtl', 0, 'left'],
];
const hosts = {
  'mikui.html': {panel: 'dialog[open]', footer: 'dialog[open] .sheet-close', trigger: (id, i) =>
    `document.querySelectorAll('.sample-id-${id} [class*=sheet-trigger-]')[${i}]`},
  'viewer-reference/index.html': {panel: '[data-slot=sheet-content]',
    footer: '[data-slot=sheet-content] [data-slot=sheet-footer] button:last-child', trigger: (id, i) =>
    `[...document.querySelectorAll('[data-example=${id}] button:not([data-name=language-selector])')][${i}]`},
};

async function verify(cdp, path, width, theme) {
  const context = `${path} ${width}px ${theme}`;
  const {panel, footer, trigger} = hosts[path];
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  async function until(expression, message) {
    let result;
    for (let attempt = 0; attempt < 60; attempt++) {
      result = await read(expression);
      if (result) return result;
      await delay(50);
    }
    assert.fail(`${context} ${message}`);
  }
  async function key(key, modifiers = 0) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {type, key, code: key, modifiers, windowsVirtualKeyCode: codes[key]});
    }
    await delay(60);
  }
  async function clickAt(x, y) {
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x, y});
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1});
    }
  }
  const closed = message => until(`!document.querySelector('${panel}')`, message);
  async function open(id, index) {
    const point = await read(`(() => {const e = ${trigger(id, index)}; e.scrollIntoView({block: 'center'});
      const b = e.getBoundingClientRect(); return {x: b.x + b.width / 2, y: b.y + b.height / 2}})()`);
    await clickAt(point.x, point.y);
    await until(`!!document.querySelector('${panel}')`, `${id} ${index} opens`);
    await delay(350);
    return read(`(() => {const p = document.querySelector('${panel}'); const b = p.getBoundingClientRect();
      return {left: b.left, right: b.right, top: b.top, bottom: b.bottom, width: b.width, height: b.height,
        inside: p.contains(document.activeElement), text: p.textContent, direction: getComputedStyle(p.querySelector('[dir]') ?? p).direction}})()`);
  }

  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 760, deviceScaleFactor: 1, mobile: false});
  await cdp.send('Page.reload');
  await delay(100);
  await until(`document.readyState === 'complete' && !!${trigger('demo', 0)}`, 'triggers mount');
  await delay(300);
  assert.equal(await until("!!document.querySelector('html.dark, body.dark')||true", 'theme') &&
    await read("!!document.querySelector('html.dark, body.dark')"), theme === 'dark', context);
  assert.equal(await read('document.documentElement.scrollWidth <= document.documentElement.clientWidth'), true, context);
  for (const [id, index, side] of sheets) {
    const name = `${id}/${side}`;
    const box = await open(id, index);
    assert.ok(box.inside, `${context} ${name} takes focus`);
    const vertical = side === 'left' || side === 'right';
    assert.ok(Math.abs(box[side] - {left: 0, top: 0, right: width, bottom: 760}[side]) < 2, `${context} ${name} edge ${JSON.stringify(box)}`);
    // Mik/ui panels keep the production 320-unit extent; upstream sizes its own.
    const extent = path === 'mikui.html'
      ? Math.abs((vertical ? box.width : box.height) - Math.min(320, vertical ? width : 760)) < 2
      : (vertical ? box.width <= 385 : box.height <= 381);
    assert.ok(extent && Math.abs(vertical ? box.height - 760 : box.width - width) < 2,
      `${context} ${name} ${box.width}x${box.height}`);
    if (id === 'rtl') assert.equal(box.direction, 'rtl', `${context} ${name}`);
    for (let step = 0; step < 7; step++) {
      await key('Tab', step % 2 ? 8 : 0);
      assert.equal(await read(`document.querySelector('${panel}').contains(document.activeElement)`), true, `${context} ${name} focus stays`);
    }
    await key('Escape');
    await closed(`${name} Escape`);
    await delay(350);
    assert.equal(await read(`document.activeElement === ${trigger(id, index)}`), true, `${context} ${name} focus returns`);
    // Known gap: a 320-unit side panel leaves no backdrop on a 320px screen.
    if (path === 'mikui.html' && vertical && width <= 320) continue;
    await open(id, index);
    // A press on the backdrop, away from the panel.
    const outside = {left: [width - 4, 380], right: [4, 380], top: [4, 756], bottom: [4, 4]}[side];
    await clickAt(...outside);
    await closed(`${name} outside press`);
    await delay(350);
  }
  // The footer button, not the corner button, closes the sheet.
  const closes = () => read(`[...document.querySelectorAll('${panel} button')]
    .filter(e => e.textContent.trim() === 'Close').length`);
  await open('demo', 0);
  assert.equal(await closes(), 2, `${context} corner and footer Close`);
  const point = await read(`(() => {const b = document.querySelector('${footer}'); b.scrollIntoView({block: 'nearest'});
    const r = b.getBoundingClientRect(); return {x: r.x + r.width / 2, y: r.y + r.height / 2, text: b.textContent.trim()}})()`);
  assert.equal(point.text, 'Close', `${context} footer button`);
  await clickAt(point.x, point.y);
  await closed('footer Close');
  await delay(350);
  assert.equal(await read(`document.activeElement === ${trigger('demo', 0)}`), true, `${context} footer focus return`);
  // Mik/ui keeps the mounted panel and its edits; the reference remounts it.
  await open('demo', 0);
  await read(`document.querySelector('#sheet-demo-name').select()`);
  await cdp.send('Input.insertText', {text: 'Ada'});
  await key('Escape');
  await closed('edit');
  await delay(350);
  await open('demo', 0);
  assert.equal(await read(`document.querySelector('#sheet-demo-name').value`),
    path === 'mikui.html' ? 'Ada' : 'Pedro Duarte', `${context} retained value`);
  await key('Escape');
  await closed('reset');
  await delay(350);
  // Upstream removes the corner button. Known gap: WebSheet always adds its own.
  await open('no-close-button', 0);
  assert.equal(await read(`document.querySelectorAll('${panel} button').length`),
    path === 'mikui.html' ? 1 : 0, `${context} no-close buttons`);
}

try {
  // Each page has its own browser: four at a time, and every one finishes before a failure is thrown.
  const pages = Object.keys(hosts).flatMap(path => [320, 840].flatMap(width => ['light', 'dark'].map(theme => [path, width, theme])));
  const failed = [];
  await Promise.all([0, 1, 2, 3].map(async () => {
    for (let page; (page = pages.shift());) {
      const [path, width, theme] = page;
      await withPage(`${origin}/${path}?component=sheet&theme=${theme}`, async cdp => {
        await delay(300);
        await verify(cdp, path, width, theme);
      }).catch(error => failed.push(error));
    }
  }));
  if (failed.length) throw failed[0];
  for (const theme of ['light', 'dark']) {
    await withPage(`${origin}/index.html?component=sheet&theme=${theme}`, async cdp => {
      let pane;
      for (let attempt = 0; attempt < 100 && !pane?.[1]; attempt++) {
        await delay(100);
        pane = await evaluate(cdp, `(() => {
          const doc = document.querySelectorAll('iframe')[2]?.contentDocument;
          return [doc?.documentElement?.dataset.smoke, doc?.querySelector('[data-gap=sheet]')?.textContent ?? ''];
        })()`);
      }
      assert.equal(pane[0], 'gap');
      assert.match(pane[1], /no Sheet mount/);
    });
  }
  console.log('Verified Sheet');
} finally {
  closeServer();
}
