// #276: real pinned shadcn, shared Mikui DOM and WebGPU; trusted CDP input.
// Optional CHECKBOX_CSS injects an isolated candidate before production edits.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { basename, resolve } from 'node:path';
import { port, withPage, evaluate, closeServer } from './measure-input-text.mjs';
import { measurePaint, assertBoxGeometry, geometryNegativeControls } from './checkbox-pixels.mjs';
import { buildSources } from './checkbox-sources.mjs';

const out = resolve(process.env.CHECKBOX_OUT ?? 'target/checkbox-parity-work/production');
const candidate = process.env.CHECKBOX_CSS ? await readFile(process.env.CHECKBOX_CSS, 'utf8') : null;
const canvasLane = process.env.CHECKBOX_TEXT ?? 'slug';
assert(['slug', 'bitmap'].includes(canvasLane), 'known canvas text lane');
const canvasGeometry = process.env.CHECKBOX_GEOMETRY ?? 'measured';
assert(['measured', 'legacy'].includes(canvasGeometry), 'known canvas geometry');
const canvasPaint = process.env.CHECKBOX_PAINT ?? 'legacy';
assert(['measured', 'legacy'].includes(canvasPaint), 'known canvas paint');
const canvasIndicator = process.env.CHECKBOX_INDICATOR ?? 'legacy';
assert(['reference', 'legacy'].includes(canvasIndicator), 'known canvas indicator');
assert(canvasIndicator === 'legacy' || canvasPaint === 'measured', 'indicator requires measured paint');
const hash = data => createHash('sha256').update(data).digest('hex');
const report = {
  status: 'incomplete', revision: execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim(),
  measurementLabel: process.env.CHECKBOX_LABEL ?? (candidate ? 'isolated CSS candidate' : 'production'),
  canvasLane,
  canvasGeometry,
  canvasPaint,
  canvasIndicator,
  environment: { platform: process.platform, arch: process.arch, chromeExtraArgs: process.env.CHROME_EXTRA_ARGS ?? '',
    vulkanIcd: process.env.VK_ICD_FILENAMES ?? null, origin: `http://127.0.0.1:${port}` },
  geometryMethod: 'compositor midlines, exact RGB byte differences from uniform background; centered extent and four screenshot negative controls',
  geometryRequired: process.env.CHECKBOX_REQUIRE_GEOMETRY === '1',
  canvasVisualParity: 'not-established',
  lowContrastMidlines: [],
  generatedAt: new Date().toISOString(),
  browserExecutable: process.env.CHROME_BIN ? { name: basename(process.env.CHROME_BIN),
    sha256: hash(await readFile(process.env.CHROME_BIN)) } : null,
  buildSourceSha256: await buildSources(),
  sourceSha256: Object.fromEntries(await Promise.all([
    'crates/web/styles.css', 'crates/web/tests/reduced_motion.rs',
    'crates/graphics/src/components/checkbox.rs', 'crates/graphics/src/bridge.rs',
    'crates/graphics/src/theme.rs', 'crates/graphics/src/walker.rs',
    'examples/shadcn-parity/shadcn.html', 'examples/shadcn-parity/mikui.html',
    'examples/shadcn-parity/webgpu.html', 'examples/shadcn-parity/src/lib.rs',
    'examples/shadcn-parity/mikui.css', 'examples/shadcn-parity/tokens.css',
    'examples/shadcn-parity/shadcn-source.css', 'examples/shadcn-parity/build.sh',
    'examples/shadcn-parity/reference/checkbox-entry.tsx',
    'examples/shadcn-parity/measure-checkbox.mjs', 'examples/shadcn-parity/checkbox-pixels.mjs',
    'examples/shadcn-parity/checkbox-png.mjs', 'examples/shadcn-parity/verify-checkbox-canvas.mjs',
    'examples/shadcn-parity/checkbox-sources.mjs',
    'examples/shadcn-parity/verify-checkbox-focus.mjs',
    'docs/reports/checkbox-276/canvas-geometry/source-reconciliation.json',
    'examples/shadcn-parity/measure-input-text.mjs',
    'examples/shadcn-parity/verify-checkbox-readiness.mjs',
    'examples/shadcn-parity/dist/checkbox-reference.js', 'examples/shadcn-parity/dist/shadcn.css',
  ].map(async path => [path, hash(await readFile(new URL(`../../${path}`, import.meta.url)))]))),
  reference: 'shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4 new-york-v4',
  referenceSha256: hash(await readFile(new URL('./reference/checkbox.tsx', import.meta.url))),
  dependencyLockSha256: hash(await readFile(new URL('./reference/package-lock.json', import.meta.url))),
  domWasmSha256: hash(await readFile(new URL('./pkg/shadcn_parity_bg.wasm', import.meta.url))),
  canvasWasmSha256: hash(await readFile(new URL('./pkg-canvas/shadcn_parity_bg.wasm', import.meta.url))),
  componentCssSha256: hash(await readFile(new URL('../../crates/web/styles.css', import.meta.url))),
  candidateSha256: candidate ? hash(candidate) : null,
  viewport: [1280, 2400], dpr: 1, settleMs: 250, records: [],
};
await mkdir(out, { recursive: true });
const save = () => writeFile(resolve(out, 'measurements.json'), JSON.stringify(report, null, 2) + '\n');
const pause = () => new Promise(done => setTimeout(done, 250));

// Decode actual compositor screenshots, never read the live WebGPU surface.
async function decode(png) {
  const img = new Image(); img.src = 'data:image/png;base64,' + png; await img.decode();
  const c = document.createElement('canvas'); c.width = img.width; c.height = img.height;
  const ctx = c.getContext('2d'); ctx.drawImage(img, 0, 0);
  return Array.from(ctx.getImageData(0, 0, c.width, c.height).data);
}
async function filmstrip(frames) {
  const c = document.createElement('canvas'); c.width = frames.length * 140; c.height = 120;
  const ctx = c.getContext('2d'); ctx.fillStyle = '#888'; ctx.fillRect(0, 0, c.width, c.height);
  for (const [i, f] of frames.entries()) {
    const img = new Image(); img.src = 'data:image/png;base64,' + f.png; await img.decode();
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(img, i * 140 + 30, 0, 80, 80);
    ctx.fillStyle = '#000'; ctx.font = '10px monospace'; ctx.fillText(f.state, i * 140 + 2, 102);
  }
  return c.toDataURL('image/png').split(',')[1];
}

try {
  await save();
  for (const theme of ['light', 'dark']) for (const pane of ['shadcn', 'mikui', 'webgpu']) {
    console.log(`Measuring Checkbox ${pane}-${theme}`);
    const record = await withPage(`http://127.0.0.1:${port}/${pane}.html?theme=${theme}&checkboxText=${canvasLane}&checkboxGeometry=${canvasGeometry}&checkboxPaint=${canvasPaint}&checkboxIndicator=${canvasIndicator}&checkboxEvidence=1`, async cdp => {
      report.browser ??= await cdp.send('Browser.getVersion');
      await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 2400, deviceScaleFactor: 1, mobile: false });
      const lane = pane === 'webgpu' ? await evaluate(cdp, `({
        hasSlugFont: document.documentElement.dataset.hasSlugFont,
        slugBytes: Number(document.documentElement.dataset.lastFrameSlugBytes)
      })`) : null;
      if (lane) {
        lane.gpu = await evaluate(cdp, 'window.__checkboxGpu');
        assert(lane.gpu?.adapters.some(a => a.deviceRequested), 'actual renderer requested its device');
        const surfaces = lane.gpu.configurations.filter(c => c.canvasId === 'mikui-canvas');
        assert(surfaces.length > 0, 'actual fixture canvas surface configured');
        assert(surfaces.every(c => lane.gpu.adapters[c.adapterIndex]?.deviceRequested), 'surface uses recorded adapter device');
        assert.equal(lane.hasSlugFont, String(canvasLane === 'slug'));
        if (canvasLane === 'slug') assert(lane.slugBytes > 0, 'Slug GPU buffers actually rendered');
        // Bitmap text can coexist with Slug vector component chrome, so
        // buffer bytes are recorded, not misused as a zero-byte bitmap gate.
      }
      if (candidate && pane === 'mikui') await evaluate(cdp, `(() => {
        const style = document.createElement('style'); style.textContent = ${JSON.stringify(candidate)};
        document.head.append(style);
      })()`);
      await evaluate(cdp, `(async () => {
        await document.fonts.ready;
        window.__check = { events: [], changes: 0 };
        const inputs = new WeakMap();
        for (const type of ['pointerdown', 'pointerup', 'click', 'keydown', 'keyup', 'change'])
          document.addEventListener(type, e => {
            const record = { type, trusted: e.isTrusted, key: e.key, code: e.code, repeat: e.repeat,
              target: e.target.id || e.target.tagName, focusedBefore: window.__check.api?.debug_focused_control() };
            inputs.set(e, record);
            window.__check.events.push(record);
            if (type === 'change' && e.target.matches('.checkbox, [data-slot=checkbox]')) window.__check.changes++;
          }, true);
        for (const type of ['keydown', 'keyup']) document.addEventListener(type, e => {
          Object.assign(inputs.get(e), { defaultPrevented: e.defaultPrevented,
            focusedAfter: window.__check.api?.debug_focused_control() });
        });
        document.activeElement?.blur();
        if (${pane === 'webgpu'}) {
          window.__check.api = await import('./pkg-canvas/shadcn_parity.js');
          window.__check.submissions = 0;
          const submit = GPUQueue.prototype.submit;
          GPUQueue.prototype.submit = function(...args) {
            window.__check.submissions++;
            return submit.apply(this, args);
          };
          document.querySelector('canvas').focus();
        } else {
          window.__check.els = [...document.querySelectorAll(${JSON.stringify(pane === 'shadcn' ? '[data-slot=checkbox]' : '.checkbox')})];
          if (window.__check.els.length !== 4) throw Error('Expected four Checkboxes');
        }
      })()`, { awaitPromise: true });
      const keyEvent = (type, key, code, windowsVirtualKeyCode, extra = {}) => cdp.send('Input.dispatchKeyEvent', {
        type, key, code, windowsVirtualKeyCode, nativeVirtualKeyCode: windowsVirtualKeyCode, ...extra,
      });
      const tab = async (reverse = false) => {
        await keyEvent('keyDown', 'Tab', 'Tab', 9, { modifiers: reverse ? 8 : 0 });
        await keyEvent('keyUp', 'Tab', 'Tab', 9, { modifiers: reverse ? 8 : 0 });
      };
      const identity = () => evaluate(cdp, `window.__check.api ? window.__check.api.debug_focused_control()
        : window.__check.els.indexOf(document.activeElement)`);
      let found = false;
      for (let i = 0; i < 100; i++) {
        if (await identity() === (pane === 'webgpu' ? 'Checkbox: unchecked' : 0)) { found = true; break; }
        await tab();
      }
      assert(found, 'trusted Tab reaches first Checkbox');
      const point = () => evaluate(cdp, `(() => {
        const s = window.__check;
        const e = s.api ? document.querySelector('canvas') : document.activeElement;
        const r = e.getBoundingClientRect();
        const c = s.api ? s.api.debug_focused_control_center() : [r.width / 2, r.height / 2];
        return [r.left + c[0], r.top + c[1]];
      })()`);
      const centers = [await point()];
      await tab(); assert.equal(await identity(), pane === 'webgpu' ? 'Checkbox: checked' : 1); centers.push(await point());
      await tab(); assert.equal(await identity(), pane === 'webgpu' ? 'Checkbox: indeterminate' : 2); centers.push(await point());
      // Same-sized shared row items, 1rem gap; disabled canvas items have no Tab stop.
      if (pane === 'webgpu') centers.push([centers[2][0] + centers[2][0] - centers[1][0], centers[2][1]]);
      else centers.push(await evaluate(cdp, `(() => { const r = window.__check.els[3].getBoundingClientRect(); return [r.left+r.width/2,r.top+r.height/2]; })()`));
      await tab();
      assert(pane === 'webgpu' ? !(await identity()).startsWith('Checkbox:') : await identity() === -1, 'Tab skips disabled Checkbox');
      await evaluate(cdp, 'document.activeElement?.blur()');
      const observe = () => evaluate(cdp, `(() => {
        const s = window.__check;
        return { canvasFocusVisible: s.api ? document.querySelector('canvas').matches(':focus-visible') : null, focused: s.api ? s.api.debug_focused_control() : s.els.indexOf(document.activeElement),
          states: s.els?.map(e => ({ checked: e.checked ?? e.getAttribute('aria-checked') === 'true',
            mixed: e.indeterminate ?? e.getAttribute('aria-checked') === 'mixed', disabled: e.disabled,
            focusVisible: e.matches(':focus-visible'), width: e.getBoundingClientRect().width,
            height: e.getBoundingClientRect().height, appearance: getComputedStyle(e).appearance,
            indicator: e.querySelector('svg') ? (() => {
              const svg = e.querySelector('svg'), css = getComputedStyle(svg);
              return { path: svg.querySelector('path')?.getAttribute('d'), viewBox: svg.getAttribute('viewBox'),
                width: svg.getBoundingClientRect().width, height: svg.getBoundingClientRect().height,
                color: css.color, strokeWidth: css.strokeWidth, cap: css.strokeLinecap, join: css.strokeLinejoin,
                fill: getComputedStyle(e).backgroundColor, border: getComputedStyle(e).borderColor };
            })() : null })),
          changes: s.changes, submissions: s.submissions, events: s.events.slice() };
      })()`);
      const frames = [];
      const capture = async (state, index) => {
        await pause();
        const center = centers[index];
        assert(center.every(Number.isFinite) && center[0] > 20 && center[1] > 20 && center[1] < 2380, 'target inside viewport');
        const shot = await cdp.send('Page.captureScreenshot', { format: 'png', clip: {
          x: Math.round(center[0] - 20), y: Math.round(center[1] - 20), width: 40, height: 40, scale: 1,
        } });
        const pixels = await evaluate(cdp, `(${decode})(${JSON.stringify(shot.data)})`, { awaitPromise: true });
        const position = await evaluate(cdp, `({ scrollX, scrollY,
          canvas: document.querySelector('canvas')?.getBoundingClientRect().toJSON() })`);
        const measured = measurePaint(pixels);
        const context = `${pane}/${theme}/${state} at ${center}`;
        report.activeCapture = { pane, theme, state, index, center, position, ...measured };
        for (const axis of ['horizontal', 'vertical']) {
          const line = measured.contrast[axis];
          if (!line.extent) report.lowContrastMidlines.push({ pane, theme, state, axis,
            maxChannelDelta: line.maxChannelDelta, visualTolerance: measured.contrast.tolerance });
        }
        // Retain the failing/low-contrast crop before an assertion can abort
        // the pane. DOM visual thresholds and trusted-input checks stay strict.
        if (measured.paint.horizontal === null || measured.paint.vertical === null) {
          const name = `${pane}-${theme}-${state}.png`;
          await writeFile(resolve(out, name), Buffer.from(shot.data, 'base64'));
          report.activeCapture.screenshot = name;
        }
        for (const axis of ['horizontal', 'vertical']) {
          if (pane !== 'webgpu') assert(measured.paint[axis], `${context}: visible DOM ${axis} midline`);
          if (pane !== 'webgpu' || report.geometryRequired)
            assert(measured.geometry[axis], `${context}: nonblank ${axis} compositor midline`);
        }
        let geometryProof = null;
        if (pane === 'webgpu' && index < 4 && ['unchecked', 'checked', 'mixed', 'disabled'].includes(state)) {
          const size = canvasGeometry === 'legacy' ? 18 : 16;
          const blank = !measured.geometry.horizontal && !measured.geometry.vertical;
          if (blank && !report.geometryRequired) {
            geometryProof = { status: 'unavailable', reason: 'no compositor midline signal; no geometry or canvas parity claim' };
          } else {
            try { assertBoxGeometry(pixels, size); }
            catch (error) {
              await writeFile(resolve(out, `${pane}-${theme}-${state}-failure.png`), Buffer.from(shot.data, 'base64'));
              error.message = `${context}: ${error.message}`; throw error;
            }
            geometryProof = { status: 'pass', size, negativeControls: geometryNegativeControls(pixels, size) };
          }
        }
        frames.push({ state, png: shot.data, observed: await observe(), pixels, ...measured, geometryProof,
          capture: { center, position } });
        delete report.activeCapture;
      };
      for (const [i, state] of ['unchecked', 'checked', 'mixed', 'disabled'].entries()) await capture(state, i);
      const click = async index => {
        const [x, y] = centers[index];
        await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
        for (const type of ['mousePressed', 'mouseReleased']) await cdp.send('Input.dispatchMouseEvent', {
          type, x, y, button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1,
        });
      };
      // A real click followed by reverse Tab produces visible keyboard focus.
      await click(1); await tab(true);
      assert.equal(await identity(), pane === 'webgpu' ? 'Checkbox: unchecked' : 0);
      await capture('focus-unchecked', 0);
      // Observe every phase, including settled browser defaults before keyup.
      // The old handler toggled once but let a repeat move internal focus in
      // full Chrome, which Headless Shell alone did not expose.
      const position = () => evaluate(cdp, `({ scrollX, scrollY,
        center: window.__check.api?.debug_focused_control_center(),
        canvas: document.querySelector('canvas')?.getBoundingClientRect().toJSON() })`);
      const spaceGesture = { before: await observe(), position: await position(), phases: [] };
      report.activeSpaceGesture = { pane, theme, gesture: spaceGesture };
      const checkSpace = async phase => {
        await pause();
        const observed = await observe(), currentPosition = await position();
        const previous = spaceGesture.phases.at(-1);
        spaceGesture.phases.push({ phase, focused: observed.focused, states: observed.states,
          changes: observed.changes, submissions: observed.submissions,
          event: observed.events.at(-1), position: currentPosition });
        assert.equal(observed.focused, pane === 'webgpu' ? 'Checkbox: checked' : 0, `${phase}: Space retains focus`);
        assert.deepEqual(currentPosition, spaceGesture.position, `${phase}: Space does not scroll or move the control`);
        // Native DOM/Radix controls commit Space on release; Canvas commits
        // on the first keydown. Preserve each backend's existing timing.
        if (pane !== 'webgpu') assert.equal(observed.states[0].checked, phase === 'keyup', `${phase}: only one activation`);
        if (pane === 'mikui') assert.equal(observed.changes, spaceGesture.before.changes + Number(phase === 'keyup'));
        if (pane === 'webgpu' && phase !== 'keyup') {
          const event = observed.events.at(-1);
          assert.equal(event.type, 'keydown');
          assert.equal(event.trusted, true);
          assert.equal(event.defaultPrevented, true, `${phase}: browser default prevented`);
        }
        if (pane === 'webgpu' && previous)
          assert.equal(observed.submissions, previous.submissions, `${phase}: no repeat/release redraw`);
      };
      await keyEvent('keyDown', ' ', 'Space', 32);
      await checkSpace('keydown');
      for (let i = 1; i <= 3; i++) {
        await keyEvent('keyDown', ' ', 'Space', 32, { autoRepeat: true });
        await checkSpace(`repeat-${i}`);
      }
      await keyEvent('keyUp', ' ', 'Space', 32);
      await checkSpace('keyup');
      delete report.activeSpaceGesture;
      delete spaceGesture.before.events;
      await capture('space-checked', 0);
      if (pane === 'webgpu') assert.equal(await identity(), 'Checkbox: checked');
      else assert.equal((await observe()).states[0].checked, true);
      await click(0); await capture('click-unchecked', 0);
      if (pane === 'webgpu') assert.equal(await identity(), 'Checkbox: unchecked');
      else assert.equal((await observe()).states[0].checked, false);
      await click(2); await capture('mixed-to-checked', 2);
      if (pane === 'webgpu') assert.equal(await identity(), 'Checkbox: checked');
      else { assert.equal((await observe()).states[2].checked, true); assert.equal((await observe()).states[2].mixed, false); }
      const beforeDisabled = await observe();
      await click(3); await capture('disabled-click', 3);
      const afterDisabled = await observe();
      assert.equal(afterDisabled.changes, beforeDisabled.changes, 'disabled click does not change state');
      if (pane !== 'webgpu') {
        assert.equal(afterDisabled.states[3].checked, false);
        assert.equal(afterDisabled.states[3].disabled, true);
        assert.equal(afterDisabled.states[3].focusVisible, false);
        // Four effective activations: checked off, Space on, click off, mixed on.
        if (pane === 'mikui') assert.equal(afterDisabled.changes, 4);
      }
      const disabledBefore = frames.find(f => f.state === 'disabled').pixels;
      const disabledAfter = frames.find(f => f.state === 'disabled-click').pixels;
      assert(disabledBefore.every((value, i) => Math.abs(value - disabledAfter[i]) <= 8),
        'disabled trusted click leaves the actual rendered Checkbox unchanged');
      assert(afterDisabled.events.length > 0 && afterDisabled.events.every(e => e.trusted), 'all input is trusted');
      assert(afterDisabled.events.some(e => e.type === 'keydown' && e.key === ' ' && e.repeat), 'repeat actually delivered');
      const sheet = await evaluate(cdp, `(${filmstrip})(${JSON.stringify(frames.map(({ state, png }) => ({ state, png })))})`, { awaitPromise: true });
      const name = `${pane}-${theme}.png`;
      const png = Buffer.from(sheet, 'base64');
      await writeFile(resolve(out, name), png);
      report.filmstripSha256 ??= {};
      report.filmstripSha256[name] = hash(png);
      let unrelatedSpace = null;
      if (pane === 'webgpu') {
        for (let i = 0; i < 100 && await identity() !== 'RadioGroup'; i++) await tab();
        assert.equal(await identity(), 'RadioGroup');
        await keyEvent('keyDown', ' ', 'Space', 32, { autoRepeat: true });
        unrelatedSpace = (await observe()).events.at(-1);
        assert.equal(unrelatedSpace.focusedBefore, 'RadioGroup');
        assert.equal(unrelatedSpace.trusted, true);
        assert.equal(unrelatedSpace.repeat, true);
        assert.equal(unrelatedSpace.defaultPrevented, false, 'unrelated control retains ordinary Space default');
        await keyEvent('keyUp', ' ', 'Space', 32);
      }
      return { pane, theme, lane, centers, spaceGesture, unrelatedSpace, inputEvents: afterDisabled.events, samples: frames.map(({ png, ...f }) => f) };
    });
    report.records.push(record); await save();
  }
  report.comparisons = report.records.filter(r => r.pane !== 'shadcn').map(r => {
    const ref = report.records.find(s => s.pane === 'shadcn' && s.theme === r.theme);
    return { pane: r.pane, theme: r.theme, states: r.samples.map((s, i) => {
      const a = s.pixels, b = ref.samples[i].pixels; let absoluteError = 0, mismatchedPixels = 0;
      for (let p = 0; p < a.length; p += 4) {
        let delta = 0;
        for (let c = 0; c < 3; c++) { const d = Math.abs(a[p+c] - b[p+c]); absoluteError += d; delta = Math.max(delta, d); }
        if (delta > 8) mismatchedPixels++;
      }
      const metrics = { meanAbsoluteRgbError: absoluteError / (40*40*3), mismatchedPixels };
      const available = s.geometry.horizontal && s.geometry.vertical;
      return { state: s.state, pixelEvidence: available ? 'measured' : 'unavailable',
        ...(available ? metrics : { meanAbsoluteRgbError: null, mismatchedPixels: null, rawCaptureDifference: metrics }) };
    }) };
  });
  if (process.env.CHECKBOX_GATE === '1') {
    for (const comparison of report.comparisons.filter(r => r.pane === 'mikui')) {
      for (const state of comparison.states) {
        assert(state.meanAbsoluteRgbError <= 0.2, `${comparison.theme}/${state.state}: DOM mean RGB error`);
        assert.equal(state.mismatchedPixels, 0, `${comparison.theme}/${state.state}: DOM pixels above 8-byte channel tolerance`);
      }
    }
    report.domVisualGate = 'pass';
  }
  // Pixels are only needed while comparing. Keep reviewable reports compact.
  for (const r of report.records) for (const s of r.samples) {
    delete s.pixels;
    delete s.observed.events;
  }
  const proofs = report.records.filter(r => r.pane === 'webgpu').flatMap(r => r.samples.slice(0, 4).map(s => s.geometryProof));
  report.canvasGeometryGate = proofs.length === 8 && proofs.every(p => p.status === 'pass') ? 'pass' : 'unavailable';
  if (report.geometryRequired) assert.equal(report.canvasGeometryGate, 'pass', 'required independent canvas geometry evidence');
  assert.deepEqual(await buildSources(), report.buildSourceSha256, 'Rust build sources stable throughout capture');
  report.status = 'complete'; await save(); console.log(JSON.stringify(report.comparisons, null, 2));
} catch (error) { report.failure = error.message.split('\n')[0]; await save(); throw error; }
finally { closeServer(); }
