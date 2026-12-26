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
import { existsSync, mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import { tmpdir } from 'node:os';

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

// Minimal CDP client — same shape as webgpu-smoke.mjs's own (duplicated
// rather than shared: both files are intentionally standalone/zero-dep).
class CdpClient {
  #ws; #nextId = 1; #pending = new Map();
  constructor(ws) {
    this.#ws = ws;
    ws.addEventListener('message', (event) => {
      const msg = JSON.parse(event.data);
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
  send(method, params = {}) {
    const id = this.#nextId++;
    return new Promise((resolve_, reject) => {
      this.#pending.set(id, { resolve: resolve_, reject });
      this.#ws.send(JSON.stringify({ id, method, params }));
    });
  }
  close() { this.#ws.close(); }
}

async function connectCdp(cdpPort, signal) {
  const list = await (await fetch(`http://127.0.0.1:${cdpPort}/json/list`, { signal })).json();
  const page = list.find((target) => target.type === 'page');
  if (!page) throw new Error(`no page target: ${JSON.stringify(list)}`);
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  const abort = () => ws.close();
  signal.addEventListener('abort', abort, { once: true });
  try {
    signal.throwIfAborted();
    await new Promise((resolve_, reject) => {
      ws.addEventListener('open', resolve_, { once: true });
      ws.addEventListener('error', () => reject(new Error('CDP WebSocket error')), { once: true });
      ws.addEventListener('close', () => reject(new Error('CDP WebSocket closed before opening')), { once: true });
    });
  } catch (error) {
    ws.close();
    throw error;
  } finally { signal.removeEventListener('abort', abort); }
  return new CdpClient(ws);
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

function readDevToolsPort(userDataDir) {
  const file = join(userDataDir, 'DevToolsActivePort');
  if (!existsSync(file)) return null;
  const parsed = Number(readFileSync(file, 'utf8').split('\n', 1)[0]);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
}

function raceTimeout(promise, ms, message) {
  let timer;
  const timeout = new Promise((_resolve, reject) => {
    timer = setTimeout(() => reject(new Error(message)), ms);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

async function waitForDevToolsPort(userDataDir, started, timeoutMs, checkChild) {
  const deadline = started + timeoutMs;
  while (Date.now() < deadline) {
    checkChild();
    const found = readDevToolsPort(userDataDir);
    if (found !== null) return found;
    await new Promise((r) => setTimeout(r, 50));
  }
  checkChild();
  throw new Error(`Chrome never wrote DevToolsActivePort within ${timeoutMs / 1000}s`);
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

// Launches Chrome on `url`, waits for `data-smoke="pass"` over real wall
// time (same rationale as webgpu-smoke.mjs's `dumpDomOnce`), then hands
// `withPage(cdp)` a live CDP session to drive before teardown.
export async function withPage(url, withPageFn, { coldStart = false, scrollbars = false } = {}) {
  const chrome = chromeBinary();
  const userDataDir = mkdtempSync(join(tmpdir(), 'mikui-measure-'));
  const args = [
    '--headless=new', '--no-first-run', '--no-default-browser-check',
    `--user-data-dir=${userDataDir}`, '--window-size=1280,800',
    '--force-device-scale-factor=1', ...(scrollbars ? [] : ['--hide-scrollbars']),
    '--remote-debugging-port=0', '--remote-allow-origins=*',
    ...EXTRA_CHROME_ARGS,
    url,
  ];
  const started = Date.now();
  // Ends the browser and removes the folder if this script goes first. It must
  // outlive us, so it has its own process group and, as the shell ends at once,
  // is no descendant of ours. The pipe is not its stdin here: Node closes that
  // one when the shell ends.
  const watcher = spawn('/bin/sh', ['-c', '"$0" "$1" "$2" <&3 3<&- &',
    process.execPath, join(here, 'browser-watcher.mjs'), userDataDir],
    { detached: true, stdio: ['ignore', 'ignore', 'ignore', 'pipe'] });
  const lifeline = watcher.stdio[3];
  watcher.on('error', error => { console.error(`browser watcher: ${error.message}`); });
  lifeline.on('error', () => {});
  watcher.unref();
  lifeline.unref();
  // Drain stderr, retaining only a bounded tail. Ignore unused stdout so a
  // noisy browser cannot block on a full pipe before opening DevTools.
  const child = spawn(chrome, args, { stdio: ['ignore', 'ignore', 'pipe'] });
  if (child.pid) lifeline.write(String(child.pid));
  const stderrLimit = 16 * 1024;
  let stderr = Buffer.alloc(0), stderrBytes = 0, launchError;
  child.stderr.on('data', chunk => {
    stderrBytes += chunk.length;
    stderr = Buffer.concat([stderr, chunk]).subarray(-stderrLimit);
  });
  child.on('error', error => { launchError = error; });
  // close also fires after a failed spawn (which has no exit event).
  const closed = new Promise(done => child.once('close', done));
  const stopped = new Promise(done => {
    child.once('exit', done);
    child.once('error', done);
  });
  const checkChild = () => {
    if (launchError) throw new Error(`Chrome spawn failed: ${launchError.message}`);
    if (child.exitCode !== null || child.signalCode !== null) throw new Error('Chrome exited before CDP was ready');
  };
  const diagnostics = () => `Chrome ${JSON.stringify(chrome)} ${JSON.stringify(args)}\n` +
    `elapsed=${Date.now() - started}ms pid=${child.pid ?? '(none)'} exitCode=${child.exitCode} signal=${child.signalCode}\n` +
    `stderr${stderrBytes > stderrLimit ? ` (last ${stderrLimit} of ${stderrBytes} bytes)` : ''}:\n${stderr.toString('utf8') || '(empty)'}`;
  const deadline = Date.now() + REAL_WAIT_MS;
  let cdp;
  try {
    const connection = new AbortController();
    try {
      // A cold Linux launch can take over 10s to publish the port. Keep
      // waiting on the same child without resetting the page deadline.
      const cdpPort = await waitForDevToolsPort(userDataDir, started, coldStart ? 20000 : 10000, checkChild);
      cdp = await raceTimeout(Promise.race([
        connectCdp(cdpPort, connection.signal),
        stopped.then(() => { checkChild(); throw new Error('Chrome stopped before CDP was ready'); }),
      ]), 10000, 'could not open a CDP WebSocket within 10s');
    } catch (error) {
      connection.abort();
      // A broken CDP socket can precede Node's exit/close events. Allow a
      // bounded drain of process status and stderr before taking the snapshot.
      await raceTimeout(closed, 100, 'diagnostic drain timed out').catch(() => {});
      try { checkChild(); } catch (childError) { error = childError; }
      throw new Error(`${error.message}\n${diagnostics()}`, { cause: error });
    } finally { connection.abort(); }
    let state = null;
    while (Date.now() < deadline) {
      try {
        state = await raceTimeout(
          evaluate(cdp, "document.documentElement.getAttribute('data-smoke')"), 5000,
          'data-smoke poll timed out',
        );
      } catch { state = null; }
      if (state !== null) break;
      await new Promise((r) => setTimeout(r, 150));
    }
    if (state !== 'pass') {
      throw new Error(`${url}: data-smoke never reached "pass" (got ${state ?? '(none)'})\n${diagnostics()}`);
    }
    await new Promise((r) => setTimeout(r, SETTLE_MS));
    return await withPageFn(cdp);
  } finally {
    try {
      // Let Chrome release its GPU/profile through CDP before falling back
      // to OS signals (which some restricted local runners disallow).
      if (cdp) {
        try { await raceTimeout(cdp.send('Browser.close'), 5000, 'browser close timed out'); } catch { /* signal fallback below */ }
        if (child.exitCode === null && child.signalCode === null) {
          await new Promise(resolveExit => {
            const timer = setTimeout(resolveExit, 5000);
            child.once('exit', () => { clearTimeout(timer); resolveExit(); });
          });
        }
      }
      cdp?.close();
      if (child.pid && child.exitCode === null && child.signalCode === null) {
        child.kill();
        const forceKill = setTimeout(() => child.kill('SIGKILL'), 3000);
        try { await raceTimeout(stopped, 5000, `Chrome did not exit after signals\n${diagnostics()}`); }
        finally { clearTimeout(forceKill); }
      }
    } finally {
      // exit does not imply close: a descendant can retain Chrome's stderr.
      // Bound the final drain, then release our pipe without signalling any
      // descendant or process group. Cleanup also runs after a signal timeout.
      try { await raceTimeout(closed, 1000, 'Chrome stderr drain timed out'); }
      catch {
        child.stderr.destroy();
        child.unref();
      }
      finally {
        for (let attempt = 1; ; attempt++) {
          try { rmSync(userDataDir, { recursive: true, force: true }); break; } catch (err) {
            if ((err.code !== 'ENOTEMPTY' && err.code !== 'EBUSY') || attempt >= 10) throw err;
            await new Promise((r) => setTimeout(r, 200));
          }
        }
        // Not reached if the clean-up above failed: the watcher then finishes
        // it when this script ends.
        lifeline.end();
      }
    }
  }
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
