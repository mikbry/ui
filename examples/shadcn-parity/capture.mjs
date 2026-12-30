// Zero-dependency screenshot workflow for the #278/#353 shadcn/ui parity
// fixture. Serves this directory over plain HTTP (so the wasm module and ES
// module imports work — `file://` cannot), then drives headless Chrome the
// same way examples/web-recipe-smoke/check-cascade.mjs does (`--screenshot`
// instead of `--dump-dom`) to capture mikui.html and shadcn.html at every
// {light, dark} x {1280, 500} x {button-focus, input-focus} combination into
// screenshots/.
//
// Run `./build.sh` first (wasm pkg/ + compiled dist/shadcn.css). Usage:
//   node capture.mjs
import { createServer } from 'node:http';
import { readFile, mkdir, writeFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';

// `spawnSync` would block this process's event loop for the subprocess's
// whole lifetime — including the in-process HTTP server below, which the
// very same subprocess needs to answer, deadlocking until the timeout.
// Run Chrome asynchronously instead so the server keeps serving requests
// while we await it.
function run(command, args, { timeout }) {
  return new Promise((done) => {
    const child = spawn(command, args, { timeout });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', (chunk) => { stdout += chunk; });
    child.stderr.on('data', (chunk) => { stderr += chunk; });
    child.on('close', (status) => done({ status, stdout, stderr }));
  });
}

const here = resolve(fileURLToPath(import.meta.url), '..');
const outDir = process.env.PARITY_CAPTURE_OUT ? resolve(process.env.PARITY_CAPTURE_OUT) : join(here, 'screenshots');
// Real-wall-clock CDP capture for hosts where CLI --screenshot cannot
// drive compositor frames. Reuse the WebGPU measurement harness.
const cdpCapture = process.env.PARITY_CAPTURE_CDP === '1' ? await import('./measure-input-text.mjs') : null;

const MIME = {
  '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript',
  '.mjs': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json',
};

for (const required of ['pkg/shadcn_parity.js', 'pkg/shadcn_parity_bg.wasm', 'dist/shadcn.css']) {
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

// #411: extra Chrome flags, space-separated, appended to every launch below.
// CI sets `--no-sandbox` this way (a container/root-less runner's sandbox
// often rejects Chrome's own default) instead of a hardcoded flag here —
// tune ci.yml without touching this file.
const EXTRA_CHROME_ARGS = (process.env.CHROME_EXTRA_ARGS ?? '').split(/\s+/).filter(Boolean);

const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost');
    let path = decodeURIComponent(url.pathname);
    if (path === '/') path = '/index.html';
    const file = join(here, path);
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

try {
  const chrome = chromeBinary();
  const chromeVersion = execFileSync(chrome, ['--version'], { encoding: 'utf8' }).trim();
  await mkdir(outDir, { recursive: true });

  // 500px, not the 375px a phone would use: this Chrome build clamps
  // `--window-size` to a 500px-wide minimum viewport in headless capture
  // (verified empirically — innerWidth reports 500 for every requested
  // width <= 500). True mobile-width emulation needs the DevTools
  // Protocol's Emulation.setDeviceMetricsOverride; deferred as a follow-up,
  // see README.md.
  const viewports = [[1280, 'desktop'], [500, 'narrow']];
  const themes = ['light', 'dark'];
  const pages = ['mikui', 'shadcn'];
  // #353: `button` (the default — #278's original coverage, unchanged file
  // names) and `input` (the #353 "focused" Input state) are two different
  // `?focus=` values on the same page, never both at once (see mikui.html/
  // shadcn.html). `input` gets its own, clearly-suffixed file name rather
  // than overwriting the `button` shot.
  // #394: `invalid` is a third such value — the invalid field focused
  // instead of the plain one, the combination #394's root-cause report
  // said no screenshot ever covered.
  const focusModes = ['button', 'input', 'invalid'];
  const manifest = {
    generatedAt: new Date().toISOString(),
    chrome: chromeVersion,
    platform: `${process.platform} ${process.arch}`,
    shadcnRefSha: '0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4',
    deviceScaleFactor: 1,
    captureMode: cdpCapture ? 'cdp' : 'cli',
    shots: [],
  };

  for (const page of pages) {
    for (const theme of themes) {
      for (const [width, label] of viewports) {
        for (const focus of focusModes) {
          const name = focus === 'button'
            ? `${page}-${theme}-${label}.png`
            : `${page}-${theme}-${label}-${focus}-focus.png`;
          const url = `http://127.0.0.1:${port}/${page}.html?theme=${theme}&focus=${focus}`;
          if (cdpCapture) {
            await cdpCapture.withPage(url, async cdp => {
              await cdp.send('Emulation.setDeviceMetricsOverride', {
                width, height: 1200, deviceScaleFactor: 1, mobile: false,
              });
              await cdpCapture.evaluate(cdp, 'document.fonts.ready', { awaitPromise: true });
              const dom = await cdpCapture.evaluate(cdp, 'document.documentElement.outerHTML');
              if (!dom.includes('data-smoke="pass"')) throw new Error(`${name}: in-page self-check failed`);
              const shot = await cdp.send('Page.captureScreenshot', { format: 'png' });
              await writeFile(join(outDir, name), Buffer.from(shot.data, 'base64'));
            });
          } else {
            const userDataDir = mkdtempSync(join(tmpdir(), 'mikui-parity-'));
            const result = await run(chrome, [
              '--headless=new', '--disable-component-update', '--disable-background-networking', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
              `--user-data-dir=${userDataDir}`, `--window-size=${width},1200`,
              '--force-device-scale-factor=1', '--hide-scrollbars',
              `--screenshot=${join(outDir, name)}`, '--virtual-time-budget=4000',
              ...EXTRA_CHROME_ARGS,
              url,
            ], { timeout: 30000 });
            rmSync(userDataDir, { recursive: true, force: true });
            if (result.status !== 0) {
              throw new Error(`${name}: chrome exited ${result.status}\n${result.stderr}`);
            }
            // The in-page self-check (see mikui.html/shadcn.html) sets this once
            // its assertions pass; confirm it via --dump-dom rather than trust
            // the screenshot alone.
            const domUserDataDir = mkdtempSync(join(tmpdir(), 'mikui-parity-'));
            const dom = (await run(chrome, [
              '--headless=new', '--disable-component-update', '--disable-background-networking', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
              `--user-data-dir=${domUserDataDir}`,
              '--dump-dom', '--virtual-time-budget=4000',
              ...EXTRA_CHROME_ARGS,
              url,
            ], { timeout: 30000 })).stdout;
            rmSync(domUserDataDir, { recursive: true, force: true });
            if (!dom.includes('data-smoke="pass"')) {
              throw new Error(`${name}: in-page self-check did not report data-smoke="pass"`);
            }
          }
          manifest.shots.push({ name, page, theme, width, label, focus });
          console.log(`captured ${name}`);
        }
      }
    }
  }

  await writeFile(join(outDir, 'manifest.json'), `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`\nWrote ${manifest.shots.length} screenshots + manifest.json to ${outDir}`);
} finally {
  cdpCapture?.closeServer();
  server.close();
}
