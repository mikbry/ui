// An open Dialog has the reference's panel, header, body, footer, close button
// and spacing, on the canvas and in the DOM pane: all six examples at four
// widths. The DOM backdrops of Dialog, Drawer and the Attachment preview have
// the reference's colour and blur.
//
// Every expected value is read from viewer-reference/index.html in this run.
// Geometry is relative to the panel: the reference's right-to-left example puts
// its dialog outside the window, so places in the window are not compared. Run
// `./build.sh` first. An argument such as `448/3` or `448` runs only the
// matching light cases.
import assert from 'node:assert/strict';
import {CANVAS_BACKDROP, trackMessagePaint} from './canvas-paint.mjs';

// Headless Linux can report no pointing device, and then no hover style
// applies. Set before measure-input-text.mjs, which reads the variable, loads.
process.env.CHROME_EXTRA_ARGS ??= '';
if (!process.env.CHROME_EXTRA_ARGS.includes('--blink-settings')) {
  process.env.CHROME_EXTRA_ARGS += ' --blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2';
}
const {closeServer, evaluate, port, withPage} = await import('./measure-input-text.mjs');
const {DRAWN, ON_CANVAS, escape, ledger, mouse, pixels, until, useAmiri} = await import('./modal-parity.mjs');

const pages = {reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html'};
const all = [0, 1, 2, 3, 4, 5];
const light = {320: all, 448: all, 640: all, 800: all};
const dark = {448: [0, 3], 800: [0]};
// The cases whose pixels and close button are compared, in both themes.
const painted = ['448/0', '800/0'];
// A scrolling body has no frame of its own: its edges are read too.
const framed = ['448/3'];
const only = process.argv.slice(2);
const wanted = key => !only.length || only.some(arg => key === arg || key.startsWith(arg + '/'));

// What still differs by more than 1 px, with its cause. An entry that no
// longer differs fails the run.
const widths = [320, 448, 640, 800];
const listed = (host, keys, cause, fields) => keys.flatMap(key => fields.map(field => ({host, key, field, cause})));
const at = (...indices) => widths.flatMap(width => indices.map(index => `${width}/${index}`));
// Dialog's own spacing around the body is compared as gaps, which hold.
const inputs = 'the label and the input have their own heights here (input fields are not part of Dialog), '
  + 'so the body, and what follows it, differ by that much';
const spaces = 'a browser takes the spaces and punctuation of an Arabic line from the Latin font; '
  + 'the canvas shapes them with the Arabic one';
const inset = "the reference's buttons clip their fill inside a transparent 1 px border; the canvas fills "
  + 'the whole button';
const ring = "the canvas mixes a button's half-transparent focus ring in linear light, a browser on sRGB values";
const moved = (host, key, fields) => listed(host, [key], inputs, fields);
const differences = [
  // Demo and the right-to-left example have two footer buttons, Share one.
  ...at(0, 5).flatMap(key => moved('gpu', key, ['button 1.y'])),
  ...at(0, 1, 5).flatMap(key => moved('gpu', key, ['panel.height', 'body.height', 'footer.y', 'button 0.y'])),
  ...at(1).flatMap(key => moved('dom', key, ['panel.height', 'body.height', 'footer.y', 'button 0.y'])),
  ...listed('gpu', at(5), spaces, ['lines.0.left', 'titleLines.0.left']),
  ...listed('gpu', ['320/5'], spaces, ['lines.1.left']),
  ...['light', 'dark'].flatMap(theme => [
    ...listed(`gpu ${theme}`, painted, inset, ['close hover border']),
    ...listed(`gpu ${theme}`, painted, ring, ['close focus ring', 'close focus corner at 1',
      'close focus far corner at 1']),
  ]),
];

// The open panel of a DOM page, in window coordinates, its parts relative to it.
const DOM_STATE = host => `(() => {
  const visible = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden';
  const panel = [...document.querySelectorAll('${host === 'dom' ? 'dialog[open].mikui-retained-dialog' : '[data-slot=dialog-content]'}')].find(visible);
  if (!panel || panel.getAnimations({subtree: true}).some(a => a.playState === 'running')) return null;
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
  const title = find('h2'), description = find(':scope > p, [data-slot=dialog-description]');
  const body = ${host === 'dom'
    ? "find('.dialog-body:not(:empty), .dialog-scroll-region')"
    : "[...panel.children].find(e => visible(e) && !['dialog-header', 'dialog-footer', 'dialog-close'].includes(e.dataset.slot))"};
  const footer = find('${host === 'dom' ? '.dialog-footer:not(:empty)' : '[data-slot=dialog-footer]'}');
  const close = find('${host === 'dom' ? '.dialog-corner-close' : ':scope > [data-slot=dialog-close]'}');
  const style = getComputedStyle(panel);
  return {closeRadius: close ? parseFloat(getComputedStyle(close).borderTopLeftRadius) : null,
    window: [origin.x, origin.y, origin.width, origin.height], title: box(title), titleLines: lines(title),
    description: box(description), lines: lines(description), body: box(body), footer: box(footer), close: box(close),
    buttons: footer ? [...footer.querySelectorAll('button')].filter(visible).map(b => [b.textContent.trim(), ...box(b)])
      .sort((a, b) => a[0].localeCompare(b[0])) : [],
    radius: parseFloat(style.borderTopLeftRadius), padding: style.padding, border: parseFloat(style.borderTopWidth),
    // The shadow layers that paint anything, as their lengths.
    shadow: style.boxShadow.split(/,(?![^(]*\\))/).filter(layer => !/rgba\\(0, 0, 0, 0\\)/.test(layer))
      .map(layer => layer.replace(/.*\\)/, '').trim()).join(', '),
    // How much of the foreground the ring mixes in.
    ringAlpha: Math.max(0, ...[...style.boxShadow.matchAll(/(?:\\/ |rgba\\([^)]*, )([\\d.]+)\\) 0px 0px 0px 1px/g)].map(m => Number(m[1])))};
})()`;

// The same from the canvas's own layout and painted lines.
const GPU_STATE = index => `import('./pkg-canvas/shadcn_parity.js').then(m => {
  const dialog = JSON.parse(m.debug_dialogs())[${index}];
  if (!dialog?.open || !dialog.panel) return null;
  const canvas = document.querySelector('canvas').getBoundingClientRect();
  const panel = dialog.panel;
  // An empty body or footer keeps a box without a size.
  const box = r => r && r.width > 0 && r.height > 0 ? [r.x - panel.x, r.y - panel.y, r.width, r.height] : null;
  const lines = found => found && found.map(([text, left, right]) => [text, left - panel.x, right - panel.x]);
  const parts = dialog.parts;
  return {window: [canvas.x + panel.x, canvas.y + panel.y, panel.width, panel.height],
    title: box(parts.title), titleLines: lines(dialog.titleLines), description: box(parts.description),
    lines: lines(dialog.lines), body: box(parts.body), footer: box(parts.footer), close: box(parts.close),
    buttons: dialog.buttons.filter(b => b.label && b.bounds).map(b => [b.label, ...box(b.bounds)])
      .sort((a, b) => a[0].localeCompare(b[0])),
    closeFocused: dialog.closeFocused, radius: dialog.radius, closeRadius: dialog.closeRadius};
})`;

// The point to click on the trigger number `index`, scrolled into the window.
const trigger = (host, index) => host === 'gpu'
  ? `import('./pkg-canvas/shadcn_parity.js').then(m => {
      const dialogs = JSON.parse(m.debug_dialogs());
      if (dialogs.length !== ${all.length} || !dialogs[${index}].trigger) return null;
      const r = dialogs[${index}].trigger, canvas = document.querySelector('canvas');
      scrollBy(0, canvas.getBoundingClientRect().y + r.y + r.height / 2 - innerHeight / 2);
      const bounds = canvas.getBoundingClientRect();
      return ${ON_CANVAS}(canvas, {x: bounds.x + r.x + r.width / 2, y: bounds.y + r.y + r.height / 2});
    })`
  : `(() => {
      const buttons = [...document.querySelectorAll('button[aria-haspopup=dialog]')].filter(b => b.getClientRects().length);
      if (buttons.length !== ${all.length}) return null;
      buttons[${index}].scrollIntoView({block: 'center'});
      const r = buttons[${index}].getBoundingClientRect();
      return {x: r.x + r.width / 2, y: r.y + r.height / 2};
    })()`;

const closed = host => host === 'gpu'
  ? "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_dialogs()).every(d => !d.open))"
  : "![...document.querySelectorAll('[data-slot=dialog-content], dialog[open]')].some(e => e.getClientRects().length)";

const CLOSE_FOCUSED = {
  reference: "document.activeElement?.matches('[data-slot=dialog-content] > [data-slot=dialog-close]')",
  dom: "document.activeElement?.matches('.dialog-corner-close')",
};

// Where the outline and the fills are read, relative to the host's own panel.
function panelProbes({window: [, , width, height], footer}) {
  const middle = Math.round(height / 4);
  const points = {
    'page': [-5, middle], 'ring, left': [-1, middle], 'ring, right': [width, middle],
    'panel edge': [0, middle], 'panel': [8, middle],
    'footer': [6, footer[1] + 8], 'footer border': [6, footer[1] + 0.5], 'footer edge': [0, footer[1] + 20],
  };
  for (const [name, dx, dy] of [['top left', 1, 1], ['top right', -1, 1], ['bottom left', 1, -1], ['bottom right', -1, -1]]) {
    // Well outside and well inside the corner: the radius itself is compared
    // as a number.
    for (const d of [2, 5]) {
      points[`${name} corner at ${d}`] = [dx > 0 ? d : width - d - 0.5, dy > 0 ? d : height - d - 0.5];
    }
  }
  return points;
}

// The close button: its fill, border, ring and corners, then a grid over it.
function closeProbes([x, y, width, height]) {
  const points = {
    'fill': [x + 4, y + height / 2], 'border': [x + 0.25, y + height / 2],
    'ring': [x - 2, y + height / 2], 'outside': [x - 5, y + height / 2],
  };
  for (const d of [1, 4]) {
    points[`corner at ${d}`] = [x + d, y + d];
    points[`far corner at ${d}`] = [x + width - d - 0.5, y + height - d - 0.5];
  }
  return points;
}
const grid = ([x, y]) => Array.from({length: 40 * 40}, (_, i) => [x + 4 + (i % 40) / 2, y + 4 + Math.floor(i / 40) / 2]);

// The extent of the pixels of a grid that differ from the fill around them,
// and the colour of the one that differs most.
function ink(colors, fill) {
  let [left, top, right, bottom] = [Infinity, Infinity, -Infinity, -Infinity];
  colors.forEach((color, i) => {
    if (color.every((v, c) => Math.abs(v - fill[c]) < 60)) return;
    left = Math.min(left, i % 40); right = Math.max(right, i % 40);
    top = Math.min(top, Math.floor(i / 40)); bottom = Math.max(bottom, Math.floor(i / 40));
  });
  const contrast = color => color.reduce((sum, v, c) => sum + Math.abs(v - fill[c]), 0);
  const stroke = colors.reduce((most, color) => contrast(color) > contrast(most) ? color : most, fill);
  return {box: [left / 2 + 4, top / 2 + 4, (right - left + 1) / 2, (bottom - top + 1) / 2], stroke};
}

async function open(host, theme, component, body) {
  const query = `component=${component}&theme=${theme}&canvasRenderMode=readable`;
  return withPage(`http://127.0.0.1:${port}/${pages[host]}?${query}`, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    const drawn = () => host === 'gpu' ? read(DRAWN) : null;
    // A value once two reads of it agree, a frame apart.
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
  });
}

// One page per host and theme, resized between widths.
const collect = (host, theme, cases) => open(host, theme, 'dialog', async ({cdp, read, drawn, settled}) => {
  const found = {};
  for (const [width, indices] of Object.entries(cases)) {
    for (const index of indices) {
      const key = `${width}/${index}`;
      const paint = painted.includes(key);
      // Painted cases run at two device pixels a CSS pixel: the reference's
      // panel is centred by half pixels, which smear its 1 px lines at one.
      const scale = paint || framed.includes(key) ? 2 : 1;
      await cdp.send('Emulation.setDeviceMetricsOverride',
        {width: Number(width), height: 820, deviceScaleFactor: scale, mobile: false});
      const label = `${host} ${theme} ${key}`;
      const point = await settled(() => read(trigger(host, index)), `${label} trigger`);
      await mouse(cdp, point);
      const away = () => cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: 1, y: 1});
      await away();
      const get = () => read(host === 'gpu' ? GPU_STATE(index) : DOM_STATE(host));
      const state = await settled(get, `${label} panel`);
      if (paint) {
        const sample = (points, what) => settled(
          () => pixels(cdp, host, read, state, points, scale), `${label} ${what} pixels`);
        const named = async (probes, what) => {
          const colors = await sample(Object.values(probes), what);
          return Object.fromEntries(Object.keys(probes).map((name, i) => [name, colors[i]]));
        };
        state.pixels = await named(panelProbes(state), 'panel');
        const button = async what => {
          const colors = await named(closeProbes(state.close), `close ${what}`);
          return {colors, icon: ink(await sample(grid(state.close), `icon ${what}`), colors.fill)};
        };
        state.rest = await button('at rest');
        const [left, top] = state.window;
        await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved',
          x: left + state.close[0] + state.close[2] / 2, y: top + state.close[1] + state.close[3] / 2});
        state.hover = await button('hovered');
        await away();
        for (let tabs = 0; ; tabs++) {
          await drawn();
          if (host === 'gpu' ? (await get()).closeFocused : await read(CLOSE_FOCUSED[host])) break;
          assert.ok(tabs < 8, `${label}: Tab does not reach the close button`);
          for (const type of ['keyDown', 'keyUp']) {
            await cdp.send('Input.dispatchKeyEvent', {type, key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9});
          }
        }
        state.focus = await button('focused');
      }
      if (framed.includes(key)) {
        const [, y, width, height] = state.body;
        const points = [[0, y + height / 2], [1, y], [width / 2, y], [width - 1, y + 4]];
        state.edges = await settled(() => pixels(cdp, host, read, state, points, scale), `${label} body edges`);
      }
      found[key] = state;
      await escape(cdp);
      await until(() => read(closed(host)), `${label} closed`);
      await drawn();
    }
  }
  return found;
});

// The colour and blur behind an open modal of a DOM page.
const BACKDROP = host => `(() => {
  const visible = e => e.getClientRects().length > 0;
  const element = ${host === 'dom'
    ? "[...document.querySelectorAll('dialog[open]')].filter(visible).at(-1)"
    : "[...document.querySelectorAll('[data-slot$=-overlay]')].find(visible)"};
  if (!element || element.getAnimations({subtree: true}).some(a => a.playState === 'running')) return null;
  const style = getComputedStyle(element${host === 'dom' ? ", '::backdrop'" : ''});
  // Black in whichever notation, as its alpha.
  const black = /^(?:rgba\\(0, 0, 0, |oklab\\(0 0 0 \\/ )([\\d.]+)\\)$/.exec(style.backgroundColor);
  return {alpha: black ? Number(black[1]) : style.backgroundColor, filter: style.backdropFilter};
})()`;
const backdrops = {
  dialog: "[...document.querySelectorAll('button[aria-haspopup=dialog]')].find(b => b.getClientRects().length)",
  drawer: "[...document.querySelectorAll('button[aria-haspopup=dialog]')].find(b => b.getClientRects().length)",
  attachment: "document.querySelector(':is([data-example=trigger], .sample-id-trigger) button[aria-haspopup=dialog]')",
};

async function backdrop(host, theme, component) {
  return open(host, theme, component, async ({cdp, read, settled}) => {
    const label = `${host} ${theme} ${component}`;
    const point = await settled(() => read(`(() => {
      const button = ${backdrops[component]};
      if (!button) return null;
      button.scrollIntoView({block: 'center'});
      const r = button.getBoundingClientRect();
      // A card's action lies over its middle.
      return {x: r.x + 24, y: r.y + r.height / 2};
    })()`), `${label} trigger`);
    await mouse(cdp, point);
    return settled(() => read(BACKDROP(host)), `${label} backdrop`);
  });
}

const {judge, check, finish} = ledger(differences);
const sides = ['x', 'y', 'width', 'height'];
const bottom = box => box[1] + box[3];

// Distances that hold whatever the height of the body's own controls.
const gaps = s => ({
  'description to body': s.body && s.body[1] - bottom(s.description),
  'body to footer': s.body && s.footer && s.footer[1] - bottom(s.body),
  'footer to buttons': s.footer && Math.min(...s.buttons.map(b => b[2])) - s.footer[1],
  'buttons to panel end': s.footer && s.window[3] - Math.max(...s.buttons.map(b => b[2] + b[4])),
});

function compare(host, key, actual, reference) {
  check(host, key, 'panel.width', actual.window[2], reference.window[2]);
  check(host, key, 'panel.height', actual.window[3], reference.window[3]);
  // A text's box is as wide as its words here or spans the column: it is
  // placed by its lines.
  for (const part of ['title', 'description']) {
    for (const i of [1, 3]) check(host, key, `${part}.${sides[i]}`, actual[part]?.[i], reference[part][i]);
  }
  for (const part of ['body', 'footer', 'close']) {
    if (!reference[part]) {
      check(host, key, part, actual[part] ?? 'none', 'none');
      continue;
    }
    sides.forEach((side, i) => check(host, key, `${part}.${side}`, actual[part]?.[i], reference[part][i]));
  }
  check(host, key, 'buttons', actual.buttons.map(b => b[0]).join(), reference.buttons.map(b => b[0]).join());
  reference.buttons.forEach(([name, ...box], i) => sides.forEach((side, s) =>
    check(host, key, `button ${i}.${side}`, actual.buttons[i]?.[s + 1], box[s])));
  const [ours, theirs] = [gaps(actual), gaps(reference)];
  for (const [name, gap] of Object.entries(theirs)) {
    if (typeof gap === 'number') check(host, key, `gap, ${name}`, ours[name], gap);
  }
  for (const part of ['titleLines', 'lines']) {
    check(host, key, `${part}.count`, actual[part]?.length, reference[part].length, 0);
    reference[part].forEach(([text, left, right], i) => {
      const line = actual[part]?.[i];
      check(host, key, `${part}.${i}.words`, line?.[0], text);
      check(host, key, `${part}.${i}.left`, line?.[1], left);
      check(host, key, `${part}.${i}.right`, line?.[2], right);
    });
  }
  // The canvas's radii are those of the quads it painted.
  check(host, key, 'radius', actual.radius, reference.radius, 0.001);
  if (reference.close) check(host, key, 'close radius', actual.closeRadius, reference.closeRadius, 0.001);
  if (host === 'dom') {
    for (const field of ['padding', 'border', 'shadow', 'ringAlpha']) {
      check(host, key, field, actual[field], reference[field], 0.001);
    }
  }
}

function comparePaint(host, theme, key, actual, reference) {
  const same = (what, ours, theirs, tolerance) => {
    const worst = Math.max(...theirs.map((v, c) => Math.abs(v - ours[c])));
    judge(`${host} ${theme}`, key, what, worst <= tolerance, `${ours}, reference ${theirs}`);
  };
  // A corner's edge pixels are antialiased by two different rasterizers.
  const tolerance = name => name.includes('corner') ? 6 : 2;
  for (const [name, color] of Object.entries(reference.pixels)) same(name, actual.pixels[name], color, tolerance(name));
  for (const state of ['rest', 'hover', 'focus']) {
    for (const [name, color] of Object.entries(reference[state].colors)) {
      same(`close ${state} ${name}`, actual[state].colors[name], color, tolerance(name));
    }
    sides.forEach((side, i) => check(`${host} ${theme}`, key, `icon ${state}.${side}`,
      actual[state].icon.box[i], reference[state].icon.box[i]));
    // Two rasterizers cover a thin slanted stroke's pixels a little differently.
    same(`icon ${state} colour`, actual[state].icon.stroke, reference[state].icon.stroke, 16);
  }
  // A listed colour differs by its cause and no further: these bound it.
  if (host === 'gpu') {
    const near = (what, ours, theirs, tolerance) => same(`${what}, bounded`, ours, theirs, tolerance);
    // The unclipped fill is what a hovered button's border shows.
    near('close hover border', actual.hover.colors.border, reference.hover.colors.fill, 2);
    // Linear and sRGB mixing of the half-transparent ring are this far apart.
    for (const name of ['ring', 'corner at 1', 'far corner at 1']) {
      near(`close focus ${name}`, actual.focus.colors[name], reference.focus.colors[name], 18);
    }
  }
  // The three states are told apart, or the comparisons above prove little.
  const colors = state => JSON.stringify(reference[state].colors);
  assert.notEqual(colors('rest'), colors('hover'), `${theme} ${key}: the reference shows no hover`);
  assert.notEqual(colors('rest'), colors('focus'), `${theme} ${key}: the reference shows no focus`);
}

const started = Date.now();
try {
  const cases = Object.fromEntries(Object.entries(light)
    .map(([width, indices]) => [width, indices.filter(i => wanted(`${width}/${i}`))])
    .filter(([, indices]) => indices.length));
  assert.ok(Object.keys(cases).length, `no case matches ${only}`);
  const hosts = ['reference', 'gpu', 'dom'];
  const run = async (theme, cases) => {
    const [reference, gpu, dom] = await Promise.all(hosts.map(host => collect(host, theme, cases)));
    for (const key of Object.keys(reference)) {
      const theirs = reference[key];
      assert.equal(theirs.radius, 14, `${key} reference radius`);
      for (const [host, found] of [['gpu', gpu], ['dom', dom]]) {
        compare(host, key, found[key], theirs);
        if (painted.includes(key)) comparePaint(host, theme, key, found[key], theirs);
        if (framed.includes(key)) {
          theirs.edges.forEach((color, i) => {
            const ours = found[key].edges[i];
            judge(`${host} ${theme}`, key, `body edge ${i}`,
              color.every((v, c) => Math.abs(v - ours[c]) <= 2), `${ours}, reference ${color}`);
          });
        }
      }
    }
    return {reference, gpu, dom};
  };
  const dumped = await run('light', cases);
  if (!only.length) {
    await run('dark', dark);
    for (const theme of ['light', 'dark']) {
      for (const component of Object.keys(backdrops)) {
        const [theirs, ours] = await Promise.all(['reference', 'dom'].map(host => backdrop(host, theme, component)));
        check('dom', `${theme} ${component}`, 'backdrop alpha', ours.alpha, theirs.alpha, 0.001);
        check('dom', `${theme} ${component}`, 'backdrop filter', ours.filter, theirs.filter);
      }
    }
  }
  if (process.env.PARITY_DUMP) console.log(JSON.stringify(dumped));
  finish();
  console.log(`PASS Dialog geometry, lines, paint and backdrops: ${Object.values(cases).flat().length} light cases`
    + `${only.length ? '' : ', 2 dark and 6 backdrops'} in ${((Date.now() - started) / 1000).toFixed(0)}s`);
} finally {
  closeServer();
}
