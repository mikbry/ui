// Every stored cell of the Tabs (`tabs`, `tabs-trigger` and `tabs-icon`) on the
// WebGPU page of their specimens, reached with real pointer and keyboard input,
// linear and direct. Its lists and triggers are plain views, which the general
// check cannot name: they are read with `debug_painted_tabs`.
//
// Compared: boxes; everything the painter was given for a list and a trigger,
// in its order and with nothing left over, with the measured colours as CSS
// composes them, a disabled trigger's opacity over all of it; the colour of
// each text and icon; and a few pixels, with the reference's page in the same
// state.
import { readFileSync } from 'node:fs';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_BACKDROP, CANVAS_STILL, trackMessagePaint } from './canvas-paint.mjs';
import { evaluate, withPage } from './measure-input-text.mjs';
import { adapterKind } from './viewer-results.mjs';
import { cellValues, drive, expand, fill } from './measured/measure.mjs';
import { apart, bytes, over, parse, settle, shadows, steps, wanted } from './measured/verify-canvas.mjs';

const BOX = 0.05;
// How far, in 8 bits, a colour may be from what CSS shows.
const PAINTED = 1;
const PIXEL = 1;
const MODES = [
  { name: 'linear', query: '', linear: true },
  { name: 'direct', query: '&canvasRenderMode=direct', linear: false },
];
const SIDES = ['x', 'y', 'width', 'height'];
// The specimens of the page, in its order, and what a spec without an axis has.
const AXES = {
  variant: ['default', 'line'],
  orientation: ['horizontal', 'vertical'],
  selected: ['false', 'true'],
  disabled: ['false', 'true'],
  icon: ['none', 'plain', 'inline-start', 'inline-end'],
};
const DEFAULTS = { variant: 'default', orientation: 'horizontal', selected: 'true', disabled: 'false', icon: 'none' };
// The painter's shadow: its falloff per unit of blur radius, and the part of a
// colour's alpha that it shows.
const EXTENT = 0.7;
const SHADOW_ALPHA = 0.6;
// How far the strips around a box reach, where a shadow is cut to its outside.
const REACH = 64;

// One pixel is known to differ, 3 px under the selected trigger of a light
// horizontal list. The painter's shadow falls off in a straight line where CSS's
// falls off as a Gaussian, so the tail of the drop shadow ends sooner. The
// falloff is every component's. Any other value there is a difference.
const SHADOW_TAIL = {
  name: 'the shadow',
  when: {
    theme: 'light', variant: 'default', orientation: 'horizontal', selected: 'true', disabled: 'false',
    state: ['rest', 'hover', 'pressed'],
  },
  reference: '241 241 241',
  // What a software browser may show instead: it rounds each layer it blends.
  software: '242 242 242',
  painted: '243 243 243',
};

const named = (name, values) => name === SHADOW_TAIL.name && Object.entries(SHADOW_TAIL.when)
  .every(([axis, wanted]) => [wanted].flat().includes(values[axis]));

// The part of a normal distribution below `x` deviations (Abramowitz and Stegun
// 26.2.17, right to 1e-7).
const below = x => {
  if (x < 0) return 1 - below(-x);
  const t = 1 / (1 + 0.2316419 * x);
  const sum = [1.330274429, -1.821255978, 1.781477937, -0.356563782, 0.31938153]
    .reduce((total, factor) => (total + factor) * t, 0);
  return 1 - sum * Math.exp(-x * x / 2) / Math.sqrt(2 * Math.PI);
};

// What CSS shows at a point outside a box `[x, y, width, height]`: each layer of
// its `box-shadow` over `under`, the last one first. A blur is a Gaussian of half
// its radius. The corners are taken as square: the points are far from them.
export function besideBox([x, y], box, shadow, color, under) {
  return shadows(shadow).reverse().reduce((shown, layer) => {
    const deviation = parseFloat(layer.blur) / 2, spread = parseFloat(layer.spread);
    const covered = (at, start, size) => {
      const from = at - start + spread, to = at - start - size - spread;
      return deviation ? below(from / deviation) - below(to / deviation) : Number(from > 0 && to < 0);
    };
    const [r, g, b, a] = color(layer.color);
    const part = covered(x, box[0] + parseFloat(layer.x), box[2]) * covered(y, box[1] + parseFloat(layer.y), box[3]);
    return over([r, g, b, a * part], shown);
  }, under);
}

// What is wrong with a pixel, as what was expected and what was found, or
// nothing. A software browser and a software adapter both round each layer they
// blend, so that they can be 2 apart with both beside the true colour. `css` is
// that colour, as CSS says it, and how far the browser may be from it: ours is
// then held to it, as closely as to the reference.
export function pixelFault(reference, found, { tail = false, rounds = false, linear = false, css } = {}) {
  if (tail) {
    const allowed = rounds ? [SHADOW_TAIL.reference, SHADOW_TAIL.software] : [SHADOW_TAIL.reference];
    if (allowed.includes(bytes(reference)) && bytes(found) === SHADOW_TAIL.painted) return undefined;
    return [`the named ${allowed.join(' or ')} and ${SHADOW_TAIL.painted}`, `${bytes(reference)} and ${bytes(found)}`];
  }
  if (apart(reference, found) <= PIXEL) return undefined;
  if (rounds && linear && steps(reference, found) <= 0.5) return undefined;
  if (rounds && css && apart(css.color, reference) <= css.off && apart(css.color, found) <= PIXEL) return undefined;
  return [bytes(reference), bytes(found)];
}

// The colour that CSS says where a software browser rounds: beside the selected
// trigger, under its shadows and ring, and on the underline of a faded trigger,
// which is rounded in its group and again with it.
function cssAt(name, component, instance, tabs, cells, color, backdrop) {
  const list = component === 'tabs' ? cells.list.style : cells.list;
  const around = over(color(list['background-color']), backdrop);
  if (name === 'the underline' && component === 'tabs-trigger') {
    const opacity = Number(cells.root.style.opacity), { style } = cells.underline;
    if (opacity === 1) return undefined;
    const [r, g, b, a] = color(style['background-color']);
    return { color: over([...over([r, g, b, a * Number(style.opacity)], around), opacity], around), off: 2 };
  }
  if (name !== 'the ring' && name !== 'the list\'s padding') return undefined;
  const style = component === 'tabs-trigger' ? cells.root.style : cells.trigger;
  if (Number(style.opacity) !== 1) return undefined;
  const { box } = tabs.triggers[0];
  const [x, y] = component === 'tabs' ? tabs.root.box : box;
  const [dx, dy] = instance.spots[name];
  return { color: besideBox([x + dx, y + dy], box, style['box-shadow'] ?? 'none', color, around), off: 1 };
}

const specimenIndex = axis => Object.entries(AXES).reduce(
  (index, [name, values]) => index * values.length + values.indexOf(axis[name]), 0);

const near = (found, expected, tolerance = BOX) => found.every((value, i) => Math.abs(value - expected[i]) <= tolerance);
const length = value => parseFloat(wanted(value));
const expanded = ([x, y, w, h], by) => [x - by, y - by, w + 2 * by, h + 2 * by];

// The measured underline of a trigger of `width` by `height`: it is measured on
// the one without an icon, and keeps its distances from the edges.
function underlineBox(cell, plain, orientation, rtl, width, height) {
  const { x, y, width: w, height: h } = cell.box;
  if (orientation === 'horizontal') return [x, y, width - (plain.box.width - w), h];
  return [rtl ? x : width + (x - plain.box.width), y, w, height - (plain.box.height - h)];
}

// Where pixels are compared, from the box of the trigger or of the Tabs.
function spots(component, { width, height }, rtl, underline, panel) {
  const from = start => rtl ? width - start : start;
  if (component === 'tabs') {
    const { list } = panel;
    const beside = at => rtl ? width - at : at;
    const end = at => rtl ? panel.panel.width - at : at;
    return {
      'the list\'s padding': [beside(1.5), list.y + list.height / 2],
      'the background': [beside(-8), list.y + list.height / 2],
      'the panel': [panel.panel.x + end(panel.panel.width - 3), panel.panel.y + panel.panel.height / 2],
    };
  }
  const [x, y, w, h] = underline.box ?? [];
  return {
    'inside': [from(3), height / 2],
    'the ring': [from(-1.5), height / 2],
    'the background': [from(-8), height / 2],
    // Where the line variant has its underline. The default variant shows none:
    // the trigger's drop shadow reaches there.
    [underline.name]: [x + w / 2, y + h / 2],
  };
}

const picked = (at, clip, points) => `Object.fromEntries(Object.entries(${JSON.stringify(points)}).map(([name, [x, y]]) => {
  const i = 4 * (Math.floor(${at.y} + y - ${clip.y}) * image.width + Math.floor(${at.x} + x - ${clip.x}));
  return [name, [image.data[i] / 255, image.data[i + 1] / 255, image.data[i + 2] / 255]];
}))`;

const around = ({ x, y, width, height }) => ({
  x: Math.floor(x) - 10, y: Math.floor(y) - 10,
  width: Math.ceil(width) + 20, height: Math.ceil(height) + 20,
});

async function size(cdp, height) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height, deviceScaleFactor: 1, mobile: false });
  await cdp.send('Emulation.setEmulatedMedia', { features: [
    { name: 'prefers-reduced-motion', value: 'no-preference' },
    { name: 'prefers-color-scheme', value: 'light' },
  ] });
  await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
}

async function readReference(url, component, spec, instances, state, read) {
  await withPage(url, async cdp => {
    await size(cdp, 2000);
    await evaluate(cdp, `document.fonts.ready.then(() => ${settle})`, { awaitPromise: true });
    [read.backdrop] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    read.height = await evaluate(cdp, 'document.documentElement.scrollHeight');
    const list = instances.filter(instance => !instance.unreachable(state)).map(instance => ({
      ...instance,
      pointer: fill(spec.drive?.pointer ?? '{specimen}', { specimen: instance.specimen }),
      focus: fill(spec.drive?.focus ?? '{specimen}', { specimen: instance.specimen }),
    }));
    const measured = component === 'tabs' ? '[data-slot=tabs]' : '[data-slot=tabs-trigger]';
    const missed = await drive(cdp, evaluate, state, list, async (instance, holds) => {
      const box = await evaluate(cdp, `(() => {
        for (const a of document.getAnimations()) if (a instanceof CSSTransition) a.finish();
        const box = document.querySelector(${JSON.stringify(`${instance.specimen} ${measured}`)}).getBoundingClientRect();
        return { x: box.x + scrollX, y: box.y + scrollY, width: box.width, height: box.height };
      })()`);
      await evaluate(cdp, settle, { awaitPromise: true });
      const held = () => evaluate(cdp, `(${JSON.stringify(holds)}).forEach(([selector, state, expected]) => {
        if (document.querySelector(selector).matches(state) !== expected) {
          throw new Error('the reference: ' + selector + ' is' + (expected ? ' not ' : ' ') + state);
        }
      })`);
      await held();
      const clip = around(box);
      const { data } = await cdp.send('Page.captureScreenshot', { captureBeyondViewport: true, clip: { ...clip, scale: 1 } });
      read.pixels.set(`${state} ${instance.id}`, await evaluate(cdp, `(async () => {
        const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
        const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
        context.drawImage(bitmap, 0, 0);
        const image = context.getImageData(0, 0, bitmap.width, bitmap.height);
        return ${picked(box, clip, instance.spots)};
      })()`, { awaitPromise: true }));
      await held();
    });
    if (missed.length) throw new Error(`${url}: ${state} never reached ${missed[0].id}`);
  }, { coldStart: true });
}

const mouse = (cdp, type, at, extra = {}) => cdp.send('Input.dispatchMouseEvent', { type, ...at, ...extra });
const away = { x: 1, y: 1 };
const held = { button: 'left', buttons: 1 };
const KEYS = { Tab: 9, ArrowLeft: 37, ArrowRight: 39 };
async function press(cdp, key) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: KEYS[key] });
  }
}

// Drives the canvas into `state` for each instance and calls `read` with its
// Tabs as they are then.
async function driveCanvas(cdp, state, instances, report, rtl, missing, read) {
  const origin = await evaluate(cdp, `(() => {
    const box = document.querySelector('canvas').getBoundingClientRect();
    return { x: box.x + scrollX, y: box.y + scrollY };
  })()`);
  const rest = await report();
  const centre = instance => {
    const [x, y, width, height] = rest[instance.index].triggers[0].box;
    return { x: origin.x + x + width / 2, y: origin.y + y + height / 2 };
  };
  const reachable = instances.filter(instance => !instance.unreachable(state));
  await mouse(cdp, 'mouseMoved', away);
  const hover = state.includes('hover'), focus = state.startsWith('focus'), pressed = state === 'pressed';
  if (!hover && !focus && !pressed) {
    for (const instance of reachable) await read(instance, rest, origin);
  } else if (focus) {
    const left = new Map(reachable.map(instance => [instance.index, instance]));
    await evaluate(cdp, `document.querySelector('canvas').focus()`);
    // A list and a panel of each specimen take the Tab key.
    for (let step = 0; step < 3 * rest.length && left.size; step++) {
      let now = await report();
      const at = now.findIndex(tabs => tabs.triggers.some(trigger => trigger.focused));
      const instance = left.get(at);
      if (instance) {
        // The Tab key reaches the selected tab: an arrow leads to the first. As on
        // the reference, Left and Right move in either orientation.
        if (!now[at].triggers[0].focused) {
          await press(cdp, rtl ? 'ArrowRight' : 'ArrowLeft');
          now = await report();
        }
        if (now[at].triggers[0].focused) {
          if (hover) {
            await mouse(cdp, 'mouseMoved', centre(instance));
            now = await report();
          }
          await read(instance, now, origin);
          await mouse(cdp, 'mouseMoved', away);
          left.delete(at);
        }
      }
      await press(cdp, 'Tab');
    }
    for (const instance of left.values()) missing(instance, 'never focused');
  } else {
    for (const instance of reachable) {
      const point = centre(instance);
      await mouse(cdp, 'mouseMoved', point);
      if (pressed) await mouse(cdp, 'mousePressed', point, { ...held, clickCount: 1 });
      await read(instance, await report(), origin);
      if (pressed) {
        // Released elsewhere, so that nothing is clicked.
        await mouse(cdp, 'mouseMoved', away, held);
        await mouse(cdp, 'mouseReleased', away, { button: 'left', clickCount: 1 });
        if ((await report())[instance.index].triggers[0].selected !== (instance.axis.selected === 'true')) {
          missing(instance, 'selected by a press');
        }
      }
      await mouse(cdp, 'mouseMoved', away);
    }
  }
}

// What the painter was given for one specimen, against its cells.
function comparer({ differ, mode, page: backdrop, colors, rtl }) {
  const color = value => colors.get(wanted(value));
  const shown = (ink, under) => over(ink, under, mode.linear);
  const show = list => JSON.stringify(list.map(v => Number(v.toFixed(2))));

  const box = (part, what, found, expected) => {
    if (!near(found, expected)) differ(part, what, show(expected), show(found));
  };
  // `ink` over what was painted under it, against `expected` over what CSS has
  // there, both under the trigger's opacity over what it lies on.
  const paint = (part, what, ink, expected, under, painted, group) => {
    const seen = shown(ink, painted);
    const css = over(expected, under);
    const want = group.opacity === 1 ? css : over([...css, group.opacity], group.around);
    if (apart(seen, want) > PAINTED) differ(part, what, `${bytes(want)} on screen`, `${bytes(seen)} from ${ink.map(v => v.toFixed(3))}`);
  };
  const flat = (part, shape) => {
    if (shape.opacity !== 1) differ(part, 'transform opacity', 1, shape.opacity);
    if (shape.layers.length) differ(part, 'layers', 0, shape.layers.length);
  };
  const radii = (part, shape, radius) => {
    const half = Math.min(shape.rect[2], shape.rect[3]) / 2;
    const want = Math.min(radius, half);
    const found = shape.radii?.map(value => Math.min(value, half));
    if (!found?.every(value => Math.abs(value - want) <= 0.01)) differ(part, 'radius', want, found);
  };
  const ringed = (part, shape, rect, radius, width, colour, base, group) => {
    flat(part, shape);
    box(part, `${part} box`, shape.rect, expanded(rect, width));
    radii(part, shape, radius > 0 ? radius + width : 0);
    if (shape.fill && shape.fill[3] !== 0) differ(part, 'fill', 'none', shape.fill);
    if (!shape.border) return differ(part, 'colour', 'some', 'none');
    if (Math.abs(shape.border.width - width) > 1e-3) differ(part, 'width', width, shape.border.width);
    paint(part, 'colour', shape.border.color, colour, base, base, group);
  };
  // A quad of its own: its box, fill, border and radius. What it shows is
  // returned, as CSS has it and as painted.
  const filled = (part, shape, rect, style, group) => {
    flat(part, shape);
    box(part, 'box', shape.rect, rect);
    radii(part, shape, length(style['border-top-left-radius']));
    const background = color(style['background-color']);
    const ink = shape.fill ?? [0, 0, 0, 0];
    paint(part, 'fill', ink, background, group.around, group.around, group);
    const inside = over(background, group.around), painted = shown(ink, group.around);
    const width = length(style['border-top-width']);
    if (['right', 'bottom', 'left'].some(side => length(style[`border-${side}-width`]) !== width)) {
      differ(part, 'border widths', 'the same', 'not');
    }
    const border = width ? color(style['border-top-color']) : [0, 0, 0, 0];
    if (border[3] > 0) {
      if (!shape.border) differ(part, 'border', wanted(style['border-top-color']), 'none');
      else {
        paint(part, 'border', shape.border.color, border, inside, painted, group);
        if (Math.abs(shape.border.width - width) > 1e-3) differ(part, 'border width', width, shape.border.width);
      }
    } else if (shape.border && shape.border.color[3] > 0) {
      differ(part, 'border', 'none', shape.border.color);
    }
    return [inside, painted];
  };

  // Every blurred layer of a trigger's `box-shadow`, whole under a fill that
  // covers it, else cut into the four strips around the box.
  const cast = (part, found, rect, style, group, covers) => {
    const radius = length(style['border-top-left-radius']);
    const layers = shadows(style['box-shadow'] ?? 'none').filter(layer => parseFloat(layer.blur) !== 0);
    const [x, y, w, h] = rect;
    const bands = [
      [x - REACH, y - REACH, w + 2 * REACH, REACH], [x - REACH, y + h, w + 2 * REACH, REACH],
      [x - REACH, y, REACH, h], [x + w, y, REACH, h],
    ];
    const copies = covers ? [null] : bands;
    let left = [...found];
    for (const layer of layers) {
      const ramp = parseFloat(layer.blur) / 2 * Math.sqrt(2 * Math.PI);
      const geometry = [ramp / EXTENT, parseFloat(layer.spread) - ramp / 2, parseFloat(layer.x), parseFloat(layer.y)];
      for (const clip of copies) {
        const i = left.findIndex(shadow => near([shadow.blur, shadow.spread, ...shadow.offset], geometry, 0.001)
          && (clip === null ? shadow.clip === null : shadow.clip !== null && near(shadow.clip, clip)));
        if (i < 0) {
          differ(part, 'shadow', `${show(geometry)} cut to ${clip && show(clip)}`, 'none');
          continue;
        }
        const [shadow] = left.splice(i, 1);
        const [r, g, b, a] = shadow.color;
        paint(part, 'shadow colour', [r, g, b, a * SHADOW_ALPHA], color(layer.color), group.around, group.around, group);
        if (!near(shadow.radii, [radius, radius, radius, radius], 0.01)) differ(part, 'shadow radius', radius, shadow.radii);
      }
    }
    if (left.length) differ(part, 'shadows left over', 0, left.length);
  };

  const written = (part, texts, label, colour, under, painted, group) => {
    if (texts.length !== 1 || texts[0].text !== label) {
      return differ(part, 'text', label, JSON.stringify(texts.map(text => text.text)));
    }
    const [r, g, b] = texts[0].color;
    paint(part, 'text colour', [r, g, b, texts[0].shown], colour, under, painted, group);
  };
  const icon = (part, found, colour, under, painted, group) => {
    if (!found.colors.length) return differ(part, 'icon', 'drawn', 'not');
    for (const ink of found.colors) paint(part, 'icon colour', ink, colour, under, painted, group);
  };

  return { color, box, filled, ringed, cast, written, icon, flat, radii, paint, backdrop, rtl };
}

// The shapes of a specimen by whose they are: the list's, each trigger's, and
// any that no part of it could have painted.
function sorted(tabs, listed) {
  const axis = tabs.triggers[0].orientation === 'vertical' ? 1 : 0;
  const rest = [], own = tabs.triggers.map(() => []);
  const list = listed ? tabs.shapes.findIndex(shape => near(shape.rect, tabs.list.box)) : -1;
  for (const [i, shape] of tabs.shapes.entries()) {
    const middle = shape.rect[axis] + shape.rect[axis + 2] / 2;
    const at = i === list ? -1 : tabs.triggers.findIndex(({ box }) =>
      middle > box[axis] && middle < box[axis] + box[axis + 2]);
    (at < 0 ? rest : own[at]).push(shape);
  }
  return { rest, own };
}

function compareTrigger(compare, differ, instance, tabs, cells, list) {
  const { color, box, filled, ringed, cast, written, icon, flat, paint, backdrop } = compare;
  const id = 'tabs-trigger/root';
  const { style, box: measured } = cells.root;
  const [trigger] = tabs.triggers;
  const [x, y, width, height] = trigger.box;
  box(id, 'box size', [width, height], [measured.width, measured.height]);
  const around = over(color(list['background-color']), backdrop);
  const group = { opacity: Number(style.opacity), around };
  const own = [...sorted(tabs, color(list['background-color'])[3] > 0).own[0]];
  const radius = length(style['border-top-left-radius']);
  const [ring, ...more] = shadows(style['box-shadow'] ?? 'none').filter(layer => parseFloat(layer.blur) === 0);
  if (more.length) differ(id, 'rings', 1, 1 + more.length);
  const background = color(style['background-color']);
  const borderWidth = length(style['border-top-width']);
  const border = borderWidth ? color(style['border-top-color']) : [0, 0, 0, 0];
  const underline = cells.underline;
  const lined = Number(underline.style.opacity) > 0;
  const outlined = wanted(style['outline-style']) !== 'none';
  // In the painter's order, with nothing more and nothing less.
  const expected = [ring && 'ring', (background[3] > 0 || border[3] > 0) && 'box',
    lined && 'underline', outlined && 'outline'].filter(Boolean);
  if (own.length !== expected.length) {
    differ(id, 'painted shapes', expected.join(' '), JSON.stringify(own.map(shape => shape.rect)));
  }
  if (ring) {
    const shape = own.shift();
    if (shape) ringed(id, shape, trigger.box, radius, parseFloat(ring.spread), color(ring.color), around, group);
  }
  let inside = around, painted = around;
  if (expected.includes('box')) {
    const shape = own.shift();
    if (shape) [inside, painted] = filled(id, shape, trigger.box, style, group);
  }
  if (lined) {
    const part = 'tabs-trigger/underline';
    const shape = own.shift();
    if (shape) {
      const [ux, uy, uw, uh] = underlineBox(underline, cells.plain, instance.axis.orientation, compare.rtl, width, height);
      flat(part, shape);
      box(part, 'box', shape.rect, [x + ux, y + uy, uw, uh]);
      compare.radii(part, shape, 0);
      const [r, g, b, a] = color(underline.style['background-color']);
      paint(part, 'fill', shape.fill ?? [0, 0, 0, 0], [r, g, b, a * Number(underline.style.opacity)], around, around, group);
      if (shape.border && shape.border.color[3] > 0) differ(part, 'border', 'none', shape.border.color);
    }
  }
  if (outlined) {
    const shape = own.shift();
    const size = length(style['outline-width']);
    if (shape) ringed(id, shape, trigger.box, radius, size, color(style['outline-color']), around, group);
  }
  const casting = tabs.shadows.filter(shadow => near(shadow.rect, trigger.box));
  if (tabs.shadows.some(shadow => !tabs.triggers.some(other => near(shadow.rect, other.box)))) {
    differ(id, 'shadows of no trigger', 0, JSON.stringify(tabs.shadows.map(shadow => shadow.rect)));
  }
  cast(id, casting, trigger.box, style, group, background[3] === 1 && group.opacity === 1);
  written(id, trigger.texts, 'Label', color(style.color), inside, painted, group);
  if ((instance.axis.icon === 'none') !== (trigger.icon === null)) differ(id, 'icon', instance.axis.icon, trigger.icon ? 'one' : 'none');
  else if (trigger.icon) icon(id, trigger.icon, color(style.color), inside, painted, group);
}

function compareIcon(compare, differ, instance, tabs, cells) {
  const id = 'tabs-icon/root';
  const { style, box: measured } = cells.root;
  const found = tabs.triggers[0].icon;
  if (!found) return differ(id, 'icon', 'one', 'none');
  compare.box(id, 'box size', found.box.slice(2), [measured.width, measured.height]);
  // The selected trigger's fill lies under its icon.
  const list = compare.color(cells.list['background-color']);
  const under = over(compare.color(cells.trigger['background-color']), over(list, compare.backdrop));
  compare.icon(id, found, compare.color(style.color), under, under, { opacity: Number(style.opacity), around: under });
}

function compareList(compare, differ, instance, tabs, cells) {
  const { color, box, filled, written, backdrop } = compare;
  const [left, top] = tabs.root.box;
  const relative = ([x, y, w, h]) => [x - left, y - top, w, h];
  const sides = ({ box }) => SIDES.map(side => box[side]);
  box('tabs/root', 'box', relative(tabs.root.box), sides(cells.root));
  box('tabs/list', 'box', relative(tabs.list.box), sides(cells.list));
  const group = { opacity: 1, around: backdrop };
  // The root and the panel paint nothing: all that no trigger painted is the
  // list's one fill.
  const expected = color(cells.list.style['background-color'])[3] > 0 ? 1 : 0;
  const { rest } = sorted(tabs, expected > 0);
  if (rest.length !== expected) differ('tabs/list', 'painted shapes', expected, JSON.stringify(rest.map(shape => shape.rect)));
  else if (expected) filled('tabs/list', rest[0], tabs.list.box, cells.list.style, group);
  for (const part of ['tabs/root', 'tabs/list', 'tabs/panel']) {
    const { style } = cells[part.slice(5)];
    if (shadows(style['box-shadow'] ?? 'none').length) differ(part, 'shadows', 0, style['box-shadow']);
  }
  if (!tabs.panel) return differ('tabs/panel', 'panel', 'one', 'none');
  box('tabs/panel', 'box', relative(tabs.panel.box), sides(cells.panel));
  written('tabs/panel', tabs.panel.texts, 'Panel', color(cells.panel.style.color), backdrop, backdrop, group);
}

async function readCanvas(url, mode, context, state) {
  const { spec, component, instances, page, reference, tally, differ, rtl, colors } = context;
  await withPage(url, async cdp => {
    const height = Math.max(2000, Math.ceil(reference.height) + 400);
    await size(cdp, height);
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
    const report = async () => {
      await evaluate(cdp, CANVAS_STILL, { awaitPromise: true });
      return run('return JSON.parse(api.debug_painted_tabs());');
    };
    const count = Object.values(AXES).reduce((total, values) => total * values.length, 1);
    const first = await report();
    if (first.length !== count) throw new Error(`${url}: ${first.length} Tabs for ${count} specimens`);
    if (first.some(({ root: { box: [, y, , h] } }) => y + h > height)) throw new Error(`${url}: a specimen is below the canvas`);
    const missing = (instance, what) => differ(Object.keys(spec.parts)[0], `${instance.key(state)} ${mode.name}`, 'instance', 'driven', what);
    await driveCanvas(cdp, state, instances, report, rtl, missing, async (instance, now, origin) => {
      const key = instance.key(state);
      const tabs = now[instance.index];
      const at = (part, property, expected, found) => differ(part, `${key} ${mode.name}`, property, expected, found);
      // The report is matched by place in the page: its state says whether
      // that place is this specimen.
      const [subject] = tabs.triggers;
      for (const name of ['variant', 'orientation', 'selected', 'disabled']) {
        if (String(subject[name]) !== instance.axis[name]) return missing(instance, `${name} ${subject[name]}`);
      }
      const cells = instance.cells(state);
      if (!cells) return at(Object.keys(spec.parts)[0], 'cell', 'one', 'none');
      const compare = comparer({ differ: at, mode, page: reference.backdrop, colors, rtl });
      if (component === 'tabs') compareList(compare, at, instance, tabs, cells);
      else if (component === 'tabs-icon') compareIcon(compare, at, instance, tabs, cells);
      else compareTrigger(compare, at, instance, tabs, cells, cells.list);
      tally.cells[mode.name].add(`${key} 0`);
      for (const part of instance.parts) tally.visited.add(`${mode.name} ${part} ${key}`);
      const [x, y, width, rootHeight] = component === 'tabs' ? tabs.root.box : subject.box;
      const box = { x: origin.x + x, y: origin.y + y, width, height: rootHeight };
      const clip = around(box);
      const found = await evaluate(cdp, `(async () => {
        await window.messagePaintDone();
        const image = await window.readMessagePaint(${clip.x} - scrollX, ${clip.y} - scrollY, ${clip.width}, ${clip.height});
        return ${picked(box, clip, instance.spots)};
      })()`, { awaitPromise: true });
      tally.reads++;
      tally.expected += Object.keys(instance.spots).length;
      for (const [name, colour] of Object.entries(reference.pixels.get(`${state} ${instance.id}`))) {
        const difference = apart(colour, found[name]);
        tally.pixels++;
        tally.largest[name] = Math.max(tally.largest[name] ?? 0, difference);
        const tail = named(name, { ...instance.axis, theme: page.theme, state });
        if (tail) tally.named++;
        const css = rounds ? cssAt(name, component, instance, tabs, cells, compare.color, reference.backdrop) : undefined;
        const fault = pixelFault(colour, found[name], { tail, rounds, linear: mode.linear, css });
        if (fault) at(Object.keys(spec.parts)[0], `pixel ${name}`, ...fault);
      }
    });
  }, { coldStart: true });
}

// The tasks that check one theme and direction, and what to add up after them.
export function canvasCheck({ origin, system, spec, data, page, report }) {
  const { component } = data;
  const rtl = page.dir !== 'ltr';
  const read = name => JSON.parse(readFileSync(new URL(`./measured/shadcn-nova/${name}.json`, import.meta.url), 'utf8'));
  const cellsOf = json => Object.fromEntries(Object.entries(json.parts).map(([id, part]) => [id, new Map(expand(part))]));
  const own = cellsOf(data);
  // What a part lies on, and the trigger that an icon sits in.
  const lists = cellsOf(read('tabs'))['tabs/list'];
  const triggers = cellsOf(read('tabs-trigger'));
  const tally = {
    cells: Object.fromEntries(MODES.map(mode => [mode.name, new Set()])),
    reads: 0, expected: 0, pixels: 0, named: 0, content: 0, largest: {}, visited: new Set(),
  };
  const differ = (part, cell, property, expected, found) => report({ component, part, cell }, 'webgpu', property, expected, found);
  const stored = key => data.pressed ? key.replace('state=pressed', 'state=hover') : key;
  const instances = page.axes.filter(axis => page.cells.some(cell => cell.axis === axis && !cell.unreachable)).map(axis => {
    const cellOf = state => page.cells.find(c => c.state === state && c.axis === axis);
    const key = state => cellOf(state).key;
    const whole = { ...DEFAULTS, ...axis };
    const { theme, dir } = cellValues(key(page.states[0]));
    const pick = (map, values) => map.get(Object.entries({ theme, dir, state: 'rest', ...values })
      .map(pair => pair.join('=')).join(','));
    const { variant, orientation, selected, disabled, icon } = whole;
    const list = pick(lists, { variant, orientation });
    const cells = state => {
      if (component === 'tabs') {
        const found = Object.fromEntries(['root', 'list', 'panel'].map(name => [name, own[`tabs/${name}`].get(key(state))]));
        // Its one trigger is the selected one.
        const trigger = pick(triggers['tabs-trigger/root'], { variant, orientation, selected, disabled, icon });
        return trigger && Object.values(found).every(Boolean) ? { ...found, trigger: trigger.style } : undefined;
      }
      if (component === 'tabs-icon') {
        const root = own['tabs-icon/root'].get(key(state));
        const trigger = pick(triggers['tabs-trigger/root'], { variant, orientation, selected, disabled, icon });
        return root && trigger && list ? { root, list: list.style, trigger: trigger.style } : undefined;
      }
      const at = stored(key(state));
      const root = own['tabs-trigger/root'].get(at);
      // The underline is measured without an icon.
      const plainly = at.replace(/icon=[a-z-]+/, 'icon=none');
      const underline = own['tabs-trigger/underline'].get(plainly);
      const plain = own['tabs-trigger/root'].get(plainly);
      return root && underline && plain && list ? { root, underline, plain, list: list.style } : undefined;
    };
    const rest = cells(page.states[0]);
    const parts = Object.keys(spec.parts).filter(id => id !== 'tabs-trigger/underline' || icon === 'none');
    const box = component === 'tabs-icon'
      ? pick(triggers['tabs-trigger/root'], { variant, orientation, selected, disabled, icon }).box : rest.root.box;
    const panel = component === 'tabs' ? { list: rest.list.box, panel: rest.panel.box } : undefined;
    let line;
    if (component !== 'tabs') {
      const at = { variant, orientation, selected, disabled, icon: 'none' };
      const underline = pick(triggers['tabs-trigger/underline'], at);
      line = {
        name: variant === 'line' ? 'the underline' : 'the shadow',
        box: underlineBox(underline, pick(triggers['tabs-trigger/root'], at), orientation, rtl, box.width, box.height),
      };
    }
    return {
      axis: whole, parts, key, cells,
      index: specimenIndex(whole),
      id: specimenIndex(whole),
      specimen: fill(spec.specimen, axis),
      unreachable: state => cellOf(state).unreachable,
      spots: spots(component, box, rtl, line, panel),
    };
  });
  const address = fill(system.url, { component: spec.page, ...page.query });
  const query = `?component=${spec.page}&${new URLSearchParams(page.query)}`;
  const reference = { pixels: new Map() };
  const colors = new Map();
  const readers = page.states.map(state => () =>
    readReference(`${origin}/${address}`, component, spec, instances, state, reference));
  const parseColors = async () => {
    const used = [...new Set([data, read('tabs'), read('tabs-trigger')].flatMap(json => Object.values(cellsOf(json)))
      .flatMap(map => [...map.values()]).flatMap(({ style }) => [
        ...['background-color', 'border-top-color', 'outline-color', 'color'].map(name => wanted(style[name])),
        ...shadows(style['box-shadow'] ?? 'none').map(layer => wanted(layer.color)),
      ]).filter(value => typeof value === 'string'))];
    await withPage(`${origin}/${address}`, async cdp => {
      const found = await evaluate(cdp, `(${parse})(${JSON.stringify(used)})`);
      used.forEach((color, i) => colors.set(color, found[i]));
    }, { coldStart: true });
  };
  const context = { spec, component, instances, page, reference, tally, differ, rtl, colors };
  const tasks = MODES.flatMap(mode => page.states.map(state => () =>
    readCanvas(`${origin}/webgpu.html${query}${mode.query}`, mode, context, state)));
  // Measured data that nothing was compared with is not checked by anything.
  const after = () => {
    for (const mode of MODES) {
      for (const [id, cells] of Object.entries(own)) {
        for (const key of cells.keys()) {
          const values = cellValues(key);
          if (values.theme !== page.theme || values.dir !== page.dir) continue;
          const asDriven = data.pressed && values.state === 'hover' ? [key, key.replace('state=hover', 'state=pressed')] : [key];
          for (const cell of asDriven) {
            if (!tally.visited.has(`${mode.name} ${id} ${cell}`)) {
              differ(id, `${cell} ${mode.name}`, 'comparisons', 'some', 'none');
            }
          }
        }
      }
    }
    if (tally.pixels !== tally.expected || !tally.reads) {
      differ(Object.keys(spec.parts)[0], `${page.theme} ${page.dir}`, 'pixels', tally.expected, tally.pixels);
    }
    if (tally.named) {
      console.log(`${component} ${page.theme} ${page.dir}: ${tally.named} pixels "${SHADOW_TAIL.name}" are ${SHADOW_TAIL.painted} `
        + `for the reference's ${SHADOW_TAIL.reference}, or ${SHADOW_TAIL.software} in a software browser: the painter's shadow ends sooner than CSS's`);
    }
    return tally;
  };
  return { before: [parseColors, ...readers], tasks, after };
}
