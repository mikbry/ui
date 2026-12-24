// An open Alert Dialog has the reference's line breaks, geometry, outline and
// colours, on the canvas and in the DOM pane: all eight dialogs of the seven
// examples, below and above 640 px, in left-to-right and right-to-left.
//
// Every expected value is read from viewer-reference/index.html in this run.
// Geometry is relative to the panel. Run `./build.sh` first. An argument such
// as `420/3` or `420` runs only the matching light cases.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_BACKDROP, trackMessagePaint} from './canvas-paint.mjs';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const pages = {reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html'};
const all = [0, 1, 2, 3, 4, 5, 6, 7];
// Light: every dialog below and above 640 px, and from 768 px, where the
// reference stops balancing, one left-to-right and one right-to-left default.
const light = {420: all, 700: all, 1024: [0, 6]};
// The cases whose painted pixels are compared, by theme.
const painted = {light: ['420/0', '700/0'], dark: ['420/0']};
const only = process.argv.slice(2);
const wanted = key => !only.length || only.some(arg => key === arg || key.startsWith(arg + '/'));

// What still differs by more than 1 px, with its cause. An entry that no
// longer differs fails the run.
const shrunk = 'the reference shrinks a centred description of one line to its text; '
  + 'here the box spans the column, with the same text position';
const spaces = 'a browser takes the spaces and punctuation of an Arabic line from the Latin font; '
  + 'the canvas shapes them with the Arabic one, which makes the line a few pixels wider';
const pretty = 'from 768 px the reference uses text-pretty, which here moves a word down so that the last '
  + 'line has two; the canvas wraps greedily, and its wider spaces do not change that';
const inset = "the reference's buttons clip their fill inside a transparent 1 px border; the canvas fills "
  + 'the whole button';
const listed = (key, cause, fields) => fields.map(field => ({host: 'gpu', key, field, cause}));
const differences = [
  ...listed('420/6', spaces, ['lines.0.left', 'lines.0.right', 'lines.1.left', 'lines.1.right']),
  ...listed('700/6', spaces, ['titleLines.0.left', 'lines.0.left', 'lines.1.left']),
  ...listed('1024/6', spaces, ['titleLines.0.left']),
  ...listed('1024/6', pretty, ['lines.0.words', 'lines.0.left', 'lines.1.words', 'lines.1.left']),
  ...['420/7', '700/7'].flatMap(key => listed(key, shrunk, ['description.x', 'description.width'])),
  ...Object.entries(painted).flatMap(([theme, keys]) => keys.map(key =>
    ({host: `canvas ${theme}`, key, field: 'action edge', cause: inset}))),
];

// The canvas sets Arabic in its bundled Amiri, while a browser picks a system
// font that differs between machines. The DOM pages get the same file for the
// Arabic blocks only, so that the two sides wrap and place one font.
const amiri = (await readFile(new URL('../../crates/text/tests/fixtures/amiri/Amiri-Regular.ttf', import.meta.url)))
  .toString('base64');
// A later @font-face of the page's own family wins for the blocks it names,
// given the same weight as the face it takes over from.
const useAmiri = `(async () => {
  const family = getComputedStyle(document.body).fontFamily.split(',')[0].replace(/["']/g, '').trim();
  document.head.append(Object.assign(document.createElement('style'), {textContent: [400, 500, 700].map(weight =>
    '@font-face { font-family: "' + family + '"; font-weight: ' + weight + '; src: url(data:font/ttf;base64,${amiri});'
    + ' unicode-range: U+0600-06FF, U+0750-077F, U+FB50-FDFF, U+FE70-FEFF; }').join('')}));
  await Promise.all([400, 500, 700].map(weight => document.fonts.load(weight + ' 16px "' + family + '"', '\\u0644')));
  await document.fonts.ready;
  return true;
})()`;

async function until(read, label, timeout = 60000) {
  const deadline = Date.now() + timeout;
  let failure;
  do {
    try {
      const value = await read();
      if (value) return value;
    } catch (error) {
      failure = error;
    }
    await delay(40);
  } while (Date.now() < deadline);
  assert.fail(`timed out: ${label}${failure ? `: ${failure.message}` : ''}`);
}

// A software adapter draws slower than this script asks for frames: without a
// wait for what is submitted, the frames pile up until a read times out.
const DRAWN = `new Promise((done, fail) => {
  const timer = setTimeout(() => fail(Error('the canvas was not drawn in 60 s')), 60000);
  Promise.resolve(window.messagePaintDone()).then(() => { clearTimeout(timer); done(true); }, fail);
})`;

async function mouse(cdp, point) {
  await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
  }
}

async function escape(cdp) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27});
  }
}

// The open panel of a DOM page, in window coordinates, its parts relative to it.
const DOM_STATE = `(() => {
  const visible = e => e && e.getClientRects().length > 0;
  const slot = name => [...document.querySelectorAll('[data-slot=alert-dialog-' + name + ']')].find(visible);
  const panel = slot('content');
  if (!panel || panel.getAnimations({subtree: true}).some(a => a.playState === 'running')) return null;
  const origin = panel.getBoundingClientRect();
  const box = e => { if (!visible(e)) return null; const r = e.getBoundingClientRect();
    return [r.x - origin.x, r.y - origin.y, r.width, r.height]; };
  // Each line's words and the extent of its characters other than spaces.
  const lines = element => {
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
  const title = slot('title'), description = slot('description'), media = slot('media'), footer = slot('footer');
  return {window: [origin.x, origin.y, origin.width, origin.height], title: box(title), titleLines: lines(title),
    description: box(description), lines: lines(description), media: box(media), icon: box(media?.querySelector('svg')),
    footer: box(footer), cancel: box(slot('cancel')), action: box(slot('action')),
    radius: parseFloat(getComputedStyle(panel).borderTopLeftRadius)};
})()`;

// The same from the canvas's own layout and painted lines.
const GPU_STATE = index => `import('./pkg-canvas/shadcn_parity.js').then(m => {
  const dialog = JSON.parse(m.debug_alert_dialogs())[${index}];
  if (!dialog?.open || !dialog.panel) return null;
  const canvas = document.querySelector('canvas').getBoundingClientRect();
  const panel = dialog.panel;
  const box = r => r && [r.x - panel.x, r.y - panel.y, r.width, r.height];
  const lines = found => found && found.map(([text, left, right]) => [text, left - panel.x, right - panel.x]);
  return {window: [canvas.x + panel.x, canvas.y + panel.y, panel.width, panel.height],
    title: box(dialog.title), titleLines: lines(dialog.titleLines), description: box(dialog.description),
    lines: lines(dialog.lines), media: box(dialog.media), icon: box(dialog.icon),
    footer: dialog.footer === null ? null : [0, dialog.footer - panel.y, panel.width, panel.y + panel.height - dialog.footer],
    cancel: box(dialog.cancel), action: box(dialog.action)};
})`;

// The point to click on the trigger number `index`, scrolled into the window.
const trigger = (host, index) => host === 'gpu'
  ? `import('./pkg-canvas/shadcn_parity.js').then(m => {
      const dialogs = JSON.parse(m.debug_alert_dialogs());
      if (dialogs.length !== ${all.length} || !dialogs[${index}].trigger) return null;
      const r = dialogs[${index}].trigger, canvas = document.querySelector('canvas');
      scrollBy(0, canvas.getBoundingClientRect().y + r.y + r.height / 2 - innerHeight / 2);
      const bounds = canvas.getBoundingClientRect();
      return {x: bounds.x + r.x + r.width / 2, y: bounds.y + r.y + r.height / 2};
    })`
  : `(() => {
      const buttons = [...document.querySelectorAll('button[aria-haspopup=dialog]')].filter(b => b.getClientRects().length);
      if (buttons.length !== ${all.length}) return null;
      buttons[${index}].scrollIntoView({block: 'center'});
      const r = buttons[${index}].getBoundingClientRect();
      return {x: r.x + r.width / 2, y: r.y + r.height / 2};
    })()`;

const closed = host => host === 'gpu'
  ? "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_alert_dialogs()).every(d => !d.open))"
  : "![...document.querySelectorAll('[data-slot=alert-dialog-content]')].some(e => e.getClientRects().length)";

// Pixels at points relative to the panel: from the reference's and the DOM's
// screenshot, and from the canvas's attachment, which a software adapter's
// screenshot does not show.
async function pixels(cdp, host, read, state, points, scale) {
  const [x, y, width, height] = state.window;
  const left = Math.floor(x) - 8, top = Math.floor(y) - 8;
  const size = {width: Math.ceil(width) + 17, height: Math.ceil(height) + 17};
  const at = points.map(([px, py]) => [Math.floor((x + px) * scale) - left * scale, Math.floor((y + py) * scale) - top * scale]);
  const pick = `image => ${JSON.stringify(at)}.map(([x, y]) => [...image.data.slice((y * image.width + x) * 4, (y * image.width + x) * 4 + 3)])`;
  if (host === 'gpu') return read(`readMessagePaint(${left}, ${top}, ${size.width}, ${size.height}).then(${pick})`);
  const scroll = await read('[scrollX, scrollY]');
  const shot = await cdp.send('Page.captureScreenshot',
    {format: 'png', clip: {x: left + scroll[0], y: top + scroll[1], ...size, scale: 1}});
  return read(`new Promise((done, fail) => {
    const image = new Image();
    image.onerror = () => fail(Error('screenshot did not decode'));
    image.onload = () => {
      const context = Object.assign(document.createElement('canvas'), {width: image.width, height: image.height}).getContext('2d');
      context.drawImage(image, 0, 0);
      done((${pick})(context.getImageData(0, 0, image.width, image.height)));
    };
    image.src = 'data:image/png;base64,${shot.data}';
  })`);
}

// Where the outline and the fills are read, relative to the panel.
function probes({window: [, , width, height], footer, action}) {
  const middle = Math.round(height / 4);
  const points = {
    'page': [-5, middle], 'ring, left': [-1, middle], 'ring, right': [width, middle],
    'panel edge': [0, middle], 'panel': [8, middle], 'footer': [6, footer[1] + 8],
    'footer border': [6, footer[1]], 'footer edge': [0, footer[1] + 20],
    // The Action button's first row of pixels, and inside its fill.
    'action edge': [action[0] + action[2] / 2, action[1] + 0.25],
    'action fill': [action[0] + 8, action[1] + action[3] / 2],
  };
  // Along each corner's diagonal, where a radius of 14 and one of 12 differ.
  for (const [name, dx, dy] of [['top left', 1, 1], ['top right', -1, 1], ['bottom left', 1, -1], ['bottom right', -1, -1]]) {
    for (const d of [2, 3, 4, 5]) {
      points[`${name} corner at ${d}`] = [dx > 0 ? d : width - 1 - d, dy > 0 ? d : height - 1 - d];
    }
  }
  return points;
}

// One page per host and theme, resized between widths.
function collect(host, theme, cases) {
  const query = `component=alert-dialog&theme=${theme}&canvasRenderMode=readable`;
  return withPage(`http://127.0.0.1:${port}/${pages[host]}?${query}`, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    const drawn = () => host === 'gpu' ? read(DRAWN) : null;
    await cdp.send('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]});
    if (host === 'gpu') {
      await read(CANVAS_BACKDROP);
      await read(`(${trackMessagePaint})()`);
    } else {
      await read(useAmiri);
    }
    const found = {};
    for (const [width, indices] of Object.entries(cases)) {
      for (const index of indices) {
        const key = `${width}/${index}`;
        // Painted cases run at two device pixels a CSS pixel: the reference's
        // panel is centred by half pixels, which smear its 1 px lines at one.
        const scale = painted[theme]?.includes(key) ? 2 : 1;
        await cdp.send('Emulation.setDeviceMetricsOverride',
          {width: Number(width), height: 820, deviceScaleFactor: scale, mobile: false});
        const label = `${host} ${theme} ${key}`;
        // The page has taken the new width once two reads of the trigger agree.
        let previous;
        const point = await until(async () => {
          await drawn();
          const next = await read(trigger(host, index));
          const same = next && JSON.stringify(next) === previous;
          previous = JSON.stringify(next);
          return same && next;
        }, `${label} trigger`);
        await mouse(cdp, point);
        // The pointer leaves the panel's colours alone.
        await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: 1, y: 1});
        previous = undefined;
        const state = await until(async () => {
          await drawn();
          const next = await read(host === 'gpu' ? GPU_STATE(index) : DOM_STATE);
          const same = next && JSON.stringify(next) === previous;
          previous = JSON.stringify(next);
          return same && next;
        }, `${label} panel`);
        if (host !== 'dom' && painted[theme]?.includes(key)) {
          // Against the reference's own footer position.
          const points = Object.values(probes(state));
          let before;
          state.pixels = await until(async () => {
            await drawn();
            const next = await pixels(cdp, host, read, state, points, scale);
            const same = JSON.stringify(next) === before;
            before = JSON.stringify(next);
            return same && next;
          }, `${label} pixels`);
          state.probes = Object.keys(probes(state));
        }
        found[key] = state;
        await escape(cdp);
        await until(() => read(closed(host)), `${label} closed`);
        await drawn();
      }
    }
    return found;
  });
}

const failures = [];
const seen = new Set();
// The host and case of every comparison made.
const ran = new Set();

// One comparison: a failure, unless it is a listed difference, which fails
// when it no longer differs.
function judge(host, key, field, same, found) {
  ran.add(`${host} ${key}`);
  const listed = differences.find(d => d.host === host && d.key === key && d.field === field);
  if (listed) {
    seen.add(listed);
    if (same) failures.push(`${host} ${key} ${field} no longer differs: remove it from the list (${listed.cause})`);
  } else if (!same) {
    failures.push(`${host} ${key} ${field}: ${found}`);
  }
}

function check(host, key, field, actual, expected, tolerance = 1) {
  const same = actual !== undefined && actual !== null && typeof actual === typeof expected
    && (typeof expected === 'number' ? Math.abs(actual - expected) <= tolerance : actual === expected);
  judge(host, key, field, same, `${JSON.stringify(actual)}, reference ${JSON.stringify(expected)}`);
}

const sides = ['x', 'y', 'width', 'height'];
function compare(host, key, actual, reference) {
  check(host, key, 'panel.width', actual.window[2], reference.window[2]);
  check(host, key, 'panel.height', actual.window[3], reference.window[3]);
  // The reference's title box is as wide as its text; a box here spans the
  // column, so the title is placed by its lines.
  for (const i of [1, 3]) check(host, key, `title.${sides[i]}`, actual.title?.[i], reference.title[i]);
  for (const part of ['description', 'media', 'icon', 'footer', 'cancel', 'action']) {
    if (!reference[part]) {
      check(host, key, part, actual[part] ?? 'none', 'none');
      continue;
    }
    sides.forEach((side, i) => check(host, key, `${part}.${side}`, actual[part]?.[i], reference[part][i]));
  }
  for (const part of ['titleLines', 'lines']) {
    check(host, key, `${part}.count`, actual[part]?.length, reference[part].length, 0);
    reference[part].forEach(([text, left, right], i) => {
      const line = actual[part]?.[i];
      check(host, key, `${part}.${i}.words`, line?.[0], text);
      // This centred Arabic title differs by the listed spaces' cause, halved by
      // the centring to just under 1 px: the margin keeps another machine's
      // rounding from deciding the run.
      const tolerance = host === 'gpu' && key === '420/6' && part === 'titleLines' ? 1.25 : 1;
      check(host, key, `${part}.${i}.left`, line?.[1], left, tolerance);
      check(host, key, `${part}.${i}.right`, line?.[2], right, tolerance);
    });
  }
}

function comparePixels(theme, key, actual, reference) {
  assert.deepEqual(actual.probes, reference.probes, `${theme} ${key} probes`);
  reference.probes.forEach((name, i) => {
    const [ours, theirs] = [actual.pixels[i], reference.pixels[i]];
    const worst = Math.max(...theirs.map((v, c) => Math.abs(v - ours[c])));
    // A corner's edge pixels are antialiased by two different rasterizers.
    const tolerance = name.includes('corner') ? 6 : 2;
    judge(`canvas ${theme}`, key, name, worst <= tolerance, `${ours}, reference ${theirs}`);
  });
}

const started = Date.now();
try {
  const cases = Object.fromEntries(Object.entries(light)
    .map(([width, indices]) => [width, indices.filter(i => wanted(`${width}/${i}`))])
    .filter(([, indices]) => indices.length));
  assert.ok(Object.keys(cases).length, `no case matches ${only}`);
  const [reference, gpu, dom] = await Promise.all(['reference', 'gpu', 'dom'].map(host => collect(host, 'light', cases)));
  for (const key of Object.keys(reference)) {
    assert.equal(reference[key].radius, 14, `${key} reference radius`);
    for (const [host, found] of [['gpu', gpu], ['dom', dom]]) compare(host, key, found[key], reference[key]);
    if (painted.light.includes(key)) comparePixels('light', key, gpu[key], reference[key]);
  }
  if (!only.length) {
    const dark = {420: [0]};
    const [theirs, ours] = await Promise.all(['reference', 'gpu'].map(host => collect(host, 'dark', dark)));
    comparePixels('dark', '420/0', ours['420/0'], theirs['420/0']);
  }
  // A listed field that a case that ran never compared is stale.
  for (const d of differences) {
    if (ran.has(`${d.host} ${d.key}`) && !seen.has(d)) {
      failures.push(`${d.host} ${d.key} ${d.field} is listed but was not compared`);
    }
  }
  if (process.env.PARITY_DUMP) console.log(JSON.stringify({reference, gpu}));
  assert.equal(failures.length, 0, `${failures.length} differences\n${failures.join('\n')}`);
  for (const d of seen) console.log(`DIFFERS ${d.host} ${d.key} ${d.field}: ${d.cause}`);
  console.log(`PASS Alert Dialog geometry, lines and paint: ${Object.keys(reference).length} light cases`
    + `${only.length ? '' : ' and dark'} in ${((Date.now() - started) / 1000).toFixed(0)}s`);
} finally {
  closeServer();
}
