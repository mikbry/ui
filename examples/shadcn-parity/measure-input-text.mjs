// #534 (follow-up to #532): re-measures the Input field's rendered text
// against shadcn's real DOM reference in BOTH themes, and quantifies the
// ~2px run-width delta #532 flagged but never explained (its own pixel
// measurements only touched ink start column + baseline Y, never
// glyph-advance/run-width math).
//
// Targets the Input row's second field (fixed value
// "disabled@example.com", present regardless of `?focus=`) on both
// webgpu.html (the WebGPU canvas pane) and shadcn.html (the DOM
// reference), at {light, dark}.
//
// Why not capture.mjs: that script passes `--disable-gpu`, which sends
// webgpu.html straight to its no-WebGPU fallback message (see that page's
// own feature-detect). Why not an absolute luma threshold (what #532's own
// ad hoc investigation script used): dark theme's own background sits near
// luma zero too — the same region a light-theme-tuned threshold calls
// "background" — so it can't separate ink from background in dark theme.
// This instead samples each screenshot's OWN interior background pixels
// directly (a strip just inside the box's right edge, clear of the fixed
// ~140px-wide text run) and classifies ink as "far enough from that
// sample", which is correct in either theme by construction.
//
// Screenshots come from a real `Page.captureScreenshot` over CDP, after a
// real wall-clock wait for `data-smoke="pass"` — the same pattern
// webgpu-smoke.mjs already uses and documents (a virtual-time budget can't
// substitute for real time during async GPU-adapter negotiation). The PNG
// is decoded back inside the very same page via a plain `<img>` +
// `<canvas>` 2D `getImageData` round trip: an ordinary image decode, not a
// live WebGPU surface readback (the thing webgpu-smoke.mjs's own doc
// comment found unreliable).
//
// Run `./build.sh` first (pkg/, pkg-canvas/, dist/shadcn.css). Usage:
//   node measure-input-text.mjs
import { createServer } from 'node:http';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { raceTimeout, startBrowser } from './start-browser.mjs';

const here = resolve(fileURLToPath(import.meta.url), '..');
const INPUT_TEXT = 'disabled@example.com';

const MIME = {
  '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript',
  '.mjs': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json',
  // #1303: an SVG served as octet-stream does not load as an image.
  '.svg': 'image/svg+xml', '.png': 'image/png', '.jpg': 'image/jpeg',
};

for (const required of ['pkg-canvas/shadcn_parity.js', 'dist/shadcn.css']) {
  if (!existsSync(join(here, required))) {
    throw new Error(`Missing ${required} — run ./build.sh first.`);
  }
}

function chromeBinary() {
  if (process.env.CHROME_BIN) return process.env.CHROME_BIN;
  return process.platform === 'darwin'
    ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
    : 'google-chrome';
}

const EXTRA_CHROME_ARGS = (process.env.CHROME_EXTRA_ARGS ?? '').split(/\s+/).filter(Boolean);

export const served = {};
const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost');
    const path = decodeURIComponent(url.pathname);
    const file = join(here, path);
    if (!file.startsWith(here)) { res.writeHead(403); res.end(); return; }
    const body = await readFile(file);
    // #276: digest of every byte actually sent, per request path, so a run can
    // prove what was served matches the hashed bundle.
    (served[path] ??= new Set()).add(createHash('sha256').update(body).digest('hex'));
    res.writeHead(200, { 'Content-Type': MIME[extname(file)] ?? 'application/octet-stream' });
    res.end(body);
  } catch {
    res.writeHead(404);
    res.end('not found');
  }
});
await new Promise((done) => server.listen(Number(process.env.PARITY_PORT ?? 0), '127.0.0.1', done));
export const port = server.address().port;
export function closeServer() { server.close(); }

// Minimal CDP client, the same shape as webgpu-smoke.mjs's own.
class CdpClient {
  #ws; #nextId = 1; #pending = new Map(); #lost = null;
  constructor(ws) {
    this.#ws = ws;
    // Nothing answers after these: without them a script waits for ever.
    ws.addEventListener('close', () => this.#lose('the browser closed the connection'));
    ws.addEventListener('message', (event) => {
      const msg = JSON.parse(event.data);
      if (msg.method === 'Inspector.targetCrashed') return this.#lose('the page crashed');
      const pending = this.#pending.get(msg.id);
      if (!pending) return;
      this.#pending.delete(msg.id);
      if (msg.error) pending.reject(new Error(msg.error.message));
      else pending.resolve(msg.result);
    });
  }
  on(method, callback) {
    const listener = event => {
      const message = JSON.parse(event.data);
      if (message.method === method) callback(message.params);
    };
    this.#ws.addEventListener('message', listener);
    return () => this.#ws.removeEventListener('message', listener);
  }
  #lose(reason) {
    this.#lost ??= reason;
    for (const { reject, method } of this.#pending.values()) reject(new Error(`${method}: ${reason}`));
    this.#pending.clear();
  }
  send(method, params = {}) {
    const id = this.#nextId++;
    return new Promise((resolve_, reject) => {
      if (this.#lost) return reject(new Error(`${method}: ${this.#lost}`));
      this.#pending.set(id, { resolve: resolve_, reject, method });
      this.#ws.send(JSON.stringify({ id, method, params }));
    });
  }
  close() { this.#ws.close(); }
}

export async function evaluate(cdp, expression, { awaitPromise = false } = {}) {
  const { result, exceptionDetails } = await cdp.send('Runtime.evaluate', {
    expression, returnByValue: true, awaitPromise,
  });
  if (exceptionDetails) {
    const detail = exceptionDetails.exception?.description ?? exceptionDetails.exception?.value;
    throw new Error(detail ? `${exceptionDetails.text}: ${detail}` : exceptionDetails.text);
  }
  return result.value;
}

const REAL_WAIT_MS = Number(process.env.WEBGPU_SMOKE_REAL_WAIT_MS ?? 30000);
const SETTLE_MS = 500;

// A locale switch replaces the Mik/ui document. The JS module can be
// importable while its WebAssembly exports are still uninitialized. Use the
// startup budget for navigation and keep the interaction deadlines separate.
export async function waitForPaneReload(cdp, previousOrigin, language) {
  const deadline = Date.now() + REAL_WAIT_MS;
  let last;
  do {
    try {
      last = await raceTimeout(evaluate(cdp, `({
        origin: performance.timeOrigin,
        language: new URLSearchParams(location.search).get('lang'),
        smoke: document.documentElement?.dataset.smoke,
      })`), Math.max(1, deadline - Date.now()), 'pane reload timed out');
    } catch (error) {
      // Navigation can destroy the old execution context between probes.
      if (!/context.*destroyed|cannot find context|navigated or closed/i.test(error.message)) throw error;
      last = null;
    }
    if (last && last.origin !== previousOrigin && last.smoke) {
      if (last.smoke !== 'pass' || (language && last.language !== language))
        throw new Error(`Unexpected pane after reload (expected ${language ?? 'same locale'}): ${JSON.stringify(last)}`);
      return;
    }
    await new Promise(resolve => setTimeout(resolve, 50));
  } while (Date.now() < deadline);
  throw new Error(`Pane did not finish reloading in ${REAL_WAIT_MS}ms: ${JSON.stringify(last)}`);
}

// Added to the page before it loads: notes what its first WebGPU adapter request
// gives, 'pending', 'given' or 'none', and passes everything through. About 1 in
// 40 new browsers gives none at first and one 1.5 s later (#1378). It takes
// itself off `GPU.prototype` at that first request.
const ADAPTER_NOTE = "Symbol.for('mikui.firstAdapter')";
export const NOTE_FIRST_ADAPTER = `if (globalThis.GPU) (() => {
  const original = GPU.prototype.requestAdapter;
  let asked = false;
  const noting = new Proxy(original, {
    apply(target, self, args) {
      const answer = Reflect.apply(target, self, args);
      if (asked) return answer;
      asked = true;
      // Only if nobody has put their own over this one.
      if (GPU.prototype.requestAdapter === noting) GPU.prototype.requestAdapter = target;
      const note = value => { globalThis[${ADAPTER_NOTE}] = value; };
      note('pending');
      // The page gets the same promise. This is heard before the page is, so the
      // note is there when the page acts on the answer.
      answer.then(adapter => note(adapter ? 'given' : 'none'), () => note('none'));
      return answer;
    },
  });
  GPU.prototype.requestAdapter = noting;
})();`;

const NO_ADAPTER = Symbol('no adapter at the first request');

// Launches Chrome on `url`, waits for `data-smoke="pass"` over real wall
// time (same rationale as webgpu-smoke.mjs's `dumpDomOnce`), then hands
// `withPage(cdp)` a live CDP session to drive before teardown.
// `scale` is the screen's own, so that boxes are placed as on such a screen: an
// emulated one puts them on whole CSS pixels.
// A browser whose page got no adapter at its first request is replaced, once,
// before `withPageFn` runs; `before` is then called again for the new one.
export async function withPage(url, withPageFn, options) {
  const result = await onePage(url, withPageFn, options, true);
  if (result !== NO_ADAPTER) return result;
  console.error('no WebGPU adapter at the first request: one new browser');
  return onePage(url, withPageFn, options, false);
}

// One browser. With `replaceable` it resolves to `NO_ADAPTER`, its browser
// stopped, instead of going on with a page that got none.
async function onePage(url, withPageFn, { coldStart = false, scrollbars = false, scale = 1, args = [], before } = {}, replaceable) {
  const browser = await startBrowser({
    chrome: chromeBinary(),
    args: [
      '--headless=new', '--no-first-run', '--no-default-browser-check',
      '--window-size=1280,800',
      `--force-device-scale-factor=${scale}`, ...(scrollbars ? [] : ['--hide-scrollbars']),
      '--remote-debugging-port=0', '--remote-allow-origins=*',
      ...EXTRA_CHROME_ARGS,
      ...args,
    ],
    // A cold Linux launch can take over 10s to publish the port.
    portMs: coldStart ? 20000 : 10000,
    prefix: join(tmpdir(), 'mikui-measure-'),
  });
  // A slow start takes no time from the page.
  const deadline = Date.now() + REAL_WAIT_MS;
  const cdp = new CdpClient(browser.ws);
  try {
    // Says when the page crashes.
    await raceTimeout(cdp.send('Inspector.enable'), REAL_WAIT_MS, 'the empty page does not answer');
    // Ahead of `before`, so that what that adds to the page is outside of it.
    // Chrome runs an added script only while `Page` is enabled.
    if (replaceable) await raceTimeout(cdp.send('Page.enable'), REAL_WAIT_MS, 'the empty page does not answer');
    const noted = replaceable
      ? await raceTimeout(cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: NOTE_FIRST_ADAPTER }),
        REAL_WAIT_MS, 'the empty page takes no script')
      : null;
    // What the page has to find when it loads, so that it loads only once.
    await before?.(cdp);
    const { errorText } = await raceTimeout(cdp.send('Page.navigate', { url }), REAL_WAIT_MS, `${url}: navigation timed out`);
    if (errorText) throw new Error(`${url}: ${errorText}`);
    let state = null, adapter = null;
    while (Date.now() < deadline) {
      try {
        [state, adapter] = await raceTimeout(
          evaluate(cdp, `[document.documentElement.getAttribute('data-smoke'), globalThis[${ADAPTER_NOTE}]]`), 5000,
          'data-smoke poll timed out',
        );
      } catch { state = null; }
      // A page that says its result ahead of the answer waits for that too.
      if ((replaceable && adapter === 'none') || (state !== null && adapter !== 'pending')) break;
      await new Promise((r) => setTimeout(r, 150));
    }
    // A page that asks only after its result gets until it is settled.
    if (state === 'pass' && adapter !== 'none') {
      await new Promise((r) => setTimeout(r, SETTLE_MS));
      if (replaceable) {
        // No answer is nothing new: a busy page does not fail here.
        try { adapter = await raceTimeout(evaluate(cdp, `globalThis[${ADAPTER_NOTE}]`), 5000, 'note read timed out'); }
        catch { /* As read before. */ }
      }
    }
    if (!(replaceable && adapter === 'none')) {
      if (state !== 'pass') {
        throw new Error(`${url}: data-smoke never reached "pass" (got ${state ?? '(none)'})\n${browser.diagnostics()}`);
      }
      // Gone for the loads that a check starts itself.
      if (noted) {
        await cdp.send('Page.removeScriptToEvaluateOnNewDocument', { identifier: noted.identifier });
        // As the caller had it, which without `before` is not enabled. A `before`
        // has its own scripts there, which would go with it.
        if (!before) await cdp.send('Page.disable');
      }
      return await withPageFn(cdp);
    }
  } finally {
    await browser.stop(() => cdp.send('Browser.close'));
  }
  // As for a second start: none beside a browser that is still there.
  if (browser.child.exitCode === null && browser.child.signalCode === null) {
    throw new Error(`${url}: the browser without a WebGPU adapter could not be stopped`);
  }
  return NO_ADAPTER;
}

// In-page analysis: decodes a base64 PNG (an already-captured screenshot,
// not a live WebGPU readback) via <img>+<canvas> 2D, then separates ink
// from background within `crop` (CSS px, DPR 1) by diffing every pixel
// against the mode color of a background-only strip just inside the
// crop's own right edge. Returns the ink bounding box, in `crop`-relative
// coordinates, or null if no pixel differs enough to count as ink.
const ANALYZE_SOURCE = `
async function __measureInk(pngBase64, crop) {
  const img = new Image();
  const loaded = new Promise((res, rej) => { img.onload = res; img.onerror = rej; });
  img.src = 'data:image/png;base64,' + pngBase64;
  await loaded;
  const full = document.createElement('canvas');
  full.width = img.naturalWidth;
  full.height = img.naturalHeight;
  const fullCtx = full.getContext('2d', { willReadFrequently: true });
  fullCtx.drawImage(img, 0, 0);
  const { left, top, width, height } = crop;
  const data = fullCtx.getImageData(left, top, width, height).data;

  // Interior-only scan: insets 3px from every edge of \`crop\` to stay
  // clear of the box's own 1px border + antialiasing fuzz (border color
  // differs from the fill and would otherwise read as "ink" at x=0).
  const INSET = 3;
  const bgStripX0 = Math.max(INSET, width - 30);
  const bgStripX1 = width - INSET;
  const counts = new Map();
  for (let y = INSET; y < height - INSET; y++) {
    for (let x = bgStripX0; x < bgStripX1; x++) {
      const i = (y * width + x) * 4;
      const key = (data[i] << 16) | (data[i + 1] << 8) | data[i + 2];
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
  }
  let bgKey = 0, bgCount = -1;
  for (const [key, count] of counts) {
    if (count > bgCount) { bgKey = key; bgCount = count; }
  }
  const br = (bgKey >> 16) & 0xff, bg = (bgKey >> 8) & 0xff, bb = bgKey & 0xff;

  const THRESH = 24;
  let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
  for (let y = INSET; y < height - INSET; y++) {
    for (let x = INSET; x < width - INSET; x++) {
      const i = (y * width + x) * 4;
      const d = Math.max(Math.abs(data[i] - br), Math.abs(data[i + 1] - bg), Math.abs(data[i + 2] - bb));
      if (d > THRESH) {
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
      }
    }
  }
  if (!Number.isFinite(minX)) return { background: [br, bg, bb], ink: null };
  return {
    background: [br, bg, bb],
    ink: { minX, maxX, minY, maxY, width: maxX - minX + 1, height: maxY - minY + 1 },
  };
}
`;

async function measureInkOnPage(cdp, crop) {
  const shot = await cdp.send('Page.captureScreenshot', { format: 'png' });
  await evaluate(cdp, ANALYZE_SOURCE);
  return evaluate(
    cdp,
    `__measureInk(${JSON.stringify(shot.data)}, ${JSON.stringify(crop)})`,
    { awaitPromise: true },
  );
}

// shadcn.html's own box geometry is this script's single source of truth
// for `crop` — both panes share the same body padding / row layout (the
// parity fixture's entire premise), so the DOM's own rect is a valid crop
// for the canvas screenshot too; that shared assumption is itself part of
// what each theme's horizontal-start comparison below checks.
async function shadcnFieldMeasurements(theme) {
  return withPage(`http://127.0.0.1:${port}/shadcn.html?theme=${theme}`, async (cdp) => {
    const rect = await evaluate(cdp, `
      (() => {
        const el = document.querySelector('.parity-input-disabled');
        const r = el.getBoundingClientRect();
        const cs = getComputedStyle(el);
        return { left: r.left, top: r.top, width: r.width, height: r.height, font: cs.font };
      })()
    `);
    const crop = { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
    const ink = await measureInkOnPage(cdp, crop);
    const measureText = await evaluate(cdp, `
      (() => {
        const c = document.createElement('canvas');
        const ctx = c.getContext('2d');
        ctx.font = ${JSON.stringify(rect.font)};
        ctx.fontKerning = 'normal';
        const kerned = ctx.measureText(${JSON.stringify(INPUT_TEXT)}).width;
        ctx.fontKerning = 'none';
        const unkerned = ctx.measureText(${JSON.stringify(INPUT_TEXT)}).width;
        return { kerned, unkerned };
      })()
    `);
    return { theme, rect, crop, ...ink, measureText };
  });
}

async function webgpuFieldMeasurements(theme, crop) {
  return withPage(`http://127.0.0.1:${port}/webgpu.html?theme=${theme}`, async (cdp) => {
    const ink = await measureInkOnPage(cdp, crop);
    return { theme, crop, ...ink };
  });
}

function fmtInk(label, m) {
  if (!m.ink) {
    console.log(`  ${label}: no ink detected (background=${m.background})`);
    return;
  }
  console.log(
    `  ${label}: ink x=[${m.ink.minX},${m.ink.maxX}] y=[${m.ink.minY},${m.ink.maxY}] ` +
    `run-width=${m.ink.width}px vertical-span=${m.ink.height}px background=rgb(${m.background})`,
  );
}

// Reused by measure-focus-ring.mjs; importing must not run this survey.
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
try {
  const chrome = chromeBinary();
  console.log(`Using ${execFileSync(chrome, ['--version'], { encoding: 'utf8' }).trim()}\n`);

  for (const theme of ['light', 'dark']) {
    console.log(`=== theme=${theme} ===`);
    const shadcn = await shadcnFieldMeasurements(theme);
    const webgpu = await webgpuFieldMeasurements(theme, shadcn.crop);
    fmtInk('shadcn (DOM reference)', shadcn);
    fmtInk('webgpu (canvas pane)  ', webgpu);
    if (shadcn.ink && webgpu.ink) {
      console.log(
        `  run-width delta (webgpu - shadcn): ${(webgpu.ink.width - shadcn.ink.width).toFixed(1)}px`,
      );
      console.log(
        `  ink-start-x delta (webgpu - shadcn): ${(webgpu.ink.minX - shadcn.ink.minX).toFixed(1)}px`,
      );
      console.log(
        `  ink-top-y delta (webgpu - shadcn): ${(webgpu.ink.minY - shadcn.ink.minY).toFixed(1)}px`,
      );
    }
    console.log(
      `  shadcn canvas2D measureText("${INPUT_TEXT}"): kerned=${shadcn.measureText.kerned.toFixed(2)}px ` +
      `unkerned=${shadcn.measureText.unkerned.toFixed(2)}px ` +
      `(kerning closes up ${(shadcn.measureText.unkerned - shadcn.measureText.kerned).toFixed(2)}px)`,
    );
    console.log();
  }
} finally {
  server.close();
}
}
