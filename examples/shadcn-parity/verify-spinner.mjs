// Check every Spinner's name, size, motion and the disabled controls around it.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_BACKDROP, trackMessagePaint} from './canvas-paint.mjs';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const rows = JSON.parse(readFileSync(new URL('./viewer-spinner-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 32;
const spinners = {demo: 1, custom: 1, size: 4, button: 3, badge: 3, 'input-group': 2, empty: 1, rtl: 1};

// The Customization row holds one spinner and nothing else in its middle.
const customTop = rows.slice(0, rows.findIndex(row => row.id === 'custom'))
  .reduce((total, row) => total + row.height, 0);
const customHeight = rows.find(row => row.id === 'custom').height;

// Wait for startup, then for spinner ink, then for that ink to move. Frames are
// read from the render attachment, since screenshots of a WebGPU canvas can be
// blank on software adapters. Only pixel counts leave the page.
async function spinnerMotion(cdp, context, {paintMs = 15000, motionMs = 5000} = {}) {
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  async function within(ms, probe, message) {
    const end = Date.now() + ms;
    let last;
    do {
      last = await probe();
      if (last.ok) return last;
      await delay(100);
    } while (Date.now() < end);
    assert.fail(`${context}: ${message} after ${ms}ms (${last.detail})`);
  }
  await within(paintMs, async () => {
    const smoke = await read('document.documentElement?.dataset.smoke ?? null');
    return {ok: smoke === 'pass', detail: 'data-smoke ' + smoke};
  }, 'canvas never became ready');
  // Ink is any pixel unlike the corner background; changes compare two frames.
  const measure = keep => read(`(async () => {
    const b = document.querySelector('canvas').getBoundingClientRect();
    const next = (await window.readMessagePaint(b.x + b.width / 2 - 24, b.y + ${customTop}, 48, ${customHeight})).data;
    if (${keep}) window.paintedFrame = next;
    const first = window.paintedFrame;
    const unlike = (x, i, y, j) => Math.max(...[0, 1, 2].map(c => Math.abs(x[i + c] - y[j + c]))) > 24;
    let ink = 0, changed = 0;
    for (let i = 0; i < next.length; i += 4) {
      if (unlike(next, i, next, 0)) ink++;
      if (unlike(first, i, next, i)) changed++;
    }
    return {ink, changed};
  })()`);
  await within(paintMs, async () => {
    const {ink} = await measure(true);
    return {ok: ink >= 12, detail: ink + ' ink pixels'};
  }, 'spinner region stayed blank');
  // Every sample must keep the spinner painted. Lost paint fails at once, so a
  // frozen verdict means visible, unchanged frames for the whole interval.
  const end = Date.now() + motionMs;
  let samples = 0, sample;
  do {
    await delay(100);
    sample = await measure(false);
    samples++;
    assert.ok(sample.ink >= 12, `${context}: spinner paint was lost (${sample.ink} ink pixels, sample ${samples})`);
    if (sample.changed >= 6) return;
  } while (Date.now() < end || samples < 3);
  assert.fail(`${context}: spinner is frozen after ${motionMs}ms (${samples} painted samples, ${sample.changed} changed pixels)`);
}

async function verifyDom(path, width, theme, language) {
  let sizes;
  const context = `${path} ${width}px ${theme} ${language ?? ''}`;
  await withPage(`${origin}/${path}?component=spinner&theme=${theme}${language ? '&lang=' + language : ''}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    await delay(500);
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    const found = await read(`(() => {
      const row = id => document.querySelector('.sample-id-' + id + ', [data-example=' + id + ']');
      const all = id => [...row(id).querySelectorAll('[role=status], [data-slot=spinner], svg.mikui-spinner, .mikui-spinner')]
        .filter((e, i, list) => !list.some(other => other !== e && other.contains(e)));
      return {
        dark: !!document.querySelector('html.dark, body.dark'),
        overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        counts: Object.fromEntries(${JSON.stringify(Object.keys(spinners))}.map(id => [id, all(id).length])),
        moving: ${JSON.stringify(Object.keys(spinners))}.every(id => all(id).every(e =>
          e.getAnimations({subtree: true}).some(a => a.playState === 'running'))),
        sizes: all('size').map(e => Math.round(parseFloat(getComputedStyle(e).width))),
        disabledButtons: [...row('button').querySelectorAll('button')].map(b => b.disabled || b.hasAttribute('data-disabled')),
        disabledFields: [...row('input-group').querySelectorAll('input, textarea')].map(e => e.disabled),
        side: (() => {
          const spinner = all('rtl')[0].getBoundingClientRect(), row0 = row('rtl').getBoundingClientRect();
          return spinner.x + spinner.width / 2 > row0.x + row0.width / 2 ? 'right' : 'left';
        })(),
      };
    })()`);
    assert.equal(found.dark, theme === 'dark', context);
    assert.equal(found.overflow, 0, context);
    // The reference Custom glyph carries no data-slot but keeps role=status.
    assert.deepEqual(found.counts, spinners, context);
    assert.equal(found.moving, true, context + ' motion');
    assert.deepEqual(found.disabledButtons, [true, true, true], context);
    assert.deepEqual(found.disabledFields, [true, true], context);
    assert.equal(found.side, language === 'en' ? 'left' : 'right', context + ' rtl');
    // The footer controls stay reachable by keyboard.
    for (const id of ['input-group', 'empty']) {
      assert.equal(await read(`(() => {const b = [...document.querySelector('.sample-id-${id}, [data-example=${id}]')
        .querySelectorAll('button')].at(-1); b.focus(); return document.activeElement === b})()`), id === 'input-group'
        ? await read(`![...document.querySelector('.sample-id-${id}, [data-example=${id}]').querySelectorAll('button')].at(-1).disabled`)
        : true, `${context} ${id} focus`);
    }
    sizes = found.sizes;
  });
  return sizes;
}

try {
  for (const width of [320, 840]) {
    for (const theme of ['light', 'dark']) {
      assert.deepEqual(await verifyDom('mikui.html', width, theme), await verifyDom('viewer-reference/index.html', width, theme));
    }
  }
  for (const path of ['mikui.html', 'viewer-reference/index.html']) {
    for (const language of ['en', 'he']) await verifyDom(path, 840, 'light', language);
  }
  const canvasUrl = theme => `${origin}/webgpu.html?component=spinner&theme=${theme}`;
  // The attachment hook must be in place before the canvas allocates it.
  const reload = async (cdp, width, setup = '') => {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    await cdp.send('Page.enable');
    await cdp.send('Page.addScriptToEvaluateOnNewDocument',
      {source: `if (navigator.gpu) { ${CANVAS_BACKDROP}; (${trackMessagePaint})(); ${setup} }`});
    const previous = await evaluate(cdp, 'performance.timeOrigin');
    await cdp.send('Page.reload');
    for (let attempt = 0; attempt < 200; attempt++) {
      await delay(50);
      try { if (await evaluate(cdp, 'performance.timeOrigin') !== previous) return; } catch {}
    }
    assert.fail('canvas pane did not reload');
  };
  for (const width of [320, 840]) {
    for (const theme of ['light', 'dark']) {
      await withPage(canvasUrl(theme), async cdp => {
        await reload(cdp, width);
        await spinnerMotion(cdp, `webgpu ${width}px ${theme}`);
      });
    }
  }
  await withPage(canvasUrl('light'), async cdp => {
    // Control: a late GPU adapter must delay the check, not fail it.
    const started = Date.now();
    await reload(cdp, 320, `const request = navigator.gpu.requestAdapter.bind(navigator.gpu);
      window.delayedAdapterRequests = 0;
      navigator.gpu.requestAdapter = options => new Promise(done => setTimeout(done, 3000))
        .then(() => { window.delayedAdapterRequests++; return request(options); });`);
    await spinnerMotion(cdp, 'webgpu delayed startup');
    assert.ok(await evaluate(cdp, 'window.delayedAdapterRequests') >= 1, 'the delayed adapter hook ran');
    assert.ok(Date.now() - started >= 2500, 'the delayed startup was exercised');
    // Control: reduced motion stops the animation, which must be reported.
    await cdp.send('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]});
    await delay(500);
    await assert.rejects(spinnerMotion(cdp, 'webgpu frozen control', {motionMs: 1500}), /spinner is frozen/);
    // Control: paint that disappears after the first frame is not frozen motion.
    await evaluate(cdp, `(() => {const real = window.readMessagePaint; let reads = 0;
      window.readMessagePaint = async (...args) => {
        const image = await real(...args);
        if (reads++) image.data.fill(255);
        return image;
      };})()`);
    await assert.rejects(spinnerMotion(cdp, 'webgpu lost paint control', {motionMs: 1500}), /spinner paint was lost/);
  });
  console.log('Verified Spinner');
} finally {
  closeServer();
}
