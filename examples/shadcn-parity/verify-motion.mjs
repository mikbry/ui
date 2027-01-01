// How the Switch, Select, Slider, Button, Tabs and Badge move: our canvas against the
// reference at the same times of the same motion.
//
//   node verify-motion.mjs [part[:i/n]...]
//
// `part:i/n` takes every n-th case of a part, from the i-th.
//
// Needs Chrome and a build (build.sh). The reference's animations are paused and
// set to each time. The canvas has a clock of its own for tests
// (debug_set_motion_time). The Switch and the trigger are compared by what the
// painter was given, as are the Button, the Tabs, the Badge and the ring of the
// Slider's thumb, the list by pixels.
import { setTimeout as delay } from 'node:timers/promises';
import { underOutline } from './badge-cells.mjs';
import { cut, roles } from './button-cells.mjs';
import { CANVAS_API, CANVAS_BACKDROP, trackMessagePaint } from './canvas-paint.mjs';
import { tabsMotion } from './motion-tabs.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';
import { over, parse, settle } from './measured/verify-canvas.mjs';

const origin = `http://127.0.0.1:${port}`;
// Fractions of the measured duration, and one time after its end.
const FRACTIONS = [0, 0.25, 0.5, 0.75, 1, 1.4];
// Lengths in CSS pixels, colours in 8 bits.
const LENGTH = 0.15;
const COLOR = 2;
// The list: its opacity as a share of the settled one, and where its items are.
// Text lands on whole pixels in both, so a place is good to one.
const SHARE = 0.07;
const PLACE = 1.1;

const differences = [];
let compared = 0;
const same = (at, expected, found, tolerance) => {
  compared++;
  const apart = Array.isArray(expected)
    ? Math.max(...expected.map((value, i) => Math.abs(value - found?.[i])))
    : Math.abs(expected - found);
  if (!(apart <= tolerance)) differences.push(`${at}: expected ${JSON.stringify(expected)}, found ${JSON.stringify(found)}`);
};

const media = (cdp, reduced) => cdp.send('Emulation.setEmulatedMedia', { features: [
  { name: 'prefers-reduced-motion', value: reduced ? 'reduce' : 'no-preference' },
  { name: 'prefers-color-scheme', value: 'light' },
] });

const move = (cdp, point) => cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point, button: 'none' });
// A click, and the pointer gone from the page after it.
async function click(cdp, point) {
  await move(cdp, point);
  // Both at once: a press held on a busy page is another gesture.
  await Promise.all(['mousePressed', 'mouseReleased'].map(type =>
    cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 })));
  await move(cdp, { x: 1, y: 1 });
}
const SHIFT = 8;
async function press(cdp, key, vk, modifiers = 0) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: vk, modifiers });
  }
}
// The primary button of the pointer goes down or up.
const button = (cdp, type, point) => cdp.send('Input.dispatchMouseEvent',
  { type, ...point, button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 });
// Where no Button is.
const corner = { x: 1, y: 1 };

// Another `scale` than 1 is Chrome's own: an emulated one does not cut an
// outline to device pixels.
async function page(url, height, run, { source, scale = 1 } = {}) {
  const size = cdp => cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height, deviceScaleFactor: scale === 1 ? 1 : 0, mobile: false });
  const before = async cdp => {
    await size(cdp);
    await cdp.send('Page.enable');
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source });
  };
  await withPage(url, async cdp => {
    if (!source) await size(cdp);
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await media(cdp, false);
    await evaluate(cdp, `document.fonts.ready.then(() => ${settle})`, { awaitPromise: true });
    await run(cdp);
  }, { coldStart: true, scale, before: source && before });
}

// The canvas page, made so that the drawn texture can be read.
async function canvasPage(query, height, run, scale) {
  const url = `${origin}/webgpu.html?${query}`;
  await page(url, height, async cdp => {
    await delay(500);
    const api = body => evaluate(cdp, `(async () => { const api = ${CANVAS_API}; ${body} })()`, { awaitPromise: true });
    const linear = await api('return api.debug_uses_readable_srgb();');
    // Without the clock the canvas shows what it shows, and the values differ.
    const time = ms => api(`api.debug_set_motion_time?.(${ms}); await ${settle};`);
    const running = () => api('return api.debug_motion_running?.();');
    await run(cdp, { api, time, running, linear });
  }, { scale, source: `if (navigator.gpu) { ${CANVAS_BACKDROP}; (${trackMessagePaint})(); }` });
}

// ---- The Switch.

const WHITE = [1, 1, 1];
const specimen = (size, checked, card = false) =>
  `s-${size}-${checked}-false-false-${card}`;

// Runs in the reference page: what the switch in `id` shows at each time.
const readSwitch = `(id, size) => {
  const [, , checked, disabled, invalid, card] = id.split('-');
  const root = document.querySelector('[data-specimen-size=' + size + '][data-specimen-checked=' + checked
    + '][data-specimen-disabled=' + disabled + '][data-specimen-invalid=' + invalid + '][data-specimen-card=' + card + '] [data-slot=switch]');
  const thumb = root.querySelector('[data-slot=switch-thumb]');
  const style = getComputedStyle(root);
  const box = root.getBoundingClientRect(), inner = thumb.getBoundingClientRect();
  const rings = style.boxShadow.split(/,(?![^(]*\\))/).map(layer => {
    const lengths = layer.replace(/[a-z]+\\([^)]*\\)/, '').trim().split(/\\s+/).map(parseFloat);
    return { color: /[a-z]+\\([^)]*\\)/.exec(layer)?.[0], spread: lengths[3] };
  }).filter(ring => ring.spread > 0);
  return { thumb: inner.x - box.x, track: style.backgroundColor, border: style.borderTopColor,
    knob: getComputedStyle(thumb).backgroundColor, ring: rings[0] };
}`;

const toggleSwitch = (cdp, id, size) => evaluate(cdp, `(() => {
  const [, , checked, disabled, invalid, card] = ${JSON.stringify(id)}.split('-');
  document.querySelector('[data-specimen-size=${size}][data-specimen-checked=' + checked + '][data-specimen-disabled=' + disabled
    + '][data-specimen-invalid=' + invalid + '][data-specimen-card=' + card + '] [data-slot=switch]').click();
})()`);

// The reference's motions, slowed so that none ends before it is held, however
// busy the machine is.
async function crawl(cdp) {
  await cdp.send('Animation.enable');
  await cdp.send('Animation.setPlaybackRate', { playbackRate: 0.0001 });
}

// Stops every motion of the reference at `ms`, after letting them start.
const hold = async (cdp, ms) => {
  await evaluate(cdp, `${settle}.then(() => { for (const a of document.getAnimations()) { a.pause(); a.currentTime = ${ms}; } })`, { awaitPromise: true });
};
const finish = cdp => evaluate(cdp, `document.getAnimations().forEach(a => a.finish())`);

async function reference(cdp, id, size, ms) {
  await hold(cdp, ms);
  const read = await evaluate(cdp, `(${readSwitch})(${JSON.stringify(id)}, ${JSON.stringify(size)})`);
  const colors = [read.track, read.border, read.knob, read.ring?.color ?? 'rgba(0, 0, 0, 0)'];
  const [track, border, knob, ring] = await evaluate(cdp, `(${parse})(${JSON.stringify(colors)})`);
  return { thumb: read.thumb, track, border, knob, ring, spread: read.ring?.spread ?? 0 };
}

// What the painter was given for the switch `id`.
async function ours(api, id, size) {
  const node = await api(`return JSON.parse(api.debug_painted_shapes()).find(n => n.props.id === ${JSON.stringify(id)});`);
  const width = size === 'sm' ? 24 : 32, side = size === 'sm' ? 12 : 16;
  const at = w => node.shapes.find(shape => Math.abs(shape.rect[2] - w) < 0.01 && shape.fill);
  const track = at(width), knob = at(side);
  const ring = node.shapes.find(shape => shape.rect[2] > width + 0.01 && shape.border);
  return { node, track, knob, ring };
}

async function compareSwitch(at, theirs, mine, backdrop, linear) {
  const { track, knob, ring } = mine;
  if (!track || !knob) return differences.push(`${at}: no track or thumb`);
  const shown = (color, under) => over(color, under, linear).map(v => v * 255);
  const css = (color, under) => over(color, under).map(v => v * 255);
  const fill = css(theirs.track, backdrop);
  same(`${at} thumb x`, theirs.thumb, knob.rect[0] - track.rect[0], LENGTH);
  same(`${at} track colour`, fill, shown(track.fill, backdrop), COLOR);
  same(`${at} thumb colour`, css(theirs.knob, theirs.track), shown(knob.fill, track.fill), COLOR);
  same(`${at} border colour`, css(theirs.border, over(theirs.track, backdrop)),
    shown(track.border?.color ?? [0, 0, 0, 0], over(track.fill, backdrop, linear)), COLOR);
  // A ring's quad is filled with nothing and stroked outside the track.
  same(`${at} ring width`, theirs.spread, ring ? ring.border.width : 0, LENGTH);
  if (theirs.spread > 0.5) {
    same(`${at} ring colour`, css(theirs.ring, backdrop), shown(ring?.border.color ?? [0, 0, 0, 0], backdrop), COLOR);
  }
}

async function switches(theme, lang, cases) {
  const query = `component=switch-specimens&theme=${theme}&lang=${lang}`;
  const found = new Map();
  let backdrop;
  await page(`${origin}/viewer-reference/index.html?${query}`, 2600, async cdp => {
    [backdrop] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    await crawl(cdp);
    for (const c of cases) {
      const read = [];
      if (c.focus) await evaluate(cdp, `document.querySelector('[data-slot=switch]').focus({ focusVisible: true })`);
      else await toggleSwitch(cdp, c.id, c.size);
      for (const ms of c.times) read.push(await reference(cdp, c.id, c.size, ms));
      if (c.back !== undefined) {
        await hold(cdp, c.back);
        await toggleSwitch(cdp, c.id, c.size);
        for (const ms of c.after) read.push(await reference(cdp, c.id, c.size, ms));
      }
      await finish(cdp);
      found.set(c.name, read);
    }
  });
  await canvasPage(query, 2600, async (cdp, { api, time, running, linear }) => {
    let base = 1000;
    for (const c of cases) {
      const at = `switch ${theme} ${lang} ${c.name}`;
      await time(base);
      const origin_ = await evaluate(cdp, `(() => { const b = document.querySelector('canvas').getBoundingClientRect(); return [b.x, b.y]; })()`);
      const toggle = async () => {
        const { node } = await ours(api, c.id, c.size);
        const [x, y, width, height] = node.hits[0];
        await click(cdp, { x: origin_[0] + x + width / 2, y: origin_[1] + y + height / 2 });
      };
      if (c.focus) await evaluate(cdp, `document.querySelector('canvas').focus()`);
      else await toggle();
      const read = found.get(c.name);
      let step = 0;
      const compare = async ms => {
        await time(ms);
        await compareSwitch(`${at} at ${Math.round(ms - base)} ms`, read[step++], await ours(api, c.id, c.size), backdrop, linear);
      };
      for (const ms of c.times) await compare(base + ms);
      if (c.back !== undefined) {
        await time(base + c.back);
        await toggle();
        for (const ms of c.after) await compare(base + c.back + ms);
      }
      base += 1000;
      await time(base);
      same(`${at}: still moving after the end`, 0, await running() === false ? 0 : 1, 0);
    }
  });
}

const times = FRACTIONS.map(fraction => fraction * 150);
const plain = (name, size, checked, extra = {}) => ({ name, size, id: specimen(size, checked), times, ...extra });
const SWITCH_CASES = [
  plain('on', 'default', false),
  plain('off', 'default', true),
  plain('small on', 'sm', false),
  plain('small off', 'sm', true),
  // Turned back at 60 ms: the return is shortened.
  { name: 'back in the middle', size: 'default', id: specimen('default', false, true), times: [0, 30],
    back: 60, after: [0, 20, 40, 60, 91, 120] },
];
const FOCUS = [plain('keyboard ring', 'default', false, { focus: true })];

// ---- Select.

const AT = { x: 500, y: 300 };
const outside = { x: 1100, y: 40 };
const placed = lang => `component=select-placed&theme=light&lang=${lang}&list=groups&align=false`;

// Runs in a page: the picture of the box `[x, y, width, height]` without the
// rows of the trigger. `dark` is its darkest pixel, which is text and so follows
// the opacity; `place` is the centres of the first and the last item, which follow
// the move and the scale; `fill` is what most of the picture shows.
// Not the sum of the ink: without a layer the canvas fades each shape by itself,
// and its partly covered pixels do not fade as a group's do.
const INK = `(image, box, trigger) => {
  const pixels = [];
  for (let y = 0; y < image.height; y++) {
    const at = box[1] + y;
    if (at >= trigger[0] - 1 && at < trigger[1] + 1) continue;
    for (let x = 0; x < image.width; x++) {
      const i = 4 * (y * image.width + x);
      pixels.push([box[0] + x, at, 255 - (image.data[i] + image.data[i + 1] + image.data[i + 2]) / 3]);
    }
  }
  const dark = pixels.reduce((most, [, , d]) => Math.max(most, d), 0);
  const fill = pixels.map(([, , d]) => d).sort((a, b) => a - b)[pixels.length >> 1];
  // The lines of text, without the fainter ring and shadow.
  const lines = [];
  let last = -2;
  for (const pixel of pixels) {
    const [, y, d] = pixel;
    if (d < Math.max(8, dark * 0.24)) continue;
    if (y > last + 1) lines.push([]);
    lines.at(-1).push(pixel);
    last = y;
  }
  // The full-strength lines, the items: without a layer the grey labels fade
  // more slowly than in a group.
  const items = lines.filter(line => line.some(([, , d]) => d >= dark * 0.9));
  const centre = (line, axis) => line.reduce((sum, p) => sum + p[axis] * p[2], 0)
    / line.reduce((sum, p) => sum + p[2], 0);
  const place = dark > 2 && items.length > 1
    ? [items[0], items.at(-1)].flatMap(line => [centre(line, 0), centre(line, 1)]) : null;
  const ink = pixels.reduce((sum, [, , d]) => sum + (d > 2 ? d : 0), 0);
  const peaks = lines.map(line => line.reduce((most, [, , d]) => Math.max(most, d), 0));
  return { dark: dark > 2 ? dark : 0, fill, place, ink, peaks };
}`;

async function screenInk(cdp, box, trigger) {
  const [x, y, width, height] = box;
  const { data } = await cdp.send('Page.captureScreenshot', { clip: { x, y, width, height, scale: 1 } });
  return evaluate(cdp, `(async () => {
    const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
    const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
    context.drawImage(bitmap, 0, 0);
    return (${INK})(context.getImageData(0, 0, bitmap.width, bitmap.height), ${JSON.stringify(box)}, ${JSON.stringify(trigger)});
  })()`, { awaitPromise: true });
}

const canvasInk = (cdp, box, trigger) => evaluate(cdp, `(async () => {
  await window.messagePaintDone();
  const image = await window.readMessagePaint(${box.join()});
  return (${INK})(image, ${JSON.stringify(box)}, ${JSON.stringify(trigger)});
})()`, { awaitPromise: true });

// Open, close, and open again while it closes.
const LIST_TIMES = [0, 25, 50, 75, 100, 140];
async function listStages({ open, close, at, read }) {
  const found = {};
  await open();
  found.opening = [];
  for (const ms of LIST_TIMES) { await at(ms); found.opening.push(await read()); }
  await at(1000);
  await close();
  found.closing = [];
  for (const ms of LIST_TIMES) { await at(ms); found.closing.push(await read()); }
  await at(1000);
  await open();
  await at(1000);
  await close();
  await at(50);
  await open();
  found.reopening = [];
  for (const ms of LIST_TIMES) { await at(ms); found.reopening.push(await read()); }
  return found;
}

// In `direct` mode a shape faded by itself is what a group shows, so all the
// ink is compared too.
async function selectList(y, side, direct = false) {
  const query = placed('en');
  const mode = direct ? '&canvasRenderMode=direct' : '';
  let theirs, box, trigger;
  await page(`${origin}/viewer-reference/index.html?${query}`, 800, async cdp => {
    await evaluate(cdp, `Object.assign(document.querySelector('[data-placed]').style, { left: '${AT.x}px', top: '${y}px' })`);
    await crawl(cdp);
    const middle = await evaluate(cdp, `(() => { const b = document.querySelector('[data-slot=select-trigger]').getBoundingClientRect();
      return { x: b.x + b.width / 2, y: b.y + b.height / 2, top: b.top, bottom: b.bottom }; })()`);
    trigger = [middle.top - 3, middle.bottom + 3];
    box = side === 'bottom' ? [AT.x - 24, y, 240, 270] : [AT.x - 24, y - 240, 240, 270];
    theirs = await listStages({
      open: async () => { await click(cdp, middle); await hold(cdp, 0); },
      // By a press outside: a key also puts the browser's outline on the
      // reference's closing panel, which is no part of the motion.
      close: async () => { await finish(cdp); await click(cdp, outside); await hold(cdp, 0); },
      // Past its end a motion is over, and what it left is gone.
      at: async ms => {
        if (ms < 100) await hold(cdp, ms);
        else await finish(cdp);
        await evaluate(cdp, settle, { awaitPromise: true });
      },
      read: () => screenInk(cdp, box, trigger),
    });
  });
  await canvasPage(`${query}&x=${AT.x}&y=${y}${mode}`, 800, async (cdp, { api, time, running }) => {
    const list = () => api('return JSON.parse(api.debug_select_lists())[0];');
    const [tx, ty, tw, th] = (await list()).trigger;
    const middle = { x: tx + tw / 2, y: ty + th / 2 };
    let base = 0, now = 0;
    const next = async () => { base = now + 1000; await time(base); };
    const mine = await listStages({
      open: async () => { if (base === 0 || now - base >= 100) await next(); else base = now; await click(cdp, middle); },
      close: async () => { await next(); await click(cdp, outside); },
      at: async ms => { now = base + ms; await time(now); },
      read: () => canvasInk(cdp, box, trigger),
    });
    await time(now + 1000);
    same(`select ${side}: still moving after the end`, 0, await running() === false ? 0 : 1, 0);
    for (const [stage, expected] of Object.entries(theirs)) {
      // Each against its own whole list: the share of its ink is its opacity,
      // and the way of its edges its scale and place.
      const settled = [theirs.opening.at(-1), mine.opening.at(-1)];
                  // A closing list starts from how it was when it was asked to close.
      const starts = stage === 'closing' ? [expected[0], mine[stage][0]] : settled;
      expected.forEach((want, i) => {
        const at = `select ${side}${direct ? ' direct' : ''} list ${stage} at ${LIST_TIMES[i]} ms`;
        const got = mine[stage][i];
        const full = starts.map(seen => seen.dark);
        const way = (seen, side) => seen.place?.map((value, at) => value - starts[side].place?.[at]) ?? [99, 99, 99, 99];
        same(`${at} opacity of its text`, want.dark / full[0], got.dark / full[1], SHARE);
        same(`${at} fill`, want.fill, got.fill, COLOR);
        if (direct) same(`${at} share of its ink`, want.ink / starts[0].ink, got.ink / starts[1].ink, SHARE);
        if (want.dark / full[0] > 0.3) {
          // Every line, the grey labels as well.
          const lines = (seen, side) => seen.peaks.map((peak, at) => peak / starts[side].peaks[at]);
          same(`${at} lines of text`, want.peaks.length, got.peaks.length, 0);
          same(`${at} opacity of each line`, lines(want, 0), lines(got, 1), SHARE);
          same(`${at} first and last item from settled`, way(want, 0), way(got, 1), PLACE);
        }
      });
    }
  });
}

// The trigger's colours, as it takes the keyboard focus.
async function selectTrigger() {
  const query = `${placed('en')}&x=${AT.x}&y=${AT.y}`;
  const theirs = [];
  let backdrop;
  await page(`${origin}/viewer-reference/index.html?${placed('en')}`, 800, async cdp => {
    [backdrop] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    await crawl(cdp);
    await evaluate(cdp, `document.querySelector('[data-slot=select-trigger]').focus({ focusVisible: true })`);
    for (const ms of times) {
      await hold(cdp, ms);
      const read = await evaluate(cdp, `(() => { const s = getComputedStyle(document.querySelector('[data-slot=select-trigger]'));
        const rings = [...s.boxShadow.matchAll(/([a-z]+\\([^)]*\\)) 0px 0px 0px ([\\d.]+)px/g)].filter(m => Number(m[2]) > 0);
        return { border: s.borderTopColor, spread: Number(rings[0]?.[2] ?? 0) }; })()`);
      [read.border] = await evaluate(cdp, `(${parse})(${JSON.stringify([read.border])})`);
      theirs.push(read);
    }
  });
  await canvasPage(query, 800, async (cdp, { api, time, linear }) => {
    await time(1000);
    await evaluate(cdp, `document.querySelector('canvas').focus()`);
    for (const [i, ms] of times.entries()) {
      await time(1000 + ms);
      const node = await api(`return JSON.parse(api.debug_painted_shapes()).find(n => n.focused);`);
      const [root, ...rest] = node?.shapes.filter(shape => shape.border) ?? [];
      const at = `select trigger focus at ${ms} ms`;
      same(`${at} border colour`, over(theirs[i].border, WHITE).map(v => v * 255),
        over(root?.border.color ?? [0, 0, 0, 0], WHITE, linear).map(v => v * 255), COLOR);
      same(`${at} ring width`, theirs[i].spread, rest[0]?.border.width ?? 0, LENGTH);
    }
  });
}

// Reduced motion shows the end at once, also when asked for in the middle, and
// the first paint does not move.
async function still() {
  const query = 'component=switch-specimens&theme=light&lang=en';
  await canvasPage(query, 2000, async (cdp, { api, time, running }) => {
    const id = specimen('default', false);
    const x = async () => { const { track, knob } = await ours(api, id, 'default'); return knob.rect[0] - track.rect[0]; };
    await time(1000);
    const checked = await ours(api, specimen('default', true), 'default');
    same('first paint: a checked thumb', 15, checked.knob.rect[0] - checked.track.rect[0], LENGTH);
    same('first paint: nothing moves', 0, await running() === false ? 0 : 1, 0);
    const [ox, oy] = await evaluate(cdp, `(() => { const b = document.querySelector('canvas').getBoundingClientRect(); return [b.x, b.y]; })()`);
    const [hx, hy, hw, hh] = (await ours(api, id, 'default')).node.hits[0];
    const toggle = () => click(cdp, { x: ox + hx + hw / 2, y: oy + hy + hh / 2 });
    await media(cdp, true);
    await evaluate(cdp, settle, { awaitPromise: true });
    await toggle();
    same('reduced motion: the thumb at once', 15, await x(), LENGTH);
    same('reduced motion: nothing moves', 0, await running() === false ? 0 : 1, 0);
    await media(cdp, false);
    await evaluate(cdp, settle, { awaitPromise: true });
    await time(2000);
    await toggle();
    await time(2075);
    same('the thumb is on its way', 1, await x() > 1.5 && await x() < 14.5 ? 1 : 0, 0);
    await media(cdp, true);
    await delay(100);
    await evaluate(cdp, settle, { awaitPromise: true });
    same('reduced motion in the middle: the end', 1, await x(), LENGTH);
    same('reduced motion in the middle: nothing moves', 0, await running() === false ? 0 : 1, 0);
  });
}

// ---- The Slider's ring, as the pointer comes to a thumb and leaves it.

// What the two pages show of the ring: its width, and its colour on the page.
async function sliderRing(theme, lang) {
  const query = `component=slider-specimens&theme=${theme}&lang=${lang}`;
  const thumb = '[data-specimen-orientation=horizontal][data-specimen-disabled=false] [data-slot=slider-thumb]';
  const theirs = [];
  let backdrop;
  await page(`${origin}/viewer-reference/index.html?${query}`, 1600, async cdp => {
    [backdrop] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    await crawl(cdp);
    const point = await evaluate(cdp, `(() => { const b = document.querySelector('${thumb}').getBoundingClientRect();
      return { x: b.x + b.width / 2, y: b.y + b.height / 2 }; })()`);
    for (const to of [point, outside]) {
      await move(cdp, to);
      for (const ms of times) {
        await hold(cdp, ms);
        const read = await evaluate(cdp, `(() => { const s = getComputedStyle(document.querySelector('${thumb}'));
          const rings = [...s.boxShadow.matchAll(/([a-z]+\\([^)]*\\)) 0px 0px 0px ([\\d.]+)px/g)].filter(m => Number(m[2]) > 0);
          return { color: rings[0]?.[1] ?? 'rgba(0, 0, 0, 0)', spread: Number(rings[0]?.[2] ?? 0) }; })()`);
        [read.color] = await evaluate(cdp, `(${parse})(${JSON.stringify([read.color])})`);
        theirs.push(read);
      }
      await finish(cdp);
    }
  });
  await canvasPage(query, 1600, async (cdp, { api, time, running, linear }) => {
    const slider = () => api(`return JSON.parse(api.debug_painted_sliders()).find(s => s.label === 'horizontal false');`);
    const [ox, oy] = await evaluate(cdp, `(() => { const b = document.querySelector('canvas').getBoundingClientRect(); return [b.x, b.y]; })()`);
    const [x, y, width, height] = (await slider()).thumbs[0].box;
    let base = 1000, step = 0;
    for (const [name, to] of [['coming', { x: ox + x + width / 2, y: oy + y + height / 2 }], ['leaving', outside]]) {
      await time(base);
      await move(cdp, to);
      for (const ms of times) {
        await time(base + ms);
        const disc = (await slider()).thumbs[0].shapes.find(shape => shape.fill && shape.rect[2] > width + 0.01
          && shape.rect[2] < width + 16 && shape.rect[3] < height + 16);
        const at = `slider ring ${theme} ${lang} ${name} at ${ms} ms`;
        const want = theirs[step++];
        same(`${at} width`, want.spread, disc ? (disc.rect[2] - width) / 2 : 0, LENGTH);
        same(`${at} colour`, over(want.color, backdrop).map(v => v * 255),
          over(disc?.fill ?? [0, 0, 0, 0], backdrop, linear).map(v => v * 255), COLOR);
      }
      base += 1000;
      await time(base);
      same(`slider ring ${theme} ${lang} ${name}: still moving after the end`, 0, await running() === false ? 0 : 1, 0);
    }
  });
}

// ---- The Button and the Badge, under the pointer, pressed, and with the keyboard focus.

// Runs in the reference page: what the Button `selector` shows.
const readButton = `selector => {
  const style = getComputedStyle(document.querySelector(selector));
  const ring = [...style.boxShadow.matchAll(/([a-z]+\\([^)]*\\)) 0px 0px 0px ([\\d.]+)px/g)].find(m => Number(m[2]) > 0);
  const [fill, border, label, ringColor, outline] = (${parse})([style.backgroundColor, style.borderTopColor, style.color,
    ring?.[1] ?? 'rgba(0, 0, 0, 0)', style.outlineColor]);
  return { fill, border, label, ring: ringColor, spread: Number(ring?.[2] ?? 0),
    ...(style.outlineStyle !== 'none' && { outline: { color: outline, width: parseFloat(style.outlineWidth), offset: parseFloat(style.outlineOffset) } }),
    borderWidth: Math.max(...['Top', 'Right', 'Bottom', 'Left'].map(side => parseFloat(style['border' + side + 'Width']))), shift: parseFloat(style.translate.split(' ')[1] ?? 0) };
}`;

// Each side of the border and each corner: a joined segment has one of each less.
const readEdges = `selector => {
  const style = getComputedStyle(document.querySelector(selector));
  const sides = ['Top', 'Right', 'Bottom', 'Left'];
  return { widths: sides.map(side => parseFloat(style['border' + side + 'Width'])),
    colors: (${parse})(sides.map(side => style['border' + side + 'Color'])),
    size: (({ width, height }) => [width, height])(document.querySelector(selector).getBoundingClientRect()),
    corners: ['TopLeft', 'TopRight', 'BottomRight', 'BottomLeft'].map(at => parseFloat(style['border' + at + 'Radius'])) };
}`;

// The pixels across the middle of each edge of `[x, y, width, height]`, four to
// each side of it: the ring, the border, and which of two neighbours is on top.
const REACH = 4;
const region = ([x, y, width, height]) => [Math.round(x) - REACH, Math.round(y) - REACH,
  Math.round(width) + 2 * REACH, Math.round(height) + 2 * REACH];
const PROBE = `image => {
  const { width, height } = image, x = width >> 1, y = height >> 1;
  const at = (x, y) => Array.from(image.data.slice((y * width + x) * 4, (y * width + x) * 4 + 3));
  const run = [...Array(2 * ${REACH}).keys()];
  return { left: run.map(i => at(i, y)), right: run.map(i => at(width - 2 * ${REACH} + i, y)),
    top: run.map(i => at(x, i)), bottom: run.map(i => at(x, height - 2 * ${REACH} + i)) };
}`;

async function screenEdges(cdp, box) {
  const [x, y, width, height] = region(box);
  const { data } = await cdp.send('Page.captureScreenshot', { clip: { x, y, width, height, scale: 1 } });
  return evaluate(cdp, `(async () => {
    const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
    const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
    context.drawImage(bitmap, 0, 0);
    return (${PROBE})(context.getImageData(0, 0, bitmap.width, bitmap.height));
  })()`, { awaitPromise: true });
}

const canvasEdges = (cdp, box) => evaluate(cdp, `(async () => {
  await window.messagePaintDone();
  return (${PROBE})(await window.readMessagePaint(${region(box).join()}));
})()`, { awaitPromise: true });

// A canvas paints where the layout puts a box, not on whole pixels, so only one
// pixel is compared there: in the ring, over the neighbour at a joined side.
function compareJoin(at, theirs, mine) {
  if (!(theirs.style.spread > 2.3)) return;
  ['top', 'right', 'bottom', 'left'].forEach((edge, side) => {
    if (theirs.style.widths[side]) return;
    const i = edge === 'top' || edge === 'left' ? REACH - 2 : REACH + 1;
    same(`${at} ring over the ${edge} neighbour`, theirs.edges[edge][i], mine[edge][i], COLOR);
  });
}

function compareEdges(at, theirs, mine) {
  for (const [edge, pixels] of Object.entries(theirs)) {
    pixels.forEach((pixel, i) => same(`${at} ${edge} edge pixel ${i - REACH}`, pixel, mine[edge][i], COLOR));
  }
}

// Our DOM against the reference: both are computed styles.
function compareStyles(at, theirs, mine, backdrop) {
  const bytes = color => color.map(v => v * 255);
  const shown = (color, under = backdrop) => bytes(over(color, under));
  same(`${at} fill`, shown(theirs.fill), shown(mine.fill), COLOR);
  same(`${at} label colour`, shown(theirs.label, over(theirs.fill, backdrop)), shown(mine.label, over(mine.fill, backdrop)), COLOR);
  same(`${at} ring reach`, theirs.spread, mine.spread, LENGTH);
  if (theirs.spread > 0.5) same(`${at} ring colour`, shown(theirs.ring), shown(mine.ring), COLOR);
  same(`${at} shift`, theirs.shift, mine.shift, LENGTH);
  same(`${at} border widths`, theirs.widths, mine.widths, LENGTH);
  same(`${at} corners`, theirs.corners, mine.corners, LENGTH);
  same(`${at} size`, theirs.size, mine.size, LENGTH);
  theirs.colors.forEach((color, side) => {
    if (theirs.widths[side]) same(`${at} border colour ${side}`, shown(color), shown(mine.colors[side]), COLOR);
  });
}

const VARIANT = 'data-specimen-variant', LINK = 'data-link-variant';
const look = (variant, invalid = false) => ({
  id: `${variant} false ${invalid} false false`,
  selector: `[data-specimen-variant=${variant}][data-specimen-disabled=false][data-specimen-invalid=${invalid}]`
    + '[data-specimen-popup=false][data-specimen-expanded=false] [data-slot=button]',
});
const link = {
  id: 'default false false false',
  selector: '[data-link-variant=default][data-link-invalid=false][data-link-popup=false][data-link-expanded=false] a',
};
const VARIANTS = ['default', 'outline', 'destructive'];
const POINTER = VARIANTS.map(variant => ({ name: variant, ...look(variant), steps: ['in', 'press', 'release', 'out'] }));
const KEYBOARD = [
  // With the focus, its opaque fill turns translucent under the ring.
  { name: 'default', ...look('default'), steps: ['focus', 'in', 'out', 'blur'] },
  ...VARIANTS.slice(1).map(variant => ({ name: variant, ...look(variant), steps: ['focus', 'blur'] })),
  ...['default', 'destructive'].map(variant => ({ name: `invalid ${variant}`, ...look(variant, true), still: true, steps: ['focus', 'blur'] })),
];

const badge = (variant, invalid = false) => ({
  id: `${variant} true ${invalid}`,
  selector: `[data-specimen-variant=${variant}][data-specimen-linked=true][data-specimen-invalid=${invalid}] [data-slot=badge]`,
});
const BADGES = ['default', 'outline', 'ghost', 'destructive'];
// In dark, a destructive link looks under the pointer as it does at rest.
const hovered = variant => variant === 'destructive' && { still: { dark: ['in', 'out'] } };
const BADGE_POINTER = BADGES.map(variant => ({ name: variant, ...badge(variant), ...hovered(variant), steps: ['in', 'out'] }));
const BADGE_KEYBOARD = [
  // With the focus the pointer comes and goes.
  ...BADGES.map(variant => ({ name: variant, ...badge(variant), ...hovered(variant), steps: ['focus', 'in', 'out', 'blur'] })),
  { name: 'invalid default', ...badge('default', true), steps: ['focus', 'blur'] },
];
const badges = (theme, cases, options) =>
  buttons(theme, 'en', VARIANT, cases, { control: BADGE, dom: true, ...options });

// The page is one column; this holds the lowest specimen used.
const TALL = 4400;
// The Input Group and Button Group specimens alone end well above this, and
// every frame draws the whole canvas.
const SHORT = 800;

// Takes each case through its steps and gives what it showed at each time, with
// the colour under it: an Input Group has a fill of its own.
async function readMotions(cdp, cases, combined, found, body) {
  for (const end = Date.now() + 60000; ; await delay(100)) {
    if (await evaluate(cdp, `${JSON.stringify(cases.map(c => c.selector))}.every(s => document.querySelector(s))`).catch(() => false)) break;
    if (Date.now() > end) throw new Error('the specimens are not there');
  }
  await crawl(cdp);
  for (const c of cases) {
    const element = `document.querySelector('${c.selector}')`;
    const { point, box } = await evaluate(cdp, `(() => { ${element}.scrollIntoView({ block: 'center' });
      const b = ${element}.getBoundingClientRect();
      return { point: { x: b.x + b.width / 2, y: b.y + b.height / 2 }, box: [b.x + scrollX, b.y + scrollY, b.width, b.height] }; })()`);
    const act = {
      in: () => move(cdp, point),
      out: () => move(cdp, corner),
      press: () => button(cdp, 'mousePressed', point),
      release: () => button(cdp, 'mouseReleased', point),
      focus: () => evaluate(cdp, `${element}.focus({ focusVisible: true, preventScroll: true })`),
      blur: () => evaluate(cdp, `${element}.blur()`),
    };
    const steps = [], edges = [];
    for (const step of c.steps) {
      await act[step]();
      const read = [], pixels = [];
      for (const ms of times) {
        await hold(cdp, ms);
        const style = await evaluate(cdp, `(${readButton})('${c.selector}')`);
        if (combined) {
          Object.assign(style, await evaluate(cdp, `(${readEdges})('${c.selector}')`));
          pixels.push(await screenEdges(cdp, box));
        }
        read.push(style);
      }
      await finish(cdp);
      steps.push(read);
      edges.push(pixels);
    }
    const [fill] = await evaluate(cdp, `(${parse})([getComputedStyle(${element}.closest('[data-slot=input-group]')
      ?? document.body).backgroundColor])`);
    found(over(fill, body), { steps, edges });
  }
}

// What one control's comparison has of its own.
const BUTTON = {
  name: 'button',
  specimens: 'button-specimens',
  painted: 'debug_painted_buttons',
  label: 'Button',
  // Where the fill is opaque, the ring lies under the border too.
  under: theirs => theirs.spread > 0 && theirs.fill[3] === 1,
  border: (theirs, { under, ring, backdrop }) => over(theirs.border, under ? ring : backdrop),
  // The shapes that reach past the box, without those that are no shadow ring.
  rings: (at, { rings }) => rings,
};
const BADGE = {
  name: 'badge',
  specimens: 'badge-specimens',
  painted: 'debug_painted_badges',
  label: 'Badge',
  // Only a link takes the keyboard.
  first: 'default true false',
  height: 1400,
  under: () => false,
  // Its border lies over its own fill.
  border: (theirs, { inside }) => over(theirs.outline ? underOutline(theirs.outline.color, theirs.border) : theirs.border, inside),
  // A focused link's last two shapes are the browser's outline. Its width and
  // offset move in the reference, but what Chrome paints is where it ends from
  // the first instant after the start, so the strokes are held against the end.
  rings: (at, { theirs, settled, rings, box: [x, y, width, height] }) => {
    same(`${at} ring and outline shapes`, (theirs.spread > 0 ? 1 : 0) + (theirs.outline ? 2 : 0), rings.length, 0);
    if (!theirs.outline) return rings;
    const { offset, width: line } = settled.outline ?? theirs.outline;
    rings.slice(-2).forEach((stroke, i) => {
      const out = offset + i * line;
      same(`${at} outline ${i} box`, [x - out, y - out, width + 2 * out, height + 2 * out], stroke.rect, LENGTH);
      same(`${at} outline ${i} width`, line, stroke.border?.width ?? 0, LENGTH);
    });
    return rings.slice(0, -2);
  },
};

// With reduced motion, the canvas's first frame of each step is held against the
// end of the reference's motion, which has no rule for it.
async function buttons(theme, lang, family, cases, { control = BUTTON, reduced = false, combined = false, dom = combined,
  borderRow = false, direct = false } = {}) {
  const query = `component=${control.specimens}&theme=${theme}&lang=${lang}`;
  const found = [];
  let backdrop;
  await page(`${origin}/viewer-reference/index.html?${query}`, 800, async cdp => {
    [backdrop] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    await readMotions(cdp, cases, dom, (c, read) => found.push({ ...read, backdrop: c }), backdrop);
  });
  // Our DOM, against what the reference showed.
  if (dom) {
    await page(`${origin}/mikui.html?${query}`, 800, async cdp => {
      let index = 0;
      await readMotions(cdp, cases, dom, (under, { steps, edges }) => {
        const want = found[index];
        const c = cases[index++];
        c.steps.forEach((step, i) => times.forEach((ms, n) => {
          const at = `${control.name} ${theme} ${lang} ${c.name} ${step} at ${ms} ms, DOM`;
          compareStyles(at, want.steps[i][n], steps[i][n], want.backdrop);
          compareEdges(at, want.edges[i][n], edges[i][n]);
        }));
      }, backdrop);
    });
  }
  await canvasPage(`${query}&specimens=${family}${direct ? '&canvasRenderMode=direct' : ''}`, control.height ?? (family === VARIANT || family === LINK ? TALL : SHORT), async (cdp, { api, time, running, linear }) => {
    if (reduced) await media(cdp, true);
    const [ox, oy] = await evaluate(cdp, `(() => { const b = document.querySelector('canvas').getBoundingClientRect(); return [b.x, b.y]; })()`);
    const all = () => api(`return JSON.parse(api.${control.painted}());`);
    const focused = async () => (await all()).find(node => node.focused)?.props.id;
    const read = async id => {
      const node = (await all()).find(node => node.props.id === id);
      const [x, y, width, height] = node.box;
      const label = (await api('return JSON.parse(api.debug_texts());')).find(text => text.text === control.label
        && text.x >= x - 1 && text.x < x + width && text.y >= y - 2 && text.y < y + height);
      return { node, label };
    };
    let base = 1000;
    await time(base);
    for (const [index, c] of cases.entries()) {
      // The keyboard goes to the Button before this one, so that one Tab is the start.
      // An input stands before an Input Group's action, so it is never the first control.
      if (c.steps[0] === 'focus' && (combined || c.id !== (control.first ?? (await all())[0].props.id))) {
        // A canvas that had the focus already gives no control it: then a Tab does.
        for (let tabs = 0, enter = true, now; (now = await focused()) !== c.id; tabs++) {
          if (tabs > 100) throw new Error(`${c.id}: the keyboard does not reach it`);
          if (enter && !now) await evaluate(cdp, `document.querySelector('canvas').focus()`);
          else await press(cdp, 'Tab', 9);
          enter = !enter;
        }
        await press(cdp, 'Tab', 9, SHIFT);
        await time(base += 1000);
      }
      const rest = await read(c.id);
      const [x, y, width, height] = rest.node.box;
      const point = { x: ox + x + width / 2, y: oy + y + height / 2 };
      const act = {
        in: () => move(cdp, point),
        out: () => move(cdp, corner),
        press: () => button(cdp, 'mousePressed', point),
        release: () => button(cdp, 'mouseReleased', point),
        focus: async () => {
          if (combined || await focused()) await press(cdp, 'Tab', 9);
          else await evaluate(cdp, `document.querySelector('canvas').focus()`);
          same(`${control.name} ${theme} ${lang} ${c.name}: has the focus`, 1, await focused() === c.id ? 1 : 0, 0);
        },
        blur: () => press(cdp, 'Tab', 9),
      };
      for (const [i, step] of c.steps.entries()) {
        const want = found[index].steps[i];
        const under = combined ? found[index].backdrop : backdrop;
        const at = `${control.name} ${theme} ${lang} ${c.name} ${step}${reduced ? ' with reduced motion' : ''}`;
        // Else nothing would pass for a motion.
        const still = c.still === true || c.still?.[theme]?.includes(step);
        same(`${at}: the reference changes`, still ? 0 : 1, JSON.stringify(want[0]) === JSON.stringify(want.at(-1)) ? 0 : 1, 0);
        await time(base);
        await act[step]();
        if (reduced) {
          compareButton(control, at, want.at(-1), want.at(-1), await read(c.id), rest, under, linear);
          same(`${at}: nothing moves`, 0, await running() === false ? 0 : 1, 0);
        } else {
          for (const [n, ms] of times.entries()) {
            await time(base + ms);
            compareButton(control, `${at} at ${ms} ms`, want[n], want.at(-1), await read(c.id), rest, under, linear);
            // In dark, only as CSS blends: the linear blend over the neighbour's
            // translucent fill reads 3 of 255 low, at rest too.
            if (combined && step === 'focus' && (theme === 'light' || direct)) compareJoin(`${at} at ${ms} ms, canvas`,
              { style: want[n], edges: found[index].edges[i][n] }, await canvasEdges(cdp, [ox + x, oy + y, width, height]));
            // The border's own pixels beside the ring, on a box on whole pixels.
            if (borderRow && step === 'focus') {
              const mine = await canvasEdges(cdp, [ox + x, oy + y, width, height]);
              for (const edge of ['left', 'top']) {
                same(`${at} at ${ms} ms, canvas ${edge} border pixel`, found[index].edges[i][n][edge][REACH], mine[edge][REACH], COLOR);
              }
            }
          }
        }
        base += 1000;
        await time(base);
        same(`${at}: still moving after the end`, 0, await running() === false ? 0 : 1, 0);
      }
    }
  });
}

// What the two show together: the fill, the border over what lies under it, the
// label, the ring, and how far a press moved them.
function compareButton(control, at, theirs, settled, { node, label }, rest, backdrop, linear) {
  const { outer, inner, rings } = roles({ ...node, shapes: node.shapes.map(cut) }, 0.05);
  const [ring] = control.rings(at, { theirs, settled, rings, box: node.box });
  const surface = outer ?? inner;
  if (!surface || !label || !rest.label) return differences.push(`${at}: no surface or label`);
  const ink = (color, shape) => color ? [...color.slice(0, 3), color[3] * shape.opacity] : [0, 0, 0, 0];
  const bytes = color => color.map(v => v * 255);
  const filled = inner ?? outer;
  const inside = over(ink(filled.fill, filled), backdrop, linear);
  const theirInside = over(theirs.fill, backdrop);
  same(`${at} fill`, bytes(theirInside), bytes(inside), COLOR);
  // Under a border a Button of the reference has no background.
  const under = control.under(theirs);
  const theirRing = over(theirs.ring, backdrop);
  const ourRing = over(ink(ring?.border?.color, ring), backdrop, linear);
  same(`${at} border colour`, bytes(control.border(theirs, { under, ring: theirRing, backdrop, inside: theirInside })),
    bytes(over(outer ? ink(outer.border?.color, outer) : [0, 0, 0, 0], !inner ? inside : under ? ourRing : backdrop, linear)), COLOR);
  same(`${at} label colour`, bytes(over(theirs.label, theirInside)),
    bytes(over([...label.color.slice(0, 3), label.color[3] * label.opacity], inside, linear)), COLOR);
  same(`${at} ring reach`, theirs.spread, ring ? (ring.rect[2] - node.box[2]) / 2 : 0, LENGTH);
  if (theirs.spread > 0.5) {
    same(`${at} ring width`, theirs.spread + (under ? theirs.borderWidth : 0), ring?.border?.width ?? 0, LENGTH);
    same(`${at} ring colour`, bytes(theirRing), bytes(ourRing), COLOR);
  }
  same(`${at} shift of the box`, theirs.shift, surface.rect[1] + surface.rect[3] / 2 - node.box[1] - node.box[3] / 2, LENGTH);
  same(`${at} shift of the label`, theirs.shift, label.y - rest.label.y, LENGTH);
  // The sides without a border are the ones cut off.
  if (theirs.widths) {
    const [top, right, bottom, left] = theirs.widths.map(width => width === 0);
    same(`${at} joined sides`, [left, top, right, bottom].map(Number), (surface.gone ?? [0, 0, 0, 0]).map(Number), 0);
  }
}

// The two combinations: a Button in an Input Group and in a Button Group.
const COMBINED_STEPS = ['focus', 'blur', 'in', 'out'];
const ACTIONS = ['ghost', 'outline', 'default'].map(variant => ({ name: `action ${variant}`, id: variant,
  selector: `[data-action-variant=${variant}] button`, steps: COMBINED_STEPS }));
const SEGMENTS = ['middle horizontal', 'last vertical'].map(id => {
  const [position, orientation] = id.split(' ');
  return { name: `group ${id}`, id, steps: COMBINED_STEPS,
    selector: `[data-specimen-position=${position}][data-specimen-orientation=${orientation}] [data-measured]` };
});
const share = (cases, [i, n] = [1, 1]) => cases.filter((c, at) => at % n === i - 1);
const actions = (theme, lang, slice) =>
  buttons(theme, lang, 'data-action-variant', share(ACTIONS, slice), { combined: true });
const segments = (theme, lang, slice, direct) =>
  buttons(theme, lang, 'data-specimen-position', share(SEGMENTS, slice), { combined: true, direct });

// A Button alone, on whole pixels: a ring halfway must stay off its border.
const RING = [{ name: 'outline', ...look('outline'), selector: look('outline').selector.replace('[data-slot=button]', 'button'),
  steps: ['focus', 'blur'] }];

const only = process.argv.slice(2);
const PARTS = {
  switch: () => switches('light', 'en', SWITCH_CASES),
  // A page of its own: a canvas that was pressed shows no keyboard ring.
  'switch-focus': () => switches('light', 'en', FOCUS),
  'switch-rtl': () => switches('light', 'ar', SWITCH_CASES.slice(0, 2)),
  'switch-dark': () => switches('dark', 'en', SWITCH_CASES.slice(0, 2)),
  trigger: selectTrigger,
  'list-below': () => selectList(300, 'bottom'),
  'list-above': () => selectList(760, 'top'),
  'list-below-direct': () => selectList(300, 'bottom', true),
  'list-above-direct': () => selectList(760, 'top', true),
  still,
  slider: () => sliderRing('light', 'en'),
  'slider-dark': () => sliderRing('dark', 'ar'),
  tabs: () => tabsMotion({ origin, times, page, canvasPage, crawl, hold, finish, move, click, press, media, same, LENGTH, COLOR }),
  button: () => buttons('light', 'en', VARIANT, POINTER),
  // Invalid, its border is translucent here: what lies under it shows.
  'button-dark': () => buttons('dark', 'ar', VARIANT,
    [...POINTER, { name: 'invalid default', ...look('default', true), steps: ['in', 'out'] }]),
  // Pages of their own, as for the Switch.
  'button-focus': () => buttons('light', 'en', VARIANT, KEYBOARD),
  'button-focus-dark': () => buttons('dark', 'ar', VARIANT, KEYBOARD),
  'button-link': () => buttons('light', 'en', LINK, [{ name: 'link', ...link, steps: ['in', 'out'] }]),
  'button-ring-dark': () => buttons('dark', 'en', VARIANT, RING, { combined: true, borderRow: true }),
  'input-group': slice => actions('light', 'en', slice),
  'input-group-dark': slice => actions('dark', 'en', slice),
  'button-group': slice => segments('light', 'en', slice),
  'button-group-dark': slice => segments('dark', 'en', slice),
  'button-group-rtl': slice => segments('light', 'ar', slice),
  'button-group-dark-direct': slice => segments('dark', 'en', slice, true),
  'input-group-rtl': slice => actions('light', 'ar', slice),
  badge: () => badges('light', BADGE_POINTER),
  'badge-dark': () => badges('dark', BADGE_POINTER),
  'badge-focus': () => badges('light', BADGE_KEYBOARD),
  'badge-focus-dark': () => badges('dark', BADGE_KEYBOARD),
  // On the canvas alone: the reference has no rule for reduced motion.
  'badge-still': async () => {
    await badges('light', BADGE_POINTER, { reduced: true, dom: false });
    await badges('light', BADGE_KEYBOARD, { reduced: true, dom: false });
  },
  // Reduced motion, the keyboard again on a page of its own.
  'button-still': async () => {
    await buttons('light', 'en', VARIANT, POINTER.slice(0, 2), { reduced: true });
    await buttons('light', 'en', VARIANT, KEYBOARD.slice(1, 3), { reduced: true });
  },
};
// Only a part that takes a slice can be given one.
const asked = only.map(arg => {
  const [, name, i, n] = /^([\w-]+)(?::([1-9])\/([1-9]))?$/.exec(arg) ?? [];
  if (!Object.hasOwn(PARTS, name) || (n && (!PARTS[name].length || Number(i) > Number(n)))) {
    throw new Error(`no part ${arg}: give one of ${Object.keys(PARTS).join(', ')}`);
  }
  return { name, label: arg, slice: n && [Number(i), Number(n)] };
});
try {
  for (const [name, run] of Object.entries(PARTS)) {
    for (const { label, slice } of only.length ? asked.filter(part => part.name === name) : [{ label: name }]) {
      await run(slice).catch(error => differences.push(`${label}: ${error.message}`));
      console.log(`${label}: done, ${differences.length} differences so far`);
    }
  }
} finally {
  closeServer();
}
for (const line of differences) console.log(line);
console.log(`${compared} values compared, ${differences.length} differ`);
process.exit(differences.length ? 1 : 0);
