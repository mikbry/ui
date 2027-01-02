// Every stored cell of a spec with "webgpu" in "verify.renderers", on the
// WebGPU page of its specimens, reached with real pointer and keyboard input.
// "node" is a specimen's id there, and "shapes" says what paints each part: the
// n-th shape of its node, "hit" for its hit rect, or "content" for one that is
// no shape and is compared as content. The first part is the node's box; a
// shadow of it is one more shape. An instance that "open" opens is compared by
// its shapes only: its panel may lie over it.
//
// The node is a control. With "views", a class, it may sit in a view with that
// class, all of which is one more hit rect of it: "surface" then says that the
// view is what is checked, with the shapes that cover its box. "pointers" says
// which of the two the pointer rests on, "points" where pixels are compared
// (fractions of the box, then pixels from there; "at" of a point with "when") and "under" which other part's
// fill lies behind the node where the axes say so. A part with "when" (axis
// values) is of those instances only. "unhovered" names by axis values, or a
// list of them, the instances the canvas does not hover, and "unpressed" those
// it does not hold pressed.
//
// Compared: what the painter was given, with the measured values; a few pixels,
// with the reference's page in the same state; and, for "content", the painted
// colour, opacity and place of each text and control, with the same page.
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_BACKDROP, CANVAS_STILL, trackMessagePaint } from '../canvas-paint.mjs';
import { evaluate, withPage } from '../measure-input-text.mjs';
import { adapterKind } from '../viewer-results.mjs';
import { PLACE, contentOf, targets } from './content.mjs';
import { blockDrag, cellValues, drive, expand, fill, layers, lost, matches } from './measure.mjs';
import { parse } from './style.mjs';
import { appendFileSync } from 'node:fs'; // SCRATCH
const T = process.env;

export { parse };

// How far a box may be from the measured one, and a node's from its shape:
// layout may round a node to whole pixels.
const BOX = 0.05;
const NODE = 0.5;
// The same as CSS opacities, for what is read back from f32.
const PAINTED_OPACITY = 0.005;
// How far, in 8 bits, a colour may be from what CSS shows.
const PAINTED = 1;
const PIXEL = 1;
// How long the reference's page may take to stop changing.
const STILL_MS = Number(process.env.WEBGPU_SMOKE_REAL_WAIT_MS ?? 30000);
export const settle = 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))';

// The canvas is either blended in linear light or drawn directly. Only the
// direct one has layers. What was drawn is read, not the screen: a headless
// browser with a software adapter does not show the canvas.
const MODES = [
  { name: 'linear', query: '', linear: true },
  { name: 'direct', query: '&canvasRenderMode=direct', linear: false, only: cell => cell.disabled === 'true' },
];

const decode = v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
const encode = v => v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055;
// `[r, g, b, a]`, each from 0 to 1, over an opaque colour.
export const over = ([r, g, b, a], under, linear = false) => [r, g, b].map((v, i) => linear
  ? encode(a * decode(v) + (1 - a) * decode(under[i]))
  : a * v + (1 - a) * under[i]);
export const apart = (a, b) => Math.max(...a.map((v, i) => Math.abs(Math.round(v * 255) - Math.round(b[i] * 255))));
// A software adapter blends in 8 bits of linear light. One step there is six
// of the 255 near black, so half a step is what rounding can add.
export const steps = (a, b) => Math.max(...a.map((v, i) => 255 * Math.abs(decode(v) - decode(b[i]))));
// A software browser rounds twice where a group fades the reference: its opaque
// border is up to 2 of the 255 from what its CSS says. Ours is then held to that
// colour, which this computes, or gives nothing where no such border is drawn.
export const fadedBorder = (style, colors, backdrop) => {
  const opacity = Number(style.opacity), color = colors.get(wanted(style['border-top-color']));
  return opacity < 1 && color?.[3] === 1 ? over([...color.slice(0, 3), opacity], backdrop) : undefined;
};
export const bytes = color => color.map(v => Math.round(v * 255)).join(' ');

export const wanted = value => ['token', 'factor', 'mix'].some(name => value?.[name] !== undefined) ? value.value : value;
export const shadows = value => value === 'none' ? [] : (Array.isArray(value) ? value : layers(value))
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

const placed = (box, [fx, fy, dx, dy]) => [fx * box.width + dx, fy * box.height + dy];

// The crop around a box that holds every point.
const around = ({ x, y, width, height }) => ({
  x: Math.floor(x) - 10, y: Math.floor(y) - 10,
  width: Math.ceil(width) + 20, height: Math.ceil(height) + 20,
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

// Whether the pixels to read are all on the canvas. Beyond its edge nothing is
// drawn and no pointer arrives.
export const onCanvas = ({ x, y, width, height }, canvas) =>
  x >= canvas.x && y >= canvas.y && x + width <= canvas.x + canvas.width && y + height <= canvas.y + canvas.height;

// The canvas is as large as the window: it has to hold every specimen.
async function size(cdp, height = 2000, width = 1280) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  await cdp.send('Emulation.setEmulatedMedia', { features: [
    { name: 'prefers-reduced-motion', value: 'no-preference' },
    { name: 'prefers-color-scheme', value: 'light' },
  ] });
  await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
}

// Runs in the page: finishes the CSS transitions until it has none, and says how
// many have run. A hover that arrives late starts one after the others.
async function still(ms) {
  for (const end = Date.now() + ms; ;) {
    const running = document.getAnimations().filter(a => a instanceof CSSTransition);
    if (!running.length) return window.transitionsRun;
    if (Date.now() > end) throw new Error('the reference: its transitions never stopped');
    for (const a of running) a.finish();
    await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
  }
}

// Adds the reference's pixels and content of one state, by pointer and specimen.
async function readReference(url, spec, instances, page, pointers, passes, state, read) {
  const root = Object.values(spec.parts)[0];
  await withPage(url, async cdp => {
    await size(cdp);
    await evaluate(cdp, `document.fonts.ready.then(() => ${settle})`, { awaitPromise: true });
    [read.backdrop] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    read.height = await evaluate(cdp, 'document.documentElement.scrollHeight');
    await evaluate(cdp, `window.transitionsRun = 0;
      document.addEventListener('transitionrun', () => window.transitionsRun++, true)`);
    for (let pass = 0; pass < passes(state); pass++) {
      const list = instances.filter(i => !i.unreachable(state) && !i.opens).map(instance => ({
        ...instance,
        pointer: fill(pointers[pass].reference ?? spec.drive?.pointer ?? spec.verify.control, { specimen: instance.specimen }),
        focus: fill(spec.drive?.focus ?? spec.verify.control, { specimen: instance.specimen }),
      }));
      const missed = await drive(cdp, evaluate, state, list, async (instance, holds) => {
        const key = `${state} ${pass} ${instance.id}`;
        const measured = spec.verify.surface ? fill(root.selector, { specimen: instance.specimen }) : instance.focus;
        // A busy browser may not have drawn the state yet, or have lost it.
        await evaluate(cdp, settle, { awaitPromise: true });
        const held = () => evaluate(cdp, `(${JSON.stringify(holds)}).forEach(([selector, state, expected, point]) => {
          const element = document.querySelector(selector);
          if (element.matches(state) !== expected) throw (${lost})(element, 'the reference: ' + selector, state, expected, point);
        })`);
        // Read again if a transition started meanwhile, however short.
        for (const end = Date.now() + STILL_MS; ;) {
          await held();
          const run = await evaluate(cdp, `(${still})(${end - Date.now()})`, { awaitPromise: true });
          const box = await evaluate(cdp, `(() => {
            const box = document.querySelector(${JSON.stringify(measured)}).getBoundingClientRect();
            return { x: box.x + scrollX, y: box.y + scrollY, width: box.width, height: box.height };
          })()`);
          const pixels = await screenshot(cdp, box, instance.spots);
          const content = spec.verify.content && await contentOf(cdp, evaluate,
            fill(root.selector, { specimen: instance.specimen }),
            targets(spec, instance.specimen, 'reference'), page.dir !== 'ltr');
          await held();
          if (await evaluate(cdp, `${settle}.then(() => window.transitionsRun === ${run})`, { awaitPromise: true })) {
            read.pixels.set(key, pixels);
            if (content) read.content.set(key, content);
            break;
          }
          if (Date.now() > end) throw new Error(`${url}: ${key}: the reference's transitions never stopped`);
        }
      });
      if (missed.length) throw new Error(`${url}: ${state} never reached ${missed[0].id}`);
    }
  }, { coldStart: true });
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
async function driveCanvas(cdp, states, instances, report, missing, pointers) {
  let doing = 'at first';
  const nodes = async () => {
    try {
      await evaluate(cdp, CANVAS_STILL, { awaitPromise: true });
    } catch (error) {
      throw new Error(`${await evaluate(cdp, 'location.href')} ${doing}: ${error.message}`);
    }
    return new Map((await report()).map(node => [node.props.id, node]));
  };
  const origin = await evaluate(cdp, `(() => {
    const box = document.querySelector('canvas').getBoundingClientRect();
    return { x: box.x + scrollX, y: box.y + scrollY };
  })()`);
  const rest = await nodes();
  // The middle of what the pointer of this pass rests on.
  const centre = (node, pass) => {
    const [x, y, width, height] = pointers[pass].canvas === 'view' ? node.view.box : node.control.shapes[0].rect;
    return { x: origin.x + x + width / 2, y: origin.y + y + height / 2 };
  };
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
  // The canvas page lays links over the canvas.
  await blockDrag(cdp, evaluate);
  return async read => {
    for (const { state, hover, focus, pressed, pass } of states) {
      doing = `${state} ${pass}`;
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
        // The canvas gives its focus to its first control at once, so that one is
        // read before the next Tab. A canvas that had the focus already gives
        // none: then a Tab does.
        let enter = true;
        for (let step = 0; step < 3 * found.length && left.size; step++) {
          if (enter) await evaluate(cdp, `document.querySelector('canvas').focus()`);
          else await tab(cdp);
          let now = await nodes();
          const focused = [...now.values()].find(node => node.focused);
          enter = !enter && !focused;
          if (!focused) continue;
          const instance = left.get(focused.props.id);
          if (!instance) continue;
          if (hover) {
            await mouse(cdp, 'mouseMoved', centre(focused, pass));
            now = await nodes();
          }
          await read(state, pass, instance, now.get(instance.id), origin);
          await mouse(cdp, 'mouseMoved', away);
          left.delete(instance.id);
        }
        for (const instance of left.values()) missing(instance, `never focused in ${state}`);
        // A disabled control takes no focus.
        for (let step = 0; step <= found.length; step++) {
          doing = `${state} ${pass}, Tab ${step} after the last control`;
          await tab(cdp);
          const focused = [...(await nodes()).values()].find(node => node.focused);
          if (focused?.props.disabled) missing({ id: focused.props.id, key: () => focused.props.id }, 'focused while disabled');
        }
        continue;
      }
      if (!hover) {
        const now = await nodes();
        for (const instance of reachable.filter(i => !i.opens)) await read(state, pass, instance, now.get(instance.id), origin);
        for (const instance of reachable.filter(i => i.opens)) {
          const point = centre(rest.get(instance.id), pass);
          await mouse(cdp, 'mouseMoved', point);
          // Together: a press held for long is another gesture, and a busy
          // machine can take that long between two calls.
          await Promise.all([
            mouse(cdp, 'mousePressed', point, { button: 'left', buttons: 1, clickCount: 1 }),
            mouse(cdp, 'mouseReleased', point, { button: 'left', clickCount: 1 }),
          ]);
          await mouse(cdp, 'mouseMoved', away);
          const open = (await nodes()).get(instance.id);
          if (open.props.open !== true) missing(instance, 'never opened');
          await read(state, pass, instance, open, origin);
          for (const type of ['keyDown', 'keyUp']) {
            await cdp.send('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
          }
          if ((await nodes()).get(instance.id).props.open === true) missing(instance, 'never closed');
        }
        continue;
      }
      for (const instance of reachable) {
        const point = centre(rest.get(instance.id), pass);
        await mouse(cdp, 'mouseMoved', point);
        const before = pressed && (await nodes()).get(instance.id).props.checked;
        if (pressed) await mouse(cdp, 'mousePressed', point, { button: 'left', buttons: 1, clickCount: 1 });
        await read(state, pass, instance, (await nodes()).get(instance.id), origin);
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
  // A view's own shapes are those that cover its box: the rest are inside it.
  if (spec.verify.surface) {
    const [bx, by, bw, bh] = node.box;
    const covers = ({ rect: [x, y, w, h] }) =>
      x <= bx + NODE && y <= by + NODE && x + w >= bx + bw - NODE && y + h >= by + bh - NODE;
    node = { ...node, shapes: node.shapes.filter(covers) };
    if (!node.shapes.length) return differ(ids[0], 'painted shapes', 'some', 'none');
  }
  const [ring, ...more] = shadows(style['box-shadow']);
  if (more.length) differ(ids[0], 'shadows', 1, 1 + more.length);
  const painted = ids.filter(id => !['hit', 'content'].includes(spec.verify.shapes[id]));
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
    if (spec.verify.shapes[id] === 'content') continue;
    if (spec.verify.shapes[id] === 'hit') {
      if (node.hits.length !== 1) differ(id, 'hit rects of the control alone', 1, node.hits.length);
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
    const background = color(style['background-color']);
    // Nothing is painted for a fill that shows nothing.
    const ink = shape.fill ?? (background[3] === 0 ? [0, 0, 0, 0] : null);
    if (!ink) {
      differ(id, 'fill', wanted(style['background-color']), 'none');
      continue;
    }
    // A child that lets its parent show through is not the reference's.
    if (i && opacity < 1 && !layered && ink[3] !== 1) differ(id, 'fill alpha', 1, ink[3]);
    paint(id, 'fill', ink, background, under, painting);
    const inside = over(background, under), painted = shown(ink, painting);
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

// The painted texts and control of one view against the reference's.
function compareContent(differ, spec, want, node, texts, mirrored, axis, under) {
  const [left, top, width, height] = node.view?.box ?? node.box;
  const inside = ({ x, y }) => x >= left && x < left + width && y >= top && y < top + height;
  let compared = 0;
  for (const [part, item] of Object.entries(spec.verify.content)) {
    const theirs = want?.[part];
    // A text may differ along an axis of the specimens.
    const shows = typeof item.text === 'object' ? item.text[axis[item.text.axis]] : item.text;
    const found = item.text
      ? texts.filter(text => text.text === shows && inside(text))
      : node.control.shapes.slice(0, 1).map(({ rect: [x, y, width, height] }) => ({ x, y, width, height }));
    if (theirs?.count !== 1 || found.length !== 1) {
      differ(part, 'painted', 1, `${found.length} for ${theirs?.count ?? 0} on the reference`);
      continue;
    }
    compared++;
    const [ours] = found;
    const place = {
      start: mirrored ? left + width - ours.x - ours.width : ours.x - left,
      y: ours.y - top, width: ours.width, height: ours.height,
    };
    // A text's box may be as wide as its column: only its start is compared.
    for (const side of item.text ? ['start', 'y', 'height'] : ['start', 'y', 'width', 'height']) {
      if (!(Math.abs(theirs[side] - place[side]) <= PLACE)) {
        differ(part, `place ${side}`, Number(theirs[side].toFixed(2)), Number(place[side].toFixed(2)));
      }
    }
    if (!item.text) continue;
    for (const name of ['size', 'weight']) {
      if (ours[name] !== theirs[name]) differ(part, name, theirs[name], ours[name]);
    }
    const ink = ours.color.slice(0, 3).map(v => Math.round(v * 255));
    // A faded text may carry its opacity in its colour's alpha, or be blended
    // beforehand with what lies under it: its colour then says both. With the
    // opacity in the alpha it lies on the faded fill, so its colour is moved
    // by what the fill lost.
    const [wanted, seen] = [theirs.opacity * theirs.color[3] / 255, ours.opacity * ours.color[3]];
    const blended = wanted < 1 && seen === 1 && under;
    const expected = blended
      ? over([...over(theirs.color.map((v, i) => i < 3 ? v / 255 : theirs.color[3] / 255), under.fill), theirs.opacity], under.page)
        .map(v => Math.round(v * 255))
      : ours.color[3] < 1 && under
        ? theirs.color.slice(0, 3).map((v, i) => Math.round(v - (1 - theirs.opacity)
          * 255 * (under.fill[i] - under.page[i])))
        : theirs.color;
    if (ink.some((v, i) => Math.abs(expected[i] - v) > PAINTED)) differ(part, 'colour', expected, ink);
    if (!blended && !(Math.abs(wanted - seen) <= PAINTED_OPACITY)) differ(part, 'opacity', wanted, seen);
  }
  return compared;
}

// "hooks", of a "canvasCheck" module, replace how nodes are reported and
// compared, what content an instance has, and how high the window is.
async function readCanvas(url, mode, spec, instances, page, state, reference, tally, differ, colors, pointers, passes, hooks) {
  await withPage(url, async cdp => {
    // Every frame draws the whole canvas, and a software adapter needs most of
    // the time for that. A spec whose specimens need less says so in "canvas".
    const { width, height } = (T.TRIAL_OLD ? undefined : spec.verify.canvas) ?? {};
    await size(cdp, height ?? hooks.height ?? Math.max(2000, Math.ceil(reference.height) + 200), width);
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
    // Each control, with the view around it that has the class.
    const report = async () => {
      if (hooks.report) return hooks.report(run);
      const controls = await run('return JSON.parse(api.debug_painted_shapes());');
      const views = spec.verify.views
        ? await run(`return JSON.parse(api.debug_painted_views(${JSON.stringify(spec.verify.views)}));`) : [];
      const around = new Map(views.map(view => [view.props.id, view]));
      return controls.map(control => {
        const view = around.get(control.props.id);
        const checked = spec.verify.surface ? view ?? { props: control.props, shapes: [] } : control;
        return { ...checked, control, view };
      });
    };
    if (await run('return api.debug_uses_readable_srgb();') !== mode.linear) throw new Error(`${url}: not drawn in ${mode.name} mode`);
    const states = Array.from({ length: passes(state) }, (_, pass) => ({
      state,
      pass,
      hover: state.includes('hover') || state === 'pressed',
      focus: state.startsWith('focus'),
      pressed: state === 'pressed',
    }));
    const canvas = await evaluate(cdp, `(() => {
      const { x, y, width, height } = document.querySelector('canvas').getBoundingClientRect();
      return { x: x + scrollX, y: y + scrollY, width, height };
    })()`);
    const driveStart = performance.now();
    const through = await driveCanvas(cdp, states, instances, report, (instance, what) =>
      differ(instance.ids[0], `${instance.key(page.states[0])} ${mode.name}`, 'instance', 'driven', what), pointers);
    await through(async (state, pass, instance, node, origin) => {
      if (!instance.opens) tally.plain++;
      const key = instance.key(state);
      const at = (part, property, expected, found) =>
        differ(part, `${key} ${mode.name}`, property, expected, found);
      const [root] = instance.ids;
      const cells = Object.fromEntries(instance.ids.map(id => [id, instance.cell(id, state)]));
      if (Object.values(cells).some(cell => !cell)) return at(root, 'cell', 'one', 'none');
      let backdrop = reference.backdrop;
      if (instance.under) {
        if (!node.view) return at(root, 'view around the control', 'one', 'none');
        const fill = instance.under(state);
        if (fill === undefined) return at(root, 'cell of what lies under it', 'one', 'none');
        backdrop = over(colors.get(wanted(fill)), backdrop);
      }
      let painted = node;
      if (node.view) {
        // The view's own hit rect is its box: the rest are the control's.
        const whole = hit => hit.every((v, i) => Math.abs(v - node.view.box[i]) <= NODE);
        const found = node.control.hits.filter(whole).length;
        if (found !== 1) at(root, 'hit rects of all the view', 1, found);
        if (!spec.verify.surface) painted = { ...node, hits: node.hits.filter(hit => !whole(hit)) };
      }
      (hooks.compare ?? compareReport)(at, spec, cells, painted,
        { backdrop, mode, colors, axis: instance.axis, mirrored: page.dir !== 'ltr' });
      tally.cells[mode.name].add(`${key} ${pass}`);
      if (instance.opens) return;
      if (spec.verify.content) {
        let texts = await run('return JSON.parse(api.debug_texts());');
        const want = reference.content.get(`${state} ${pass} ${instance.id}`);
        const content = hooks.content?.(spec.verify.content, instance.axis) ?? spec.verify.content;
        if (hooks.texts) texts = hooks.texts(texts, node, want);
        tally.elements += Object.keys(content).length;
        tally.content += compareContent(at, { ...spec, verify: { ...spec.verify, content } }, want,
          hooks.frame?.(node, cells) ?? node, texts, page.dir !== 'ltr', instance.axis,
          { page: backdrop, fill: over(colors.get(wanted(cells[root].style['background-color'])), backdrop) });
      }
      const first = hooks.frame?.(node, cells).box ?? (spec.verify.surface ? node.box : node.shapes[0]?.rect);
      if (!first) return at(root, 'shape', 'one', 'none');
      const [x, y, width, height] = first;
      const box = { x: origin.x + x, y: origin.y + y, width, height };
      const clip = around(box);
      if (!onCanvas(clip, canvas)) {
        return at(root, 'place', `on the canvas of ${canvas.width} x ${canvas.height}`, Object.values(clip).join(' '));
      }
      const found = await evaluate(cdp, `(async () => {
        await window.messagePaintDone();
        const image = await window.readMessagePaint(${clip.x} - scrollX, ${clip.y} - scrollY, ${clip.width}, ${clip.height});
        return ${picked(box, clip, instance.spots)};
      })()`, { awaitPromise: true });
      if (T.TRIAL_DUMP) { // places from the node's own corner; `at` keeps the corner
        const [ox, oy] = node.box, rel = a => [a[0] - ox, a[1] - oy, a[2], a[3]].map(v => Number(v.toFixed(3)));
        const shape = ({ rect, clip, layers, ...rest }) => ({ ...rest, rect: rel(rect), clip: clip && rel(clip),
          layers: layers?.map(l => ({ ...l, rect: l.rect && rel(l.rect) })) });
        appendFileSync(T.TRIAL_DUMP, JSON.stringify({ key, pass, mode: mode.name, at: [ox, oy], size: node.box.slice(2),
          shapes: node.shapes.map(shape), hits: node.hits.map(rel), disabled: node.props.disabled, focused: node.focused, pixels: found }) + '\n');
      }
      tally.reads++;
      for (const [name, color] of Object.entries(reference.pixels.get(`${state} ${pass} ${instance.id}`))) {
        const difference = apart(color, found[name]);
        tally.pixels++;
        tally.largest[name] = Math.max(tally.largest[name] ?? 0, difference);
        const css = rounds && name === 'the border' && fadedBorder(cells[root].style, colors, backdrop);
        if (css && apart(css, color) <= 2 && apart(css, found[name]) <= PIXEL) continue;
        if (difference > PIXEL && !(rounds && mode.linear && steps(color, found[name]) <= 0.5)) at(root, `pixel ${name}`, bytes(color), bytes(found[name]));
      }
    });
    if (T.TRIAL_TIMES) appendFileSync(T.TRIAL_TIMES, JSON.stringify({ state, mode: mode.name, drive: Math.round(performance.now() - driveStart), canvas, info }) + '\n');
  }, { coldStart: true });
}

// The tasks that check one theme and direction, and what to add up after them.
// "beneath" holds the cells of the part that lies under a node, by their key.
export function canvasPage({ origin, system, spec, data, page, beneath, report, hooks = {} }) {
  const pointers = spec.verify.pointers ?? [{}];
  const passes = state => /hover|pressed/.test(state) ? pointers.length : 1;
  const skipped = values => Object.entries(spec.verify.skip ?? {}).some(([axis, value]) => values[axis] === value);
  // What the canvas does not hover, or hold pressed, where a page's still is:
  // axis values, or a list of them.
  const named = (when, values) => [when ?? []].flat().some(entry => matches(entry, values));
  const unhovered = values => (values.state.includes('hover') && named(spec.verify.unhovered, values))
    || (values.state === 'pressed' && named(spec.verify.unpressed, values));
  const parts = Object.fromEntries(Object.keys(spec.parts).map(id => [id, new Map(expand(data.parts[id]))]));
  const ids = Object.keys(spec.parts);
  const tally = {
    cells: Object.fromEntries(MODES.map(mode => [mode.name, new Set()])),
    reads: 0, plain: 0, pixels: 0, content: 0, elements: 0, largest: {},
  };
  const differ = (part, cell, property, expected, found) => report({ component: data.component, part, cell }, 'webgpu', property, expected, found);
  const reachable = axis => page.cells.some(cell => cell.axis === axis && !cell.unreachable);
  const instances = page.axes.filter(axis => !skipped(axis) && reachable(axis)).map(axis => {
    const cellOf = state => page.cells.find(c => c.state === state && c.axis === axis);
    const key = state => cellOf(state).key;
    const stored = state => state === 'pressed' && data.pressed ? key(state).replace('state=pressed', 'state=hover') : key(state);
    // A part with "when" is of some instances only.
    const own = ids.filter(id => matches(spec.parts[id].when, axis));
    // An instance may be unreachable in the first state.
    const rest = own.map(id => parts[id].get(key(page.states.find(state => !cellOf(state).unreachable))));
    // The other part's cell with this instance's axes: it has none for "when".
    const under = beneath && Object.entries(spec.verify.under.when).every(([name, value]) => axis[name] === value)
      ? state => {
        const values = cellValues(stored(state));
        for (const name of Object.keys(spec.verify.under.when)) delete values[name];
        return beneath.get(Object.entries(values).map(pair => pair.join('=')).join(','))?.style['background-color'];
      }
      : undefined;
    return {
      under,
      axis,
      ids: own,
      opens: Object.entries(spec.open?.when ?? { never: true }).every(([name, value]) => axis[name] === value),
      id: fill(spec.verify.node, axis),
      specimen: fill(spec.specimen, axis),
      unreachable: state => cellOf(state).unreachable || unhovered({ ...axis, state }),
      key,
      cell: (id, state) => parts[id].get(stored(state)),
      // A point may be for some instances only: "when" names their axes.
      spots: spec.verify.points
        ? Object.fromEntries(Object.entries(spec.verify.points)
          .filter(([, point]) => Object.entries(point.when ?? {}).every(([name, value]) => axis[name] === value))
          .map(([name, point]) => [name, placed(rest[0].box, Array.isArray(point) ? point : point.at)]))
        // The second part is the child of the first.
        : points(rest[0].box, rest[1].box),
    };
  });
  const query = `?component=${spec.page}&${new URLSearchParams(page.query)}`;
  const address = fill(system.url, { component: spec.page ?? data.component, ...page.query });
  const reference = { pixels: new Map(), content: new Map() };
  const colors = new Map();
  // Every state drives a browser of its own.
  const readers = page.states.map(state => () =>
    readReference(`${origin}/${address}`, spec, instances, page, pointers, passes, state, reference));
  const parseColors = async () => {
    const painted = ids.filter(id => !['hit', 'content'].includes(spec.verify.shapes[id]));
    const used = [...new Set([
      ...painted.flatMap(id => [...parts[id].values()].flatMap(({ style }) => [
        wanted(style['background-color']), wanted(style['border-top-color']),
        ...style['outline-color'] ? [wanted(style['outline-color'])] : [],
        ...shadows(style['box-shadow'] ?? 'none').map(layer => wanted(layer.color)),
      ])),
      ...[...beneath?.values() ?? []].map(({ style }) => wanted(style['background-color'])),
    ])];
    await withPage(`${origin}/${address}`, async cdp => {
      const found = await evaluate(cdp, `(${parse})(${JSON.stringify(used)})`);
      used.forEach((color, i) => colors.set(color, found[i]));
    }, { coldStart: true });
  };
  const tasks = MODES.flatMap(mode => page.states.map(state => () => readCanvas(
    `${origin}/webgpu.html${query}${hooks.query ?? ''}${mode.query}`, mode, spec,
    instances.filter(instance => mode.only?.(instance.axis) ?? true), page, state, reference, tally, differ,
    colors, pointers, passes, hooks)));
  // Measured data that nothing was compared with is not checked by anything.
  const after = () => {
    // The parts that are the node's box.
    const boxes = [ids[0], ...ids.filter(id => spec.parts[id].when && spec.verify.shapes?.[id] === 0)];
    for (const mode of MODES) {
      for (const key of new Set(boxes.flatMap(id => [...parts[id].keys()]))) {
        const values = cellValues(key);
        if (values.theme !== page.theme || values.dir !== page.dir || skipped(values) || unhovered(values)
          || !(mode.only?.(values) ?? true)) continue;
        const asDriven = data.pressed && values.state === 'hover' ? [key, key.replace('state=hover', 'state=pressed')] : [key];
        for (const cell of asDriven) {
          for (let pass = 0; pass < passes(cellValues(cell).state); pass++) {
            if (!tally.cells[mode.name].has(`${cell} ${pass}`)) {
              differ(ids[0], `${cell} ${mode.name}`, `comparisons with pointer ${pass}`, 'some', 'none');
            }
          }
        }
      }
    }
    const expected = tally.plain * Object.keys(instances[0].spots).length;
    if (tally.pixels !== expected) differ(ids[0], `${page.theme} ${page.dir}`, 'pixels', expected, tally.pixels);
    if (tally.content !== tally.elements) differ(ids[0], `${page.theme} ${page.dir}`, 'elements', tally.elements, tally.content);
    return tally;
  };
  return { before: [parseColors, ...readers], tasks, after };
}
