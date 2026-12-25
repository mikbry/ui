// An open Drawer has the reference's panel, handle, header, body placeholder,
// footer buttons, close button and spacing, on the canvas and in the DOM pane:
// all seven examples at four widths, and what is drawn around the panel.
//
// Every expected value is read from viewer-reference/index.html in this run.
// Geometry is relative to the panel; the panel's own box is relative to the
// window. Run `./build.sh` first. An argument such as `448/2` or `448` runs
// only the matching light cases.
import assert from 'node:assert/strict';
import {CANVAS_BACKDROP, trackMessagePaint} from './canvas-paint.mjs';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';
import {DRAWN, escape, ledger, mouse, pixels, resize, until, useAmiri} from './modal-parity.mjs';

const pages = {reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html'};
const all = [0, 1, 2, 3, 4, 5, 6];
const light = {320: all, 448: all, 640: all, 800: all};
const dark = {448: [2], 800: [0, 6]};
// The cases whose pixels are compared, in both themes.
const painted = ['448/2', '800/0', '800/6'];
const only = process.argv.slice(2);
const wanted = key => !only.length || only.some(arg => key === arg || key.startsWith(arg + '/'));

// What still differs by more than 1 px, with its cause. An entry that no
// longer differs fails the run.
const listed = (host, keys, cause, fields) => keys.flatMap(key => fields.map(field => ({host, key, field, cause})));
const widths = [320, 448, 640, 800];
const at = index => widths.map(width => `${width}/${index}`);
const demo = "the delivery cards are 1 px lower each than the reference's (Radio Cards are not part of "
  + "Drawer), and the reference's example makes its first button 34 px high";
const offscreen = "the reference's snap panel keeps its full height and runs past the window, so its footer "
  + 'is out of sight; this one ends in the window';
const inputs = 'the label and the input have their own heights here (input fields are not part of Drawer)';
const hosts = ['gpu', 'dom'];
const differences = [
  ...hosts.flatMap(host => [
    ...listed(host, at(0), demo, ['button Confirm Delivery Time.height']),
    ...listed(host, ['320/0', '448/0', '640/0'], demo,
      ['panel.y', 'panel.height', 'button Cancel.y', 'button Confirm Delivery Time.y']),
    ...listed(host, ['800/0'], demo, ['button Confirm Delivery Time.y']),
    ...listed(host, at(5), offscreen, ['button Close.y']),
    ...listed(host, ['640/5', '800/5'], offscreen, ['placeholder.height']),
  ]),
  ...listed('dom', ['320/6', '448/6', '640/6'], inputs, ['panel.y', 'panel.height', 'button Save changes.y']),
  ...listed('dom', ['800/6'], inputs, ['panel.y', 'panel.height', 'button Save changes.y']),
  ...listed('gpu', ['800/6'], inputs, ['panel.y', 'panel.height', 'button Save changes.y']),
];

// The open panel of a DOM page. Parts are relative to it.
const DOM_STATE = host => `(() => {
  const visible = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden';
  const panel = [...document.querySelectorAll('${host === 'dom'
    ? 'dialog[data-slot=drawer-content]' : '[data-slot=drawer-popup], [data-slot=dialog-content]'}')].filter(visible).at(-1);
  if (!panel || panel.getAnimations().some(a => a.playState === 'running')) return null;
  const origin = panel.getBoundingClientRect();
  const box = e => { if (!visible(e)) return null; const r = e.getBoundingClientRect();
    return [r.x - origin.x, r.y - origin.y, r.width, r.height]; };
  const find = selector => [...panel.querySelectorAll(selector)].find(visible);
  const lines = element => {
    if (!visible(element)) return null;
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT), found = [];
    let node, top = null;
    while ((node = walker.nextNode())) for (let i = 0; i < node.data.length; i++) {
      const range = document.createRange();
      range.setStart(node, i); range.setEnd(node, i + 1);
      const r = range.getClientRects()[0];
      if (!r) continue;
      const middle = r.y + r.height / 2;
      if (top === null || Math.abs(middle - top) > 6) { found.push({text: '', left: Infinity, right: -Infinity}); top = middle; }
      const line = found.at(-1);
      line.text += node.data[i];
      if (node.data[i].trim()) { line.left = Math.min(line.left, r.x - origin.x); line.right = Math.max(line.right, r.right - origin.x); }
    }
    return found.map(line => [line.text.trim(), line.left, line.right]);
  };
  const title = find('[data-slot$=-title]:not([data-slot=field-title])'), description = find('[data-slot$=-description]:not([data-slot=field-description])');
  // The bar is the handle's own child here, and its ::after in the reference.
  const handle = find('[data-slot=drawer-handle], [data-slot=drawer-swipe-handle]');
  let bar = null;
  if (handle && ${host === 'dom'}) bar = box(handle.firstElementChild);
  else if (handle) {
    const after = getComputedStyle(handle, '::after'), [x, y, w, h] = box(handle);
    bar = [x + (w - parseFloat(after.width)) / 2, y + h - parseFloat(after.height), parseFloat(after.width), parseFloat(after.height)];
  }
  const placeholder = find('${host === 'dom' ? '[data-slot=drawer-placeholder]' : '.bg-muted:empty'}');
  const close = find('${host === 'dom' ? '[data-slot=drawer-close-button]' : '[data-slot=dialog-close]'}');
  const buttons = [...panel.querySelectorAll('button')].filter(b => visible(b) && b.textContent.trim()
      && b.getAttribute('data-slot') !== 'dialog-close' && b.getAttribute('role') !== 'radio')
    .map(b => [b.textContent.trim(), ...box(b)]).sort((a, b) => a[0].localeCompare(b[0]));
  const style = getComputedStyle(panel);
  const layers = style.boxShadow.split(/,(?![^(]*\\))/).filter(layer => !/rgba\\(0, 0, 0, 0\\)/.test(layer));
  return {window: [origin.x, origin.y, origin.width, origin.height],
    handle: box(handle), bar, title: box(title), titleLines: lines(title), description: box(description),
    lines: lines(description), placeholder: box(placeholder), close: box(close), buttons,
    radius: parseFloat(style.borderTopLeftRadius), border: parseFloat(style.borderTopWidth),
    shadow: layers.map(layer => layer.replace(/.*\\)/, '').trim()).join(', '),
    ringAlpha: Math.max(0, ...[...style.boxShadow.matchAll(/(?:\\/ |rgba\\([^)]*, )([\\d.]+)\\) 0px 0px 0px 1px/g)].map(m => Number(m[1])))};
})()`;

const GPU = "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_drawers()))";
// The same from the canvas's own layout and painted lines.
const GPU_STATE = `${GPU}.then(state => {
  if (!state.layers?.length || !state.parts) return null;
  const canvas = document.querySelector('canvas').getBoundingClientRect();
  const panel = state.layers.at(-1), index = state.layers.length - 1;
  const rel = ([x, y, w, h]) => [x - panel.x, y - panel.y, w, h];
  const part = slot => state.parts.find(p => p.slot === slot && p.rect[2] > 0 && p.rect[3] > 0);
  const box = slot => part(slot) ? rel(part(slot).rect) : null;
  const lines = slot => part(slot)?.lines?.map(([text, left, right]) => [text, left - panel.x, right - panel.x]) ?? null;
  const names = new Set(['Close', 'Cancel', 'Confirm Delivery Time', 'Save changes', 'Open Nested Drawer']);
  const buttons = state.parts.filter(p => ['drawer-close', 'drawer-trigger'].includes(p.slot)).map(p => {
    const [x, y, w, h] = p.rect;
    const control = state.controls.find(c => c.layer === index && names.has(c.name)
      && Math.abs(c.x - (x + w / 2)) < 0.5 && Math.abs(c.y - (y + h / 2)) < 0.5);
    return control && [control.name, ...rel(p.rect)];
  }).filter(Boolean);
  return {window: [canvas.x + panel.x, canvas.y + panel.y, panel.width, panel.height],
    handle: box('drawer-handle'), bar: box('drawer-handle-bar'), title: box('drawer-title'),
    titleLines: lines('drawer-title'), description: box('drawer-description'), lines: lines('drawer-description'),
    placeholder: box('drawer-placeholder'), close: box('drawer-close-button'),
    buttons: buttons.sort((a, b) => a[0].localeCompare(b[0])),
    radius: part('drawer-content')?.radius ?? null};
})`;

// The point to click on the trigger number `index`, scrolled into the window.
const trigger = (host, index) => host === 'gpu'
  ? `${GPU}.then(state => {
      const triggers = state.controls?.filter(c => c.layer === null);
      if (triggers?.length !== ${all.length}) return null;
      const r = triggers[${index}], canvas = document.querySelector('canvas');
      scrollBy(0, canvas.getBoundingClientRect().y + r.y - innerHeight / 2);
      const bounds = canvas.getBoundingClientRect();
      return {x: bounds.x + r.x, y: bounds.y + r.y};
    })`
  : `(() => {
      const buttons = [...document.querySelectorAll('button[aria-haspopup=dialog]')].filter(b => b.getClientRects().length);
      if (buttons.length !== ${all.length}) return null;
      buttons[${index}].scrollIntoView({block: 'center'});
      const r = buttons[${index}].getBoundingClientRect();
      return {x: r.x + r.width / 2, y: r.y + r.height / 2};
    })()`;

const closed = host => host === 'gpu'
  ? `${GPU}.then(state => !state.layers.length)`
  : "![...document.querySelectorAll('[data-slot=drawer-popup], [data-slot=dialog-content], dialog[data-slot=drawer-content]')].some(e => e.getClientRects().length)";

// The border or ring and the fill and, beside a panel with room there, its
// shadow and the page further out. A bottom panel has no page beside it to
// measure a shadow against: its shadow is compared as computed style only.
// The handle's bar, and the close button's fill left of its icon and the panel
// inside its box's corner, which a round button leaves bare.
function probes({window: [x, y, width, height], bar, close}) {
  const parts = {
    ...bar && {'handle bar': [bar[0] + bar[2] / 2, bar[1] + bar[3] / 2]},
    ...close && {'close fill': [close[0] + 4.5, close[1] + close[3] / 2],
      'close corner': [close[0] + 1.5, close[1] + 1.5]},
  };
  if (x < 16 && y > 40) return {...parts, 'edge': [width / 2 + 80, 0.5], 'panel': [width / 2 + 80, 4]};
  const low = Math.round(height * 0.75);
  return {...parts, 'page': [-150, low], 'outside 6': [-6, low], 'outside 4': [-4, low], 'outside 1': [-0.5, low],
    'edge': [0.5, low], 'panel': [6, low]};
}

// What the pixel reads cover, kept inside the canvas.
const region = ([x, y, width, height]) => [Math.max(8, x - 150), y, width - 2 + Math.min(150, x - 8), height - 16];

async function open(host, theme, body, options) {
  const query = `component=drawer&theme=${theme}&canvasRenderMode=readable`;
  return withPage(`http://127.0.0.1:${port}/${pages[host]}?${query}`, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    const drawn = () => host === 'gpu' ? read(DRAWN) : null;
    const settled = (get, label) => {
      let previous;
      return until(async () => {
        await drawn();
        const next = await get();
        const same = next && JSON.stringify(next) === previous;
        previous = JSON.stringify(next);
        return same && next;
      }, label);
    };
    await cdp.send('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]});
    if (host === 'gpu') {
      await read(CANVAS_BACKDROP);
      await read(`(${trackMessagePaint})()`);
    } else {
      await read(useAmiri);
    }
    return body({cdp, read, drawn, settled});
  }, options);
}

// One page per host, theme and pixel ratio, resized between widths. The cases
// whose pixels are read have a page of their own at ratio 2 (see `pixels`); the
// others keep ratio 1, which a software adapter draws four times faster.
const pass = (host, theme, cases, paint) => open(host, theme, async ({cdp, read, drawn, settled}) => {
  const found = {};
  const scale = paint ? 2 : 1;
  for (const [width, indices] of Object.entries(cases)) {
    for (const index of indices.filter(i => painted.includes(`${width}/${i}`) === paint)) {
      const key = `${width}/${index}`;
      await resize(cdp, host, {width: Number(width), height: 820, deviceScaleFactor: scale});
      const label = `${host} ${theme} ${key}`;
      const point = await settled(() => read(trigger(host, index)), `${label} trigger`);
      await mouse(cdp, point);
      await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: 1, y: 1});
      const state = await settled(() => read(host === 'gpu' ? GPU_STATE : DOM_STATE(host)), `${label} panel`);
      if (paint) {
        // A stale frame shows the panel elsewhere: the colours count once the
        // panel is where it was before they were read.
        const points = probes(state);
        const get = () => read(host === 'gpu' ? GPU_STATE : DOM_STATE(host));
        state.pixels = await settled(async () => {
          const before = await get();
          const [x, y] = before.window, [left, top] = region(before.window);
          // Points are relative to the panel, the crop may start further out.
          const moved = Object.values(points).map(([px, py]) => [px + x - left, py + y - top]);
          const colors = await pixels(cdp, host, read, {window: region(before.window)}, moved, scale);
          assert.deepEqual((await get()).window, before.window);
          return Object.fromEntries(Object.keys(points).map((name, i) => [name, colors[i]]));
        }, `${label} pixels`);
      }
      found[key] = state;
      const [x, y, w] = state.window;
      if (x < 16 && y > 40) {
        // A press just above a content-high panel is outside it for input too.
        await mouse(cdp, {x: x + w / 2, y: y - 20});
        await until(() => read(closed(host)), `${label}: a press above the panel closes it`);
      } else {
        await escape(cdp);
        await until(() => read(closed(host)), `${label} closed`);
      }
      await drawn();
    }
  }
  return found;
});

// In a window too short for the content the placeholder gives up its height, so
// that the footer's buttons stay in the panel and can be pressed. The
// reference's run past its panel, so only their place in ours is checked.
const short = host => open(host, 'light', async ({cdp, read, drawn, settled}) => {
  for (const [width, index] of [[448, 2], [640, 2], [640, 3]]) {
    await resize(cdp, host, {width, height: 360});
    const label = `${host} ${width}x360/${index}`;
    await mouse(cdp, await settled(() => read(trigger(host, index)), `${label} trigger`));
    const {window: [x, y, , height], placeholder, buttons} =
      await settled(() => read(host === 'gpu' ? GPU_STATE : DOM_STATE(host)), `${label} panel`);
    assert.ok(buttons.length, `${label} has no buttons`);
    for (const [name, , top, , high] of buttons) {
      assert.ok(top + high <= height && top >= placeholder[1] + placeholder[3],
        `${label}: ${name} at ${top}, ${high} high, under a placeholder ${placeholder} in a panel ${height} high`);
    }
    const [, left, top, wide, high] = buttons.find(([name]) => name === 'Close');
    await mouse(cdp, {x: x + left + wide / 2, y: y + top + high / 2});
    await until(() => read(closed(host)), `${label}: Close closes it`);
    await drawn();
  }
});

// A classic scrollbar is inside the width a media query sees and outside
// clientWidth: in this window the reference's example is past its 768 px
// breakpoint beside 760 px of page.
const SCROLLBAR = `document.head.append(Object.assign(document.createElement('style'),
  {textContent: 'html { overflow-y: scroll } ::-webkit-scrollbar { width: 15px }'})), true`;

// The responsive example beside that scrollbar, then, still open, in a window
// below the breakpoint.
const scrollbar = host => open(host, 'light', async ({cdp, read, drawn, settled}) => {
  await read(SCROLLBAR);
  await resize(cdp, host, {width: 775, height: 820});
  assert.deepEqual(await read('[innerWidth, document.documentElement.clientWidth]'), [775, 760],
    `${host}: no classic scrollbar of 15 px`);
  await mouse(cdp, await settled(() => read(trigger(host, 6)), `${host} 775/6 trigger`));
  await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: 1, y: 1});
  const wide = await settled(() => read(DOM_STATE(host)), `${host} 775/6 panel`);
  await drawn();
  // The reference swaps its dialog for a drawer, which stays open.
  await resize(cdp, host, {width: 448, height: 820});
  // The page takes a resize at its next frame.
  await read('new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))');
  return {wide, resized: await settled(() => read(DOM_STATE(host)), `${host} 448/6 resized panel`)};
}, {scrollbars: true});

// The panel's place across the window, and its parts. Its height is left to the
// cases above: the fields in this example have their own.
function compareAcross(key, actual, reference) {
  for (const [i, side] of [[0, 'x'], [2, 'width']]) {
    check('dom', key, `panel.${side}`, actual.window[i], reference.window[i]);
  }
  for (const part of ['handle', 'close', 'title', 'description']) {
    if (!reference[part]) {
      check('dom', key, part, actual[part] ? 'present' : 'none', 'none');
      continue;
    }
    sides.forEach((side, i) => check('dom', key, `${part}.${side}`, actual[part]?.[i], reference[part][i]));
  }
  for (const field of ['radius', 'border', 'shadow', 'ringAlpha']) {
    check('dom', key, field, actual[field], reference[field], 0.001);
  }
}

// One after the other, so that no more than three pages are open.
const collect = async (host, theme, cases) => ({
  ...await pass(host, theme, cases, false),
  ...await pass(host, theme, cases, true),
});

const {judge, check, finish} = ledger(differences);
const sides = ['x', 'y', 'width', 'height'];

function compare(host, key, actual, reference) {
  // The panel where it can be seen: the reference's snap panel runs past the
  // bottom of the window.
  const visible = ([x, y, width, height]) => [x, y, width, Math.min(height, 820 - 8 - y)];
  sides.forEach((side, i) => check(host, key, `panel.${side}`, visible(actual.window)[i], visible(reference.window)[i]));
  for (const part of ['handle', 'bar', 'placeholder', 'close']) {
    if (!reference[part]) {
      check(host, key, part, actual[part] ? 'present' : 'none', 'none');
      continue;
    }
    sides.forEach((side, i) => check(host, key, `${part}.${side}`, actual[part]?.[i], reference[part][i]));
  }
  // A text's line box is compared by its middle and its painted lines: the
  // canvas keeps one line height for a title in every layout.
  const middle = box => box && box[1] + box[3] / 2;
  for (const [part, lines] of [['title', 'titleLines'], ['description', 'lines']]) {
    if (!reference[part]) continue;
    check(host, key, `${part}.middle`, middle(actual[part]), middle(reference[part]));
    check(host, key, `${lines}.count`, actual[lines]?.length, reference[lines].length, 0);
    reference[lines].forEach(([text, left, right], i) => {
      const line = actual[lines]?.[i];
      check(host, key, `${lines}.${i}.words`, line?.[0], text);
      check(host, key, `${lines}.${i}.left`, line?.[1], left);
      check(host, key, `${lines}.${i}.right`, line?.[2], right);
    });
  }
  check(host, key, 'buttons', actual.buttons.map(b => b[0]).join(), reference.buttons.map(b => b[0]).join());
  reference.buttons.forEach(([name, ...box], i) => sides.forEach((side, s) =>
    check(host, key, `button ${name}.${side}`, actual.buttons[i]?.[s + 1], box[s])));
  if (host === 'gpu') check(host, key, 'radius', actual.radius, reference.radius, 0.001);
  if (host === 'dom') {
    for (const field of ['radius', 'border', 'shadow', 'ringAlpha']) {
      check(host, key, field, actual[field], reference[field], 0.001);
    }
  }
}

function comparePaint(host, theme, key, actual, reference) {
  // A shadow as how much it darkens the page: the pages behind differ.
  const read = (pixels, name) => name.startsWith('outside')
    ? pixels[name].map((v, c) => pixels.page[c] - v) : pixels[name];
  for (const name of Object.keys(reference.pixels).filter(name => name !== 'page')) {
    if (!actual.pixels[name]) {
      judge(`${host} ${theme}`, key, name, false, 'nothing there to read');
      continue;
    }
    const [ours, theirs] = [read(actual.pixels, name), read(reference.pixels, name)];
    // The canvas mixes a shadow's soft tail in linear light, a browser on sRGB
    // values: it is 4 or 5 levels fainter here, depending on the rasterizer.
    const tolerance = !name.startsWith('outside') ? 2 : host === 'gpu' ? 6 : 4;
    judge(`${host} ${theme}`, key, name, theirs.every((v, c) => Math.abs(v - ours[c]) <= tolerance),
      `${ours}, reference ${theirs}`);
  }
  // The shadow is fainter, not missing. A dark page hides a shadow.
  if (host === 'gpu' && theme === 'light' && key === '800/0') {
    const darkening = read(actual.pixels, 'outside 1');
    judge(`${host} ${theme}`, key, 'shadow, bounded', darkening.every(v => v >= 2), `${darkening} darker than the page`);
  }
}

const started = Date.now();
try {
  const cases = Object.fromEntries(Object.entries(light)
    .map(([width, indices]) => [width, indices.filter(i => wanted(`${width}/${i}`))])
    .filter(([, indices]) => indices.length));
  assert.ok(Object.keys(cases).length, `no case matches ${only}`);
  const run = async (theme, cases) => {
    const [reference, gpu, dom] = await Promise.all(['reference', 'gpu', 'dom'].map(host => collect(host, theme, cases)));
    for (const key of Object.keys(reference)) {
      for (const [host, found] of [['gpu', gpu], ['dom', dom]]) {
        compare(host, key, found[key], reference[key]);
        if (painted.includes(key)) comparePaint(host, theme, key, found[key], reference[key]);
      }
    }
    return {reference, gpu, dom};
  };
  const dumped = await run('light', cases);
  if (!only.length) await run('dark', dark);
  if (!only.length) await Promise.all(['gpu', 'dom'].map(short));
  if (!only.length) {
    const [reference, dom] = await Promise.all(['reference', 'dom'].map(scrollbar));
    compareAcross('775 with a scrollbar/6', dom.wide, reference.wide);
    compareAcross('448 after a resize/6', dom.resized, reference.resized);
  }
  if (process.env.PARITY_DUMP) console.log(JSON.stringify(dumped));
  finish();
  console.log(`PASS Drawer geometry, lines and paint: ${Object.values(cases).flat().length} light cases`
    + `${only.length ? '' : ' and 3 dark, 3 in a short window, 1 beside a scrollbar'} in ${((Date.now() - started) / 1000).toFixed(0)}s`);
} finally {
  closeServer();
}
