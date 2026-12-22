import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', gpu: 'webgpu.html', reference: 'viewer-reference/index.html'};
const rows = JSON.parse(readFileSync(new URL('./viewer-input-group-rows.json', import.meta.url)));
const bounds = new Map();
let height = 0;
for (const row of rows) {
  bounds.set(row.id, [height, height + row.height]);
  height += row.height;
}
const scope = id => `:is(.sample-id-${id},[data-example="${id}"])`;
const includes = (element, row) => {
  const [start, end] = bounds.get(row);
  return element.y >= start && element.y < end;
};

async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const wasm = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.${name}()))`);

  async function until(readValue, matches, message) {
    let value;
    for (let attempt = 0; attempt < 36; attempt++) {
      value = await readValue();
      if (matches(value)) return value;
      await delay(50);
    }
    assert.fail(`${host} ${message}: ${JSON.stringify(value)}`);
  }

  const domControls = (id, selector) => read(`(() => {
    const root = document.querySelector(${JSON.stringify(scope(id))});
    return [...(root?.querySelectorAll(${JSON.stringify(selector)}) ?? [])].map(e => ({
      ...e.getBoundingClientRect().toJSON(), label: e.getAttribute('aria-label') || e.textContent.trim(),
      placeholder: e.placeholder, kind: e.localName, value: e.value, pressed: e.getAttribute('aria-pressed'),
      copied: e.getAttribute('data-copied'), focused: e === document.activeElement,
    })).filter(e => e.width > 0 && e.height > 0);
  })()`);
  const nodes = async (id, selector) => {
    if (!gpu) return domControls(id, selector);
    const controls = await wasm('debug_example_controls');
    return controls.filter(control => includes(control, id) && control.width > 0 && control.height > 0);
  };
  const editors = async id => (await nodes(id, 'input:not([type=hidden]), textarea'))
    .filter(node => node.kind === 'input' || node.kind === 'textarea');
  const editor = async (id, placeholder) => (await editors(id)).find(node => node.placeholder === placeholder);
  const button = async (id, label) => (await nodes(id, 'button')).find(node => node.label === label);
  const text = async value => gpu
    ? (await wasm('debug_example_elements')).some(node => node.kind === 'text' && node.text.includes(value))
    : read(`[...document.querySelectorAll('body *')].some(e => e.childElementCount === 0
        && e.textContent.includes(${JSON.stringify(value)}) && e.getClientRects().length > 0
        && getComputedStyle(e).visibility !== 'hidden')`);

  async function click(control) {
    assert.ok(control, `${host} control has live geometry`);
    const x = control.x + control.width / 2;
    const y = control.y + control.height / 2;
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1});
    }
  }
  async function key(key, code) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key,
        windowsVirtualKeyCode: code,
        text: type === 'keyDown' ? key === 'Enter' ? '\r' : key.length === 1 ? key : undefined : undefined,
      });
    }
  }
  async function type(value) {
    for (const ch of value) await key(ch, ch.toUpperCase().charCodeAt(0));
  }
  const filled = async (id, placeholder, value) => gpu
    ? (await wasm('debug_example_elements')).some(node => includes(node, id) && node.kind === 'input' && node.text === value)
    : (await editor(id, placeholder))?.value === value;
  const menuItems = async () => gpu
    ? (await wasm('debug_dropdown_menus')).controls.filter(control => control.layer != null)
      .map(e => ({...e, label: e.name, x: e.x - e.width / 2, y: e.y - e.height / 2}))
    : read(`[...document.querySelectorAll('[role=menuitem]')].filter(e => e.getClientRects().length > 0
        && getComputedStyle(e).visibility !== 'hidden').map(e => ({...e.getBoundingClientRect().toJSON(),
        label:e.getAttribute('aria-label') || e.textContent.trim()}))`);

  for (const width of [840, 320]) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: height + 16, deviceScaleFactor: 1, mobile: false});
    await read('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))');
    await until(() => editor('demo', 'Search...'), input => input?.x >= 0 && input.x + input.width <= width + 1,
      `lays out the preview at ${width}px`);
    for (const {id} of rows) {
      const inputs = await editors(id);
      assert.ok(inputs.length > 0, `${host} has an editor in ${id}`);
      for (const input of inputs) {
        assert.ok(input.x >= -1 && input.x + input.width <= width + 1,
          `${host} ${id} editor fits ${width}px: ${JSON.stringify(input)}`);
      }
    }
    assert.ok(await text('١٢ نتيجة'), `${host} renders Arabic result count`);
    const result = gpu
      ? (await wasm('debug_example_elements')).find(node => includes(node, 'rtl') && node.text === '١٢ نتيجة')
      : (await domControls('rtl', '[data-slot=input-group-addon],span')).find(node => node.label === '١٢ نتيجة');
    assert.ok(result && result.x < (await editor('rtl', 'بحث...')).x,
      `${host} Arabic results stay at the inline end`);
    if (!gpu) {
      assert.equal(await read(`getComputedStyle(document.querySelector(${JSON.stringify(scope('rtl') + ' input[placeholder="بحث..."]')})).direction`),
        'rtl', `${host} inherits Arabic direction`);
    }
  }

  const shortcut = gpu
    ? (await nodes('kbd')).find(e => e.kind === 'kbd')
    : (await domControls('kbd', 'kbd'))[0];
  await click(shortcut);
  await until(() => editor('kbd','Search...'), input => input?.focused, 'keycap transfers focus to its editor');
  const searchIcon = gpu
    ? (await nodes('demo')).find(e => e.kind === 'icon')
    : (await domControls('demo', '[data-slot=input-group-addon] svg, svg.input-group-addon-icon'))[0];
  await click(searchIcon);
  await until(() => editor('demo','Search...'), input => input?.focused, 'icon transfers focus to its editor');
  await click(await editor('inline-start', 'Search...'));
  const results = gpu
    ? (await wasm('debug_example_elements')).find(e => includes(e,'demo') && e.text === '12 results')
    : (await domControls('demo', '[data-slot=input-group-addon]')).find(e => e.label === '12 results');
  await click(results);
  await until(() => editor('demo','Search...'), input => input?.focused, 'text transfers focus to its editor');
  await type('query');
  await until(() => filled('demo', 'Search...', 'query'), Boolean, 'edits the demo input');
  await click(await editor('rtl', 'بحث...'));
  await type('rtl');
  await until(() => filled('rtl', 'بحث...', 'rtl'), Boolean, 'edits the RTL input');
  const custom = await editor('custom', 'Autoresize textarea...');
  await click(custom);
  for (let line = 0; line < 5; line++) {
    await type('a');
    await key('Enter', 13);
  }
  await until(() => editor('custom', 'Autoresize textarea...'), input => input?.height > custom.height + 16,
    'grows the custom textarea with its content');

  // Observe the browser clipboard call without changing the desktop clipboard.
  await read(`Object.defineProperty(navigator, 'clipboard', {configurable: true, value: {
    writeText: async value => { window.inputGroupCopy = value }
  }})`);
  await click(await button('button', 'Copy'));
  await until(() => read('window.inputGroupCopy'), value => value === 'https://x.com/shadcn', 'copies the pinned URL');
  const copied = async () => host === 'reference'
    ? read(`Boolean(document.querySelector('[data-example=button] [aria-label=Copy] .tabler-icon-check'))`)
    : String((await button('button', 'Copy'))?.copied) === 'true';
  await until(copied, Boolean, 'reports a successful copy');

  await click(await button('button', 'Favorite'));
  await until(() => button('button', 'Favorite'), node => String(node?.pressed) === 'true', 'sets the favorite');
  await click(await button('button', 'Favorite'));
  await until(() => button('button', 'Favorite'), node => String(node?.pressed) === 'false', 'clears the favorite');

  await click(await button('button', 'Connection information'));
  await until(() => text('Your connection is not secure.'), Boolean, 'opens the connection popover');
  await key('Escape', 27);
  await until(() => text('Your connection is not secure.'), visible => !visible, 'dismisses the popover');

  await click(await button('dropdown', 'More'));
  const menu = await until(menuItems, items => ['Settings', 'Copy path', 'Open location']
    .every(label => items.some(item => item.label === label)), 'opens the file actions dropdown');
  await click(menu.find(item => item.label === 'Open location'));
  await until(menuItems, items => items.length === 0, 'closes the dropdown after activation');
  await click(await button('dropdown', 'Search In...'));
  await until(menuItems, items => items.some(item => item.label === 'Documentation'), 'opens the search scope dropdown');
  await key('Escape', 27);
  await until(menuItems, items => items.length === 0, 'closes the dropdown with Escape');
  await delay(350);
  await until(copied, value => !value, 'clears the copy confirmation');

  console.log(`Verified Input Group ${host}`);
}

try {
  const requested = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (requested.length && !requested.includes(host)) continue;
    await withPage(`http://127.0.0.1:${port}/${path}?component=input-group&lang=ar`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
