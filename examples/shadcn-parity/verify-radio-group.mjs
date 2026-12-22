// Exercise radio groups through Chrome's real tab order, keyboard, and hit targets.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = new Map();
let height = 0;
for (const row of JSON.parse(readFileSync(new URL('./viewer-radio-group-rows.json', import.meta.url)))) {
  rows.set(row.id, {...row, top: height});
  height += row.height;
}
height += 24;

const spacing = ['default', 'comfortable', 'compact'];
const labels = {
  en: ['Default', 'Comfortable', 'Compact'],
  ar: ['افتراضي', 'مريح', 'مضغوط'],
  he: ['ברירת מחדל', 'נוח', 'קומפקטי'],
};
const descriptions = {
  en: ['Standard spacing for most use cases.', 'More space between elements.', 'Minimal spacing for dense layouts.'],
  ar: ['تباعد قياسي لمعظم حالات الاستخدام.', 'مساحة أكبر بين العناصر.', 'تباعد أدنى للتخطيطات الكثيفة.'],
  he: ['ריווח סטנדרטי לרוב מקרי השימוש.', 'יותר מקום בין האלמנטים.', 'ריווח מינימלי לפריסות צפופות.'],
};
const examples = {
  demo: {values: spacing, names: labels.en, selected: 'comfortable'},
  description: {values: spacing, names: labels.en, selected: 'comfortable', copy: descriptions.en},
  'choice-card': {values: ['plus', 'pro', 'enterprise'], names: ['Plus', 'Pro', 'Enterprise'], selected: 'plus',
    copy: ['For individuals and small teams.', 'For growing businesses.', 'For large teams and enterprises.']},
  fieldset: {values: ['monthly', 'yearly', 'lifetime'], names: ['Monthly ($9.99/month)', 'Yearly ($99.99/year)', 'Lifetime ($299.99)'],
    selected: 'monthly', copy: ['Subscription Plan', 'Yearly and lifetime plans offer significant savings.']},
  disabled: {values: ['option1', 'option2', 'option3'], names: ['Disabled', 'Option 2', 'Option 3'], selected: 'option2'},
  invalid: {values: ['email', 'sms', 'both'], names: ['Email only', 'SMS only', 'Both Email & SMS'], selected: 'email',
    copy: ['Notification Preferences', 'Choose how you want to receive notifications.']},
  rtl: {values: spacing, names: labels.ar, selected: 'comfortable', copy: descriptions.ar},
};
const languageNames = {ar: 'Arabic (العربية)', en: 'English', he: 'Hebrew (עברית)'};
const codes = {Tab: 9, Enter: 13, ' ': 32, End: 35, Home: 36, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40};
const truthy = value => value === true || value === 'true';
const clean = value => String(value ?? '').replace(/\s+/gu, ' ').trim();

async function verify(cdp, host, width, theme) {
  const gpu = host === 'gpu';
  const reference = host === 'reference';
  const context = `${host} ${width}px ${theme}`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const canvas = expression => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>${expression})`);
  const settleLayout = () => read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
  let viewportWidth = width;

  async function until(probe, condition, message) {
    const end = Date.now() + 3500;
    let result;
    do {
      try {
        result = await probe();
      } catch (error) {
        result = {error: error.message};
      }
      if (condition(result)) return result;
      await delay(35);
    } while (Date.now() < end);
    assert.fail(`${context} ${message}: ${JSON.stringify(result)}`);
  }

  async function resize(newWidth) {
    viewportWidth = newWidth;
    await cdp.send('Emulation.setDeviceMetricsOverride', {width: newWidth, height, deviceScaleFactor: 1, mobile: false});
    await settleLayout();
  }

  async function key(key, modifiers = 0) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, modifiers, code: key === ' ' ? 'Space' : key.length === 1 ? 'Key' + key.toUpperCase() : key,
        windowsVirtualKeyCode: codes[key] ?? key.toUpperCase().charCodeAt(0),
        text: type === 'keyDown' ? (key === 'Enter' ? '\r' : key.length === 1 ? key : undefined) : undefined,
      });
    }
  }

  async function click(rect) {
    assert.ok(rect?.width > 0 && rect.height > 0, `${context} clickable bounds`);
    const x = rect.x + rect.width / 2;
    const y = rect.y + rect.height / 2;
    assert.ok(x >= 0 && x < viewportWidth && y >= 0 && y < height, `${context} click in pane at ${x},${y}`);
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1});
    }
  }

  async function snapshot(row) {
    const {top, height: rowHeight} = rows.get(row);
    if (gpu) {
      const {parts, texts, origin} = await canvas(`({
        parts: JSON.parse(m.debug_example_controls()).filter(item=>item.example===${JSON.stringify(row)}),
        texts: JSON.parse(m.debug_example_elements()).filter(item=>item.kind==='text' && item.y>=${top} && item.y<${top + rowHeight}),
        origin: document.querySelector('canvas').getBoundingClientRect().toJSON(),
      })`);
      const rect = item => ({...item, x: item.x + origin.x, y: item.y + origin.y});
      const boxes = parts.filter(item => item.slot === 'radio-group-indicator' && item.width > 0 && item.height > 0).map(rect);
      const group = parts.find(item => item.slot === 'radio-group');
      return {
        direction: group?.direction,
        group: group && rect(group),
        radios: parts.filter(item => item.kind === 'radio' && item.slot === 'radio-group-item')
          .map(item => ({...rect(item), name: clean(item.label), checked: truthy(item.checked),
            disabled: truthy(item.disabled) || truthy(item.disabledState), invalid: truthy(item.invalid),
            indicator: boxes.find(box => box.y >= item.y + origin.y - 1 && box.y + box.height <= item.y + origin.y + item.height + 1)})),
        copy: texts.map(rect),
      };
    }
    return read(`(() => {
      const row=document.querySelector('[data-example="${row}"], .sample-id-${row}');
      const group=row?.querySelector('[role=radiogroup][data-slot=radio-group]');
      if (!group) return null;
      const clean=value=>(value??'').replace(/\\s+/gu,' ').trim();
      const bounds=node=>node?.getBoundingClientRect().toJSON();
      const radios=[...group.querySelectorAll('[role=radio][data-slot=radio-group-item]')].map(node=>{
        const attr=name=>node.getAttribute(name);
        const input=node.nextElementSibling?.matches('input[type=radio]') ? node.nextElementSibling : null;
        const label=input?.labels?.[0];
        const name=attr('aria-label')||attr('aria-labelledby')?.split(/\\s+/u)
          .map(id=>document.getElementById(id)?.innerText||'').join(' ')||label?.innerText;
        const indicator=${reference} ? node : node.querySelector('[data-slot=radio-group-indicator]');
        return {...bounds(node), name:clean(name), value:attr('data-value')??input?.value,
          checked:attr('aria-checked')==='true', disabled:attr('aria-disabled')==='true'||node.hasAttribute('disabled')||!!input?.disabled,
          invalid:attr('aria-invalid')==='true', focused:document.activeElement===node||document.activeElement===input,
          direction:getComputedStyle(node).direction, indicator:bounds(indicator)};
      });
      const copy=[];
      const walker=document.createTreeWalker(row,NodeFilter.SHOW_TEXT);
      while(walker.nextNode()){
        const text=clean(walker.currentNode.textContent);
        if (!text) continue;
        const range=document.createRange();
        range.selectNodeContents(walker.currentNode);
        copy.push({...range.getBoundingClientRect().toJSON(),text});
      }
      return {group:bounds(group), direction:getComputedStyle(group).direction, radios, copy};
    })()`);
  }

  const get = row => until(() => snapshot(row), data => data?.radios?.length === 3, `${row} renders three named radios`);
  const chosen = state => state.radios.filter(radio => radio.checked).map(radio => radio.value);
  const control = (state, value) => state.radios.find(radio => radio.value === value);
  const textBox = (state, text) => state.copy.find(item => clean(item.text) === text && item.width > 0 && item.height > 0);

  async function selected(row, value, focused = false) {
    return until(() => snapshot(row), state => state?.radios && chosen(state).join(',') === value &&
      (!focused || control(state, value)?.focused), `${row} selects${focused ? ' and focuses' : ''} ${value}`);
  }

  function verifyLayout(row, state, sample, selectedValue = sample.selected, language = null) {
    const direction = language && language !== 'en' ? 'rtl' : 'ltr';
    assert.deepEqual(state.radios.map(item => item.value), sample.values, `${context} ${row} value order`);
    assert.deepEqual(chosen(state), [selectedValue], `${context} ${row} single selection`);
    for (const [index, radio] of state.radios.entries()) {
      const name = sample.names[index];
      assert.ok(radio.name === name || radio.name.startsWith(name + ' '), `${context} ${row} accessible name: ${radio.name}`);
      assert.equal(radio.disabled, row === 'disabled' && index === 0, `${context} ${row} availability for ${name}`);
      assert.equal(radio.invalid, row === 'invalid', `${context} ${row} validation for ${name}`);
      assert.equal(radio.direction, direction, `${context} ${row} direction for ${name}`);
      assert.ok(radio.x >= -1 && radio.x + radio.width <= viewportWidth + 1 && radio.width > 0 && radio.height > 0,
        `${context} ${row} ${name} fits the pane`);
      const label = textBox(state, name);
      assert.ok(label, `${context} ${row} visibly renders ${name}`);
      const circle = radio.indicator;
      assert.ok(Math.abs((circle?.width ?? 0) - 16) <= 1 && Math.abs((circle?.height ?? 0) - 16) <= 1,
        `${context} ${row} ${name} has a 16px radio circle: ${JSON.stringify(circle)}`);
      const indicatorAtEnd = row === 'choice-card' || direction === 'rtl';
      assert.ok(indicatorAtEnd ? circle.x >= label.x + label.width - 1 : circle.x + circle.width <= label.x + 1,
        `${context} ${row} ${name} radio is on the expected side of its visible label`);
    }
    for (const copy of sample.copy ?? []) {
      const text = textBox(state, copy);
      assert.ok(text && text.x >= -1 && text.x + text.width <= viewportWidth + 1, `${context} ${row} renders ${copy}`);
    }
    assert.ok(state.group, `${context} ${row} radiogroup`);
    assert.equal(state.direction, direction, `${context} ${row} group direction`);
    assert.ok(state.group.x >= -1 && state.group.x + state.group.width <= viewportWidth + 1,
      `${context} ${row} group fits the pane`);
    assert.ok(Math.abs(state.group.x + state.group.width / 2 - viewportWidth / 2) <= 1,
      `${context} ${row} group stays centered in the comparison pane`);
    const maxWidth = row === 'choice-card' ? 384 : ['fieldset', 'invalid'].includes(row) ? 320 : null;
    if (maxWidth) {
      const expectedWidth = Math.min(maxWidth, viewportWidth - 16);
      assert.ok(Math.abs(state.group.width - expectedWidth) <= 1,
        `${context} ${row} group width ${state.group.width}, expected ${expectedWidth} at ${viewportWidth}px`);
    }
  }

  async function changeLanguage(language, value) {
    const previousOrigin = reference ? null : await read('performance.timeOrigin');
    const name = languageNames[language];
    if (gpu) {
      const picker = () => canvas(`(() => {
        const part=JSON.parse(m.debug_example_controls()).find(item=>item.example==='rtl'&&item.id==='language-selector');
        if(!part) return null;
        const origin=document.querySelector('canvas').getBoundingClientRect();
        const rect=item=>({...item,x:item.x+origin.x,y:item.y+origin.y});
        return {...rect(part),rows:part.rows?.map(rect)};
      })()`);
      await click(await until(picker, part => part?.width > 0, 'language picker'));
      const menu = await until(picker, part => part?.open && part.rows.some(option => option.label === name), `${name} option`);
      await click(menu.rows.find(option => option.label === name));
    } else if (reference) {
      await click(await read('document.querySelector(\'[data-name="language-selector"]\').getBoundingClientRect().toJSON()'));
      const option = () => read(`(() => {
        const node=[...document.querySelectorAll('[role=option]')].find(item=>item.innerText.trim()===${JSON.stringify(name)});
        const rect=node?.getBoundingClientRect();
        return rect&&node.contains(document.elementFromPoint(rect.x+rect.width/2,rect.y+rect.height/2))?rect.toJSON():null;
      })()`);
      await click(await until(option, rect => rect?.width > 0, `${name} option`));
    } else {
      await read("document.querySelector('#language-selector select').focus()");
      await key(name[0].toLowerCase());
    }
    if (!reference) {
      await waitForPaneReload(cdp, previousOrigin, language);
      // A replacement document can finish mounting before the translated
      // labels have their final widths. The next click targets a 16 px indicator.
      if (!gpu) await read('document.fonts.ready.then(() => true)');
      await settleLayout();
    }
    const result = await until(() => snapshot('rtl'), state => state?.radios?.[0]?.name === labels[language][0],
      `live switch to ${name}`);
    verifyLayout('rtl', result, {...examples.rtl, names: labels[language], copy: descriptions[language]}, value, language);
  }

  await resize(width);
  assert.equal(await read('document.documentElement.classList.contains("dark") || document.body.classList.contains("dark")'),
    theme === 'dark', `${context} theme`);
  assert.deepEqual([...rows.keys()], Object.keys(examples), 'pinned Radio Group row order');
  for (const [row, sample] of Object.entries(examples)) {
    verifyLayout(row, await get(row), sample, sample.selected, row === 'rtl' ? 'ar' : null);
  }

  await key('Tab');
  await selected('demo', 'comfortable', true);
  await key('ArrowDown');
  await selected('demo', 'compact', true);
  await key('ArrowRight');
  await selected('demo', 'default', true);
  await key('ArrowUp');
  await selected('demo', 'compact', true);
  for (const ignored of ['Home', 'End', 'Enter']) {
    await key(ignored);
    await settleLayout();
    await selected('demo', 'compact', true);
  }
  await key(' ');
  await selected('demo', 'compact', true);
  await key('Tab');
  await selected('description', 'comfortable', true);
  await click(textBox(await get('description'), 'Default'));
  await selected('description', 'default', true);

  await key('Tab');
  await selected('choice-card', 'plus', true);
  const cards = await get('choice-card');
  const body = textBox(cards, 'For growing businesses.');
  assert.ok(body && body.x + body.width < control(cards, 'pro').indicator.x, `${context} card body is separate from the circle`);
  await click(body);
  await selected('choice-card', 'pro', true);
  await key('ArrowDown');
  await selected('choice-card', 'enterprise', true);

  await key('Tab');
  await selected('fieldset', 'monthly', true);
  await click(textBox(await get('fieldset'), 'Yearly ($99.99/year)'));
  await selected('fieldset', 'yearly', true);
  await key('Tab');
  await selected('disabled', 'option2', true);
  await key('Tab', 8);
  await selected('fieldset', 'yearly', true);
  await key('Tab');
  await selected('disabled', 'option2', true);
  await key('ArrowUp');
  await selected('disabled', 'option3', true);
  const disabled = await get('disabled');
  for (const target of [control(disabled, 'option1').indicator, textBox(disabled, 'Disabled')]) {
    await click(target);
    await settleLayout();
    await selected('disabled', 'option3', host !== 'reference');
  }
  // The disabled native reference input can leave focus on the document.
  if (host === 'reference') await click(control(await get('disabled'), 'option3').indicator);
  await key('ArrowDown');
  await selected('disabled', 'option2', true);

  await key('Tab');
  await selected('invalid', 'email', true);
  await click(textBox(await get('invalid'), 'SMS only'));
  await selected('invalid', 'sms', true);
  await key('ArrowDown');
  verifyLayout('invalid', await selected('invalid', 'both', true), examples.invalid, 'both');

  await key('Tab');
  await key('Tab');
  await selected('rtl', 'comfortable', true);
  await key('ArrowRight');
  await selected('rtl', 'default', true);
  await key('ArrowLeft');
  await selected('rtl', 'comfortable', true);
  await key('ArrowDown');
  await selected('rtl', 'compact', true);

  const otherWidth = width === 320 ? 840 : 320;
  await resize(otherWidth);
  verifyLayout('choice-card', await selected('choice-card', 'enterprise'), examples['choice-card'], 'enterprise');
  verifyLayout('rtl', await selected('rtl', 'compact'), examples.rtl, 'compact', 'ar');
  await resize(width);

  await changeLanguage('he', 'compact');
  await click(control(await get('rtl'), 'compact').indicator);
  await key('ArrowLeft');
  await selected('rtl', 'default', true);
  await changeLanguage('en', 'default');
  await click(control(await get('rtl'), 'default').indicator);
  await key('ArrowRight');
  await selected('rtl', 'comfortable', true);
  await changeLanguage('ar', 'comfortable');
}

try {
  const requested = process.argv.slice(2);
  for (const host of requested) assert.ok(host in hosts, `Unknown Radio Group host ${host}`);
  for (const [host, path] of Object.entries(hosts)) {
    if (requested.length && !requested.includes(host)) continue;
    for (const [width, theme] of [[840, 'light'], [320, 'dark']]) {
      const params = new URLSearchParams({component: 'radio-group', theme});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, width, theme));
    }
    console.log('Verified Radio Group', host);
  }
} finally {
  closeServer();
}
