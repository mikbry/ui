// Compares both renderers with the measured data, instance by instance.
//
//   node verify.mjs [--part <i>/<N>] [<component>...]
//
// With --part, one of N parts of about the same time (`pageParts` in
// measure.mjs). A page is one theme and direction of a component with "verify",
// or all of another component.
//
// Needs Chrome and a build (../build.sh). Each part's spec says how to find
// its instances: "every" on the reference pane, "web" in the DOM pane and
// "node" in the WebGPU pane. A spec with "verify" instead has every stored
// cell driven on the pages of its specimens (a part's "dom" finds it there
// where "web", the selector of its rules, matches others too): "renderers" says which are
// checked, "control" what takes the pointer and the keyboard in the DOM, and
// "skip" the axis values that are not on the page. verify-canvas.mjs says what
// "webgpu" also needs, among it "unhovered": the axis values of the instances
// the canvas cannot hover, and "unhoveredReason" why. A part with "when" (axis
// values) is looked for on those instances only. "canvasCheck" names a module that replaces it.
// "border" names the component and part whose cells hold the border's width,
// for a module that needs it where its own cells hold none. "ours" lists what
// ours has on purpose in place of the reference's: a part, "when" (axis values),
// a property, its exact "value" and the "reason", which only DOM reads. A value
// stored as "inherit" holds in DOM if ours follows its parent to the value that
// "inheritable" (beside "verify") gives the property. For an open panel, "verify.canvas" names what
// verify-panel-canvas.mjs reads. Every difference is printed, then the exit
// code is 1.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { CANVAS_API, CANVAS_BACKDROP, trackMessagePaint } from '../canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from '../measure-input-text.mjs';
import {
  angleApart, angleOf, boxes, cellValues, drive, easing, expand, fill, fixedPoint, layers, lost, matches as present,
  pageName, pageParts, pages, round, verifiedPages,
} from './measure.mjs';

import { PLACE, contentOf, targets } from './content.mjs';
import { canvasPage, over } from './verify-canvas.mjs';
import { verifyPanel } from './verify-panel.mjs';
import { verifyPositions } from './verify-positions.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const origin = `http://127.0.0.1:${port}`;
// Fractions of one cycle, one of them uneven, and one in the second cycle.
const TIMES = [0, 0.125, 0.25, 0.375, 0.5, 0.75, 0.83, 1.125];
// How far a CSS opacity may be from the reference's at the same time.
const DOM_OPACITY = 0.001;
// The same, computed back from what the painter was given in f32.
const PAINTED_OPACITY = 0.005;
// How far layout may move a length that is declared.
const SNAP = 0.02;
// How far a box may be from the measured one, in CSS pixels.
const BOX = 0.05;
// The same for what the canvas lays out, which may round to whole pixels.
const CANVAS_PLACE = 0.5;
// How far a turn may be from the reference's at the same time, in degrees.
const DOM_ANGLE = 0.1;
const PAINTED_ANGLE = 0.5;
// How long a page may take to load or settle.
const WAIT_MS = Number(process.env.WEBGPU_SMOKE_REAL_WAIT_MS ?? 30000);
const CORNERS = ['top-left', 'top-right', 'bottom-right', 'bottom-left'].map(c => `border-${c}-radius`);
// Marks of the data for a value that is not the part's own style.
const MARKS = ['inherited', 'instance', 'result'];

const differences = new Set();
// Notes are printed, and fail nothing. Each is a heading with its properties.
const notes = new Map();
const note = (heading, property) => notes.set(heading, (notes.get(heading) ?? new Set()).add(property));
const compared = { dom: 0, webgpu: 0, turns: { dom: 0, webgpu: 0 } };
// Part states and elements of content compared in DOM, by component.
const states = new Map(), contents = new Map();
const count = (tally, component) => tally.set(component, (tally.get(component) ?? 0) + 1);
// The cells, with and without override, that some instance was compared with.
const shown = new Set();
const differ = (at, renderer, property, expected, found) =>
  differences.add(`${at.component} ${at.part} ${at.cell} ${renderer} ${property}: expected ${expected}, found ${found}`);

// Pages that drive their own browser run side by side.
const BROWSERS = Math.min(8, availableParallelism());
// A software adapter draws on the same processors. On a small machine a page
// that draws all the time then runs with no other beside it.
const DRAWS_ALONE = availableParallelism() < 8;
let active = 0;
const waiting = [];
async function pooled(task) {
  while (active >= BROWSERS) await new Promise(resume => waiting.push(resume));
  active++;
  try {
    return await task();
  } finally {
    active--;
    waiting.shift()?.();
  }
}

// The functions below run in the page.
const settle = () => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));

// Colours as the browser converts them, in 8 bits.
function rgba(color) {
  const context = new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true });
  context.fillStyle = color;
  context.fillRect(0, 0, 1, 1);
  return [...context.getImageData(0, 0, 1, 1).data];
}

const instances = selector => [...document.querySelectorAll(selector)];
const exampleOf = element => element.closest('[data-example]')?.dataset.example ?? '';

// Each instance's animations at each time, with the clock stopped there. With
// `turned`, a selector of what turns inside an instance ('' for itself), each
// also says where it stands in what holds it and what it has at each time.
function readAnimations(selector, fractions, properties, duration, turned, holders) {
  return instances(selector).map(element => {
    const target = turned ? element.querySelector(`:scope ${turned}`) : element;
    const animations = target.getAnimations().filter(a => !(a instanceof CSSTransition));
    const timing = animations.map(a => {
      const { duration, iterations, delay, direction } = a.effect.getTiming();
      return {
        duration, delay, direction, iterations: iterations === Infinity ? 'infinite' : iterations,
        frames: a.effect.getKeyframes().map(k => [k.computedOffset, k.easing]),
      };
    });
    const at = fraction => {
      for (const a of animations) { a.pause(); a.currentTime = fraction * duration; }
    };
    if (turned === undefined) {
      const samples = fractions.map(fraction => {
        at(fraction);
        const style = getComputedStyle(element);
        return Object.fromEntries(properties.map(p => [p, style.getPropertyValue(p)]));
      });
      return { timing, samples };
    }
    at(0);
    const holder = element.closest(holders);
    const origin = holder?.getBoundingClientRect() ?? { x: 0, y: 0 };
    const box = element.getBoundingClientRect();
    const wrapper = element.closest('[data-specimen-place], [data-specimen-end]');
    const axis = wrapper.dataset.specimenPlace !== undefined ? 'place' : 'end';
    const own = getComputedStyle(element), moving = getComputedStyle(target);
    let behind;
    for (let node = (holder ?? element).parentElement; node && !behind; node = node.parentElement) {
      const color = rgba(getComputedStyle(node).backgroundColor);
      if (color[3] === 255) behind = color;
    }
    const samples = fractions.map(fraction => {
      at(fraction);
      const rect = element.getBoundingClientRect(), m = target.getScreenCTM();
      return {
        transform: getComputedStyle(target).transform,
        matrix: [m.a, m.b, m.c, m.d, m.e, m.f],
        centre: [rect.x + rect.width / 2 - origin.x, rect.y + rect.height / 2 - origin.y],
        origin: [origin.x, origin.y],
      };
    });
    return {
      axis, value: axis === 'place' ? wrapper.dataset.specimenPlace : wrapper.dataset.specimenEnd,
      held: !!holder, color: rgba(own.color),
      fade: holder ? Number(getComputedStyle(holder).opacity) : 1, behind: behind ?? rgba('Canvas'),
      box: { x: holder ? box.x - origin.x : 0, y: holder ? box.y - origin.y : 0, width: box.width, height: box.height },
      style: Object.fromEntries(properties.map(p => [p,
        (p.startsWith('animation') ? moving : own).getPropertyValue(p)])),
      timing, samples,
    };
  });
}

// Each instance's style at rest, that of a bare element in its place, and the
// first colour behind it.
function readStyles(selector) {
  for (const a of document.getAnimations()) a instanceof CSSTransition ? a.finish() : a.cancel();
  const all = element => {
    const style = getComputedStyle(element);
    return Object.fromEntries([...style].filter(p => !p.startsWith('--')).map(p => [p, style.getPropertyValue(p)]));
  };
  return instances(selector).map(element => {
    const style = all(element);
    const empty = document.createElement(element.localName);
    element.replaceWith(empty);
    const bare = all(empty);
    empty.replaceWith(element);
    let node = element.parentElement, backdrop;
    for (; node && !backdrop; node = node.parentElement) {
      const color = rgba(getComputedStyle(node).backgroundColor);
      if (color[3] === 255) backdrop = color;
    }
    return { example: exampleOf(element), style, bare, backdrop: backdrop ?? rgba('Canvas') };
  });
}

const inPage = (fn, ...args) =>
  `(() => { ${rgba}; const instances = ${instances}; const exampleOf = ${exampleOf}; ${lost}; return (${fn})(...${JSON.stringify(args)}); })()`;

// Waits for a page expression to hold.
async function until(cdp, expression, what) {
  for (const end = Date.now() + WAIT_MS; Date.now() < end;) {
    try {
      if (await evaluate(cdp, expression)) return;
    } catch {} // The page is being replaced.
    await delay(100);
  }
  throw new Error(`${what} after ${WAIT_MS} ms`);
}

async function open(url, selector, run) {
  await withPage(url, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 2000, deviceScaleFactor: 1, mobile: false });
    await motion(cdp, 'no-preference');
    await until(cdp, `!!document.querySelector(${JSON.stringify(selector)})`, `${url}: nothing matches ${selector}`);
    await evaluate(cdp, `document.fonts.ready.then(${settle})`, { awaitPromise: true });
    await run(cdp);
  }, { coldStart: true });
}

const motion = (cdp, value) => cdp.send('Emulation.setEmulatedMedia', { features: [
  { name: 'prefers-reduced-motion', value },
  { name: 'prefers-color-scheme', value: 'light' },
] });

// The colour on screen at the centre of each example's first instance.
async function screenPixels(cdp, selector) {
  const points = await evaluate(cdp, inPage(selector => {
    const first = new Map();
    for (const e of instances(selector)) if (!first.has(exampleOf(e))) first.set(exampleOf(e), e);
    return [...first].map(([example, e]) => {
      const box = e.getBoundingClientRect();
      return { example, x: Math.floor(box.x + box.width / 2), y: Math.floor(box.y + box.height / 2) };
    });
  }, selector));
  for (const point of points) {
    const { data } = await cdp.send('Page.captureScreenshot', {
      captureBeyondViewport: true, clip: { x: point.x, y: point.y, width: 1, height: 1, scale: 1 },
    });
    point.pixel = await evaluate(cdp, `(async () => {
      const image = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
      const context = new OffscreenCanvas(1, 1).getContext('2d');
      context.drawImage(image, 0, 0);
      return [...context.getImageData(0, 0, 1, 1).data].slice(0, 3);
    })()`, { awaitPromise: true });
  }
  return Object.fromEntries(points.map(p => [p.example, p.pixel]));
}

async function readPane(url, selector, animation, lowest, reference) {
  const read = {};
  await open(url, selector, async cdp => {
    read.animations = await evaluate(cdp, inPage(readAnimations, selector, TIMES, animation.properties, animation.duration));
    if (lowest !== undefined) {
      await evaluate(cdp, inPage(readAnimations, selector, [lowest], [], animation.duration));
      read.pixels = await screenPixels(cdp, selector);
    }
    read.styles = await evaluate(cdp, inPage(readStyles, selector));
    if (reference) return;
    // The animations above were cancelled: load them again.
    await motion(cdp, 'reduce');
    const previous = await evaluate(cdp, 'performance.timeOrigin');
    await evaluate(cdp, 'location.reload()');
    await until(cdp, `performance.timeOrigin !== ${previous} && document.readyState === 'complete'
      && document.querySelectorAll(${JSON.stringify(selector)}).length === ${read.styles.length}`, `${url}: not loaded again`);
    await evaluate(cdp, `(${settle})()`, { awaitPromise: true });
    read.still = await evaluate(cdp, inPage(selector => instances(selector)
      .map(e => ({ animations: e.getAnimations().length, opacity: getComputedStyle(e).opacity })), selector));
  });
  return read;
}

// The page's clock: counted, and held while pixels are read.
const CLOCK = `window.frameRequests = 0;
  const real = window.requestAnimationFrame.bind(window), cancel = window.cancelAnimationFrame.bind(window);
  const cancelled = new Set();
  window.requestAnimationFrame = callback => {
    window.frameRequests++;
    const id = real(function run(time) {
      if (!cancelled.has(id)) window.holdFrames ? real(run) : callback(time);
    });
    return id;
  };
  window.cancelAnimationFrame = id => { cancelled.add(id); cancel(id); };`;

// Every custom node of one kind, as the painter was given it.
const paintedNodes = kind => `const report = JSON.parse(api.debug_painted_nodes());
  report.nodes = report.nodes.filter(node => node.kind === ${JSON.stringify(kind)});
  return report;`;

// `report` is the script that reads what is painted. `lowest` is the time of
// the cycle left on the canvas when reduced motion starts.
async function readCanvas(url, report, animation, lowest) {
  const read = {};
  await withPage(url, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 2000, deviceScaleFactor: 1, mobile: false });
    await motion(cdp, 'no-preference');
    await cdp.send('Page.enable');
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', {
      source: `${CLOCK} if (navigator.gpu) { ${CANVAS_BACKDROP}; (${trackMessagePaint})(); }`,
    });
    const previous = await evaluate(cdp, 'performance.timeOrigin');
    await cdp.send('Page.reload');
    await until(cdp, `performance.timeOrigin !== ${previous} && document.documentElement.dataset.smoke === 'pass'`,
      `${url}: the canvas is not ready`);
    await delay(500);
    const run = expression => evaluate(cdp, `(async () => { const api = ${CANVAS_API}; ${expression} })()`, { awaitPromise: true });
    const painted = time => `api.set_animation_time(${time}); ${report}`;
    const frames = () => evaluate(cdp, 'window.frameRequests');
    const asked = async () => {
      const before = await frames();
      await delay(500);
      return await frames() - before;
    };
    // Waits for the clock to start or stop: a slow adapter is late with both.
    const askedUntil = async moving => {
      let count;
      for (const end = Date.now() + WAIT_MS; Date.now() < end;) {
        count = await asked();
        if (count > 0 === moving) break;
      }
      return count;
    };
    // The colour on the canvas at the centre of each example's first instance.
    const canvasPixels = async nodes => {
      const pixels = {};
      // Earlier frames can still be waiting for a slow adapter.
      await run(`await Promise.race([window.messagePaintDone(), new Promise((_, reject) =>
        setTimeout(() => reject(Error('The canvas is still drawing after ${WAIT_MS} ms')), ${WAIT_MS}))]);`);
      for (const { example, quads: [quad] } of nodes) {
        if (!quad || example in pixels) continue;
        const [x, y, width, height] = quad.rect;
        pixels[example] = await run(`const box = document.querySelector('canvas').getBoundingClientRect();
          const { data } = await window.readMessagePaint(box.x + ${Math.floor(x + width / 2)}, box.y + ${Math.floor(y + height / 2)}, 1, 1);
          return [...data].slice(0, 3);`);
      }
      return pixels;
    };
    // What stands still asks for no frames: waiting for some would take the whole limit.
    if (animation.duration > 0) {
      read.running = await askedUntil(true);

      // Off screen: a filler below the canvas is scrolled to.
      await evaluate(cdp, `document.body.insertAdjacentHTML('beforeend', '<div id="filler" style="height:6000px"></div>');
        window.scrollTo(0, document.documentElement.scrollHeight)`);
      read.hidden = await askedUntil(false);
      await evaluate(cdp, `document.querySelector('#filler').remove(); window.scrollTo(0, 0)`);
      read.shown = await askedUntil(true);
    }

    await evaluate(cdp, 'window.holdFrames = true');
    read.samples = [];
    for (const fraction of TIMES) read.samples.push(await run(painted(fraction * animation.duration / 1000)));
    read.rest = await run(painted('undefined'));
    // Leave the palest frame on the canvas: reduced motion has to replace it.
    const palest = await run(painted((lowest ?? 0) * animation.duration / 1000));
    read.pixels = await canvasPixels(palest.nodes);

    await motion(cdp, 'reduce');
    await delay(100);
    await evaluate(cdp, 'window.holdFrames = false');
    read.reduced = await askedUntil(false);
    // Read before asking the painter, which would draw the canvas again.
    read.stillPixels = await canvasPixels(read.rest.nodes);
    read.still = await run(report);
  }, { coldStart: true });
  return read;
}

// Every cell of one theme and direction, with and without each override.
function candidates(part, theme, dir) {
  const overrides = Object.entries(part.overrides).map(([name, cells]) => [name, new Map(expand(part, cells))]);
  return expand(part).filter(([key]) => {
    const cell = cellValues(key);
    return cell.theme === theme && cell.dir === dir && cell.state === 'rest';
  }).flatMap(([key, cell]) => [
    { name: key, ...cell },
    ...overrides.map(([name, cells]) => ({ name: `${key},${name}`, ...cells.get(key) })),
  ]);
}

const wanted = value => ['token', 'factor', 'mix'].some(name => value?.[name] !== undefined) ? value.value : value;
const own = value => !MARKS.some(mark => value?.[mark] !== undefined);
// A shadow is stored as its layers, or "none". A layer with no length stays
// under the box and draws nothing.
const drawn = list => list.filter(l => [l.x, l.y, l.blur, l.spread].some(length => parseFloat(length) !== 0))
  .map(layer => ({ ...layer, color: wanted(layer.color) }));
const PIXELS = /^-?[\d.]+px$/;
const matches = (want, found, property) => found !== undefined && (property === 'box-shadow'
  ? isDeepStrictEqual(drawn(layers(round(found))), want === 'none' ? [] : drawn(Array.isArray(want) ? want : layers(want)))
  : want === 'full' ? parseFloat(found) > 1e6
  // Layout snaps a declared length to its own grid.
  : PIXELS.test(want) && PIXELS.test(found) ? Math.abs(parseFloat(want) - parseFloat(found)) < SNAP
  // The generated keyframes have a name of their own: only that there are some.
  // `ease` and its curve are one timing.
  : property === 'animation-timing-function' ? String(easing(found)) === String(easing(want))
  : property === 'animation-name' ? (want === 'none') === (found === 'none')
    : round(found) === want);

// The cell closest to what the reference's instance shows.
function choose(at, part, theme, instance) {
  const properties = style => Object.entries(style).filter(([property, value]) => own(value) && property in instance.style);
  const apart = cell => properties(cell.style)
    .filter(([property, value]) => !matches(wanted(value), instance.style[property], property)).length;
  const found = candidates(part, theme, instance.style.direction)
    .map(cell => [apart(cell), cell]).sort((a, b) => a[0] - b[0])[0]?.[1];
  if (!found) throw new Error(`no cell for theme=${theme},dir=${instance.style.direction}`);
  for (const property of found.differs) {
    const value = found.style[property];
    if (value !== undefined && own(value) && !matches(wanted(value), instance.style[property], property)) {
      differ({ ...at, cell: `${found.name},${at.cell}` }, 'reference', property, wanted(value), instance.style[property]);
    }
  }
  return found;
}

// Every stored property. One the part does not set may also have what the
// example gives the reference's instance, or what the pane gives a bare element.
// `said` names what the part sets: none of that may have another value.
function compareStyle(at, data, cell, reference, ours, said = new Set([...cell.differs, ...cell.target])) {
  for (const [property, value] of Object.entries(cell.style)) {
    if (!own(value)) continue;
    const found = ours.style[property];
    if (found === undefined) {
      note('not known to this browser', property);
      continue;
    }
    const want = wanted(value);
    if (want === 'inherit') {
      if (!ours.follows?.includes(property)) differ(at, 'dom', property, want, `${found}, not its parent's`);
      continue;
    }
    if (matches(want, found, property)) continue;
    // No minimum is declared: `auto` resolves to 0px outside a flex box.
    if (want === 'auto' && property.startsWith('min-') && found === '0px') {
      note('0px where no minimum is declared', property);
      continue;
    }
    const unset = !said.has(property);
    if (unset && found === reference.style[property]) {
      note('not the part\'s own, as the example sets it on the reference', property);
      continue;
    }
    if (unset && found === ours.bare[property]) {
      note('not the part\'s own, as the pane sets it on a bare element', property);
      continue;
    }
    differ(at, 'dom', property, typeof want === 'object' ? JSON.stringify(want) : want, found);
  }
  for (const property of Object.keys(ours.style)) {
    if (!(property in cell.style) && !(property in data.excluded)) note('not in the data', property);
  }
  if (ours.style.direction !== reference.style.direction) {
    differ(at, 'dom', 'direction', reference.style.direction, ours.style.direction);
  }
}

function compareTiming(at, cell, ours) {
  if (ours.timing.length !== cell.animations.length) {
    return differ(at, 'dom', 'animations', cell.animations.length, ours.timing.length);
  }
  cell.animations.forEach((animation, i) => {
    const timing = ours.timing[i];
    for (const name of ['delay', 'duration', 'iterations', 'direction']) {
      if (timing[name] !== animation[name]) differ(at, 'dom', `animation ${name}`, animation[name], timing[name]);
    }
    // A keyframe the reference does not write out may be left out of ours.
    for (const { offset, easing: curve, properties } of animation.keyframes) {
      const found = timing.frames.find(frame => Math.abs(frame[0] - offset) < 1e-4);
      const written = Object.values(properties).some(value => value?.own === undefined);
      if (!found) {
        if (written) differ(at, 'dom', `keyframe at ${offset}`, 'one', 'none');
      } else if (offset < 1 && String(easing(found[1])) !== String(curve)) {
        differ(at, 'dom', `easing at ${offset}`, curve, easing(found[1]));
      }
    }
  });
}

const distance = (a, b) => Math.abs(Number(a) - Number(b));

function compareSamples(at, renderer, expected, found, tolerance, apart = distance) {
  TIMES.forEach((time, i) => {
    for (const [property, value] of Object.entries(expected.samples[i])) {
      const ours = found(i)[property];
      if (!(apart(ours, value) <= tolerance)) {
        differ(at, renderer, `${property} at ${time} of the cycle`, Number(value).toFixed(4), Number(ours).toFixed(4));
      }
    }
  });
}

const decode = v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
const encode = v => v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055;

// The CSS opacity that gives the pixel the painter's opacity gives over the
// reference's backdrop.
function cssOpacity(quad, backdrop, linear) {
  // A quad that is not faded has no opacity to solve for.
  if (!linear || quad.opacity === 1) return quad.opacity;
  const behind = backdrop.slice(0, 3).map(v => v / 255);
  const channel = [0, 1, 2].sort((a, b) =>
    Math.abs(quad.fill[b] - behind[b]) - Math.abs(quad.fill[a] - behind[a]))[0];
  const [ours, under, alpha] = [quad.fill[channel], behind[channel], quad.fill[3]];
  if (Math.abs(ours - under) < 1 / 255) return quad.opacity;
  const share = alpha * quad.opacity;
  return (encode(share * decode(ours) + (1 - share) * decode(under)) - under) / (alpha * (ours - under));
}

function compareQuad(at, cell, quad, backdrop, linear, color) {
  const want = color(wanted(cell.style['background-color']));
  const [, , width, height] = quad.rect;
  if (!(width > 0 && height > 0)) differ(at, 'webgpu', 'painted size', 'more than 0', [width, height]);
  const found = quad.fill.map(v => Math.round(v * 255));
  // A translucent colour is solved for the canvas's target: what it shows over
  // the reference's backdrop is what has to agree.
  const under = backdrop.slice(0, 3).map(v => v / 255);
  const shown = (fill, inLinear) => over(fill, under, inLinear).map(v => Math.round(v * 255));
  const [expected, painted] = want[3] < 255
    ? [shown(want.map(v => v / 255), false), shown(quad.fill, linear)] : [want, found];
  if (expected.some((v, i) => Math.abs(v - painted[i]) > 1)) differ(at, 'webgpu', 'fill', want, found);
  const half = Math.min(quad.rect[2], quad.rect[3]) / 2;
  const clamp = radius => Math.min(radius, half);
  const radii = CORNERS.map(corner => wanted(cell.style[corner]))
    .map(radius => clamp(radius === 'full' ? Infinity : parseFloat(radius)));
  if (radii.some((radius, i) => Math.abs(radius - clamp(quad.radii[i])) > 0.01)) {
    differ(at, 'webgpu', 'radii', radii, quad.radii.map(clamp));
  }
  const bordered = ['top', 'right', 'bottom', 'left'].some(side => cell.style[`border-${side}-width`] !== '0px');
  if (quad.stroke !== bordered) differ(at, 'webgpu', 'stroke', bordered, quad.stroke);
  const opacity = cssOpacity(quad, backdrop, linear);
  if (!(Math.abs(opacity - Number(cell.style.opacity)) <= PAINTED_OPACITY)) {
    differ(at, 'webgpu', 'opacity', cell.style.opacity, opacity.toFixed(4));
  }
}

const grouped = list => list.reduce((groups, item) => groups.set(item.example, [...groups.get(item.example) ?? [], item]), new Map());

// The reference's instances with ours, by example and order.
function paired(at, renderer, reference, ours) {
  const found = grouped(ours);
  return [...grouped(reference)].flatMap(([example, list]) => {
    const other = found.get(example) ?? [];
    found.delete(example);
    if (other.length !== list.length) differ({ ...at, cell: `${at.cell},${example}` }, renderer, 'instances', list.length, other.length);
    return list.slice(0, other.length).map((item, i) => [item, other[i], `${example}#${i}`]);
  }).concat([...found].flatMap(([example, list]) => {
    differ({ ...at, cell: `${at.cell},${example}` }, renderer, 'instances', 0, list.length);
    return [];
  }));
}

const json = path => JSON.parse(readFileSync(path, 'utf8'));
const colors = new Map();

async function verifyPart(system, data, id, spec, theme, dir, { page, byExample } = {}) {
  const part = data.parts[id];
  const at = { component: data.component, part: id, cell: `theme=${theme},dir=${dir}` };
  const address = fill(system.url, { component: page ?? data.component, ...system.themes[theme], ...system.directions[dir] });
  const query = new URL(address, origin).search;

  const all = candidates(part, theme, dir).flatMap(cell => cell.animations);
  const properties = [...new Set(all.flatMap(a => a.keyframes.flatMap(k => Object.keys(k.properties))))];
  const duration = all[0]?.duration ?? 0;
  // Where the pulse is palest.
  const lowest = all[0]?.keyframes.filter(k => k.properties.opacity?.own === undefined && k.properties.opacity !== undefined)
    .sort((a, b) => a.properties.opacity - b.properties.opacity)[0]?.offset;
  const animation = { properties, duration };

  const reference = await readPane(`${origin}/${address}`, spec.every, animation, lowest, true);
  const dom = await readPane(`${origin}/mikui.html${query}`, spec.web, animation, lowest, false);
  const canvas = await readCanvas(`${origin}/webgpu.html${query}`, paintedNodes(spec.node), animation, lowest);
  const referenceList = reference.styles.map((item, i) => ({ ...item, animation: reference.animations[i] }));
  if (!referenceList.length) throw new Error(`${address}: no instance`);

  const cells = new Map();
  referenceList.forEach((item, i) => {
    cells.set(item, choose({ ...at, cell: `${item.example}#${i}` }, part, theme, item));
  });
  for (const cell of cells.values()) shown.add(`${at.component} ${id} ${cell.name}`);
  const wantedColors = [...new Set([...cells.values()].map(cell => wanted(cell.style['background-color'])))]
    .filter(color => !colors.has(color));
  if (wantedColors.length) {
    await withPage(`${origin}/${address}`, async cdp => {
      const found = await evaluate(cdp, inPage(list => list.map(rgba), wantedColors));
      wantedColors.forEach((color, i) => colors.set(color, found[i]));
    }, { coldStart: true });
  }

  // A specimens page can have separators of other components in examples that
  // the reference's selector finds nothing in.
  const examples = new Set(referenceList.map(item => item.example));
  const held = list => byExample ? list.filter(item => examples.has(item.example)) : list;
  const domList = held(dom.styles.map((item, i) => ({ ...item, animation: dom.animations[i], still: dom.still[i] })));
  for (const [theirs, ours, name] of paired(at, 'dom', referenceList, domList)) {
    const cell = cells.get(theirs);
    const here = { ...at, cell: `${cell.name},${name}` };
    compared.dom++;
    compareStyle(here, data, cell, theirs, ours);
    compareTiming(here, cell, ours.animation);
    compareSamples(here, 'dom', theirs.animation, i => ours.animation.samples[i], DOM_OPACITY);
    if (cell.animations.length) {
      if (ours.still?.animations !== 0) differ(here, 'dom', 'animations under reduced motion', 0, ours.still?.animations);
      if (ours.still?.opacity !== '1') differ(here, 'dom', 'opacity under reduced motion', 1, ours.still?.opacity);
    }
  }

  const nodes = read => read.nodes.map((node, i) => ({ ...node, index: i }));
  for (const [theirs, ours, name] of paired(at, 'webgpu', referenceList, held(nodes(canvas.rest)))) {
    const cell = cells.get(theirs);
    const here = { ...at, cell: `${cell.name},${name}` };
    if (ours.quads.length !== 1) {
      differ(here, 'webgpu', 'painted rectangles', 1, ours.quads.length);
      continue;
    }
    compared.webgpu++;
    compareQuad(here, cell, ours.quads[0], theirs.backdrop, canvas.rest.linear, c => colors.get(c));
    compareSamples(here, 'webgpu', theirs.animation, i => {
      const quad = canvas.samples[i].nodes[ours.index]?.quads[0];
      return quad ? { opacity: cssOpacity(quad, theirs.backdrop, canvas.samples[i].linear) } : {};
    }, PAINTED_OPACITY);
    const still = canvas.still.nodes[ours.index]?.quads[0];
    const full = colors.get(wanted(cell.style['background-color'])).slice(0, 3);
    const seen = canvas.stillPixels[theirs.example];
    if (cell.animations.length && !seen?.every((v, i) => Math.abs(v - full[i]) <= 1)) {
      differ(here, 'webgpu', 'pixel under reduced motion', full, seen);
    }
    if (cell.animations.length && still?.opacity !== 1) {
      differ(here, 'webgpu', 'opacity under reduced motion', 1, still?.opacity);
    }
  }

  const animated = [...cells.values()].some(cell => cell.animations.length);
  const frames = (what, ok, expected, found) => ok || differ(at, 'webgpu', `frames asked in 500 ms ${what}`, expected, found);
  if (animated) {
    frames('while visible', canvas.running > 0, 'some', canvas.running);
    frames('scrolled out of view', canvas.hidden === 0, 0, canvas.hidden);
    frames('scrolled back', canvas.shown > 0, 'some', canvas.shown);
    frames('under reduced motion', canvas.reduced === 0, 0, canvas.reduced);
  }

  for (const [example, pixel] of Object.entries(reference.pixels ?? {})) {
    const found = { dom: dom.pixels?.[example], webgpu: canvas.pixels?.[example] };
    console.log(`pixel at ${lowest} of the cycle, ${at.component} theme=${theme},dir=${dir} ${example}: `
      + `reference ${pixel}, dom ${found.dom}, webgpu ${found.webgpu}`);
    for (const [renderer, ours] of Object.entries(found)) {
      if (!ours || pixel.some((v, i) => Math.abs(v - ours[i]) > 1)) {
        differ({ ...at, cell: `${at.cell},${example}` }, renderer, 'palest pixel', pixel, ours);
      }
    }
  }
}

// Each part of an instance: its style and its animations, with what the
// state it is driven into must match.
function readParts(parts, holds) {
  for (const [selector, state, expected, point] of holds) {
    const element = document.querySelector(selector);
    if (element.matches(state) !== expected) throw lost(element, selector, state, expected, point);
  }
  for (const a of document.getAnimations()) if (a instanceof CSSTransition) a.finish();
  return parts.map(({ selector, pseudo, animates }) => {
    const element = document.querySelector(selector);
    const computed = getComputedStyle(element, pseudo);
    const style = Object.fromEntries([...computed].filter(p => !p.startsWith('--'))
      .map(p => [p, computed.getPropertyValue(p)]));
    // What the reference animates on the part, ours may on an element inside it.
    const turned = animates ? element.querySelector(`:scope ${animates}`) : element;
    if (animates) {
      const moving = getComputedStyle(turned);
      for (const p of Object.keys(style).filter(p => p.startsWith('animation'))) style[p] = moving.getPropertyValue(p);
    }
    const animations = turned.getAnimations({ subtree: !!pseudo })
      .filter(a => (a.effect.pseudoElement ?? null) === pseudo).length;
    return { style, animations };
  });
}

// Which of the probes' properties each part takes from its parent: it has the
// value the parent is given, and its own again when that is taken back.
function readFollows(parts, probes) {
  const finish = () => {
    for (const a of document.getAnimations()) if (a instanceof CSSTransition) a.finish();
  };
  return parts.map(({ selector, pseudo }) => {
    const element = document.querySelector(selector);
    const holder = pseudo ? element : element.parentElement;
    const read = name => getComputedStyle(element, pseudo).getPropertyValue(name);
    const before = holder.getAttribute('style');
    return Object.entries(probes).filter(([name, value]) => {
      const rest = read(name);
      holder.style.setProperty(name, value);
      finish();
      const moved = read(name);
      before === null ? holder.removeAttribute('style') : holder.setAttribute('style', before);
      finish();
      return rest !== value && moved === value && read(name) === rest;
    }).map(([name]) => name);
  });
}

// The style of a bare element of the same tag and type in place of each part.
// Replacing an element loses its focus: read before any state is driven.
function readBare(parts) {
  return parts.map(({ selector, pseudo }) => {
    const element = document.querySelector(selector);
    const empty = document.createElementNS(element.namespaceURI, element.localName);
    if (element.hasAttribute('type')) empty.setAttribute('type', element.getAttribute('type'));
    element.replaceWith(empty);
    const computed = getComputedStyle(empty, pseudo);
    const style = Object.fromEntries([...computed].map(p => [p, computed.getPropertyValue(p)]));
    empty.replaceWith(element);
    return style;
  });
}

// The reference's content of every instance, by state, pointer and specimen.
async function readReferenceContent(url, spec, page, pointers, passes) {
  const read = new Map();
  const root = Object.values(spec.parts)[0];
  await open(url, spec.verify.pointers[0].reference.replace('{specimen}', '').trim(), async cdp => {
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    const instances = page.axes.map(axis => ({ axis, specimen: fill(spec.specimen, axis) }));
    for (const state of page.states) {
      const reachable = instances.filter(({ axis }) => !page.cells.find(c => c.state === state && c.axis === axis).unreachable);
      for (let pass = 0; pass < passes(state); pass++) {
        const missed = await drive(cdp, evaluate, state, reachable.map(instance => ({
          ...instance,
          pointer: fill(pointers[pass].reference, { specimen: instance.specimen }),
          focus: fill(spec.drive.focus, { specimen: instance.specimen }),
        })), async instance => {
          read.set(`${state} ${pass} ${instance.specimen}`, await contentOf(cdp, evaluate,
            fill(root.selector, { specimen: instance.specimen }),
            targets(spec, instance.specimen, 'reference'), page.dir !== 'ltr'));
        });
        if (missed.length) throw new Error(`${url}: ${state} never reached ${missed[0].specimen}`);
      }
    }
  });
  return read;
}

function compareContent(at, spec, theirs, ours) {
  for (const [name, item] of Object.entries(spec.verify.content)) {
    const here = { ...at, part: name };
    const want = theirs?.[name], found = ours[name];
    if (want?.count !== 1 || found.count !== 1) {
      differ(here, 'dom', 'elements on the reference and on ours', '1 and 1', `${want?.count ?? 0} and ${found.count}`);
      continue;
    }
    count(contents, at.component);
    if (item.text) {
      for (const name of ['text', 'size', 'weight']) {
        const expected = name === 'text' ? item.text : want[name];
        if (found[name] !== expected) differ(here, 'dom', name, expected, found[name]);
      }
    }
    if (item.text && want.color.some((v, i) => Math.abs(v - found.color[i]) > 1)) differ(here, 'dom', 'colour', want.color, found.color);
    if (!(Math.abs(want.opacity - found.opacity) <= DOM_OPACITY)) differ(here, 'dom', 'opacity', want.opacity, found.opacity);
    // A text's box may be as wide as its column: only its start is compared.
    for (const side of item.text ? ['start', 'y', 'height'] : ['start', 'y', 'width', 'height']) {
      if (!(Math.abs(want[side] - found[side]) <= PLACE)) {
        differ(here, 'dom', `place ${side}`, Number(want[side].toFixed(2)), Number(found[side].toFixed(2)));
      }
    }
  }
}

// What "verify.ours" keeps for one cell.
const kept = (spec, part, key) => (spec.verify.ours ?? []).filter(entry => entry.part === part
  && Object.entries(entry.when).every(([axis, value]) => cellValues(key)[axis] === value));

// Every cell of every part on one theme and direction, each found by its axes
// and state and reached with real input. Returns the cells it compared.
async function verifyCells(system, spec, data, page) {
  const { control, skip = {} } = spec.verify;
  const at = { component: data.component, cell: `theme=${page.theme},dir=${page.dir}` };
  const address = fill(system.url, { component: spec.page ?? data.component, ...page.query });
  const url = `${origin}/mikui.html${new URL(address, origin).search}`;
  const skipped = values => Object.entries(skip).some(([axis, value]) => values[axis] === value);
  const parts = Object.entries(spec.parts).map(([id, part]) => {
    const [selector, pseudo] = (part.dom ?? part.web).split('::');
    // A part that is an element of its own in the reference and a pseudo
    // element here has a `content` only to exist.
    const made = !!pseudo && !part.pseudo;
    const cells = new Map(expand(data.parts[id]));
    const said = new Set([...cells.values()].flatMap(cell => [...cell.differs, ...cell.target]));
    return { id, selector, pseudo: pseudo ? `::${pseudo}` : null, made, cells, said, when: part.when, animates: part.animates };
  });
  const visited = new Set();
  // The pointers a state is reached with: once over each thing it can be on.
  const pointers = spec.verify.pointers ?? [{ web: control }];
  const passes = state => /hover|pressed/.test(state) ? pointers.length : 1;
  const root = Object.values(spec.parts)[0];
  const theirs = spec.verify.content ? await readReferenceContent(`${origin}/${address}`, spec, page, pointers, passes) : null;
  await open(url, control.replace('{specimen}', '').trim(), async cdp => {
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await cdp.send('DOM.enable');
    await until(cdp, `document.documentElement.dataset.smoke === 'pass'`, `${url}: the page is not ready`);
    const instances = [];
    for (const axis of page.axes.filter(axis => !skipped(axis))) {
      const specimen = fill(spec.specimen, axis);
      const found = fill(control, { specimen });
      const count = await evaluate(cdp, `document.querySelectorAll(${JSON.stringify(found)}).length`);
      if (count !== 1) {
        differ({ ...at, cell: `${at.cell},${Object.values(axis).join(' ')}` }, 'dom', 'specimens', 1, count);
        continue;
      }
      // A part with a "when" is only on the specimens that have those values.
      // Of a pseudo element only the host could be counted, which is there anyway:
      // its "when" says on which specimens it was measured.
      const here = parts.filter(part => present(part.when, axis));
      for (const part of parts.filter(part => !part.pseudo && !here.includes(part))) {
        const drawn = await evaluate(cdp, `document.querySelectorAll(${JSON.stringify(`${specimen} ${part.selector}`)}).length`);
        if (drawn) differ({ component: data.component, part: part.id, cell: `${at.cell},${Object.values(axis).join(' ')}` }, 'dom', 'elements', 0, drawn);
      }
      instances.push({
        axis, specimen, kinds: here,
        // The keyboard's target can be an element inside the pointer's.
        focus: fill(spec.verify.focus ?? control, { specimen }),
        release: spec.release,
        away: spec.away?.find(({ when }) => Object.entries(when).every(([name, value]) => axis[name] === value))?.by,
        pointers: pointers.map(pointer => fill(pointer.web, { specimen })),
        parts: here.map(part => ({ selector: `${specimen} ${part.selector}`, pseudo: part.pseudo, animates: part.animates })),
      });
    }
    for (const instance of instances) {
      instance.bare = await evaluate(cdp, inPage(readBare, instance.parts));
    }
    for (const state of page.states) {
      const cellOf = axis => page.cells.find(c => c.state === state && c.axis === axis);
      const wanted = instances.filter(({ axis }) => !cellOf(axis).unreachable);
      const read = async (instance, holds) => {
        const { key } = cellOf(instance.axis);
        const stored = state === 'pressed' && data.pressed ? key.replace('state=pressed', 'state=hover') : key;
        const styles = await evaluate(cdp, inPage(readParts, instance.parts, holds));
        if (spec.inheritable) {
          const follows = await evaluate(cdp, inPage(readFollows, instance.parts, spec.inheritable));
          styles.forEach((style, i) => { style.follows = follows[i]; });
        }
        if (theirs) {
          const ours = await contentOf(cdp, evaluate, `${instance.specimen} ${root.web}`,
            targets(spec, instance.specimen, 'web'), page.dir !== 'ltr');
          compareContent({ component: data.component, cell: key }, spec,
            theirs.get(`${state} ${instance.pass} ${instance.specimen}`), ours);
        }
        const drawn = instance.kinds.map((part, i) => !part.pseudo || !['none', 'normal'].includes(styles[i].style.content));
        const rects = [];
        for (const [i, target] of instance.parts.entries()) {
          rects.push(drawn[i] ? (await boxes(cdp, [{ selector: target.selector, pseudo: target.pseudo }]))[0] : null);
        }
        instance.kinds.forEach((part, i) => {
          const here = { component: data.component, part: part.id, cell: key };
          // A ring ours has in this state: the part is compared, whole, with
          // the state whose ring it takes.
          const ringed = state === 'focus' && spec.ring?.part === part.id;
          const cell = part.cells.get(ringed ? stored.replace('state=focus', `state=${spec.ring.as}`) : stored);
          if (!cell) return differ(here, 'data', 'cell', 'one', 'none');
          if (!drawn[i]) return differ(here, 'dom', 'part', 'drawn', 'missing');
          visited.add(`${part.id} ${key}`);
          count(states, data.component);
          const { content, ...rest } = cell.style;
          // As measured: a border without a width has no colour or style to see.
          const style = Object.fromEntries(Object.entries(part.made ? rest : cell.style).map(([property, value]) => {
            const border = spec.unpainted && /^(border-.+)-(color|style)$/.exec(property);
            const width = border && `${border[1]}-width`;
            const unseen = width && cell.style[width] === '0px' && styles[i].style[width] === '0px';
            return [property, unseen ? { result: value } : value];
          }));
          for (const { property, value } of kept(spec, part.id, key)) {
            delete style[property];
            const found = styles[i].style[property];
            if (found !== value) differ(here, 'dom', property, value, found);
          }
          compareStyle(here, data, { ...cell, style }, { style: { direction: page.dir } }, { ...styles[i], bare: instance.bare[i] }, part.said);
          if (styles[i].animations !== cell.animations.length) {
            differ(here, 'dom', 'animations', cell.animations.length, styles[i].animations);
          }
          for (const [side, value] of Object.entries(cell.box)) {
            const found = side === 'x' || side === 'y' ? rects[i][side] - rects[0][side] : rects[i][side];
            if (!(Math.abs(found - value) <= BOX)) differ(here, 'dom', `box ${side}`, value, Number(found.toFixed(2)));
          }
        });
      };
      for (let pass = 0; pass < passes(state); pass++) {
        const missed = await drive(cdp, evaluate, state,
          wanted.map(instance => ({ ...instance, pass, pointer: instance.pointers[pass] })), read);
        for (const { axis } of missed) differ({ ...at, cell: cellOf(axis).key }, 'dom', 'state', 'reached', 'never reached');
      }
    }
  });
  if (theirs) {
    const expected = page.states.reduce((sum, state) => sum + passes(state)
      * page.cells.filter(c => c.state === state && !c.unreachable).length, 0);
    if (theirs.size !== expected) differ(at, 'dom', 'instances read on the reference', expected, theirs.size);
  }
  return visited;
}

// One theme and direction, a browser for each state. Measured data that nothing
// was compared with is not checked by anything.
async function verifyPage(system, spec, data, page, skipped) {
  const read = await Promise.all(page.states.map(state =>
    pooled(() => verifyCells(system, spec, data, { ...page, states: [state] }))));
  const visited = new Set(read.flatMap(set => [...set]));
  for (const entry of spec.verify.ours ?? []) {
    if (['theme', 'dir'].some(axis => (entry.when[axis] ?? page[axis]) !== page[axis])) continue;
    if (![...visited].some(cell => kept(spec, ...cell.split(' ')).includes(entry))) {
      differ({ component: data.component, part: entry.part, cell: `theme=${page.theme},dir=${page.dir}` },
        'data', `cells that keep our ${entry.property}`, 'some', 'none');
    }
  }
  for (const id of Object.keys(spec.parts)) {
    for (const key of new Map(expand(data.parts[id])).keys()) {
      const values = cellValues(key);
      if (values.theme === page.theme && values.dir === page.dir && !skipped(values)
        && !visited.has(`${id} ${key}`)) {
        differ({ component: data.component, part: id, cell: key }, 'data', 'comparisons', 'some', 'none');
      }
    }
  }
}

// What turns: every instance of one page, by its wrapper, against the reference's
// at the same times. The canvas's are paired with them from top to bottom.
async function verifyTurns(system, spec, data, page) {
  const [id, part] = Object.entries(spec.parts).find(([, part]) => part.animates);
  const at = { component: data.component, part: id, cell: `theme=${page.theme},dir=${page.dir}` };
  const address = fill(system.url, { component: spec.page, ...page.query });
  const query = new URL(address, origin).search;
  const skipped = ({ axis, value }) => (spec.verify.skip ?? {})[axis] === value;
  const cells = new Map(expand(data.parts[id]));
  const cellOf = place => cells.get(`theme=${page.theme},dir=${page.dir},state=rest,place=${place}`);
  // The first place stands in nothing that holds it.
  const first = cellOf(spec.axes.place[0]);
  const animation = first.animations[0];
  const properties = first.differs;
  const read = async (url, selector, turned, still) => {
    const found = {};
    await open(url, selector, async cdp => {
      await until(cdp, `document.getAnimations().length > 0`, `${url}: nothing animates`);
      found.list = await evaluate(cdp, inPage(readAnimations, selector, TIMES, properties, animation.duration, turned, spec.verify.holder));
      if (!still) return;
      await motion(cdp, 'reduce');
      await evaluate(cdp, 'location.reload()');
      await until(cdp, `document.readyState === 'complete' && !!document.querySelector(${JSON.stringify(selector)})
        && matchMedia('(prefers-reduced-motion: reduce)').matches`, `${url}: not loaded again`);
      await evaluate(cdp, `(${settle})()`, { awaitPromise: true });
      found.still = await evaluate(cdp, inPage((selector, turned) => instances(selector).map(element => {
        const target = element.querySelector(`:scope ${turned}`);
        return { animations: target.getAnimations().length, transform: getComputedStyle(target).transform };
      }), selector, turned));
    });
    return found;
  };
  // The pivot: the reference's box stays about it, and ours has one point that
  // its turn does not move.
  const turns = (item, ours) => ({ samples: item.samples.map(sample => {
    const angle = angleOf(sample.transform);
    if (angleApart(angle, 0) < 1) return { angle };
    const point = ours && fixedPoint(item.samples[0].matrix, sample.matrix);
    const [x, y] = ours ? [point?.[0] - sample.origin[0], point?.[1] - sample.origin[1]] : sample.centre;
    return { angle, x: item.held ? x : x - item.samples[0].centre[0], y: item.held ? y : y - item.samples[0].centre[1] };
  }) });
  const split = (read, name) => ({ samples: read.samples.map(sample => Object.fromEntries(
    Object.entries(sample).filter(([key]) => (key === 'angle') === (name === 'angle')))) });

  const url = `${origin}/mikui.html${query}`;
  // One browser at a time: this runs in one slot of the pool.
  const reference = await read(`${origin}/${address}`, fill(part.selector, { specimen: '' }).trim(), '');
  const dom = await read(url, part.web, part.animates, true);
  const theirs = reference.list.filter(item => !skipped(item));
  const name = item => `${item.axis}=${item.value}`;
  const ours = new Map(dom.list.map((item, i) => [name(item), { ...item, still: dom.still[i] }]));
  const names = theirs.map(name);
  if (theirs.length === 0 || ours.size !== dom.list.length || !isDeepStrictEqual(names, [...ours.keys()])) {
    differ(at, 'dom', 'places', names.join(' '), dom.list.map(name).join(' '));
  }
  for (const item of theirs) {
    const found = ours.get(name(item));
    if (!found) continue;
    const here = { ...at, cell: `${at.cell},${name(item)}` };
    compared.turns.dom++;
    for (const [side, value] of Object.entries(item.box)) {
      if (!(Math.abs(found.box[side] - value) <= BOX)) differ(here, 'dom', `place in its holder ${side}`, value, found.box[side]);
    }
    if (item.color.some((v, i) => Math.abs(v - found.color[i]) > 1)) differ(here, 'dom', 'colour', item.color, found.color);
    for (const property of properties) {
      if (!matches(item.style[property], found.style[property], property)) {
        differ(here, 'dom', property, item.style[property], found.style[property]);
      }
    }
    // A place at the end has no cells of its own.
    const cell = item.axis === 'place' ? cellOf(item.value) : first;
    compareTiming(here, cell, item);
    compareTiming(here, cell, found);
    const [expected, shown] = [turns(item), turns(found, true)];
    compareSamples(here, 'dom', split(expected, 'angle'), i => shown.samples[i], DOM_ANGLE, angleApart);
    compareSamples(here, 'dom', split(expected, 'pivot'), i => shown.samples[i], BOX);
    if (found.still.animations !== 0) differ(here, 'dom', 'animations under reduced motion', 0, found.still.animations);
    if (angleOf(found.still.transform) !== 0) differ(here, 'dom', 'angle under reduced motion', 0, angleOf(found.still.transform));
  }
  if (!spec.verify.renderers.includes('webgpu')) return;

  // An eighth of a cycle is left on the canvas, so that standing at 0 is seen.
  const canvas = await readCanvas(`${origin}/webgpu.html${query}`,
    'const report = JSON.parse(api.debug_painted_turns()); report.nodes = []; return report;', animation, 0.125);
  const painted = report => [...report.turns].sort((a, b) => a.pivot[1] - b.pivot[1]);
  const rest = painted(canvas.rest);
  if (rest.length !== theirs.length) return differ(at, 'webgpu', 'turning places', theirs.length, rest.length);
  const holder = (report, [x, y]) => report.holders.map(({ box }) => box)
    .filter(([left, top, width, height]) => x >= left && x <= left + width && y >= top && y <= top + height);
  theirs.forEach((item, index) => {
    const here = { ...at, cell: `${at.cell},${name(item)}` };
    const quad = rest[index];
    compared.turns.webgpu++;
    const holders = holder(canvas.rest, quad.pivot);
    if (holders.length !== (item.held ? 1 : 0)) differ(here, 'webgpu', 'holders', item.held ? 1 : 0, holders.length);
    [item.box.width, item.box.height].forEach((side, i) => {
      if (!(Math.abs(quad.size[i] - side) <= BOX)) differ(here, 'webgpu', i ? 'height' : 'width', side, quad.size[i]);
    });
    // What holds ours may be disabled, which fades it: the canvas paints that
    // into the colour, as far as ours in DOM is faded.
    const { fade } = ours.get(name(item)) ?? {};
    const want = item.color.map((v, i) => i < 3 ? Math.round(fade * v + (1 - fade) * item.behind[i]) : v);
    const color = quad.color?.map(v => Math.round(v * 255));
    if (!color || want.some((v, i) => Math.abs(v - color[i]) > 1)) differ(here, 'webgpu', 'colour', want, color);
    // Where the pivot is in its holder, or, alone, how far it has moved.
    const place = (report, turn) => {
      const [left, top] = item.held ? holder(report, turn.pivot)[0] ?? [NaN, NaN] : quad.pivot;
      return [turn.pivot[0] - left, turn.pivot[1] - top];
    };
    const middle = item.held ? [item.box.x + item.box.width / 2, item.box.y + item.box.height / 2] : [0, 0];
    const expected = turns(item);
    const sampled = i => painted(canvas.samples[i])[index];
    compareSamples(here, 'webgpu', split(expected, 'angle'), i => ({ angle: sampled(i)?.angle }), PAINTED_ANGLE, angleApart);
    TIMES.forEach((time, i) => {
      const turn = sampled(i);
      // The pivot is the middle of what is turned,
      turn?.pivot.forEach((v, axis) => {
        if (!(Math.abs(v - turn.middle[axis]) <= BOX)) {
          differ(here, 'webgpu', `pivot-${'xy'[axis]} from the middle at ${time} of the cycle`, turn.middle[axis], v);
        }
      });
      // and stands in its holder where the reference's does.
      const found = turn ? place(canvas.samples[i], turn) : [NaN, NaN];
      found.forEach((v, axis) => {
        if (!(Math.abs(v - middle[axis]) <= CANVAS_PLACE)) {
          differ(here, 'webgpu', `pivot-${'xy'[axis]} at ${time} of the cycle`, middle[axis], v);
        }
      });
    });
    const still = painted(canvas.still)[index];
    if (!(still && angleApart(still.angle, 0) <= PAINTED_ANGLE)) differ(here, 'webgpu', 'angle under reduced motion', 0, still?.angle);
  });
  const frames = (what, ok, expected, found) => ok || differ(at, 'webgpu', `frames asked in 500 ms ${what}`, expected, found);
  frames('while visible', canvas.running > 0, 'some', canvas.running);
  frames('scrolled out of view', canvas.hidden === 0, 0, canvas.hidden);
  frames('scrolled back', canvas.shown > 0, 'some', canvas.shown);
  frames('under reduced motion', canvas.reduced === 0, 0, canvas.reduced);
}

const began = Date.now();
const progress = (data, page, renderer) => console.log(`[${Math.round((Date.now() - began) / 1000)} s] `
  + `${data.component} ${page.theme} ${page.dir}: ${renderer} done`);

const hasTurning = spec => Object.values(spec.parts).some(part => part.animates);

async function verifySpecimens(system, spec, data, list, beneath, sizes) {
  const renderers = new Set(spec.verify.renderers);
  const stored = Object.values(data.parts).flatMap(part => Object.keys(part.cells)).filter(key => {
    const { theme, dir } = cellValues(key);
    return list.some(page => page.theme === theme && page.dir === dir);
  });
  const skip = Object.entries(spec.verify.skip ?? {});
  const here = stored.filter(key => !skip.some(([axis, value]) => cellValues(key)[axis] === value)).length;
  const skipped = values => skip.some(([axis, value]) => values[axis] === value);
  const dom = renderers.has('dom')
    ? Promise.all(list.map(page => verifyPage(system, spec, data, page, skipped)
      .then(() => progress(data, page, 'DOM')))) : Promise.resolve();
  // What only turns is no shape of a node: one check reads both renderers.
  const turning = hasTurning(spec);
  const turn = page => pooled(() => verifyTurns(system, spec, data, page)).then(() => progress(data, page, 'turn'));
  const turned = !turning ? Promise.resolve() : !DRAWS_ALONE ? Promise.all(list.map(turn))
    : dom.then(async () => { for (const page of list) await turn(page); });
  const canvas = turning || !renderers.has('webgpu') ? Promise.resolve([]) : Promise.all(list.map(async page => {
    // A component whose WebGPU parts are read in its own way names the module.
    const own = spec.verify.canvasCheck;
    const canvasCheck = own ? (await import(new URL(`../${own}`, import.meta.url))).canvasCheck : canvasPage;
    const check = canvasCheck({ origin, system, spec, data, page, beneath, sizes, report: differ });
    await Promise.all(check.before.map(pooled));
    await Promise.all(check.tasks.map(pooled));
    progress(data, page, 'WebGPU');
    return check.after();
  }));
  const [, tallies] = await Promise.all([dom, canvas, turned]);
  const offPage = `${stored.length - here} cells are not on the page${spec.verify.skip ? ` (${JSON.stringify(spec.verify.skip)})` : ''}`;
  if (renderers.has('dom')) {
    const read = states.get(data.component) ?? 0;
    if (spec.ring) {
      console.log(`${data.component}: ${spec.ring.part} with the keyboard focus compared with its ${spec.ring.as} cells: ${spec.ring.reason}`);
    }
    for (const { part, when, property, value, reason } of spec.verify.ours ?? []) {
      console.log(`${data.component}: ${part} where ${JSON.stringify(when)} has ${property} ${value} on purpose: ${reason}`);
    }
    console.log(`${data.component}: compared ${read} part states in DOM: ${here} stored cells`
      + `${data.pressed ? ` and ${read - here} pressed ones against hover` : ''}; ${offPage}`);
    if (spec.verify.content) {
      console.log(`${data.component}: compared ${contents.get(data.component) ?? 0} elements of the content in DOM `
        + `(${Object.keys(spec.verify.content).join(', ')}) with the reference`);
    }
  } else if (!spec.canvasOnly) console.log(`not verified: ${data.component} in DOM`);
  if (spec.verify.skipReason) console.log(`not compared: ${data.component} where ${JSON.stringify(spec.verify.skip)}: ${spec.verify.skipReason}`);
  if (!renderers.has('webgpu')) return console.log(`not verified: ${data.component} in WebGPU`);
  if (turning) {
    console.log(`${data.component}: compared the place, colour and turn of ${compared.turns.dom} instances in DOM `
      + `(angle within ${DOM_ANGLE} degree) and ${compared.turns.webgpu} in WebGPU (${PAINTED_ANGLE} degree) `
      + `at ${TIMES.join(' ')} of the cycle`);
    return console.log(`not compared: ${data.component} under reduced motion with the reference: ${spec.verify.stillReason}`);
  }
  const sum = read => tallies.reduce((total, tally) => total + read(tally), 0);
  const largest = {};
  for (const tally of tallies) {
    for (const [name, value] of Object.entries(tally.largest)) largest[name] = Math.max(largest[name] ?? 0, value);
  }
  const cells = name => sum(tally => new Set([...tally.cells[name]].map(key => key.replace(/ \d+$/, ''))).size);
  console.log(`${data.component}: compared ${cells('linear')} cells of each part in WebGPU, `
    + `${cells('direct')} of them also drawn directly, in ${sum(t => t.reads)} reads with ${sum(t => t.pixels)} pixels`
    + `${spec.verify.content ? ` and ${sum(t => t.content)} elements of the content` : ''}; ${offPage}`);
  if (spec.verify.unhovered) {
    console.log(`not compared in WebGPU: ${data.component} hovered where ${JSON.stringify(spec.verify.unhovered)}`
      + `${spec.verify.unpressed ? ', and pressed where the same' : ''}: `
      + `${spec.verify.unhoveredReason ?? 'the canvas hovers nothing disabled'}`);
  }
  console.log(`${data.component}: largest pixel difference from the reference, of 255: `
    + Object.entries(largest).map(([name, value]) => `${name} ${value}`).join(', '));
}

async function main(args) {
  let part = [1, 1];
  const wantedComponents = [...args];
  if (args[0] === '--part') {
    part = /^([1-9]\d*)\/([1-9]\d*)$/.exec(args[1] ?? '')?.slice(1).map(Number) ?? [];
    if (!(part[0] <= part[1])) throw new Error('--part needs i/N with 1 <= i <= N');
    wantedComponents.splice(0, 2);
  }
  const own = pageParts(verifiedPages(here, wantedComponents), part[1])[part[0] - 1].names;
  const found = new Set(), skipped = new Set();
  // Specimen pages fill the pool first, then the other components' parts, so
  // that the longest work does not start last.
  // What draws all the time goes last and alone where that is asked for.
  const specimens = [], last = [], parts = [];
  for (const name of readdirSync(here).sort()) {
    const folder = join(here, name);
    if (!existsSync(join(folder, 'system.json'))) continue;
    const system = json(join(folder, 'system.json'));
    for (const file of readdirSync(folder).sort()) {
      if (!file.endsWith('.spec.json')) continue;
      const component = file.slice(0, -'.spec.json'.length);
      if (wantedComponents.length && !wantedComponents.includes(component)) continue;
      const spec = json(join(folder, file));
      if (spec.rendered === false) {
        console.log(`not verified: ${component}, which no renderer draws from its measured values yet`);
        skipped.add(component);
        continue;
      }
      found.add(component);
      const data = json(join(folder, `${component}.json`));
      const mine = page => own.has(pageName(name, component, page));
      if (spec.verify?.panel) {
        const list = pages(system, spec).filter(mine);
        const tools = {
          spec, system, origin, inPage, readParts, readBare, compareStyle, compareTiming, differ, progress,
        };
        if (list.length) specimens.push(() => verifyPanel(tools, data, list, folder, pooled));
        // A closed part that paints shapes is also a control of the canvas.
        if (list.length && spec.verify.renderers.includes('webgpu') && spec.verify.shapes) {
          const controls = { ...spec, canvasOnly: true, verify: { ...spec.verify, renderers: ['webgpu'] } };
          specimens.push(() => verifySpecimens(system, controls, data, list));
        }
      } else if (spec.verify) {
        const unknown = spec.verify.renderers.filter(renderer => !['dom', 'webgpu'].includes(renderer));
        if (unknown.length) throw new Error(`${component}: no check for ${unknown}`);
        const list = pages(system, spec).filter(mine);
        const { under, border } = spec.verify;
        const cellsOf = named => named
          && new Map(expand(json(join(folder, `${named.component}.json`)).parts[named.part]));
        const beneath = cellsOf(under), sizes = cellsOf(border);
        const started = DRAWS_ALONE && hasTurning(spec) ? last : specimens;
        if (list.length) started.push(() => verifySpecimens(system, spec, data, list, beneath, sizes));
        // Once, with the first page.
        const { positions } = spec.verify;
        if (positions && mine(pages(system, spec)[0])) {
          for (const [renderer, name] of [['dom', 'DOM'], ['webgpu', 'WebGPU']]) {
            if (!spec.verify.renderers.includes(renderer)) continue;
            if (renderer === 'webgpu' && !positions.painted) {
              console.log(`not verified: ${component} positions in WebGPU`);
              continue;
            }
            specimens.push(async () => {
              const found = await verifyPositions(system, folder, positions, renderer, pooled);
              found.differences.forEach(line => differences.add(`${component} ${renderer} position ${line}`));
              if (found.compared !== found.cases) differences.add(`${component} ${renderer} positions: compared ${found.compared} of ${found.cases}`);
              for (const { part, dir, reason } of found.mirrored) {
                console.log(`${component}: ${part} in ${dir} mirrored on purpose: ${reason}`);
              }
              if (found.centred.length) {
                console.log(`not compared in ${name}: the height of the box of ${component}'s ${found.centred.join(', ')}, `
                  + 'which the canvas has no inline box for; the middle is compared');
              }
              console.log(`${component}: compared the places of ${found.compared} of ${found.cases} cases in ${name}, at most ${Number(found.largest.toFixed(3))} px apart`);
            });
          }
        }
      } else if (mine()) parts.push({ system, data, component, spec });
    }
  }
  if (!specimens.length && !last.length && !parts.length && !skipped.size) throw new Error(`nothing to verify in part ${part.join('/')}`);
  const running = specimens.map(start => start());
  if (DRAWS_ALONE) await Promise.all(running);
  for (const start of last) await start();
  for (const { system, data, spec } of parts) {
    for (const [id, part] of Object.entries(spec.parts)) {
      for (const theme of Object.keys(system.themes)) {
        for (const dir of Object.keys(system.directions)) {
          const checked = pooled(() => verifyPart(system, data, id, part, theme, dir, spec));
          if (DRAWS_ALONE) await checked;
          else running.push(checked);
        }
      }
    }
  }
  await Promise.all(running);
  // Measured data that no instance shows is not checked by anything.
  for (const { system, data, component, spec } of parts) {
    for (const id of Object.keys(spec.parts)) {
      for (const theme of Object.keys(system.themes)) {
        for (const dir of Object.keys(system.directions)) {
          for (const { name: cell } of candidates(data.parts[id], theme, dir)) {
            if (!shown.has(`${component} ${id} ${cell}`)) {
              differ({ component, part: id, cell }, 'data', 'instances on the page', 'some', 'none');
            }
          }
        }
      }
    }
  }
  const unknown = wantedComponents.filter(component => !found.has(component) && !skipped.has(component));
  if (unknown.length || (!found.size && !skipped.size)) throw new Error(`no spec for ${unknown.join(', ') || 'any component'}`);
  for (const [heading, properties] of notes) console.log(`note: ${heading}: ${[...properties].sort().join(', ')}`);
  if (compared.dom || compared.webgpu) console.log(`compared ${compared.dom} instances in DOM and ${compared.webgpu} in WebGPU`);
  for (const line of differences) console.error(line);
  if (differences.size) {
    console.error(`${differences.size} differences`);
    process.exitCode = 1;
  } else {
    console.log(`Verified ${part[1] > 1 ? `part ${part.join('/')} of ` : ''}${[...found].join(', ') || 'nothing'}`);
  }
}

try {
  await main(process.argv.slice(2));
} finally {
  closeServer();
}
