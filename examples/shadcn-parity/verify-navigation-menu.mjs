// Drive both documented Navigation Menu examples with trusted Chrome input.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const component = 'navigation-menu';
const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = new Map();
let contentHeight = 0;
for (const {id, height} of JSON.parse(readFileSync(new URL('./viewer-navigation-menu-rows.json', import.meta.url)))) {
  rows.set(id, {top: contentHeight, bottom: contentHeight + height});
  contentHeight += height;
}
const height = contentHeight + 180;
const copy = {
  en: {
    triggers: ['Getting started', 'Components', 'With Icon', 'Docs'],
    intro: ['Introduction', 'Installation', 'Typography'],
    components: ['Alert Dialog', 'Hover Card', 'Progress', 'Scroll-area', 'Tabs', 'Tooltip'],
    icons: ['Backlog', 'To Do', 'Done'],
  },
  ar: {
    triggers: ['البدء', 'المكونات', 'مع أيقونة', 'الوثائق'],
    intro: ['مقدمة', 'التثبيت', 'الطباعة'],
    components: ['حوار التنبيه', 'بطاقة التحويم', 'التقدم', 'منطقة التمرير', 'التبويبات', 'تلميح'],
    icons: ['قائمة الانتظار', 'المهام', 'منجز'],
  },
  he: {
    triggers: ['התחלה', 'רכיבים', 'עם אייקון', 'תיעוד'],
    intro: ['הקדמה', 'התקנה', 'טיפוגרפיה'],
    components: ['דיאלוג התראה', 'כרטיס ריחוף', 'התקדמות', 'אזור גלילה', 'כרטיסיות', 'טולטיפ'],
    icons: ['רשימת המתנה', 'לעשות', 'הושלם'],
  },
};
const targets = {
  intro: ['/docs', '/docs/installation', '/docs/primitives/typography'],
  components: ['alert-dialog', 'hover-card', 'progress', 'scroll-area', 'tabs', 'tooltip']
    .map(name => '/docs/primitives/' + name),
  icons: ['#', '#', '#'],
};
const languages = {he: 'Hebrew (עברית)', en: 'English'};
const keys = {Tab: 9, Enter: 13, Escape: 27, ' ': 32, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40};
const normalize = value => String(value ?? '').replace(/\s+/gu, ' ').trim();
const matches = (entry, name) => entry?.name === name || entry?.name.startsWith(name + ' ');

async function verify(cdp, host, width) {
  const gpu = host === 'gpu';
  const reference = host === 'reference';
  const context = `${host} ${width}px`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const canvas = expression => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>${expression})`);

  async function until(readState, predicate, message) {
    const expires = Date.now() + 2600;
    let result;
    let error;
    do {
      try {
        result = await readState();
        error = undefined;
      } catch (reason) {
        result = undefined;
        error = reason;
      }
      if (predicate(result)) return result;
      await delay(35);
    } while (Date.now() < expires);
    assert.fail(`${context} ${message}: ${error ?? JSON.stringify(result)}`);
  }

  async function state() {
    if (gpu) {
      const {scene, origin} = await canvas(`({
        scene: JSON.parse(m.debug_anchored_overlays()),
        origin: document.querySelector('canvas').getBoundingClientRect().toJSON(),
      })`);
      const entries = scene.controls.filter(item => item.slot?.startsWith('navigation-menu-')).map(item => ({
        ...item, name: normalize(item.name), row: item.example,
        x: item.x + origin.x - item.width / 2, y: item.y + origin.y - item.height / 2,
      }));
      return {
        panels: scene.layers.map(layer => ({...layer, x: layer.x + origin.x, y: layer.y + origin.y})),
        items: entries.filter(item => item.layer !== null),
        top: entries.filter(item => item.layer === null),
      };
    }
    return read(`(() => {
      const content = '[data-slot="navigation-menu-content"]';
      const links = '[data-slot="navigation-menu-link"]';
      const triggers = '[data-slot="navigation-menu-trigger"]';
      const shown = el => {
        const {width,height} = el.getBoundingClientRect();
        return width > 0 && height > 0 && !el.closest('[hidden],[data-ending-style]') &&
          getComputedStyle(el).visibility !== 'hidden';
      };
      function describe(el) {
        return {
          ...el.getBoundingClientRect().toJSON(),
          name: (el.getAttribute('aria-label') || el.innerText || '').replace(/\\s+/gu, ' ').trim(),
          slot: el.getAttribute('data-slot'),
          row: el.closest('[data-example]')?.getAttribute('data-example') ??
            [...(el.closest('.sample-row')?.classList ?? [])].find(token=>token.startsWith('sample-id-'))?.slice(10),
          direction: getComputedStyle(el).direction,
          href: el.getAttribute('href'),
          icon: Boolean(el.querySelector('svg')),
          indicators: [...el.querySelectorAll('[data-slot="navigation-menu-indicator"]')].filter(shown).length,
          expanded: el.getAttribute('aria-expanded') === 'true',
          focused: document.activeElement === el,
          tag: el.localName,
          role: el.getAttribute('role'),
        };
      }
      const panels = Array.from(document.querySelectorAll(content)).filter(shown);
      const active = Array.from(document.querySelectorAll(triggers + '[aria-expanded="true"]'));
      return {
        moving: panels.some(el => el.closest('[data-starting-style]') ||
          el.getAnimations().some(animation => animation.playState === 'running')),
        panels: panels.map(describe),
        labelledPanel: panels.length === 1 && active.some(trigger =>
          document.getElementById(trigger.getAttribute('aria-controls'))?.contains(panels[0])),
        items: panels.flatMap(el => Array.from(el.querySelectorAll(links)).filter(shown).map(describe)),
        top: Array.from(document.querySelectorAll(triggers + ',' + links))
          .filter(el => !el.closest(content) && shown(el)).map(describe),
      };
    })()`);
  }

  const wait = (predicate, message) => until(state, snapshot => snapshot && predicate(snapshot), message);
  const top = (snapshot, row) => snapshot.top.filter(item => item.row ? item.row === row :
    item.y >= rows.get(row).top && item.y < rows.get(row).bottom);
  const entry = async (row, name) => top(await wait(snapshot => top(snapshot, row).some(item => matches(item, name)), name), row)
    .find(item => matches(item, name));
  const focused = (row, name) => wait(snapshot => top(snapshot, row).some(item => matches(item, name) && item.focused), `focus on ${name}`);
  const closed = () => wait(snapshot => snapshot.panels.length === 0 && snapshot.top.every(item => !item.expanded), 'navigation panels closed');

  async function key(key, modifiers = 0) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode: keys[key], modifiers,
        text: type === 'keyDown' ? ({Enter: '\r', ' ': ' '})[key] : undefined,
      });
    }
  }

  function center(rect) {
    assert.ok(rect?.width > 0 && rect.height > 0, `${context} interactive target`);
    return {x: rect.x + rect.width / 2, y: rect.y + rect.height / 2};
  }

  const move = point => cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
  async function click(point) {
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
    }
  }
  async function tap(point) {
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [point]});
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
  }

  async function resize(newWidth) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width: newWidth, height, deviceScaleFactor: 1, mobile: false});
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
  }

  async function assertBar(row, language, available = width) {
    const {triggers} = copy[language];
    const expected = available >= 768 ? triggers : triggers.filter((_, index) => index !== 1);
    const entries = top(await wait(snapshot => {
      const controls = top(snapshot, row);
      return controls.length === expected.length && expected.every(name => controls.some(control => matches(control, name)));
    }, `${row} ${language} bar at ${available}px`), row);
    const physical = [...entries].sort((a, b) => a.x - b.x).map(item => item.name);
    assert.deepEqual(physical, language === 'en' ? expected : [...expected].reverse(), `${context} ${row} inline order`);
    for (const item of entries) {
      assert.ok(item.x >= -1 && item.x + item.width <= available + 1, `${context} ${item.name} fits at ${available}px`);
      if (!gpu) {
        if (!reference && !item.href) {
          assert.equal(item.indicators, 1, `${context} ${item.name} shows only one disclosure icon`);
        }
        assert.ok(item.href ? item.tag === 'a' : item.tag === 'button' || item.role === 'button',
          `${context} ${item.name} exposes its navigation semantics`);
      }
    }
    assert.equal(entries.find(item => matches(item, triggers[3])).href, '/docs', `${context} Docs link`);
  }

  async function panel(category, language, row) {
    const labels = copy[language][category];
    const trigger = copy[language].triggers[{intro: 0, components: 1, icons: 2}[category]];
    const snapshot = await wait(snapshot => !snapshot.moving && snapshot.panels.length === 1 &&
      top(snapshot, row).some(item => matches(item, trigger) && item.expanded) &&
      labels.every(name => snapshot.items.some(item => matches(item, name))), `${row} ${trigger} open`);
    const [bounds] = snapshot.panels;
    const items = labels.map(name => snapshot.items.find(item => matches(item, name)));
    assert.equal(snapshot.items.length, labels.length, `${context} all ${trigger} links`);
    assert.deepEqual(items.map(item => item.href), targets[category], `${context} ${trigger} destinations`);
    assert.ok(bounds.width > 0 && bounds.height > 0 && bounds.x >= -1 && bounds.y >= -1 &&
      bounds.x + bounds.width <= width + 1 && bounds.y + bounds.height <= height + 1,
      `${context} ${trigger} popup fits: ${JSON.stringify(bounds)}`);
    for (const item of items) {
      const {x, y} = center(item);
      assert.ok(x > bounds.x && x < bounds.x + bounds.width && y > bounds.y && y < bounds.y + bounds.height,
        `${context} ${item.name} remains reachable in the popup`);
    }
    if (bounds.direction) assert.equal(bounds.direction, language === 'en' ? 'ltr' : 'rtl', `${context} ${trigger} popup direction`);
    if (!gpu) {
      assert.ok(snapshot.labelledPanel, `${context} expanded ${trigger} controls the visible panel`);
      assert.ok(items.every(item => item.tag === 'a'), `${context} real anchors`);
    }
    if (category === 'icons' && items.every(item => item.icon !== undefined)) {
      assert.ok(items.every(item => item.icon), `${context} each status link has an icon`);
    }
    if (category === 'components') {
      assert.ok(Math.abs(items[0].y - items[1].y) < 1 && Math.abs(items[0].x - items[1].x) > 10,
        `${context} two-column components grid`);
      assert.equal(items[0].x > items[1].x, language !== 'en', `${context} grid mirrors in RTL`);
    }
    return {bounds, items};
  }

  async function languagePicker() {
    if (gpu) {
      const {picker, origin, focus} = await canvas(`({
        picker: JSON.parse(m.debug_example_controls()).find(item=>item.id==='language-selector'),
        origin: document.querySelector('canvas').getBoundingClientRect().toJSON(),
        focus: Array.from(m.debug_focused_control_center()),
      })`);
      const rect = r => ({...r, x: r.x + origin.x, y: r.y + origin.y});
      return picker && {...rect(picker), rows: picker.rows?.map(rect),
        focused: Math.abs(focus[0] - picker.x - picker.width / 2) <= 1 &&
          Math.abs(focus[1] - picker.y - picker.height / 2) <= 1};
    }
    const selector = reference ? '[data-name="language-selector"]' : '#language-selector select';
    return read(`(() => {
      const picker = document.querySelector(${JSON.stringify(selector)});
      return picker && {...picker.getBoundingClientRect().toJSON(), focused: picker === document.activeElement};
    })()`);
  }

  async function switchLanguage(language) {
    const name = languages[language];
    const picker = await until(languagePicker, item => item?.width > 0, 'language picker');
    if (gpu) {
      await click(center(picker));
      const opened = await until(languagePicker, item => item?.rows?.some(row => row.label === name), name);
      await click(center(opened.rows.find(row => row.label === name)));
    } else if (reference) {
      await click(center(picker));
      const option = await until(() => read(`new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>{
        const node=Array.from(document.querySelectorAll('[role="option"]'))
          .find(node=>node.textContent.trim()===${JSON.stringify(name)});
        const rect=node?.getBoundingClientRect();
        done(rect && node.contains(document.elementFromPoint(rect.x+rect.width/2, rect.y+rect.height/2)) ? rect.toJSON() : null);
      })))`),
      bounds => bounds?.width > 0, name);
      await move(center(option));
      await click(center(option));
    } else {
      await read('document.querySelector("#language-selector select").focus()');
      const letter = name[0].toLowerCase();
      for (const type of ['keyDown', 'keyUp']) {
        await cdp.send('Input.dispatchKeyEvent', {type, key: letter, code: 'Key' + name[0],
          windowsVirtualKeyCode: name.charCodeAt(0), text: type === 'keyDown' ? letter : undefined});
      }
    }
    await assertBar('rtl', language);
  }

  const outside = {x: 4, y: 4};
  const hover = async (row, name) => move(center(await entry(row, name)));
  const press = async (row, name) => click(center(await entry(row, name)));
  const focusedLink = name => wait(snapshot => snapshot.items.some(item => matches(item, name) && item.focused), `focus on link ${name}`);
  async function activateHash() {
    await until(() => read('location.href'), url => url?.endsWith('#'), 'activation follows the pinned fragment link');
    await read('history.replaceState(null, "", location.pathname + location.search)');
  }

  async function tabOrder() {
    const [first, components, icons, docs] = copy.en.triggers;
    const tail = width >= 768 ? [components, icons, docs] : [icons, docs];
    const tabToLanguage = async () => {
      await key('Tab');
      await until(languagePicker, picker => picker?.focused, 'Tab leaves the nav and focuses Language');
      await closed();
    };

    await press('demo', first);
    await panel('intro', 'en', 'demo');
    await key('Escape');
    await closed();
    await focused('demo', first);
    for (const name of tail) {
      await key('Tab');
      await focused('demo', name);
    }
    await tabToLanguage();
    for (const name of [first, ...tail].reverse()) {
      await key('Tab', 8);
      await focused('demo', name);
    }

    await key('ArrowDown');
    await panel('intro', 'en', 'demo');
    await focusedLink(copy.en.intro[0]);
    for (const name of copy.en.intro.slice(1)) {
      await key('Tab');
      await focusedLink(name);
    }
    for (const name of tail) {
      await key('Tab');
      await focused('demo', name);
    }
    await panel('intro', 'en', 'demo');
    await tabToLanguage();
  }

  await resize(width);
  await assertBar('demo', 'en');
  await assertBar('rtl', 'ar');
  if (width > 768) {
    await resize(767);
    await assertBar('demo', 'en', 767);
    await assertBar('rtl', 'ar', 767);
    await resize(768);
    await assertBar('demo', 'en', 768);
    await assertBar('rtl', 'ar', 768);
    await resize(width);
  }

  const [intro, components, icons] = copy.en.triggers;
  await key('Tab');
  await focused('demo', intro);
  await delay(200);
  assert.ok(!(await state()).panels.length, `${context} keyboard-only focus does not open a panel`);
  await key('ArrowRight');
  await focused('demo', width >= 768 ? components : icons);
  await closed();
  await key('ArrowLeft');
  await focused('demo', intro);
  await key('ArrowDown');
  await panel('intro', 'en', 'demo');
  await focusedLink(copy.en.intro[0]);
  await key('ArrowDown');
  await focusedLink(copy.en.intro[1]);
  await key('Escape');
  await closed();
  await focused('demo', intro);
  await key('ArrowRight');
  if (width >= 768) await key('ArrowRight');
  await focused('demo', icons);
  await key('ArrowDown');
  await panel('icons', 'en', 'demo');
  await focusedLink(copy.en.icons[0]);
  await key('Enter');
  await activateHash();
  if ((await state()).panels.length) await key('Escape');
  await closed();

  await move(outside);
  await press('demo', intro);
  await panel('intro', 'en', 'demo');
  await press('demo', intro);
  await closed();
  await move(outside);
  await hover('demo', intro);
  await panel('intro', 'en', 'demo');
  if (width >= 768) {
    await hover('demo', components);
    await panel('components', 'en', 'demo');
  }
  await hover('demo', icons);
  const withIcons = await panel('icons', 'en', 'demo');
  await move(center(withIcons.items[1]));
  await delay(240);
  await panel('icons', 'en', 'demo');
  await move(outside);
  await closed();

  if (width === 320) {
    await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 1});
    await tap(center(await entry('demo', icons)));
    const opened = await panel('icons', 'en', 'demo');
    await tap(center(opened.items[2]));
    await activateHash();
    await tap(outside);
    await closed();
    await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: false});
  }

  const [arabicIntro, arabicComponents, arabicIcons] = copy.ar.triggers;
  await press('rtl', arabicIntro);
  await panel('intro', 'ar', 'rtl');
  await key('Escape');
  await closed();
  await focused('rtl', arabicIntro);
  await key('ArrowLeft');
  await focused('rtl', width >= 768 ? arabicComponents : arabicIcons);
  await key('ArrowDown');
  await panel(width >= 768 ? 'components' : 'icons', 'ar', 'rtl');
  await key('Escape');
  await closed();

  await switchLanguage('he');
  await press('rtl', copy.he.triggers[0]);
  await panel('intro', 'he', 'rtl');
  await click(outside);
  await closed();
  await switchLanguage('en');
  await press('rtl', icons);
  await panel('icons', 'en', 'rtl');
  await click(outside);
  await closed();
  await tabOrder();
  await press('rtl', copy.en.triggers[3]);
  await until(() => read('location.pathname'), path => path === '/docs', 'direct Docs anchor follows its destination');
}

try {
  const selected = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (selected.length && !selected.includes(host)) continue;
    for (const [width, theme] of [[840, 'light'], [320, 'dark']]) {
      const params = new URLSearchParams({component, theme});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, width));
    }
    console.log('Verified Navigation Menu', host);
  }
} finally {
  closeServer();
}
