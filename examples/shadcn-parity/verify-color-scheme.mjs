// #534: verifies `crates/web/styles.css`'s `color-scheme` rules actually
// change the browser's native UI chrome, not just that the declarations are
// present in the stylesheet — and that they reach where the review found
// the first version of this check didn't: the *document root*, which is
// what the CSS Color Adjustment spec resolves the viewport's own
// scrollbar/UA chrome from, not `<body>` (`WebApp::apply_theme`,
// `crates/web/src/app.rs`, only ever toggles `.dark` on `<body>`).
//
// Serves a small synthetic fixture (not `mikui.html`/`shadcn.html`, which
// differ in page background/text color between themes — comparing a single
// pixel across *those* pages would pass even if `color-scheme` did nothing,
// since the background alone already differs). The fixture holds every
// page color fixed and toggles *only* `.dark` on `<body>` — this file's
// real `crates/web/styles.css` text is read from disk and injected
// verbatim, so this exercises the actual shipped rule, not a hand-copy that
// could drift from it. Checks three things:
//
//   1. `getComputedStyle` on both `<html>` and `<body>` report the expected
//      `color-scheme` value in each condition (the deterministic, non-pixel
//      proof that both rules — body-level and the `:has()`-based root one —
//      actually match).
//   2. A real text selection's highlight pixel, compared *within* each
//      condition against an unselected reference pixel at the same fixed
//      background (isolating "did selection paint something" from "does
//      the page look different" — the review's point) — then the
//      selected-vs-reference *delta* itself must differ between the two
//      `color-scheme` conditions, with the reference pixel identical across
//      both (confirming the background really was held constant).
//   3. The viewport's own scrollbar: the fixture overflows its viewport
//      deliberately, and Chrome launches *without* `--hide-scrollbars` (the
//      first version of this check always passed that flag, which — per
//      review — hides the exact thing the root-level fix targets). Reports
//      a pixel sample from the scrollbar's own track region; only a
//      soft/non-fatal signal, since headless Chrome's scrollbar rendering
//      (overlay vs classic) isn't guaranteed stable across environments —
//      checks 1 and 2 are the hard gate.
//
// Run `./build.sh` first (pkg/, dist/shadcn.css aren't needed by this
// fixture directly, but keeping the same prerequisite as the sibling
// scripts avoids a confusing "works alone, fails in the full workflow"
// surprise). Usage:
//   node verify-color-scheme.mjs
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { existsSync, mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import { tmpdir } from 'node:os';

const here = resolve(fileURLToPath(import.meta.url), '..');
const STYLES_CSS_PATH = resolve(here, '../../crates/web/styles.css');

function chromeBinary() {
  if (process.env.CHROME_BIN) return process.env.CHROME_BIN;
  return process.platform === 'darwin'
    ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
    : 'google-chrome';
}
const EXTRA_CHROME_ARGS = (process.env.CHROME_EXTRA_ARGS ?? '').split(/\s+/).filter(Boolean);

// A fixed background/text color, deliberately unrelated to either theme's
// real palette — every capture below uses exactly this, in both `?dark=`
// conditions, so any pixel difference is attributable only to
// `color-scheme`, never to "which theme's tokens.css this came from" (the
// review's point about the original mikui.html-based check).
const FIXED_BG = '#808080';
const FIXED_FG = '#000000';

function fixtureHtml(stylesCss) {
  return `<!doctype html>
<html><head><meta charset="utf-8">
<style>
  html, body { margin: 0; padding: 0; }
  body {
    background: ${FIXED_BG};
    color: ${FIXED_FG};
    font: 16px sans-serif;
    padding: 40px;
  }
  #spacer { height: 3000px; } /* forces real viewport overflow */
</style>
<style>${stylesCss}</style>
</head>
<body>
  <p id="sample">Sample selectable text for color-scheme verification.</p>
  <p id="unselected-ref">Reference text, never selected.</p>
  <div id="spacer"></div>
  <script>
    const params = new URLSearchParams(location.search);
    document.body.classList.toggle('dark', params.get('dark') === '1');
    document.documentElement.dataset.ready = '1';
  </script>
</body></html>`;
}

const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost');
    if (url.pathname === '/fixture.html') {
      const stylesCss = await readFile(STYLES_CSS_PATH, 'utf8');
      res.writeHead(200, { 'Content-Type': 'text/html' });
      res.end(fixtureHtml(stylesCss));
      return;
    }
    res.writeHead(404);
    res.end('not found');
  } catch (err) {
    res.writeHead(500);
    res.end(String(err));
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

async function waitForDevToolsPort(userDataDir, deadline) {
  while (Date.now() < deadline) {
    const found = readDevToolsPort(userDataDir);
    if (found !== null) return found;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error('Chrome never wrote DevToolsActivePort — did it start at all?');
}

const REAL_WAIT_MS = Number(process.env.WEBGPU_SMOKE_REAL_WAIT_MS ?? 30000);

// Deliberately NOT passing `--hide-scrollbars` (review point 1): that flag
// suppresses the exact native chrome the root-level `color-scheme` fix
// targets, so the first version of this check couldn't have caught a
// regression there even if it had tried.
async function withPage(url, withPageFn) {
  const chrome = chromeBinary();
  const userDataDir = mkdtempSync(join(tmpdir(), 'mikui-colorscheme-'));
  const child = spawn(chrome, [
    '--headless=new', '--disable-component-update', '--disable-background-networking', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
    `--user-data-dir=${userDataDir}`, '--window-size=400,400',
    '--force-device-scale-factor=1',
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
    let ready = null;
    while (Date.now() < deadline) {
      try {
        ready = await raceTimeout(
          evaluate(cdp, "document.documentElement.getAttribute('data-ready')"), 5000,
          'data-ready poll timed out',
        );
      } catch { ready = null; }
      if (ready !== null) break;
      await new Promise((r) => setTimeout(r, 150));
    }
    if (ready !== '1') {
      throw new Error(`${url}: fixture never reached data-ready="1" (got ${ready ?? '(none)'})\n${stderr}`);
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

async function samplePixel(cdp, pngBase64, x, y) {
  return evaluate(cdp, `
    (async () => {
      const img = new Image();
      const loaded = new Promise((res, rej) => { img.onload = res; img.onerror = rej; });
      img.src = 'data:image/png;base64,${pngBase64}';
      await loaded;
      const canvas = document.createElement('canvas');
      canvas.width = img.naturalWidth;
      canvas.height = img.naturalHeight;
      const ctx = canvas.getContext('2d', { willReadFrequently: true });
      ctx.drawImage(img, 0, 0);
      const [r, g, b] = ctx.getImageData(${x}, ${y}, 1, 1).data;
      return [r, g, b];
    })()
  `, { awaitPromise: true });
}

function rgbDelta(a, b) {
  return Math.max(...a.map((v, i) => Math.abs(v - b[i])));
}

async function measure(dark) {
  return withPage(`http://127.0.0.1:${port}/fixture.html?dark=${dark ? 1 : 0}`, async (cdp) => {
    const colorScheme = await evaluate(cdp, `({
      html: getComputedStyle(document.documentElement).colorScheme,
      body: getComputedStyle(document.body).colorScheme,
    })`);
    const rects = await evaluate(cdp, `
      (() => {
        const toObj = (el) => {
          const r = el.getBoundingClientRect();
          return { left: r.left, top: r.top, width: r.width, height: r.height };
        };
        return {
          sample: toObj(document.querySelector('#sample')),
          ref: toObj(document.querySelector('#unselected-ref')),
        };
      })()
    `);
    await evaluate(cdp, `
      (() => {
        const el = document.querySelector('#sample');
        const range = document.createRange();
        range.selectNodeContents(el);
        const sel = window.getSelection();
        sel.removeAllRanges();
        sel.addRange(range);
      })()
    `);
    const shot = await cdp.send('Page.captureScreenshot', { format: 'png' });
    const selectedPx = await samplePixel(
      cdp, shot.data,
      Math.round(rects.sample.left + 10), Math.round(rects.sample.top + rects.sample.height / 2),
    );
    const referencePx = await samplePixel(
      cdp, shot.data,
      Math.round(rects.ref.left + 10), Math.round(rects.ref.top + rects.ref.height / 2),
    );

    // Separate screenshot, scrolled: headless Chrome's scrollbar is an
    // overlay that only paints while (or just after) an active scroll — a
    // static overflowing page (the one above) renders no visible
    // track/thumb at all. Dispatch a real wheel scroll via CDP, then
    // screenshot again immediately, sampling a window-edge pixel that
    // doesn't depend on page content position (content-independent, so no
    // need to re-measure any rects after scrolling).
    await cdp.send('Input.dispatchMouseEvent', {
      type: 'mouseWheel', x: 200, y: 200, deltaX: 0, deltaY: 400,
    });
    const scrolledShot = await cdp.send('Page.captureScreenshot', { format: 'png' });
    const scrollbarPx = await samplePixel(cdp, scrolledShot.data, 396, 200);
    return { dark, colorScheme, selectedPx, referencePx, scrollbarPx };
  });
}

try {
  console.log(`Using ${execFileSync(chromeBinary(), ['--version'], { encoding: 'utf8' }).trim()}\n`);
  const light = await measure(false);
  const dark = await measure(true);

  for (const m of [light, dark]) {
    console.log(
      `dark=${m.dark}: html.colorScheme="${m.colorScheme.html}" body.colorScheme="${m.colorScheme.body}" ` +
      `selected=${m.selectedPx} reference=${m.referencePx} scrollbar=${m.scrollbarPx}`,
    );
  }

  let failed = false;
  function check(ok, message) {
    console.log(`${ok ? 'PASS' : 'FAIL'}: ${message}`);
    if (!ok) failed = true;
  }

  check(
    light.colorScheme.html === 'normal' && light.colorScheme.body === 'normal',
    'light: both <html> and <body> report an un-annotated color-scheme',
  );
  check(
    dark.colorScheme.html === 'dark' && dark.colorScheme.body === 'dark',
    '"dark" reaches BOTH <html> (the `:has()` root rule — this is what review point 1 was about) and <body>',
  );
  check(
    rgbDelta(light.referencePx, dark.referencePx) <= 2,
    'the unselected reference pixel is the same fixed background in both conditions (confirms the A/B test actually held page color constant)',
  );
  const lightDelta = rgbDelta(light.selectedPx, light.referencePx);
  const darkDelta = rgbDelta(dark.selectedPx, dark.referencePx);
  check(lightDelta > 10, `light theme's selection highlight visibly differs from its own unselected background (delta=${lightDelta})`);
  check(darkDelta > 10, `dark theme's selection highlight visibly differs from its own unselected background (delta=${darkDelta})`);
  check(
    rgbDelta(light.selectedPx, dark.selectedPx) > 10,
    'the selection-highlight color itself differs between the two color-scheme conditions, with background held constant',
  );

  const scrollbarDiffers = rgbDelta(light.scrollbarPx, dark.scrollbarPx) > 10;
  console.log(
    `${scrollbarDiffers ? 'INFO' : 'INFO (inconclusive)'}: scrollbar-region pixel ` +
    `${scrollbarDiffers ? 'differs' : 'does not visibly differ'} between themes ` +
    '(soft signal only — headless scrollbar rendering is environment-dependent, not gated on)',
  );

  if (failed) {
    throw new Error('color-scheme verification FAILED — see above');
  }
  console.log('\nAll color-scheme checks passed.');
} finally {
  server.close();
}
