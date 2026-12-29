// Every stored cell of the Slider on the WebGPU page of its specimens, reached
// with real pointer and keyboard input, linear and direct, at one and two
// device pixels to a CSS pixel.
//
// Compared: the boxes of the parts and of the thumb's hit area; what the painter
// was given for each, with the measured colours as CSS composes them, the
// control's opacity over all of it; and pixels, with the reference's page in the
// same state. A state with a ring of its own ("ring" in the spec) is compared
// with the state whose ring it takes.
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_BACKDROP, CANVAS_STILL, trackMessagePaint } from './canvas-paint.mjs';
import { evaluate, withPage } from './measure-input-text.mjs';
import { adapterKind } from './viewer-results.mjs';
import { cellValues, drive, expand, fill } from './measured/measure.mjs';
import { apart, bytes, over, parse, settle, shadows, steps, wanted } from './measured/verify-canvas.mjs';
import { cornerAgrees } from './slider-corner.mjs';

const BOX = 0.05;
// How far, in 8 bits, a colour may be from what CSS shows.
const PAINTED = 1;
const PIXEL = 1;
const SCALES = [1, 2];
const MODES = [
  { name: 'linear', query: '', linear: true },
  { name: 'direct', query: '&canvasRenderMode=direct', linear: false },
];
const SIDES = ['x', 'y', 'width', 'height'];
// The pixels of a specimen, from its root: the thumb's surroundings and the two
// halves of the track.
const MARGIN = 8;

const CORNER = "the range's end, corner";
// At one device pixel to a CSS pixel the track's edge crosses a corner's pixel,
// and a linear target mixes such a pixel lighter than the page does.
const onEdge = (name, mode, scale) => name.startsWith(CORNER) && mode.linear && scale === 1;
// The two corners of the end that the range shares with the track, which the
// track clips round: the points furthest into them.
function corners(track, range, vertical) {
  const [along, length] = vertical ? ['y', 'height'] : ['x', 'width'];
  const [across, size] = vertical ? ['x', 'width'] : ['y', 'height'];
  const atStart = Math.abs(range[along] - track[along]) <= BOX;
  const end = atStart ? range[along] + 0.25 : range[along] + range[length] - 0.25;
  return [range[across] + 0.25, range[across] + range[size] - 0.25]
    .map(side => vertical ? [side, end] : [end, side]);
}

// Where pixels are compared, from the root: the thumb, its ring beside the
// track and over each half of it, the halves themselves and the range's end.
function spots({ 'slider/thumb': thumb, 'slider/track': track, 'slider/range': range }, vertical) {
  const middle = box => [box.x + box.width / 2, box.y + box.height / 2];
  const [x, y] = middle(thumb.box);
  const [rx, ry] = middle(range.box);
  const { x: left, y: top, width, height } = thumb.box;
  return {
    'the thumb': [x, y],
    'the ring beside the track': vertical ? [left - 1.5, y] : [x, top - 1.5],
    'the ring before': vertical ? [x, top - 1.5] : [left - 1.5, y],
    'the ring after': vertical ? [x, top + height + 1.5] : [left + width + 1.5, y],
    'the range': [rx, ry],
    'the track': [2 * x - rx, 2 * y - ry],
    ...Object.fromEntries(corners(track.box, range.box, vertical)
      .map((at, i) => [`${CORNER} ${i + 1}`, at])),
  };
}

const picked = (at, clip, scale, points) => `Object.fromEntries(Object.entries(${JSON.stringify(points)}).map(([name, [x, y]]) => {
  const i = 4 * (Math.floor((${at.y} + y - ${clip.y}) * ${scale}) * image.width + Math.floor((${at.x} + x - ${clip.x}) * ${scale}));
  return [name, [image.data[i] / 255, image.data[i + 1] / 255, image.data[i + 2] / 255]];
}))`;

const around = ({ x, y, width, height }) => ({
  x: Math.floor(x) - MARGIN, y: Math.floor(y) - MARGIN,
  width: Math.ceil(width) + 2 * MARGIN, height: Math.ceil(height) + 2 * MARGIN,
});

async function size(cdp, scale) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 1600, deviceScaleFactor: scale, mobile: false });
  await cdp.send('Emulation.setEmulatedMedia', { features: [
    { name: 'prefers-reduced-motion', value: 'no-preference' },
    { name: 'prefers-color-scheme', value: 'light' },
  ] });
  await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
}

// Until no transition runs: one can start a frame or more after the input.
const ENDED = `(async () => {
  for (;;) {
    await ${settle};
    const running = document.getAnimations().filter(a => a instanceof CSSTransition && a.playState !== 'finished');
    if (!running.length) return;
    await Promise.allSettled(running.map(a => a.finished));
  }
})()`;

// A screenshot with the state held and the thumb's ring still, before it and
// after. A capture beyond the viewport would resize the page, which drops the
// hover while the picture is drawn: the specimens are all inside it.
async function stillShot(cdp, thumb, holds, clip) {
  const look = () => evaluate(cdp, `(async () => {
    await ${settle};
    return (${JSON.stringify(holds)}).every(([s, state, expected]) => document.querySelector(s).matches(state) === expected)
      && !document.getAnimations().some(a => a.playState !== 'finished')
      && getComputedStyle(document.querySelector(${JSON.stringify(thumb)})).boxShadow;
  })()`, { awaitPromise: true });
  for (let attempt = 0; attempt < 10; attempt++) {
    await evaluate(cdp, ENDED, { awaitPromise: true });
    const before = await look();
    const { data } = await cdp.send('Page.captureScreenshot', { clip: { ...clip, scale: 1 } });
    if (before !== false && await look() === before) return data;
  }
  throw new Error(`the reference: ${thumb} never held its state still`);
}

async function readReference(url, spec, instances, scale, state, read) {
  const root = spec.parts['slider/root'].selector;
  await withPage(url, async cdp => {
    await size(cdp, scale);
    await evaluate(cdp, `document.fonts.ready.then(() => ${settle})`, { awaitPromise: true });
    [read.backdrop] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    const list = instances.filter(instance => !instance.unreachable(state)).map(instance => ({
      ...instance,
      pointer: fill(spec.drive.pointer, { specimen: instance.specimen }),
      focus: fill(spec.drive.focus, { specimen: instance.specimen }),
    }));
    const missed = await drive(cdp, evaluate, state, list, async (instance, holds) => {
      const box = await evaluate(cdp, `(() => {
        const box = document.querySelector(${JSON.stringify(fill(root, { specimen: instance.specimen }))}).getBoundingClientRect();
        return { x: box.x + scrollX, y: box.y + scrollY, width: box.width, height: box.height };
      })()`);
      const clip = around(box);
      const data = await stillShot(cdp, instance.pointer, holds, clip);
      read.pixels.set(`${scale} ${state} ${instance.id}`, await evaluate(cdp, `(async () => {
        const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
        const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
        context.drawImage(bitmap, 0, 0);
        const image = context.getImageData(0, 0, bitmap.width, bitmap.height);
        return ${picked(box, clip, scale, instance.spots)};
      })()`, { awaitPromise: true }));
    });
    if (missed.length) throw new Error(`${url}: ${state} never reached ${missed[0].id}`);
  }, { coldStart: true, scale });
}

const mouse = (cdp, type, at, extra = {}) => cdp.send('Input.dispatchMouseEvent', { type, ...at, ...extra });
const away = { x: 1, y: 1 };
const held = { button: 'left', buttons: 1 };
async function tab(cdp) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
  }
}

// Calls `read` with each instance and its parts while `state` holds.
async function driveCanvas(cdp, state, instances, report, missing, read) {
  const sliders = async () => {
    await evaluate(cdp, CANVAS_STILL, { awaitPromise: true });
    return new Map((await report()).map(slider => [slider.label, slider]));
  };
  const origin = await evaluate(cdp, `(() => {
    const box = document.querySelector('canvas').getBoundingClientRect();
    return { x: box.x + scrollX, y: box.y + scrollY };
  })()`);
  const rest = await sliders();
  const centre = ({ thumbs: [{ box: [x, y, width, height] }] }) => ({ x: origin.x + x + width / 2, y: origin.y + y + height / 2 });
  const reachable = instances.filter(instance => !instance.unreachable(state)).filter(instance => {
    if (!rest.has(instance.id)) missing(instance, 'no slider');
    return rest.has(instance.id);
  });
  await mouse(cdp, 'mouseMoved', away);
  if (state === 'focus') {
    const left = new Map(reachable.map(instance => [instance.id, instance]));
    await evaluate(cdp, `document.querySelector('canvas').focus()`);
    for (let step = 0; step <= 2 * rest.size && left.size; step++) {
      const now = await sliders();
      const slider = [...now.values()].find(slider => slider.thumbs[0].focused);
      const instance = slider && left.get(slider.label);
      if (instance) {
        await read(instance, slider, origin);
        left.delete(instance.id);
      }
      await tab(cdp);
    }
    for (const instance of left.values()) missing(instance, 'never focused');
    return;
  }
  for (const instance of reachable) {
    if (state === 'rest') {
      await read(instance, (await sliders()).get(instance.id), origin);
      continue;
    }
    const point = centre(rest.get(instance.id));
    await mouse(cdp, 'mouseMoved', point);
    let end = point;
    if (state.startsWith('pressed')) {
      await mouse(cdp, 'mousePressed', point, { ...held, clickCount: 1 });
      if (state === 'pressed-away') {
        end = { x: point.x + instance.away[0], y: point.y + instance.away[1] };
        await mouse(cdp, 'mouseMoved', end, held);
      }
    }
    await read(instance, (await sliders()).get(instance.id), origin);
    if (state.startsWith('pressed')) await mouse(cdp, 'mouseReleased', end, { button: 'left', clickCount: 1 });
    await mouse(cdp, 'mouseMoved', away);
    // A click on the empty corner takes the focus a press gave.
    const corner = { x: origin.x + 2, y: origin.y + 2 };
    await mouse(cdp, 'mouseMoved', corner);
    await mouse(cdp, 'mousePressed', corner, { ...held, clickCount: 1 });
    await mouse(cdp, 'mouseReleased', corner, { button: 'left', clickCount: 1 });
  }
}

// What the painter was given for one Slider against the cell of each part.
function compareParts(differ, cells, slider, { backdrop, mode, colors }) {
  const { style } = cells['slider/control'];
  const opacity = Number(style.opacity);
  const color = value => colors.get(wanted(value));
  const [left, top] = slider.root.box;
  const box = (part, what, [x, y, width, height], expected) => [x - left, y - top, width, height].forEach((value, i) => {
    const want = expected[SIDES[i]];
    if (!(Math.abs(value - want) <= BOX)) differ(part, `${what} ${SIDES[i]}`, want, Number(value.toFixed(3)));
  });
  const parts = {
    'slider/root': slider.root, 'slider/control': slider.control, 'slider/track': slider.track,
    'slider/range': slider.range, 'slider/thumb': slider.thumbs[0],
  };
  for (const [id, part] of Object.entries(parts)) box(id, 'box', part.box, cells[id].box);
  const [hit] = slider.thumbs[0].hits;
  if (slider.thumbs[0].hits.length !== 1) differ('slider/hit-area', 'hit rects', 1, slider.thumbs[0].hits.length);
  else box('slider/hit-area', 'box', hit, cells['slider/hit-area'].box);

  // The control's opacity is that of all it holds, as one picture.
  const group = seen => opacity === 1 ? seen : over([...seen, opacity], backdrop);
  const paint = (part, what, ink, expected, under, painted) => {
    const seen = over(ink, painted, mode.linear);
    const want = group(over(expected, under));
    if (apart(seen, want) > PAINTED) differ(part, what, `${bytes(want)} on screen`, `${bytes(seen)} from ${ink.map(v => v.toFixed(3))}`);
    return seen;
  };
  const near = (a, b) => a.every((v, i) => Math.abs(v - b[i]) <= BOX);
  const radii = (part, shape, value, extra = 0) => {
    const half = Math.min(shape.rect[2], shape.rect[3]) / 2;
    const want = Math.min(wanted(value) === 'full' ? Infinity : parseFloat(wanted(value)) + extra, half);
    const found = shape.radii?.map(radius => Math.min(radius, half));
    if (!found?.every(radius => Math.abs(radius - want) <= 0.01)) differ(part, 'radius', want, found);
  };

  let under = backdrop, painting = backdrop;
  for (const id of ['slider/track', 'slider/range', 'slider/thumb']) {
    const part = parts[id];
    const { style } = cells[id];
    const own = part.shapes.filter(shape => near(shape.rect, part.box));
    const shape = own.find(shape => shape.fill && shape.fill[3] > 0);
    if (!shape) {
      differ(id, 'fill', wanted(style['background-color']), 'none');
      continue;
    }
    if (shape.layers.length || shape.opacity !== 1) differ(id, 'layer or transform opacity', 'none', shape.opacity);
    radii(id, shape, style['border-top-left-radius']);
    const background = color(style['background-color']);
    const painted = paint(id, 'fill', shape.fill, background, under, painting);
    const width = parseFloat(wanted(style['border-top-width']));
    if (width) {
      const border = own.find(shape => shape.border && shape.border.color[3] > 0)?.border;
      if (!border) differ(id, 'border', wanted(style['border-top-color']), 'none');
      else {
        paint(id, 'border', border.color, color(style['border-top-color']), over(background, under), painted);
        if (Math.abs(border.width - width) > 1e-3) differ(id, 'border width', width, border.width);
      }
    }
    if (id !== 'slider/thumb') [under, painting] = [over(background, under), painted];
  }

  const thumb = slider.thumbs[0];
  const [x, y, width, height] = thumb.box;
  const [ring, ...more] = shadows(cells['slider/thumb'].style['box-shadow']);
  if (more.length) differ('slider/thumb', 'shadows', 1, 1 + more.length);
  // A ring is a disc under the thumb, larger by the spread on every side. What
  // follows it with the same box paints it over the parts it crosses, which the
  // pixels check.
  const rings = thumb.shapes.filter(({ rect, fill }) => fill?.[3] > 0
    && rect[2] > width + 1 && rect[3] > height + 1 && rect[2] < width + 16 && rect[3] < height + 16);
  if (!ring) {
    if (rings.length) differ('slider/thumb', 'ring', 'none', rings[0].fill);
    return;
  }
  const [shape] = rings;
  if (!shape) return differ('slider/thumb', 'ring', wanted(ring.color), 'none');
  if (rings.some(other => !near(other.rect, shape.rect))) differ('slider/thumb', 'ring boxes', shape.rect, rings.map(r => r.rect));
  const spread = parseFloat(ring.spread);
  const expected = [x - spread, y - spread, width + 2 * spread, height + 2 * spread];
  if (!near(shape.rect, expected)) differ('slider/thumb', 'ring box', expected, shape.rect);
  radii('slider/thumb', shape, cells['slider/thumb'].style['border-top-left-radius'], spread);
  paint('slider/thumb', 'ring colour', shape.fill, color(ring.color), backdrop, backdrop);
}

async function readCanvas(url, mode, scale, state, { ids, instances, page, reference, tally, differ, colors }) {
  await withPage(url, async cdp => {
    await size(cdp, scale);
    await cdp.send('Page.enable');
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', {
      source: `if (navigator.gpu) { ${CANVAS_BACKDROP}; (${trackMessagePaint})(); }`,
    });
    const previous = await evaluate(cdp, 'performance.timeOrigin');
    await cdp.send('Page.reload');
    for (const end = Date.now() + 60000; ; await delay(100)) {
      try {
        if (await evaluate(cdp, `performance.timeOrigin !== ${previous} && document.documentElement.dataset.smoke === 'pass'`)) break;
      } catch {} // The page is being replaced.
      if (Date.now() > end) throw new Error(`${url}: the canvas is not ready`);
    }
    await delay(500);
    const info = await evaluate(cdp, `navigator.gpu.requestAdapter().then(({ info: { vendor, architecture, device, description, isFallbackAdapter } }) =>
      ({ vendor, architecture, device, description, isFallbackAdapter }))`, { awaitPromise: true });
    const rounds = adapterKind(info) === 'software';
    const run = body => evaluate(cdp, `(async () => { const api = ${CANVAS_API}; ${body} })()`, { awaitPromise: true });
    if (await run('return api.debug_uses_readable_srgb();') !== mode.linear) throw new Error(`${url}: not drawn in ${mode.name} mode`);
    const root = 'slider/root';
    const missing = (instance, what) => differ(root, `${instance.key(page.states[0])} ${mode.name} ${scale}x`, 'instance', 'driven', what);
    const report = () => run('return JSON.parse(api.debug_painted_sliders());');
    await driveCanvas(cdp, state, instances, report, missing, async (instance, slider, origin) => {
      const key = instance.key(state);
      const at = (part, property, expected, found) => differ(part, `${key} ${mode.name} ${scale}x`, property, expected, found);
      const cells = Object.fromEntries(ids.map(id => [id, instance.cell(id, state)]));
      if (Object.values(cells).some(cell => !cell)) return at(root, 'cell', 'one', 'none');
      compareParts(at, cells, slider, { backdrop: reference.backdrop, mode, colors });
      tally.cells[mode.name].add(`${key} ${scale}`);
      const [x, y, width, height] = slider.root.box;
      const box = { x: origin.x + x, y: origin.y + y, width, height };
      const clip = around(box);
      const found = await evaluate(cdp, `(async () => {
        await window.messagePaintDone();
        const image = await window.readMessagePaint(${clip.x} - scrollX, ${clip.y} - scrollY, ${clip.width}, ${clip.height});
        return ${picked(box, clip, scale, instance.spots)};
      })()`, { awaitPromise: true });
      tally.reads++;
      // The range's colour on screen, the control's opacity over it.
      const opacity = Number(cells['slider/control'].style.opacity);
      const range = over([...over(colors.get(wanted(cells['slider/range'].style['background-color'])), reference.backdrop).slice(0, 3), opacity], reference.backdrop);
      for (const [name, color] of Object.entries(reference.pixels.get(`${scale} ${reference.shownAs(state)} ${instance.id}`))) {
        if (onEdge(name, mode, scale)) continue;
        const difference = apart(color, found[name]);
        tally.pixels++;
        tally.largest[name] = Math.max(tally.largest[name] ?? 0, difference);
        const corner = name.startsWith(CORNER) && !mode.linear && scale === 1
          && cornerAgrees(color, found[name], range, reference.backdrop);
        if (difference > PIXEL && !corner && !(rounds && mode.linear && steps(color, found[name]) <= 0.5)) at(root, `pixel ${name}`, bytes(color), bytes(found[name]));
      }
    });
  }, { coldStart: true, scale });
}

export function canvasCheck({ origin, system, spec, data, page, report }) {
  const ids = Object.keys(spec.parts);
  const parts = Object.fromEntries(ids.map(id => [id, new Map(expand(data.parts[id]))]));
  const tally = { cells: Object.fromEntries(MODES.map(mode => [mode.name, new Set()])), reads: 0, pixels: 0, content: 0, largest: {} };
  const differ = (part, cell, property, expected, found) => report({ component: data.component, part, cell }, 'webgpu', property, expected, found);
  const reachable = axis => page.cells.some(cell => cell.axis === axis && !cell.unreachable);
  const instances = page.axes.filter(reachable).map(axis => {
    const cellOf = state => page.cells.find(c => c.state === state && c.axis === axis);
    const stored = state => {
      let key = cellOf(state).key;
      if (spec.ring && state === 'focus') key = key.replace('state=focus', `state=${spec.ring.as}`);
      if (data.pressed && state === 'pressed') key = key.replace('state=pressed', 'state=hover');
      return key;
    };
    const rest = Object.fromEntries(ids.map(id => [id, parts[id].get(cellOf('rest').key)]));
    return {
      id: fill(spec.verify.node, axis),
      specimen: fill(spec.specimen, axis),
      away: spec.away.find(({ when }) => Object.entries(when).every(([name, value]) => axis[name] === value))?.by,
      release: spec.release,
      unreachable: state => !!cellOf(state).unreachable,
      key: state => cellOf(state).key,
      cell: (id, state) => parts[id].get(stored(state)),
      spots: spots(rest, axis.orientation === 'vertical'),
    };
  });
  const query = `?component=${spec.page}&${new URLSearchParams(page.query)}`;
  const address = fill(system.url, { component: spec.page, ...page.query });
  // The reference shows no ring of its own for a state that takes another's.
  const shownAs = state => state === 'focus' && spec.ring ? spec.ring.as : state;
  const reference = { pixels: new Map(), backdrop: undefined, shownAs };
  const colors = new Map();
  const readers = SCALES.flatMap(scale => [...new Set(page.states.map(shownAs))].map(state => () =>
    readReference(`${origin}/${address}`, spec, instances, scale, state, reference)));
  const parseColors = async () => {
    const used = [...new Set(ids.flatMap(id => [...parts[id].values()].flatMap(({ style }) => [
      wanted(style['background-color']), wanted(style['border-top-color']),
      ...shadows(style['box-shadow'] ?? 'none').map(layer => wanted(layer.color)),
    ])))].filter(color => color !== undefined);
    await withPage(`${origin}/${address}`, async cdp => {
      const found = await evaluate(cdp, `(${parse})(${JSON.stringify(used)})`);
      used.forEach((color, i) => colors.set(color, found[i]));
    }, { coldStart: true });
  };
  const tasks = MODES.flatMap(mode => SCALES.flatMap(scale => page.states.map(state => () => readCanvas(
    `${origin}/webgpu.html${query}${mode.query}`, mode, scale, state,
    { ids, instances, page, reference, tally, differ, colors }))));
  // Measured data that nothing was compared with is not checked by anything.
  const after = () => {
    for (const mode of MODES) {
      for (const key of parts[ids[0]].keys()) {
        const values = cellValues(key);
        if (values.theme !== page.theme || values.dir !== page.dir) continue;
        for (const scale of SCALES) {
          if (!tally.cells[mode.name].has(`${key} ${scale}`)) differ(ids[0], `${key} ${mode.name} ${scale}x`, 'comparisons', 'some', 'none');
        }
      }
    }
    const names = Object.keys(instances[0].spots);
    const edges = MODES.flatMap(mode => SCALES.flatMap(scale => [...tally.cells[mode.name]]
      .filter(key => key.endsWith(` ${scale}`)).flatMap(() => names.filter(name => onEdge(name, mode, scale)))));
    const expected = tally.reads * names.length - edges.length;
    if (tally.pixels !== expected) differ(ids[0], `${page.theme} ${page.dir}`, 'pixels', expected, tally.pixels);
    return tally;
  };
  return { before: [parseColors, ...readers], tasks, after };
}
