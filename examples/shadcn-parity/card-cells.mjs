// Every stored cell of the Card on the WebGPU page of its specimens, linear and
// direct, at one and two device pixels to a CSS pixel.
//
// Compared: the boxes of the parts; every shape painted for the Card, its cover
// and its footer, with the measured values; a cover in a ratio's frame, on the
// placed page, by its corners; and pixels, with the reference's page.
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_BACKDROP, trackMessagePaint } from './canvas-paint.mjs';
import { evaluate, withPage } from './measure-input-text.mjs';
import { adapterKind } from './viewer-results.mjs';
import { cellValues, expand, fill, matches } from './measured/measure.mjs';
import { apart, bytes, over, parse, settle, shadows, steps, wanted } from './measured/verify-canvas.mjs';

const BOX = 0.05;
// How far a shape may be from a box and still be taken for one painted at it.
const SAME = 0.5;
// How far, in 8 bits, a colour may be from what CSS shows.
const PAINTED = 1;
const PIXEL = 1;
const SCALES = [1, 2];
const MODES = [
  { name: 'linear', query: '', linear: true },
  { name: 'direct', query: '&canvasRenderMode=direct', linear: false },
];
const SIDES = ['x', 'y', 'width', 'height'];
const CORNERS = ['top-left', 'top-right', 'bottom-right', 'bottom-left'];
// The pixels around a Card that are read with it.
const MARGIN = 8;
// The parts whose box may be as wide as their column: their text's place counts.
const TEXTS = ['card/title', 'card/description'];
// How far along its diagonal a rounded corner cuts in, per pixel of radius.
const CUT = 1 - Math.SQRT1_2;
// The canvas shows the Cards of one size, with or without a footer, at a time: a
// software adapter needs minutes for the first frame of all of them.
const PAGES = ['size', 'footer'];
const HEIGHT = 1200;
// The tallest texture a WebGPU device has to take.
const TEXTURE = 8192;

export const slot = id => id.replace('/', '-');

const rounded = value => Number(value.toFixed(3));
const near = (a, b, within) => a.every((v, i) => Math.abs(v - b[i]) <= within);
const grown = ([x, y, width, height], by) => [x - by, y - by, width + 2 * by, height + 2 * by];
const inside = ([x, y, width, height], [bx, by, bw, bh]) => x >= bx - SAME && y >= by - SAME
  && x + width <= bx + bw + SAME && y + height <= by + bh + SAME;
const seen = color => (color?.[3] ?? 0) > 0;
const measuredRadii = style => CORNERS.map(corner => parseFloat(wanted(style[`border-${corner}-radius`])));

// The radius each corner of a shape shows: its own, or that of a rounded clip
// that cuts further in there.
export function shownRadii({ rect: [x, y, width, height], radii, clips }) {
  return CORNERS.map((_, i) => clips.reduce((radius, clip) => {
    const [cx, cy, cw, ch] = clip.rect;
    const dx = i === 0 || i === 3 ? x - cx : cx + cw - (x + width);
    const dy = i < 2 ? y - cy : cy + ch - (y + height);
    return clip.radii[i] > 0 ? Math.max(radius, clip.radii[i] - (dx + dy) / 2 / CUT) : radius;
  }, Math.min(radii?.[i] ?? NaN, width / 2, height / 2)));
}

// What one Card was painted with against the cells of the parts it has.
export function compareCard(differ, spec, cells, card, { axis, backdrop, linear, colors, mirrored }) {
  const color = value => colors.get(wanted(value));
  const [left, top, width] = card.box;
  const relative = ([x, y, w, h]) => [x - left, y - top, w, h];
  const radii = (part, shape, expected, what = 'radius') => shownRadii(shape).forEach((found, i) => {
    if (!(Math.abs(found - expected[i]) <= 0.01)) differ(part, `${what} ${CORNERS[i]}`, expected[i], rounded(found));
  });
  const paint = (part, what, ink, expected, under, painted) => {
    const found = over(ink, painted, linear);
    const want = over(expected, under);
    if (apart(found, want) > PAINTED) differ(part, what, `${bytes(want)} on screen`, `${bytes(found)} from ${ink.map(v => v.toFixed(3))}`);
    return found;
  };
  const box = (part, what, found, expected, sides = SIDES) => sides.forEach(side => {
    const i = SIDES.indexOf(side === 'start' ? 'x' : side);
    let [value, want] = [found[i], expected[i]];
    if (side === 'start' && mirrored) [value, want] = [width - value - found[2], width - want - expected[2]];
    if (!(Math.abs(value - want) <= BOX)) differ(part, `${what} ${side}`, rounded(want), rounded(value));
  });
  const measured = id => SIDES.map(side => cells[id].box[side]);

  if (card.size !== axis.size) differ('card/root', 'data-size', axis.size, card.size);
  for (const [id, part] of Object.entries(spec.parts)) {
    const found = id === 'card/root' ? card.box : card.parts[slot(id)];
    if (!matches(part.when, axis)) {
      if (found) differ(id, 'part', 'absent', 'present');
      continue;
    }
    if (!found) differ(id, 'part', 'present', 'absent');
    else if (id === 'card/root') box(id, 'box', relative(found), measured(id), ['width', 'height']);
    else box(id, 'box', relative(found), measured(id), TEXTS.includes(id) ? ['start', 'y', 'height'] : SIDES);
  }

  // A shape that shows nothing is as good as none.
  const shapes = card.shapes.map((shape, order) => ({ ...shape, order }))
    .filter(shape => shape.kind === 'image' || shape.kind === 'shadow' || shape.kind === 'backdrop'
      || seen(shape.fill) || seen(shape.border?.color));
  const leftOver = new Set(shapes);
  const take = test => [...leftOver].filter(test).map(shape => (leftOver.delete(shape), shape));
  const one = (part, what, list) => {
    if (list.length !== 1) differ(part, `${what} count`, 1, list.length);
    return list[0];
  };
  const whole = shape => {
    if (shape.opacity !== 1 || shape.layers) differ('card/root', 'opacity or layer', 'none', `${shape.opacity}, ${shape.layers}`);
  };
  shapes.forEach(whole);

  const root = cells['card/root'].style;
  for (const shape of take(shape => shape.kind === 'shadow' || shape.kind === 'backdrop')) {
    const { blur, spread } = shape.shadow ?? {};
    differ('card/root', shape.kind, 'none', `blur ${blur} spread ${spread}`);
  }

  // The image, which only a Card with a cover has.
  const images = take(shape => shape.kind === 'image');
  if (!cells['card/cover']) {
    if (images.length) differ('card/cover', 'image count', 0, images.length);
  } else {
    const image = one('card/cover', 'image', images);
    if (image) {
      box('card/cover', 'image', relative(image.rect), measured('card/cover'));
      radii('card/cover', image, measuredRadii(cells['card/cover'].style));
    }
  }

  // The surface: what is painted at the Card's own box.
  const surface = take(shape => near(shape.rect, card.box, SAME));
  const background = color(root['background-color']);
  let under = over(background, backdrop), painting = under;
  const ground = one('card/root', 'fill', surface.filter(shape => seen(shape.fill)));
  if (ground) {
    painting = paint('card/root', 'fill', ground.fill, background, backdrop, backdrop);
    radii('card/root', ground, measuredRadii(root));
    if (images.some(image => image.order < ground.order)) differ('card/root', 'fill order', 'under the cover', 'over it');
  }
  for (const { border } of surface.filter(shape => seen(shape.border?.color))) {
    differ('card/root', 'border inside', 'none', `width ${rounded(border.width)}`);
  }

  // The ring: a band just outside the box.
  const [shadow, ...more] = shadows(root['box-shadow']);
  if (more.length || !shadow) differ('card/root', 'measured shadows', 1, shadow ? 1 + more.length : 0);
  if (shadow) {
    const spread = parseFloat(shadow.spread);
    const expected = grown(card.box, spread);
    const rings = take(shape => near(shape.rect, expected, SAME));
    if (!rings.length) differ('card/root', 'ring', wanted(shadow.color), 'none');
    else {
      const ring = one('card/root', 'ring', rings);
      box('card/root', 'ring', relative(ring.rect), relative(expected));
      radii('card/root', ring, measuredRadii(root).map(radius => radius + spread), 'ring radius');
      if (seen(ring.fill)) differ('card/root', 'ring fill', 'none', ring.fill.map(v => v.toFixed(3)).join(' '));
      if (!ring.border) differ('card/root', 'ring width', spread, 'no stroke');
      else {
        if (Math.abs(ring.border.width - spread) > 1e-3) differ('card/root', 'ring width', spread, rounded(ring.border.width));
        paint('card/root', 'ring colour', ring.border.color, color(shadow.color), backdrop, backdrop);
      }
    }
  }

  const footer = cells['card/footer'] && card.parts['card-footer'];
  if (footer) {
    const { style } = cells['card/footer'];
    const within = take(shape => inside(shape.rect, footer));
    const all = within.filter(shape => near(shape.rect, footer, SAME));
    const fillColor = color(style['background-color']);
    const ground = one('card/footer', 'fill', all.filter(shape => seen(shape.fill)));
    let painted = over(fillColor, painting);
    if (ground) {
      box('card/footer', 'fill', relative(ground.rect), relative(footer));
      painted = paint('card/footer', 'fill', ground.fill, fillColor, under, painting);
      radii('card/footer', ground, measuredRadii(style));
    }
    for (const { border } of all.filter(shape => seen(shape.border?.color))) {
      differ('card/footer', 'border on every side', 'none', `width ${rounded(border.width)}`);
    }
    const lineWidth = parseFloat(wanted(style['border-top-width']));
    for (const side of ['right', 'bottom', 'left']) {
      const other = parseFloat(wanted(style[`border-${side}-width`]));
      if (other) differ('card/footer', `measured border-${side}-width`, 0, other);
    }
    const lines = within.filter(shape => !all.includes(shape));
    if (!lines.length) differ('card/footer', 'line', wanted(style['border-top-color']), 'none');
    else {
      const line = one('card/footer', 'line', lines);
      box('card/footer', 'line', relative(line.rect), [...relative(footer).slice(0, 3), lineWidth]);
      if (ground && line.order < ground.order) differ('card/footer', 'line order', 'over the fill', 'under it');
      if (!seen(line.fill) || seen(line.border?.color)) differ('card/footer', 'line', 'a filled band', 'a stroke');
      else paint('card/footer', 'line colour', line.fill, color(style['border-top-color']), over(fillColor, under), painted);
    }
  }

  for (const shape of leftOver) {
    differ('card/root', 'unexpected shape', 'none', `${shape.kind} at ${relative(shape.rect).map(rounded).join(' ')}`);
  }
}

// Where pixels are compared, from the Card's box. Each side places them by its
// own boxes, `[x, y, width, height]` from the Card's: a part out of place is a
// difference of its box, and here only the paint counts.
export function spots({ root, content, footer, cover }) {
  const [, , width, height] = root;
  return {
    // In the inline padding, clear of every text.
    'the fill': [4, content[1] + content[3] / 2],
    'the ring above': [width / 2, -0.5],
    'the ring below': [width / 2, height + 0.5],
    'the ring left': [-0.5, height / 2],
    'the ring right': [width + 0.5, height / 2],
    'outside the ring': [-2.5, height / 2],
    ...(footer && {
      'the footer\'s fill': [4, footer[1] + footer[3] / 2],
      // Each device pixel of the line at two, and its neighbours.
      'above the footer\'s line': [width / 2, footer[1] - 0.25],
      'the footer\'s line': [width / 2, footer[1] + 0.25],
      'the footer\'s line, lower half': [width / 2, footer[1] + 0.75],
      'below the footer\'s line': [width / 2, footer[1] + 1.25],
    }),
    // 1.5 px in from both sides: in the image of a square corner, and outside it
    // when rounded 14 px, whose edge the diagonal meets 4.1 px in.
    // The image is flat enough there for both renderers to resample it alike.
    ...(cover && {
      'the cover\'s lower left corner': [cover[0] + 1.5, cover[1] + cover[3] - 1.5],
      'the cover\'s lower right corner': [cover[0] + cover[2] - 1.5, cover[1] + cover[3] - 1.5],
    }),
  };
}

// The reference's browser puts a 1 px ring or line on whole device pixels; the
// canvas antialiases it where its box ends between two. A pixel such an edge
// crosses cannot agree, so it is left out; the shapes still give the edge's
// place and colour.
export function crossed(name, { root, footer }, scale) {
  const edge = name === 'the ring above' ? root[1]
    : name === 'the ring below' ? root[1] + root[3]
      : name === 'the ring left' ? root[0]
        : name === 'the ring right' ? root[0] + root[2]
          : name.includes('footer\'s line') ? footer[1] : 0;
  return Math.abs(edge * scale - Math.round(edge * scale)) > 0.01;
}

// The boxes the cells measured, and those of them the canvas has in their place.
const measuredBoxes = cells => Object.fromEntries(['root', 'content', 'footer', 'cover']
  .map(name => [name, cells[`card/${name}`]?.box])
  .map(([name, box]) => [name, box && (name === 'root' ? [0, 0, box.width, box.height] : SIDES.map(side => box[side]))]));

export function paintedSpots(cells, card) {
  const [left, top, width, height] = card.box;
  const relative = rect => rect && [rect[0] - left, rect[1] - top, rect[2], rect[3]];
  const found = {
    root: [0, 0, width, height],
    content: card.parts['card-content'],
    footer: card.parts['card-footer'],
    cover: card.shapes.find(shape => shape.kind === 'image')?.rect,
  };
  return spots(Object.fromEntries(Object.entries(measuredBoxes(cells)).map(([name, box]) =>
    [name, box && (name === 'root' ? found.root : relative(found[name]) ?? box)])));
}

const around = ({ x, y, width, height }) => ({
  x: Math.floor(x) - MARGIN, y: Math.floor(y) - MARGIN,
  width: Math.ceil(width) + 2 * MARGIN, height: Math.ceil(height) + 2 * MARGIN,
});

const picked = (at, clip, scale, points) => `Object.fromEntries(Object.entries(${JSON.stringify(points)}).map(([name, [x, y]]) => {
  const i = 4 * (Math.floor((${at.y} + y - ${clip.y}) * ${scale}) * image.width + Math.floor((${at.x} + x - ${clip.x}) * ${scale}));
  return [name, [image.data[i] / 255, image.data[i + 1] / 255, image.data[i + 2] / 255]];
}))`;

async function size(cdp, scale, height) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height, deviceScaleFactor: scale, mobile: false });
  await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
}

async function readReference(url, spec, instances, scale, read) {
  await withPage(url, async cdp => {
    await size(cdp, scale, 1600);
    const ready = `document.fonts.ready.then(() => Promise.all([...document.images].map(i => i.decode()))).then(() => ${settle})`;
    await evaluate(cdp, ready, { awaitPromise: true });
    [read.backdrop] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    const height = await evaluate(cdp, 'document.documentElement.scrollHeight');
    await size(cdp, scale, Math.max(1600, height + 100));
    await evaluate(cdp, settle, { awaitPromise: true });
    for (const instance of instances) {
      const root = fill(spec.parts['card/root'].selector, { specimen: instance.specimen });
      const box = await evaluate(cdp, `(() => {
        const box = document.querySelector(${JSON.stringify(root)}).getBoundingClientRect();
        return { x: box.x + scrollX, y: box.y + scrollY, width: box.width, height: box.height };
      })()`);
      const clip = around(box);
      const { data } = await cdp.send('Page.captureScreenshot', { captureBeyondViewport: true, clip: { ...clip, scale: 1 } });
      read.pixels.set(`${scale} ${instance.id}`, await evaluate(cdp, `(async () => {
        const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
        const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
        context.drawImage(bitmap, 0, 0);
        const image = context.getImageData(0, 0, bitmap.width, bitmap.height);
        return ${picked(box, clip, scale, instance.spots)};
      })()`, { awaitPromise: true }));
    }
  }, { coldStart: true, scale });
}

// The canvas page of `url`, ready, with its report of the Cards.
async function onCanvas(url, mode, scale, height, run) {
  if (height * scale > TEXTURE) throw new Error(`${url}: the page is too tall to draw at ${scale}x`);
  await withPage(url, async cdp => {
    await size(cdp, scale, height);
    await cdp.send('Page.enable');
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', {
      source: `if (navigator.gpu) { ${CANVAS_BACKDROP}; (${trackMessagePaint})(); }`,
    });
    const previous = await evaluate(cdp, 'performance.timeOrigin');
    await cdp.send('Page.reload');
    // The first frame of these Cards took 45 s on four slow cores.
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
    const cards = await api('return JSON.parse(api.debug_painted_cards());');
    await run(cdp, cards, adapterKind(info) === 'software');
  }, { coldStart: true, scale });
}

async function readCanvas(url, mode, scale, { spec, instances, reference, tally, differ, colors, mirrored }) {
  await onCanvas(url, mode, scale, HEIGHT, async (cdp, cards, rounds) => {
    const run = `${mode.name} ${scale}x`;
    if (cards.length !== instances.length) {
      differ('card/root', run, 'cards', instances.length, cards.length);
      return;
    }
    const bottom = Math.max(...cards.map(({ box: [, y, , height] }) => y + height));
    if (bottom + MARGIN > HEIGHT) throw new Error(`${url}: a Card ends at ${bottom}, below the page`);
    const origin = await evaluate(cdp, `(() => {
      const box = document.querySelector('canvas').getBoundingClientRect();
      return { x: box.x + scrollX, y: box.y + scrollY };
    })()`);
    for (const [index, instance] of instances.entries()) {
      const card = cards[index];
      const at = (part, property, expected, found) => differ(part, `${instance.key} ${run}`, property, expected, found);
      compareCard(at, spec, instance.cells, card, {
        axis: instance.axis, backdrop: reference.backdrop, linear: mode.linear, colors, mirrored,
      });
      for (const id of Object.keys(instance.cells)) tally.covered.add(`${id} ${instance.cells[id].key} ${run}`);
      tally.cells[mode.name].add(`${instance.key} ${scale}`);
      const [x, y, width, height] = card.box;
      const box = { x: origin.x + x, y: origin.y + y, width, height };
      const clip = around(box);
      const found = await evaluate(cdp, `(async () => {
        await window.messagePaintDone();
        const image = await window.readMessagePaint(${clip.x} - scrollX, ${clip.y} - scrollY, ${clip.width}, ${clip.height});
        return ${picked(box, clip, scale, paintedSpots(instance.cells, card))};
      })()`, { awaitPromise: true });
      tally.reads++;
      const footer = card.parts['card-footer'];
      const edges = { root: [box.x, box.y, width, height], footer: [0, footer ? origin.y + footer[1] : 0] };
      for (const [name, color] of Object.entries(reference.pixels.get(`${scale} ${instance.id}`))) {
        if (crossed(name, edges, scale)) {
          tally.crossed++;
          continue;
        }
        const difference = apart(color, found[name]);
        tally.pixels++;
        tally.largest[name] = Math.max(tally.largest[name] ?? 0, difference);
        // A software adapter blends in 8 bits of linear light: half a step there.
        if (difference > PIXEL && !(rounds && mode.linear && steps(color, found[name]) <= 0.5)) {
          at('card/root', `pixel ${name}`, bytes(color), bytes(found[name]));
        }
      }
    }
  });
}

// A cover in a ratio's frame has the corners of a bare one.
async function readFramed(url, mode, { cell, tally, differ }) {
  await onCanvas(url, mode, 1, 900, async (cdp, cards) => {
    const at = (property, expected, found) => differ('card/cover', `${cell.key} framed ${mode.name}`, property, expected, found);
    const images = cards.flatMap(card => card.shapes).filter(shape => shape.kind === 'image');
    if (cards.length !== 1 || images.length !== 1) return at('framed cards and images', '1 and 1', `${cards.length} and ${images.length}`);
    const [, , width, height] = images[0].rect;
    if (!(Math.abs(height - width * 9 / 16) <= SAME)) at('framed height', rounded(width * 9 / 16), rounded(height));
    const expected = measuredRadii(cell.style);
    shownRadii(images[0]).forEach((found, i) => {
      if (!(Math.abs(found - expected[i]) <= 0.01)) at(`framed radius ${CORNERS[i]}`, expected[i], rounded(found));
    });
    tally.framed++;
  });
}

export function canvasCheck({ origin, system, spec, data, page, report }) {
  const ids = Object.keys(spec.parts);
  const parts = Object.fromEntries(ids.map(id => [id, new Map(expand(data.parts[id]))]));
  const tally = {
    cells: Object.fromEntries(MODES.map(mode => [mode.name, new Set()])),
    covered: new Set(), framed: 0, reads: 0, pixels: 0, crossed: 0, content: 0, largest: {},
  };
  const differ = (part, cell, property, expected, found) => report({ component: data.component, part, cell }, 'webgpu', property, expected, found);
  const instances = page.cells.map(({ axis, key }) => {
    const cells = {};
    for (const id of ids.filter(id => matches(spec.parts[id].when, axis))) {
      const cell = parts[id].get(key);
      if (cell) cells[id] = { ...cell, key };
      else differ(id, key, 'cell', 'one', 'none');
    }
    const specimen = fill(spec.specimen, axis);
    return { id: specimen, specimen, axis, key, cells, spots: spots(measuredBoxes(cells)) };
  });
  const query = `?component=${spec.page}&${new URLSearchParams(page.query)}`;
  const address = fill(system.url, { component: spec.page, ...page.query });
  const reference = { pixels: new Map(), backdrop: undefined };
  const colors = new Map();
  const readers = SCALES.map(scale => () => readReference(`${origin}/${address}`, spec, instances, scale, reference));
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
  const options = { spec, instances, reference, tally, differ, colors, mirrored: page.dir !== 'ltr' };
  const bare = instances.find(instance => instance.cells['card/cover']).cells['card/cover'];
  const placed = `?component=card-placed&cover=ratio&${new URLSearchParams(page.query)}`;
  const pages = [...Map.groupBy(instances, ({ axis }) => `${new URLSearchParams(PAGES.map(name => [name, axis[name]]))}`)];
  const tasks = MODES.flatMap(mode => [
    ...SCALES.flatMap(scale => pages.map(([shown, instances]) => () =>
      readCanvas(`${origin}/webgpu.html${query}&${shown}${mode.query}`, mode, scale, { ...options, instances }))),
    () => readFramed(`${origin}/webgpu.html${placed}${mode.query}`, mode, { cell: bare, tally, differ }),
  ]);
  // Measured data that nothing was compared with is not checked by anything.
  const after = () => {
    for (const id of ids) {
      for (const key of parts[id].keys()) {
        const values = cellValues(key);
        if (values.theme !== page.theme || values.dir !== page.dir) continue;
        for (const mode of MODES) {
          for (const scale of SCALES) {
            const run = `${mode.name} ${scale}x`;
            if (!tally.covered.has(`${id} ${key} ${run}`)) differ(id, `${key} ${run}`, 'comparisons', 'some', 'none');
          }
        }
      }
    }
    const here = `${page.theme} ${page.dir}`;
    const expected = MODES.length * SCALES.length
      * instances.reduce((sum, instance) => sum + Object.keys(instance.spots).length, 0);
    if (tally.pixels + tally.crossed !== expected) differ('card/root', here, 'pixels', expected, tally.pixels + tally.crossed);
    console.log(`${data.component} ${here}: ${tally.crossed} of ${expected} pixels left out, each crossed by an edge`);
    if (tally.framed !== MODES.length) differ('card/cover', here, 'framed covers', MODES.length, tally.framed);
    return tally;
  };
  return { before: [parseColors, ...readers], tasks, after };
}
