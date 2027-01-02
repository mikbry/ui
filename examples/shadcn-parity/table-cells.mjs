// Every stored cell of the Table's rows and cells on the WebGPU page of their
// specimens, linear and direct, at one and two device pixels to a CSS pixel.
//
// table-row: the boxes of the row and its section; every shape painted for the
// table (grounds and lines, and none left over), with the measured values; the
// rows' texts; and pixels, with the reference's page at rest and under a real
// pointer. table-cell: the boxes of the table, a head, a cell and the caption,
// with the measured values; every text and checkbox, by its colour, size, weight
// and place.
//
// No text is compared by its ink: the text renderer of all components paints
// dark text heavier than the reference's browser.
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_BACKDROP, CANVAS_STILL, trackMessagePaint } from './canvas-paint.mjs';
import { evaluate, withPage } from './measure-input-text.mjs';
import { adapterKind } from './viewer-results.mjs';
import { blockDrag, cellValues, expand, fill } from './measured/measure.mjs';
import { apart, bytes, over, parse, settle, steps, still, wanted } from './measured/verify-canvas.mjs';

const BOX = 0.05;
// A glyph's advances against the browser's box of the same text.
const ACROSS = 0.1;
// The middle of a line box against that of the browser's inline box: half a
// pixel, which is met exactly, and the rounding of its sum.
const DOWN = 0.51;
// How far, in 8 bits, a colour may be from what CSS shows.
const PAINTED = 1;
const PIXEL = 1;
const ALPHA = 0.005;
// How far around a control its own shapes reach.
const RING = 4;
const SCALES = [1, 2];
const MODES = [
  { name: 'linear', query: '', linear: true },
  { name: 'direct', query: '&canvasRenderMode=direct', linear: false },
];
// The canvas shows one section's rows, or the cell tables, at a time: a
// software adapter takes long to draw all of them.
const PAGES = { 'table-row': ['header', 'body', 'footer'], 'table-cell': ['cells'] };
const HEIGHT = 1400;
const COUNTS = ['reads', 'pixels', 'blended', 'content', 'replaced'];
// The tallest texture a WebGPU device has to take.
const TEXTURE = 8192;
const SIDES = ['x', 'y', 'width', 'height'];

const rounded = value => Number(value.toFixed(3));
const rect = ([x, y, width, height]) => ({ x, y, width, height });
const from = (box, origin) => ({ x: box.x - origin.x, y: box.y - origin.y, width: box.width, height: box.height });
const within = (inner, outer, by = 0.5) => inner.x >= outer.x - by && inner.y >= outer.y - by
  && inner.x + inner.width <= outer.x + outer.width + by && inner.y + inner.height <= outer.y + outer.height + by;
const length = value => parseFloat(wanted(value));
const product = axes => Object.entries(axes).reduce((list, [name, values]) =>
  list.flatMap(one => values.map(value => ({ ...one, [name]: value }))), [{}]);
const keyOf = values => Object.entries(values).map(pair => pair.join('=')).join(',');

// What a row specimen's two rows and section are stored as.
export function rowCells(parts, { theme, dir }, axis, state) {
  const measured = axis.last === 'true' ? 1 : 0;
  const rows = [0, 1].map(index => {
    const own = index === measured;
    return parts['table-row/row'].get(keyOf({
      theme, dir, state: own ? state : 'rest', section: axis.section, last: String(index === 1),
      selected: own ? axis.selected : 'false', open: own ? axis.open : 'false',
    }));
  });
  const key = keyOf({ theme, dir, state, ...axis });
  return { key, measured, rows, section: parts[`table-row/${axis.section}`].get(key) };
}

// The fills and lines a row specimen has to be painted with, from its cells and
// the boxes of its rows and section. A fill or line names what lies under it.
export function expectedPaint({ rows, section }, boxes, color, scale) {
  const snap = y => Math.floor(y * scale + 0.5) / scale;
  // What lies under the pixel a line starts on.
  const on = (width, edge, before, after) => (snap(edge - width / 2) < snap(edge) ? before : after) ?? [];
  const footer = color(section.style['background-color']);
  const base = footer[3] ? [footer] : [];
  const grounds = rows.map(cell => {
    const own = color(cell.style['background-color']);
    return own[3] ? [...base, own] : base;
  });
  const fills = [
    ...footer[3] ? [{ name: 'the footer\'s ground', box: boxes.section, color: footer }] : [],
    ...rows.flatMap((cell, i) => {
      const own = color(cell.style['background-color']);
      return own[3] ? [{ name: `row ${i + 1}'s ground`, box: boxes.rows[i], color: own }] : [];
    }),
  ];
  const line = (name, edge, box, style, side, before, after) => {
    const width = length(style[`border-${side}-width`]);
    return {
      name, edge, width, x: box.x, length: box.width,
      color: color(style[`border-${side}-color`]), under: on(width || 1, edge, before, after),
    };
  };
  const lines = [
    line('the footer\'s line', boxes.section.y, boxes.rows[0], section.style, 'top', undefined, grounds[0]),
    ...rows.map((cell, i) => line(`the line under row ${i + 1}`, boxes.rows[i].y + boxes.rows[i].height,
      boxes.rows[i], cell.style, 'bottom', grounds[i], grounds[i + 1])),
  ];
  return { grounds, fills, lines };
}

// Every shape of a table that is no control's, against the fills and lines. A
// line's colour is solved for the ground it lies on, so it is compared as shown.
export function compareShapes(differ, shapes, controls, expected, { backdrop, linear, scale }) {
  const left = shapes.map((shape, order) => ({ ...shape, order, box: rect(shape.rect) }))
    .filter(shape => (shape.fill?.[3] ?? 0) > 0 || (shape.border?.color[3] ?? 0) > 0 || shape.kind !== 'quad' && shape.kind !== 'path')
    .filter(shape => !controls.some(control => within(shape.box, control, RING)));
  const take = (name, box, near) => {
    const found = left.filter(shape => SIDES.every(side => Math.abs(shape.box[side] - box[side]) <= near[side]));
    if (found.length !== 1) differ(`${name}: shapes`, 1, found.length);
    for (const shape of found) left.splice(left.indexOf(shape), 1);
    const [shape] = found;
    if (shape && (shape.border?.color[3] ?? 0) > 0) differ(`${name}: border`, 'none', 'one');
    return shape;
  };
  const exact = { x: BOX, y: BOX, width: BOX, height: BOX };
  let last = -1;
  // A ground's top and bottom are on whole device pixels.
  const snap = y => Math.floor(y * scale + 0.5) / scale;
  for (const fill of expected.fills) {
    const top = snap(fill.box.y);
    const shape = take(fill.name, { ...fill.box, y: top, height: snap(fill.box.y + fill.box.height) - top }, exact);
    if (!shape) continue;
    if (apart(shape.fill.slice(0, 3), fill.color) > PAINTED || Math.abs(shape.fill[3] - fill.color[3]) > ALPHA) {
      differ(`${fill.name}: colour given to the painter`, `${bytes(fill.color.slice(0, 3))} at ${rounded(fill.color[3])}`,
        `${bytes(shape.fill.slice(0, 3))} at ${rounded(shape.fill[3])}`);
    }
    if (shape.order < last) differ(`${fill.name}: order`, 'over what lies under it', 'under it');
    last = shape.order;
  }
  for (const line of expected.lines) {
    if (!line.width) continue;
    const box = { x: line.x, y: line.edge - line.width / 2, width: line.length, height: line.width };
    // On whole device pixels.
    const shape = take(line.name, box, { ...exact, y: 0.5 / scale + BOX });
    if (!shape) continue;
    const painted = line.under.reduce((ground, ink) => over(ink, ground, linear), backdrop);
    const [seen, want] = [over(shape.fill, painted, linear), over(line.color, painted)];
    if (apart(seen, want) > PAINTED) differ(`${line.name}: colour`, `${bytes(want)} on screen`, `${bytes(seen)}`);
    if (shape.order < last) differ(`${line.name}: order`, 'over the grounds', 'under one');
  }
  for (const shape of left) {
    differ('unexpected shape', 'none', `${shape.kind} at ${SIDES.map(side => rounded(shape.box[side])).join(' ')}`);
  }
}

// Where a ground and each place a line can be are read, from the table's box.
// Each side places them by its own boxes.
export function spots(table, boxes, scale, section) {
  const on = edge => (Math.floor((edge - 0.5) * scale + 0.5) + 0.5) / scale - table.y;
  const middle = table.width / 2;
  return {
    ...Object.fromEntries(boxes.rows.map((row, i) =>
      [`row ${i + 1}'s ground`, [4, row.y - table.y + row.height / 2]])),
    ...Object.fromEntries(boxes.rows.map((row, i) =>
      [`the line under row ${i + 1}`, [middle, on(row.y + row.height)]])),
    ...section === 'footer' && { 'the footer\'s line': [middle, on(boxes.section.y)] },
  };
}

// What lies at a spot, bottom first, from `expectedPaint`.
export function layersAt(name, expected) {
  const line = expected.lines.find(line => line.name === name);
  if (line) return { under: line.under, line: line.width ? line.color : undefined };
  return { under: expected.grounds[Number(/row (\d)/.exec(name)[1]) - 1] };
}

// Runs in the page: each text, with its box, its look and the cell it is in.
function readContent(selector, parse) {
  const table = document.querySelector(selector);
  const box = element => {
    const { x, y, width, height } = element.getBoundingClientRect();
    return { x: x + scrollX, y: y + scrollY, width, height };
  };
  const all = query => [...table.querySelectorAll(query)];
  const holders = all('th, td, caption');
  const walker = document.createTreeWalker(table, NodeFilter.SHOW_TEXT);
  const texts = [];
  for (let node; (node = walker.nextNode());) {
    const holder = node.parentElement.closest('th, td, caption');
    // A button's label and a checkbox's name are not texts of the table.
    if (!node.textContent.trim() || !holder || node.parentElement.closest('button, label, [role=checkbox]')
      // Text for screen readers alone.
      || node.parentElement.getBoundingClientRect().width <= 1) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    const style = getComputedStyle(node.parentElement);
    texts.push({
      text: node.textContent.trim(), ...box(range), holder: box(holder),
      color: parse([style.color])[0], size: parseFloat(style.fontSize), weight: Number(style.fontWeight),
    });
  }
  const controls = all(':is(th, td) :is([role=checkbox], input[type=checkbox], button)')
    .filter(element => element.getBoundingClientRect().width > 1)
    .map(element => ({ ...box(element), holder: box(element.closest('th, td')) }));
  const section = table.querySelector('[data-measured]')?.closest('thead, tbody, tfoot');
  return {
    table: box(table), texts, controls,
    rows: all('tr').map(box), section: section && box(section),
  };
}

const picked = (at, clip, scale, points) => `Object.fromEntries(Object.entries(${JSON.stringify(points)}).map(([name, [x, y]]) => {
  const i = 4 * (Math.floor((${at.y} + y - ${clip.y}) * ${scale}) * image.width + Math.floor((${at.x} + x - ${clip.x}) * ${scale}));
  return [name, [image.data[i] / 255, image.data[i + 1] / 255, image.data[i + 2] / 255]];
}))`;

const around = ({ x, y, width, height }) => ({
  x: Math.floor(x) - 4, y: Math.floor(y) - 4, width: Math.ceil(width) + 8, height: Math.ceil(height) + 8,
});

const mouse = (cdp, point) => cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
const AWAY = { x: 1, y: 1 };

async function size(cdp, scale, height) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height, deviceScaleFactor: scale, mobile: false });
  await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
}

async function readReference(url, instances, states, scale, read) {
  await withPage(url, async cdp => {
    await size(cdp, scale, 1600);
    await evaluate(cdp, `document.fonts.ready.then(() => ${settle})`, { awaitPromise: true });
    [read.backdrop] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    const height = await evaluate(cdp, 'document.documentElement.scrollHeight');
    await size(cdp, scale, Math.max(1600, height + 100));
    for (const state of states) {
      for (const instance of instances) {
        const selector = `${instance.specimen} table`;
        await mouse(cdp, AWAY);
        if (state === 'hover') {
          const point = await evaluate(cdp, `(() => {
            const box = document.querySelector(${JSON.stringify(`${instance.specimen} tr[data-measured]`)}).getBoundingClientRect();
            return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
          })()`);
          await mouse(cdp, point);
        }
        await evaluate(cdp, settle, { awaitPromise: true });
        await evaluate(cdp, `(${still})(30000)`, { awaitPromise: true });
        if (state === 'hover' && !await evaluate(cdp,
          `document.querySelector(${JSON.stringify(`${instance.specimen} tr[data-measured]`)}).matches(':hover')`)) {
          throw new Error(`${url}: ${instance.specimen}: the reference's row was never hovered`);
        }
        const found = await evaluate(cdp, `(${readContent})(${JSON.stringify(selector)}, ${parse})`);
        if (instance.samples) {
          const clip = around(found.table);
          const points = spots(found.table, found, scale, instance.axis.section);
          const { data } = await cdp.send('Page.captureScreenshot', { captureBeyondViewport: true, clip: { ...clip, scale: 1 } });
          found.pixels = await evaluate(cdp, `(async () => {
            const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
            const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
            context.drawImage(bitmap, 0, 0);
            const image = context.getImageData(0, 0, bitmap.width, bitmap.height);
            return ${picked(found.table, clip, scale, points)};
          })()`, { awaitPromise: true });
        }
        read.set(`${scale} ${state} ${instance.specimen}`, found);
      }
    }
  }, { coldStart: true, scale });
}

// Each text of one table against the reference's, and with `styles` the
// measured values. `ours` names what ours has on purpose in its place.
export function compareTexts(differ, theirs, texts, holders, { mirrored, colors, styles, ours, controls = [], off = {} }) {
  let compared = 0;
  const used = new Set();
  const start = (item, holder, left, right) => mirrored ? holder.x + holder.width - right : left - holder.x;
  // A button's label is not a text of the table.
  const inTable = texts.filter(text => within(text, theirs.canvas) && !controls.some(control => within(text, control)));
  if (inTable.length !== theirs.texts.length) differ('texts', theirs.texts.length, inTable.length);
  for (const want of theirs.texts) {
    const holder = holders.find(({ box }) => inTable.some((text, i) => !used.has(i) && text.text === want.text && within(text, box)));
    const index = holder ? inTable.findIndex((text, i) => !used.has(i) && text.text === want.text && within(text, holder.box)) : -1;
    if (index < 0) {
      differ(`text "${want.text}"`, 'painted', 'none');
      continue;
    }
    used.add(index);
    compared++;
    const found = inTable[index];
    const name = `${holder.part} "${want.text}"`;
    const style = styles?.(holder);
    for (const [what, expected] of [
      ['size', style ? length(style['font-size']) : want.size],
      ['weight', holder.weighs ? Number(wanted(style['font-weight'])) : want.weight],
    ]) {
      if (found[what] !== expected) differ(`${name} ${what}`, expected, found[what]);
    }
    const color = style ? colors.get(wanted(style.color)) : want.color;
    if (apart(found.color.slice(0, 3), color) > PAINTED || Math.abs(found.color[3] * found.opacity - color[3]) > ALPHA) {
      differ(`${name} colour`, bytes(color), bytes(found.color));
    }
    const ink = found.lines;
    if (ink.length !== 1) {
      differ(`${name} lines`, 1, ink.length);
      continue;
    }
    const [[, left, right]] = ink;
    const mine = ours?.(holder, want);
    const place = {
      start: [mine ?? start(want, want.holder, want.x, want.x + want.width), start(found, holder.box, left, right)],
      width: [want.width, right - left],
      'middle from the top': [want.y + want.height / 2 - want.holder.y, found.y + found.height / 2 - holder.box.y],
    };
    for (const [what, [expected, value]] of Object.entries(place)) {
      off[what] = Math.max(off[what] ?? 0, Math.abs(expected - value));
      if (!(Math.abs(expected - value) <= (what === 'middle from the top' ? DOWN : ACROSS))) differ(`${name} ${what}`, rounded(expected), rounded(value));
    }
  }
  return compared;
}

// The canvas page of `url`, ready.
async function onCanvas(url, mode, scale, run) {
  await withPage(url, async cdp => {
    await size(cdp, scale, HEIGHT);
    await cdp.send('Page.enable');
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', {
      source: `if (navigator.gpu) { ${CANVAS_BACKDROP}; (${trackMessagePaint})(); }`,
    });
    const previous = await evaluate(cdp, 'performance.timeOrigin');
    await cdp.send('Page.reload');
    for (const end = Date.now() + 180000; ; await delay(100)) {
      try {
        if (await evaluate(cdp, `performance.timeOrigin !== ${previous} && document.documentElement.dataset.smoke === 'pass'`)) break;
      } catch {} // The page is being replaced.
      if (Date.now() > end) throw new Error(`${url}: the canvas is not ready`);
    }
    await delay(500);
    const info = await evaluate(cdp, `navigator.gpu.requestAdapter().then(({ info: { vendor, architecture, device, description, isFallbackAdapter } }) =>
      ({ vendor, architecture, device, description, isFallbackAdapter }))`, { awaitPromise: true });
    const api = body => evaluate(cdp, `(async () => { const api = ${CANVAS_API}; ${body} })()`, { awaitPromise: true });
    if (await api('return api.debug_uses_readable_srgb();') !== mode.linear) throw new Error(`${url}: not drawn in ${mode.name} mode`);
    await blockDrag(cdp, evaluate);
    await run(cdp, api, adapterKind(info) === 'software');
  }, { coldStart: true, scale });
}

const tableBoxes = table => {
  const box = part => rect(part.box);
  return {
    table: box(table.table), rows: table.rows.map(box), section: table.sections[0] && box(table.sections[0]),
    controls: table.controls.map(box),
  };
};

function compareBoxes(differ, what, found, expected, sides = SIDES) {
  for (const side of sides) {
    if (!(Math.abs(found[side] - expected[side]) <= BOX)) differ(`${what} ${side}`, rounded(expected[side]), rounded(found[side]));
  }
}

// One row specimen in one state.
function checkRow(at, table, instance, state, { options, mode, scale, theirs, texts }) {
  const { parts, page, colors, tally } = options;
  const cells = rowCells(parts, page, instance.axis, state);
  const color = value => colors.get(wanted(value));
  const boxes = tableBoxes(table);
  if (boxes.rows.length !== 2 || !boxes.section) return at('table-row/row', 'rows and sections', '2 and 1', `${boxes.rows.length}`);
  const row = boxes.rows[cells.measured];
  const own = cells.rows[cells.measured];
  const differ = part => (property, expected, found) => at(part, property, expected, found);
  compareBoxes(differ('table-row/row'), 'box', row, own.box, ['width', 'height']);
  compareBoxes(differ(`table-row/${instance.axis.section}`), 'box', from(boxes.section, row), cells.section.box);
  const expected = expectedPaint(cells, boxes, color, scale);
  compareShapes(differ('table-row/row'), table.shapes, boxes.controls, expected,
    { backdrop: theirs.backdrop, linear: mode.linear, scale });
  const holders = [...table.heads, ...table.cells].map((part, i) => {
    const box = rect(part.box);
    const index = boxes.rows.findIndex(row => within(box, row));
    return { box, part: 'table-row/row', index, head: i < table.heads.length };
  });
  let reference = theirs.texts;
  // The reference selects a row by its attribute and keeps the first cell's
  // text; ours is selected by a checkbox, which stands in its place.
  if (instance.axis.selected === 'true') {
    const box = theirs.rows[cells.measured];
    const replaced = reference.find(text => within(text, box));
    reference = reference.filter(text => text !== replaced);
    tally.replaced++;
  }
  tally.content += compareTexts(differ('table-row/row'), { ...theirs, texts: reference, canvas: boxes.table }, texts, holders, {
    mirrored: page.dir !== 'ltr', colors, controls: boxes.controls, off: tally.off,
    // Ours starts a head on the reading side, where the reference says left
    // (table-cell.spec.json): in right-to-left text its left offset is the
    // padding ours starts after.
    ours: (one, want) => page.dir !== 'ltr' && one.head ? want.x - want.holder.x : undefined,
    // A head has its own weight, which is not the row's.
    styles: holder => cells.rows[holder.index]?.style,
  });
  tally.covered.add(`table-row/row ${cells.key}`).add(`table-row/${instance.axis.section} ${cells.key}`);
  return expected;
}

// One cell specimen.
function checkCell(at, table, instance, { options, theirs, texts }) {
  const { parts, page, colors, tally, ours } = options;
  const key = keyOf({ theme: page.theme, dir: page.dir, state: 'rest', ...instance.axis });
  const stored = (part, section = instance.axis.section) =>
    parts[part].get(keyOf({ theme: page.theme, dir: page.dir, state: 'rest', section, checkbox: instance.axis.checkbox }));
  const boxes = tableBoxes(table);
  const found = {
    'table-cell/table': table.table,
    'table-cell/head': table.heads[0],
    'table-cell/cell': table.cells.find(cell => cell.section === instance.axis.section),
    'table-cell/caption': table.caption[0],
  };
  for (const [part, painted] of Object.entries(found)) {
    if (!painted) at(part, 'part', 'present', 'absent');
    else compareBoxes((property, expected, value) => at(part, property, expected, value), 'box',
      from(rect(painted.box), boxes.table), stored(part).box);
    tally.covered.add(`${part} ${key}`);
  }
  const holder = (part, name) => ({
    box: rect(part.box), part: name, section: name === 'table-cell/caption' ? instance.axis.section : part.section, weighs: true,
  });
  const holders = [
    ...table.heads.map(part => holder(part, 'table-cell/head')),
    ...table.cells.map(part => holder(part, 'table-cell/cell')),
    ...table.caption.map(part => holder(part, 'table-cell/caption')),
  ];
  const differ = (property, expected, value) => at('table-cell/table', property, expected, value);
  // The head's own key is that of its specimen; a cell's is that of its section.
  const style = ({ part, section }) => stored(part, part === 'table-cell/cell' ? section : instance.axis.section).style;
  const mirrored = page.dir !== 'ltr';
  const values = { dir: page.dir, ...instance.axis };
  const own = (part, property) => ours.find(entry => entry.part === part && entry.property === property
    && Object.entries(entry.when).every(([name, value]) => values[name] === value));
  tally.content += compareTexts(differ, { ...theirs, canvas: boxes.table }, texts, holders, {
    mirrored, colors, styles: style, controls: boxes.controls, off: tally.off,
    // Ours starts where the padding ends; the reference's head says left.
    ours: one => mirrored && own(one.part, 'text-align') ? length(style(one)['padding-left']) : undefined,
  });
  const controls = boxes.controls;
  if (controls.length !== theirs.controls.length) return differ('controls', theirs.controls.length, controls.length);
  controls.forEach((control, i) => {
    const want = theirs.controls[i];
    const held = holders.find(one => within(control, one.box));
    if (!held) return differ('control', 'in a cell', 'outside');
    const start = (box, holder) => mirrored ? holder.x + holder.width - box.x - box.width : box.x - holder.x;
    const padding = own(held.part, 'padding-inline-start');
    const place = {
      start: [padding ? parseFloat(padding.value) : start(want, want.holder), start(control, held.box)],
      top: [want.y - want.holder.y, control.y - held.box.y],
      width: [want.width, control.width],
      height: [want.height, control.height],
    };
    for (const [what, [expected, value]] of Object.entries(place)) {
      if (!(Math.abs(expected - value) <= BOX)) at(held.part, `checkbox ${what}`, rounded(expected), rounded(value));
    }
    tally.content++;
  });
}

async function readCanvas(url, mode, scale, states, instances, options) {
  const { reference, tally, differ, colors, page, data } = options;
  await onCanvas(url, mode, scale, async (cdp, api, rounds) => {
    const run = `${mode.name} ${scale}x`;
    const report = async () => {
      await evaluate(cdp, CANVAS_STILL, { awaitPromise: true });
      return JSON.parse(await api('return api.debug_painted_tables();'));
    };
    const origin = await evaluate(cdp, `(() => {
      const box = document.querySelector('canvas').getBoundingClientRect();
      return { x: box.x + scrollX, y: box.y + scrollY };
    })()`);
    await mouse(cdp, AWAY);
    const rest = await report();
    if (rest.length !== instances.length) return differ(Object.keys(options.parts)[0], run, 'tables', instances.length, rest.length);
    const bottom = Math.max(...rest.map(({ table: { box: [, y, , height] } }) => y + height));
    if (bottom + 8 > HEIGHT || HEIGHT * scale > TEXTURE) throw new Error(`${url}: a table ends at ${bottom}, below the page`);
    for (const state of states) {
      for (const [index, instance] of instances.entries()) {
        let table = rest[index];
        if (state === 'hover') {
          const measured = instance.axis.last === 'true' ? 1 : 0;
          const [x, y, width, height] = table.rows[measured].box;
          await mouse(cdp, { x: origin.x + x + width / 2 - await evaluate(cdp, 'scrollX'), y: origin.y + y + height / 2 - await evaluate(cdp, 'scrollY') });
          table = (await report())[index];
        }
        const texts = JSON.parse(await api('return api.debug_texts();')).map(text => ({ ...text, color: text.color }));
        const theirs = { ...reference.get(`${scale} ${state} ${instance.specimen}`), backdrop: reference.backdrop };
        const label = keyOf({ theme: page.theme, dir: page.dir, state, ...instance.axis });
        const at = (part, property, expected, found) => differ(part, `${label} ${run}`, property, expected, found);
        const context = { options, mode, scale, theirs, texts };
        tally.reads++;
        tally.cells[mode.name].add(`${label} ${scale}`);
        if (data.component === 'table-cell') {
          checkCell(at, table, instance, context);
          continue;
        }
        const expected = checkRow(at, table, instance, state, context);
        if (!expected) continue;
        const boxes = tableBoxes(table);
        const page_ = box => ({ ...box, x: origin.x + box.x, y: origin.y + box.y });
        const own = { table: page_(boxes.table), rows: boxes.rows.map(page_), section: page_(boxes.section) };
        const clip = around(own.table);
        const found = await evaluate(cdp, `(async () => {
          await window.messagePaintDone();
          const image = await window.readMessagePaint(${clip.x} - scrollX, ${clip.y} - scrollY, ${clip.width}, ${clip.height});
          return ${picked(own.table, clip, scale, spots(own.table, own, scale, instance.axis.section))};
        })()`, { awaitPromise: true });
        for (const [name, color] of Object.entries(theirs.pixels)) {
          const difference = apart(color, found[name]);
          tally.pixels++;
          if (difference <= PIXEL) {
            tally.largest[name] = Math.max(tally.largest[name] ?? 0, difference);
            continue;
          }
          // A software adapter blends in 8 bits of linear light: half a step there.
          if (rounds && mode.linear && steps(color, found[name]) <= 0.5) continue;
          // Linear light blends a half transparent ground otherwise: in dark
          // that shows, and the pixel is held to that blend of the measured
          // colours in place of the reference's.
          const { under, line } = layersAt(name, expected);
          if (mode.linear && page.theme === 'dark' && under.some(ink => ink[3] < 1)) {
            const ground = under.reduce((below, ink) => over(ink, below, true), theirs.backdrop);
            const blended = line ? over(line, ground) : ground;
            if (apart(blended, found[name]) <= PIXEL) {
              tally.blended++;
              const kind = `${name.includes('line') ? 'lines' : 'grounds'} at ${state}`;
              tally.kinds[kind] = (tally.kinds[kind] ?? 0) + 1;
              continue;
            }
          }
          tally.largest[name] = Math.max(tally.largest[name] ?? 0, difference);
          at('table-row/row', `pixel ${name}`, bytes(color), bytes(found[name]));
        }
      }
      await mouse(cdp, AWAY);
    }
  });
}

export function canvasCheck({ origin, system, spec, data, page, report }) {
  const ids = Object.keys(spec.parts);
  const parts = Object.fromEntries(ids.map(id => [id, new Map(expand(data.parts[id]))]));
  const row = data.component === 'table-row';
  const states = page.states;
  const tally = {
    cells: Object.fromEntries(MODES.map(mode => [mode.name, new Set()])),
    covered: new Set(), reads: 0, pixels: 0, blended: 0, content: 0, replaced: 0, largest: {}, off: {}, kinds: {},
  };
  const covered = new Map();
  const differ = (part, cell, property, expected, found) => report({ component: data.component, part, cell }, 'webgpu', property, expected, found);
  const instances = product(spec.axes).map(axis => ({ axis, specimen: fill(spec.specimen, axis), samples: row }));
  const query = `?component=${spec.page}&${new URLSearchParams(page.query)}`;
  const address = fill(system.url, { component: spec.page, ...page.query });
  const reference = new Map();
  const colors = new Map();
  const readers = SCALES.map(scale => () => readReference(`${origin}/${address}`, instances, states, scale, reference));
  const parseColors = async () => {
    const used = [...new Set(ids.flatMap(id => [...parts[id].values()].flatMap(({ style }) => [
      wanted(style.color), wanted(style['background-color']),
      wanted(style['border-top-color']), wanted(style['border-bottom-color']),
    ])))];
    await withPage(`${origin}/${address}`, async cdp => {
      const found = await evaluate(cdp, `(${parse})(${JSON.stringify(used)})`);
      used.forEach((color, i) => colors.set(color, found[i]));
    }, { coldStart: true });
  };
  const options = { parts, page, data, reference, colors, differ, ours: spec.verify.ours ?? [] };
  const pages = PAGES[data.component].map(show => [show, instances.filter(({ axis }) => show === 'cells' || axis.section === show)]);
  const tasks = MODES.flatMap(mode => SCALES.flatMap(scale => pages.map(([show, shown]) => async () => {
    const run = `${mode.name} ${scale}x`;
    const own = { ...tally, covered: new Set(), off: {}, kinds: {} };
    for (const name of COUNTS) own[name] = 0;
    await readCanvas(`${origin}/webgpu.html${query}&show=${show}${mode.query}`, mode, scale, states, shown,
      { ...options, tally: own });
    for (const name of COUNTS) tally[name] += own[name];
    for (const [kind, count] of Object.entries(own.kinds)) tally.kinds[kind] = (tally.kinds[kind] ?? 0) + count;
    for (const [what, value] of Object.entries(own.off)) tally.off[what] = Math.max(tally.off[what] ?? 0, value);
    covered.set(run, new Set([...covered.get(run) ?? [], ...own.covered]));
  })));
  // Measured data that nothing was compared with is not checked by anything.
  const after = () => {
    for (const id of ids) {
      for (const key of parts[id].keys()) {
        const values = cellValues(key);
        if (values.theme !== page.theme || values.dir !== page.dir) continue;
        for (const run of MODES.flatMap(mode => SCALES.map(scale => `${mode.name} ${scale}x`))) {
          if (!covered.get(run)?.has(`${id} ${key}`)) differ(id, `${key} ${run}`, 'comparisons', 'some', 'none');
        }
      }
    }
    const here = `${data.component} ${page.theme} ${page.dir}`;
    const spotted = row ? instances.reduce((sum, { axis }) => sum + (axis.section === 'footer' ? 5 : 4), 0) : 0;
    const expected = MODES.length * SCALES.length * states.length * spotted;
    if (tally.pixels !== expected) differ(ids[0], `${page.theme} ${page.dir}`, 'pixels', expected, tally.pixels);
    if (tally.blended) {
      console.log(`${here}: ${tally.blended} of ${tally.pixels} pixels not compared with the reference's, but with `
        + 'the linear blend of the measured colours: in dark, linear light blends a half transparent ground otherwise'
        + ` (${Object.entries(tally.kinds).sort().map(([kind, count]) => `${count} ${kind}`).join(', ')})`);
    }
    if (tally.replaced) {
      console.log(`${here}: ${tally.replaced} texts not compared, each the first of a selected row, where ours has `
        + 'the checkbox that selects it');
    }
    console.log(`${here}: ${tally.content} texts${row ? '' : ' and checkboxes'} compared in ${tally.reads} reads`);
    console.log(`${here}: largest difference of a text from the reference, px: `
      + Object.entries(tally.off).map(([what, value]) => `${what} ${rounded(value)}`).join(', '));
    console.log(`${here}: no text compared by its ink, which the text renderer of all components paints otherwise`);
    return tally;
  };
  return { before: [parseColors, ...readers], tasks, after };
}
