// Exercise the documented native selects through Chrome's trusted input path.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = JSON.parse(readFileSync(new URL('./viewer-native-select-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 32;
const labels = {
  en: ['Select status', 'Todo', 'In Progress', 'Done', 'Cancelled'],
  ar: ['اختر الحالة', 'مهام', 'قيد التنفيذ', 'منجز', 'ملغي'],
  he: ['בחר סטטוס', 'לעשות', 'בתהליך', 'הושלם', 'בוטל'],
};
const languageNames = {en: 'English', he: 'Hebrew (עברית)'};
const statusOptions = language => ['', 'todo', 'in-progress', 'done', 'cancelled']
  .map((value, i) => [value, labels[language][i], null]);
const fruits = first => [
  ['', first, null], ['apple', 'Apple', null], ['banana', 'Banana', null], ['blueberry', 'Blueberry', null],
];
const departments = [
  ['', 'Select department', null],
  ['frontend', 'Frontend', 'Engineering'], ['backend', 'Backend', 'Engineering'], ['devops', 'DevOps', 'Engineering'],
  ['sales-rep', 'Sales Rep', 'Sales'], ['account-manager', 'Account Manager', 'Sales'], ['sales-director', 'Sales Director', 'Sales'],
  ['support', 'Customer Support', 'Operations'], ['product-manager', 'Product Manager', 'Operations'], ['ops-manager', 'Operations Manager', 'Operations'],
];
const expected = {
  demo: statusOptions('en'), groups: departments, disabled: fruits('Disabled'),
  invalid: fruits('Error state'), rtl: statusOptions('ar'),
};
const keyCodes = {Tab: 9, Enter: 13, Escape: 27, Home: 36, End: 35, ArrowDown: 40};

async function verify(cdp, host, width, theme) {
  const gpu = host === 'gpu';
  const reference = host === 'reference';
  const context = `${host} ${width}px`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const canvas = expression => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>${expression})`);

  async function until(probe, condition, message) {
    let result;
    let error;
    for (let attempt = 0; attempt < 80; attempt++) {
      try {
        result = await probe();
        error = undefined;
      } catch (reason) {
        result = undefined;
        error = reason;
      }
      if (condition(result)) return result;
      await delay(50);
    }
    assert.fail(`${context} ${message}: ${error ?? JSON.stringify(result)}`);
  }

  async function key(key) {
    const character = key.length === 1;
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, windowsVirtualKeyCode: keyCodes[key] ?? key.toUpperCase().charCodeAt(0),
        text: type === 'keyDown' ? (character ? key : key === 'Enter' ? '\r' : undefined) : undefined,
      });
    }
  }

  async function click(rect) {
    assert.ok(rect?.width > 0 && rect.height > 0, `${context} clickable control`);
    const x = rect.x + rect.width / 2;
    const y = rect.y + rect.height / 2;
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x, y});
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1});
    }
  }

  async function tap(rect) {
    assert.ok(rect?.width > 0 && rect.height > 0, `${context} tappable control`);
    const point = {x: rect.x + rect.width / 2, y: rect.y + rect.height / 2};
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [point]});
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
  }

  async function state(row, languageSelector = false) {
    if (gpu) {
      const {parts, origin, focus} = await canvas(`({
        parts: JSON.parse(m.debug_example_controls()),
        origin: document.querySelector('canvas').getBoundingClientRect().toJSON(),
        focus: Array.from(m.debug_focused_control_center()),
      })`);
      const part = parts.find(part => part.kind === 'select' && part.example === row &&
        (part.id === 'language-selector') === languageSelector);
      if (!part) return null;
      const rect = r => ({...r, x: r.x + origin.x, y: r.y + origin.y});
      return {
        ...rect(part), rows: part.rows?.map(rect), canvas: origin,
        focused: Math.abs(focus[0] - part.x - part.width / 2) < 1 &&
          Math.abs(focus[1] - part.y - part.height / 2) < 1,
      };
    }
    const target = languageSelector ? (reference ? '[data-name="language-selector"]' : '#language-selector select')
      : 'select[data-slot="native-select"]:not(#language-selector select)';
    const selector = `[data-example="${row}"] ${target}, .sample-id-${row} ${target}`;
    return read(`(() => {
      const el = document.querySelector(${JSON.stringify(selector)});
      if (!el) return null;
      const icon = el.parentElement.querySelector('[data-slot="native-select-icon"]');
      return {
        ...el.getBoundingClientRect().toJSON(), native: el instanceof HTMLSelectElement,
        value: el.value, selected: el.selectedIndex, disabled: el.disabled, invalid: el.getAttribute('aria-invalid') === 'true',
        focused: document.activeElement === el, direction: getComputedStyle(el).direction,
        icon: icon?.getBoundingClientRect().toJSON(),
        options: Array.from(el.options ?? [], opt => ({value: opt.value, label: opt.label,
          disabled: opt.disabled, group: opt.parentElement.tagName === 'OPTGROUP' ? opt.parentElement.label : null})),
      };
    })()`);
  }

  const checkOptions = (control, options, row) => {
    assert.deepEqual(control.options?.map(opt => [opt.value, opt.label, opt.group ?? null]), options, `${context} ${row} options`);
    assert.equal(control.options[0].disabled, false, `${context} ${row} empty option enabled`);
  };
  const checkDirection = (control, direction, row) => {
    assert.equal(control.direction, direction, `${context} ${row} direction`);
    if (gpu) return;
    assert.ok(control.icon?.width > 0, `${context} ${row} icon`);
    const inset = direction === 'rtl' ? control.icon.x - control.x
      : control.x + control.width - control.icon.x - control.icon.width;
    assert.ok(Math.abs(inset - 10) < 1, `${context} ${row} logical icon inset: ${inset}`);
  };
  const focus = (row, selector = false) => until(() => state(row, selector), control => control?.focused, `${row} focus`);
  const selected = (row, value) => until(() => state(row), control => control?.value === value, `${row} selects ${value}`);
  const opened = (row, selector = false) => until(() => state(row, selector), control => control?.open && control.rows?.length > 0, `${row} popup`);
  const highlighted = (row, index) => until(() => state(row), control => control?.open && control.highlighted === index,
    `${row} highlights option ${index}`);
  const option = (control, label) => control.rows.find(item => item.label === label);

  async function changeLanguage(language) {
    const previousOrigin = reference ? null : await read('performance.timeOrigin');
    const name = languageNames[language];
    const control = await until(() => state('rtl', true), part => part?.width > 0, 'language picker');
    if (gpu) {
      await click(control);
      await click(option(await opened('rtl', true), name));
    } else if (reference) {
      await click(control);
      const bounds = await until(() => read(`new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>{
        const node = Array.from(document.querySelectorAll('[role="option"]'))
          .find(node => node.textContent.trim() === ${JSON.stringify(name)});
        const rect = node?.getBoundingClientRect();
        done(rect && node.contains(document.elementFromPoint(rect.x+rect.width/2, rect.y+rect.height/2)) ? rect.toJSON() : null);
      })))`),
      rect => rect?.width > 0, `${name} option`);
      await click(bounds);
    } else {
      await read('document.querySelector("#language-selector select").focus()');
      await key(name[0].toLowerCase());
    }
    if (!reference) await waitForPaneReload(cdp, previousOrigin, language);
    const translated = await until(() => state('rtl'), part => part?.options?.[0]?.label === labels[language][0], `${name} live switch`);
    checkOptions(translated, statusOptions(language), 'rtl');
    checkDirection(translated, language === 'en' ? 'ltr' : 'rtl', name);
    return translated;
  }

  async function pickEnglishStatus(label) {
    await click(await state('rtl'));
    if (gpu) {
      await click(option(await opened('rtl'), label));
    } else {
      await focus('rtl');
      await key('Escape');
      await key(label[0].toLowerCase());
    }
  }

  async function paneSettings() {
    const settings = await read(`(() => {
      const query = new URLSearchParams(location.search);
      return {component: query.get('component'), theme: query.get('theme'),
        variant: query.get('variant'), hash: location.hash};
    })()`);
    assert.deepEqual(settings, {component: 'native-select', theme, variant: 'a b', hash: '#pane-check'},
      `${context} locale change keeps the pane URL settings`);
  }

  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
  for (const {id} of rows) {
    const control = await until(() => state(id), part => part?.width > 0, `${id} layout`);
    if (!gpu) assert.ok(control.native, `${context} ${id} renders a native select`);
    assert.ok(control.x >= 0 && control.x + control.width <= width + 1, `${context} ${id} fits`);
    assert.ok(Math.abs(control.height - 32) < 1, `${context} ${id} trigger height: ${control.height}`);
    assert.equal(control.value, '', `${context} ${id} starts on the empty option`);
    assert.equal(control.selected, 0, `${context} ${id} starts on the first option`);
    assert.equal(!!control.disabled, id === 'disabled', `${context} ${id} disabled`);
    assert.equal(!!control.invalid, id === 'invalid', `${context} ${id} invalid`);
    checkDirection(control, id === 'rtl' ? 'rtl' : 'ltr', id);
    checkOptions(control, expected[id], id);
  }

  await key('Tab');
  await focus('demo');
  if (gpu) {
    await key('ArrowDown');
    await opened('demo');
    await key('ArrowDown');
    assert.equal((await highlighted('demo', 1)).value, '', `${context} highlight keeps the committed value`);
    await key('Escape');
    await until(() => state('demo'), part => !part?.open && part?.value === '', 'Escape cancels the tentative selection');
    await key('ArrowDown');
    await key('ArrowDown');
    await key('Enter');
  } else {
    // Native select typeahead is available in headless Chrome without an OS popup.
    await key('t');
  }
  await selected('demo', 'todo');
  if (gpu) {
    await key('d');
    assert.ok(!(await selected('demo', 'done')).open, `${context} closed typeahead commits without opening`);
    // A space within an active prefix searches multiword labels.
    await delay(550);
    await key(' ');
    await opened('demo');
    await key('End');
    await highlighted('demo', 4);
    await key('Home');
    await highlighted('demo', 0);
    await key('c');
    assert.equal((await highlighted('demo', 4)).value, 'done', `${context} open typeahead keeps the committed value`);
    await key('Enter');
    await selected('demo', 'cancelled');
    for (const letter of 'in p') await key(letter);
    assert.ok(!(await selected('demo', 'in-progress')).open, `${context} Space extends a multiword prefix`);
    await click(await state('demo'));
    await click(option(await opened('demo'), 'Select status'));
  } else {
    // Let Chrome's native typeahead buffer expire before searching again.
    await delay(1100);
    await key('s');
  }
  await selected('demo', '');
  await key('Tab');
  await focus('groups');
  if (gpu) {
    await key('ArrowDown');
    const group = await opened('groups');
    assert.deepEqual(group.rows.filter(item => item.index == null).map(item => item.label),
      ['Engineering', 'Sales', 'Operations'], `${context} popup group headings`);
    const last = option(group, 'Operations Manager');
    assert.ok(last.width > 0 && last.height > 0 &&
      last.x >= Math.max(0, group.canvas.left) && last.y >= Math.max(0, group.canvas.top) &&
      last.x + last.width <= Math.min(width, group.canvas.right) + 1 &&
      last.y + last.height <= Math.min(height, group.canvas.bottom) + 1,
      `${context} last option fits the canvas and viewport: ${JSON.stringify(last)}`);
    await click(option(group, 'Sales'));
    await selected('groups', '');
    const current = await state('groups');
    if (!current.open) await key('ArrowDown');
    await click(option(await opened('groups'), 'Operations Manager'));
    await selected('groups', 'ops-manager');
    // Keep the full canvas and shorten just the visible browser window.
    // The popup has to scroll independently of both its trigger and the page.
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 380, deviceScaleFactor: 1, mobile: false});
    await delay(120);
    const touch = width === 320;
    if (touch) await read("document.querySelector('canvas').style.touchAction='auto'");
    if (touch) await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 1});
    const press = touch ? tap : click;
    await press(await state('groups'));
    const clipped = await until(() => state('groups'), part => part?.open && part.rows.length > 1 &&
      part.rows.length < group.rows.length, 'bounded popup');
    const top = clipped.rows[0];
    const bottom = clipped.rows.at(-1);
    assert.ok(top.y >= 0 && bottom.y + bottom.height <= 380, 'popup lies inside the browser window');
    assert.equal(bottom.label, 'Operations Manager');
    const x = top.x + top.width / 2;
    const y = top.y + top.height / 2;
    if (touch) {
      for (let swipe = 0; swipe < 3; swipe++) {
        await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x, y}]});
        for (const distance of [12, 42, 72, 100]) {
          await cdp.send('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: [{x, y: y + distance}]});
        }
        await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
      }
    } else {
      await cdp.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x, y, deltaX: 0, deltaY: -450});
    }
    const scrolled = await until(() => state('groups'), part => part?.open &&
      part.rows[0]?.label === 'Select department', 'pointer scroll reaches the first option');
    assert.equal(scrolled.value, 'ops-manager', 'scroll does not commit');
    assert.equal(scrolled.canvas.top, clipped.canvas.top, 'scroll stays inside the popup');
    await press(scrolled.rows[0]);
    await selected('groups', '');
    if (touch) {
      // The fixture normally disables page pans. Check a default host too.
      await tap(await state('groups'));
      await opened('groups');
      const outside = {x: 12, y: 310};
      await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [outside]});
      for (const y of [286, 266, 228, 213]) {
        await cdp.send('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: [{x: outside.x, y}]});
        await delay(42);
      }
      await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
      await until(() => read('scrollY'), y => y > 0, 'swipe outside the popup pans the page');
      await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: false});
      await key('Escape');
      await read("document.querySelector('canvas').style.removeProperty('touch-action');scrollTo(0,0)");
    }
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    await delay(120);
    await click(await state('groups'));
    await click(option(await opened('groups'), 'Operations Manager'));
  } else {
    await key('o');
  }
  await selected('groups', 'ops-manager');
  await key('Tab');
  await focus('invalid');
  if (gpu) {
    const press = width === 320 ? tap : click;
    if (width === 320) await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 1});
    await press(await state('invalid'));
    await press(option(await opened('invalid'), 'Banana'));
    if (width === 320) await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: false});
  } else {
    await key('b');
  }
  assert.equal((await selected('invalid', 'banana')).invalid, true, `${context} invalid remains selectable`);
  await click(await state('disabled'));
  await key('ArrowDown');
  const disabled = await selected('disabled', '');
  assert.ok(!disabled.focused && !disabled.open, `${context} disabled control rejects pointer and keyboard`);
  if (gpu && (await state('invalid')).open) await key('Escape');

  await changeLanguage('en');
  await pickEnglishStatus('Todo');
  await selected('rtl', 'todo');
  assert.equal((await changeLanguage('he')).value, 'todo', `${context} selected value after changing locale`);
  await paneSettings();
  assert.equal((await changeLanguage('en')).value, 'todo', `${context} selected value after switching back`);
  await pickEnglishStatus('Select status');
  await selected('rtl', '');
  assert.equal((await changeLanguage('he')).value, '', `${context} empty value survives a locale change`);
  await paneSettings();
  if (gpu && width === 840) {
    // Clip inside this document independently of the browser and iframe.
    await read(`(() => {
      const canvas = document.querySelector('canvas');
      const host = document.createElement('div');
      host.id = 'clip-host';
      host.style.cssText = 'height:120px;overflow:hidden';
      canvas.before(host);
      host.append(canvas);
      host.scrollTop = 120;
    })()`);
    await delay(120);
    const trigger = await state('groups');
    await click(trigger);
    const small = await opened('groups');
    assert.ok(small.rows.length < 5 && small.rows.every(r => r.y >= 0 && r.y + r.height <= 120),
      `options fit the 120 px parent clip: ${JSON.stringify(small.rows)}`);
    await key('Escape');
    await read(`(() => {
      const host = document.getElementById('clip-host');
      host.style.height = '80px';
      host.scrollTop += ${trigger.y + trigger.height / 2 - 40};
    })()`);
    await delay(120);
    const centered = await state('groups');
    assert.ok(Math.abs(centered.y - 24) < 1, '24 pixels above and below the trigger');
    await click(centered);
    const one = await opened('groups');
    assert.equal(one.rows.length, 1);
    const [target] = one.rows;
    assert.ok(target.y >= 0 && target.y + target.height <= 80);
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: target.x + target.width / 2,
      y: target.y + target.height / 2, deltaX: 0, deltaY: 450});
    assert.equal(target.index, 0);
    const last = await until(() => state('groups'), p => p?.rows?.[0]?.index === 9, 'one-row wheel');
    await click(last.rows[0]);
    await selected('groups', 'ops-manager');

    // An absolutely positioned canvas escapes a static overflow wrapper
    // when its containing block is outside that wrapper.
    await read(`(() => {
      const host = document.getElementById('clip-host');
      host.scrollTop = 0;
      host.parentElement.style.position = 'relative';
      const canvas = host.querySelector('canvas');
      Object.assign(canvas.style, {position:'absolute', top:'0', left:'0'});
    })()`);
    await delay(120);
    const escaped = await state('groups');
    assert.ok(escaped.y > 80);
    await click(escaped);
    const free = await opened('groups');
    assert.equal(free.rows.length, departments.length + 3);
    await click(free.rows[0]);
    await selected('groups', '');
  }
}

try {
  const selected = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (selected.length && !selected.includes(host)) continue;
    for (const [width, theme] of [[840, 'light'], [320, 'dark']]) {
      const params = new URLSearchParams({component: 'native-select', theme, variant: 'a b'});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}#pane-check`, cdp => verify(cdp, host, width, theme));
    }
    console.log('Verified Native Select', host);
  }
} finally {
  closeServer();
}
