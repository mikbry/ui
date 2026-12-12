// #276: settled Primary button paint during a held-pointer drag outside.
// Existing fixtures only; real CDP mouse input and compositor PNGs, DPR 1.
// The reference is vendored pinned shadcn markup/CSS, not a Radix runtime.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';
import { execFileSync } from 'node:child_process';
import { port, withPage, evaluate, closeServer } from './measure-input-text.mjs';

const out = resolve(process.env.BUTTON_DRAG_OUT ?? 'docs/reports/button-drag-276-fixed');
const pause = () => new Promise(done => setTimeout(done, 500));
const report = {
  sourceRevision: execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim(),
  sourceDirty: execFileSync('git', ['status', '--porcelain', '--untracked-files=no'], { encoding: 'utf8' }).trim().length > 0,
  canvasAdapterSha256: createHash('sha256').update(await readFile(new URL('../../crates/web/src/canvas.rs', import.meta.url))).digest('hex'),
  canvasWasmSha256: createHash('sha256').update(await readFile(new URL('./pkg-canvas/shadcn_parity_bg.wasm', import.meta.url))).digest('hex'),
  chrome: null,
  viewport: [1280, 800], dpr: 1, settleMs: 500,
  reference: 'shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4 new-york-v4',
  status: 'incomplete', records: [],
};
await mkdir(out, { recursive: true });
const save = () => writeFile(resolve(out, 'measurements.json'), JSON.stringify(report, null, 2) + '\n');

// Decode captured PNGs, never the live WebGPU surface. Align each crop on
// its own target center; sample a 5x3 flat interior patch above the label.
const analyze = async (frames, center) => {
  const sheet = document.createElement('canvas');
  sheet.width = 180 * frames.length; sheet.height = 76;
  const ctx = sheet.getContext('2d');
  ctx.fillStyle = '#888'; ctx.fillRect(0, 0, sheet.width, sheet.height);
  const samples = [];
  for (const [i, frame] of frames.entries()) {
    const img = new Image(); img.src = 'data:image/png;base64,' + frame.png;
    await img.decode();
    if (img.naturalWidth !== 1280 || img.naturalHeight !== 800) throw Error('Unexpected screenshot size');
    const full = document.createElement('canvas');
    full.width = img.naturalWidth; full.height = img.naturalHeight;
    const fc = full.getContext('2d', { willReadFrequently: true }); fc.drawImage(img, 0, 0);
    const pixels = Array.from(fc.getImageData(Math.round(center[0]) - 2,
      Math.round(center[1]) - 13, 5, 3).data);
    const rgba = pixels.slice(0, 4);
    if (pixels.some((v, j) => v !== rgba[j % 4])) throw Error('Interior sample is not flat');
    samples.push({ state: frame.state, rgba, observed: frame.observed });
    ctx.drawImage(img, center[0] - 88, center[1] - 26, 176, 52, i * 180 + 2, 0, 176, 52);
    ctx.fillStyle = '#000'; ctx.font = '12px monospace'; ctx.fillText(frame.state, i * 180 + 4, 68);
  }
  return { samples, png: sheet.toDataURL('image/png').split(',')[1] };
};

try {
  // Invalidate any previous completed manifest before attempting a launch.
  await save();
  try {
    report.chrome = execFileSync(process.env.CHROME_BIN ?? (process.platform === 'darwin'
      ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome'),
    ['--version'], { encoding: 'utf8' }).trim();
  } catch { throw new Error('Browser executable could not report its version'); }
  for (const theme of ['light', 'dark']) {
    for (const pane of ['shadcn', 'mikui', 'webgpu']) {
      const label = `${pane}-${theme}`;
      report.condition = label;
      console.log(`Measuring ${label}`);
      const record = await withPage(`http://127.0.0.1:${port}/${pane}.html?theme=${theme}`, async cdp => {
        // Chrome window dimensions can include browser chrome on the host.
        await cdp.send('Emulation.setDeviceMetricsOverride', {
          width: 1280, height: 800, deviceScaleFactor: 1, mobile: false,
        });
        const center = await evaluate(cdp, `(async () => {
          await document.fonts.ready;
          window.__drag = { clicks: 0, events: [] };
          for (const type of ['pointerdown', 'pointermove', 'pointerup', 'click']) {
            document.addEventListener(type, e => window.__drag.events.push({
              type, trusted: e.isTrusted, buttons: e.buttons, x: e.clientX, y: e.clientY,
            }), true);
          }
          const s = window.__drag;
          if (${pane === 'webgpu'}) {
            s.api = await import('./pkg-canvas/shadcn_parity.js');
            const canvas = document.querySelector('canvas'); canvas.focus();
            for (let i = 0; i < 50 && s.api.debug_focused_control() !== 'Button: Keyboard focus'; i++) {
              canvas.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true, cancelable: true }));
            }
            if (s.api.debug_focused_control() !== 'Button: Keyboard focus') throw Error('Target not reached');
            const r = canvas.getBoundingClientRect(), c = s.api.debug_focused_control_center();
            canvas.blur(); return [r.left + c[0], r.top + c[1]];
          }
          s.el = document.querySelector(${JSON.stringify(pane === 'shadcn' ? '#focus-target' : '.parity-btn-focus-target')});
          if (s.el.textContent !== 'Keyboard focus') throw Error('Wrong target');
          s.el.addEventListener('click', () => s.clicks++);
          s.el.blur(); const r = s.el.getBoundingClientRect();
          return [r.left + r.width / 2, r.top + r.height / 2];
        })()`, { awaitPromise: true });
        assert(center.length === 2 && center.every(Number.isFinite), 'target center');
        assert(center[0] > 90 && center[0] < 1190 && center[1] > 26 && center[1] < 774, 'target in viewport');
        const move = (point, buttons = 0) => cdp.send('Input.dispatchMouseEvent', {
          type: 'mouseMoved', x: point[0], y: point[1], buttons,
        });
        const press = type => cdp.send('Input.dispatchMouseEvent', {
          type, x: center[0], y: center[1], button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1,
        });
        const frames = [];
        const capture = async state => {
          await pause();
          const observed = await evaluate(cdp, `(() => {
            const s = window.__drag;
            const events = s.events.slice();
            return s.api ? { events, armed: s.api.debug_is_armed(), clicks: Number(document.querySelector('#result').dataset.buttonActivations ?? 0) }
              : { events, hover: s.el.matches(':hover'), active: s.el.matches(':active'), clicks: s.clicks,
                background: getComputedStyle(s.el).backgroundColor };
          })()`);
          const shot = await cdp.send('Page.captureScreenshot', { format: 'png' });
          frames.push({ state, observed, png: shot.data });
          return observed;
        };
        await move([2, 2]); await capture('idle');
        await move(center); await capture('hover');
        await press('mousePressed'); const held = await capture('held');
        if (pane === 'webgpu') assert.equal(held.armed, true, 'canvas target arms');
        else assert.equal(held.active, true, 'DOM target active');
        await move([2, 2], 1); const outside = await capture('drag-out');
        if (pane === 'webgpu') assert.equal(outside.armed, true, 'outside paint retains internal arming');
        else assert.equal(outside.hover, false, 'DOM pointer outside');
        assert.equal(outside.clicks, 0);
        await move(center, 1); const reentered = await capture('reentered');
        if (pane === 'webgpu') assert.equal(reentered.armed, true, 're-entry remains armed');
        else assert.equal(reentered.hover, true, 'DOM pointer re-entered');
        assert.equal(reentered.clicks, 0);
        await press('mouseReleased'); const reentryRelease = await capture('released-in');
        assert.equal(reentryRelease.clicks, 1, 're-entry release activates exactly once');
        if (pane === 'webgpu') assert.equal(reentryRelease.armed, false);
        await press('mousePressed'); await move([2, 2], 1);
        const outsideAgain = await capture('drag-out-again');
        if (pane === 'webgpu') assert.equal(outsideAgain.armed, true);
        await cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 2, y: 2, button: 'left', buttons: 0, clickCount: 1 });
        const cancelled = await capture('released-out');
        assert.equal(cancelled.clicks, 1, 'outside release cancels activation');
        if (pane === 'webgpu') assert.equal(cancelled.armed, false, 'canvas disarms');
        await move(center); await press('mousePressed'); await press('mouseReleased');
        await move([2, 2]); const clicked = await capture('clicked-left');
        assert.equal(clicked.clicks, 2, 'positive control activates exactly once');
        const measured = await evaluate(cdp, `(${analyze.toString()})(${JSON.stringify(frames)}, ${JSON.stringify(center)})`, { awaitPromise: true });
        await writeFile(resolve(out, `${label}.png`), Buffer.from(measured.png, 'base64'));
        assert.notDeepEqual(measured.samples[0].rgba, measured.samples[1].rgba, 'hover changes paint');
        const sample = state => measured.samples.find(s => s.state === state).rgba;
        for (const state of ['drag-out', 'drag-out-again', 'released-out', 'clicked-left']) {
          assert.deepEqual(sample(state), sample('idle'), state + ' paints idle');
        }
        assert.deepEqual(sample('reentered'), sample('held'), 're-entry restores held paint');
        assert.deepEqual(sample('held'), sample('hover'), 'held inside keeps hover fill');
        assert(clicked.events.length > 0 && clicked.events.every(e => e.trusted), 'all gesture events trusted');
        for (const type of ['pointerdown', 'pointermove', 'pointerup', 'click']) {
          assert(clicked.events.some(e => e.type === type), 'observed trusted ' + type);
        }
        const outsideMove = outside.events.filter(e => e.type === 'pointermove').at(-1);
        assert(outsideMove?.trusted && outsideMove.buttons === 1
          && outsideMove.x === 2 && outsideMove.y === 2, 'trusted held move outside');
        return { pane, theme, center, samples: measured.samples };
      });
      report.records.push(record);
      await save();
    }
  }
  report.comparisons = report.records.filter(r => r.pane !== 'shadcn').map(r => {
    const ref = report.records.find(s => s.pane === 'shadcn' && s.theme === r.theme);
    return { pane: r.pane, theme: r.theme, states: r.samples.map((s, i) => ({
      state: s.state, maxChannelDelta: Math.max(...s.rgba.map((v, c) => Math.abs(v - ref.samples[i].rgba[c]))),
    })) };
  });
  for (const comparison of report.comparisons) {
    for (const state of comparison.states.filter(s => s.state.startsWith('drag-out'))) {
      assert.equal(state.maxChannelDelta, 0, comparison.pane + ' outside fill matches reference');
    }
  }
  report.status = 'complete';
  delete report.condition;
  await save();
  console.log(JSON.stringify(report.comparisons, null, 2));
} catch (error) {
  // Keep failed/partial runs visible without writing local paths or stacks
  // into reviewable evidence. Missing samples never count as parity.
  report.failure = error.message.split('\n')[0];
  await save();
  throw error;
} finally { closeServer(); }
