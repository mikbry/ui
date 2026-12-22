// Exercise the documented Popovers with trusted Chrome input and measured bounds.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = new Map();
let contentHeight = 0;
for (const {id, height} of JSON.parse(readFileSync(new URL('./viewer-popover-rows.json', import.meta.url)))) {
  rows.set(id, {top: contentHeight, bottom: contentHeight + height});
  contentHeight += height;
}
const height = contentHeight + 200;
const sides = ['left', 'top', 'bottom', 'right', 'inline-start', 'inline-end'];
const translations = {
  en: {heading: 'Dimensions', description: 'Set the dimensions for the layer.',
    triggers: ['Left', 'Top', 'Bottom', 'Right', 'Inline Start', 'Inline End']},
  ar: {heading: 'الأبعاد', description: 'تعيين الأبعاد للطبقة.',
    triggers: ['يسار', 'أعلى', 'أسفل', 'يمين', 'بداية السطر', 'نهاية السطر']},
  he: {heading: 'מימדים', description: 'הגדר את המימדים לשכבה.',
    triggers: ['שמאל', 'למעלה', 'למטה', 'ימין', 'תחילת השורה', 'סוף השורה']},
};
const languages = {en: 'English', he: 'Hebrew (עברית)'};
const fields = {
  demo: [['Width', '100%', 'width'], ['Max. width', '300px', 'max-width'],
    ['Height', '25px', 'height'], ['Max. height', 'none', 'max-height']],
  form: [['Width', '100%', 'width'], ['Height', '25px', 'height']],
};
const keys = {Tab: 9, Enter: 13, Escape: 27, ' ': 32, End: 35, Backspace: 8};
const normalize = text => String(text ?? '').replace(/\s+/gu, ' ').trim();
const center = rect => ({x: rect.x + rect.width / 2, y: rect.y + rect.height / 2});
const contains = (rect, point) => point.x >= rect.x && point.x <= rect.x + rect.width &&
  point.y >= rect.y && point.y <= rect.y + rect.height;
const physical = (side, language) => {
  if (side === 'inline-start') return language === 'en' ? 'left' : 'right';
  if (side === 'inline-end') return language === 'en' ? 'right' : 'left';
  return side;
};

async function verify(cdp, host, width, theme) {
  const gpu = host === 'gpu';
  const reference = host === 'reference';
  const context = `${host} ${width}px`;
  let viewportHeight = height;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const canvas = expression => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>${expression})`);

  async function until(probe, condition, message) {
    const expires = Date.now() + 2600;
    let result;
    let error;
    do {
      try {
        result = await probe();
        error = undefined;
      } catch (reason) {
        result = undefined;
        error = reason;
      }
      if (condition(result)) return result;
      await delay(35);
    } while (Date.now() < expires);
    assert.fail(`${context} ${message}: ${error ?? JSON.stringify(result)}`);
  }

  async function state() {
    if (gpu) {
      const {overlay, parts, elements, origin, focus} = await canvas(`({
        overlay: JSON.parse(m.debug_anchored_overlays()), parts: JSON.parse(m.debug_example_controls()),
        elements: JSON.parse(m.debug_example_elements()),
        origin: document.querySelector('canvas').getBoundingClientRect().toJSON(),
        focus: Array.from(m.debug_focused_control_center()),
      })`);
      const rect = part => ({...part, x: part.x + origin.x, y: part.y + origin.y});
      const focused = part => Math.abs(focus[0] - part.x - part.width / 2) <= 1 &&
        Math.abs(focus[1] - part.y - part.height / 2) <= 1;
      const triggers = overlay.controls.filter(item => item.slot === 'popover-trigger').map(item => ({
        ...item, row: item.example, name: normalize(item.name),
        x: item.x + origin.x - item.width / 2, y: item.y + origin.y - item.height / 2,
      }));
      const texts = elements.filter(el => el.kind === 'text');
      const panels = overlay.layers.map(panel => {
        const content = texts.filter(el => contains(panel, center(el)));
        const inputs = parts.filter(el => el.kind === 'input' && contains(panel, center(el))).map(el => {
          const value = elements.find(candidate => candidate.kind === 'input' && candidate.x === el.x && candidate.y === el.y)?.text;
          const label = content.find(candidate => Math.abs(center(candidate).y - center(el).y) <= 3 && candidate.x < el.x);
          return {...rect(el), name: normalize(el.label ?? label?.text), value, focused: el.focused ?? focused(el),
            caption: label && rect(label)};
        });
        return {...rect(panel), text: normalize(content.map(el => el.text).join(' ')), inputs, focused: focused(panel)};
      });
      return {triggers, panels, openLayers: overlay.openLayers};
    }
    return read(`(() => {
      const content = '[data-slot="popover-content"]';
      const shown = el => {
        const {width,height} = el.getBoundingClientRect();
        return width > 0 && height > 0 && !el.closest('[hidden],[data-ending-style]') &&
          getComputedStyle(el).visibility !== 'hidden';
      };
      const rect = el => el.getBoundingClientRect().toJSON();
      const clean = text => (text ?? '').replace(/\\s+/gu, ' ').trim();
      const row = el => el.closest('[data-example]')?.getAttribute('data-example') ??
        [...(el.closest('.sample-row')?.classList ?? [])].find(token=>token.startsWith('sample-id-'))?.slice(10);
      const triggers = Array.from(document.querySelectorAll('[data-slot="popover-trigger"]')).filter(shown).map(el => ({
        ...rect(el), row:row(el), name:clean(el.getAttribute('aria-label') || el.innerText),
        tag:el.localName, role:el.getAttribute('role'), focused:document.activeElement===el,
        expanded:el.getAttribute('aria-expanded')==='true', controls:el.getAttribute('aria-controls'),
      }));
      const panels = Array.from(document.querySelectorAll(content)).filter(shown).map(el => ({
        ...rect(el), text:clean(el.innerText), direction:getComputedStyle(el).direction,
        role:el.getAttribute('role') || el.localName, side:el.getAttribute('data-side'),
        title:clean(document.getElementById(el.getAttribute('aria-labelledby'))?.innerText),
        description:clean(document.getElementById(el.getAttribute('aria-describedby'))?.innerText),
        focused:document.activeElement===el,
        moving:Boolean(el.closest('[data-starting-style]')) || el.getAnimations().some(animation=>animation.playState==='running'),
        owner:triggers.find(trigger=>trigger.controls && document.getElementById(trigger.controls)?.contains(el))?.row,
        inputs:Array.from(el.querySelectorAll('input')).filter(shown).map(input=>({
          ...rect(input), id:input.id, value:input.value,
          name:clean(input.getAttribute('aria-label') || Array.from(input.labels).map(label=>label.innerText).join(' ')),
          focused:document.activeElement===input,
          caption:input.labels[0] && rect(input.labels[0]),
        })),
      }));
      return {triggers, panels, openLayers:panels.length};
    })()`);
  }

  const wait = (predicate, message) => until(state, snapshot => snapshot && predicate(snapshot), message);
  const rowOf = (item, row) => item.row ? item.row === row :
    item.y >= rows.get(row).top && item.y < rows.get(row).bottom;
  const findTrigger = (snapshot, row, name) => snapshot.triggers.find(item => rowOf(item, row) && item.name === name);
  const trigger = async (row, name) => findTrigger(await wait(snapshot => findTrigger(snapshot, row, name), `${row} ${name} trigger`), row, name);
  const focusTrigger = (row, name) => wait(snapshot => findTrigger(snapshot, row, name)?.focused, `${row} focus on ${name}`);
  const closed = () => wait(snapshot => snapshot.openLayers === 0 && snapshot.panels.length === 0 &&
    snapshot.triggers.every(item => !item.expanded), 'popover closed');
  const finishReferenceClose = () => reference ? until(
    () => read('!document.querySelector("[data-slot=popover-content]")'), gone => gone, 'reference popup unmounts',
  ) : undefined;

  async function key(key, modifiers = 0) {
    const character = key.length === 1;
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key === ' ' ? 'Space' : key, modifiers,
        windowsVirtualKeyCode: keys[key] ?? key.toUpperCase().charCodeAt(0),
        text: type === 'keyDown' ? (character ? key : key === 'Enter' ? '\r' : undefined) : undefined,
      });
    }
  }

  async function clickAt(point) {
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
    }
  }
  const click = rect => clickAt(center(rect));
  const outside = () => clickAt({x: 2, y: 2});

  async function resize(newHeight = height) {
    viewportHeight = newHeight;
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: newHeight, deviceScaleFactor: 1, mobile: false});
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
  }

  async function opened(row, name, contents) {
    const snapshot = await wait(snapshot => snapshot.openLayers === 1 && snapshot.panels.length === 1 &&
      findTrigger(snapshot, row, name)?.expanded && !snapshot.panels[0].moving &&
      contents.every(text => snapshot.panels[0].text.includes(text)), `${row} opens ${name}`);
    const panel = snapshot.panels[0];
    // The pinned 320px Preview keeps its fixed width and clips 5px at the right edge.
    const previewInset = reference && row === 'demo' && width === 320 ? 5 : 0;
    assert.ok(panel.width > 0 && panel.height > 0 && panel.x >= -1 && panel.y >= -1 &&
      panel.x + panel.width <= width + previewInset + 1 && panel.y + panel.height <= viewportHeight + 1,
      `${context} ${row} ${name} keeps the panel within the viewport (${JSON.stringify(panel)})`);
    assert.ok(panel.inputs.every(input => input.x >= 0 && input.x + input.width <= width + 1),
      `${context} ${row} keeps its editors inside the viewport`);
    const [targetWidth, targetHeight] = {
      demo: [320, 230], basic: [288, 62], form: [256, 152], alignments: [160, 40], rtl: [288, 62],
    }[row];
    const expectedWidth = reference ? targetWidth : Math.min(targetWidth, width - 10);
    // Generic canvas text currently adds up to 4px of line height.
    assert.ok(Math.abs(panel.width - expectedWidth) <= 1 && Math.abs(panel.height - targetHeight) <= (gpu ? 5 : 1),
      `${context} ${row} measured ${panel.width} × ${panel.height}`);
    for (const [index, editor] of panel.inputs.entries()) {
      assert.ok(Math.abs(editor.height - 32) <= 1 && Math.abs(editor.x - panel.inputs[0].x) <= 1,
        `${context} ${row} aligns its editors`);
      const step = row === 'demo' ? 40 : 48;
      assert.ok(Math.abs(editor.y - panel.inputs[0].y - step * index) <= 1, `${context} ${row} editor spacing`);
    }
    if (!gpu) {
      if (!reference && row !== 'alignments') {
        assert.deepEqual([panel.title, panel.description], contents, `${context} ${row} names and describes its panel`);
      }
      assert.equal(panel.role, 'dialog', `${context} ${row} exposes a dialog`);
      assert.equal(panel.owner, row, `${context} ${row} trigger controls its open panel`);
    }
    return {panel, anchor: findTrigger(snapshot, row, name)};
  }

  const input = (snapshot, name) => snapshot.panels[0]?.inputs.find(item => item.name === name);
  const focusInput = name => wait(snapshot => input(snapshot, name)?.focused, `focus on ${name}`);
  const inputValue = (name, value) => wait(snapshot => input(snapshot, name)?.value === value, `${name} edits to ${value}`);
  const content = language => [translations[language].heading, translations[language].description];
  const editorDefaults = (panel, row) => assert.deepEqual(panel.inputs.map(item => [item.name, item.value, item.id]),
    fields[row].map(([label, value, id]) => [label, value, `popover-${row}-${id}`]),
    `${context} ${row} has its authored labels, editor defaults and unique IDs`);

  function sideOf(panel, anchor) {
    if (panel.y + panel.height <= anchor.y + 1) return 'top';
    if (panel.y >= anchor.y + anchor.height - 1) return 'bottom';
    if (panel.x + panel.width <= anchor.x + 1) return 'left';
    if (panel.x >= anchor.x + anchor.width - 1) return 'right';
    return null;
  }

  function assertSide(panel, anchor, side, label) {
    assert.equal(sideOf(panel, anchor), side, `${context} ${label} opens on ${side}`);
    const gap = {
      left: anchor.x - panel.x - panel.width, right: panel.x - anchor.x - anchor.width,
      top: anchor.y - panel.y - panel.height, bottom: panel.y - anchor.y - anchor.height,
    }[side];
    assert.ok(Math.abs(gap - 4) <= 1.5, `${context} ${label} has the pinned 4px gap (measured ${gap})`);
  }

  function assertAlignment(panel, anchor, alignment, label) {
    assertSide(panel, anchor, 'bottom', label);
    const desired = alignment === 'start' ? anchor.x : alignment === 'end' ? anchor.x + anchor.width - panel.width
      : center(anchor).x - panel.width / 2;
    const clamped = Math.max(0, Math.min(desired, width - panel.width));
    const nearEdge = clamped <= 1 || clamped + panel.width >= width - 1;
    assert.ok(Math.abs(panel.x - clamped) <= (nearEdge ? 12 : 2),
      `${context} ${label} ${alignment} alignment (${JSON.stringify({panel, anchor, desired})})`);
  }

  async function pickLanguage(language) {
    const previousOrigin = reference ? null : await read('performance.timeOrigin');
    const name = languages[language];
    if (gpu) {
      const picker = () => canvas(`(() => {
        const item=JSON.parse(m.debug_example_controls()).find(item=>item.id==='language-selector');
        if (!item) return null;
        const origin=document.querySelector('canvas').getBoundingClientRect();
        const rect=r=>({...r,x:r.x+origin.x,y:r.y+origin.y});
        return {...rect(item),rows:item.rows?.map(rect)};
      })()`);
      await click(await until(picker, item => item?.width > 0, 'language picker'));
      const open = await until(picker, item => item?.rows?.some(row => row.label === name), `language option ${name}`);
      await click(open.rows.find(row => row.label === name));
    } else if (reference) {
      const picker = await read('document.querySelector("[data-name=language-selector]")?.getBoundingClientRect().toJSON()');
      assert.ok(picker?.width > 0, `${context} language picker`);
      await click(picker);
      const option = await until(() => read(`new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>{
        const node=Array.from(document.querySelectorAll('[role="option"]'))
          .find(node=>node.textContent.trim()===${JSON.stringify(name)});
        const rect=node?.getBoundingClientRect();
        done(rect && node.contains(document.elementFromPoint(rect.x+rect.width/2, rect.y+rect.height/2)) ? rect.toJSON() : null);
      })))`), rect => rect?.width > 0, `language option ${name}`);
      await click(option);
    } else {
      await read('document.querySelector("select#language-selector, #language-selector select").focus()');
      await key(name[0].toLowerCase());
    }
    if (!reference) await waitForPaneReload(cdp, previousOrigin, language);
    await trigger('rtl', translations[language].triggers[0]);
    await closed();
  }

  async function checkSides(language, requested = sides) {
    const copy = translations[language];
    for (const names of [copy.triggers.slice(0, 4), copy.triggers.slice(4)]) {
      const buttons = await Promise.all(names.map(name => trigger('rtl', name)));
      assert.deepEqual(buttons.sort((a, b) => a.x - b.x).map(item => item.name),
        language === 'en' ? names : [...names].reverse(), `${context} ${language} physical trigger order`);
    }
    for (const side of requested) {
      const name = copy.triggers[sides.indexOf(side)];
      const target = await trigger('rtl', name);
      await click(target);
      const {panel, anchor} = await opened('rtl', name, content(language));
      if (panel.direction) assert.equal(panel.direction, language === 'en' ? 'ltr' : 'rtl', `${context} ${language} direction`);
      const desired = physical(side, language);
      const narrowHorizontal = width === 320 && (desired === 'left' || desired === 'right');
      assertSide(panel, anchor, narrowHorizontal ? 'bottom' : desired, `${language} ${name}`);
      await outside();
      await closed();
    }
  }

  await resize();
  assert.equal(await read('document.documentElement.classList.contains("dark") || document.body.classList.contains("dark")'),
    theme === 'dark', `${context} ${theme} theme is active`);
  for (const [row, names] of [['demo', ['Open popover']], ['basic', ['Open Popover']], ['form', ['Open Popover']],
    ['alignments', ['Start', 'Center', 'End']], ['rtl', translations.ar.triggers]]) {
    for (const name of names) {
      const item = await trigger(row, name);
      assert.ok(item.x >= -1 && item.width > 0 && item.x + item.width <= width + 1, `${context} ${row} ${name} trigger fits`);
      if (!gpu) assert.ok(item.tag === 'button' || item.role === 'button', `${context} ${row} ${name} trigger role`);
    }
  }
  await closed();

  const demo = 'Open popover';
  await key('Tab');
  await focusTrigger('demo', demo);
  await key('Enter');
  const preview = await opened('demo', demo, content('en'));
  assertAlignment(preview.panel, preview.anchor, 'center', 'Preview');
  editorDefaults(preview.panel, 'demo');
  await focusInput('Width');
  await key('Tab', 8);
  await focusTrigger('demo', demo);
  await key('Tab');
  await focusInput('Width');
  await key('End');
  await key('Backspace');
  await key('p');
  await key('x');
  await inputValue('Width', '100px');
  for (const [name] of fields.demo.slice(1)) {
    await key('Tab');
    await focusInput(name);
  }
  await key('Tab', 8);
  await focusInput('Height');
  await key('Escape');
  await closed();
  await focusTrigger('demo', demo);
  await finishReferenceClose();
  await key('Enter');
  editorDefaults((await opened('demo', demo, content('en'))).panel, 'demo');
  await focusInput('Width');
  for (const [name] of fields.demo.slice(1)) {
    await key('Tab');
    await focusInput(name);
  }
  await key('Tab');
  await closed();

  const short = 'Open Popover';
  await focusTrigger('basic', short);
  await key(' ');
  const basic = await opened('basic', short, content('en'));
  assertAlignment(basic.panel, basic.anchor, 'start', 'Basic');
  await wait(snapshot => snapshot.panels[0]?.focused, 'Basic puts focus on the dialog itself');
  await key('Escape');
  await closed();
  await focusTrigger('basic', short);
  await finishReferenceClose();
  await click(await trigger('basic', short));
  await opened('basic', short, content('en'));
  await click(await trigger('basic', short));
  await closed();

  for (const alignment of ['Start', 'Center', 'End']) {
    await click(await trigger('alignments', alignment));
    const {panel, anchor} = await opened('alignments', alignment, [`Aligned to ${alignment.toLowerCase()}`]);
    assertAlignment(panel, anchor, alignment.toLowerCase(), alignment);
    await outside();
    await closed();
  }

  await click(await trigger('form', short));
  const form = await opened('form', short, content('en'));
  assertAlignment(form.panel, form.anchor, 'start', 'Form');
  editorDefaults(form.panel, 'form');
  await focusInput('Width');
  const field = form.panel.inputs.find(item => item.name === 'Height');
  assert.ok(field.width > 0 && contains(form.panel, center(field)), `${context} Form Height input is reachable`);
  await click(field);
  await focusInput('Height');
  for (const name of ['Width', 'Height']) {
    const caption = form.panel.inputs.find(item => item.name === name).caption;
    assert.ok(caption?.width > 0 && contains(form.panel, center(caption)), `${context} Form ${name} label is reachable`);
    await click(caption);
    await focusInput(name);
  }
  await key('End');
  await key('z');
  await inputValue('Height', '25pxz');
  await outside();
  await closed();
  await finishReferenceClose();

  if (width === 320) await resize(440);
  await click(await trigger('form', short));
  const reopened = await opened('form', short, content('en'));
  editorDefaults(reopened.panel, 'form');
  if (width === 320) assertSide(reopened.panel, reopened.anchor, 'top', 'Form in a short viewport');
  await outside();
  await closed();
  if (width === 320) await resize();

  await checkSides('ar');
  await pickLanguage('he');
  await checkSides('he', ['inline-start', 'inline-end']);
  await pickLanguage('en');
  await checkSides('en', ['inline-start', 'inline-end']);
}

try {
  const selected = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (selected.length && !selected.includes(host)) continue;
    for (const [width, theme] of [[840, 'light'], [320, 'dark']]) {
      const params = new URLSearchParams({component: 'popover', theme});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, width, theme));
    }
    console.log('Verified Popover', host);
  }
} finally {
  closeServer();
}
