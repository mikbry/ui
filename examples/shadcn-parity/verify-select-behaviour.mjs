// One script of keys and pointer input on the reference's Select and on ours,
// with the state of both compared after every step.
//
//   node verify-select-behaviour.mjs
//
// Needs Chrome and a build (build.sh). Both pages are the `select-placed` one:
// a single Select in the middle of the window.
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const origin = `http://127.0.0.1:${port}`;
// Runs at once, of two browsers each: more make the pages too slow to compare.
const BESIDE = 4;
const PAGES = { reference: 'viewer-reference/index.html', ours: 'mikui.html' };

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

const KEYS = {
  ArrowDown: { code: 'ArrowDown', vk: 40 }, ArrowUp: { code: 'ArrowUp', vk: 38 },
  Home: { code: 'Home', vk: 36 }, End: { code: 'End', vk: 35 }, Escape: { code: 'Escape', vk: 27 },
  Enter: { code: 'Enter', vk: 13, text: '\r' }, ' ': { code: 'Space', vk: 32, text: ' ' },
  Tab: { code: 'Tab', vk: 9 },
};

function input(cdp) {
  const key = async (name, modifiers = 0) => {
    const { code, vk, text } = KEYS[name]
      ?? { code: `Key${name.toUpperCase()}`, vk: name.toUpperCase().charCodeAt(0), text: name };
    const event = { key: name, code, windowsVirtualKeyCode: vk, modifiers };
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', ...event, ...(text && { text }) });
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', ...event });
  };
  // The middle of the trigger, of an option by its label, or the page's corner.
  const point = target => target === 'outside' ? { x: 4, y: 4 } : evaluate(cdp, `(() => {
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
    const to = await evaluate(cdp, `(() => {
      const box = document.querySelector('[data-slot=select-scroll-${arrow}-button]').getBoundingClientRect();
      return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
    })()`);
    for (const offset of [-2, 0]) {
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: to.x + offset, y: to.y });
    }
    at = to;
    await delay(milliseconds);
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
    press: async target => { await move(target); await down(); await up(); },
    wait: delay,
  };
}

// Each step is a name and what it does.
const key = name => [`key ${name === ' ' ? 'Space' : name}`, page => page.key(name)];
const press = target => [`press ${target}`, page => page.press(target)];
const hover = target => [`pointer to ${target}`, page => page.move(target)];
const shiftTab = ['key Shift+Tab', page => page.shiftTab()];
// Long enough for typeahead to start anew.
const pause = ['pause', page => page.wait(800)];

// Two letters that are still one search.
const slowly = ['keys b, then r after 500 ms', async page => {
  await page.key('b');
  await page.wait(500);
  await page.key('r');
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

async function run(name, steps, align, dir, list = 'groups') {
  const query = new URLSearchParams({
    component: 'select-placed', theme: 'light', lang: dir === 'ltr' ? 'en' : 'ar', list, align,
  });
  const found = {};
  await Promise.all(Object.entries(PAGES).map(([side, path]) => withPage(`${origin}/${path}?${query}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    for (let attempt = 0; !await evaluate(cdp, `document.documentElement?.dataset.smoke === 'pass'`); attempt++) {
      if (attempt === 400) throw new Error(`${side} did not load`);
      await delay(25);
    }
    await evaluate(cdp, `Object.assign(document.querySelector('[data-placed]').style,
      { top: '300px', left: '500px' })`);
    // A stop before and after the Select, for Tab to reach.
    await evaluate(cdp, `for (const [stop, where] of [['before', 'beforebegin'], ['after', 'afterend']]) {
      const button = document.createElement('button');
      button.dataset.stop = stop;
      button.textContent = stop;
      document.querySelector('[data-placed]').insertAdjacentElement(where, button);
    }`);
    const page = input(cdp);
    const states = [];
    for (const [, step] of steps) {
      await step(page);
      // The panel opens, moves the focus and closes a moment later.
      await delay(Number(process.env.STEP_MS ?? 300));
      // A busy machine can still be animating.
      await evaluate(cdp, 'Promise.all(document.getAnimations().map(a => a.finished.catch(() => {})))',
        { awaitPromise: true });
      states.push(await evaluate(cdp, `(${state})()`));
    }
    found[side] = states;
  })));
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
    () => run('arrows', arrows, 'true', 'ltr', 'long'), forced);
  const done = [];
  await Promise.all(Array.from({ length: BESIDE }, async () => {
    for (let next = runs.shift(); next; next = runs.shift()) done.push(await next());
  }));
  const differences = done.flatMap(one => one.differences);
  for (const line of differences) console.error(line);
  const steps = done.reduce((sum, one) => sum + one.steps, 0);
  if (differences.length) {
    console.error(`${differences.length} differences in ${steps} steps`);
    process.exitCode = 1;
  } else {
    console.log(`The same state on both after each of ${steps - 2} steps; ours is outlined with forced colours`);
  }
} finally {
  closeServer();
}
