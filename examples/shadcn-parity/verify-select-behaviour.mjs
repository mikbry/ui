// One script of keys and pointer input on the reference's Select and on ours,
// with the state of both compared after every step.
//
//   node verify-select-behaviour.mjs [webgpu]
//
// Needs Chrome and a build (build.sh). Both pages are the `select-placed` one:
// a single Select in the middle of the window. With "webgpu" ours is the
// canvas page, whose state is what CanvasHandle::debug_select_lists says.
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_STILL } from './canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const origin = `http://127.0.0.1:${port}`;
// Runs at once, of two browsers each: more make the pages too slow to compare.
const BESIDE = 4;
const CANVAS = process.argv[2] === 'webgpu';
if (process.argv[2] && !CANVAS) throw new Error(`unknown renderer ${process.argv[2]}`);
const PAGES = { reference: 'viewer-reference/index.html', ours: CANVAS ? 'webgpu.html' : 'mikui.html' };
// Where the trigger is put on both pages.
const AT = { x: 500, y: 300 };
// The Select of the canvas page, from the page.
const LIST = `(await (async () => { const api = ${CANVAS_API}; return JSON.parse(api.debug_select_lists())[0]; })())`;

// Runs in the page: what a user or a form can tell about the Select.
function state() {
  const trigger = document.querySelector('[data-placed] [data-slot=select-trigger]');
  // The list leaves the page a moment after it closed.
  const open = trigger.getAttribute('aria-expanded') === 'true';
  const options = open ? [...document.querySelectorAll('[role=option]')] : [];
  const label = option => option.textContent.trim();
  const active = document.activeElement;
  const focus = active === trigger ? 'trigger' : active === document.body ? 'body' : active?.dataset.stop ? `button ${active.dataset.stop}`
    : active?.getAttribute('role') === 'option' ? `option ${label(active)}`
      : active?.getAttribute('role') === 'listbox' || active?.querySelector('[role=option]') ? 'list'
        : active?.tagName.toLowerCase();
  const input = document.querySelector('[data-placed] input[aria-hidden=true]')
    ?? document.querySelector('input[aria-hidden=true]');
  return {
    open,
    highlighted: options.filter(option => option.hasAttribute('data-highlighted')).map(label).join(),
    selected: options.filter(option => option.getAttribute('aria-selected') === 'true').map(label).join(),
    shown: trigger.querySelector('[data-slot=select-value]').textContent.trim(),
    focus,
    value: input?.value,
    // Where an open list is and how far its content went.
    ...(open && (() => {
      const panel = document.querySelector('[data-slot=select-content][data-open]').getBoundingClientRect();
      return { panel: `${Math.round(panel.y)} ${Math.round(panel.height)}`,
        content: Math.round(options[0].getBoundingClientRect().y) };
    })()),
  };
}

// The same, as far as the canvas says it. A disabled option is listed as the
// others are, and the list's value is the one a form would send.
async function canvasState() {
  const list = await window.selectList();
  const active = document.activeElement;
  const focus = active?.dataset.stop ? `button ${active.dataset.stop}`
    : active?.tagName === 'CANVAS' ? list.focus || 'body' : active === document.body ? 'body' : active?.tagName.toLowerCase();
  return {
    open: list.open,
    highlighted: list.highlighted ?? '',
    selected: list.open ? list.selected ?? '' : '',
    shown: list.shown,
    focus,
    value: list.value ?? '',
    ...(list.open && {
      panel: `${Math.round(list.panel[1])} ${Math.round(list.panel[3])}`,
      content: Math.round(list.items[0].rect[1]),
    }),
  };
}

const KEYS = {
  ArrowDown: { code: 'ArrowDown', vk: 40 }, ArrowUp: { code: 'ArrowUp', vk: 38 },
  Home: { code: 'Home', vk: 36 }, End: { code: 'End', vk: 35 }, Escape: { code: 'Escape', vk: 27 },
  Enter: { code: 'Enter', vk: 13, text: '\r' }, ' ': { code: 'Space', vk: 32, text: ' ' },
  Tab: { code: 'Tab', vk: 9 },
};

function input(cdp, canvas) {
  const key = async (name, modifiers = 0) => {
    const { code, vk, text } = KEYS[name]
      ?? { code: `Key${name.toUpperCase()}`, vk: name.toUpperCase().charCodeAt(0), text: name };
    const event = { key: name, code, windowsVirtualKeyCode: vk, modifiers };
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', ...event, ...(text && { text }) });
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', ...event });
  };
  // The middle of the trigger, of an option by its label, or the page's corner.
  const point = target => target === 'outside' ? { x: 4, y: 4 } : canvas ? evaluate(cdp, `window.selectList().then(list => {
    const [x, y, width, height] = ${target === 'trigger' ? 'list.trigger'
      : `list.items.find(item => item.label === ${JSON.stringify(target)}).rect`};
    return { x: x + width / 2, y: y + height / 2 };
  })`, { awaitPromise: true }) : evaluate(cdp, `(() => {
    const element = ${target === 'trigger' ? `document.querySelector('[data-placed] [data-slot=select-trigger]')`
      : `[...document.querySelectorAll('[role=option]')].find(o => o.textContent.trim() === ${JSON.stringify(target)})`};
    const box = element.getBoundingClientRect();
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  })()`);
  let at = { x: 4, y: 4 };
  let held = 0;
  // In small steps, as a hand moves, so that the page sees the way there.
  const move = async target => {
    const to = await point(target);
    for (let step = 1; step <= 4; step++) {
      await cdp.send('Input.dispatchMouseEvent', {
        type: 'mouseMoved', x: at.x + (to.x - at.x) * step / 4, y: at.y + (to.y - at.y) * step / 4,
        button: held ? 'left' : 'none', buttons: held,
      });
    }
    at = to;
  };
  const down = async () => {
    held = 1;
    await cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', ...at, button: 'left', buttons: 1, clickCount: 1 });
  };
  const up = async () => {
    held = 0;
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...at, button: 'left', buttons: 0, clickCount: 1 });
  };
  const wheel = async (target, deltaY) => {
    await move(target);
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseWheel', ...at, deltaX: 0, deltaY });
  };
  // A pointer that keeps moving over a scroll arrow, for a while.
  const rest = async (arrow, milliseconds) => {
    // The canvas draws its arrows over the ends of the panel.
    const to = canvas ? await evaluate(cdp, `window.selectList().then(({ panel: [x, y, width, height] }) =>
      ({ x: x + width / 2, y: ${arrow === 'up' ? 'y + 12' : 'y + height - 12'} }))`, { awaitPromise: true })
      : await evaluate(cdp, `(() => {
        const box = document.querySelector('[data-slot=select-scroll-${arrow}-button]').getBoundingClientRect();
        return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
      })()`);
    for (const offset of [-2, 0]) {
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: to.x + offset, y: to.y });
    }
    at = to;
    await delay(milliseconds);
    // A busy machine steps late: stay until the list stops moving.
    const where = () => evaluate(cdp, canvas
      ? 'window.selectList().then(list => list.items?.[0]?.rect[1] ?? null)'
      : "document.querySelector('[role=option]')?.getBoundingClientRect().y ?? null", { awaitPromise: true });
    for (let attempt = 0, last = NaN, now = await where(); attempt < 30 && now !== last; attempt++) {
      await delay(500);
      [last, now] = [now, await where()];
    }
    await move('outside');
  };
  return {
    wheel,
    rest,
    key,
    shiftTab: () => key('Tab', 8),
    move,
    down,
    up,
    // Both are sent at once: waiting for a busy page to answer the first would
    // make a long press of it, which chooses the item under the pointer.
    press: async target => { await move(target); await Promise.all([down(), up()]); },
    wait: delay,
    // The time between the last two keys, as the page handled them.
    gap: () => evaluate(cdp, 'window.keyTimes.at(-1) - window.keyTimes.at(-2)'),
  };
}

// Each step is a name and what it does.
const key = name => [`key ${name === ' ' ? 'Space' : name}`, page => page.key(name)];
const press = target => [`press ${target}`, page => page.press(target)];
const hover = target => [`pointer to ${target}`, page => page.move(target)];
const shiftTab = ['key Shift+Tab', page => page.shiftTab()];
// Long enough for typeahead to start anew.
const pause = ['pause', page => page.wait(800)];

// A search ends 750 ms after its last letter. A page too busy to handle the
// second one well before that shows nothing: its run is made again.
const STILL_ONE_SEARCH = 700;
const ATTEMPTS = 4;
class TooSlow extends Error {}

// Two letters that are still one search.
const slowly = ['keys b, then r after 500 ms', async page => {
  // From when the first is sent, not from when a busy page has handled it.
  await Promise.all([page.key('b'), page.wait(500)]);
  await page.key('r');
  const gap = await page.gap();
  if (gap > STILL_ONE_SEARCH) throw new TooSlow(`${Math.round(gap)} ms between two keys`);
}];

const keys = [
  key('Tab'), key('Tab'), key('ArrowDown'), key('ArrowDown'), key('ArrowDown'), key('ArrowUp'), key('End'),
  key('ArrowDown'), key('Home'), key('ArrowUp'), key('Enter'), key('Enter'), key('ArrowDown'),
  key('Escape'), key('Escape'), key(' '), key('End'), key(' '), pause,
  key('c'), pause, key('b'), pause, key('ArrowDown'), key('c'), pause, key('b'), key('r'), key('Enter'), pause, key('ArrowDown'), slowly, key('Escape'), pause, slowly, pause,
  key('ArrowUp'), key('Tab'), shiftTab, key('Enter'), shiftTab,
];
const pointer = [
  press('trigger'), hover('Apple'), hover('Carrot'), hover('outside'), key('ArrowDown'), press('Banana'),
  press('trigger'), press('trigger'), press('trigger'), press('Grapes'), press('outside'),
  ['hold the trigger', async page => { await page.move('trigger'); await page.down(); }],
  hover('Carrot'), ['release', page => page.up()],
  ['hold the trigger', async page => { await page.move('trigger'); await page.down(); }],
  hover('outside'), ['release', page => page.up()],
  press('trigger'), hover('Broccoli'), key('Enter'),
  press('trigger'), hover('Apple'), key('ArrowDown'), key('Escape'),
];

// Forty options: more than the window holds.
const long = [
  press('trigger'), key('End'), key('Home'), key('ArrowDown'), key('End'), key('ArrowUp'), key('Home'),
  ['wheel down', page => page.wheel('Number 5', 120)],
  ['wheel down again', page => page.wheel('Number 9', 400)],
  ['wheel up', page => page.wheel('Number 20', -200)],
  key('Escape'),
];
// An aligned list only, which alone has arrows. Each is left long enough to
// reach its end, where the steps no longer depend on time.
const arrows = [
  press('trigger'), ['pointer over the lower arrow', page => page.rest('down', 2500)],
  ['pointer over the upper arrow', page => page.rest('up', 2500)], key('Escape'),
];

async function run(...args) {
  for (let attempt = 1; ; attempt++) {
    try {
      return await runOnce(...args);
    } catch (error) {
      if (!(error instanceof TooSlow) || attempt === ATTEMPTS) throw error;
      console.log(`${args[0]} again: ${error.message}`);
    }
  }
}

async function runOnce(name, steps, align, dir, list = 'groups') {
  const query = new URLSearchParams({
    component: 'select-placed', theme: 'light', lang: dir === 'ltr' ? 'en' : 'ar', list, align,
  });
  const found = {};
  await Promise.all(Object.entries(PAGES).map(([side, path]) => {
    const canvas = CANVAS && side === 'ours';
    const url = `${origin}/${path}?${query}${canvas ? `&x=${AT.x}&y=${AT.y}` : ''}`;
    // The canvas may take longer to start than withPage waits.
    return withPage(canvas ? `${origin}/mikui.html?component=select-placed` : url, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    if (canvas) {
      await cdp.send('Page.enable');
      await cdp.send('Page.navigate', { url });
    }
    const loaded = `location.href === ${JSON.stringify(url)} && document.documentElement?.dataset.smoke === 'pass'`;
    for (let attempt = 0; !await evaluate(cdp, loaded).catch(() => false); attempt++) {
      if (attempt === 1200) throw new Error(`${side} did not load`);
      await delay(25);
    }
    if (canvas) {
      await evaluate(cdp, `window.selectList = async () => ${LIST}`);
    } else {
      await evaluate(cdp, `Object.assign(document.querySelector('[data-placed]').style,
        { top: '${AT.y}px', left: '${AT.x}px' })`);
    }
    // A stop before and after the Select, for Tab to reach. Those of the canvas
    // are fixed, so that they move nothing.
    await evaluate(cdp, `for (const [stop, where] of [['before', 'beforebegin'], ['after', 'afterend']]) {
      const button = document.createElement('button');
      button.dataset.stop = stop;
      button.textContent = stop;
      ${canvas ? `Object.assign(button.style, { position: 'fixed', right: '0', top: stop === 'before' ? '0' : '40px' });` : ''}
      // The canvas has a stop of its own on each side, which leads into it.
      (document.querySelector('[data-mikui-focus-sentinel=' + (stop === 'before' ? 'before]' : 'after]'))
        ?? document.querySelector('[data-placed]')).insertAdjacentElement(where, button);
    }`);
    // Tab starts from the top of the page, whatever had the focus.
    if (canvas) {
      await evaluate(cdp, `{
        const start = document.body.insertBefore(document.createElement('div'), document.body.firstChild);
        start.tabIndex = -1;
        start.focus();
      }`);
    }
    await evaluate(cdp, `window.keyTimes = [];
      window.addEventListener('keydown', () => window.keyTimes.push(performance.now()), true);`);
    const page = input(cdp, canvas);
    const states = [];
    for (const [, step] of steps) {
      await step(page);
      // The panel opens, moves the focus and closes a moment later.
      await delay(Number(process.env.STEP_MS ?? 300));
      // A busy machine can still be animating.
      await evaluate(cdp, 'Promise.all(document.getAnimations().map(a => a.finished.catch(() => {})))',
        { awaitPromise: true });
      if (canvas) await evaluate(cdp, CANVAS_STILL, { awaitPromise: true });
      const read = () => evaluate(cdp, `(${canvas ? canvasState : state})()`, { awaitPromise: true });
      let found = await read();
      // A list takes and gives back the focus a moment after it opens or
      // closes, which on a busy machine can be after the wait above.
      const moving = () => found.focus === 'body' || (found.open
        ? found.focus === 'trigger' : /^(option|list$)/.test(found.focus));
      if (moving()) {
        await delay(700);
        found = await read();
      }
      states.push(found);
    }
    found[side] = states;
    });
  }));
  const differences = [];
  steps.forEach(([step], i) => {
    for (const [property, expected] of Object.entries(found.reference[i])) {
      const ours = found.ours[i][property];
      if (ours !== expected) {
        differences.push(`${name} align=${align} ${dir}, step ${i + 1} (${step}), ${property}: `
          + `reference ${JSON.stringify(expected)}, ours ${JSON.stringify(ours)}`);
      }
    }
  });
  return { steps: steps.length, differences };
}

// With forced colours, which drop rings and fills, ours still has an outline
// on the focused trigger and on the highlighted option.
async function forced() {
  const differences = [];
  const url = `${origin}/${PAGES.ours}?component=select-placed&theme=light&lang=en&list=groups&align=false`;
  await withPage(url, async cdp => {
    await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    for (let attempt = 0; !await evaluate(cdp, `document.documentElement?.dataset.smoke === 'pass'`); attempt++) {
      if (attempt === 400) throw new Error('ours did not load');
      await delay(25);
    }
    const page = input(cdp);
    for (const [step, what, selector] of [
      ['Tab', 'the focused trigger', '[data-slot=select-trigger]'],
      ['ArrowDown', 'the highlighted option', '[role=option][data-highlighted]'],
    ]) {
      await page.key(step);
      await delay(300);
      const outline = await evaluate(cdp, `(({ outlineStyle, outlineWidth }) =>
        outlineStyle + ' ' + outlineWidth)(getComputedStyle(document.querySelector('${selector}')))`);
      if (outline !== 'solid 2px') differences.push(`forced colours, ${what}: outline ${outline}`);
    }
  });
  return { steps: 2, differences };
}

try {
  const runs = [['keys', keys], ['pointer', pointer]].flatMap(([name, steps]) =>
    [['false', 'ltr'], ['true', 'ltr'], ['true', 'rtl']].map(([align, dir]) => () => run(name, steps, align, dir)));
  runs.push(() => run('long', long, 'false', 'ltr', 'long'), () => run('long', long, 'true', 'ltr', 'long'),
    () => run('arrows', arrows, 'true', 'ltr', 'long'));
  // A canvas has no computed outline to read.
  if (!CANVAS) runs.push(forced);
  const done = [];
  await Promise.all(Array.from({ length: BESIDE }, async () => {
    for (let next = runs.shift(); next; next = runs.shift()) done.push(await next());
  }));
  const differences = done.flatMap(one => one.differences);
  if (CANVAS) {
    console.log('not compared in WebGPU: the outline with forced colours, which a canvas has no style to read; '
      + 'the opening and closing motion, which verify-motion.mjs compares');
  }
  for (const line of differences) console.error(line);
  const steps = done.reduce((sum, one) => sum + one.steps, 0);
  if (differences.length) {
    console.error(`${differences.length} differences in ${steps} steps`);
    process.exitCode = 1;
  } else {
    console.log(CANVAS ? `The same state on both after each of ${steps} steps, ours on the canvas`
      : `The same state on both after each of ${steps - 2} steps; ours is outlined with forced colours`);
  }
} finally {
  closeServer();
}
