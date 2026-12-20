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
//
// #1208: `--mode release|discovery` (default `discovery`). Release mode fails
// (exit 1, naming the component) when a requested component has no
// measurement: a planned component without fixture targets, or a component
// whose targets captured nothing in a full run. Discovery mode keeps the
// `unverified-only` report and exit 0.
import { randomUUID } from 'node:crypto';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { dirname, extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { writeFile } from 'node:fs/promises';
import { TARGETS, PROPERTIES, NOT_COMPARABLE, BOUNDS_FIELDS, UNVERIFIED, PLANNED_COMPONENTS, SHOT_TARGETS } from './parity-targets.mjs';
import { diffReports, diffBounds, buildCases, buildResult, scopeKnownGaps, resolveComponent, buildUnverifiedResult, RUN_MODES, unverifiedOutcome, componentsWithoutMeasurements, withRetry, buildCandidate, buildScenarios, comboKey, commandLine, deriveUnverified, incompleteResult, incompleteVerification, isStampedCandidate, supersede, partitionByScenario, scenarioSupport, candidateOptionalKeys, buildVerificationResult, fontBlock, checkShotReport, checkServed, decodePng, safePairs, captureJobs, captureFileName, buildCaptureManifest, formatFindings, partitionFindings } from './compare-lib.mjs';
import { KNOWN_GAPS, PLATFORM_ABSENT_GAPS, CANDIDATE_DEPENDENT_GAPS, CANDIDATE_PRODUCTION_TREES, KNOWN_GAP_VALUE_SCOPES } from './known-gaps.mjs';
import { sourceIdentity, bundleIdentity, readBuildStamp, toolingIdentity, safeToolingIdentity, sha256, referenceFontIdentity, REFERENCE_FONTS } from './provenance.mjs';

// Keys this platform may legitimately not reproduce (see known-gaps.mjs).
const OPTIONAL_HERE = new Set(
  Object.entries(PLATFORM_ABSENT_GAPS)
    .filter(([, platforms]) => platforms.includes(process.platform))
    .map(([key]) => key),
);

// #590: the pinned shadcn/ui reference this whole fixture compares
// against — see README.md's "Pinned reference" section. Shared by every
// `mikui_conformance::Oracle` this directory's tooling builds (the
// `--export` JSON below, and `crates/graphics`'s own conformance consumer).
const SHADCN_PIN = 'shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4';

// `--export <path>`: in addition to this script's normal printed report
// (unchanged either way), write a `mikui_conformance::Report`-shaped JSON
// file — `{ oracle, known_gaps, cases, shadcn_raw }` — to `path`. Consumed
// by `crates/graphics/tests/shadcn_conformance.rs` (no browser needed there:
// that test reads this committed export, it doesn't regenerate it) and by
// this directory's own coverage-table generator. `shadcn_raw` is every
// captured shadcn-side value (`{ [combo]: { [target]: { [prop]: value } }
// }`), needed by the wgpu-backend consumer for properties (font-size)
// `diffReports`/`buildCases`'s own mikui-vs-shadcn comparison doesn't
// cover (mikui-web's own DOM values, not mikui-graphics's).
// #276: `--verify <captures.json> [--report <path>]` re-checks a capture
// manifest without Chrome or a build: it hashes the PNGs on disk and
// recomputes the expected source and bundle identity now, then writes a
// `mikui-parity-verification/1` result (exit 0 only when `verified`).
// One report lifecycle for run and verify (see `incompleteResult`): the requested
// report is invalidated first, and only finalized after every product finished.
const invocationId = randomUUID();
const lifeIdx = process.argv.indexOf('--report');
const lifeReport = lifeIdx !== -1 && process.argv[lifeIdx + 1] && !process.argv[lifeIdx + 1].startsWith('--') ? process.argv[lifeIdx + 1] : null;
const lifeVerify = process.argv.includes('--verify');
const rawCommand = `node examples/shadcn-parity/compare-computed-styles.mjs ${process.argv.slice(2).join(' ')}`.trim();
let finalized = false;
// The active capture publication (this component's manifest in --out-dir) is invalidated up front
// too, and bound to this invocation; historical run directories are never touched.
const lifeOutIdx = process.argv.indexOf('--out-dir');
const lifeOut = lifeOutIdx !== -1 && process.argv[lifeOutIdx + 1] && !process.argv[lifeOutIdx + 1].startsWith('--') ? process.argv[lifeOutIdx + 1] : null;
const lifeCompIdx = process.argv.indexOf('--component');
const lifeComp = lifeCompIdx !== -1 ? process.argv[lifeCompIdx + 1] : null;
const lifeManifest = lifeOut && lifeComp && Object.hasOwn(SHOT_TARGETS, lifeComp) && !lifeVerify ? join(lifeOut, `${lifeComp}-captures.json`) : null;
let manifestFinalized = false;
const manifestMarker = (extra = {}) => ({ schema: 'mikui-parity-captures/1', invocationId, component: lifeComp, command: rawCommand, run: { outcome: 'incomplete', ...extra }, pairs: [] });
const marker = (extra = {}) => (lifeVerify ? incompleteVerification : incompleteResult)({ command: rawCommand, invocationId, ...extra });
// 1. The exit hook comes before ANY filesystem work, so every later failure (including a staging error)
//    leaves an explicit failure with this invocation id instead of an older passing report.
process.on('exit', (code) => {
  const exitCode = code === 0 ? 1 : code;
  if (lifeManifest && !manifestFinalized) {
    try { writeFileSync(lifeManifest, JSON.stringify(manifestMarker({ outcome: 'failed', exitCode }), null, 2)); } catch { /* best effort */ }
  }
  if (finalized || !lifeReport) return;
  try {
    writeFileSync(lifeReport, JSON.stringify(marker({ outcome: 'failed', exitCode, reason: `the invocation exited (${code}) before its requested outputs finished` }), null, 2));
  } catch { /* nothing more can be done at exit */ }
});
// 2. Invalidate the requested report: the old file is kept aside when possible, but the live path is
//    overwritten with the marker either way.
if (lifeReport) {
  try { supersede(lifeReport); } catch { /* the marker below still replaces it */ }
  writeFileSync(lifeReport, JSON.stringify(marker(), null, 2));
}
// 3. Stage the active capture publication the same way.
if (lifeManifest) {
  try { supersede(lifeManifest, join(lifeOut, 'superseded')); } catch { /* the marker below still replaces it */ }
  mkdirSync(lifeOut, { recursive: true });
  writeFileSync(lifeManifest, JSON.stringify(manifestMarker(), null, 2));
}
// 4. A requested --out-dir that this invocation can never fill (planned, unimplemented or the full matrix) is a failure.
if (lifeOut && !lifeVerify && !lifeManifest) {
  console.error(`--out-dir: no paired screenshots for ${lifeComp ?? 'the full matrix'} (supported: ${Object.keys(SHOT_TARGETS).join(', ')}); the requested output cannot be produced`);
  process.exit(2);
}
const finalize = async (path, object) => {
  await writeFile(path, JSON.stringify(object, null, 2));
  if (path === lifeReport) finalized = true;
};

const verifyArg = process.argv.indexOf('--verify');
if (verifyArg !== -1) {
  const manifestPath = process.argv[verifyArg + 1];
  const reportArg = process.argv.indexOf('--report');
  let manifest = null;
  let manifestSha256 = null;
  const dirOf = dirname(resolve(manifestPath ?? '.'));
  try {
    const bytes = readFileSync(manifestPath);
    manifestSha256 = sha256(bytes);
    manifest = JSON.parse(bytes.toString('utf8'));
  } catch {
    manifest = null;
  }
  const digestOf = (file) => {
    try {
      return sha256(readFileSync(join(dirOf, file)));
    } catch {
      return null;
    }
  };
  const fixtureDir = resolve(fileURLToPath(import.meta.url), '..');
  const current = buildCandidate({ source: sourceIdentity(), bundle: bundleIdentity(fixtureDir), stamp: readBuildStamp(fixtureDir), tooling: safeToolingIdentity() });
  // PNGs of this component sitting next to the manifest that it does not list.
  const listed = new Set(safePairs(manifest).flatMap((p) => [p.shadcn, p.mikui]));
  let unlisted = [];
  try {
    unlisted = readdirSync(dirOf).filter((n) => manifest?.component && n.startsWith(`${manifest.component}-`) && n.endsWith('.png') && !listed.has(n));
  } catch { /* unreadable directory: no extra files to report */ }
  const result = buildVerificationResult({
    manifest, manifestSha256, digestOf, current, unlisted,
    pngInfoOf: (file) => {
      try {
        return decodePng(readFileSync(join(dirOf, file)));
      } catch {
        return { ok: false, reason: 'unreadable' };
      }
    },
    verifiedAt: new Date().toISOString(),
    command: 'node examples/shadcn-parity/compare-computed-styles.mjs --verify <captures.json> --report <path>',
  });
  result.run = { invocationId, outcome: result.status, exitCode: result.status === 'verified' ? 0 : 1 };
  if (reportArg !== -1) await finalize(process.argv[reportArg + 1], result);
  console.log(`verification: ${result.status}${result.problems.length ? ` (${result.problems.map((p) => p.code).join(', ')})` : ''}`);
  process.exit(result.status === 'verified' ? 0 : 1);
}

const exportPathArg = process.argv.indexOf('--export');
const exportPath = exportPathArg !== -1 ? process.argv[exportPathArg + 1] : null;

// #276: `--report <path>` writes the `mikui-parity-result/1` summary (see
// compare-lib.mjs's `buildResult`). `--component <name>` limits the run to
// one component's targets (e.g. `input-group`, `button`); the full matrix
// still captures, only comparison and output are filtered.
const reportPath = lifeReport;
// #276: `--out-dir <dir>` additionally writes paired PNGs (reference + Mikui
// DOM) and a `mikui-parity-captures/1` manifest for the selected component.
// Opt-in and local; without it the run is unchanged.
const outDirArg = process.argv.indexOf('--out-dir');
const outDir = outDirArg !== -1 ? process.argv[outDirArg + 1] : null;
// #276: repeatable `--group-width <px>` (with `--out-dir`) caps the group wrapper.
const groupWidths = process.argv.flatMap((a, i) => (a === '--group-width' ? [Number(process.argv[i + 1])] : []));
// #276: repeatable `--direction ltr|rtl` (with `--out-dir`); default ltr.
const directionArgs = process.argv.flatMap((a, i) => (a === '--direction' ? [process.argv[i + 1]] : []));
for (const d of directionArgs) {
  if (d !== 'ltr' && d !== 'rtl') {
    console.error(`--direction must be ltr or rtl, got ${JSON.stringify(d)}`);
    process.exit(2);
  }
}
// #276: `--theme light|dark|both` limits the paired captures (default both); the
// measured rows always cover both themes.
const themeArgIdx = process.argv.indexOf('--theme');
const themeArg = themeArgIdx !== -1 ? process.argv[themeArgIdx + 1] : 'both';
if (!['light', 'dark', 'both'].includes(themeArg)) {
  console.error(`--theme must be light, dark or both, got ${JSON.stringify(themeArg)}`);
  process.exit(2);
}
for (const w of groupWidths) {
  if (!Number.isInteger(w) || w <= 0) {
    console.error(`--group-width must be a positive integer number of px, got ${JSON.stringify(w)}`);
    process.exit(2);
  }
}
// #276: the measured scenarios (direction x group width); the default LTR /
// fixture-width scenario keeps the legacy combo keys and known-gaps map.
const scenarios = buildScenarios(directionArgs, groupWidths);
// #276: `--reference-font lato|geist` (default lato = the labelled same-font
// normalization). `geist` swaps only the shadcn reference pane to the pinned
// Latin face; the product DOM is untouched and mismatches are reported.
const refFontIdx = process.argv.indexOf('--reference-font');
const referenceFont = refFontIdx !== -1 ? process.argv[refFontIdx + 1] : 'lato';
if (!Object.hasOwn(REFERENCE_FONTS, referenceFont)) {
  console.error(`--reference-font must be one of ${Object.keys(REFERENCE_FONTS).join(', ')}, got ${JSON.stringify(referenceFont)}`);
  process.exit(2);
}
const modeIdx = process.argv.indexOf('--mode');
const runMode = modeIdx !== -1 ? process.argv[modeIdx + 1] : 'discovery';
if (!RUN_MODES.includes(runMode)) {
  console.error(`--mode must be one of ${RUN_MODES.join(', ')}, got ${JSON.stringify(runMode)}`);
  process.exit(2);
}
const componentArg = process.argv.indexOf('--component');
// #276: classify `--component` before the server starts or Chrome opens.
// Aliases (`text-field` -> `input`, ...) live in compare-lib.mjs.
const componentArgValue = componentArg !== -1 ? process.argv[componentArg + 1] : null;
let componentFilter = null;
if (componentArg !== -1) {
  const resolution = resolveComponent(componentArgValue, { targets: TARGETS, planned: PLANNED_COMPONENTS });
  if (resolution.status === 'unknown') {
    console.error(
      `unknown --component ${JSON.stringify(componentArgValue)}; supported: ${resolution.supported.join(', ')}; ` +
      `planned (reported as unverified): ${resolution.planned.join(', ')}`,
    );
    process.exit(2);
  }
  const support = scenarioSupport(resolution.component, scenarios);
  if (!support.ok) {
    console.error(support.message);
    process.exit(2);
  }
  if (resolution.status === 'unverified') {
    const result = buildUnverifiedResult({
      component: resolution.component,
      unverified: UNVERIFIED,
      reference: { pin: SHADCN_PIN, style: 'new-york-v4', browser: null },
      command: `node examples/shadcn-parity/compare-computed-styles.mjs --component ${resolution.component} --report <path>`,
    });
    const verdict = unverifiedOutcome(runMode, resolution.component);
    result.run = { invocationId, outcome: verdict.outcome, exitCode: verdict.exitCode, component: resolution.component, mode: runMode };
    if (reportPath) await finalize(reportPath, result);
    if (verdict.exitCode !== 0) console.error(verdict.message);
    else console.log(verdict.message);
    process.exit(verdict.exitCode);
  }
  componentFilter = resolution.component;
} else {
  const support = scenarioSupport(null, scenarios);
  if (!support.ok) {
    console.error(support.message);
    process.exit(2);
  }
}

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

// #411: extra Chrome flags, space-separated, appended to every launch below.
// CI sets `--no-sandbox` (a container/root-less runner's sandbox often
// rejects Chrome's own, same as capture.mjs/webgpu-smoke.mjs) via this
// instead of a hardcoded flag here — tune ci.yml without touching this file.
const EXTRA_CHROME_ARGS = (process.env.CHROME_EXTRA_ARGS ?? '').split(/\s+/).filter(Boolean);

// #276: sha256 of the bytes this server actually sent, per request path.
const served = {};
const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost');
    let path = decodeURIComponent(url.pathname);
    if (path === '/') path = '/index.html';
    const file = join(here, path);
    if (!file.startsWith(here)) { res.writeHead(403); res.end(); return; }
    const body = await readFile(file);
    (served[path] ??= new Set()).add(sha256(body));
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
function extractReport(dom, name, id = 'computed-report') {
  const match = dom.match(new RegExp(`<script type="application/json" id="${id}">([\\s\\S]*?)</script>`));
  if (!match) {
    throw new Error(`${name}: no #${id} element found in the dumped DOM`);
  }
  if (!match[1].trim()) {
    throw new Error(`${name}: #${id} was empty — did the page's self-check throw first?`);
  }
  return JSON.parse(match[1]);
}

try {
  const actualCommand = commandLine({ component: componentFilter, reportPath: reportPath ?? null, outDir, themeArg, directions: directionArgs, groupWidths, referenceFont });
  const chrome = chromeBinary();
  execFileSync(chrome, ['--version']);
  if (outDir && !(componentFilter && SHOT_TARGETS[componentFilter])) {
    // Requested screenshots that cannot be produced are a failure, never a clean run that logs and moves on.
    throw new Error(`--out-dir: no paired screenshots for ${componentFilter ?? 'the full matrix'} (supported: ${Object.keys(SHOT_TARGETS).join(', ')}); the requested output cannot be produced`);
  }

  // The staged reference font bytes must be exactly the pinned ones; never substituted silently.
  const refFontNow = referenceFontIdentity(here, referenceFont);
  if (!refFontNow.ok) throw new Error(`reference font ${referenceFont}: ${refFontNow.problems.join('; ')}`);
  // #276: identity of what is being measured: source (committed vs dirty)
  // and the bundle actually served, checked against the build stamp.
  const sourceNow = sourceIdentity();
  const bundleNow = bundleIdentity(here);
  const stampNow = readBuildStamp(here);
  const toolingNow = safeToolingIdentity();
  let candidate = buildCandidate({ source: sourceNow, bundle: bundleNow, stamp: stampNow, tooling: toolingNow });
  // Re-evaluated after the pages were really served: the bytes sent must be the bytes hashed.
  const withServed = (...maps) => {
    const merged = {};
    for (const map of maps) for (const [k, v] of Object.entries(map)) for (const d of v) (merged[k] ??= new Set()).add(d);
    return buildCandidate({ source: sourceNow, bundle: bundleNow, stamp: stampNow, tooling: toolingNow, served: { checked: true, ...checkServed({ ...bundleNow.files, ...refFontNow.files }, merged) } });
  };
  console.log(`candidate evidence: ${candidate.evidence}${candidate.reason ? ` (${candidate.reason})` : ''}; bundle ${candidate.bundle.digest.slice(0, 12)}${candidate.source.digest ? `, source ${candidate.source.digest.slice(0, 12)}` : ''}`);

  const viewports = [{ name: 'desktop', width: 1280 }, { name: 'narrow', width: 500 }];
  const themes = ['light', 'dark'];
  const focusModes = ['button', 'input', 'input-group'];
  const pages = ['mikui', 'shadcn'];

  const reports = {};
  const bounds = {};
  const fontReports = {};
  const measuredThemes = themeArg === 'light' || themeArg === 'dark' ? [themeArg] : themes;
  for (const scenario of scenarios) {
  for (const { name: widthLabel, width } of viewports) {
    for (const theme of measuredThemes) {
      for (const focus of focusModes) {
        const key = comboKey(theme, widthLabel, focus, scenario);
        reports[key] = {};
        bounds[key] = {};
        for (const page of pages) {
          const name = `${page}-${key}`;
          const url = `http://127.0.0.1:${port}/${page}.html?theme=${theme}&focus=${focus}&computed=1${referenceFont === 'geist' ? '&refFont=geist' : ''}${scenario.direction === 'rtl' ? '&dir=rtl' : ''}${scenario.groupWidth ? `&groupWidth=${scenario.groupWidth}` : ''}`;
          // One retry for a transient Chrome start/exit (killed, null status or
          // a non-zero exit), for this capture only; a persistent failure or a
          // failed in-page self-check is still thrown below.
          const result = await withRetry(
            async () => {
              const dataDir = mkdtempSync(join(tmpdir(), 'mikui-parity-computed-'));
              try {
                return await run(chrome, [
                  '--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
                  `--user-data-dir=${dataDir}`, `--window-size=${width},1200`,
                  '--force-device-scale-factor=1',
                  '--dump-dom', '--virtual-time-budget=4000',
                  ...EXTRA_CHROME_ARGS,
                  url,
                ], { timeout: 30000 });
              } finally {
                rmSync(dataDir, { recursive: true, force: true });
              }
            },
            (r) => r.status !== 0,
            { onRetry: (r) => console.log(`retrying ${name}: chrome exited ${r.status}`) },
          );
          if (result.status !== 0) {
            throw new Error(`${name}: chrome exited ${result.status}\n${result.stderr}`);
          }
          if (!result.stdout.includes('data-smoke="pass"')) {
            throw new Error(`${name}: in-page self-check did not report data-smoke="pass"`);
          }
          reports[key][page] = extractReport(result.stdout, name);
          bounds[key][page] = extractReport(result.stdout, name, 'bounds-report');
          fontReports[key] ??= {};
          fontReports[key][page] = extractReport(result.stdout, name, 'font-report');
          // The measured case must be the requested one, as the page resolved it.
          const observedScenario = extractReport(result.stdout, name, 'scenario-report');
          if (componentFilter === 'input-group' || scenario.id !== 'default') {
            if (!observedScenario.wrapper) throw new Error(`${name}: no .parity-input-groups wrapper to apply the scenario to`);
            if (observedScenario.direction !== scenario.direction) throw new Error(`${name}: page resolved direction ${observedScenario.direction}, requested ${scenario.direction}`);
            if (scenario.groupWidth && Math.abs(observedScenario.groupWidth - scenario.groupWidth) > 0.5) throw new Error(`${name}: page resolved group width ${observedScenario.groupWidth}, requested ${scenario.groupWidth}`);
          }
          console.log(`captured ${name}`);
        }
      }
    }
  }
  }

  let cdpServed = {};
  let captureOutput = null;
  if (outDir) {
    const shotTarget = componentFilter ? SHOT_TARGETS[componentFilter] : null;
    if (!shotTarget) {
      throw new Error(`--out-dir: no paired screenshots for ${componentFilter ?? 'the full matrix'}`);
    } else {
      mkdirSync(outDir, { recursive: true });
      // No stale evidence: remove what an earlier run of this component left
      // here before writing, so a reused directory cannot mix old and new PNGs.
      for (const name of readdirSync(outDir)) {
        if (name === `${componentFilter}-captures.json` || (name.startsWith(`${componentFilter}-`) && name.endsWith('.png'))) {
          supersede(join(outDir, name), join(outDir, 'superseded'));
        }
      }
      const captureThemes = themeArg === 'light' || themeArg === 'dark' ? [themeArg] : themes;
      const jobs = captureJobs(shotTarget, captureThemes, viewports, groupWidths.length ? groupWidths : [null], directionArgs.length ? [...new Set(directionArgs)] : ['ltr']);
      const digests = {};
      const observed = {};
      // Each PNG comes from a real CDP Page.captureScreenshot of the very page
      // instance whose readiness, viewport, group bounds, direction, placement
      // and focus are read back and checked against the requested pair.
      const cdp = await import('./measure-input-text.mjs');
      try {
        for (const job of jobs) {
          for (const side of pages) {
            const file = join(outDir, captureFileName(componentFilter, side, job));
            const url = `http://127.0.0.1:${cdp.port}/${side}.html?theme=${job.theme}&focus=${job.focus}&shot=${encodeURIComponent(shotTarget.selector)}${referenceFont === 'geist' ? '&refFont=geist' : ''}${job.groupWidth ? `&groupWidth=${job.groupWidth}` : ''}${job.direction && job.direction !== 'ltr' ? `&dir=${job.direction}` : ''}`;
            const one = async () => cdp.withPage(url, async (page) => {
              await page.send('Emulation.setDeviceMetricsOverride', { width: job.width, height: job.height, deviceScaleFactor: 1, mobile: false });
              await cdp.evaluate(page, 'document.fonts.ready.then(() => true)', { awaitPromise: true });
              await new Promise((r) => setTimeout(r, 150));
              const report = await cdp.evaluate(page, 'typeof window.__shotReport === "function" ? window.__shotReport() : null');
              if (!report) throw new Error(`${side}: the page published no shot report (self-check failed or ?shot= not applied)`);
              const problems = checkShotReport(report, { ...job, viewport: { width: job.width, height: job.height } }, { expectFamily: side === 'shadcn' && referenceFont === 'geist' ? 'Geist' : null });
              if (problems.length) throw new Error(`${side} ${captureFileName(componentFilter, side, job)}: ${problems.join('; ')}`);
              const shot = await page.send('Page.captureScreenshot', { format: 'png' });
              return { report, png: Buffer.from(shot.data, 'base64') };
            });
            let result;
            try {
              result = await withRetry(
                async () => {
                  try { return { ok: true, ...(await one()) }; } catch (error) { return { ok: false, error }; }
                },
                (r) => !r.ok && /Chrome|CDP|timed out/i.test(String(r.error?.message)),
                { onRetry: (r) => console.log(`retrying ${side} capture: ${String(r.error?.message).split('\n')[0]}`) },
              );
            } catch (error) {
              throw error;
            }
            if (!result.ok) throw result.error;
            await writeFile(file, result.png);
            digests[captureFileName(componentFilter, side, job)] = sha256(result.png);
            observed[`${side}:${captureFileName(componentFilter, side, job)}`] = result.report;
          }
          console.log(`captured ${componentFilter} ${job.theme}-${job.viewport}-${job.state}-${job.direction}${job.groupWidth ? `-gw${job.groupWidth}` : ''}`);
        }
      } finally {
        cdp.closeServer();
        cdpServed = cdp.served;
      }
      const manifest = buildCaptureManifest({
        component: componentFilter,
        jobs,
        invocationId,
        candidate: withServed(served, cdp.served),
        digests,
        observed,
        referenceFont: referenceFont === 'lato' ? null : { mode: referenceFont, family: REFERENCE_FONTS[referenceFont].family, release: REFERENCE_FONTS[referenceFont].release, files: refFontNow.files, scripts: 'latin only; Noto Sans Arabic for lang=ar is not staged' },
        reference: { pin: SHADCN_PIN, style: 'new-york-v4', browser: execFileSync(chrome, ['--version']).toString().trim() },
        command: actualCommand,
      });
      await writeFile(join(outDir, `${componentFilter}-captures.json`), JSON.stringify(manifest, null, 2));
      manifestFinalized = true;
      captureOutput = { manifest: `${componentFilter}-captures.json`, pairs: jobs.length, invocationId };
      console.log(`\nWrote ${jobs.length * pages.length} PNGs and ${componentFilter}-captures.json to ${outDir}`);
    }
  }

  // Final provenance: the bytes the measured pages AND the capture pages were served.
  candidate = withServed(served, cdpServed);

  // #276: `--component` narrows the compared targets (capture is unchanged).
  const targets = componentFilter
    ? TARGETS.filter((t) => (t.component ?? t.name.split(/[-\s]/)[0]) === componentFilter)
    : TARGETS;
  if (targets.length === 0) throw new Error(`--component ${componentFilter}: no matching targets`);
  // Only the gaps keyed to the selected targets can match in a scoped run.
  const knownGaps = scopeKnownGaps(KNOWN_GAPS, targets);
  const findings = [
    ...diffReports(reports, targets, PROPERTIES),
    ...diffBounds(bounds, targets, BOUNDS_FIELDS),
  ];
  console.log('');
  console.log(formatFindings(findings, NOT_COMPARABLE));

  // #411: gate CI on a *new* regression only — known-gaps.mjs's KNOWN_GAPS
  // is the baseline/allowlist for the 34 real, pre-existing gaps #406's own
  // first run already found (see that file's own doc and README.md's
  // "Computed-style diff workflow"); without this partition, wiring this
  // script into CI as a required check would be red on arrival.
  // Stale entries are only judged when the default scenario ran in both themes
  // (a one-theme run cannot tell a fixed gap from one that only shows in the
  // other theme); non-default scenarios never reuse the default gaps.
  const staleCheck = measuredThemes.length === themes.length;
  if (!staleCheck) console.log(`\nStale known-gap checking skipped: only ${measuredThemes.join(', ')} measured.`);
  const { known, unknown, staleKeys } = partitionByScenario(findings, {
    scenarios,
    defaultGaps: knownGaps,
    optionalKeys: new Set([...OPTIONAL_HERE, ...candidateOptionalKeys(candidate, CANDIDATE_DEPENDENT_GAPS, CANDIDATE_PRODUCTION_TREES)]),
    valueScopes: KNOWN_GAP_VALUE_SCOPES,
    scopeContext: { candidate: isStampedCandidate(candidate, CANDIDATE_PRODUCTION_TREES) },
    staleCheck,
  });
  if (known.length > 0) {
    console.log(`\n${known.length} known (allowlisted) gap(s) found, not failing the build:`);
    for (const f of known) {
      console.log(`  - ${f.target} @ ${f.combo}, ${f.property}: ${knownGaps[`${f.target}/${f.property}`]}`);
    }
  }
  if (staleKeys.length > 0) {
    console.log(`\n${staleKeys.length} known-gaps.mjs entry(ies) matched nothing this run (stale — the gap may already be fixed; remove the entry so a regression here is caught again):`);
    for (const key of staleKeys) {
      console.log(`  - ${key}`);
    }
  }

  if (unknown.length > 0) {
    console.log(`\n${unknown.length} NEW mismatch(es) (not in known-gaps.mjs) found across ${Object.keys(reports).length} (theme, width, focus) combinations.`);
  }
  // #1208: release mode fails a component that captured no measurement at all.
  const unmeasured = runMode === 'release' ? componentsWithoutMeasurements(reports, targets) : [];
  if (unmeasured.length > 0) {
    console.error(`\nrelease mode: no measurement for component(s): ${unmeasured.join(', ')}`);
    process.exitCode = 1;
  }
  if (unknown.length > 0 || staleKeys.length > 0) {
    // A stale entry fails the build too, not just a new mismatch — same
    // "fail loud, no silent drift" discipline as the repo's cbindgen/
    // audit.toml trackers: a dead allowlist entry would otherwise let a
    // *regression* of that exact gap pass silently forever once the fix
    // that made it stale is reverted or partially undone.
    process.exitCode = 1;
  } else if (findings.length === 0) {
    console.log('\nNo mismatches found.');
  } else {
    console.log('\nNo new mismatches found (only known, allowlisted gaps).');
  }

  if (exportPath) {
    const cases = buildCases(reports, targets, PROPERTIES);
    const shadcnRaw = {};
    for (const [combo, { shadcn }] of Object.entries(reports)) {
      shadcnRaw[combo] = shadcn;
    }
    const chromeVersion = execFileSync(chrome, ['--version']).toString().trim();
    const payload = {
      oracle: {
        id: 'shadcn-ui',
        version: `${SHADCN_PIN} (captured with ${chromeVersion})`,
        source: 'examples/shadcn-parity/shadcn.html',
        viewports,
      },
      known_gaps: Object.entries(knownGaps),
      cases,
      shadcn_raw: shadcnRaw,
    };
    await writeFile(exportPath, JSON.stringify(payload, null, 2));
    console.log(`\nExported ${cases.length} cases to ${exportPath}`);
  }

  if (reportPath) {
    const chromeVersion = execFileSync(chrome, ['--version']).toString().trim();
    const result = buildResult({
      scenarios, themes: measuredThemes, valueScopes: KNOWN_GAP_VALUE_SCOPES, scopeContext: { candidate: isStampedCandidate(candidate, CANDIDATE_PRODUCTION_TREES) },
      run: { invocationId, outputs: { captures: captureOutput, export: exportPath ?? null }, outcome: unknown.length > 0 ? 'new-mismatches' : staleKeys.length > 0 ? 'stale-known-gaps' : unmeasured.length > 0 ? 'release-unmeasured' : 'clean', exitCode: unknown.length > 0 || staleKeys.length > 0 || unmeasured.length > 0 ? 1 : 0, mode: runMode, unmeasured, newMismatches: unknown.length, staleKeys, staleChecked: staleCheck, component: componentFilter }, reports, bounds, fontReports, targets, properties: PROPERTIES, boundsFields: BOUNDS_FIELDS,
      knownGaps,
      unverified: deriveUnverified(componentFilter ? UNVERIFIED.filter((u) => u.component === componentFilter || u.component === componentArgValue) : UNVERIFIED, { scenarios, measuredThemes, allThemes: themes }),
      reference: { pin: SHADCN_PIN, style: 'new-york-v4', browser: chromeVersion, font: { mode: referenceFont, family: REFERENCE_FONTS[referenceFont].family, release: REFERENCE_FONTS[referenceFont].release ?? null, files: refFontNow.files } },
      candidate,
      referenceFont,
      command: actualCommand,
    });
    await finalize(reportPath, result);
    console.log(`\nWrote ${result.results.length} measured rows (${result.summary.gap} gap, ${result.summary.unverified} unverified) to ${reportPath}`);
  }
} finally {
  server.close();
}
