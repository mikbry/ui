// One script of keys and pointer input on a Slider, with its state after every
// step.
//
//   node verify-slider-behaviour.mjs reference
//   node verify-slider-behaviour.mjs dom
//   node verify-slider-behaviour.mjs canvas
//
// "reference" prints the states of the reference and fails if a second run
// differs. "dom" and "canvas" run the same on ours and fail on any difference
// from the reference, but for the start value off its step, which ours snaps.
// Needs Chrome and a build (build.sh). The pages are the `slider-placed` ones.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_STILL } from './canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const origin = `http://127.0.0.1:${port}`;
// The steps before the first key of the case whose start value is off its step.
const OFF_GRID = ['keys step 10 off the grid | 0 start |', 'keys step 10 off the grid | 1 key Tab |'];
// Browsers at once.
const BESIDE = 3;
const SIDES = {
  reference: { path: 'viewer-reference/index.html', thumb: '[data-placed] [data-slot=slider-thumb]' },
  dom: { path: 'mikui.html', thumb: '[data-placed] [data-slot=slider-thumb]' },
  canvas: { path: 'webgpu.html' },
};
// The canvas's parts in the page's coordinates, and its accessible sliders.
const CANVAS = `import('./pkg-canvas/shadcn_parity.js').then(m => {
  const canvas = document.querySelector('canvas');
  const origin = canvas.getBoundingClientRect();
  const [slider] = JSON.parse(m.debug_painted_sliders());
  const rect = ({ box: [x, y, width, height] }) => ({ x: x + origin.x, y: y + origin.y, width, height });
  const inputs = [...document.querySelectorAll('input[data-mikui-canvas-slider]')];
  return { canvas, slider, inputs, control: rect(slider.control), thumbs: slider.thumbs.map(rect) };
})`;

// Runs in the page: what a user or a screen reader can tell about the Slider.
function state(selector) {
  const thumbs = [...document.querySelectorAll(selector)];
  const inputs = thumbs.map(thumb => thumb.querySelector('input'));
  const active = document.activeElement;
  const focused = inputs.indexOf(active);
  return {
    values: inputs.map(input => Number(input.getAttribute('aria-valuenow'))),
    focus: focused >= 0 ? focused : active.dataset.stop ?? active.tagName.toLowerCase(),
    // The thumb a pointer meets at the middle of each thumb.
    top: thumbs.map(thumb => {
      const box = thumb.getBoundingClientRect();
      const found = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
      return thumbs.indexOf(found?.closest(selector));
    }),
    text: inputs.map(input => input.getAttribute('aria-valuetext')),
  };
}

// The same for the canvas, from what it painted and what it tells a screen
// reader.
const canvasState = `${CANVAS}.then(({ canvas, slider, inputs }) => {
  const active = document.activeElement;
  const focused = slider.thumbs.findIndex(thumb => thumb.focused);
  const inside = active === canvas || inputs.includes(active);
  return {
    values: inputs.map(input => Number(input.value)),
    focus: inside ? (focused >= 0 ? focused : 'body') : active.dataset.stop ?? active.tagName.toLowerCase(),
    top: slider.top,
    text: inputs.map(input => input.getAttribute('aria-valuetext')),
  };
})`;

// Runs in the page: the point of a target.
//   { thumb, off }      the middle of a thumb, moved by `off` pixels
//   { value, off }      where the middle of a thumb with that value is
//   { beyond, cross }   `beyond` pixels past the end (negative: the start),
//                       `cross` pixels beside the middle line
function locate({ control, thumbs }, scale, target) {
  const middle = box => ({ x: box.x + box.width / 2, y: box.y + box.height / 2 });
  const [dx, dy] = target.off ?? [0, 0];
  if (target.thumb !== undefined) {
    const { x, y } = middle(thumbs[target.thumb]);
    return { x: x + dx, y: y + dy };
  }
  const size = thumbs[0];
  const { x, y } = middle(control);
  const vertical = scale.orientation === 'vertical';
  const length = vertical ? control.height : control.width;
  const thumb = vertical ? size.height : size.width;
  // Along the scale, from the middle of the control, towards the maximum.
  const along = target.beyond === undefined
    ? (length - thumb) * ((target.value - scale.min) / (scale.max - scale.min) - 0.5)
    : Math.sign(target.beyond) * length / 2 + target.beyond;
  const cross = target.cross ?? 0;
  if (vertical) return { x: x + cross + dx, y: y - along + dy };
  return { x: x + (scale.dir === 'rtl' ? -along : along) + dx, y: y + cross + dy };
}

const KEYS = {
  Tab: 9, PageUp: 33, PageDown: 34, End: 35, Home: 36, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40,
};

function input(cdp, side, scale) {
  let at = { x: 4, y: 4 };
  let held = 0;
  const boxes = side.thumb === undefined ? CANVAS : `Promise.resolve((selector => {
    const thumbs = [...document.querySelectorAll(selector)];
    return { control: thumbs[0].parentElement.getBoundingClientRect(),
      thumbs: thumbs.map(thumb => thumb.getBoundingClientRect()) };
  })(${JSON.stringify(side.thumb)}))`;
  const point = target => evaluate(cdp,
    `${boxes}.then(found => (${locate})(found, ...${JSON.stringify([scale, target])}))`, { awaitPromise: true });
  const mouse = (type, extra) => cdp.send('Input.dispatchMouseEvent', { type, ...at, ...extra });
  // In small steps, as a hand moves.
  const move = async target => {
    const from = at, to = await point(target);
    for (let step = 1; step <= 4; step++) {
      at = { x: from.x + (to.x - from.x) * step / 4, y: from.y + (to.y - from.y) * step / 4 };
      await mouse('mouseMoved', { button: held ? 'left' : 'none', buttons: held });
    }
  };
  return {
    move,
    down: async target => {
      await move(target);
      held = 1;
      await mouse('mousePressed', { button: 'left', buttons: 1, clickCount: 1 });
    },
    up: async () => {
      held = 0;
      await mouse('mouseReleased', { button: 'left', buttons: 0, clickCount: 1 });
    },
    key: async (name, modifiers = 0) => {
      for (const type of ['keyDown', 'keyUp']) {
        await cdp.send('Input.dispatchKeyEvent', { type, key: name, code: name, windowsVirtualKeyCode: KEYS[name], modifiers });
      }
    },
  };
}

// Each step is a name and what it does.
const key = name => [`key ${name}`, page => page.key(name)];
const shift = name => [`key Shift+${name}`, page => page.key(name, 8)];
const said = target => Object.entries(target).map(([name, value]) => `${name} ${value}`).join(', ');
const down = target => [`press ${said(target)}`, page => page.down(target)];
const to = target => [`drag to ${said(target)}`, page => page.move(target)];
const up = ['release', page => page.up()];
const click = target => [down(target), up];

const drag = (from, ...through) => [down(from), ...through.map(to), up];
const tab = key('Tab');

// Every key on the thumb that has the focus, ending where it began if nothing
// holds it back.
const eachKey = ['ArrowRight', 'ArrowLeft', 'ArrowUp', 'ArrowDown'].flatMap(name => [key(name), shift(name)])
  .concat(['PageUp', 'PageDown', 'End', 'Home'].map(key));
// The same against both ends.
const atEnds = [key('End'), key('ArrowRight'), key('ArrowUp'), shift('ArrowRight'), key('PageUp'),
  key('Home'), key('ArrowLeft'), key('ArrowDown'), shift('ArrowLeft'), key('PageDown')];

const horizontal = { orientation: 'horizontal', dir: 'ltr', min: 0, max: 100, step: 1, disabled: false };
const layouts = ['horizontal', 'vertical'].flatMap(orientation => ['ltr', 'rtl'].map(dir => ({ orientation, dir })));
const layoutName = ({ orientation, dir }) => `${orientation} ${dir}`;

const CASES = [
  // Collisions: the pointer is not let go on the way there and back.
  { name: 'push one', values: [25, 50], steps: drag({ thumb: 0 }, { value: 70 }, { value: 90 }, { value: 40 }, { value: 25 }) },
  { name: 'push one down', values: [25, 50], steps: drag({ thumb: 1 }, { value: 10 }, { value: 40 }, { value: 50 }) },
  { name: 'push two', values: [10, 30, 50], steps: drag({ thumb: 0 }, { value: 40 }, { value: 80 }, { value: 20 }, { value: 0 }) },
  { name: 'push two down', values: [50, 70, 90], steps: drag({ thumb: 2 }, { value: 60 }, { value: 20 }, { value: 80 }, { value: 100 }) },
  // Presses.
  { name: 'press off the middle of a thumb', values: [50], steps: [...click({ thumb: 0, off: [4, 0] }), ...click({ thumb: 0, off: [0, 4] })] },
  { name: 'press around a thumb', values: [50], steps: [...click({ thumb: 0, off: [11, 0] }), ...click({ thumb: 0, off: [-11, 0] }), ...click({ thumb: 0, off: [0, 11] })] },
  { name: 'press past the hit area', values: [50], steps: [...click({ thumb: 0, off: [16, 0] })] },
  { name: 'press the middle between two', values: [25, 75], steps: click({ value: 50 }) },
  { name: 'press below the middle between two', values: [25, 75], steps: click({ value: 49 }) },
  ...[[50, 50], [0, 0], [100, 100], [50, 50, 50]].flatMap(values => [
    { name: `equal ${values}, pressed and dragged down`, values, steps: drag({ value: values[0] }, { value: values[0] - 20 }) },
    { name: `equal ${values}, pressed and dragged up`, values, steps: drag({ value: values[0] }, { value: values[0] + 20 }) },
  ]),
  { name: 'equal, pressed beside them', values: [50, 50], steps: [...click({ value: 20 }), ...click({ value: 80 })] },
  { name: 'which lies on top after a drag', values: [30, 70], steps: [...drag({ thumb: 0 }, { value: 70 }), ...drag({ value: 70 }, { value: 40 })] },
  // Drags past the ends, the thumb held off its middle.
  ...layouts.map(layout => ({
    name: `drag ${layoutName(layout)}`, ...layout, values: [50],
    steps: drag({ thumb: 0, off: [4, 4] }, { value: 80 }, { beyond: 100 }, { beyond: -100 }, { value: 30, cross: 200 }, { value: 60, cross: -200 }),
  })),
  { name: 'drag from the track', values: [50], steps: drag({ value: 20 }, { beyond: 100 }, { value: 35, cross: 300 }) },
  { name: 'drag with step 10', values: [50], step: 10, steps: drag({ thumb: 0 }, { value: 54 }, { value: 56 }, { value: 4 }) },
  // Keys.
  ...layouts.map(layout => ({ name: `keys ${layoutName(layout)}`, ...layout, values: [50], steps: [tab, ...eachKey, ...atEnds] })),
  ...layouts.map(layout => ({
    name: `keys two thumbs ${layoutName(layout)}`, ...layout, values: [30, 70],
    steps: [tab, ...eachKey, tab, ...eachKey],
  })),
  { name: 'keys three thumbs', values: [20, 50, 80], steps: [tab, ...eachKey, tab, ...eachKey, tab, ...eachKey] },
  { name: 'keys against a neighbour', values: [40, 45], step: 5,
    steps: [tab, key('ArrowRight'), key('ArrowRight'), shift('ArrowRight'), key('PageUp'), key('End'), tab, key('ArrowLeft'), key('PageDown'), key('Home'), key('ArrowRight')] },
  { name: 'keys against two neighbours', values: [10, 20, 30], step: 10,
    steps: [tab, shift('ArrowRight'), key('PageUp'), tab, tab, key('PageDown'), shift('ArrowLeft')] },
  ...[5, 10].map(step => ({ name: `keys step ${step}`, values: [50], step, steps: [tab, ...eachKey] })),
  { name: 'keys step 10 off the grid', values: [33], step: 10, steps: [tab, key('ArrowRight'), key('ArrowLeft'), key('PageUp')] },
  { name: 'keys step 0.1', values: [0.3, 0.7], step: 0.1, max: 1, steps: [tab, ...eachKey] },
  { name: 'keys min and max', values: [0], min: -50, max: 50, step: 5, steps: [tab, ...eachKey] },
  // Tab stops.
  { name: 'tab stops two', values: [25, 75], steps: [tab, tab, tab, shift('Tab'), shift('Tab'), shift('Tab')] },
  { name: 'tab stops three', values: [10, 20, 70], steps: [tab, tab, tab, tab, shift('Tab')] },
  { name: 'tab after a press', values: [25, 75], steps: [...click({ thumb: 1 }), tab, shift('Tab'), shift('Tab')] },
  { name: 'keys after a press on the track', values: [25, 75], steps: [...click({ value: 60 }), key('ArrowRight')] },
  { name: 'disabled', values: [25, 50], disabled: true,
    steps: [...click({ value: 70 }), ...drag({ thumb: 0 }, { value: 40 }), tab, key('ArrowRight'), tab] },
];

async function walk(side, scale, cdp) {
  const query = new URLSearchParams({
    component: 'slider-placed', theme: 'light', lang: scale.dir === 'ltr' ? 'en' : 'ar', values: scale.values.join(),
    ...Object.fromEntries(['orientation', 'min', 'max', 'step', 'disabled'].map(name => [name, scale[name]])),
  });
  const url = `${origin}/${side.path}?${query}`;
  await cdp.send('Page.navigate', { url: 'about:blank' });
  await cdp.send('Page.navigate', { url });
  const loaded = `location.href === ${JSON.stringify(url)} && document.documentElement?.dataset.smoke === 'pass'`;
  for (let attempt = 0; !await evaluate(cdp, loaded).catch(() => false); attempt++) {
    if (attempt === 1200) throw new Error(`${url} did not load`);
    await delay(25);
  }
  const canvas = side.thumb === undefined;
  const settle = async () => {
    if (canvas) await evaluate(cdp, CANVAS_STILL, { awaitPromise: true });
    await evaluate(cdp, 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))', { awaitPromise: true });
    await evaluate(cdp, 'Promise.all(document.getAnimations().map(a => a.finished.catch(() => {})))', { awaitPromise: true });
    await evaluate(cdp, 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))', { awaitPromise: true });
  };
  // A stop before and after the Slider, for Tab to reach.
  await evaluate(cdp, `for (const [stop, where] of [['before', 'beforebegin'], ['after', 'afterend']]) {
    const button = document.createElement('button');
    button.dataset.stop = stop;
    button.textContent = stop;
    Object.assign(button.style, { position: 'fixed', right: '0', top: stop === 'before' ? '0' : '40px' });
    const around = document.querySelector('[data-placed]') ?? document.querySelector('canvas');
    // Past the canvas's accessible elements, which follow it.
    if (around.tagName === 'CANVAS' && stop === 'after') document.body.append(button);
    else around.insertAdjacentElement(where, button);
  }
  document.querySelector('[data-stop=before]').focus();`);
  await settle();
  const page = input(cdp, side, scale);
  const read = () => canvas ? evaluate(cdp, canvasState, { awaitPromise: true })
    : evaluate(cdp, `(${state})(${JSON.stringify(side.thumb)})`);
  const states = [['start', await read()]];
  for (const [name, step] of scale.steps) {
    await step(page);
    await settle();
    states.push([name, await read()]);
  }
  return states;
}

// The states of every case, in the order of the cases.
async function run(side) {
  const found = new Array(CASES.length);
  let next = 0;
  await Promise.all(Array.from({ length: BESIDE }, () => withPage(`${origin}/${side.path}?component=slider-placed`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    while (next < CASES.length) {
      const i = next++;
      found[i] = await walk(side, { ...horizontal, ...CASES[i] }, cdp);
    }
  })));
  return found.flatMap((states, i) => states.map(([step, read], n) =>
    `${CASES[i].name} | ${n} ${step} | ${JSON.stringify(read)}`));
}

// The reference keeps that start value, 33 with step 10, where ours snaps it to
// 30. Ours is expected to show the reference's state with 30 in its place.
function snapped(line) {
  const at = line.lastIndexOf(' | ') + 3;
  const read = JSON.parse(line.slice(at));
  assert.deepEqual(read.values, [33], `the reference no longer keeps 33: ${line}`);
  read.values = [30];
  read.text = read.text.map(text => text?.replace('33', '30') ?? null);
  return line.slice(0, at) + JSON.stringify(read);
}

const side = process.argv[2];
if (!Object.hasOwn(SIDES, side)) throw new Error('usage: node verify-slider-behaviour.mjs reference|dom|canvas');
try {
  const first = await run(SIDES.reference);
  const second = await run(SIDES[side]);
  if (side === 'reference') for (const line of first) console.log(line);
  const ours = side !== 'reference';
  const offGrid = first.map(line => ours && OFF_GRID.some(step => line.startsWith(step)));
  if (ours) assert.equal(offGrid.filter(Boolean).length, OFF_GRID.length, 'the case off its step is missing');
  const expected = first.map((line, i) => offGrid[i] ? snapped(line) : line);
  const differing = expected.map((line, i) => [line, second[i]]).filter(([want, got]) => want !== got);
  if (differing.length || first.length !== second.length) {
    for (const [want, got] of differing) console.error(`${ours ? 'expected' : 'reference'}: ${want}\n${ours ? 'ours    ' : 'again   '}: ${got}`);
    console.error(`${differing.length} of ${first.length} states differ`);
    process.exitCode = 1;
  } else if (side === 'reference') {
    console.log(`Two runs agree on ${first.length} states of ${CASES.length} cases`);
  } else {
    for (const i of offGrid.keys()) {
      if (offGrid[i]) console.log(`differs as expected, the start off its step:\n  reference ${first[i]}\n  ours      ${second[i]}`);
    }
    const same = offGrid.filter(known => !known).length;
    console.log(`Ours matches the reference on ${same} of ${first.length} states of ${CASES.length} cases`);
  }
} finally {
  closeServer();
}
