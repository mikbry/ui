// Controls that change under the pointer in the reference change the same way
// in both Mik/ui panes, light and dark. Every enabled control of each page is
// hovered with a real pointer in the reference; those whose computed
// background, colour, underline, opacity or ring change are then hovered in the
// DOM pane and on the canvas, and the values are compared at rest and on hover.
//
// Canvas values are pixels of the readable WebGPU attachment
// (`canvasRenderMode=readable`). Presented pixels are not read: compositor
// screenshots are blank on software adapters.
//
// Translucent reference colours are composited over the reference's backdrop
// before comparing. Tolerances, in 8-bit levels: 3 for computed styles
// (browsers round colour conversions differently), 3 for a canvas background
// (the smallest change here, a dark tint of 4% to 7%, is 7 levels), and 16
// for canvas ink, whose pixel coverage is estimated from antialiased glyphs.
//
// Run `./build.sh` first. `HOVER_ONLY=code-block,combobox` and `HOVER_THEME=dark`
// narrow a run; `HOVER_VERBOSE=1` prints every difference with its values.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {batchRows, loadRows, MAX_PANE_HEIGHT} from './viewer-diff.mjs';

// Headless Linux can report no pointing device, and then no hover style
// applies. Set before measure-input-text.mjs, which reads the variable, loads.
process.env.CHROME_EXTRA_ARGS ??= '';
if (!process.env.CHROME_EXTRA_ARGS.includes('--blink-settings')) {
  process.env.CHROME_EXTRA_ARGS += ' --blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2';
}
const {closeServer, evaluate, port, withPage} = await import('./measure-input-text.mjs');

const components = ['accordion', 'attachment', 'bubble', 'code-block', 'combobox', 'empty', 'field',
  'input-group', 'message-scroller', 'progress'];
const only = process.env.HOVER_ONLY?.split(',');
const here = fileURLToPath(new URL('.', import.meta.url));
const themes = process.env.HOVER_THEME ? [process.env.HOVER_THEME] : ['light', 'dark'];
const viewport = {width: 1270, height: 900, deviceScaleFactor: 1, mobile: false};
// Without this a Spinner repaints the canvas on every frame, and on a software
// adapter each read of the paint waits behind those frames.
const still = {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]};

// Differences that remain, each with its cause and what differs. A key is
// `component/example/control/pane`, or with a trailing `/theme`. Any other
// difference of a listed control fails the run, and so does a listed one that
// no longer shows up.
const listed = new Map([
  ...[
    'attachment/image/Remove desk-reference.jpg/canvas/dark',
    'attachment/image/Remove workspace.png/canvas/dark',
  ].map(key => [key, ['over a bright picture the canvas pixels are not the CSS composite of the hover fill',
    ['over fill']]]),
  ...[
    'code-block/destructive/Copy/canvas/dark',
  ].map(key => [key, ['the canvas tints the destructive block more strongly than the reference at rest',
    ['hover ink', 'rest bg']]]),
  ...[
    'code-block/floating-actions/Copy/canvas/light',
  ].map(key => [key, ['the reference floats the actions over the code and fades them in; Mik/ui keeps them in a header row, always shown',
    ['over bg', 'rest ink not found for colour']]]),
  ...[
    'code-block/floating-actions/Copy/canvas/dark',
  ].map(key => [key, ['the reference floats the actions over the code and fades them in; Mik/ui keeps them in a header row, always shown',
    ['rest ink not found for colour']]]),
  ...[
    'code-block/floating-actions/Copy/dom/light',
  ].map(key => [key, ['the reference floats the actions over the code and fades them in; Mik/ui keeps them in a header row, always shown',
    ['over bg', 'rest color', 'rest opacity']]]),
  ...[
    'code-block/floating-actions/Copy/dom/dark',
  ].map(key => [key, ['the reference floats the actions over the code and fades them in; Mik/ui keeps them in a header row, always shown',
    ['rest color', 'rest opacity']]]),
  ...[
    'code-block/markdown/Replay/canvas', 'code-block/streaming/Replay/canvas',
  ].map(key => [key, ["the reference puts this button outside the block, with its own ink; Mik/ui's is a header action on the muted header",
    ['hover ink', 'over bg', 'rest bg']]]),
  ...[
    'code-block/markdown/Replay/dom', 'code-block/streaming/Replay/dom',
  ].map(key => [key, ["the reference puts this button outside the block, with its own ink; Mik/ui's is a header action on the muted header",
    ['over bg', 'rest bg', 'rest color']]]),
  ...[
    'code-block/rtl/Copy/canvas/light',
  ].map(key => [key, ["the block's header here is not the reference's surface at rest",
    ['hover ink', 'rest bg']]]),
  ...[
    'code-block/rtl/Copy/canvas/dark',
  ].map(key => [key, ["the block's header here is not the reference's surface at rest",
    ['hover ink', 'over bg', 'rest bg']]]),
  ...[
    'code-block/rtl/Copy/dom/light',
  ].map(key => [key, ["the block's header here is not the reference's surface at rest",
    ['rest bg']]]),
  ...[
    'code-block/rtl/Copy/dom/dark',
  ].map(key => [key, ["the block's header here is not the reference's surface at rest",
    ['over bg', 'rest bg']]]),
  ...[
    'code-block/tabs/.env.local/canvas', 'code-block/tabs/chat.tsx/canvas',
  ].map(key => [key, ["the tab triggers are foreground at rest in the DOM, where the reference's are muted, and one node on the canvas",
    ['control not found']]]),
  ...[
    'code-block/tabs/.env.local/dom', 'code-block/tabs/chat.tsx/dom',
  ].map(key => [key, ["the tab triggers are foreground at rest in the DOM, where the reference's are muted, and one node on the canvas",
    ['rest color']]]),
  ...[
    'combobox/auto-highlight//canvas/dark', 'combobox/auto-highlight//dom/dark',
    'combobox/basic//canvas/dark', 'combobox/basic//dom/dark', 'combobox/custom//canvas/dark',
    'combobox/custom//dom/dark', 'combobox/demo//canvas/dark', 'combobox/demo//dom/dark',
    'combobox/groups//canvas/dark', 'combobox/groups//dom/dark', 'combobox/input-group//canvas/dark',
    'combobox/input-group//dom/dark', 'combobox/invalid//canvas/dark', 'combobox/invalid//dom/dark',
  ].map(key => [key, ['the field has no dark `input` 30% fill at rest, in both panes, so the same hover fill lands on the page',
    ['over bg', 'rest bg']]]),
  ...[
    'combobox/popup/Select country/canvas/dark', 'combobox/popup/Select country/dom/dark',
  ].map(key => [key, ['the field has no dark `input` 30% fill at rest, in both panes, so the same hover fill lands on the page',
    ['rest bg']]]),
  ...[
    'combobox/clear/#1/canvas', 'combobox/clear/#1/dom',
  ].map(key => [key, ['the reference has a clear button beside the trigger; Mik/ui has one button that does both',
    ['control not found']]]),
  // The canvas blends in linear light and the expected colour is mixed in
  // sRGB; the two agree only where the glyph covers a pixel fully, which this
  // clear button's cross, placed after an Arabic chip, does nowhere.
  ['combobox/rtl//canvas/light', ['the cross has no fully covered pixel to sample', ['hover ink']]],
  ...[
    'empty/demo/Learn More/canvas', 'empty/rtl/تعرف على المزيد/canvas',
  ].map(key => [key, ["the reference's link is muted at rest and on hover; this one takes the primary colour",
    ['hover ink']]]),
  ...[
    'empty/demo/Learn More/dom', 'empty/rtl/تعرف على المزيد/dom',
  ].map(key => [key, ["the reference's link is muted at rest and on hover; this one takes the primary colour",
    ['over color', 'rest color']]]),
  ...[
    'field/demo/select/canvas/dark',
    'field/demo/select#1/canvas/dark', 'field/rtl/select#1/canvas/dark', 'field/rtl/select#2/canvas/dark',
    'field/select/select/canvas/dark',
  ].map(key => [key, ["the reference's select shows its value in muted ink; this one uses the foreground",
    ['hover ink']]]),
  ...[
    'field/demo/select#1/dom/dark', 'field/demo/select/dom/dark', 'field/rtl/select#1/dom/dark',
    'field/rtl/select#2/dom/dark', 'field/select/select/dom/dark',
  ].map(key => [key, ["the reference's select shows its value in muted ink; this one uses the foreground",
    ['over color', 'rest color']]]),
  ...[
    'field/slider/200/dom/dark', 'field/slider/800/dom/dark',
  ].map(key => [key, ["the reference's thumb is white in dark; this one takes the page colour at rest",
    ['over bg', 'rest bg']]]),
  ...[
    'message-scroller/anchoring/Anchor assistant messages/canvas/dark',
    'message-scroller/anchoring/Anchor assistant messages/dom/dark',
  ].map(key => [key, ["in dark the card under these toggles is the page colour",
    ['rest bg']]]),
  ...[
    'message-scroller/demo/Add files/canvas/dark', 'message-scroller/demo/Add files/dom/dark',
    'message-scroller/demo/Reset conversation/canvas/dark',
    'message-scroller/demo/Reset conversation/dom/dark',
    'message-scroller/previous-context/Add files/canvas/dark',
    'message-scroller/previous-context/Add files/dom/dark',
    'message-scroller/previous-context/Reset context example/canvas/dark',
    'message-scroller/previous-context/Reset context example/dom/dark',
    'message-scroller/streaming/Add files/canvas/dark', 'message-scroller/streaming/Add files/dom/dark',
  ].map(key => [key, ["this page's reference uses its second button style: in dark an outline button is transparent, then 30% `input`, on a lighter card; Mik/ui's has the general 30%, then 50%, at rest and on hover",
    ['over bg']]]),
  ...[
    'message-scroller/demo/Send/canvas/dark', 'message-scroller/previous-context/Send/canvas/dark',
    'message-scroller/streaming/Send/canvas/dark',
  ].map(key => [key, ["the canvas's primary hover fill over dark is just past the tolerance",
    ['over bg']]]),
  ...[
    'message-scroller/previous-context/64/canvas/light',
  ].map(key => [key, ["this slider's ring is not the reference's",
    ['ring']]]),
  ...[
    'message-scroller/previous-context/64/dom',
  ].map(key => [key, ["this slider's ring is not the reference's",
    ['over ring']]]),
  ...[
    'message-scroller/previous-context/Scroll to end/canvas',
  ].map(key => [key, ['another control lies over this one in the DOM pane, and the canvas draws none',
    ['control not found']]]),
  ...[
    'message-scroller/previous-context/Scroll to end/dom',
  ].map(key => [key, ['another control lies over this one in the DOM pane, and the canvas draws none',
    ['the control is covered']]]),
  ...[
    'message-scroller/scrollable/Scroll to end/canvas/light',
    'message-scroller/scrollable/Scroll to end/dom/dark',
  ].map(key => [key, ["Mik/ui gives this button the secondary fill; the reference's is white, then muted",
    ['over bg', 'rest bg']]]),
  ...[
    'message-scroller/scrollable/Scroll to end/canvas/dark',
  ].map(key => [key, ["Mik/ui gives this button the secondary fill; the reference's is white, then muted",
    ['hover ink', 'over bg', 'rest bg']]]),
  ...[
    'message-scroller/scrollable/Scroll to end/dom/light',
  ].map(key => [key, ["Mik/ui gives this button the secondary fill; the reference's is white, then muted",
    ['over bg', 'over color', 'rest bg', 'rest color']]]),
]);

// Listed differences so close to the tolerance that only some adapters show
// them: 18 levels on a software one, up to 16 on a hardware one.
const borderline = new Set(['field/demo/select/canvas/dark']);

async function until(read, label, timeout = 60000) {
  const deadline = Date.now() + timeout;
  do {
    const value = await read();
    if (value) return value;
    await delay(40);
  } while (Date.now() < deadline);
  assert.fail(`timed out: ${typeof label === 'function' ? label() : label}`);
}

// Runs in the DOM panes. Finds controls by example and name, and reads the
// computed values a hover can change.
function install(rowSelector, rowName) {
  const canvas = Object.assign(document.createElement('canvas'), {width: 1, height: 1})
    .getContext('2d', {willReadFrequently: true});
  const paint = (colour, under) => {
    canvas.clearRect(0, 0, 1, 1);
    for (const fill of [under, colour]) {
      canvas.fillStyle = fill;
      canvas.fillRect(0, 0, 1, 1);
    }
    return canvas.getImageData(0, 0, 1, 1).data;
  };
  const rgba = colour => {
    const white = paint(colour, '#fff'), black = paint(colour, '#000');
    const alpha = 1 - (white[0] - black[0]) / 255;
    return [0, 1, 2].map(c => alpha ? black[c] / alpha : 0).concat(alpha);
  };
  const over = ([r, g, b, a], under) => [r, g, b].map((v, c) => v * a + under[c] * (1 - a));
  // The panes' page around the example, not the reference's own frame.
  const backdrop = element => {
    const chain = [];
    for (let e = element.parentElement; e && !e.matches(rowSelector); e = e.parentElement) chain.push(rgba(getComputedStyle(e).backgroundColor));
    let colour = rgba(getComputedStyle(document.body).backgroundColor).slice(0, 3);
    for (const layer of chain.reverse()) colour = over(layer, colour);
    return colour;
  };
  const opacity = element => {
    let value = 1;
    for (let e = element; e; e = e.parentElement) value *= Number(getComputedStyle(e).opacity);
    return value;
  };
  const values = element => {
    const style = getComputedStyle(element);
    const under = backdrop(element);
    const alpha = opacity(element);
    const faded = colour => [...colour.slice(0, 3), colour[3] * alpha];
    const bg = over(faded(rgba(style.backgroundColor)), under);
    const ink = element.querySelector('svg') && !element.textContent.trim()
      ? getComputedStyle(element.querySelector('svg')).color : style.color;
    const underlined = style.textDecorationLine.includes('underline');
    const ring = style.boxShadow.split(/,(?![^(]*\))/).map(part => {
      const colour = /(?:rgba?|oklab|oklch|color)\([^)]*\)/.exec(part)?.[0];
      const lengths = part.replace(colour, '').match(/-?[\d.]+px/g)?.map(parseFloat);
      return colour && !part.includes('inset') && lengths?.[3] >= 2 && !lengths[0] && !lengths[1] && !lengths[2]
        ? {colour: rgba(colour), width: lengths[3]} : null;
    }).find(found => found && found.colour[3] > 0);
    const box = element.getBoundingClientRect();
    return {
      // An overlay with nothing to draw, and a button on top of a picture.
      empty: !element.textContent.trim() && !element.firstElementChild,
      thumb: element.matches('[data-slot=slider-thumb], [role=slider]'),
      onImage: [...(element.closest('[data-slot=attachment]')?.querySelectorAll('img') ?? [])].some(image => {
        const r = image.getBoundingClientRect();
        return box.left < r.right && box.right > r.left && box.top < r.bottom && box.bottom > r.top;
      }),
      bg, fill: faded(rgba(style.backgroundColor)), color: over(faded(rgba(ink)), bg), opacity: alpha,
      deco: underlined ? `${style.textDecorationThickness} ${style.textUnderlineOffset}` : 'none',
      ring: ring ? {width: ring.width, color: over(ring.colour, under)} : null,
    };
  };
  // A thumb is named by its value. A Combobox's own trigger and clear button
  // have no name in the reference, and a trace's chevron is text on one side.
  const name = element => element.matches('[data-slot=slider-thumb], [role=slider]')
    ? element.getAttribute('aria-valuenow') ?? element.querySelector('[aria-valuenow]')?.getAttribute('aria-valuenow') ?? ''
    : element.matches('.combobox-toggle') && !element.closest('[data-combobox-button]') ? ''
    // Chip removal and a clear button are unnamed in the reference.
    : element.matches('.combobox-chip > button, [data-slot=combobox-chip-remove], [data-slot=combobox-clear], [data-slot=input-group-button][data-variant=ghost]:has(svg):not([aria-label])') ? ''
    // A select is named by its label on the canvas, not by its value.
    : element.matches('select, [data-slot=select-trigger], .mikui-select-trigger') ? 'select'
    : (element.getAttribute('aria-label') || element.textContent || '').replace(/\s+/g, ' ').trim().replace(/^v /, '');
  const selector = 'button, select, a[href], [role=button], [data-slot=slider-thumb], [role=slider], [role=tab]';
  const controls = () => {
    const seen = new Map();
    return [...document.querySelectorAll(rowSelector)].flatMap(row => {
      const example = row.getAttribute(rowName) ?? /sample-id-(\S+)/.exec(row.className)?.[1];
      return [...row.querySelectorAll(selector)].map(element => {
        const base = `${example}/${name(element)}`;
        const index = seen.get(base) ?? 0;
        seen.set(base, index + 1);
        return {key: `${base}#${index}`, element,
          disabled: element.matches(':disabled, [aria-disabled=true], [data-disabled]')};
      });
    });
  };
  const find = key => controls().find(control => control.key === key)?.element;
  window.hover = {
    keys: () => controls().filter(c => !c.disabled && c.element.getClientRects().length
      && getComputedStyle(c.element).visibility !== 'hidden' && c.element.getBoundingClientRect().width > 1)
      .map(c => c.key),
    disabled: () => controls().filter(c => c.disabled && c.element.getClientRects().length).map(c => c.key),
    // Where to put the pointer: a point of the control that hit testing
    // gives back to it.
    point(key) {
      const element = find(key);
      if (!element) return null;
      element.scrollIntoView({block: 'center', inline: 'nearest'});
      const r = element.getBoundingClientRect();
      for (const [fx, fy] of [[.5, .5], [.5, .15], [.15, .5], [.85, .5], [.5, .85]]) {
        const x = r.x + r.width * fx, y = r.y + r.height * fy;
        const hit = document.elementFromPoint(x, y);
        if (hit && (element === hit || element.contains(hit))) return {x, y};
      }
      return {x: r.x + r.width / 2, y: r.y + r.height / 2, covered: true};
    },
    read(key) {
      const element = find(key);
      const card = element.closest('[data-slot=attachment]');
      return {...values(element), card: card ? values(card).bg : null};
    },
    settled: () => document.getAnimations().every(a => !(a instanceof CSSTransition) || a.playState !== 'running'),
  };
  return true;
}

// Runs in the canvas page before the attachment exists.
function trackPaint() {
  const create = GPUDevice.prototype.createTexture;
  let target;
  GPUDevice.prototype.createTexture = function (descriptor) {
    if (descriptor.label !== 'mikui-web readable sRGB attachment') return create.call(this, descriptor);
    const texture = create.call(this, {...descriptor, usage: descriptor.usage | GPUTextureUsage.COPY_SRC});
    target = {device: this, texture};
    return texture;
  };
  window.readPaint = async (x, y, width, height) => {
    if (!target) return null;
    const {device, texture} = target;
    x = Math.max(0, Math.min(x, texture.width - width));
    y = Math.max(0, Math.min(y, texture.height - height));
    const bytesPerRow = Math.ceil(width * 4 / 256) * 256;
    const buffer = device.createBuffer({size: bytesPerRow * height, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ});
    const encoder = device.createCommandEncoder();
    encoder.copyTextureToBuffer({texture, origin: {x, y}}, {buffer, bytesPerRow}, [width, height]);
    device.queue.submit([encoder.finish()]);
    await buffer.mapAsync(GPUMapMode.READ);
    const mapped = new Uint8Array(buffer.getMappedRange());
    const swap = texture.format.startsWith('bgra');
    const pixels = [];
    for (let row = 0; row < height; row++) {
      for (let column = 0; column < width; column++) {
        const i = row * bytesPerRow + column * 4;
        pixels.push(swap ? [mapped[i + 2], mapped[i + 1], mapped[i]] : [mapped[i], mapped[i + 1], mapped[i + 2]]);
      }
    }
    buffer.destroy();
    return {x, y, width, height, pixels};
  };
}

// Canvas controls of one page, keyed like the DOM panes'.
const canvasControls = `import('./pkg-canvas/shadcn_parity.js').then(m => {
  const seen = new Map();
  const parts = JSON.parse(m.debug_example_controls());
  // A Combobox draws its own buttons.
  for (const combobox of JSON.parse(m.debug_comboboxes())) {
    for (const action of combobox.actions) {
      const owner = parts.find(p => p.kind === 'combobox' && Math.abs(p.x - combobox.bounds.x) < 1
        && Math.abs(p.y - combobox.bounds.y) < 1);
      if (owner) parts.push({...action.bounds, kind: 'action', example: owner.example, label: action.label});
    }
  }
  parts.sort((a, b) => a.y - b.y || a.x - b.x);
  return parts.filter(part => part.example && part.width > 0
    && !['icon', 'image', 'scroll-area', 'input'].includes(part.kind)
    && (['button', 'select', 'action'].includes(part.kind) || part.href || part.kind.endsWith('trigger')
      || part.slot === 'slider-thumb' || part.role === 'slider' || part.role === 'tab'))
    .map(part => {
      const name = part.slot === 'slider-thumb' ? part.value : part.kind === 'select' ? 'select'
        : part.label ?? part.value ?? part.text ?? '';
      const base = part.example + '/' + String(name).replace(/\\s+/g, ' ').trim().replace(/^v /, '');
      const index = seen.get(base) ?? 0;
      seen.set(base, index + 1);
      return {...part, key: base + '#' + index};
    });
})`;

const distance = (a, b) => Math.max(...a.map((v, c) => Math.abs(v - b[c])));
const round = colour => colour.map(Math.round).join(',');
const mode = pixels => {
  const counts = new Map();
  for (const p of pixels) counts.set(p.join(), (counts.get(p.join()) ?? 0) + 1);
  return [...counts].sort((a, b) => b[1] - a[1])[0][0].split(',').map(Number);
};
const changed = (rest, hover) => {
  const out = [];
  if (distance(rest.bg, hover.bg) > 2) out.push('bg');
  if (distance(rest.color, hover.color) > 2) out.push('color');
  if (rest.deco !== hover.deco) out.push('deco');
  if (Math.abs(rest.opacity - hover.opacity) > .02) out.push('opacity');
  if (!!rest.ring !== !!hover.ring) out.push('ring');
  if (rest.card && distance(rest.card, hover.card) > 2) out.push('card');
  return out;
};

async function move(cdp, point) {
  await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: point.x, y: point.y});
}
const away = {x: 1, y: 1};

async function domPage(path, component, theme, rowSelector, rowName, work) {
  const url = `http://127.0.0.1:${port}/${path}?component=${component}&theme=${theme}`;
  return withPage(url, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    await cdp.send('Emulation.setDeviceMetricsOverride', viewport);
    await cdp.send('Emulation.setEmulatedMedia', still);
    await until(() => read(`!!document.querySelector('${rowSelector}')`), `${path} ${component} rows`);
    await read(`(${install})(${JSON.stringify(rowSelector)}, ${JSON.stringify(rowName)})`);
    const frames = () => read('new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))');
    const settle = async label => {
      await frames();
      await until(() => read('window.hover.settled()'), `${label} transitions`);
    };
    await settle(component);
    // Lists that are still filling must not shift the keys.
    let previous;
    await until(async () => {
      const now = JSON.stringify(await read('window.hover.keys()'));
      if (now === previous) return true;
      previous = now;
      await delay(100);
    }, `${path} ${component} controls`);
    // The values at rest, on hover and after the pointer left.
    const hover = async key => {
      const name = JSON.stringify(key);
      await move(cdp, away);
      const point = await read(`window.hover.point(${name})`);
      if (!point) return null;
      await settle(key);
      const rest = await read(`window.hover.read(${name})`);
      await move(cdp, point);
      await settle(key);
      const over = await read(`window.hover.read(${name})`);
      return {rest, over, point, leave: async () => {
        await move(cdp, away);
        await settle(key);
        return read(`window.hover.read(${name})`);
      }};
    };
    return work({read, hover});
  });
}

async function canvasPage(component, theme, rows, work) {
  const url = `http://127.0.0.1:${port}/webgpu.html?component=${component}&theme=${theme}&canvasRenderMode=readable&rows=${rows.join(',')}`;
  return withPage(url, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    await read(`(${trackPaint})()`);
    // A new width allocates a new attachment, which the hook then sees.
    await cdp.send('Emulation.setDeviceMetricsOverride', viewport);
    await cdp.send('Emulation.setEmulatedMedia', still);
    let previous;
    await until(async () => {
      const now = await read(`${canvasControls}.then(list => JSON.stringify(list.map(p => [p.key, p.y])))`)
        .catch(() => null);
      if (now && now !== '[]' && now === previous) return true;
      previous = now;
      await delay(150);
    }, `${component} canvas controls`);
    const height = await read('document.querySelector("canvas").height');
    assert.ok(height <= MAX_PANE_HEIGHT, `${component}: a canvas of ${height} px is cut off on some adapters`);
    const frames = () => read('new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))');
    const controls = () => read(canvasControls);
    const stable = async (box, label) => {
      let last, reads = 0, moving = 'nothing was painted';
      const started = Date.now();
      return until(async () => {
        await frames();
        const now = await read(`readPaint(${box.join(',')})`);
        reads++;
        if (now && last) {
          const differ = now.pixels.flatMap((p, i) => distance(p, last.pixels[i]) ? [i] : []);
          if (!differ.length) return now;
          moving = `${differ.length} pixels still change, first at ${differ[0] % now.width},${Math.floor(differ[0] / now.width)}`;
        }
        last = now;
      }, () => `${label} canvas paint settled: ${reads} reads in ${Date.now() - started} ms, ${moving}`);
    };
    const hover = async key => {
      await move(cdp, away);
      let part = (await controls()).find(p => p.key === key);
      if (!part) return null;
      let top = await read('document.querySelector("canvas").getBoundingClientRect().y');
      // The Attachment group's row scrolls sideways within the 384 px column,
      // which starts at 448 px; wheel a control beyond it into view.
      if (component === 'attachment' && part.example === 'group' && part.x + part.width > 816) {
        const view = await read('document.querySelector("canvas").getBoundingClientRect().toJSON()');
        await cdp.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: view.x + 640,
          y: view.y + part.y + part.height / 2, deltaX: part.x + part.width - 800, deltaY: 0});
        await frames();
        await frames();
        part = (await controls()).find(p => p.key === key);
      }
      const target = part.y + part.height / 2 + top;
      if (target < 40 || target > viewport.height - 40) {
        await read(`scrollBy(0, ${Math.round(target - viewport.height / 2)})`);
        await frames();
        await frames();
        part = (await controls()).find(p => p.key === key);
        top = await read('document.querySelector("canvas").getBoundingClientRect().y');
      }
      const left = await read('document.querySelector("canvas").getBoundingClientRect().x');
      // The control with a margin for a ring around it.
      const box = [Math.max(0, Math.floor(part.x) - 6), Math.max(0, Math.floor(part.y) - 6),
        Math.min(Math.ceil(part.width) + 12, viewport.width), Math.ceil(part.height) + 12];
      const rest = await stable(box, key);
      // Attachment cards: the card's own pixel, inside its border. The canvas
      // lists no card, but its trigger covers it.
      const holder = component === 'attachment' && (await controls()).find(c => /^(Open|Preview) /.test(c.label ?? '')
        && part.x >= c.x - 1 && part.y >= c.y - 1
        && part.x + part.width <= c.x + c.width + 1 && part.y + part.height <= c.y + c.height + 1);
      const card = holder && [Math.floor(holder.x + 3), Math.floor(holder.y + holder.height / 2), 2, 2];
      const cardRest = card && mode((await stable(card, key)).pixels);
      const point = {x: left + part.x + part.width * (part.pointer ?? .5), y: top + part.y + part.height / 2};
      await move(cdp, point);
      const over = await stable(box, key);
      const cardOver = card && mode((await stable(card, key)).pixels);
      return {part, rest, over, cardRest, cardOver, leave: async () => {
        await move(cdp, away);
        return stable(box, key);
      }};
    };
    return work({controls, hover});
  });
}

// The canvas's pixels against the reference's values.
function compareCanvas(ref, got) {
  const {part, rest, over} = got;
  const failures = [];
  const inside = (image, margin) => {
    const x0 = Math.floor(part.x) - image.x + margin, y0 = Math.floor(part.y) - image.y + margin;
    const x1 = Math.floor(part.x + part.width) - image.x - margin, y1 = Math.floor(part.y + part.height) - image.y - margin;
    const out = [];
    for (let y = Math.max(0, y0); y < Math.min(image.height, y1); y++) {
      for (let x = Math.max(0, x0); x < Math.min(image.width, x1); x++) out.push([x, y]);
    }
    return out;
  };
  const at = (image, [x, y]) => image.pixels[y * image.width + x];
  const what = changed(ref.rest, ref.over);
  const points = inside(rest, Math.min(2, Math.floor(part.height / 6)));
  if (!points.length) return [`no pixels at ${JSON.stringify([part.x, part.y, part.width, part.height])}`];
  const bg = {rest: mode(points.map(p => at(rest, p))), over: mode(points.map(p => at(over, p)))};
  // A thumb is mostly its own fill, which only the ring surrounds. Over a
  // picture, computed styles do not tell what shows through at rest, so the
  // hover fill is laid over each pixel painted at rest instead.
  if (ref.rest.onImage) {
    const [r, g, b, a] = ref.over.fill;
    const matching = points.filter(p => distance(at(over, p),
      at(rest, p).map((v, c) => [r, g, b][c] * a + v * (1 - a))) <= 12).length;
    if (!ref.rest.fill[3] && matching < points.length * .7) {
      failures.push(`over fill ${bg.over} over a picture at ${matching} of ${points.length} pixels`);
    }
  } else if (!what.includes('ring')) {
    for (const state of ['rest', 'over']) {
      if (distance(bg[state], ref[state].bg) > 3) failures.push(`${state} bg ${bg[state]} expected ${round(ref[state].bg)}`);
    }
  }
  if (!ref.rest.thumb && !ref.rest.empty && !ref.rest.onImage) {
    // The ink pixel with the strongest coverage at rest, and what the
    // reference's hover colours make of the same coverage.
    const span = ref.rest.color.map((v, c) => v - ref.rest.bg[c]);
    const length = span.reduce((sum, v) => sum + v * v, 0);
    let best;
    for (const p of points) {
      const delta = at(rest, p).map((v, c) => v - bg.rest[c]);
      const coverage = delta.reduce((sum, v, c) => sum + v * span[c], 0) / length;
      const residual = distance(delta, span.map(v => v * coverage));
      if (coverage <= 1.15 && residual <= 14 && (!best || coverage > best.coverage)) best = {p, coverage};
    }
    if (!best || best.coverage < .45) {
      failures.push(`rest ink not found for colour ${round(ref.rest.color)}`);
    } else {
      const a = Math.min(best.coverage, 1);
      const expected = ref.over.color.map((v, c) => ref.over.bg[c] + a * (v - ref.over.bg[c]));
      const painted = at(over, best.p);
      if (distance(painted, expected) > 16) {
        failures.push(`hover ink ${painted} expected ${round(expected)} at coverage ${a.toFixed(2)}`);
      }
    }
  }
  // Rows that gained a long line of ink.
  const lines = () => {
    let found = 0;
    for (let y = 0; y < over.height; y++) {
      let run = 0, longest = 0;
      for (let x = 0; x < over.width; x++) {
        const p = [x, y];
        run = distance(at(over, p), at(rest, p)) > 24 && distance(at(over, p), bg.over) > 24 ? run + 1 : 0;
        longest = Math.max(longest, run);
      }
      if (longest >= Math.min(24, part.width / 2)) found++;
    }
    return found;
  };
  if (what.includes('deco') && !lines()) failures.push('no underline on hover');
  if (what.includes('ring')) {
    const x = Math.round(part.x + part.width / 2) - over.x, y = Math.floor(part.y) - over.y - 2;
    const painted = at(over, [x, y]);
    if (!ref.over.ring || distance(painted, ref.over.ring.color) > 14) {
      failures.push(`ring ${painted} expected ${ref.over.ring && round(ref.over.ring.color)}`);
    }
  }
  // A card without a trigger never changes, and the canvas lists no card.
  if (ref.rest.card && (got.cardRest || what.includes('card'))) {
    for (const [state, painted] of [['rest', got.cardRest], ['over', got.cardOver]]) {
      if (!painted || distance(painted, ref[state].card) > 3) {
        failures.push(`${state} card ${painted} expected ${round(ref[state].card)}`);
      }
    }
  }
  return failures;
}

function compareDom(ref, got) {
  const failures = [];
  for (const state of ['rest', 'over']) {
    const a = ref[state], b = got[state];
    for (const key of a.empty ? ['bg', 'card'] : ['bg', 'color', 'card']) {
      if (a[key] && (!b[key] || distance(a[key], b[key]) > 3)) {
        // A thumb has no text to colour.
        if (key === 'color' && ref.rest.thumb) continue;
        failures.push(`${state} ${key} ${b[key] && round(b[key])} expected ${round(a[key])}`);
      }
    }
    if (a.empty) continue;
    if (a.deco !== b.deco) failures.push(`${state} underline ${b.deco} expected ${a.deco}`);
    if (Math.abs(a.opacity - b.opacity) > .02) failures.push(`${state} opacity ${b.opacity} expected ${a.opacity}`);
    if (!!a.ring !== !!b.ring || a.ring && (a.ring.width !== b.ring.width || distance(a.ring.color, b.ring.color) > 3)) {
      failures.push(`${state} ring ${b.ring && b.ring.width} expected ${a.ring && a.ring.width}`);
    }
  }
  return failures;
}

const sameImage = (a, b) => a.pixels.every((p, i) => distance(p, b.pixels[i]) <= 2);
const unexpected = [], used = new Set();
const counts = {};
function report(component, theme, key, pane, failures) {
  const control = key.replace(/#0$/, '');
  const id = [`${component}/${control}/${pane}/${theme}`, `${component}/${control}/${pane}`]
    .find(candidate => listed.has(candidate));
  // Only the listed aspects of a listed control may differ.
  const aspects = new Set(listed.get(id)?.[1]);
  const fresh = failures.filter(failure => {
    const aspect = failure.replace(/ (-?\d|\[|undefined|null).*$/, '');
    if (!aspects.has(aspect)) return true;
    used.add(`${id}: ${aspect}`);
    return false;
  });
  if (fresh.length) unexpected.push(`${component}/${control}/${pane}/${theme}: ${fresh.join('; ')}`);
}

const started = Date.now();
try {
  const jobs = components.filter(c => !only || only.includes(c))
    .flatMap(component => themes.map(theme => ({component, theme})));
  const run = async ({component, theme}) => {
      // The reference decides which controls must change, and how.
      const reference = await domPage('viewer-reference/index.html', component, theme, '[data-example]',
        'data-example', async ({read, hover}) => {
          const found = [];
          for (const key of await read('window.hover.keys()')) {
            const result = await hover(key);
            if (result && !result.point.covered && changed(result.rest, result.over).length) {
              found.push({key, rest: result.rest, over: result.over});
            }
          }
          return {found, disabled: await read('window.hover.disabled()')};
        });
      assert.ok(reference.found.length, `${component} ${theme}: no control of the reference reacts to the pointer`);
      const lap = pane => process.env.HOVER_VERBOSE
        && console.log(`  ${component} ${theme} ${pane} at ${((Date.now() - started) / 1000).toFixed(0)} s`);
      lap(`reference (${reference.found.length} react)`);
      const count = counts[`${component} ${theme}`] = {reference: reference.found.length, dom: 0, canvas: 0};
      await domPage('mikui.html', component, theme, '[class*=sample-id-]', 'data-example', async ({read, hover}) => {
        for (const ref of reference.found) {
          const got = await hover(ref.key);
          if (!got) {
            if (process.env.HOVER_VERBOSE) console.log(ref.key, (await read('window.hover.keys()')).filter(k => k.startsWith(ref.key.split('/')[0] + '/')).join(' | '));
            report(component, theme, ref.key, 'dom', ['control not found']); continue;
          }
          count.dom++;
          const failures = got.point.covered ? ['the control is covered'] : compareDom(ref, got);
          const left = await got.leave();
          if (changed(got.rest, left).length) failures.push(`still ${changed(got.rest, left)} after leaving`);
          report(component, theme, ref.key, 'dom', failures);
        }
        if (component === 'accordion') {
          const disabled = await read('window.hover.disabled()');
          assert.ok(disabled.length, 'the DOM pane has a disabled Accordion trigger');
          for (const key of disabled) {
            const got = await hover(key);
            assert.deepEqual(changed(got.rest, got.over), [], `${key}: a disabled trigger has no hover effect`);
          }
        }
      });
      lap('dom');
      // The texture of a taller page is cut off on some adapters.
      const batches = batchRows(loadRows(here, [component])).map(batch => batch.map(row => row.id));
      const unplaced = reference.found.filter(ref => !batches.flat().includes(ref.key.split('/')[0]));
      assert.deepEqual(unplaced.map(ref => ref.key), [], `${component}: examples without a row`);
      for (const batch of batches) {
        await canvasPage(component, theme, batch, async ({controls, hover}) => {
          for (const ref of reference.found.filter(ref => batch.includes(ref.key.split('/')[0]))) {
            const got = await hover(ref.key);
            if (!got) {
              if (process.env.HOVER_VERBOSE) console.log(ref.key, (await controls()).filter(p => p.key.startsWith(ref.key.split('/')[0] + '/')).map(p => p.key).join(' | '));
              report(component, theme, ref.key, 'canvas', ['control not found']); continue;
            }
            count.canvas++;
            const failures = compareCanvas(ref, got);
            if (!sameImage(got.rest, await got.leave())) failures.push('still changed after leaving');
            report(component, theme, ref.key, 'canvas', failures);
          }
          if (component === 'accordion') {
            const disabled = (await controls()).filter(p => p.disabled);
            assert.ok(disabled.length, 'the canvas has a disabled Accordion trigger');
            for (const {key} of disabled) {
              const got = await hover(key);
              assert.ok(sameImage(got.rest, got.over), `${key}: a disabled trigger has no hover effect`);
            }
          }
        });
      }
      console.log(`${component} ${theme}: ${JSON.stringify(count)}`);
  };
  // Each job has its own browsers; a few run side by side.
  await Promise.all(Array.from({length: 4}, async () => {
    for (let job = jobs.shift(); job; job = jobs.shift()) await run(job);
  }));
  unexpected.sort();
  if (process.env.HOVER_VERBOSE) console.log(unexpected.join('\n'));
  // A narrowed run tests the entries it covers; one theme cannot settle an
  // entry for both.
  const covered = key => (!only || only.includes(key.split('/')[0]))
    && (themes.length > 1 || key.endsWith('/' + themes[0]));
  const stale = [...listed].filter(([key]) => covered(key) && !borderline.has(key))
    .flatMap(([key, [, aspects]]) => aspects.map(aspect => `${key}: ${aspect}`))
    .filter(entry => !used.has(entry));
  assert.ok(!unexpected.length && !stale.length, `hover differences:\n${unexpected.join('\n')}\n`
    + `listed differences that no longer differ:\n${stale.join('\n')}`);
  console.log(`PASS hover effects in ${((Date.now() - started) / 1000).toFixed(0)} s`);
} finally {
  closeServer();
}
