// Every stored cell outside a card of a spec with "webgpu" in
// "verify.renderers", on the WebGPU page of its specimens, reached with real
// pointer and keyboard input. "node" is a specimen's id there, and "shapes"
// says what paints each part: the n-th shape of its node, or "hit" for its hit
// rect. The first part is the control's box; a shadow of it is one more shape.
//
// Two things are compared: what the painter was given, with the measured
// values, and a few pixels, with the reference's page in the same state.
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_BACKDROP, trackMessagePaint } from '../canvas-paint.mjs';
import { evaluate, withPage } from '../measure-input-text.mjs';
import { cellValues, drive, expand, fill, layers } from './measure.mjs';

// How far a box may be from the measured one, and a node's from its shape:
// layout may round a node to whole pixels.
const BOX = 0.05;
const NODE = 0.5;
// How far, in 8 bits, a colour may be from what CSS shows.
const PAINTED = 1;
const PIXEL = 1;
const settle = 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))';

// The canvas is either blended in linear light, where its attachment is read,
// or drawn directly, where the screen is read. Only the direct one has layers.
const MODES = [
  { name: 'linear', query: '', linear: true },
  { name: 'direct', query: '&canvasRenderMode=direct', linear: false, only: cell => cell.disabled === 'true' },
];

const decode = v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
const encode = v => v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055;
// `[r, g, b, a]`, each from 0 to 1, over an opaque colour.
const over = ([r, g, b, a], under, linear = false) => [r, g, b].map((v, i) => linear
  ? encode(a * decode(v) + (1 - a) * decode(under[i]))
  : a * v + (1 - a) * under[i]);
const apart = (a, b) => Math.max(...a.map((v, i) => Math.abs(Math.round(v * 255) - Math.round(b[i] * 255))));
const bytes = color => color.map(v => Math.round(v * 255)).join(' ');

// Runs in the page: colours as the browser converts them. The alpha is read
// from the text, which 8 bits of premultiplied colour would lose.
function parse(colors) {
  const context = new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true });
  return colors.map(color => {
    const match = /^(.*?)(?: \/ |, )([\d.]+)\)$/.exec(color);
    const alpha = match && /\/|^rgba/.test(color) ? Number(match[2]) : 1;
    const opaque = alpha === 1 || !match ? color : `${match[1].replace(/^rgba/, 'rgb')})`;
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = opaque;
    context.fillRect(0, 0, 1, 1);
    const data = context.getImageData(0, 0, 1, 1).data;
    return [data[0] / 255, data[1] / 255, data[2] / 255, data[3] === 0 ? 0 : alpha];
  });
}

const wanted = value => value?.token !== undefined || value?.factor !== undefined ? value.value : value;
const shadows = value => value === 'none' ? [] : (Array.isArray(value) ? value : layers(value))
  .filter(l => [l.x, l.y, l.blur, l.spread].some(length => parseFloat(length) !== 0));

// Where pixels are compared, relative to the control's box: none near an edge.
function points(box, child) {
  const left = child.x, right = box.width - child.x - child.width;
  const middle = box.height / 2;
  return {
    'beside the child': [right > left ? box.width - right / 2 : left / 2, middle],
    'the child\'s middle': [child.x + child.width / 2, child.y + child.height / 2],
    'the ring': [-1.5, middle],
    'the background': [-8, middle],
  };
}

// The crop around a box that holds every point.
const around = ({ x, y, width, height }) => ({
  x: Math.floor(x) - 10, y: Math.floor(y) - 6,
  width: Math.ceil(width) + 20, height: Math.ceil(height) + 12,
});

const picked = (box, clip, spots) => `Object.fromEntries(Object.entries(${JSON.stringify(spots)}).map(([name, [x, y]]) => {
  const i = 4 * (Math.floor(${box.y} + y - ${clip.y}) * image.width + Math.floor(${box.x} + x - ${clip.x}));
  return [name, [image.data[i] / 255, image.data[i + 1] / 255, image.data[i + 2] / 255]];
}))`;

async function screenshot(cdp, box, spots) {
  const clip = around(box);
  const { data } = await cdp.send('Page.captureScreenshot', { captureBeyondViewport: true, clip: { ...clip, scale: 1 } });
  return evaluate(cdp, `(async () => {
    const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
    const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
    context.drawImage(bitmap, 0, 0);
    const image = context.getImageData(0, 0, bitmap.width, bitmap.height);
    return ${picked(box, clip, spots)};
  })()`, { awaitPromise: true });
}

async function size(cdp) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 2000, deviceScaleFactor: 1, mobile: false });
  await cdp.send('Emulation.setEmulatedMedia', { features: [
    { name: 'prefers-reduced-motion', value: 'no-preference' },
    { name: 'prefers-color-scheme', value: 'light' },
  ] });
  await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
}

// The reference's pixels and backdrop, by state and specimen.
async function readReference(url, spec, instances, page) {
  const read = { pixels: new Map() };
  await withPage(url, async cdp => {
    await size(cdp);
    await evaluate(cdp, `document.fonts.ready.then(() => ${settle})`, { awaitPromise: true });
    [read.backdrop] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    const list = instances.map(instance => ({
      ...instance,
      pointer: fill(spec.drive.pointer, { specimen: instance.specimen }),
      focus: fill(spec.drive.focus, { specimen: instance.specimen }),
    }));
    for (const state of page.states) {
      const missed = await drive(cdp, evaluate, state, list.filter(i => !i.unreachable(state)), async instance => {
        const box = await evaluate(cdp, `(() => {
          for (const a of document.getAnimations()) if (a instanceof CSSTransition) a.finish();
          const box = document.querySelector(${JSON.stringify(instance.focus)}).getBoundingClientRect();
          return { x: box.x + scrollX, y: box.y + scrollY, width: box.width, height: box.height };
        })()`);
        read.pixels.set(`${state} ${instance.id}`, await screenshot(cdp, box, instance.spots));
      });
      if (missed.length) throw new Error(`${url}: ${state} never reached ${missed[0].id}`);
    }
  });
  return read;
}

const mouse = (cdp, type, { x, y }, extra = {}) => cdp.send('Input.dispatchMouseEvent', { type, x, y, ...extra });
const away = { x: 1, y: 1 };
async function tab(cdp) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
  }
}

// Drives the canvas through `states` and calls `read` with each instance and
// its node's report while the state holds.
async function driveCanvas(cdp, states, instances, report, missing) {
  const nodes = async () => {
    await evaluate(cdp, settle, { awaitPromise: true });
    return new Map((await report()).map(node => [node.props.id, node]));
  };
  const origin = await evaluate(cdp, `(() => {
    const box = document.querySelector('canvas').getBoundingClientRect();
    return { x: box.x + scrollX, y: box.y + scrollY };
  })()`);
  const rest = await nodes();
  const centre = ({ shapes: [{ rect: [x, y, width, height] }] }) =>
    ({ x: origin.x + x + width / 2, y: origin.y + y + height / 2 });
  const found = instances.filter(instance => {
    const node = rest.get(instance.id);
    if (!node?.shapes.length) missing(instance, node ? 'no shape' : 'no node');
    return node?.shapes.length;
  });
  // A click on the canvas's empty corner takes focus from every node.
  const blur = async () => {
    const corner = { x: origin.x + 2, y: origin.y + 2 };
    await mouse(cdp, 'mouseMoved', corner);
    await mouse(cdp, 'mousePressed', corner, { button: 'left', buttons: 1, clickCount: 1 });
    await mouse(cdp, 'mouseReleased', corner, { button: 'left', clickCount: 1 });
  };
  return async read => {
    for (const { state, hover, focus, pressed } of states) {
      const reachable = found.filter(instance => !instance.unreachable(state));
      if (!focus) {
        await blur();
        if ([...(await nodes()).values()].some(node => node.focused)) {
          missing({ id: state, key: () => state }, 'a node kept focus');
        }
      }
      await mouse(cdp, 'mouseMoved', away);
      if (focus) {
        const left = new Map(reachable.map(instance => [instance.id, instance]));
        await evaluate(cdp, `document.querySelector('canvas').focus()`);
        for (let step = 0; step < 3 * found.length && left.size; step++) {
          await tab(cdp);
          let now = await nodes();
          const focused = [...now.values()].find(node => node.focused);
          if (!focused) {
            await evaluate(cdp, `document.querySelector('canvas').focus()`);
            continue;
          }
          const instance = left.get(focused.props.id);
          if (!instance) continue;
          if (hover) {
            await mouse(cdp, 'mouseMoved', centre(focused));
            now = await nodes();
          }
          await read(state, instance, now.get(instance.id), origin);
          await mouse(cdp, 'mouseMoved', away);
          left.delete(instance.id);
        }
        for (const instance of left.values()) missing(instance, `never focused in ${state}`);
        // A disabled control takes no focus.
        for (let step = 0; step <= found.length; step++) {
          await tab(cdp);
          const focused = [...(await nodes()).values()].find(node => node.focused);
          if (focused?.props.disabled) missing({ id: focused.props.id, key: () => focused.props.id }, 'focused while disabled');
        }
        continue;
      }
      if (!hover) {
        const now = await nodes();
        for (const instance of reachable) await read(state, instance, now.get(instance.id), origin);
        continue;
      }
      for (const instance of reachable) {
        const point = centre(rest.get(instance.id));
        await mouse(cdp, 'mouseMoved', point);
        const before = pressed && (await nodes()).get(instance.id).props.checked;
        if (pressed) await mouse(cdp, 'mousePressed', point, { button: 'left', buttons: 1, clickCount: 1 });
        await read(state, instance, (await nodes()).get(instance.id), origin);
        if (pressed) {
          // Released elsewhere, so that nothing is clicked.
          await mouse(cdp, 'mouseMoved', away, { button: 'left', buttons: 1 });
          await mouse(cdp, 'mouseReleased', away, { button: 'left', clickCount: 1 });
          if (before !== (await nodes()).get(instance.id).props.checked) missing(instance, 'toggled by a press');
        }
      }
    }
  };
}

// What the painter was given for one node, against the cell of each part.
function compareReport(differ, spec, cells, node, { backdrop, mode, colors }) {
  const ids = Object.keys(spec.parts);
  const style = cells[ids[0]].style;
  const length = value => parseFloat(wanted(value));
  const color = value => colors.get(wanted(value));
  const opacity = Number(style.opacity);
  const layered = !mode.linear && opacity < 1;
  const [ring, ...more] = shadows(style['box-shadow']);
  if (more.length) differ(ids[0], 'shadows', 1, 1 + more.length);
  const painted = ids.filter(id => spec.verify.shapes[id] !== 'hit');
  const count = painted.length + (ring ? 1 : 0);
  if (node.shapes.length !== count) return differ(ids[0], 'painted shapes', count, node.shapes.length);
  const first = node.shapes[spec.verify.shapes[ids[0]]];
  const [left, top, width, height] = first.rect;

  const box = (part, what, found, expected, tolerance = BOX) => found.forEach((value, i) => {
    if (!(Math.abs(value - expected[i]) <= tolerance)) {
      differ(part, `${what} ${['x', 'y', 'width', 'height'][i]}`, expected[i], Number(value.toFixed(2)));
    }
  });
  // Under a layer the shapes are the enabled look, which the layer then fades.
  const group = seen => layered || opacity === 1 ? seen : over([...seen, opacity], backdrop);
  // What the target shows of a painted colour over an opaque one.
  const shown = (ink, under) => over(ink, under, mode.linear);
  const paint = (part, what, ink, expected, under, painted) => {
    const seen = shown(ink, painted);
    const want = group(over(expected, under));
    if (apart(seen, want) > PAINTED) differ(part, what, `${bytes(want)} on screen`, `${bytes(seen)} from ${ink.map(v => v.toFixed(3))}`);
  };
  const radii = (part, shape, value, [, , width, height], extra = 0) => {
    const half = Math.min(width, height) / 2;
    const want = Math.min(wanted(value) === 'full' ? Infinity : length(value) + extra, half);
    const found = shape.radii?.map(radius => Math.min(radius, half));
    if (!found?.every(radius => Math.abs(radius - want) <= 0.01)) differ(part, 'radius', want, found);
  };
  const faded = (part, shape) => {
    if (shape.opacity !== 1) differ(part, 'transform opacity', 1, shape.opacity);
    if (shape.layers.length !== (layered ? 1 : 0)) differ(part, 'layers', layered ? 1 : 0, shape.layers.length);
    else if (layered) {
      const [{ opacity: found, rect: [x, y, w, h] }] = shape.layers;
      if (Math.abs(found - opacity) > 1e-3) differ(part, 'group opacity', opacity, found);
      const [sx, sy, sw, sh] = shape.rect;
      if (!(x <= sx && y <= sy && x + w >= sx + sw && y + h >= sy + sh)) differ(part, 'layer', 'around the shape', [x, y, w, h]);
    }
  };

  // The colour under each part's own, as CSS has it and as painted.
  let under = backdrop, painting = backdrop;
  for (const [i, id] of ids.entries()) {
    const { style, box: measured } = cells[id];
    if (spec.verify.shapes[id] === 'hit') {
      if (node.hits.length !== 1) differ(id, 'hit rects', 1, node.hits.length);
      else {
        const [x, y, w, h] = node.hits[0];
        box(id, 'box', [x - left, y - top, w, h], [measured.x, measured.y, measured.width, measured.height]);
      }
      continue;
    }
    const shape = node.shapes[spec.verify.shapes[id]];
    const [x, y, w, h] = shape.rect;
    box(id, 'box', [x - left, y - top, w, h], [i ? measured.x : 0, i ? measured.y : 0, measured.width, measured.height]);
    faded(id, shape);
    radii(id, shape, style['border-top-left-radius'], shape.rect);
    if (!shape.fill) {
      differ(id, 'fill', wanted(style['background-color']), 'none');
      continue;
    }
    const background = color(style['background-color']);
    // A child that lets its parent show through is not the reference's.
    if (i && opacity < 1 && !layered && shape.fill[3] !== 1) differ(id, 'fill alpha', 1, shape.fill[3]);
    paint(id, 'fill', shape.fill, background, under, painting);
    const inside = over(background, under), painted = shown(shape.fill, painting);
    const sides = ['top', 'right', 'bottom', 'left'];
    const borderWidth = length(style['border-top-width']);
    const border = borderWidth ? color(style['border-top-color']) : [0, 0, 0, 0];
    if (sides.some(side => length(style[`border-${side}-width`]) !== borderWidth)) differ(id, 'border widths', 'the same', 'not');
    if (border[3] > 0) {
      if (!shape.border) differ(id, 'border', wanted(style['border-top-color']), 'none');
      else {
        paint(id, 'border', shape.border.color, border, inside, painted);
        if (Math.abs(shape.border.width - borderWidth) > 1e-3) differ(id, 'border width', borderWidth, shape.border.width);
      }
    } else if (shape.border && shape.border.color[3] > 0) {
      differ(id, 'border', 'none', shape.border.color);
    }
    if (!i) [under, painting] = [inside, painted];
  }
  const nodeBox = node.box;
  box(ids[0], 'node box', nodeBox, first.rect, NODE);

  if (ring) {
    const shape = node.shapes.at(-1);
    const spread = parseFloat(ring.spread);
    faded(ids[0], shape);
    box(ids[0], 'ring', shape.rect, [left - spread, top - spread, width + 2 * spread, height + 2 * spread]);
    radii(ids[0], shape, style['border-top-left-radius'], shape.rect, spread);
    if (shape.fill && shape.fill[3] !== 0) differ(ids[0], 'ring fill', 'none', shape.fill);
    if (!shape.border) differ(ids[0], 'ring', wanted(ring.color), 'none');
    else {
      if (Math.abs(shape.border.width - spread) > 1e-3) differ(ids[0], 'ring width', spread, shape.border.width);
      paint(ids[0], 'ring colour', shape.border.color, color(ring.color), backdrop, backdrop);
    }
  }
}

async function readCanvas(url, mode, spec, instances, page, reference, tally, differ, colors) {
  await withPage(url, async cdp => {
    await size(cdp);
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
    const run = body => evaluate(cdp, `(async () => { const api = ${CANVAS_API}; ${body} })()`, { awaitPromise: true });
    const report = () => run('return JSON.parse(api.debug_painted_shapes());');
    if (await run('return api.debug_uses_readable_srgb();') !== mode.linear) throw new Error(`${url}: not drawn in ${mode.name} mode`);
    const states = page.states.map(state => ({
      state,
      hover: state.includes('hover') || state === 'pressed',
      focus: state.startsWith('focus'),
      pressed: state === 'pressed',
    }));
    const through = await driveCanvas(cdp, states, instances, report, (instance, what) =>
      differ(Object.keys(spec.parts)[0], `${instance.key(page.states[0])} ${mode.name}`, 'instance', 'driven', what));
    await through(async (state, instance, node, origin) => {
      const key = instance.key(state);
      const at = (part, property, expected, found) =>
        differ(part, `${key} ${mode.name}`, property, expected, found);
      const cells = Object.fromEntries(Object.keys(spec.parts).map(id => [id, instance.cell(id, state)]));
      if (Object.values(cells).some(cell => !cell)) return at(Object.keys(spec.parts)[0], 'cell', 'one', 'none');
      compareReport(at, spec, cells, node, { backdrop: reference.backdrop, mode, colors });
      tally.cells[mode.name].add(key);
      const [x, y, width, height] = node.shapes[0].rect;
      const box = { x: origin.x + x, y: origin.y + y, width, height };
      const clip = around(box);
      // A software adapter may be late to show a presented canvas.
      const shot = async () => {
        for (let attempt = 1; ; attempt++) {
          const taken = await screenshot(cdp, box, instance.spots);
          const blank = Object.values(taken).every(color => color.every(v => v === 0));
          if (!blank) return taken;
          if (attempt === 10) return;
          await delay(100);
        }
      };
      const found = mode.linear
        ? await evaluate(cdp, `(async () => {
            await window.messagePaintDone();
            const image = await window.readMessagePaint(${clip.x} - scrollX, ${clip.y} - scrollY, ${clip.width}, ${clip.height});
            return ${picked(box, clip, instance.spots)};
          })()`, { awaitPromise: true })
        : await shot();
      if (!found) return at(Object.keys(spec.parts)[0], 'screenshot', 'drawn', 'blank');
      for (const [name, color] of Object.entries(reference.pixels.get(`${state} ${instance.id}`))) {
        const difference = apart(color, found[name]);
        tally.pixels++;
        tally.largest[name] = Math.max(tally.largest[name] ?? 0, difference);
        if (difference > PIXEL) at(Object.keys(spec.parts)[0], `pixel ${name}`, bytes(color), bytes(found[name]));
      }
    });
  });
}

// The tasks that check one theme and direction, and what to add up after them.
export function canvasPage({ origin, system, spec, data, page, report }) {
  const skipped = values => Object.entries(spec.verify.skip ?? {}).some(([axis, value]) => values[axis] === value);
  const parts = Object.fromEntries(Object.keys(spec.parts).map(id => [id, new Map(expand(data.parts[id]))]));
  const ids = Object.keys(spec.parts);
  const tally = { cells: Object.fromEntries(MODES.map(mode => [mode.name, new Set()])), pixels: 0, largest: {} };
  const differ = (part, cell, property, expected, found) => report({ component: data.component, part, cell }, 'webgpu', property, expected, found);
  const instances = page.axes.filter(axis => !skipped(axis)).map(axis => {
    const cellOf = state => page.cells.find(c => c.state === state && c.axis === axis);
    const key = state => cellOf(state).key;
    const stored = state => state === 'pressed' && data.pressed ? key(state).replace('state=pressed', 'state=hover') : key(state);
    const rest = ids.map(id => parts[id].get(key(page.states[0])));
    return {
      axis,
      id: fill(spec.verify.node, axis),
      specimen: fill(spec.specimen, axis),
      unreachable: state => cellOf(state).unreachable,
      key,
      cell: (id, state) => parts[id].get(stored(state)),
      // The second part is the child of the first.
      spots: points(rest[0].box, rest[1].box),
    };
  });
  const query = `?component=${spec.page}&${new URLSearchParams(page.query)}`;
  let reference;
  const colors = new Map();
  const before = async () => {
    const address = fill(system.url, { component: spec.page ?? data.component, ...page.query });
    reference = await readReference(`${origin}/${address}`, spec, instances, page);
    const painted = ids.filter(id => spec.verify.shapes[id] !== 'hit');
    const used = [...new Set(painted.flatMap(id => [...parts[id].values()].flatMap(({ style }) => [
      wanted(style['background-color']), wanted(style['border-top-color']),
      ...shadows(style['box-shadow'] ?? 'none').map(layer => wanted(layer.color)),
    ])))];
    await withPage(`${origin}/${address}`, async cdp => {
      const found = await evaluate(cdp, `(${parse})(${JSON.stringify(used)})`);
      used.forEach((color, i) => colors.set(color, found[i]));
    });
  };
  const tasks = MODES.map(mode => () => readCanvas(`${origin}/webgpu.html${query}${mode.query}`, mode, spec,
    instances.filter(instance => mode.only?.(instance.axis) ?? true), page, reference, tally, differ, colors));
  // Measured data that nothing was compared with is not checked by anything.
  const after = () => {
    for (const mode of MODES) {
      for (const key of parts[ids[0]].keys()) {
        const values = cellValues(key);
        if (values.theme !== page.theme || values.dir !== page.dir || skipped(values) || !(mode.only?.(values) ?? true)) continue;
        const asDriven = data.pressed && values.state === 'hover' ? [key, key.replace('state=hover', 'state=pressed')] : [key];
        for (const cell of asDriven) {
          if (!tally.cells[mode.name].has(cell)) differ(ids[0], `${cell} ${mode.name}`, 'comparisons', 'some', 'none');
        }
      }
    }
    const expected = MODES.reduce((sum, mode) => sum + tally.cells[mode.name].size, 0)
      * Object.keys(instances[0].spots).length;
    if (tally.pixels !== expected) differ(ids[0], `${page.theme} ${page.dir}`, 'pixels', expected, tally.pixels);
    return tally;
  };
  return { before, tasks, after };
}
