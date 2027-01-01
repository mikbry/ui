// How the Switch, Select, Slider and Tabs move: our canvas against the reference at
// the same times of the same motion.
//
//   node verify-motion.mjs [part]
//
// Needs Chrome and a build (build.sh). The reference's animations are paused and
// set to each time. The canvas has a clock of its own for tests
// (debug_set_motion_time). The Switch and the trigger are compared by what the
// painter was given, as are the ring of the Slider's thumb and the Tabs, the list
// by pixels.
import { setTimeout as delay } from 'node:timers/promises';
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
async function press(cdp, key, vk) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: vk });
  }
}

// Another `scale` than 1 is Chrome's own: an emulated one does not cut an
// outline to device pixels.
async function page(url, height, run, scale = 1) {
  await withPage(url, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height, deviceScaleFactor: scale === 1 ? 1 : 0, mobile: false });
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await media(cdp, false);
    await evaluate(cdp, `document.fonts.ready.then(() => ${settle})`, { awaitPromise: true });
    await run(cdp);
  }, { coldStart: true, scale });
}

// The canvas page, reloaded so that the drawn texture can be read.
async function canvasPage(query, height, run, scale) {
  const url = `${origin}/webgpu.html?${query}`;
  await page(url, height, async cdp => {
    await cdp.send('Page.enable');
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', {
      source: `if (navigator.gpu) { ${CANVAS_BACKDROP}; (${trackMessagePaint})(); }`,
    });
    const before = await evaluate(cdp, 'performance.timeOrigin');
    await cdp.send('Page.reload');
    for (const end = Date.now() + 60000; ; await delay(100)) {
      try {
        if (await evaluate(cdp, `performance.timeOrigin !== ${before} && document.documentElement.dataset.smoke === 'pass'`)) break;
      } catch {} // The page is being replaced.
      if (Date.now() > end) throw new Error(`${url}: the canvas is not ready`);
    }
    await delay(500);
    const api = body => evaluate(cdp, `(async () => { const api = ${CANVAS_API}; ${body} })()`, { awaitPromise: true });
    const linear = await api('return api.debug_uses_readable_srgb();');
    // Without the clock the canvas shows what it shows, and the values differ.
    const time = ms => api(`api.debug_set_motion_time?.(${ms}); await ${settle};`);
    const running = () => api('return api.debug_motion_running?.();');
    await run(cdp, { api, time, running, linear });
  }, scale);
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

const only = process.argv[2];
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
};
try {
  for (const [name, run] of Object.entries(PARTS)) {
    if (only && name !== only) continue;
    await run().catch(error => differences.push(`${name}: ${error.message}`));
    console.log(`${name}: done, ${differences.length} differences so far`);
  }
} finally {
  closeServer();
}
for (const line of differences) console.log(line);
console.log(`${compared} values compared, ${differences.length} differ`);
process.exit(differences.length ? 1 : 0);
