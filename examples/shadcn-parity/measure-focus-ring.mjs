// #461: real-time, transition-enabled DOM vs WebGPU focus recapture.
// Reuses #534's zero-dependency HTTP/CDP harness, not ?computed=1 (which
// disables transitions). Each screenshot has an observed time bracket;
// requested delays are never represented as exact presentation timestamps.
import { mkdir, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { execFileSync } from 'node:child_process';
import { port, withPage, evaluate, closeServer } from './measure-input-text.mjs';

const out = resolve(process.env.FOCUS_CAPTURE_OUT ??
  fileURLToPath(new URL('../../target/focus-ring-461/', import.meta.url)));
const pause = (ms) => new Promise((done) => setTimeout(done, ms));
const results = [];
await mkdir(out, { recursive: true });

// Decode actual compositor PNGs, never read back the live WebGPU canvas.
// One contact sheet per condition keeps the evidence small. Samples use
// the straight top edge, away from text, caret, rounded corners and shadow.
const analyze = async (frames, rect) => {
  const sheet = document.createElement('canvas');
  const w = Math.ceil(rect.width) + 12, h = Math.ceil(rect.height) + 32;
  sheet.width = w * Math.min(4, frames.length);
  sheet.height = h * Math.ceil(frames.length / 4);
  const ctx = sheet.getContext('2d');
  ctx.fillStyle = '#888'; ctx.fillRect(0, 0, sheet.width, sheet.height);
  const samples = [];
  for (let i = 0; i < frames.length; i++) {
    const frame = frames[i];
    const img = new Image();
    img.src = 'data:image/png;base64,' + frame.data;
    await img.decode();
    const full = document.createElement('canvas');
    full.width = img.naturalWidth; full.height = img.naturalHeight;
    const fc = full.getContext('2d', { willReadFrequently: true });
    fc.drawImage(img, 0, 0);
    const pixel = (dy) => Array.from(fc.getImageData(
      Math.round(rect.left + rect.width / 2), Math.floor(rect.top) + dy, 1, 1,
    ).data);
    samples.push({ requestedDelayMs: frame.requestedDelayMs, elapsedBracketMs: frame.elapsedBracketMs,
      focusDispatchMs: frame.focusDispatchMs,
      ring: pixel(-2), border: pixel(0), background: pixel(-5),
      imageSize: [img.naturalWidth, img.naturalHeight] });
    const x = (i % 4) * w, y = Math.floor(i / 4) * h;
    ctx.drawImage(img, rect.left - 6, rect.top - 6, w, h - 20, x, y, w, h - 20);
    ctx.font = '12px monospace'; ctx.fillStyle = '#000';
    ctx.fillText(frame.elapsedBracketMs.map(t => t.toFixed(0)).join('..') + ' ms', x + 5, y + h - 5);
  }
  return { samples, png: sheet.toDataURL('image/png').split(',')[1] };
};

try {
  for (const theme of ['light', 'dark']) {
    let domRect;
    for (const reduced of [false, true]) {
      for (const pane of ['shadcn', 'webgpu']) {
        const label = `${pane}-${theme}-${reduced ? 'reduced' : 'normal'}`;
        console.log(`Capturing ${label}`);
        const record = await withPage(
          `http://127.0.0.1:${port}/${pane}.html?theme=${theme}&focusCapture=1`,
          async (cdp) => {
            await cdp.send('Page.enable');
            await cdp.send('Emulation.setEmulatedMedia', {
              features: [{ name: 'prefers-reduced-motion', value: reduced ? 'reduce' : 'no-preference' }],
            });
            const setup = await evaluate(cdp, `
              (async () => {
                Error.stackTraceLimit = 50;
                await document.fonts.ready;
                const canvasPane = ${pane === 'webgpu'};
                window.__focusCapture = { styles: [] };
                const state = window.__focusCapture;
                const errors = [];
                window.addEventListener('error', event => errors.push(event.error?.stack ?? event.message));
                const checkErrors = () => { if (errors.length) throw Error(errors.join(String.fromCharCode(10))); };
                if (window.GPUDevice) {
                  const createBuffer = GPUDevice.prototype.createBuffer;
                  GPUDevice.prototype.createBuffer = function(desc) {
                    try { return createBuffer.call(this, desc); }
                    catch (e) { errors.push('GPUDevice.createBuffer ' + JSON.stringify(desc) + ': ' + e); throw e; }
                  };
                }
                if (canvasPane) {
                  state.api = await import('./pkg-canvas/shadcn_parity.js');
                  state.reduced = state.api.set_focus_capture_reduced_motion(${reduced});
                  state.el = document.querySelector('canvas');
                  state.key = (shiftKey = false) => {
                    state.el.dispatchEvent(new KeyboardEvent('keydown', {
                      key: 'Tab', code: 'Tab', bubbles: true, cancelable: true, shiftKey,
                    }));
                    checkErrors();
                  };
                  state.el.focus();
                  checkErrors();
                  for (let i = 0; i < 40 && state.api.debug_focused_control() !== 'TextField: Keyboard focus'; i++) state.key();
                  if (state.api.debug_focused_control() !== 'TextField: Keyboard focus') throw Error('target not reached');
                  state.center = state.api.debug_focused_control_center();
                  state.key(true); // preceding invalid field; target is now idle
                } else {
                  state.el = document.querySelector('#input-focus-target');
                  state.el.blur();
                }
                const cs = getComputedStyle(state.el);
                const r = state.el.getBoundingClientRect();
                return {
                  rect: { left: r.left, top: r.top, width: r.width, height: r.height },
                  center: state.center, reducedRuntime: state.reduced ?? null,
                  reducedMedia: matchMedia('(prefers-reduced-motion: reduce)').matches,
                  font: cs.font, latoLoaded: document.fonts.check('14px Lato'),
                  slugFont: document.documentElement.dataset.hasSlugFont ?? null,
                  slugBytes: document.documentElement.dataset.lastFrameSlugBytes ?? null,
                  transitionProperty: cs.transitionProperty, transitionDuration: cs.transitionDuration,
                  transitionTimingFunction: cs.transitionTimingFunction,
                };
              })()
            `, { awaitPromise: true });
            if (pane === 'shadcn') domRect = setup.rect;
            const rect = pane === 'shadcn' ? domRect : {
              left: setup.center[0] - domRect.width / 2,
              top: setup.center[1] - domRect.height / 2,
              width: domRect.width, height: domRect.height,
            };
            const frames = [];
            const traces = [];
            for (const requestedDelayMs of [-1, 0, 50, 100, 150, 250]) {
              // Independent focus trial per screenshot: a slow previous
              // capture cannot consume the next trial's transition window.
              await evaluate(cdp, `(() => {
                const s = window.__focusCapture;
                if (s.api && s.api.debug_focused_control() === 'TextField: Keyboard focus') s.key(true);
                if (!s.api) s.el.blur();
              })()`);
              await pause(400);
              const focus = requestedDelayMs < 0 ? null : await evaluate(cdp, `
              (() => {
                const s = window.__focusCapture;
                s.styles = [];
                s.origin = performance.timeOrigin + performance.now();
                if (s.key) s.key(); else s.el.focus();
                s.dispatchEnd = performance.timeOrigin + performance.now();
                const sample = () => {
                  const cs = getComputedStyle(s.el);
                  s.styles.push({ elapsedMs: performance.timeOrigin + performance.now() - s.origin,
                    border: cs.borderTopColor, shadow: cs.boxShadow,
                    transitions: s.el.getAnimations().map(a => ({ currentTime: a.currentTime,
                      timing: a.effect.getComputedTiming() })) });
                  if (performance.timeOrigin + performance.now() - s.origin < 350) requestAnimationFrame(sample);
                };
                if (!s.api) requestAnimationFrame(sample);
                const focused = s.api ? s.api.debug_focused_control() :
                  (document.activeElement === s.el && s.el.matches(':focus-visible'));
                if (s.api ? focused !== 'TextField: Keyboard focus' : focused !== true) throw Error('focus failed');
                return { origin: s.origin, dispatchEnd: s.dispatchEnd, focused };
              })()
            `);
              if (requestedDelayMs > 0) await pause(requestedDelayMs);
              const clock = () => evaluate(cdp, 'performance.timeOrigin + performance.now()');
              const start = await clock();
              const shot = await cdp.send('Page.captureScreenshot', { format: 'png' });
              const end = await clock();
              frames.push({ data: shot.data, requestedDelayMs,
                elapsedBracketMs: focus ? [start - focus.origin, end - focus.origin] : [-1, -1],
                focusDispatchMs: focus ? focus.dispatchEnd - focus.origin : null });
              // Complete the DOM trace before resetting the next trial.
              await pause(400);
              if (requestedDelayMs === 0) traces.push({ requestedDelayMs, focused: focus.focused,
                styles: await evaluate(cdp, 'window.__focusCapture.styles') });
            }
            const measured = await evaluate(cdp,
              `(${analyze.toString()})(${JSON.stringify(frames)}, ${JSON.stringify(rect)})`,
              { awaitPromise: true });
            await writeFile(resolve(out, `${label}.png`), Buffer.from(measured.png, 'base64'));
            return { label, theme, reduced, pane, setup, rect,
              samples: measured.samples, traces };
          },
        ).catch(error => {
          console.error(`${label}: ${error.message.slice(0, 1000)}`);
          process.exitCode = 1;
          return { label, theme, reduced, pane, failure: error.message.slice(0, 6000) };
        });
        results.push(record);
      }
    }
  }
} finally {
  closeServer();
  // Persist partial results too: a WebGPU failure must not look like parity.
  await writeFile(resolve(out, 'measurements.json'), JSON.stringify({
    commit: process.env.FOCUS_CAPTURE_COMMIT ?? execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim(),
    capturedAt: new Date().toISOString(),
    chrome: process.env.CHROME_BIN ? execFileSync(process.env.CHROME_BIN, ['--version'], { encoding: 'utf8' }).trim() : 'platform default',
    chromeArgs: process.env.CHROME_EXTRA_ARGS ?? '',
    method: 'CDP PNG screenshots; independent focus trials at requested delays; page-clock brackets around capture; DPR 1',
    limitations: [
      'Capture brackets bound the CDP request, not exact GPU presentation time; the compositor can show an older submitted frame.',
      'Canvas crop dimensions use DOM field size and exported canvas layout center; no full geometry or glyph parity claim.',
      'Programmatic DOM focus and dispatched canvas Tab, not trusted keyboard input.',
      'CSS media emulation and runtime reduced-motion switch are distinct; no automatic OS preference mapping is assumed.',
    ], results,
  }, null, 2) + '\n');
}
