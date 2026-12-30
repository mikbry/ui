// The Scroll Area's bars, live against the reference, DOM and canvas: which bars
// there are and on which side, their track and thumb, the area's border, the
// first separators and the area's size (#1428). Every difference is listed.
// Also an area with both bars and a very long one, left to right and right to left.
//
// REFERENCE_DUMP=<file> also writes what was read from the reference.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { CANVAS_PAINT } from './canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const paths = { reference: 'viewer-reference/index.html', dom: 'mikui.html', canvas: 'webgpu.html' };
const examples = { demo: 'y', 'horizontal-demo': 'x', rtl: 'y' };
const states = ['rest', 'over the area', 'over the thumb', 'while scrolling', 'in the middle', 'at the end'];
// 1 px, and room for the float arithmetic of a difference of just that.
const TOLERANCE = 1.01;
const WHEEL = 100;
// The bars of each specimen (`src/viewer_scroll_area_specimens.rs`).
const specimens = { both: ['x', 'y'], long: ['y'] };
const directions = ['ltr', 'rtl'];
const specimenStates = ['rest', 'in the middle', 'at the end', 'back at the start'];
// Past every end: the area stops there.
const FAR = 100000;
// As in compare-viewer.mjs: a bar of the browser then takes its room.
const BARS_BESIDE = '--disable-features=OverlayScrollbar,OverlayScrollbars';
const BROWSERS = 3;

// Runs in a DOM page, the reference's and ours: the area, what of it is drawn
// and where it is scrolled. Places are relative to the area's border box.
function readDom(selector) {
  const root = document.querySelector(selector);
  if (!root) return { error: `no ${selector}` };
  const scroller = root.querySelector(':scope > [data-slot=scroll-area-viewport]') ?? root;
  const area = root.getBoundingClientRect();
  const place = element => {
    const r = element.getBoundingClientRect();
    return { x: r.x - area.x, y: r.y - area.y, width: r.width, height: r.height };
  };
  // Any CSS colour as sRGB bytes.
  const colour = value => {
    const probe = root.appendChild(document.createElement('i'));
    probe.style.color = `color-mix(in srgb, ${value} 100%, transparent)`;
    const found = getComputedStyle(probe).color;
    probe.remove();
    const parts = /^color\(srgb ([^)]*)\)$/.exec(found)?.[1].split(/[\s/]+/).map(Number);
    return parts ? [0, 1, 2, 3].map(i => Math.round((parts[i] ?? 1) * 255)) : found;
  };
  const radius = (element, box) => Math.min(parseFloat(getComputedStyle(element).borderTopLeftRadius), box.width / 2, box.height / 2);
  const bars = {};
  for (const bar of root.querySelectorAll('[data-slot=scroll-area-scrollbar]')) {
    if (!bar.getClientRects().length || getComputedStyle(bar).visibility === 'hidden') continue;
    const axis = bar.dataset.orientation === 'horizontal' ? 'x' : 'y';
    const thumb = bar.querySelector('[data-slot=scroll-area-thumb]');
    const track = place(bar);
    bars[axis] = {
      track,
      thumb: thumb && place(thumb),
      ...(thumb && { colour: colour(getComputedStyle(thumb).backgroundColor), radius: radius(thumb, place(thumb)) }),
    };
  }
  // Without this a gutter of 0 would say nothing: the browser's bars must take room.
  const probe = document.body.appendChild(document.createElement('div'));
  probe.style.cssText = 'position:absolute;visibility:hidden;width:100px;height:100px;overflow:scroll';
  const classic = probe.offsetWidth > probe.clientWidth;
  probe.remove();
  const style = getComputedStyle(root);
  const own = getComputedStyle(scroller);
  const px = name => parseFloat(own[name]);
  return {
    area: { width: area.width, height: area.height },
    at: { x: area.x, y: area.y },
    classic,
    border: {
      width: parseFloat(style.borderTopWidth), colour: colour(style.borderTopColor),
      radius: radius(root, area),
    },
    bars,
    // The room that a bar of the browser takes.
    gutter: {
      y: scroller.offsetWidth - scroller.clientWidth - px('borderLeftWidth') - px('borderRightWidth'),
      x: scroller.offsetHeight - scroller.clientHeight - px('borderTopWidth') - px('borderBottomWidth'),
    },
    separators: [...root.querySelectorAll('[data-slot=separator], .separator')].slice(0, 3).map(place),
    offset: { x: Math.abs(scroller.scrollLeft), y: scroller.scrollTop },
    max: { x: scroller.scrollWidth - scroller.clientWidth, y: scroller.scrollHeight - scroller.clientHeight },
  };
}

// Runs in a DOM page.
function scrollDom(selector, axis, to) {
  const root = document.querySelector(selector);
  const scroller = root.querySelector(':scope > [data-slot=scroll-area-viewport]') ?? root;
  const sign = axis === 'x' && getComputedStyle(scroller).direction === 'rtl' ? -1 : 1;
  scroller.scrollTo({ [axis === 'x' ? 'left' : 'top']: sign * to, behavior: 'instant' });
}

// Runs in the canvas page.
async function readCanvas(example) {
  const m = await import(new URL('./pkg-canvas/shadcn_parity.js', document.baseURI).href);
  const canvas = document.querySelector('canvas').getBoundingClientRect();
  const controls = JSON.parse(m.debug_example_controls()).filter(c => c.example === example);
  const found = controls.filter(c => c.kind === 'scroll-area');
  if (found.length !== 1) return { error: `${found.length} scroll areas` };
  const [area] = found;
  const near = (a, b) => Math.abs(a - b) <= 1.01;
  const same = (rect, box) => near(rect[0], box.x) && near(rect[1], box.y) && near(rect[2], box.width) && near(rect[3], box.height);
  const relative = box => ({ x: box.x - area.x, y: box.y - area.y, width: box.width, height: box.height });
  // Every shape of the page: the shapes of the largest view.
  const size = view => view.box[2] * view.box[3];
  const shapes = JSON.parse(m.debug_painted_views('flex-col')).sort((a, b) => size(b) - size(a))[0]?.shapes;
  if (!shapes) return { error: 'the canvas states no painted shapes' };
  const radius = (shape, box) => shape.radii && Math.min(shape.radii[0], box.width / 2, box.height / 2);

  // The painter states the box inside the border, or the border box.
  const inside = box => box.x >= area.x - 1 && box.y >= area.y - 1
    && box.x + box.width <= area.x + area.width + 1 && box.y + box.height <= area.y + area.height + 1;
  const bars = {};
  for (const bar of JSON.parse(m.debug_scrollbars())) {
    if (!inside(bar.box) || bar.box.width < area.width / 2 || bar.box.height < area.height / 2) continue;
    const axis = bar.track.height >= bar.track.width ? 'y' : 'x';
    if (bars[axis]) return { error: `two bars on the ${axis} axis` };
    const thumb = shapes.findLast(s => s.fill && same(s.rect, bar.thumb));
    bars[axis] = {
      track: relative(bar.track), thumb: relative(bar.thumb),
      radius: thumb ? radius(thumb, bar.thumb) : 'not painted',
    };
  }
  const outline = shapes.filter(s => s.border && same(s.rect, area));
  const border = outline.length
    ? { width: outline.at(-1).border.width, radius: radius(outline.at(-1), area) }
    : { width: 0 };
  // The painter's quad of each separator, scrolled as it is. The line above the
  // row is a separator too: it is wider than the area.
  const separators = JSON.parse(m.debug_painted_nodes()).nodes
    .filter(n => n.kind === 'separator' && n.example === example)
    .map(n => n.quads.length === 1 ? n.quads[0].rect : null)
    .filter(rect => !rect || rect[2] <= area.width).slice(0, 3)
    .map(rect => rect && relative({ x: rect[0], y: rect[1], width: rect[2], height: rect[3] }));
  return {
    area: { width: area.width, height: area.height },
    at: { x: area.x + canvas.x, y: area.y + canvas.y },
    border,
    bars,
    gutter: { x: 0, y: 0 },
    separators,
    offset: { x: area.offsetX, y: area.offset },
    max: null,
  };
}

// Runs in the canvas page: the colour drawn at each point. A screenshot of the
// canvas is blank with a software adapter, as CI has.
async function paintedAt(points) {
  const found = [];
  for (const [x, y] of points) {
    const { data } = await window.readMessagePaint(Math.floor(x), Math.floor(y), 1, 1);
    found.push([...data.slice(0, 3)]);
  }
  return found;
}

// Runs in the page: the screen's colour at each point of a screenshot of it.
async function pixelsOf(png, points) {
  const image = new Image();
  image.src = `data:image/png;base64,${png}`;
  await image.decode();
  const canvas = Object.assign(document.createElement('canvas'), { width: image.width, height: image.height });
  const context = canvas.getContext('2d', { willReadFrequently: true });
  context.drawImage(image, 0, 0);
  return points.map(([x, y]) => [...context.getImageData(Math.floor(x), Math.floor(y), 1, 1).data.slice(0, 3)]);
}

// The colours as they are on the screen, of the middle of each thumb and of the
// area's left border. What a pane states of a colour depends on how it blends.
async function addPixels(cdp, pane, state) {
  if (state.error) return state;
  const { at, area, bars } = state;
  const points = { border: [at.x, at.y + area.height / 2] };
  for (const [axis, { thumb }] of Object.entries(bars)) {
    if (thumb) points[axis] = [at.x + thumb.x + thumb.width / 2, at.y + thumb.y + thumb.height / 2];
  }
  const places = JSON.stringify(Object.values(points));
  const expression = pane === 'canvas' ? `(${paintedAt})(${places})`
    : `(${pixelsOf})('${(await cdp.send('Page.captureScreenshot', { format: 'png' })).data}', ${places})`;
  const found = await evaluate(cdp, expression, { awaitPromise: true });
  state.pixels = Object.fromEntries(Object.keys(points).map((key, i) => [key, found[i]]));
  return state;
}

async function measure(pane, theme) {
  const found = {};
  await withPane(pane, `component=scroll-area&theme=${theme}`, async cdp => {
    const mouse = (type, point, more) => cdp.send('Input.dispatchMouseEvent', { type, ...point, ...more });
    for (const [example, axis] of Object.entries(examples)) {
      const selector = JSON.stringify(pane === 'reference'
        ? `[data-example=${example}] [data-slot=scroll-area]` : `.sample-id-${example} .scroll-area`);
      const expression = pane === 'canvas'
        ? `(${readCanvas})(${JSON.stringify(example)})` : `(${readDom})(${selector})`;
      const read = reader(cdp, expression);
      if (pane !== 'canvas') await evaluate(cdp, `document.querySelector(${selector})?.scrollIntoView({ block: 'center', behavior: 'instant' })`);
      await mouse('mouseMoved', { x: 1, y: 1 });
      const readings = (found[example] = {});
      readings.rest = await rested(cdp, pane, read);
      if (readings.rest.error) continue;
      assert.ok(pane === 'canvas' || readings.rest.classic, `${pane} ${theme}: this browser draws its bars over the content`);
      const { at, area } = readings.rest;
      const centre = { x: at.x + area.width / 2, y: at.y + area.height / 2 };
      await mouse('mouseMoved', centre);
      readings['over the area'] = await rested(cdp, pane, read);
      // A pane without a bar gets the pointer where such a bar is.
      const thumb = readings.rest.bars[axis]?.thumb;
      await mouse('mouseMoved', thumb
        ? { x: at.x + thumb.x + thumb.width / 2, y: at.y + thumb.y + thumb.height / 2 }
        : axis === 'y' ? { x: at.x + area.width - 6, y: at.y + 20 } : { x: at.x + 20, y: at.y + area.height - 6 });
      readings['over the thumb'] = await rested(cdp, pane, read);
      await mouse('mouseMoved', centre);
      const wheel = delta => mouse('mouseWheel', centre,
        { deltaX: axis === 'x' ? delta : 0, deltaY: axis === 'y' ? delta : 0 });
      await wheel(WHEEL);
      let moving;
      for (let i = 0; i < 100; i++) {
        moving = await read();
        if (moving.offset?.[axis] > 0) break;
        await delay(10);
      }
      readings['while scrolling'] = await addPixels(cdp, pane, moving);
      await rested(cdp, pane, read);
      // The canvas is moved by its wheel: it states no offset to set.
      for (const [state, part] of [['in the middle', 0.5], ['at the end', 1]]) {
        if (pane === 'canvas') {
          const now = await read();
          const offset = now.offset?.[axis] ?? 0;
          await wheel(part === 1 ? 100000 : Math.round(targets[example] * part) - offset);
        } else {
          const { max } = await read();
          await evaluate(cdp, `(${scrollDom})(${selector}, '${axis}', ${Math.round(max[axis] * part)})`);
        }
        readings[state] = await rested(cdp, pane, read);
      }
    }
  });
  return found;
}

// A page's reading of `expression`, after two frames: a scroll event and what
// it moves come before them.
const reader = (cdp, expression) => () => evaluate(cdp,
  `new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(${expression}))))`,
  { awaitPromise: true });

// Until two readings of the places and the pixels agree.
async function rested(cdp, pane, read) {
  let before, now;
  for (let i = 0; i < 40; i++) {
    await delay(100);
    now = await addPixels(cdp, pane, await read());
    if (before && JSON.stringify(now) === JSON.stringify(before)) return now;
    before = now;
  }
  return { error: 'the area does not come to rest' };
}

// Every pane's window: what is read on the screen must be in it.
const sized = cdp => cdp.send('Emulation.setDeviceMetricsOverride', { width: 840, height: 1200, deviceScaleFactor: 1, mobile: false });

// Opens the canvas page with the reader of what it draws, which must be there
// before the page loads.
async function openCanvas(cdp, url) {
  await cdp.send('Page.enable');
  for (const source of CANVAS_PAINT) await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source });
  await cdp.send('Page.navigate', { url });
  const loaded = `location.href === ${JSON.stringify(url)} && document.documentElement?.dataset.smoke`;
  const deadline = Date.now() + Number(process.env.WEBGPU_SMOKE_REAL_WAIT_MS ?? 30000);
  let smoke;
  // The page's old context can go away under a question.
  while (!(smoke = await evaluate(cdp, loaded).catch(() => null))) {
    assert.ok(Date.now() < deadline, `${url} did not load`);
    await delay(100);
  }
  assert.equal(smoke, 'pass', url);
}

// Opens a viewer pane, ready to be read.
async function withPane(pane, query, run) {
  const url = `http://127.0.0.1:${port}/${paths[pane]}?${query}`;
  const canvas = pane === 'canvas';
  await withPage(canvas ? 'data:text/html,<html data-smoke="pass"></html>' : url, async cdp => {
    await sized(cdp);
    if (canvas) await openCanvas(cdp, `${url}&canvasRenderMode=readable`);
    await evaluate(cdp, `document.fonts.ready.then(() => Promise.all([...document.images].map(i => i.decode().catch(() => null))))`,
      { awaitPromise: true });
    // A wheel that nothing takes would move the page's picture for a moment.
    await evaluate(cdp, `document.documentElement.style.overscrollBehavior = document.body.style.overscrollBehavior = 'none'`);
    await delay(400);
    await run(cdp);
  }, { scrollbars: true, args: [BARS_BESIDE] });
}

// Ours with both bars and the very long one, moved to the reference's offsets.
async function measureSpecimens(pane, direction, reference) {
  const found = {};
  await withPane(pane, `component=scroll-area-specimens&theme=light&dir=${direction}`, async cdp => {
    for (const [example, axes] of Object.entries(specimens)) {
      const selector = JSON.stringify(`.sample-id-${example} .scroll-area`);
      const read = reader(cdp, pane === 'canvas'
        ? `(${readCanvas})(${JSON.stringify(example)})` : `(${readDom})(${selector})`);
      if (pane !== 'canvas') await evaluate(cdp, `document.querySelector(${selector})?.scrollIntoView({ block: 'center', behavior: 'instant' })`);
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 });
      const readings = (found[example] = {});
      readings.rest = await rested(cdp, pane, read);
      for (const state of specimenStates.slice(1)) {
        const now = await read();
        if (now.error) break;
        const to = axis => state === 'back at the start' ? -FAR
          : state === 'at the end' ? FAR : reference[example][state].offset[axis];
        if (pane === 'canvas') {
          // The wheel goes by the direction of the screen.
          const by = axis => axes.includes(axis)
            ? (Math.abs(to(axis)) === FAR ? to(axis) : Math.round(to(axis) - now.offset[axis])) : 0;
          await cdp.send('Input.dispatchMouseEvent', {
            type: 'mouseWheel',
            x: now.at.x + now.area.width / 2, y: now.at.y + now.area.height / 2,
            deltaX: direction === 'rtl' ? -by('x') : by('x'), deltaY: by('y'),
          });
        } else {
          for (const axis of axes) {
            await evaluate(cdp, `(${scrollDom})(${selector}, '${axis}', ${Math.max(0, to(axis))})`);
          }
        }
        readings[state] = await rested(cdp, pane, read);
      }
    }
  });
  return found;
}

// The reference's largest offset of each example: the canvas states none.
const targets = {};

const round = v => (typeof v === 'number' ? Math.round(v * 10) / 10 : v);
const show = v => JSON.stringify(v, (_, value) => round(value));
const side = (bar, area, axis) => axis === 'y'
  ? (bar.track.x + bar.track.width / 2 < area.width / 2 ? 'left' : 'right')
  : (bar.track.y + bar.track.height / 2 < area.height / 2 ? 'top' : 'bottom');

function compare(differences, pane, theme, example, state, want, got) {
  const differ = (what, expected, found) => differences.push({ pane, theme, example, state, what, expected: show(expected), found: show(found) });
  if (want.error || got?.error || !got) return differ('reading', want.error ?? 'read', got?.error ?? (got ? 'read' : 'not read'));
  const size = (what, a, b) => {
    if (!(typeof a === 'number' && typeof b === 'number' && Math.abs(a - b) <= TOLERANCE)) differ(what, a, b ?? 'not read');
  };
  // One step of 255 for the rounding of a blend.
  const colour = (what, a, b) => {
    if (!(Array.isArray(a) && Array.isArray(b) && a.every((v, i) => Math.abs(v - b[i]) <= 1))) differ(what, a, b ?? 'not read');
  };
  const box = (what, a, b) => {
    for (const key of ['x', 'y', 'width', 'height']) size(`${what} ${key}`, a[key], b?.[key]);
  };
  size('area width', want.area.width, got.area.width);
  size('area height', want.area.height, got.area.height);
  // A border of 1 px and none are 1 px apart: that one exists is exact.
  if (want.border.width > 0 !== got.border.width > 0) differ('border', want.border.width, got.border.width);
  else size('border width', want.border.width, got.border.width);
  if (got.border.width > 0) colour('border colour', want.pixels.border, got.pixels?.border);
  // The canvas states the radius with the border only.
  if (got.border.radius !== undefined) size('border radius', want.border.radius, got.border.radius);
  want.separators.forEach((separator, i) => {
    const found = got.separators[i];
    if (!found) return differ(`separator ${i + 1}`, separator, 'not read');
    box(`separator ${i + 1}`, separator, found);
  });
  for (const axis of ['x', 'y']) {
    const name = axis === 'x' ? 'horizontal bar' : 'vertical bar';
    if (got.gutter[axis] !== 0) differ(`room of the browser's ${name}`, 0, got.gutter[axis]);
    const a = want.bars[axis], b = got.bars[axis];
    if (!a || !b) {
      if (!!a !== !!b) differ(name, a ? 'drawn' : 'none', b ? 'drawn' : 'none');
      continue;
    }
    if (side(a, want.area, axis) !== side(b, got.area, axis)) differ(`${name} side`, side(a, want.area, axis), side(b, got.area, axis));
    if (!a.thumb || !b.thumb) {
      differ(`${name} thumb`, a.thumb ? 'drawn' : 'none', b.thumb ? 'drawn' : 'none');
      continue;
    }
    colour(`${name} thumb colour`, want.pixels[axis], got.pixels?.[axis]);
    size(`${name} thumb radius`, a.radius, b.radius);
    if (state !== 'while scrolling') {
      box(`${name} track`, a.track, b.track);
      box(`${name} thumb`, a.thumb, b.thumb);
      continue;
    }
    // The thumb is on its way: its size, and its place for this pane's offset.
    const [along, across, from] = axis === 'y' ? ['height', 'width', 'y'] : ['width', 'height', 'x'];
    const fixed = axis === 'y' ? 'x' : 'y';
    box(`${name} track`, a.track, b.track);
    size(`${name} thumb ${along}`, a.thumb[along], b.thumb[along]);
    size(`${name} thumb ${across}`, a.thumb[across], b.thumb[across]);
    size(`${name} thumb ${fixed}`, a.thumb[fixed], b.thumb[fixed]);
    const max = got.max?.[axis] ?? targets[example];
    const travel = b.track[along] - 2 - b.thumb[along];
    size(`${name} thumb ${from} for offset ${round(got.offset[axis])}`, b.track[from] + 1 + travel * got.offset[axis] / max, b.thumb[from]);
  }
}

// The reference's areas with both bars and very long, one direction.
async function measureBoth(direction) {
  const found = {};
  await withPage(`http://127.0.0.1:${port}/viewer-reference/scroll-area-both.html?dir=${direction}`, async cdp => {
    await sized(cdp);
    await delay(300);
    for (const [name, axes] of Object.entries(specimens)) {
      const selector = JSON.stringify(`[data-example=${name}] [data-slot=scroll-area]`);
      const read = reader(cdp, `(() => {
        const state = (${readDom})(${selector});
        const root = document.querySelector(${selector});
        const corner = [...root.children].find(e => !e.dataset.slot && getComputedStyle(e).position === 'absolute');
        state.corner = corner ? { width: corner.offsetWidth, height: corner.offsetHeight } : null;
        state.css = [...root.querySelectorAll('[data-slot=scroll-area-scrollbar]')].map(bar => {
          const style = getComputedStyle(bar);
          return { orientation: bar.dataset.orientation, inline: bar.getAttribute('style'),
            top: style.top, bottom: style.bottom, left: style.left, right: style.right, width: style.width, height: style.height };
        });
        return state;
      })()`);
      const readings = (found[name] = { rest: await rested(cdp, 'reference', read) });
      const { max } = readings.rest;
      for (const [state, part] of [['in the middle', 0.5], ['at the end', 1], ['back at the start', 0]]) {
        for (const axis of axes) {
          await evaluate(cdp, `(${scrollDom})(${selector}, '${axis}', ${Math.round(max[axis] * part)})`);
        }
        readings[state] = await rested(cdp, 'reference', read);
      }
      // Without these the comparison would say nothing.
      for (const [state, reading] of Object.entries(readings)) {
        assert.ok(!reading.error && Object.keys(reading.bars).sort().join() === axes.join()
          && axes.every(axis => reading.bars[axis].thumb && reading.max[axis] > 0),
          `reference ${direction} ${name} ${state}: ${reading.error ?? `bars ${Object.keys(reading.bars)}`}`);
      }
    }
  }, { scrollbars: true, args: [BARS_BESIDE] });
  // The reference's first thumb is shorter than the one that stays after a
  // scroll. Ours is always the latter (#1428), so its rest is compared with that.
  const first = found.both.rest.bars.y.thumb.height;
  assert.ok(Math.abs(first - 131.5) <= TOLERANCE, `reference ${direction}: the first vertical thumb is ${first}, not 131.5`);
  return found;
}

try {
  const started = Date.now();
  const themes = ['light', 'dark'];
  const readings = {};
  const measured = async (pane, theme) => {
    readings[`${pane} ${theme}`] = await measure(pane, theme);
  };
  const later = keys => Object.fromEntries(keys.map(key => {
    let done;
    const promise = new Promise(resolve => { done = resolve; });
    return [key, { promise, done }];
  }));
  const references = later(themes);
  const boths = later(directions);
  const both = {};
  execFileSync(`${here}viewer-reference/node_modules/.bin/esbuild`, ['viewer-reference/scroll-area-both.tsx', '--bundle',
    '--alias:cn=./viewer-reference/cn.ts', '--format=esm', '--minify', '--jsx=automatic', '--log-level=warning',
    '--outfile=dist/scroll-area-both.js'], { cwd: here, stdio: 'inherit' });
  const specimenReadings = {};
  const measuredSpecimens = (pane, direction) => async () => {
    await boths[direction].promise;
    // Its own job has said why it has none.
    if (both[direction]) specimenReadings[`${pane} ${direction}`] = await measureSpecimens(pane, direction, both[direction]);
  };
  // A few browsers at a time. Only the canvas waits: it is scrolled by the
  // reference's offsets.
  const jobs = [
    ...themes.map(theme => async () => {
      try {
        await measured('reference', theme);
        for (const [example, axis] of Object.entries(examples)) {
          const rest = readings[`reference ${theme}`][example].rest;
          // Without these the comparison would say nothing.
          assert.ok(!rest.error && rest.bars[axis]?.thumb && rest.max[axis] > WHEEL,
            `reference ${theme} ${example}: ${rest.error ?? 'no bar to compare with'}`);
          targets[example] = rest.max[axis];
        }
      } finally {
        references[theme].done();
      }
    }),
    ...directions.map(direction => async () => {
      try {
        both[direction] = await measureBoth(direction);
      } finally {
        boths[direction].done();
      }
    }),
    ...themes.map(theme => () => measured('dom', theme)),
    ...themes.map(theme => async () => {
      await references[theme].promise;
      await measured('canvas', theme);
    }),
    ...['dom', 'canvas'].flatMap(pane => directions.map(direction => measuredSpecimens(pane, direction))),
  ];
  const errors = [];
  await Promise.all(Array.from({ length: BROWSERS }, async () => {
    for (let job; (job = jobs.shift());) await job().catch(error => errors.push(error));
  }));
  if (errors.length) throw errors[0];
  if (process.env.REFERENCE_DUMP) {
    writeFileSync(process.env.REFERENCE_DUMP, JSON.stringify({
      light: readings['reference light'], dark: readings['reference dark'], both,
    }, (_, value) => round(value), 1));
  }

  const differences = [];
  for (const theme of themes) {
    for (const example of Object.keys(examples)) {
      for (const state of states) {
        for (const pane of ['dom', 'canvas']) {
          compare(differences, pane, theme, example, state,
            readings[`reference ${theme}`][example][state] ?? { error: 'not read' },
            readings[`${pane} ${theme}`][example]?.[state]);
        }
      }
    }
  }
  for (const direction of directions) {
    for (const [example, axes] of Object.entries(specimens)) {
      for (const state of specimenStates) {
        // `both` at rest: see `measureBoth`.
        const want = both[direction][example][example === 'both' && state === 'rest' ? 'back at the start' : state];
        for (const pane of ['dom', 'canvas']) {
          const got = specimenReadings[`${pane} ${direction}`]?.[example]?.[state];
          const name = `${example} ${direction}`;
          compare(differences, pane, 'light', name, state, want, got);
          if (!got || got.error) continue;
          // A long content hides many pixels of offset in one of the thumb.
          for (const axis of ['x', 'y']) {
            const offset = got.offset?.[axis];
            if (typeof offset === 'number' && Math.abs(offset - want.offset[axis]) <= TOLERANCE) continue;
            differences.push({ pane, theme: 'light', example: name, state, what: `offset ${axis}`,
              expected: show(want.offset[axis]), found: show(offset ?? 'not read') });
          }
        }
      }
    }
  }
  for (const d of differences) {
    console.log(`${d.pane} ${d.theme} ${d.example} ${d.state} | ${d.what}: expected ${d.expected}, found ${d.found}`);
  }
  console.log(`${((Date.now() - started) / 1000).toFixed(0)} s`);
  const count = pane => differences.filter(d => d.pane === pane).length;
  assert.equal(differences.length, 0, `${differences.length} differences (DOM ${count('dom')}, canvas ${count('canvas')})`);
  console.log('Verified the Scroll Area bars in DOM and canvas');
} finally {
  closeServer();
}
