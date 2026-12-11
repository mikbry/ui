// #534: verifies `crates/web/styles.css`'s new `:where(.dark) { color-scheme:
// dark }` rule actually changes the browser's native UI chrome, not just
// that the declaration is present in the stylesheet. Native text-selection
// color is the UA behavior `color-scheme` controls that's easiest to
// observe pixel-for-pixel: this selects a real text node on `mikui.html`
// (the DOM pane) via `window.getSelection()`, screenshots the result, and
// samples the selection-highlight pixel color in both themes — confirming
// they differ (not just that `getComputedStyle(...).colorScheme` reports a
// different string).
//
// Run `./build.sh` first (pkg/, dist/shadcn.css). Usage:
//   node verify-color-scheme.mjs
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { existsSync, mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import { tmpdir } from 'node:os';

const here = resolve(fileURLToPath(import.meta.url), '..');

const MIME = {
  '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript',
  '.mjs': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json',
};

for (const required of ['pkg/shadcn_parity.js', 'dist/shadcn.css']) {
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

const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost');
    const file = join(here, decodeURIComponent(url.pathname));
    if (!file.startsWith(here)) { res.writeHead(403); res.end(); return; }
    const body = await readFile(file);
    res.writeHead(200, { 'Content-Type': MIME[extname(file)] ?? 'application/octet-stream' });
    res.end(body);
  } catch {
    res.writeHead(404);
    res.end('not found');
  }
});
await new Promise((done) => server.listen(0, '127.0.0.1', done));
const port = server.address().port;

// Same minimal CDP client as measure-input-text.mjs/webgpu-smoke.mjs
// (duplicated intentionally — each script here is standalone/zero-dep).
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
  send(method, params = {}) {
    const id = this.#nextId++;
    return new Promise((resolve_, reject) => {
      this.#pending.set(id, { resolve: resolve_, reject });
      this.#ws.send(JSON.stringify({ id, method, params }));
    });
  }
  close() { this.#ws.close(); }
}

async function connectCdp(cdpPort) {
  const list = await (await fetch(`http://127.0.0.1:${cdpPort}/json/list`)).json();
  const page = list.find((target) => target.type === 'page');
  if (!page) throw new Error(`no page target: ${JSON.stringify(list)}`);
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve_, reject) => {
    ws.addEventListener('open', resolve_, { once: true });
    ws.addEventListener('error', () => reject(new Error('CDP WebSocket error')), { once: true });
  });
  return new CdpClient(ws);
}

async function evaluate(cdp, expression, { awaitPromise = false } = {}) {
  const { result, exceptionDetails } = await cdp.send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise });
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

async function waitForDevToolsPort(userDataDir, deadline) {
  while (Date.now() < deadline) {
    const found = readDevToolsPort(userDataDir);
    if (found !== null) return found;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error('Chrome never wrote DevToolsActivePort — did it start at all?');
}

const REAL_WAIT_MS = Number(process.env.WEBGPU_SMOKE_REAL_WAIT_MS ?? 30000);

async function withPage(url, withPageFn) {
  const chrome = chromeBinary();
  const userDataDir = mkdtempSync(join(tmpdir(), 'mikui-colorscheme-'));
  const child = spawn(chrome, [
    '--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
    `--user-data-dir=${userDataDir}`, '--window-size=1280,800',
    '--force-device-scale-factor=1', '--hide-scrollbars',
    '--remote-debugging-port=0', '--remote-allow-origins=*',
    ...EXTRA_CHROME_ARGS,
    url,
  ]);
  let stderr = '';
  child.stderr.on('data', (chunk) => { stderr += chunk; });
  const deadline = Date.now() + REAL_WAIT_MS;
  let cdp;
  try {
    const cdpPort = await raceTimeout(
      waitForDevToolsPort(userDataDir, deadline), 10000,
      'Chrome never wrote DevToolsActivePort within 10s',
    );
    cdp = await raceTimeout(connectCdp(cdpPort), 10000, 'could not open a CDP WebSocket within 10s');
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
      throw new Error(`${url}: data-smoke never reached "pass" (got ${state ?? '(none)'})\n${stderr}`);
    }
    await new Promise((r) => setTimeout(r, 200));
    return await withPageFn(cdp);
  } finally {
    cdp?.close();
    if (child.exitCode === null && child.signalCode === null) {
      child.kill();
      await new Promise((resolveExit) => {
        const forceKill = setTimeout(() => child.kill('SIGKILL'), 3000);
        child.once('exit', () => { clearTimeout(forceKill); resolveExit(); });
      });
    }
    for (let attempt = 1; ; attempt++) {
      try { rmSync(userDataDir, { recursive: true, force: true }); break; } catch (err) {
        if ((err.code !== 'ENOTEMPTY' && err.code !== 'EBUSY') || attempt >= 10) throw err;
        await new Promise((r) => setTimeout(r, 200));
      }
    }
  }
}

async function measureSelectionColor(theme) {
  return withPage(`http://127.0.0.1:${port}/mikui.html?theme=${theme}`, async (cdp) => {
    const colorScheme = await evaluate(cdp, 'getComputedStyle(document.body).colorScheme');
    const rect = await evaluate(cdp, `
      (() => {
        const el = document.querySelector('.parity-card-description');
        const range = document.createRange();
        range.selectNodeContents(el);
        const sel = window.getSelection();
        sel.removeAllRanges();
        sel.addRange(range);
        const r = el.getBoundingClientRect();
        return { left: r.left, top: r.top, width: r.width, height: r.height };
      })()
    `);
    const shot = await cdp.send('Page.captureScreenshot', { format: 'png' });
    const sample = await evaluate(cdp, `
      (async () => {
        const img = new Image();
        const loaded = new Promise((res, rej) => { img.onload = res; img.onerror = rej; });
        img.src = 'data:image/png;base64,${shot.data}';
        await loaded;
        const canvas = document.createElement('canvas');
        canvas.width = img.naturalWidth;
        canvas.height = img.naturalHeight;
        const ctx = canvas.getContext('2d', { willReadFrequently: true });
        ctx.drawImage(img, 0, 0);
        // Sample a point well inside the selected text's own box (not at its
        // edge, to stay clear of anti-aliased fringe pixels).
        const x = Math.round(${JSON.stringify(rect)}.left + 10);
        const y = Math.round(${JSON.stringify(rect)}.top + ${JSON.stringify(rect)}.height / 2);
        const [r, g, b] = ctx.getImageData(x, y, 1, 1).data;
        return [r, g, b];
      })()
    `, { awaitPromise: true });
    return { theme, colorScheme, selectionRgb: sample };
  });
}

try {
  console.log(`Using ${execFileSync(chromeBinary(), ['--version'], { encoding: 'utf8' }).trim()}\n`);
  const light = await measureSelectionColor('light');
  const dark = await measureSelectionColor('dark');
  for (const m of [light, dark]) {
    console.log(`theme=${m.theme}: computed color-scheme="${m.colorScheme}" selection-pixel-rgb=${m.selectionRgb}`);
  }
  const same = light.selectionRgb.every((v, i) => v === dark.selectionRgb[i]);
  if (same) {
    throw new Error(
      'FAIL: light and dark themes produced the identical selection-highlight pixel color — ' +
      'color-scheme does not appear to be taking effect',
    );
  }
  if (light.colorScheme === dark.colorScheme) {
    throw new Error(`FAIL: getComputedStyle(body).colorScheme did not change between themes ("${light.colorScheme}")`);
  }
  console.log('\nPASS: default text-selection color differs between light and dark theme.');
} finally {
  server.close();
}
