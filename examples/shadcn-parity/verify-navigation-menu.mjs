// Drive both documented Navigation Menu examples with trusted Chrome input.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';
import {changeLanguage, languagePicker} from './language-picker.mjs';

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
const keys = {Tab: 9, Home: 36, End: 35, Enter: 13, Escape: 27, ' ': 32, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40};
const normalize = value => String(value ?? '').replace(/\s+/gu, ' ').trim();
const matches = (entry, name) => entry?.name === name || entry?.name.startsWith(name + ' ');

async function verify(cdp, host, width, scenario = 'menu') {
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
        openLayers: scene.openLayers,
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

  async function key(key, modifiers = 0, onHold) {
    const sequence = onHold ? ['keyDown', 'keyDown', 'keyUp'] : ['keyDown', 'keyUp'];
    for (const [index, type] of sequence.entries()) {
      if (onHold && index === 1) await onHold();
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, autoRepeat: Boolean(onHold && index === 1), code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode: keys[key], modifiers,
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

  async function resize(newWidth, newHeight = height) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width: newWidth, height: newHeight, deviceScaleFactor: 1, mobile: false});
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

  async function switchLanguage(language) {
    await changeLanguage(cdp, language);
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
      await until(() => languagePicker(cdp), picker => picker?.focused, 'Tab leaves the nav and focuses Language');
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

  async function hoverFocusRetention() {
    const [first] = copy.en.triggers;
    await move(outside);
    await hover('demo', first);
    await panel('intro', 'en', 'demo');
    await key('Tab');
    await focusedLink(copy.en.intro[0]);
    await move(outside);
    await delay(240);
    const current = await state();
    assert.equal(current.openLayers, 1, `${context} a hover-open panel stays open while a link has keyboard focus`);
    assert.ok(current.items.some(item => item.name === copy.en.intro[0] && item.focused),
      `${context} leaving with the pointer preserves the focused Introduction link`);
    await key('Escape');
    await closed();
    await focused('demo', first);
  }

  async function exclusivePanels() {
    const [english] = copy.en.triggers;
    const [arabic] = copy.ar.triggers;
    await press('rtl', arabic);
    await panel('intro', 'ar', 'rtl');
    await key('Escape');
    await closed();
    await focused('rtl', arabic);
    await hover('demo', english);
    await panel('intro', 'en', 'demo');
    await focused('rtl', arabic);
    await key('ArrowDown');
    await wait(snapshot => snapshot.openLayers === 1 && snapshot.panels.length === 1 &&
      top(snapshot, 'rtl').some(item => item.name === arabic && item.expanded) &&
      top(snapshot, 'demo').every(item => !item.expanded), 'keyboard opening replaces the unrelated hover-open panel');
    await panel('intro', 'ar', 'rtl');
    await focusedLink(copy.ar.intro[0]);
    await move(outside);
    await key('Escape');
    await closed();
  }

  // A finger that leaves the panel at speed. Each event is sent at the time it
  // carries, whatever the page still has to do: a browser reads the speed from
  // those times, and takes more than 40 ms between two moves for a stop.
  async function flick(x, y, distance) {
    const start = Date.now() + 40;
    const sent = [];
    const at = async (after, type, touchPoints) => {
      while (Date.now() < start + after) await delay(1);
      sent.push(cdp.send('Input.dispatchTouchEvent', {type, touchPoints, timestamp: (start + after) / 1000}));
    };
    await at(0, 'touchStart', [{x, y}]);
    for (const [index, fraction] of [0.2, 0.45, 0.7, 1].entries()) {
      await at(16 * (index + 1), 'touchMove', [{x, y: y - distance * fraction}]);
    }
    await at(80, 'touchEnd', []);
    await Promise.all(sent);
  }

  async function touchScrollFromLink(quick = false, fromGap = false) {
    const shortHeight = 380;
    const trigger = copy.en.triggers[1];
    const destination = targets.components.at(-1);
    const viewport = () => canvas(`JSON.parse(m.debug_example_controls())
      .find(item => item.example==='demo' && item.slot==='navigation-menu-viewport')`);
    await move(outside);
    await resize(width, shortHeight);
    await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 1});
    const before = await read('({url:location.href,y:scrollY})');
    const triggerRect = await entry('demo', trigger);
    await tap(center(triggerRect));
    assert.equal(await read('location.href'), before.url, `${context} tapping Components only opens its panel`);
    const opened = await wait(snapshot => snapshot.openLayers === 1 && snapshot.panels.length === 1 &&
      top(snapshot, 'demo').some(item => item.name === trigger && item.expanded), 'touch opens Components in the short window');
    const [bounds] = opened.panels;
    assert.ok(bounds.y >= 0 && bounds.y + bounds.height <= shortHeight + 1 &&
      (bounds.y + bounds.height <= triggerRect.y + 1 || bounds.y >= triggerRect.y + triggerRect.height - 1),
      `${context} short popup fits without covering its trigger: ${JSON.stringify(bounds)}`);
    const initial = await until(viewport, area => area?.height > 0, 'scrollable Components viewport');
    const visibleLink = href => read(`(() => {
      const link = Array.from(document.querySelectorAll('a[data-mikui-canvas-link][href]'))
        .find(node => node.getAttribute('href') === ${JSON.stringify(href)});
      if (!link) return null;
      const rect = link.getBoundingClientRect();
      const top = Math.max(rect.top, ${bounds.y});
      const bottom = Math.min(rect.bottom, ${bounds.y + bounds.height});
      if (bottom - top < 20) return null;
      const point = {x: (rect.left + rect.right) / 2, y: (top + bottom) / 2};
      return document.elementFromPoint(point.x, point.y)?.closest('a') === link ? point : null;
    })()`);
    assert.equal(await visibleLink(destination), null, `${context} final Components link is initially clipped`);
    // A lost tap leaves no other sign than the events that did or did not come.
    await read(`(() => {
      const events = window.touchEvents = [];
      for (const type of ['pointerdown', 'pointerup', 'pointercancel', 'touchstart', 'touchend', 'touchcancel', 'contextmenu', 'click']) {
        window.addEventListener(type, event => {
          const entry = {type, at: Math.round(event.timeStamp), seen: Math.round(performance.now()), pointer: event.pointerId,
            target: event.target.getAttribute?.('href') ?? event.target.localName};
          events.push(entry);
          setTimeout(() => { entry.prevented = event.defaultPrevented; });
        }, true);
      }
    })()`);
    for (let swipe = 0; swipe < 3; swipe++) {
      const candidates = (await Promise.all(targets.components.map(visibleLink))).filter(Boolean);
      const start = candidates.sort((a, b) => b.y - a.y)[0];
      assert.ok(start && start.y - bounds.y >= 55, `${context} visible link with room for an upward swipe`);
      const {x, y} = start;
      const action = await read(`getComputedStyle(document.elementFromPoint(${x}, ${y})).touchAction`);
      assert.match(action, /pinch-zoom/, 'a scrollable link still permits browser zoom');
      const maximum = Math.min(84, y - bounds.y - 3);
      if (quick) {
        // Between the two columns the canvas itself takes the swipe.
        const from = fromGap ? bounds.x + bounds.width / 2 : x;
        assert.equal(await read(`document.elementFromPoint(${from}, ${y}).localName`), fromGap ? 'canvas' : 'a',
          `${context} the flick starts on the intended surface`);
        await flick(from, y, maximum);
      } else {
        await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x, y}]});
        for (const fraction of [0.2, 0.45, 0.7, 1]) {
          await cdp.send('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: [{x, y: y - maximum * fraction}]});
          await delay(20);
        }
        await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
      }
      await until(viewport, area => area?.offset > initial.offset + 10, 'swipe starting on a link scrolls the panel');
      assert.deepEqual(await read('({url:location.href,y:scrollY})'), before, `${context} swiping keeps the page and URL unchanged`);
      assert.equal((await state()).openLayers, 1, `${context} scroll keeps Components open`);
      const nowVisible = await visibleLink(destination);
      if (nowVisible) {
        await tap(nowVisible);
        await until(() => read('({path: location.pathname, events: window.touchEvents})'), page => page?.path === destination,
          `a newly visible link still activates by touch at ${JSON.stringify(nowVisible)}`);
        return;
      }
    }
    assert.fail(`${context} swiping exposes the final Components link`);
  }

  // A key can follow the one that moved the focus before the page draws again.
  // With no frame between them, each must reach the control focused last.
  async function keysBetweenFrames() {
    const [first, second] = copy.en.triggers;
    const holds = selector => read(`document.activeElement?.matches(${JSON.stringify(selector)})`);
    await resize(width);
    await key('Tab');
    await focused('demo', first);
    await read('window.requestAnimationFrame = () => 0');
    await key('ArrowDown');
    await focusedLink(copy.en.intro[0]);
    assert.equal(await holds('a[href="/docs"]'), true, `${context} opening a panel focuses its first link at once`);
    await key('ArrowDown');
    await focusedLink(copy.en.intro[1]);
    await key('Escape');
    await closed();
    assert.equal(await holds('canvas'), true, `${context} closing a panel returns the page's focus at once`);
    await key('ArrowRight');
    await focused('demo', second);
    await key('ArrowLeft');
    await focused('demo', first);
    await key('ArrowDown');
    await key('Enter');
    await until(() => read('location.pathname'), path => path === targets.intro[0], 'Enter follows the link that the panel opened on');
  }

  if (scenario.startsWith('pinch-')) {
    // WebKit is known by this name. A claimed move could stop its pinch.
    const webkit = scenario.endsWith('-webkit');
    if (webkit) await read('void (window.GestureEvent = class {})');
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 380, deviceScaleFactor: 1, mobile: true});
    await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 2});
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
    await tap(center(await entry('demo', copy.en.triggers[1])));
    const opened = await wait(s => s.panels.length === 1 && s.items.length >= 4, 'mobile Components panel');
    const [bounds] = opened.panels;
    const [first, , secondRow] = targets.components.map(href => opened.items.find(item => item.href === href));
    const gap = scenario.startsWith('pinch-gap');
    const late = scenario.includes('-late');
    const y = gap ? (first.y + first.height + secondRow.y) / 2 : center(late ? secondRow : first).y;
    // A late second finger lands after the first one has scrolled the panel.
    // Chrome keeps the first 15 px of a touch from the page.
    const moved = late ? 30 : 0;
    const points = (distance, dy = moved) => [-1, 1].map((side, id) => ({id: id + 1, x: center(bounds).x + side * distance, y: y - dy}));
    for (const point of points(45, 0)) {
      const tag = await read(`document.elementFromPoint(${point.x},${point.y})?.localName`);
      assert.equal(tag, gap ? 'canvas' : 'a', `${scenario} starts on the intended surface`);
    }
    const scale = () => read('visualViewport.scale');
    const before = await scale();
    if (late) {
      const offset = () => canvas(`JSON.parse(m.debug_example_controls())
        .find(item => item.example === 'demo' && item.slot === 'navigation-menu-viewport')?.offset`);
      const initial = await offset();
      await read(`void window.addEventListener('touchmove', event => { window.claimedSwipe ||= event.defaultPrevented; })`);
      await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: points(45, 0).slice(0, 1)});
      for (const dy of [10, 20, moved]) {
        await cdp.send('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: points(45, dy).slice(0, 1)});
        await delay(35);
      }
      await until(offset, now => now > initial, `${scenario} first scrolls the panel with one finger`);
      assert.equal(await read('Boolean(window.claimedSwipe)'), !webkit, `${scenario} claims the swipe, but not in WebKit`);
    }
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: points(45)});
    for (const distance of [55, 65, 80, 95, 110, 130]) {
      await cdp.send('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: points(distance)});
      await delay(35);
    }
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
    await until(scale, current => current > before * 1.1, `${scenario} increases browser zoom`);
    return;
  }
  if (['swipe', 'flick-link', 'flick-gap'].includes(scenario)) {
    await touchScrollFromLink(scenario !== 'swipe', scenario === 'flick-gap');
    return;
  }
  if (scenario === 'held-frames') {
    await keysBetweenFrames();
    return;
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
  if (gpu) await hoverFocusRetention();
  await key('End');
  await focused('demo', intro);
  for (const activation of ['Enter', ' ']) {
    const before = await read('location.href');
    await key(activation, 0, reference ? undefined : async () => {
      await focusedLink(copy.en.intro[0]);
      assert.equal(await read('document.activeElement?.matches(\'a[href="/docs"]\')'), true,
        'repeat dispatch targets the actual Introduction anchor');
    });
    assert.equal(await read('location.href'), before, 'holding the disclosure key does not activate a link');
    await panel('intro', 'en', 'demo');
    await focusedLink(copy.en.intro[0]);
    await key('Escape');
    await closed();
    await focused('demo', intro);
  }
  await key('ArrowRight');
  await focused('demo', width >= 768 ? components : icons);
  await key('Home');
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
  if (gpu) await exclusivePanels();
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
    if (host === 'gpu') {
      const params = new URLSearchParams({component, theme: 'light'});
      for (const [width, scenario] of [[840, 'held-frames'], [840, 'swipe'], [840, 'flick-link'], [840, 'flick-gap'], [980, 'pinch-link'], [980, 'pinch-gap'],
        [980, 'pinch-link-late'], [980, 'pinch-gap-late'], [980, 'pinch-link-late-webkit'], [980, 'pinch-gap-late-webkit']]) {
        await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, width, scenario));
      }
    }
    console.log('Verified Navigation Menu', host);
  }
} finally {
  closeServer();
}
