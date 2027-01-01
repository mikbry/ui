// One script of keys and pointer input on a Tabs, with its state after every
// step.
//
//   node verify-tabs-behaviour.mjs reference
//   node verify-tabs-behaviour.mjs dom
//   node verify-tabs-behaviour.mjs canvas
//
// "reference" prints the states of the reference and fails if a second run
// differs. "dom" and "canvas" run the same on ours and fail on any difference
// from the reference, but for the decided ones below. Needs Chrome and a build
// (build.sh). The pages are the `tabs-placed` ones.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_STILL } from './canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const origin = `http://127.0.0.1:${port}`;
// Browsers at once.
const BESIDE = 3;

// ---- What reads the reference ----

// Runs in the page: what a user or a screen reader can tell about the Tabs.
function state(ours) {
  const all = selector => [...document.querySelectorAll(`[data-placed] ${selector}`)];
  const tabs = all('[role=tab]');
  // Ours keeps the other panels in the page, hidden: what shows is read.
  const panels = all('[role=tabpanel]').filter(panel => panel.checkVisibility());
  const active = document.activeElement;
  const name = () => {
    if (tabs.includes(active)) return `tab ${tabs.indexOf(active)}`;
    if (panels.includes(active)) return `panel ${active.dataset.panel}`;
    if ('inside' in active.dataset) return 'inside';
    // Every View of ours can take a press's focus: on one around the whole
    // Tabs, nothing of the page's controls has it.
    if (ours && active.contains(document.querySelector('[data-placed] [role=tablist]'))) return 'body';
    return active.dataset.stop ?? active.tagName.toLowerCase();
  };
  const panelOf = tab => document.getElementById(tab.getAttribute('aria-controls'));
  return {
    selected: tabs.flatMap((tab, i) => tab.getAttribute('aria-selected') === 'true' ? [i] : []),
    focus: name(),
    ring: tabs.includes(active) ? active.matches(':focus-visible') : null,
    tabindex: tabs.map(tab => tab.tabIndex),
    panels: panels.map(panel => ({ panel: Number(panel.dataset.panel), visible: panel.checkVisibility(), tabindex: panel.tabIndex })),
    ariaDisabled: tabs.map(tab => tab.getAttribute('aria-disabled')),
    disabled: tabs.map(tab => tab.disabled),
    orientation: document.querySelector('[data-placed] [role=tablist]').getAttribute('aria-orientation'),
    // Whether each id pair points both ways; null without the attribute.
    controls: tabs.map((tab, i) => tab.hasAttribute('aria-controls') ? panelOf(tab)?.dataset.panel === String(i) : null),
    labelledby: panels.map(panel => panel.hasAttribute('aria-labelledby')
      ? document.getElementById(panel.getAttribute('aria-labelledby')) === tabs[panel.dataset.panel] : null),
  };
}

// Runs in the page: the point of a target.
//   { tab }       the middle of a tab
//   { gap }       between that tab and the next
//   { padding }   the list's padding, before the first tab
//   { panel }     the visible panel, near its far corner
//   { outside }   an empty place of the page
function locate(target) {
  const box = selector => document.querySelector(`[data-placed] ${selector}`).getBoundingClientRect();
  const tabs = [...document.querySelectorAll('[data-placed] [role=tab]')].map(tab => tab.getBoundingClientRect());
  const middle = ({ x, y, width, height }) => ({ x: x + width / 2, y: y + height / 2 });
  if (target.tab !== undefined) return middle(tabs[target.tab]);
  if (target.gap !== undefined) {
    const a = middle(tabs[target.gap]);
    const [first, second] = [tabs[target.gap], tabs[target.gap + 1]].sort((one, two) => one.x - two.x || one.y - two.y);
    return first.y === second.y ? { x: (first.right + second.x) / 2, y: a.y } : { x: a.x, y: (first.bottom + second.y) / 2 };
  }
  if (target.padding) {
    const list = box('[role=tablist]');
    return { x: list.x + list.width / 2, y: list.y + 1 };
  }
  if (target.panel) {
    const panel = [...document.querySelectorAll('[data-placed] [role=tabpanel]')]
      .find(found => found.checkVisibility()).getBoundingClientRect();
    return { x: panel.right - 4, y: panel.bottom - 4 };
  }
  return { x: 100, y: 600 };
}

const page = ours => ({ state: `(${state})(${ours})`, locate: `(${locate})` });
const REFERENCE = { path: 'viewer-reference/index.html', ...page(false) };
const DOM = { path: 'mikui.html', ...page(true) };

// The canvas has no element for a part and tells a screen reader nothing in the
// page: its state is what its tree holds, which a native window reads, and where
// its focus is.
const CANVAS_API = `import('./pkg-canvas/shadcn_parity.js').then(api => {
  const canvas = document.querySelector('canvas');
  const [tabs] = JSON.parse(api.debug_painted_tabs());
  return { api, canvas, tabs };
})`;

// Runs in the page: what the reference's `state` reads, of the canvas.
function canvasState({ api, canvas, tabs: { list, triggers, panels } }) {
  const held = part => part.attributes;
  const active = document.activeElement;
  const focused = () => {
    const tab = triggers.findIndex(trigger => trigger.focused);
    if (tab >= 0) return `tab ${tab}`;
    const panel = panels.find(found => found.focused);
    if (panel) return `panel ${panel.panel}`;
    const control = api.debug_focused_control();
    if (control === '') return 'body';
    return { 'Button: before': 'before', 'Button: after': 'after', 'Button: Inside': 'inside' }[control] ?? control;
  };
  const trigger = triggers.find(found => found.focused);
  return {
    selected: triggers.flatMap((found, i) => held(found)['aria-selected'] === 'true' ? [i] : []),
    focus: active === canvas ? focused() : active.tagName.toLowerCase(),
    ring: trigger ? trigger.ring : null,
    tabindex: triggers.map(found => Number(held(found).tabindex)),
    panels: panels.map(found => ({ panel: found.panel, visible: true, tabindex: Number(held(found).tabindex) })),
    ariaDisabled: triggers.map(found => held(found)['aria-disabled'] ?? null),
    orientation: held(list)['aria-orientation'] ?? null,
    controls: triggers.map((found, i) => held(found)['aria-controls'] === undefined ? null
      : panels.some(panel => panel.panel === i && held(panel).id === held(found)['aria-controls'])),
    labelledby: panels.map(found => held(found)['aria-labelledby'] === undefined ? null
      : held(found)['aria-labelledby'] === held(triggers[found.panel]).id),
  };
}

// Runs in the page: the point of a target, as `locate` finds it.
function canvasLocate({ canvas, tabs: { list, triggers, panels } }, target) {
  const origin = canvas.getBoundingClientRect();
  const box = ({ box: [x, y, width, height] }) => new DOMRect(x + origin.x, y + origin.y, width, height);
  const tabs = triggers.map(box);
  const middle = ({ x, y, width, height }) => ({ x: x + width / 2, y: y + height / 2 });
  if (target.tab !== undefined) return middle(tabs[target.tab]);
  if (target.gap !== undefined) {
    const a = middle(tabs[target.gap]);
    const [first, second] = [tabs[target.gap], tabs[target.gap + 1]].sort((one, two) => one.x - two.x || one.y - two.y);
    return first.y === second.y ? { x: (first.right + second.x) / 2, y: a.y } : { x: a.x, y: (first.bottom + second.y) / 2 };
  }
  if (target.padding) {
    const found = box(list);
    return { x: found.x + found.width / 2, y: found.y + 1 };
  }
  if (target.panel) {
    const panel = box(panels[0]);
    return { x: panel.right - 4, y: panel.bottom - 4 };
  }
  return { x: 100, y: 600 };
}

const CANVAS = {
  path: 'webgpu.html',
  canvas: true,
  state: `${CANVAS_API}.then(${canvasState})`,
  locate: `(target => ${CANVAS_API}.then(found => (${canvasLocate})(found, target)))`,
  // No element of its own, so no `disabled` to read.
  unstated: ['disabled'],
};

// ---- What drives the page ----

const KEYS = Object.fromEntries([
  ['Tab', 9], ['Enter', 13, '\r'], ['Space', 32, ' '], ['End', 35], ['Home', 36],
  ['ArrowLeft', 37], ['ArrowUp', 38], ['ArrowRight', 39], ['ArrowDown', 40],
].map(([code, windowsVirtualKeyCode, text]) => [code, {
  code, key: code === 'Space' ? ' ' : code, windowsVirtualKeyCode, ...(text && { text, unmodifiedText: text }),
}]));
const MODIFIERS = { Alt: 1, Ctrl: 2, Meta: 4, Shift: 8 };
const BUTTONS = { left: 1, right: 2 };

function input(cdp, side) {
  let at = { x: 100, y: 700 };
  let held = null;
  let touching = false;
  const point = target => evaluate(cdp, `${side.locate}(${JSON.stringify(target)})`, { awaitPromise: true });
  const mouse = (type, button, extra) => cdp.send('Input.dispatchMouseEvent',
    { type, ...at, button: button ?? 'none', buttons: held ? BUTTONS[held] : 0, ...extra });
  // In small steps, as a hand moves.
  const path = async (target, send) => {
    const from = at, to = await point(target);
    for (let step = 1; step <= 4; step++) {
      at = { x: from.x + (to.x - from.x) * step / 4, y: from.y + (to.y - from.y) * step / 4 };
      await send();
    }
  };
  const move = target => path(target, () => mouse('mouseMoved', held));
  const touch = type => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [at] });
  const key = (type, name, modifiers = 0, extra) => {
    const { text, unmodifiedText, ...named } = KEYS[name];
    // A key with a modifier other than Shift types nothing.
    const typed = type === 'keyDown' && !(modifiers & 7) ? { text, unmodifiedText } : {};
    return cdp.send('Input.dispatchKeyEvent', { type, ...named, ...typed, modifiers, ...extra });
  };
  const page = {
    key,
    move,
    park: () => mouse('mouseMoved'),
    down: async (target, button) => {
      await move(target);
      held = button;
      await mouse('mousePressed', button, { clickCount: 1 });
    },
    up: async () => {
      const button = held;
      held = null;
      await mouse('mouseReleased', button, { clickCount: 1 });
    },
    touchStart: async target => {
      at = await point(target);
      touching = true;
      await touch('touchStart');
    },
    touchMove: target => path(target, () => touch('touchMove')),
    touchEnd: async () => {
      touching = false;
      await touch('touchEnd');
      // The click of a tap comes after it.
      await delay(150);
    },
    // Nothing stays held for the next case.
    release: async () => {
      if (held) await page.up();
      if (touching) await page.touchEnd();
    },
  };
  return page;
}

// ---- The steps and cases ----

// Each step is a name and what it does.
const key = (name, ...modifiers) => [`key ${[...modifiers, name].join('+')}`, async page => {
  const bits = modifiers.reduce((sum, modifier) => sum | MODIFIERS[modifier], 0);
  await page.key('keyDown', name, bits);
  await page.key('keyUp', name, bits);
}];
const shiftTab = key('Tab', 'Shift');
const tab = key('Tab');
const [right, left, up, down, home, end, enter, space] =
  ['ArrowRight', 'ArrowLeft', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'Enter', 'Space'].map(name => key(name));
const holding = name => [
  [`hold ${name}`, page => page.key('keyDown', name)],
  ...[1, 2, 3].map(n => [`repeat ${n} ${name}`, page => page.key('keyDown', name, 0, { autoRepeat: true })]),
  [`let go ${name}`, page => page.key('keyUp', name)],
];
const said = target => Object.entries(target).map(([name, value]) => value === true ? name : `${name} ${value}`).join(', ');
const press = (target, button = 'left') => [`${button} press ${said(target)}`, page => page.down(target, button)];
const drag = target => [`move to ${said(target)}`, page => page.move(target)];
const release = ['release', page => page.up()];
const click = (target, button) => [press(target, button), release];
const touch = target => [`touch ${said(target)}`, page => page.touchStart(target)];
const slide = target => [`finger to ${said(target)}`, page => page.touchMove(target)];
const lift = ['lift', page => page.touchEnd()];
const tap = target => [touch(target), lift];

const layouts = ['horizontal', 'vertical'].flatMap(orientation => ['ltr', 'rtl'].map(dir => ({ orientation, dir })));
const layoutName = ({ orientation, dir }) => `${orientation} ${dir}`;
const each = (name, more, steps) => layouts.map(layout => ({ name: `${name} ${layoutName(layout)}`, ...layout, ...more, steps }));
const vertical = { orientation: 'vertical' };

// Every arrow and both ends; the arrows along the other axis show they do nothing.
const around = [tab, right, right, right, left, left, left, down, down, down, up, up, up,
  end, right, down, home, left, up];
const choose = [tab, right, down, enter, right, down, space, left, up, enter];
const modified = [tab, ...['Shift', 'Ctrl', 'Alt', 'Meta'].flatMap(modifier =>
  ['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp', 'End', 'Home'].map(name => key(name, modifier)))];
// To the far stop and back. Past a stop the focus leaves the page, and where it
// goes then is the browser's, which varies.
const out = stops => [...Array(stops).fill(tab), ...Array(stops).fill(shiftTab)];
const movedOut = [tab, right, down, tab, shiftTab, shiftTab, tab, tab, tab, shiftTab, shiftTab];
const movedOutBare = [tab, right, down, tab, shiftTab, shiftTab, tab, tab, shiftTab, shiftTab];
const overDisabled = [tab, right, down, enter, space, right, down, left, up, left, up, end, home, enter];
const fromDisabled = [tab, right, down, tab, shiftTab, shiftTab, tab, ...click({ tab: 1 }), tab, shiftTab];
const all = [tab, right, down, end, home, enter, space, ...click({ tab: 1 }), tab, tab, shiftTab];

const CASES = [
  // Keys.
  ...each('arrows', {}, around),
  ...each('choose', {}, choose),
  { name: 'arrows line', variant: 'line', steps: around },
  { name: 'arrows one tab', tabs: 1, steps: [tab, right, left, end, home, enter, space, tab] },
  { name: 'modifiers', steps: modified },
  { name: 'modifiers vertical', ...vertical, steps: modified },
  // Off the first tab, so that a Home that moved would show.
  { name: 'modified Home from the second tab',
    steps: [tab, right, ...['Shift', 'Ctrl', 'Alt', 'Meta'].map(modifier => key('Home', modifier))] },
  { name: 'held arrows', steps: [tab, ...holding('ArrowRight'), ...holding('ArrowLeft')] },
  { name: 'held ends and activation', steps: [tab, ...holding('End'), ...holding('Enter'), ...holding('Home'), ...holding('Space')] },
  { name: 'held arrow, activate on focus', activate: true, steps: [tab, ...holding('ArrowRight')] },
  // Tab stops.
  { name: 'tab order, button in panel', selected: 0, steps: out(4) },
  { name: 'tab order, text panel', selected: 1, steps: out(3) },
  { name: 'tab order, last selected', selected: 2, ...vertical, steps: out(3) },
  { name: 'tab order, no panels', panels: false, steps: out(2) },
  { name: 'tab after a move, button panel', selected: 0, steps: movedOut },
  { name: 'tab after a move, text panel', selected: 1, steps: movedOut },
  { name: 'tab after a move, vertical', ...vertical, steps: movedOut },
  { name: 'tab after a move, no panels', panels: false, steps: movedOutBare },
  { name: 'leave backwards after a move', steps: [tab, right, shiftTab, tab, tab, shiftTab] },
  { name: 'click the selected tab after a move', steps: [tab, right, right, ...click({ tab: 0 }), right, left, tab, shiftTab] },
  { name: 'click another tab, then keys', steps: [...click({ tab: 1 }), right, left, left, enter, tab, shiftTab] },
  { name: 'click the selected tab, then keys', steps: [...click({ tab: 0 }), right, enter] },
  // The ring after a key on a tab a press focused.
  ...[['Enter', enter], ['Space', space], ['an arrow that moves nothing', down], ['a modified arrow', key('ArrowRight', 'Shift')]]
    .map(([name, step]) => ({ name: `${name} after a click`, steps: [...click({ tab: 1 }), step] })),
  // Activate on focus.
  ...each('activate on focus', { activate: true }, around),
  { name: 'activate on focus, last selected', activate: true, selected: 2, steps: [tab, right, tab, shiftTab, left, right] },
  { name: 'activate on focus, modifiers', activate: true, steps: modified },
  // Disabled.
  ...each('disabled middle', { disabled: '1' }, overDisabled),
  { name: 'disabled middle, tab and click', disabled: '1', steps: fromDisabled },
  { name: 'disabled middle, activate on focus', disabled: '1', activate: true,
    steps: [tab, right, enter, space, right, left, left, right, tab, shiftTab] },
  { name: 'leave from a disabled tab, activate on focus', disabled: '1', activate: true, steps: fromDisabled },
  { name: 'disabled first, none given', disabled: '0', steps: [tab, left, enter, space, right, right, home, tab, shiftTab, ...click({ tab: 0 })] },
  { name: 'disabled first, explicit', disabled: '0', selected: 0, steps: [tab, right, left, tab, shiftTab, ...click({ tab: 1 }), ...click({ tab: 0 }), left] },
  { name: 'disabled last', disabled: '2', steps: [tab, end, enter, space, right, left, home, tab, shiftTab, ...click({ tab: 2 })] },
  { name: 'disabled and selected', disabled: '1', selected: 1, steps: [tab, right, left, enter, tab, tab, shiftTab, shiftTab, ...click({ tab: 0 }), ...click({ tab: 1 })] },
  { name: 'disabled and selected, activate on focus', disabled: '1', selected: 1, activate: true, steps: [tab, right, left, left] },
  { name: 'disabled two first', disabled: '0,1', steps: [tab, left, left, right] },
  { name: 'all disabled, none given', disabled: '0,1,2', steps: all },
  { name: 'all disabled, one selected', disabled: '0,1,2', selected: 1, steps: all },
  // Values.
  { name: 'value matching no tab', selected: 9, steps: [tab, tab, shiftTab, right, enter] },
  { name: 'value matching no tab, first disabled', selected: 9, disabled: '0', steps: [tab, right] },
  { name: 'controlled, no value', controlled: true, steps: [tab, tab, shiftTab, right, enter, ...click({ tab: 2 }), right] },
  { name: 'controlled, value matching no tab', controlled: true, selected: 9, steps: [tab, right, space] },
  { name: 'controlled, last', controlled: true, selected: 2, steps: [tab, right, enter, ...click({ tab: 1 })] },
  { name: 'controlled, disabled selected', controlled: true, selected: 1, disabled: '1', steps: [tab, right, right] },
  // Mouse.
  { name: 'press and release', steps: [press({ tab: 1 }), release, right] },
  { name: 'release outside', steps: [press({ tab: 1 }), drag({ outside: true }), release, right] },
  { name: 'release on another tab', steps: [press({ tab: 1 }), drag({ tab: 2 }), release, right] },
  { name: 'press outside, release on a tab', steps: [press({ outside: true }), drag({ tab: 1 }), release] },
  { name: 'press the selected tab, release elsewhere', steps: [press({ tab: 0 }), drag({ tab: 2 }), release] },
  { name: 'right button', steps: [...click({ tab: 1 }, 'right'), right, left] },
  { name: 'between the tabs', variant: 'line', selected: 0, steps: [tab, right, ...click({ gap: 0 }), tab, ...click({ gap: 1 })] },
  { name: 'between the tabs, vertical', variant: 'line', ...vertical, steps: [...click({ tab: 1 }), ...click({ gap: 1 })] },
  { name: 'padding of the list', steps: [...click({ tab: 1 }), ...click({ padding: true }), tab] },
  { name: 'click the panel', steps: [...click({ panel: true }), tab, shiftTab, shiftTab] },
  { name: 'click disabled', disabled: '1', steps: [tab, ...click({ tab: 1 }), ...click({ tab: 2 }), ...click({ tab: 1 }), right] },
  { name: 'press and release, activate on focus', activate: true, steps: [press({ tab: 1 }), release, right] },
  { name: 'release outside, activate on focus', activate: true, steps: [press({ tab: 1 }), drag({ outside: true }), release] },
  { name: 'release on another tab, activate on focus', activate: true, steps: [press({ tab: 1 }), drag({ tab: 2 }), release] },
  { name: 'right button, activate on focus', activate: true,
    steps: [...click({ tab: 1 }, 'right'), right, left, left, right, ...click({ tab: 2 }), left] },
  { name: 'press disabled, activate on focus', activate: true, disabled: '1', steps: [...click({ tab: 1 }), ...click({ tab: 2 })] },
  // Touch.
  { name: 'tap', touch: true, steps: [touch({ tab: 1 }), lift, ...tap({ tab: 1 }), ...tap({ tab: 2 }), right] },
  { name: 'touch that moves outside', touch: true, steps: [touch({ tab: 1 }), slide({ outside: true }), lift] },
  { name: 'touch that moves to another tab', touch: true, steps: [touch({ tab: 1 }), slide({ tab: 2 }), lift] },
  { name: 'tap disabled', touch: true, disabled: '1', steps: [...tap({ tab: 1 }), ...tap({ tab: 2 }), ...tap({ tab: 1 })] },
  { name: 'tap, activate on focus', touch: true, activate: true, steps: [touch({ tab: 1 }), lift, right] },
  { name: 'touch that moves outside, activate on focus', touch: true, activate: true, steps: [touch({ tab: 1 }), slide({ outside: true }), lift] },
];

async function walk(side, one, cdp) {
  const query = new URLSearchParams({
    component: 'tabs-placed', theme: 'light', lang: one.dir === 'rtl' ? 'ar' : 'en',
    ...Object.fromEntries(['orientation', 'variant', 'tabs', 'selected', 'disabled', 'panels', 'activate', 'controlled']
      .filter(name => name in one).map(name => [name, one[name]])),
  });
  const url = `${origin}/${side.path}?${query}`;
  await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: !!one.touch });
  await cdp.send('Page.navigate', { url: 'about:blank' });
  await cdp.send('Page.navigate', { url });
  const loaded = `location.href === ${JSON.stringify(url)} && document.documentElement?.dataset.smoke === 'pass'`;
  for (let attempt = 0; !await evaluate(cdp, loaded).catch(() => false); attempt++) {
    if (attempt === 1200) throw new Error(`${url} did not load`);
    await delay(25);
  }
  const frames = 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))';
  const settle = async () => {
    if (side.canvas) await evaluate(cdp, CANVAS_STILL, { awaitPromise: true });
    await evaluate(cdp, frames, { awaitPromise: true });
    await evaluate(cdp, 'Promise.all(document.getAnimations().map(a => a.finished.catch(() => {})))', { awaitPromise: true });
    await evaluate(cdp, frames, { awaitPromise: true });
  };
  const page = input(cdp, side);
  await page.park();
  const readState = () => evaluate(cdp, side.state, { awaitPromise: true });
  const first = side.canvas ? 'canvas' : '[data-stop=before]';
  await evaluate(cdp, `document.fonts.ready.then(() => document.querySelector('${first}').focus())`, { awaitPromise: true });
  await settle();
  // Focus on the canvas is on its first control, the button before the Tabs.
  if (side.canvas) assert.equal((await readState()).focus, 'before', `${one.name}: the start`);
  const states = [['start', await readState()]];
  for (const [name, step] of one.steps) {
    await step(page);
    await settle();
    assert.equal(await evaluate(cdp, 'location.href'), url, `${one.name}: ${name} left the page`);
    const read = await readState();
    if (name.endsWith('Tab')) assert.notEqual(read.focus, 'body', `${one.name}: ${name} left the page`);
    states.push([name, read]);
  }
  await page.release();
  return states;
}

// The states of every case, in the order of the cases.
async function run(side, cases = CASES) {
  const found = new Array(cases.length);
  let next = 0;
  await Promise.all(Array.from({ length: BESIDE }, () => withPage(`${origin}/${side.path}?component=tabs-placed`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    while (next < cases.length) {
      const i = next++;
      found[i] = await walk(side, cases[i], cdp);
    }
  })));
  return found.flatMap((states, i) => states.map(([step, read], n) => ({ case: cases[i].name, step: `${n} ${step}`, read })));
}

// ---- Where ours is decided to differ ----

// Ours never takes a value of the application's that no tab has as "nothing
// selected", or as the first tab: it takes the last. So in these cases ours is
// expected to do what the reference does when it is given the last tab.
const LAST_TAB = ['value matching no tab', 'value matching no tab, first disabled',
  'controlled, no value', 'controlled, value matching no tab'];

// After a right press on an unselected tab with activate on focus, the
// reference no longer selects that tab when an arrow comes back to it. Ours
// does: in these steps it has tab 1 selected.
const COMES_BACK = { case: 'right button, activate on focus',
  steps: ['4 key ArrowLeft', '6 key ArrowRight', '9 key ArrowLeft'] };
const selecting = (read, tab) => ({
  ...read,
  selected: [tab],
  controls: read.controls.map((_, i) => i === tab ? true : null),
  panels: read.panels.map(panel => ({ ...panel, panel: tab })),
});

// The canvas alone, by what has the focus after a press on a blank place; the
// rest of the state is the reference's.
const BUTTON_HOLDS = 'a Button keeps the focus until the release';
const NO_PANEL_PRESS = 'a press on a panel does not focus it yet';
const CANVAS_FOCUS = [
  ['press outside, release on a tab', '1 left press outside', 'before', BUTTON_HOLDS],
  ['press outside, release on a tab', '2 move to tab 1', 'before', BUTTON_HOLDS],
  ['click the panel', '1 left press panel', 'before', NO_PANEL_PRESS],
  ['click the panel', '2 release', 'body', NO_PANEL_PRESS],
];

// What ours is expected to show. Fails when a difference that is listed here is
// no longer one, or its case or step is gone.
async function expected(first, side) {
  const given = LAST_TAB.map(name => {
    const one = CASES.find(found => found.name === name);
    assert.ok(one, `no case ${name}`);
    return { ...one, selected: (one.tabs ?? 3) - 1 };
  });
  const last = await run(REFERENCE, given);
  let used = 0;
  let back = 0;
  const focus = side.canvas ? CANVAS_FOCUS : [];
  const focused = new Set();
  const states = first.map(state => {
    let read = state.read;
    const own = focus.find(([name, step]) => name === state.case && step === state.step);
    if (LAST_TAB.includes(state.case)) read = last[used++].read;
    else if (state.case === COMES_BACK.case && COMES_BACK.steps.includes(state.step)) {
      read = selecting(read, 1);
      back++;
    } else if (own) {
      read = { ...read, focus: own[2] };
      focused.add(own);
    } else return state;
    assert.notDeepEqual(read, state.read, `${state.case} | ${state.step}: no longer differs`);
    return { ...state, read };
  });
  assert.equal(used, last.length);
  assert.equal(back, COMES_BACK.steps.length, 'a step of the right press case is missing');
  for (const row of focus) assert.ok(focused.has(row), `${row[0]} | ${row[1]}: no such case or step`);
  console.log(`Decided differences: ${used} states of ${LAST_TAB.length} cases take the last tab (${LAST_TAB.join('; ')})`);
  console.log(`Decided differences: ${back} states of "${COMES_BACK.case}" select tab 1 (${COMES_BACK.steps.join('; ')})`);
  for (const [name, step, found, reason] of focus) console.log(`Decided differences: "${name}" | ${step}: focus ${found}, ${reason}`);
  return states;
}

// ---- The run ----

const SIDES = { reference: REFERENCE, dom: DOM, canvas: CANVAS };
const name = process.argv[2];
if (!Object.hasOwn(SIDES, name)) throw new Error('usage: node verify-tabs-behaviour.mjs reference|dom|canvas');
const line = (state, unstated = []) => `${state.case} | ${state.step} | ${
  JSON.stringify(Object.fromEntries(Object.entries(state.read).filter(([field]) => !unstated.includes(field))))}`;
try {
  const side = SIDES[name];
  const ours = side !== REFERENCE;
  const first = await run(REFERENCE);
  const second = await run(side);
  const wanted = ours ? await expected(first, side) : first;
  if (!ours) for (const state of first) console.log(line(state));
  if (side.unstated) console.log(`This side cannot state: ${side.unstated.join(', ')}`);
  const differing = wanted.map((state, i) => [line(state, side.unstated), second[i] && line(second[i])])
    .filter(([want, got]) => want !== got);
  if (differing.length || first.length !== second.length) {
    for (const [want, got] of differing) console.error(`${ours ? 'expected' : 'reference'}: ${want}\n${ours ? 'ours    ' : 'again   '}: ${got}`);
    console.error(`${differing.length} of ${first.length} states differ`);
    process.exitCode = 1;
  } else if (ours) console.log(`Ours matches what is expected on ${first.length} states of ${CASES.length} cases`);
  else console.log(`Two runs agree on ${first.length} states of ${CASES.length} cases`);
} finally {
  closeServer();
}
