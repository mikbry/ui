// #406: automated DOM-vs-shadcn computed-style diff. Serves this directory
// over plain HTTP (same reason capture.mjs does: the wasm module and ES
// module imports need http://, not file://) and drives headless Chrome with
// `--dump-dom` (same pattern as capture.mjs's own in-page-self-check pass,
// webgpu-smoke.mjs, and examples/web-recipe-smoke/check-cascade.mjs) to pull
// each page's `getComputedStyle()` report — computed in-browser by
// parity-targets.mjs's `captureReport`, serialized into a
// `<script type="application/json" id="computed-report">` element, and read
// back here via the dumped DOM — out of mikui.html/shadcn.html at every
// {light, dark} x {1280, 500} x {button, input} combination, then diffs
// mikui's values against shadcn's per target per property.
//
// Run `./build.sh` first (wasm pkg/ + compiled dist/shadcn.css). Usage:
//   node compare-computed-styles.mjs
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { TARGETS, PROPERTIES, NOT_COMPARABLE } from './parity-targets.mjs';
import { diffReports, formatFindings } from './compare-lib.mjs';

// Same rationale as capture.mjs's own `run()`: `spawnSync` would block this
// process's event loop for the subprocess's whole lifetime, including the
// in-process HTTP server the very same subprocess needs to answer.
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

// Extracts the `#computed-report` script element's text content out of a
// `--dump-dom` HTML dump. Not a full HTML parser — this fixture's own
// element, always a single `<script type="application/json" id=
// "computed-report">...</script>` emitted by captureReport's caller (see
// mikui.html/shadcn.html) — a regex is the same proportionate tool
// `capture.mjs` already uses for its own `data-smoke="pass"` check.
function extractReport(dom, name) {
  const match = dom.match(/<script type="application\/json" id="computed-report">([\s\S]*?)<\/script>/);
  if (!match) {
    throw new Error(`${name}: no #computed-report element found in the dumped DOM`);
  }
  if (!match[1].trim()) {
    throw new Error(`${name}: #computed-report was empty — did the page's self-check throw first?`);
  }
  return JSON.parse(match[1]);
}

try {
  const chrome = chromeBinary();
  execFileSync(chrome, ['--version']);

  const viewports = [[1280, 'desktop'], [500, 'narrow']];
  const themes = ['light', 'dark'];
  const focusModes = ['button', 'input'];
  const pages = ['mikui', 'shadcn'];

  const reports = {};
  for (const [width, widthLabel] of viewports) {
    for (const theme of themes) {
      for (const focus of focusModes) {
        const key = `${theme}-${widthLabel}-${focus}`;
        reports[key] = {};
        for (const page of pages) {
          const name = `${page}-${key}`;
          const url = `http://127.0.0.1:${port}/${page}.html?theme=${theme}&focus=${focus}&computed=1`;
          const userDataDir = mkdtempSync(join(tmpdir(), 'mikui-parity-computed-'));
          const result = await run(chrome, [
            '--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
            `--user-data-dir=${userDataDir}`, `--window-size=${width},1200`,
            '--force-device-scale-factor=1',
            '--dump-dom', '--virtual-time-budget=4000',
            url,
          ], { timeout: 30000 });
          rmSync(userDataDir, { recursive: true, force: true });
          if (result.status !== 0) {
            throw new Error(`${name}: chrome exited ${result.status}\n${result.stderr}`);
          }
          if (!result.stdout.includes('data-smoke="pass"')) {
            throw new Error(`${name}: in-page self-check did not report data-smoke="pass"`);
          }
          reports[key][page] = extractReport(result.stdout, name);
          console.log(`captured ${name}`);
        }
      }
    }
  }

  const findings = diffReports(reports, TARGETS, PROPERTIES);
  console.log('');
  console.log(formatFindings(findings, NOT_COMPARABLE));

  if (findings.length > 0) {
    console.log(`\n${findings.length} mismatch(es) found across ${Object.keys(reports).length} (theme, width, focus) combinations.`);
    process.exitCode = 1;
  } else {
    console.log('\nNo mismatches found.');
  }
} finally {
  server.close();
}
