// The part of verify-panel.mjs for the WebGPU page: every stored cell of an
// open list, and the positions of the panel against `<name>.json` of
// positions.mjs. The spec's "verify.canvas" names what the canvas says its
// boxes are through ("lists") and what it painted ("paint"), and the classes of
// the parts it has no other way to find.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_BACKDROP, CANVAS_STILL, trackMessagePaint } from '../canvas-paint.mjs';
import { evaluate, withPage } from '../measure-input-text.mjs';
import { raceTimeout } from '../start-browser.mjs';
import { act, close, expand, fill, matches, open } from './measure.mjs';
import { adapterKind } from '../viewer-results.mjs';
import { apart, bytes, over, parse, steps, wanted } from './verify-canvas.mjs';

const PLACE = 0.05;
const BROWSERS = 2;
const frames = 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))';

async function until(cdp, expression, what) {
  for (const end = Date.now() + 60000; ; await delay(25)) {
    try {
      if (await evaluate(cdp, expression)) return;
    } catch {} // The page is being replaced.
    if (Date.now() > end) throw new Error(what);
  }
}

async function load(cdp, url) {
  await cdp.send('Page.navigate', { url: 'about:blank' });
  await cdp.send('Page.navigate', { url });
  await until(cdp, `location.href === ${JSON.stringify(url)} && document.documentElement?.dataset.smoke === 'pass'`,
    `${url} did not load`);
  await evaluate(cdp, `document.fonts.ready.then(() => ${frames})`, { awaitPromise: true });
}

// What the canvas says once nothing of it moves.
const asked = async (cdp, call) => {
  await evaluate(cdp, CANVAS_STILL, { awaitPromise: true });
  return evaluate(cdp, `(async () => { const api = ${CANVAS_API}; return JSON.parse(api.${call}()); })()`, { awaitPromise: true });
};

const box = rect => rect && { x: rect[0], y: rect[1], width: rect[2], height: rect[3] };

export async function canvasPositions(tools, component, placed, canvas, folder) {
  const lists = cdp => asked(cdp, canvas.lists);
  const { origin, system, differ } = tools;
  const { cases } = JSON.parse(readFileSync(join(folder, `${placed.cases}.json`), 'utf8'));
  let compared = 0;
  const address = (one, dir) => {
    const reference = fill(system.url, { component: placed.page, ...system.themes.light, ...system.directions[dir] });
    const url = new URL(`webgpu.html${new URL(reference, origin).search}`, origin);
    for (const key of placed.query) url.searchParams.set(key, one[key]);
    url.searchParams.set('x', one.trigger.x);
    url.searchParams.set('y', one.trigger.y);
    return url.href;
  };
  const shares = Object.keys(system.directions).flatMap(dir =>
    Array.from({ length: BROWSERS }, (_, at) => ({ dir, at })));
  await Promise.all(shares.map(async ({ dir, at }) => {
    const mine = cases.filter(one => one.dir === dir).filter((_, i) => i % BROWSERS === at);
    // The canvas may take longer to start than withPage waits.
    await withPage(`${origin}/mikui.html?component=${placed.page}`, async cdp => {
      await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] });
      await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
      await cdp.send('Page.enable');
      for (const one of mine) {
        await cdp.send('Emulation.setDeviceMetricsOverride', { ...one.viewport, deviceScaleFactor: 1, mobile: false });
        await load(cdp, address(one, dir));
        const here = {
          component, part: 'positions',
          cell: `dir=${dir},${placed.query.map(key => `${key}=${one[key]}`).join(',')},place=${one.place}`,
        };
        const [closed] = await lists(cdp);
        const off = closed && Object.entries(one.trigger).some(([side, value]) => Math.abs(box(closed.trigger)[side] - value) > PLACE);
        if (!closed || off) {
          differ(here, 'webgpu', 'trigger', JSON.stringify(one.trigger), JSON.stringify(closed?.trigger));
          continue;
        }
        const point = { x: one.trigger.x + one.trigger.width / 2, y: one.trigger.y + one.trigger.height / 2 };
        await pressAt(cdp, point);
        await evaluate(cdp, frames, { awaitPromise: true });
        const [open] = await lists(cdp);
        if (!open?.open) {
          differ(here, 'webgpu', 'open', true, false);
          continue;
        }
        const found = {
          trigger: box(open.trigger), value: box(open.value_box), panel: box(open.panel), text: box(open.text_box),
        };
        for (const part of Object.keys(placed.selectors)) {
          if (!one[part] || !found[part]) {
            if (!!one[part] !== !!found[part]) differ(here, 'webgpu', part, !!one[part], !!found[part]);
            continue;
          }
          for (const [side, value] of Object.entries(one[part])) {
            if (!(Math.abs(found[part][side] - value) <= PLACE)) {
              differ(here, 'webgpu', `${part} ${side}`, value, Number(found[part][side].toFixed(2)));
            }
          }
        }
        // Our list has one box that scrolls, where the reference has two.
        const scroll = one.scroll.panel + one.scroll.list;
        if (!(Math.abs(open.scroll - scroll) <= 1)) differ(here, 'webgpu', 'scroll', scroll, open.scroll);
        if (open.side !== one.side) differ(here, 'webgpu', 'side', one.side, open.side);
        compared++;
      }
    });
  }));
  console.log(`${component}: compared ${compared} of ${cases.length} positions of the open panel in WebGPU`);
}

// The window the reference's cells were measured in.
const WINDOW = { width: 1280, height: 800 };
// Where the one list of a page opens from, with room on every side.
const TRIGGER = { x: 544, y: 384 };
// How far, in 8 bits, a colour may be from what CSS shows.
const PAINTED = 1;
const PIXEL = 1;
// A blurred shadow is the painter's own approximation: it is reported.
const REPORTED = ['the shadow'];
// A colour may be said by the property's token or by what it inherits.
const said = value => value?.inherited ?? wanted(value);
// The options of the specimens, and which one each value of "item" means.
const ITEMS = { other: 0, chosen: 1, disabled: 2 };

const size = cdp => cdp.send('Emulation.setDeviceMetricsOverride', { ...WINDOW, deviceScaleFactor: 1, mobile: false });

// The pixels around a panel, at `spots` from its corner.
const picked = (panel, clip, spots) => `Object.fromEntries(Object.entries(${JSON.stringify(spots)}).map(([name, [x, y]]) => {
  const [column, row] = [Math.floor(${panel.x} + x - ${clip.x}), Math.floor(${panel.y} + y - ${clip.y})];
  if (!(column >= 0 && column < image.width && row >= 0 && row < image.height)) throw new Error(name + ' is outside the picture');
  const i = 4 * (row * image.width + column);
  return [name, [image.data[i] / 255, image.data[i + 1] / 255, image.data[i + 2] / 255]];
}))`;
// The crop of the window around a panel. The box and the crop are of the page,
// which is scrolled by `scroll`.
const around = ({ x, y, width, height }, [scrollX, scrollY] = [0, 0]) => {
  const [left, top] = [Math.max(scrollX, Math.floor(x) - 10), Math.max(scrollY, Math.floor(y) - 10)];
  const clip = {
    x: left, y: top,
    width: Math.min(scrollX + WINDOW.width, Math.ceil(x + width) + 10) - left,
    height: Math.min(scrollY + WINDOW.height, Math.ceil(y + height) + 10) - top,
  };
  // Chrome on Linux never answers for a crop without a size.
  if (!(clip.width > 0 && clip.height > 0)) throw new Error(`the panel at ${[x, y, width, height]} is not in the window`);
  return clip;
};

// Where pixels are compared, clear of every edge and text.
function spotsOf(panel, item, separator, arrows) {
  const { width, height } = panel.box;
  return {
    // At the top, where no shadow reaches.
    'the ring': [width / 2, -0.5],
    'the shadow': [width / 2, height + 3],
    'the panel': [2, height / 2],
    ...item && { 'the item': [item.box.x + 3, item.box.y + item.box.height / 2] },
    ...separator && { 'the separator': [width * 0.75, separator.box.y + 0.5] },
    ...arrows && { 'the upper arrow': [12, 3], 'the lower arrow': [12, height - 4] },
  };
}

async function referencePixels(cdp, spec, instance, state, spots) {
  const opening = {
    press: fill(spec.open.press, { specimen: instance.specimen }),
    panel: fill(spec.open.panel, { specimen: instance.specimen }),
  };
  await open(cdp, evaluate, opening);
  await act(cdp, evaluate, state, fill(spec.drive.pointer, { specimen: instance.specimen, item: instance.item }), spec.highlighted);
  const panel = await evaluate(cdp, `Promise.all(document.getAnimations().map(a => a.finished.catch(() => {}))).then(() => {
    const box = document.querySelector(${JSON.stringify(opening.panel)}).getBoundingClientRect();
    return { x: box.x + scrollX, y: box.y + scrollY, width: box.width, height: box.height };
  })`, { awaitPromise: true });
  // Chrome may ring a panel that takes the focus back after keys closed an
  // earlier one. That outline is the browser's, not the component's.
  await evaluate(cdp, `document.querySelector(${JSON.stringify(opening.panel)}).style.outline = 'none'`);
  // Other specimens lie behind the panel, which is outside their tree.
  await evaluate(cdp, `for (const node of document.body.children) {
    if (!node.querySelector(${JSON.stringify(opening.panel)}) && !node.matches(${JSON.stringify(opening.panel)})) node.style.visibility = 'hidden';
  }`);
  await evaluate(cdp, frames, { awaitPromise: true });
  const clip = around(panel, await evaluate(cdp, '[scrollX, scrollY]'));
  const { data } = await cdp.send('Page.captureScreenshot', { captureBeyondViewport: false, clip: { ...clip, scale: 1 } });
  const found = await evaluate(cdp, `(async () => {
    const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
    const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
    context.drawImage(bitmap, 0, 0);
    const image = context.getImageData(0, 0, bitmap.width, bitmap.height);
    return ${picked(panel, clip, spots)};
  })()`, { awaitPromise: true });
  await evaluate(cdp, "for (const node of document.body.children) node.style.visibility = ''");
  await close(cdp, evaluate, opening);
  return found;
}

const api = body => `(async () => { const api = ${CANVAS_API}; ${body} })()`;
const read = (cdp, body) => evaluate(cdp, api(body), { awaitPromise: true });
const mouse = (cdp, type, point, extra = {}) => cdp.send('Input.dispatchMouseEvent', { type, ...point, ...extra });
// The press and the release are sent together: a press held for long is another
// gesture, and a busy machine can take that long between two calls.
async function pressAt(cdp, point) {
  await mouse(cdp, 'mouseMoved', point);
  await Promise.all([
    mouse(cdp, 'mousePressed', point, { button: 'left', buttons: 1, clickCount: 1 }),
    mouse(cdp, 'mouseReleased', point, { button: 'left', clickCount: 1 }),
  ]);
}
async function key(cdp, name, code) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key: name, code: name, windowsVirtualKeyCode: code });
  }
  await evaluate(cdp, frames, { awaitPromise: true });
}
const middle = ([x, y, width, height]) => ({ x: x + width / 2, y: y + height / 2 });
const away = { x: 1, y: 1 };

// Opens the list of the page and puts it in `state`, then returns what it is.
async function openOnCanvas(cdp, lists, state, item, differ) {
  const [closed] = await lists(cdp);
  const point = middle(closed.trigger);
  await pressAt(cdp, point);
  await evaluate(cdp, frames, { awaitPromise: true });
  let [now] = await lists(cdp);
  if (!now.open) return differ('open', true, false);
  const target = now.items[ITEMS[item]];
  if (state === 'hover' || state === 'left') await mouse(cdp, 'mouseMoved', middle(target.rect));
  if (state === 'left') await mouse(cdp, 'mouseMoved', away);
  if (state === 'focus') {
    await key(cdp, 'Home', 36);
    for (let step = 0; step < 100 && (await lists(cdp))[0].highlighted !== target.label; step++) {
      await key(cdp, 'ArrowDown', 40);
    }
  }
  await evaluate(cdp, frames, { awaitPromise: true });
  [now] = await lists(cdp);
  return now;
}

// What the canvas drew of one cell of each part, against the data.
function compare(differ, classes, parts, cells, open, shapes, texts, colors) {
  const [px, py, pw, ph] = open.panel;
  const same = (a, b) => a.every((value, i) => Math.abs(value - b[i]) <= 0.01);
  const at = rect => shapes.filter(shape => same(shape.rect, rect));
  const color = value => colors.get(said(value));
  const length = value => parseFloat(wanted(value));
  const panelFill = color(cells.panel.style['background-color']);
  // A fill on the panel, as the screen shows it.
  const paint = (part, rect, value, radius, opacity = 1) => {
    const want = color(value);
    const inks = at(rect).filter(shape => shape.fill?.[3] > 0 && !shape.border);
    if (want[3] === 0) {
      if (inks.length) differ(part, 'fill', 'none', inks[0].fill.join(' '));
      return;
    }
    const ink = inks.at(-1);
    if (!ink) return differ(part, 'fill', said(value), 'none');
    // A faded item is painted as CSS shows it, which leaves nothing to blend.
    const shown = over(ink.fill, panelFill, true), expected = over([...over(want, panelFill), opacity], panelFill);
    if (apart(shown, expected) > PAINTED) differ(part, 'fill', bytes(expected), bytes(shown));
    if (radius !== undefined && !ink.radii.every(found => Math.abs(found - Math.min(length(radius), rect[3] / 2)) <= 0.01)) {
      differ(part, 'radius', length(radius), ink.radii.join(' '));
    }
  };
  const named = name => open.parts.find(([found]) => found === name)?.[1];
  for (const id of parts) {
    const part = id.split('/')[1];
    const cell = cells[part];
    const { box, style } = cell;
    const label = open.items[ITEMS[cells.which]]?.label;
    let rect;
    if (part === 'panel') rect = open.panel;
    else if (part === 'item') rect = open.items[ITEMS[cells.which]]?.rect;
    else if (part.startsWith('scroll-')) rect = [px + box.x, py + box.y, box.width, box.height];
    else if (part === 'item-text') {
      const items = open.parts.filter(([name]) => name === classes[part]);
      rect = items[ITEMS[cells.which]]?.[1];
    } else if (part === 'item-check') {
      // Only the chosen item's mark is laid out.
      rect = named(classes[part]);
    } else rect = named(classes[part]);
    if (!rect) {
      differ(id, 'box', 'one', 'none');
      continue;
    }
    const found = part.startsWith('scroll-') ? box : { x: rect[0] - px, y: rect[1] - py, width: rect[2], height: rect[3] };
    // The panel clips what reaches past it.
    const [left, right] = [Math.max(0, box.x), Math.min(pw, box.x + box.width)];
    for (const [side, value] of Object.entries({ ...box, x: left, width: right - left })) {
      if (!(Math.abs(found[side] - value) <= PLACE)) differ(id, `box ${side}`, value, Number(found[side].toFixed(2)));
    }
    if (part === 'panel') paint(id, open.panel, style['background-color'], style['border-top-left-radius']);
    if (part === 'item') {
      paint(id, rect, style['background-color'], style['border-top-left-radius'], Number(cells.item_opacity));
      if (cell.highlighted !== undefined && cell.highlighted !== (open.highlighted === label)) {
        differ(id, 'highlighted', cell.highlighted, open.highlighted === label);
      }
    }
    if (part === 'separator' || part.startsWith('scroll-')) paint(id, rect, style['background-color']);
    if (part === 'heading' || part === 'item-text') {
      // A list's text is painted after the trigger's, which it may lie over.
      const text = texts.findLast(text => text.y >= rect[1] - 0.05 && text.y < rect[1] + rect[3]
        && text.x >= rect[0] - 1 && text.x < rect[0] + rect[2] && (part === 'heading' || text.text === label));
      if (!text) {
        differ(id, 'texts', 'one', 'none');
        continue;
      }
      if (text.size !== length(style['font-size'])) differ(id, 'font size', length(style['font-size']), text.size);
      if (text.weight !== Number(style['font-weight'])) differ(id, 'font weight', style['font-weight'], text.weight);
      // An item fades with all it holds.
      const opacity = part === 'item-text' ? Number(cells.item_opacity) : 1;
      const background = part === 'item-text' ? color(cells.item_fill) : [0, 0, 0, 0];
      const under = over(background, panelFill);
      // The item fades as one over the panel, its own fill with it.
      const expected = over([...over(color(style.color), under), opacity], panelFill);
      const seen = over([...text.color.slice(0, 3), text.color[3] * text.opacity], under);
      if (apart(seen, expected) > PAINTED) differ(id, 'colour', bytes(expected), bytes(seen));
    }
  }
}

// One step of a cell. A step takes seconds, also on a software adapter: one
// that takes minutes is stuck and must say so before the CI job ends.
const STUCK = 180000;
function stepsOf(name) {
  const took = {};
  const step = async (what, run) => {
    const start = Date.now();
    try {
      return await raceTimeout(run(), STUCK, `${name}: ${what} takes over ${STUCK / 1000} s`);
    } finally {
      took[what] = (took[what] ?? 0) + Date.now() - start;
    }
  };
  const said = () => Object.entries(took).map(([what, ms]) => `${what} ${Math.round(ms / 1000)} s`).join(', ');
  return { step, said };
}

// Every stored cell of one theme and direction.
export async function canvasCells(tools, data, page) {
  const { spec, origin, system, differ } = tools;
  const { canvas } = spec.verify;
  const lists = cdp => asked(cdp, canvas.lists);
  const part = name => `${data.component}/${name}`;
  const address = fill(system.url, { component: spec.page, ...page.query });
  const ids = Object.keys(spec.parts);
  const parts = Object.fromEntries(ids.map(id => [id.split('/')[1], new Map(expand(data.parts[id]))]));
  const visited = new Set();
  const tally = { reads: 0, pixels: 0, largest: {} };
  const reachable = page.cells.filter(cell => !cell.unreachable);
  const specimens = new Map();
  for (const cell of reachable) {
    const { list, align } = cell.axis;
    const name = `${list}-${align}`;
    specimens.set(name, [...specimens.get(name) ?? [], cell]);
  }
  const used = [...new Set(Object.values(parts).flatMap(cells => [...cells.values()])
    .flatMap(({ style }) => [said(style['background-color']), said(style.color)]))];
  const colors = new Map();
  await withPage(`${origin}/${address}`, async cdp => {
    const found = await evaluate(cdp, `(${parse})(${JSON.stringify(used)})`);
    used.forEach((value, i) => colors.set(value, found[i]));
  }, { coldStart: true });
  for (const [name, cells] of specimens) {
    const { step, said } = stepsOf(`${data.component} ${page.theme} ${page.dir} ${name}`);
    // The reference's pixels of each cell, with its list open on its page.
    const pixels = new Map();
    const belongs = (id, axis) => matches(spec.parts[id].when, axis);
    const spotsFor = cell => {
      const stored = id => parts[id].get(cell.key);
      return spotsOf(stored('panel'), belongs(part('item'), cell.axis) && stored('item'),
        belongs(part('separator'), cell.axis) && stored('separator'),
        belongs(part('scroll-up'), cell.axis));
    };
    await withPage(`${origin}/${address}`, async cdp => {
      await size(cdp);
      await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
      await evaluate(cdp, `document.fonts.ready.then(() => ${frames})`, { awaitPromise: true });
      for (const cell of cells) {
        const specimen = fill(spec.specimen, cell.axis);
        pixels.set(cell.key, await step('reference',
          () => referencePixels(cdp, spec, { specimen, item: cell.axis.item }, cell.state, spotsFor(cell))));
      }
    }, { coldStart: true });
    const url = new URL(`webgpu.html${new URL(address, origin).search}`, origin);
    url.searchParams.set('component', spec.verify.positions.page);
    url.searchParams.set('specimen', name);
    url.searchParams.set('x', TRIGGER.x);
    url.searchParams.set('y', TRIGGER.y);
    await withPage(`${origin}/mikui.html?component=${spec.page}`, async cdp => {
      await size(cdp);
      await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] });
      await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
      await cdp.send('Page.enable');
      await cdp.send('Page.addScriptToEvaluateOnNewDocument', {
        source: `if (navigator.gpu) { ${CANVAS_BACKDROP}; (${trackMessagePaint})(); }`,
      });
      await step('load', () => load(cdp, url.href));
      const info = await evaluate(cdp, `navigator.gpu.requestAdapter().then(({ info: { vendor, architecture, device, description, isFallbackAdapter } }) =>
        ({ vendor, architecture, device, description, isFallbackAdapter }))`, { awaitPromise: true });
      const rounds = adapterKind(info) === 'software';
      for (const cell of cells) {
        const here = part => ({ component: data.component, part, cell: cell.key });
        const report = (part, property, expected, got) => differ(here(part), 'webgpu', property, expected, got);
        const open = await step('open', () => openOnCanvas(cdp, lists, cell.state, cell.axis.item, (...args) => report('', ...args)));
        if (!open) continue;
        const of = ids.filter(id => belongs(id, cell.axis));
        const stored = Object.fromEntries(of.map(id => [id.split('/')[1], parts[id.split('/')[1]].get(cell.key)]));
        if (Object.values(stored).some(value => !value)) {
          report('', 'cell', 'one', 'none');
        } else {
          const shapes = await asked(cdp, canvas.paint);
          const texts = await read(cdp, 'return JSON.parse(api.debug_texts());');
          compare(report, canvas.parts, of, { ...stored, item_opacity: stored.item?.style.opacity ?? 1,
            item_fill: stored.item?.style["background-color"], which: cell.axis.item }, open, shapes, texts, colors);
          for (const id of of) visited.add(`${id} ${cell.key}`);
          const [x, y, width, height] = open.panel;
          const panel = { x, y, width, height };
          const clip = around(panel);
          const got = await step('read', () => evaluate(cdp, `(async () => {
            await window.messagePaintDone();
            const image = await window.readMessagePaint(${clip.x}, ${clip.y}, ${clip.width}, ${clip.height});
            return ${picked(panel, clip, spotsFor(cell))};
          })()`, { awaitPromise: true }));
          tally.reads++;
          for (const [spot, value] of Object.entries(pixels.get(cell.key))) {
            const difference = apart(value, got[spot]);
            tally.pixels++;
            tally.largest[spot] = Math.max(tally.largest[spot] ?? 0, difference);
            if (difference > PIXEL && !REPORTED.includes(spot) && !(rounds && steps(value, got[spot]) <= 0.5)) report(part('panel'), `pixel ${spot}`, bytes(value), bytes(got[spot]));
          }
        }
        await step('close', () => key(cdp, 'Escape', 27));
      }
    });
    tools.progress(data, page, `${name} in WebGPU (${said()})`);
  }
  return { visited, tally };
}
