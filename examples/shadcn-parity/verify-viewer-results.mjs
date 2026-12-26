// #1334: the result buttons, the counts and the panel, in real Chrome. The
// server (viewer-results-server.mjs) substitutes fixtures for every file the
// results come from, and stubs for the panes, so no recording can change the
// outcome. VIEWER_OUT retains screenshots.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { decodePixels } from './matrix-metrics.mjs';
import { closeServer, evaluate, withPage } from './measure-input-text.mjs';
import { encodePng, record, sideBySide, THRESHOLDS } from './viewer-diff.mjs';
import { serve } from './viewer-results-server.mjs';

const root = fileURLToPath(new URL('.', import.meta.url));
const output = process.env.VIEWER_OUT;
const ids = JSON.parse(await readFile(join(root, 'viewer-button-rows.json'))).map(row => row.id);

// ---- fixtures ----

const HEADS = { build: 'bbbbbbbbbbbb', earlier: 'aaaaaaaaaaaa' };
const ok = { status: 'measured', differs: false, share: 0.0001 };
const differs = { status: 'measured', differs: true, share: 0.01234, findings: ['drawn differently'] };

/** Everything measured and matching, except what `change` returns. */
function run(examples, change = () => null, over = {}) {
  const rows = [], states = [];
  for (const example of examples) {
    for (const theme of ['light', 'dark']) {
      for (const renderer of ['dom', 'webgpu']) {
        const key = { component: 'button', example, theme, renderer };
        for (const [list, state, n] of [[rows], [states, 'hover', 0], [states, 'hover', 1], [states, 'focus', 0], [states, 'open', 0]]) {
          const item = { ...key, ...(state && { state, n }) };
          const result = change(item) ?? (state === 'open' ? { status: 'not-applicable' } : ok);
          if (result !== 'absent') list.push({ ...item, result });
        }
      }
    }
  }
  return {
    revision: { head: HEADS.build, dirty: false }, browser: 'Chrome/159.0', adapter: { vendor: 'apple', architecture: 'metal-3' },
    platform: 'darwin', date: '2026-03-02', width: 640, thresholds: THRESHOLDS, themes: ['light', 'dark'], stateKinds: ['hover', 'focus', 'open'],
    registered: { button: examples }, unstable: [], brokenImages: [], source: 'build', rows, states, ...over,
  };
}

const committed = run(['demo', 'default', 'outline', 'secondary'], ({ example, renderer, theme, state, n }) => {
  if (example === 'default' && renderer === 'webgpu') return 'absent';
  if (example === 'outline' && theme === 'dark' && state === 'hover') return 'absent';
  if (example === 'secondary' && renderer === 'dom' && theme === 'dark' && state === 'focus') {
    return { ...differs, findings: ['no reaction'] };
  }
  return null;
}, { revision: { head: HEADS.earlier, dirty: true }, source: 'earlier', adapter: { vendor: 'google', architecture: 'swiftshader' }, platform: 'linux', date: '2026-03-01' });
committed.states.push({ component: 'button', example: '*', examples: ['outline'], theme: 'dark', renderer: 'dom', state: 'hover', n: 0, result: { status: 'not-measured', reason: 'reference: pane did not load in time' } },
  { component: 'button', example: '*', examples: ['outline'], theme: 'dark', renderer: 'webgpu', state: 'hover', n: 0, result: { status: 'not-measured', reason: 'WebGPU unavailable' } });

const single = run(['size'], ({ renderer, theme, state, n }) => {
  if (renderer !== 'webgpu' || theme !== 'light') return null;
  if (!state) return { ...differs, height: { expected: 280, actual: 290 } };
  return state === 'hover' && n === 0 ? differs : null;
}, { brokenImages: ['button DOM: 2'], unstable: ['button dark WebGPU', 'card light DOM'] });
const PICTURE = [200, 80];
const local = (kept, id, example, over = {}) => ({
  ...record(kept), id, at: '2026-03-02T10:00:00.000Z', pictures: {}, differences: {}, ...(example && { example }), ...over,
});
const fixtures = {
  'viewer-comparison.json': { runs: { 'linux-software': record(committed) } },
  'viewer-lock.json': {
    adapter: 'linux-software',
    protected: ['light/rest', 'light/hover-0', 'light/focus-0', 'dark/rest', 'dark/hover-0', 'dark/focus-0'].map(slot => `dom/button/size/${slot}`),
  },
  'pkg/build-stamp.json': { source: { digest: 'build', head: HEADS.build, production: { dirty: false }, fixture: { dirty: false }, workspace: { dirty: false } } },
  'dist/viewer-comparison/index.json': {
    runs: {
      // A full run with `--pictures differing`.
      full: local(run(['ghost', 'destructive'], ({ example, renderer, theme, state }) => (example === 'destructive' && renderer === 'dom' && theme === 'light' && !state ? differs : null)),
        'full-run', null, { pictures: { 'button/destructive-light': PICTURE }, differences: { 'button/destructive-light': ['dom', 'webgpu'] } }),
      'button/size': local(single, 'single-run', 'button/size', {
        // The dark picture is listed and missing.
        pictures: { 'button/size-light': PICTURE, 'button/size-light-hover-0': PICTURE, 'button/size-dark': PICTURE },
        differences: { 'button/size-light': ['dom', 'webgpu'], 'button/size-light-hover-0': ['dom', 'webgpu'] },
      }),
    },
  },
};

const COLOURS = { reference: [200, 30, 30], dom: [30, 160, 30], webgpu: [30, 60, 200], difference: [230, 0, 110] };
const solid = ([width, height], colour) => ({ width, height, channels: 3, data: Buffer.from(Array(width * height).fill(colour).flat()) });
const sheet = encodePng(sideBySide(['reference', 'dom', 'webgpu'].map(pane => solid(PICTURE, COLOURS[pane]))));
for (const path of ['examples/button/size/images/single-run/button/size-light', 'examples/button/size/images/single-run/button/size-light-hover-0', 'images/full-run/button/destructive-light']) {
  fixtures[`dist/viewer-comparison/${path}.png`] = sheet;
  for (const renderer of ['dom', 'webgpu']) fixtures[`dist/viewer-comparison/${path}-${renderer}-diff.png`] = encodePng(solid(PICTURE, COLOURS.difference));
}

// ---- driving ----

async function until(probe, message, timeout = 10000) {
  const deadline = Date.now() + timeout;
  do {
    try { if (await probe()) return; } catch (error) { if (!/context|navigated/i.test(error.message)) throw error; }
    await delay(30);
  } while (Date.now() < deadline);
  assert.fail(message);
}
const settle = cdp => evaluate(cdp, 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 30))))', { awaitPromise: true });
const size = (cdp, width, height) => cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
const ready = cdp => until(() => evaluate(cdp, "document.documentElement.dataset.smoke === 'pass'"), 'the viewer did not start', 20000);
async function capture(cdp, name) {
  await settle(cdp);
  const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
  if (output && name) await writeFile(join(output, name + '.png'), Buffer.from(data, 'base64'));
  return decodePixels(Buffer.from(data, 'base64'));
}
async function press(cdp, point) {
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
  for (const type of ['mousePressed', 'mouseReleased']) await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
}
const centre = (cdp, selector) => evaluate(cdp, `(el => {
  el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  const box = el.getBoundingClientRect();
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
})(document.querySelector(${JSON.stringify(selector)}))`);
async function key(cdp, key, windowsVirtualKeyCode, { code = key, text, modifiers = 0 } = {}) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key, code, windowsVirtualKeyCode, modifiers, text: type === 'keyDown' ? text : undefined });
  }
}
const button = id => `.row-headings [data-result="button/${id}"]`;
const isOpen = cdp => evaluate(cdp, '!!document.querySelector("#result-dialog[open]")');
const focused = (cdp, selector) => evaluate(cdp, `document.activeElement.matches(${JSON.stringify(selector)})`);
async function open(cdp, id) {
  await evaluate(cdp, `document.querySelector('${button(id)}').click()`);
  await until(() => isOpen(cdp), `${id}: the panel did not open`);
}
const close = async cdp => {
  await key(cdp, 'Escape', 27);
  await until(async () => !(await isOpen(cdp)), 'Escape did not close the panel');
};
const panel = cdp => evaluate(cdp, `(d => ({
  title: d.querySelector('h2').textContent, verdict: d.querySelector('header p').textContent,
  text: d.querySelector('.result-body').textContent,
  facts: Object.fromEntries([...d.querySelectorAll('.result-body dt')].map(dt => [dt.textContent, dt.nextElementSibling.textContent])),
  older: d.querySelector('.result-older')?.textContent ?? null,
  sections: [...d.querySelectorAll('.result-body details')].map(s => ({ title: s.querySelector('.result-title').textContent, open: s.open,
    short: s.querySelector('.result-short').textContent, images: s.querySelectorAll('img').length })),
}))(document.querySelector('#result-dialog'))`);
const marks = cdp => evaluate(cdp, `Object.fromEntries([...document.querySelectorAll('.row-headings [data-result]')].map(b => [b.dataset.result.split('/')[1],
  [...b.querySelectorAll('.result-mark')].map(m => ({ renderer: m.dataset.renderer, status: m.dataset.status, shape: [...m.querySelectorAll('path')].map(p => p.getAttribute('d')).join() }))]))`);
const label = (cdp, id) => evaluate(cdp, `document.querySelector('${button(id)}').getAttribute('aria-label')`);
const counts = cdp => evaluate(cdp, "[...document.querySelectorAll('.component-source .result-counts > span')].map(s => s.textContent)");

// ---- checks ----

async function verifyButtons(cdp) {
  await size(cdp, 1440, 900);
  await ready(cdp);
  const rows = await evaluate(cdp, `[...document.querySelectorAll('.row-headings h4')].map(h => ({
    id: h.dataset.example, actions: [...h.querySelector('.actions').children].map(b => b.matches('.show-result') && b.dataset.result === 'button/' + h.dataset.example ? 'result' : b.matches('.show-source') ? 'code' : 'other'),
    popup: h.querySelector('.show-result').getAttribute('aria-haspopup') }))`);
  assert.deepEqual(rows.map(row => row.id), ids);
  for (const row of rows) assert.deepEqual([row.actions, row.popup], [['result', 'code'], 'dialog'], row.id);

  const all = await marks(cdp);
  const statuses = id => all[id].map(mark => mark.status);
  for (const [id, expected] of Object.entries({
    demo: ['matches', 'matches'], size: ['matches', 'differs'], default: ['matches', 'unmeasured'], outline: ['unmeasured', 'unmeasured'],
    secondary: ['differs', 'matches'], ghost: ['matches', 'matches'], destructive: ['differs', 'matches'], link: ['unmeasured', 'unmeasured'],
  })) assert.deepEqual(statuses(id), expected, id);
  assert.deepEqual(all.demo.map(mark => mark.renderer), ['dom', 'webgpu']);
  // A shape of its own for each status, so colour is not needed.
  const shapes = new Map(Object.values(all).flat().map(mark => [mark.status, mark.shape]));
  assert.equal(new Set(shapes.values()).size, 3);
  assert.ok(Object.values(all).flat().every(mark => mark.shape && shapes.get(mark.status) === mark.shape));

  for (const [id, expected] of Object.entries({
    demo: 'Result of Button · Preview: DOM matches, WebGPU matches (older result)',
    size: 'Result of Button · Size: DOM matches, WebGPU differs, protected 6 of 20 entries',
    default: 'Result of Button · Default: DOM matches, WebGPU not measured (older result)',
    outline: 'Result of Button · Outline: DOM not fully measured, WebGPU not fully measured (older result)',
    link: 'Result of Button · Link: DOM not measured, WebGPU not measured',
  })) {
    const names = await evaluate(cdp, `(b => [b.getAttribute('aria-label'), b.dataset.tooltip])(document.querySelector('${button(id)}'))`);
    const got = names[0].replace(/(of Button) · [^:]*/, '$1');
    assert.equal(got, expected.replace(/(of Button) · [^:]*/, '$1'));
    assert.equal(names[1], names[0]);
    assert.match(names[0], /^Result of Button · \S/);
  }
  assert.deepEqual(await evaluate(cdp, "[...document.querySelectorAll('[data-result][data-protected]')].map(b => [b.dataset.result, getComputedStyle(b, '::after').borderTopWidth])"), [['button/size', '3px']]);
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...await centre(cdp, button('size')) });
  await until(async () => (await evaluate(cdp, "document.querySelector('.tooltip:not([hidden])')?.textContent")) === await label(cdp, 'size'), 'no tooltip on a result button');

  const rest = ids.length - 6;
  assert.deepEqual(await counts(cdp), [`DOM 4 of ${ids.length} match, ${rest} not measured`, `WebGPU 4 of ${ids.length} match, ${rest + 1} not measured`]);
  assert.ok(await evaluate(cdp, "!document.querySelector('#component-title').textContent.includes('match')"));
  for (const theme of ['light', 'dark']) {
    await evaluate(cdp, `document.querySelector('[data-theme="${theme}"]').click()`);
    assert.deepEqual((await marks(cdp)).size.map(mark => mark.status), ['matches', 'differs'], theme);
    await capture(cdp, `results-rows-${theme}`);
  }
}

async function verifyPanel(cdp) {
  await size(cdp, 1440, 900);
  await ready(cdp);
  const target = button('size');
  const activations = [
    ['pointer', async () => press(cdp, await centre(cdp, target))],
    ['Enter', async () => { await evaluate(cdp, `document.querySelector('${target}').focus()`); await key(cdp, 'Enter', 13, { text: '\r' }); }],
    ['Space', async () => { await evaluate(cdp, `document.querySelector('${target}').focus()`); await key(cdp, ' ', 32, { code: 'Space', text: ' ' }); }],
  ];
  const closings = [
    ['Escape', () => key(cdp, 'Escape', 27)],
    ['Close', async () => press(cdp, await centre(cdp, '#result-dialog header button'))],
    ['the backdrop', () => press(cdp, { x: 5, y: 5 })],
  ];
  for (const [i, [how, activate]] of activations.entries()) {
    await activate();
    await until(() => isOpen(cdp), `${how} did not open the panel`);
    const [way, shut] = closings[i];
    await shut();
    await until(async () => !(await isOpen(cdp)), `${way} did not close the panel`);
    assert.ok(await focused(cdp, target), `focus did not return after ${way}`);
  }
  // Tab reaches the close button, the scrolling area, a section and a Copy button.
  await open(cdp, 'link');
  const reached = new Set();
  for (let i = 0; i < 12; i++) {
    reached.add(await evaluate(cdp, `(el => el.matches('header button') ? 'close' : el.matches('.result-body') ? 'body' : el.localName === 'summary' ? 'summary'
      : el.matches('.result-command button') ? 'copy' : el.localName)(document.activeElement)`));
    await key(cdp, 'Tab', 9);
  }
  for (const stop of ['close', 'body', 'summary', 'copy']) assert.ok(reached.has(stop), `Tab does not reach ${stop}: ${[...reached]}`);
  await close(cdp);

  await open(cdp, 'size');
  const got = await panel(cdp);
  assert.equal(got.title, 'Button · Size');
  assert.equal(got.verdict, 'DOM: matches · WebGPU: differs');
  const themes = ['Light', 'Dark'].flatMap(theme => ['at rest', 'hover 1', 'hover 2', 'focus 1', 'open 1'].map(slot => `${theme} · ${slot}`));
  assert.deepEqual(got.sections.map(s => s.title), themes);
  assert.deepEqual(got.sections.map(s => s.open), themes.map((_, i) => i === 0));
  assert.equal(got.sections[0].short, 'DOM matches, WebGPU differs');
  assert.equal(got.sections[4].short, 'DOM not tried, WebGPU not tried');
  // Pictures of a closed section are not loaded.
  assert.deepEqual(got.sections.map(s => s.images), themes.map((_, i) => (i === 0 ? 6 : 0)));
  const side = renderer => evaluate(cdp, `[...document.querySelectorAll('[data-entry="light/rest"] [data-renderer="${renderer}"] li')].map(li => li.textContent)`);
  assert.deepEqual(await side('dom'), ['Wrong pixels: 0.010 % (limit 0.2 %)', 'Protected.']);
  assert.deepEqual(await side('webgpu'), ['Wrong pixels: 1.234 % (limit 0.2 %)', 'Findings: drawn differently', 'Height: expected 280 px, got 290 px']);
  assert.match(got.text, /Protected by viewer-lock\.json \(linux-software\): DOM 6 of 10 entries\./);

  for (const [renderer, pane] of [['dom', 'dom'], ['webgpu', 'webgpu']]) {
    const pictures = `[data-entry="light/rest"] [data-renderer="${renderer}"] .result-pictures`;
    await until(() => evaluate(cdp, `[...document.querySelectorAll('${pictures} img')].every(i => i.complete && i.naturalWidth)`), `${renderer}: pictures did not decode`);
    await centre(cdp, pictures);
    const shot = await capture(cdp, `results-panel-${renderer}`);
    const figures = await evaluate(cdp, `[...document.querySelectorAll('${pictures} figure')].map(f => {
      const box = f.querySelector('.result-crop').getBoundingClientRect(), image = f.querySelector('img');
      return { caption: f.querySelector('figcaption').textContent, alt: image.alt, src: image.src, x: box.x, y: box.y, width: box.width, height: box.height };
    })`);
    assert.deepEqual(figures.map(f => f.caption), ['Reference', `Mik/ui ${renderer === 'dom' ? 'DOM' : 'WebGPU'}`, 'Difference']);
    assert.equal(new Set(figures.map(f => Math.round(f.y))).size, 1, `${renderer}: the pictures are not side by side`);
    for (const [i, colour] of [COLOURS.reference, COLOURS[pane], COLOURS.difference].entries()) {
      const figure = figures[i];
      assert.ok(figure.alt.includes('Button · Size') && figure.src.includes('/images/single-run/'), figure.src);
      assert.ok(Math.abs(figure.width / figure.height - PICTURE[0] / PICTURE[1]) < 0.05, `${renderer}: picture ${i} is ${figure.width} x ${figure.height}`);
      // Near each corner: only the wanted pane shows.
      for (const [fx, fy] of [[0.04, 0.1], [0.96, 0.1], [0.04, 0.9], [0.96, 0.9], [0.5, 0.5]]) {
        const pixel = [...shot.at(Math.floor(figure.x + figure.width * fx), Math.floor(figure.y + figure.height * fy))].slice(0, 3);
        assert.ok(pixel.every((value, c) => Math.abs(value - colour[c]) < 12), `${renderer}: picture ${i} shows ${pixel}, not ${colour}`);
      }
    }
  }
  await evaluate(cdp, `document.querySelector('[data-entry="light/open-0"] summary').click()`);
  await until(() => evaluate(cdp, `(text => text.includes('Nothing opens in the reference.') && !text.includes('either side'))(document.querySelector('[data-entry="light/open-0"]').textContent)`), 'opening is not explained');
  // Opening a section loads its pictures; a missing file says so.
  await evaluate(cdp, `document.querySelector('[data-entry="light/hover-0"] summary').click(); document.querySelector('[data-entry="dark/rest"] summary').click()`);
  await until(() => evaluate(cdp, `document.querySelectorAll('[data-entry="light/hover-0"] img').length === 6`), 'hover pictures did not load');
  await until(() => evaluate(cdp, `[...document.querySelectorAll('[data-entry="dark/rest"] .result-none')].length === 2`), 'a missing picture is not explained');
  await close(cdp);
}

async function verifyProvenance(cdp) {
  await size(cdp, 1440, 900);
  await ready(cdp);
  await open(cdp, 'size');
  let got = await panel(cdp);
  assert.deepEqual(got.facts, { Revision: 'bbbbbbbbb', Date: '2026-03-02', Browser: 'Chrome/159.0', 'Graphics adapter': 'apple metal-3 (hardware)', From: 'local run' });
  assert.equal(got.older, null);
  assert.match(got.text, /never held still: button dark WebGPU\./);
  assert.match(got.text, /did not load: button DOM: 2\./);
  await close(cdp);

  await open(cdp, 'secondary');
  got = await panel(cdp);
  assert.equal(got.facts.Revision, 'aaaaaaaaa with uncommitted changes');
  assert.equal(got.facts.From, 'committed summary');
  assert.equal(got.facts['Graphics adapter'], 'google swiftshader (software)');
  assert.match(got.older, /^Older result: .*aaaaaaaaa.*bbbbbbbbb/);
  // The first section that differs is the open one.
  assert.deepEqual(got.sections.filter(s => s.open).map(s => s.title), ['Dark · focus 1']);
  assert.match(got.text, /There is no local run for this result, so there is no picture\..*--example button\/secondary/);
  await evaluate(cdp, "document.querySelector('#result-dialog .result-command button').click()");
  await until(() => evaluate(cdp, "/^(Copied|Selected)$/.test(document.querySelector('#result-dialog .result-command button').textContent)"), 'Copy does nothing');
  assert.equal(await evaluate(cdp, "document.querySelector('#result-dialog .result-command code').textContent"), 'node examples/shadcn-parity/compare-viewer.mjs --example button/secondary');
  await close(cdp);

  for (const [id, pattern] of [
    ['link', /No run has a result for this example\..*--example button\/link/],
    ['outline', /Reason: reference: pane did not load in time.*/],
    ['default', /WebGPU: not measured/],
    ['ghost', /This run saved no picture of it\..*--example button\/ghost/],
  ]) {
    await open(cdp, id);
    got = await panel(cdp);
    if (id === 'outline') {
      await evaluate(cdp, `document.querySelector('[data-entry="dark/hover"] summary').click()`);
      await until(async () => pattern.test((await panel(cdp)).text), `${id}: no reason`);
    } else assert.match(got.text, pattern, id);
    if (id !== 'ghost') assert.doesNotMatch(got.verdict, id === 'default' ? /WebGPU: matches/ : /matches/, id);
    await close(cdp);
  }
}

/** #1367: a pane with another component in place of the reference's is never a match. */
async function verifyStandIns() {
  const list = { examples: {
    'button/demo': [{ part: 'Select', shown: 'Native Select', missing: 'a Select', renderers: ['dom', 'webgpu'] }],
    'button/size': [{ part: 'Slider', shown: 'two Sliders', missing: 'three thumbs', renderers: ['dom'] }],
    'button/link': [{ part: 'Dialog', shown: 'a dialog of the page', missing: 'a Dialog', renderers: ['webgpu'] }],
  } };
  const server = await serve(name => (name === 'viewer-stand-ins.json' ? list : fixtures[name]));
  try {
    await withPage(`${server.base}/index.html?component=button`, async cdp => {
      await size(cdp, 1440, 900);
      await ready(cdp);
      const all = await marks(cdp);
      const statuses = id => all[id].map(mark => mark.status);
      assert.deepEqual(statuses('demo'), ['stand-in', 'stand-in']);
      assert.deepEqual(statuses('size'), ['stand-in', 'differs']);
      assert.deepEqual(statuses('link'), ['unmeasured', 'stand-in']);
      assert.deepEqual(statuses('ghost'), ['matches', 'matches']);
      const shapes = new Map(Object.values(all).flat().map(mark => [mark.status, mark.shape]));
      assert.equal(new Set(shapes.values()).size, 4, 'a stand-in has no shape of its own');
      assert.match(await label(cdp, 'demo'), /: DOM stand-in, WebGPU stand-in/);
      assert.deepEqual((await counts(cdp)).map(text => text.replace(/, \d+ not measured/, '')),
        [`DOM 2 of ${ids.length} match, 2 stand-ins`, `WebGPU 3 of ${ids.length} match, 2 stand-ins`]);
      await open(cdp, 'demo');
      const got = await panel(cdp);
      assert.equal(got.verdict, 'DOM: stand-in · WebGPU: stand-in');
      assert.match(got.text, /DOM and WebGPU: Native Select in place of Select\. Missing: a Select/);
      assert.equal(got.sections[0].short, 'DOM same picture, WebGPU same picture');
      assert.doesNotMatch(await evaluate(cdp, "document.querySelector('#result-dialog .result-body').innerText"), /matches/);
      await capture(cdp, 'results-stand-in');
      await close(cdp);
      await open(cdp, 'size');
      assert.match((await panel(cdp)).text, /Stand-inDOM: two Sliders in place of Slider\. Missing: three thumbs/);
      await close(cdp);
    });
  } finally { server.close(); }
  const damaged = await serve(name => (name === 'viewer-stand-ins.json' ? { examples: { 'button/demo': [{}] } } : fixtures[name]));
  try {
    await assert.rejects(withPage(`${damaged.base}/index.html?component=button`, async () => {}),
      /data-smoke never reached "pass" \(got fail\)/, 'a damaged list of stand-ins was accepted');
  } finally { damaged.close(); }
}

async function verifyNarrow(cdp) {
  await size(cdp, 400, 800);
  await ready(cdp);
  for (const theme of ['light', 'dark']) {
    await evaluate(cdp, `document.querySelector('[data-theme="${theme}"]').click()`);
    await settle(cdp);
    const out = await evaluate(cdp, `[...document.querySelectorAll('.row-heading')].map(row => {
      const b = row.querySelector('.show-result').getBoundingClientRect(), r = row.getBoundingClientRect();
      const code = row.querySelector('.show-source').getBoundingClientRect(), title = row.querySelector('.title');
      const range = document.createRange();
      range.selectNodeContents(title);
      return b.width === 24 && b.height === 24 && b.left >= r.left && code.right <= r.right && Math.abs(b.y - code.y) < 0.5
        && Math.max(...[...range.getClientRects()].map(x => x.right)) <= b.left + 0.5 ? null : row.querySelector('h4').dataset.example;
    }).filter(Boolean)`);
    assert.deepEqual(out, [], `400px ${theme}: the button leaves the title column`);
    assert.ok(await evaluate(cdp, `(() => {
      const header = document.querySelector('.component-heading').getBoundingClientRect();
      const counts = document.querySelector('.result-counts').getBoundingClientRect();
      return counts.left >= header.left && counts.right <= header.right + 0.5 && document.querySelector('#component-title').getBoundingClientRect().width > 40;
    })()`), `400px ${theme}: the counts do not fit the title line`);
    await capture(cdp, `results-narrow-${theme}`);
    await open(cdp, 'size');
    const box = await evaluate(cdp, `(d => ({ ...d.getBoundingClientRect().toJSON(), wide: d.querySelector('.result-body').scrollWidth - d.querySelector('.result-body').clientWidth,
      close: d.querySelector('header button').getBoundingClientRect().right }))(document.querySelector('#result-dialog'))`);
    assert.ok(box.left >= 0 && box.right <= 400 && box.bottom <= 800 && box.close <= 400 && box.wide <= 0, `400px ${theme}: the panel leaves the window: ${JSON.stringify(box)}`);
    await capture(cdp, `results-narrow-${theme}-panel`);
    await close(cdp);
  }
}

const decoded = (cdp, count) => until(() => evaluate(cdp, `(images => images.length === ${count} && images.every(i => i.complete && i.naturalWidth))([...document.querySelectorAll('#result-dialog img')])`), `${count} pictures did not decode`);

/** The pictures of a full run, and the address a real build gives the viewer. */
async function verifyStamped() {
  const server = await serve(name => fixtures[name], { build: 'fixture-build' });
  try {
    await withPage(`${server.base}/index.html?component=button`, async cdp => {
      await ready(cdp);
      await open(cdp, 'destructive');
      await decoded(cdp, 6);
      const sources = await evaluate(cdp, "[...document.querySelectorAll('#result-dialog img')].map(i => new URL(i.src).pathname + new URL(i.src).search)");
      assert.ok(sources.every(source => source.startsWith('/dist/b/fixture-build/dist/viewer-comparison/images/full-run/button/destructive-light')), sources[0]);
      await close(cdp);
      await open(cdp, 'size');
      await decoded(cdp, 6);
    });
    assert.ok(server.requested.includes('/dist/b/fixture-build/dist/viewer-comparison/index.json'), 'the index was not read through the stamp');
  } finally { server.close(); }
}

/** A broken set of files: the page works, and nothing is a match. */
const broken = (name, files) => async () => {
  const server = await serve(file => files[file]);
  try {
    await withPage(`${server.base}/index.html?component=button`, async cdp => {
      await size(cdp, 1440, 900);
      await ready(cdp);
      const all = Object.values(await marks(cdp));
      assert.equal(all.length, ids.length, name);
      assert.ok(all.flat().every(mark => mark.status === 'unmeasured'), `${name}: a match without a result`);
      assert.deepEqual(await counts(cdp), ['DOM', 'WebGPU'].map(renderer => `${renderer} 0 of ${ids.length} match, ${ids.length} not measured`), name);
      await open(cdp, 'size');
      assert.match((await panel(cdp)).text, /No run has a result for this example\..*--example button\/size/, name);
    });
  } finally { server.close(); }
};

const RESULT_FILES = ['viewer-comparison.json', 'dist/viewer-comparison/index.json'];
const everyFile = Object.keys(fixtures).filter(name => name.endsWith('.json'));
const site = await serve(name => fixtures[name]);
const page = run => () => withPage(`${site.base}/index.html?component=button`, run);
const tasks = [
  ['buttons and counts', page(verifyButtons)],
  ['panel', page(verifyPanel)],
  ['provenance', page(verifyProvenance)],
  ['narrow', page(verifyNarrow)],
  ['stand-ins', verifyStandIns],
  ['full run and stamped address', verifyStamped],
  ['no files', broken('no files', {})],
  ['damaged files', broken('damaged files', Object.fromEntries(everyFile.map(name => [name, '{ damaged'])))],
  ['wrong shapes', broken('wrong shapes', { ...Object.fromEntries(everyFile.map(name => [name, { runs: { full: 1, x: { registered: 2 } }, protected: 3 }])) })],
  ['lock and stamp only', broken('no results', Object.fromEntries(Object.entries(fixtures).filter(([name]) => !RESULT_FILES.includes(name))))],
];
// One optional file missing at a time: the page works.
for (const missing of everyFile) {
  tasks.push([`without ${missing}`, async () => {
    const server = await serve(name => (name === missing ? undefined : fixtures[name]));
    try {
      await withPage(`${server.base}/index.html?component=button`, async cdp => {
        await ready(cdp);
        await open(cdp, 'size');
        const demo = (await marks(cdp)).demo.map(mark => mark.status);
        assert.deepEqual(demo, Array(2).fill(missing === 'viewer-comparison.json' ? 'unmeasured' : 'matches'), missing);
      });
    } finally { server.close(); }
  }]);
}

let failed = 0;
const limit = setTimeout(() => { console.error('FAIL: not finished within 150 s'); process.exit(1); }, 150000);
try {
  if (output) await mkdir(output, { recursive: true });
  const queue = [...tasks];
  // At most four browsers at a time.
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let task; (task = queue.shift());) {
      const [name, run] = task;
      try {
        await run();
        console.log(`PASS ${name}`);
      } catch (error) {
        failed++;
        console.log(`FAIL ${name}\n${error.message}`);
      }
    }
  }));
  // The index is asked for again each time, and pictures carry their run.
  assert.ok(site.requested.some(url => url.startsWith('/dist/viewer-comparison/index.json')), 'the local index was not read');
} finally {
  clearTimeout(limit);
  site.close();
  closeServer();
}
process.exitCode = failed ? 1 : 0;
