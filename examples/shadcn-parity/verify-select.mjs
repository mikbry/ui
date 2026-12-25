// Exercise the Select rows with Chrome's real keyboard and pointer input.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const rows = JSON.parse(readFileSync(new URL('./viewer-select-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 32;
const ids = rows.map(row => row.id);
// Option counts. Where the pinned menu lists the empty entry it is an option;
// Groups, Scrollable and RTL show it only as a prompt.
const optionCounts = {demo: 6, 'align-item': 6, groups: 6, scrollable: 27, disabled: 6, invalid: 4, rtl: 8};
const promptOnly = ['groups', 'scrollable', 'rtl'];
const codes = {Tab: 9, Enter: 13, Escape: 27, End: 35, Home: 36, ArrowDown: 40};

function tools(cdp, context) {
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  async function until(probe, condition, message) {
    let result;
    for (let attempt = 0; attempt < 80; attempt++) {
      result = await probe();
      if (condition(result)) return result;
      await delay(50);
    }
    assert.fail(`${context} ${message}: ${JSON.stringify(result)}`);
  }
  async function key(key) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {type, key,
        windowsVirtualKeyCode: codes[key] ?? key.toUpperCase().charCodeAt(0),
        text: type === 'keyDown' ? (key.length === 1 ? key : key === 'Enter' ? '\r' : undefined) : undefined});
    }
    await delay(120);
  }
  async function click(rect) {
    assert.ok(rect?.width > 0 && rect.height > 0, context + ' clickable');
    const point = {x: rect.x + rect.width / 2, y: rect.y + rect.height / 2};
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
    }
    await delay(150);
  }
  return {read, until, key, click};
}

async function prepare(cdp, width, theme, context) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  await delay(350);
  const t = tools(cdp, context);
  assert.equal(await t.read("!!document.querySelector('html.dark, body.dark')") || context.startsWith('webgpu'),
    theme === 'dark' || context.startsWith('webgpu'), context + ' theme');
  assert.equal(await t.read('document.documentElement.scrollWidth <= document.documentElement.clientWidth'), true, context + ' overflow');
  return t;
}

async function verifyDom(cdp, width, theme) {
  const context = `dom ${width}px ${theme}`;
  const {read, until, key} = await prepare(cdp, width, theme, context);
  const target = id => JSON.stringify(`.sample-id-${id} select:not(#language-selector select)`);
  const state = id => read(`(() => {const e = document.querySelector(${target(id)});
    return {value: e.value, options: e.options.length, disabled: e.disabled, invalid: e.getAttribute('aria-invalid') === 'true',
      focused: document.activeElement === e, groups: [...e.querySelectorAll('optgroup')].map(g => g.label)}})()`);
  for (const id of ids) {
    const select = await state(id);
    const prompt = promptOnly.includes(id);
    // The DOM prompt is a disabled option in front of the real choices.
    assert.equal(select.options, optionCounts[id] + (prompt ? 1 : 0), `${context} ${id} options`);
    if (prompt) assert.deepEqual(await read(`(() => {const o = document.querySelector(${target(id)}).options[0];
      return [o.value, o.disabled]})()`), ['', true], `${context} ${id} prompt`);
    assert.equal(select.value, id === 'align-item' ? 'banana' : '', `${context} ${id} initial`);
    assert.equal(select.disabled, id === 'disabled', `${context} ${id} disabled`);
    assert.equal(select.invalid, id === 'invalid', `${context} ${id} invalid`);
  }
  assert.deepEqual((await state('scrollable')).groups,
    ['North America', 'Europe & Africa', 'Asia', 'Australia & Pacific', 'South America'], context);
  assert.equal(await read(`document.querySelector('.sample-id-disabled option[value=grapes]').disabled`), true);
  // The closed native control takes typeahead. Its popup belongs to the OS.
  for (const [id, letter, value] of [['demo', 'b', 'banana'], ['groups', 'c', 'carrot'], ['scrollable', 'f', 'fjt']]) {
    await read(`document.querySelector(${target(id)}).focus()`);
    assert.equal((await state(id)).focused, true, `${context} ${id} focus`);
    await key(letter);
    await until(() => state(id), s => s.value === value, `${id} typeahead`);
    if (promptOnly.includes(id)) {
      await key('Home');
      await delay(100);
      assert.notEqual((await state(id)).value, '', `${context} ${id} prompt cannot be chosen`);
    }
    await delay(1100);
  }
  await read(`document.querySelector(${target('disabled')}).focus()`);
  assert.equal((await state('disabled')).focused, false, context + ' disabled focus');
}

async function verifyReference(cdp, width, theme) {
  const context = `reference ${width}px ${theme}`;
  const {read, until, key, click} = await prepare(cdp, width, theme, context);
  const selector = id => JSON.stringify(`[data-example=${id}] [data-slot=select-trigger]:not([data-name=language-selector])`);
  const state = id => read(`(() => {const e = document.querySelector(${selector(id)});
    e.scrollIntoView({block: 'center'});
    return {...e.getBoundingClientRect().toJSON(), text: e.textContent, open: e.getAttribute('aria-expanded') === 'true',
      disabled: e.disabled, focused: document.activeElement === e}})()`);
  // Base UI keeps closed popups mounted, so read the open one only.
  const options = () => read("[...document.querySelectorAll('[data-slot=select-content][data-open] [role=option]')].map(o => o.textContent.trim())");
  assert.equal((await state('disabled')).disabled, true, context);
  for (const id of ['demo', 'align-item', 'groups', 'scrollable', 'invalid', 'rtl']) {
    await click(await state(id));
    await until(() => state(id), s => s.open, `${id} opens`);
    const listed = await options();
    assert.ok(listed.length >= 3, `${context} ${id} options`);
    if (promptOnly.includes(id)) {
      assert.equal(listed.length, optionCounts[id], `${context} ${id} real options only`);
      assert.ok(!listed.includes((await state(id)).text.trim()), `${context} ${id} prompt is not listed`);
    }
    await key('Escape');
    await until(() => state(id), s => !s.open && s.focused, `${id} Escape returns focus`);
    await delay(250);
  }
  await click(await state('demo'));
  await delay(200);
  await key('End');
  await key('Enter');
  await until(() => state('demo'), s => s.text.startsWith('Pineapple'), 'keyboard commit');
}

async function verifyCanvas(cdp, width, theme) {
  const context = `webgpu ${width}px ${theme}`;
  const {read, until, key, click} = await prepare(cdp, width, theme, context);
  const state = async id => {
    const {parts, origin} = await read(`import('./pkg-canvas/shadcn_parity.js').then(m => ({
      parts: JSON.parse(m.debug_example_controls()), origin: document.querySelector('canvas').getBoundingClientRect().toJSON()}))`);
    const part = parts.find(p => p.kind === 'select' && p.example === id && p.id !== 'language-selector');
    const at = r => ({...r, x: r.x + origin.x, y: r.y + origin.y});
    return part && {...at(part), rows: part.rows?.map(at)};
  };
  for (const id of ids) {
    const select = await until(() => state(id), s => s?.width > 0, id + ' layout');
    assert.ok(select.x >= 0 && select.x + select.width <= width + 1, `${context} ${id} fits`);
    assert.equal(select.options.length, optionCounts[id], `${context} ${id} options`);
    assert.equal(!!select.disabled, id === 'disabled', `${context} ${id} disabled`);
    assert.equal(!!select.invalid, id === 'invalid', `${context} ${id} invalid`);
    assert.equal(select.value ?? '', id === 'align-item' ? 'banana' : '', `${context} ${id} initial`);
  }
  await click(await state('disabled'));
  assert.ok(!(await state('disabled')).open, context + ' disabled stays closed');
  await click(await state('demo'));
  await until(() => state('demo'), s => s.open, 'pointer opens');
  await key('ArrowDown');
  await key('Escape');
  await until(() => state('demo'), s => !s.open && s.value === '', 'Escape keeps the value');
  await key('ArrowDown');
  await key('ArrowDown');
  await key('Enter');
  await until(() => state('demo'), s => s.value === 'apple', 'keyboard commit');
  await click(await state('scrollable'));
  const open = await until(() => state('scrollable'), s => s.open && s.rows?.length, 'long list opens');
  assert.ok(open.rows.length < 33, context + ' long list is clipped to a scrolling window');
  await key('End');
  await key('Enter');
  await until(() => state('scrollable'), s => s.value === 'clt', 'last option commits');
  await click(await state('scrollable'));
  await until(() => state('scrollable'), s => s.open, 'long list reopens');
  await key('Home');
  await key('Enter');
  await until(() => state('scrollable'), s => s.value === 'est', 'Home stops at the first real option');
}

try {
  for (const width of [320, 840]) {
    for (const theme of ['light', 'dark']) {
      for (const [path, check] of [['mikui.html', verifyDom], ['viewer-reference/index.html', verifyReference], ['webgpu.html', verifyCanvas]]) {
        await withPage(`${origin}/${path}?component=select&theme=${theme}`, cdp => check(cdp, width, theme));
      }
    }
  }
  // A language change remounts the pane and keeps the chosen value.
  await withPage(`${origin}/mikui.html?component=select&lang=en`, async cdp => {
    const {read, until, key} = await prepare(cdp, 840, 'light', 'dom locale');
    const rtl = `document.querySelector('.sample-id-rtl select:not(#language-selector select)')`;
    await read(`${rtl}.focus()`);
    await key('c');
    await until(() => read(`${rtl}.value`), value => value === 'carrot', 'choice');
    const previous = await read('performance.timeOrigin');
    await read(`(() => {const s = document.querySelector('#language-selector select');
      s.value = 'he'; s.dispatchEvent(new Event('change', {bubbles: true}));})()`);
    await waitForPaneReload(cdp, previous, 'he');
    assert.deepEqual(await read(`[${rtl}.value, ${rtl}.selectedOptions[0].textContent, getComputedStyle(${rtl}).direction]`),
      ['carrot', 'גזר', 'rtl']);
  });
  console.log('Verified Select');
} finally {
  closeServer();
}
