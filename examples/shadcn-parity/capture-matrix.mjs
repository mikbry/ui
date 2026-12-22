// #1214: captures the six compared families from the pinned reference and the
// Web renderer in Chrome and from the Graphics renderer offscreen, validates
// the inputs, measures text ink and corner curvature, and writes a manifest,
// metrics and one contact sheet per family. See README.md "Capture matrix".
//
//   ./build.sh && node capture-matrix.mjs --out-dir <dir>
import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { arch, homedir, hostname, platform, tmpdir, userInfo } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildCandidate, decodePng, fontFromObserved, matrixKey, validateMatrixCaptures } from './compare-lib.mjs';
import { MATRIX_FAMILIES, SHADCN_PIN, SHADCN_STYLE } from './parity-targets.mjs';
import { bundleIdentity, readBuildStamp, safeToolingIdentity, sha256, sourceIdentity } from './provenance.mjs';
import { comparableCurvature, compareToReference, decodePixels, textInk } from './matrix-metrics.mjs';
import { contactSheetHtml, FONT_FILES, imageName, matrixRequests, metricsTable, redact, SOURCE_PAGE, SOURCES, THEMES, VIEWPORT_WIDTH } from './matrix-jobs.mjs';
import { captureShot } from './shot-capture.mjs';

const here = resolve(fileURLToPath(import.meta.url), '..');
const root = resolve(here, '../..');

const args = process.argv.slice(2);
if (args.length !== 2 || args[0] !== '--out-dir' || args[1].startsWith('--')) {
  console.error('usage: node examples/shadcn-parity/capture-matrix.mjs --out-dir <dir>');
  process.exit(2);
}
const outDir = resolve(args[1]);
const images = join(outDir, 'images');
const PATHS = [[root, '<repo>'], [outDir, '<out>'], [homedir(), '~'], [tmpdir(), '<tmp>']];
const NAMES = [[userInfo().username, '<user>'], [hostname(), '<host>'], [hostname().split('.')[0], '<host>']];
const clean = (text) => redact(text, PATHS, NAMES);

// No stale evidence: only the files this command writes are removed.
mkdirSync(images, { recursive: true });
for (const name of ['manifest.json', 'metrics.json', 'metrics.md', ...Object.keys(MATRIX_FAMILIES).map((f) => `${f}.png`)]) rmSync(join(outDir, name), { force: true });

const fontDigests = Object.fromEntries(Object.values(FONT_FILES).map((file) => [file, sha256(readFileSync(join(here, 'fonts/lato', file)))]));
const requests = matrixRequests(fontDigests);
for (const request of requests) rmSync(join(images, imageName(request)), { force: true });

const git = (...a) => execFileSync('git', a, { cwd: root }).toString().trim();
const revision = {
  commit: git('rev-parse', 'HEAD'),
  modified: git('status', '--porcelain') !== '',
  cratesTree: git('rev-parse', 'HEAD:crates'),
};
const chromeBinary = process.env.CHROME_BIN ?? (platform() === 'darwin' ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const browser = execFileSync(chromeBinary, ['--version']).toString().trim();
// Named as the native binary names them, so one machine reads the same everywhere.
const host = {
  os: { darwin: 'macos', win32: 'windows' }[platform()] ?? platform(),
  arch: { arm64: 'aarch64', x64: 'x86_64' }[arch()] ?? arch(),
};

const captures = {};
const failed = (request, reason) => { captures[matrixKey(request)] = { image: { ok: false, reason: clean(reason) } }; };
const store = (request, png, observed, extra) => {
  writeFileSync(join(images, imageName(request)), png);
  captures[matrixKey(request)] = { image: { ...decodePng(png), sha256: sha256(png) }, observed, ...extra };
};

// Browser sources, through the same capture code as `--out-dir`. Importing the
// module starts its static server.
const cdp = await import('./measure-input-text.mjs');
const candidate = buildCandidate({ source: sourceIdentity(), bundle: bundleIdentity(here), stamp: readBuildStamp(here), tooling: safeToolingIdentity() });
try {
  for (const request of requests.filter((r) => SOURCE_PAGE[r.source])) {
    const entry = MATRIX_FAMILIES[request.family];
    const url = `http://127.0.0.1:${cdp.port}/${SOURCE_PAGE[request.source]}.html?theme=${request.theme}&focus=${entry.focus[request.state]}&matrix=1&shot=${encodeURIComponent(entry.wrapper)}`;
    try {
      // No check here: every observation is validated together below.
      const { report, png } = await captureShot(cdp, { url, width: request.width, height: request.height, side: request.source, label: imageName(request), check: () => [] });
      const font = fontFromObserved(report);
      const loaded = report.fonts.faces.filter((f) => f.family === 'Lato' && f.status === 'loaded');
      const digests = Object.fromEntries(loaded.map((face) => {
        const file = FONT_FILES[face.weight] ?? `Lato weight ${face.weight}`;
        return [file, [...(cdp.served[`/fonts/lato/${file}`] ?? ['not served'])].join(' ')];
      }));
      store(request, png, {
        theme: report.theme,
        state: report.state,
        direction: report.direction,
        viewport: { width: report.viewport.width, height: report.viewport.height },
        scale: report.viewport.dpr,
        font: { resolved: font?.resolved ?? null, loaded: font?.matches ?? false, digests },
        box: report.box,
        text: report.text,
      }, { browser, removedRules: report.removedRules });
      console.log(`captured ${imageName(request)}`);
    } catch (error) {
      failed(request, error.message);
      console.error(clean(`${imageName(request)}: ${error.message}`));
    }
  }
} catch (error) {
  cdp.closeServer();
  throw error;
}

// Graphics source: one run of the native binary per family.
const nativeDir = mkdtempSync(join(tmpdir(), 'mikui-parity-matrix-'));
try {
  for (const [family, entry] of Object.entries(MATRIX_FAMILIES)) {
    const wanted = requests.filter((r) => r.family === family && r.source === 'graphics');
    const run = spawnSync('cargo', [
      'run', '--release', '-p', 'wgpu-screenshot', '--features', 'offscreen', '--bin', 'shadcn-parity-screenshot', '--',
      '--component', family, '--theme', THEMES.length === 2 ? 'both' : THEMES[0],
      '--width', String(VIEWPORT_WIDTH), '--height', String(entry.height),
      ...Object.keys(entry.focus).flatMap((state) => ['--state', state]),
      '--out-dir', nativeDir,
    ], { cwd: root, encoding: 'utf8', maxBuffer: 1 << 26 });
    if (run.status !== 0) {
      const reason = `native capture failed: ${(run.stderr ?? String(run.error)).trim().split('\n').slice(-6).join(' | ')}`;
      for (const request of wanted) failed(request, reason);
      console.error(clean(`${family}: ${reason}`));
      continue;
    }
    const manifest = JSON.parse(readFileSync(join(nativeDir, family, 'manifest-slug.json'), 'utf8'));
    for (const request of wanted) {
      const shot = manifest.captures.find((c) => c.theme === request.theme && c.state === request.state);
      if (!shot || !existsSync(join(nativeDir, family, shot.file))) {
        failed(request, 'the native binary wrote no such capture');
        continue;
      }
      const source = join(nativeDir, family, shot.file);
      copyFileSync(source, join(images, imageName(request)));
      store(request, readFileSync(source), {
        theme: shot.observedTheme,
        state: shot.stateObserved ? shot.state : null,
        direction: shot.direction,
        // The viewport is the logical size; the scale compares it with the pixels read back.
        viewport: { width: shot.viewport.width, height: shot.viewport.height },
        scale: shot.pixels.width / shot.viewport.width,
        font: { resolved: shot.measure.fontResolved, loaded: shot.measure.fontResolved === 'Lato', digests: manifest.fontDigests },
        box: shot.measure.box,
        text: shot.measure.text,
      }, { adapter: { name: shot.adapter, backend: shot.graphicsBackend, deviceType: shot.deviceType }, host: manifest.host });
      console.log(`captured ${imageName(request)}`);
    }
  }
} finally {
  rmSync(nativeDir, { recursive: true, force: true });
}

const failures = validateMatrixCaptures(requests, captures);
// The browser sources must come from a bundle built from this source.
if (candidate.evidence !== 'current') {
  failures.push({ source: 'web', family: '*', state: '*', theme: '*', field: 'bundle', expected: 'current (run ./build.sh)', actual: candidate.evidence });
}
const manifest = {
  schema: 'mikui-parity-matrix/1',
  command: 'node examples/shadcn-parity/capture-matrix.mjs --out-dir <dir>',
  ...revision,
  bundle: { evidence: candidate.evidence, reason: candidate.reason ?? null, digest: candidate.bundle?.digest ?? null },
  reference: { pin: SHADCN_PIN, style: SHADCN_STYLE },
  removedSelectors: [...new Set(Object.values(captures).flatMap((c) => c.removedRules ?? []))].sort(),
  failures,
  images: requests.map((request) => {
    const got = captures[matrixKey(request)];
    return {
      file: `images/${imageName(request)}`,
      family: request.family,
      state: request.state,
      theme: request.theme,
      source: request.source,
      direction: got?.observed?.direction ?? null,
      viewport: got?.observed?.viewport ?? null,
      scale: got?.observed?.scale ?? null,
      ...revision,
      host: got?.host ?? host,
      ...(got?.adapter ? { adapter: got.adapter } : { browser: got?.browser ?? browser }),
      reference: { pin: SHADCN_PIN, style: SHADCN_STYLE },
      fonts: got?.observed?.font ?? null,
      box: got?.observed?.box ?? null,
      text: got?.observed?.text ?? null,
      sha256: got?.image?.sha256 ?? null,
    };
  }),
};
const writeText = (name, text) => writeFileSync(join(outDir, name), clean(text));
writeText('manifest.json', `${JSON.stringify(manifest, null, 2)}\n`);
if (failures.length) {
  cdp.closeServer();
  for (const f of failures) console.error(clean(`FAIL ${f.source} ${f.family}/${f.state}/${f.theme}: ${f.field} expected ${f.expected}, got ${f.actual}`));
  console.error(`capture matrix: ${failures.length} validation failures; nothing was measured`);
  process.exit(1);
}

// Metrics, each image cropped by its own recorded bounds. The three sources of
// one family, state and theme are measured together, on the same contour.
const measured = new Map();
for (const reference of requests.filter((r) => r.source === 'reference')) {
  const group = SOURCES.map((source) => {
    const request = { ...reference, source };
    const got = captures[matrixKey(request)];
    return { request, got, image: decodePixels(readFileSync(join(images, imageName(request)))), box: got.observed.box };
  });
  const entry = MATRIX_FAMILIES[reference.family];
  const corners = comparableCurvature(group, entry.border);
  group.forEach(({ request, got, image }, i) => {
    const noInk = entry.noInk?.[request.state];
    measured.set(matrixKey(request), {
      ink: noInk ? { reason: noInk } : textInk(image, got.observed.text.bounds, got.observed.text.color),
      corners: corners[i],
    });
  });
}
const metrics = requests.map((request) => ({
  family: request.family,
  state: request.state,
  theme: request.theme,
  source: request.source,
  ...compareToReference(measured.get(matrixKey(request)), measured.get(matrixKey({ ...request, source: 'reference' }))),
}));
writeText('metrics.json', `${JSON.stringify({ schema: 'mikui-parity-metrics/1', ...revision, metrics }, null, 2)}\n`);
writeText('metrics.md', metricsTable(metrics));

// Contact sheets, rendered by Chrome from the images themselves.
try {
  for (const [family, entry] of Object.entries(MATRIX_FAMILIES)) {
    const uri = (r) => `data:image/png;base64,${readFileSync(join(images, imageName(r))).toString('base64')}`;
    const rows = Object.keys(entry.focus).flatMap((state) => THEMES.map((theme) => ({
      state,
      theme,
      images: Object.fromEntries(requests.filter((r) => r.family === family && r.state === state && r.theme === theme).map((r) => [r.source, uri(r)])),
    })));
    const html = contactSheetHtml({ family, rows, width: entry.sheetWidth, height: entry.height });
    await cdp.withPage(`data:text/html,${encodeURIComponent('<html data-smoke="pass"><body style="margin:0;display:inline-block"></body></html>')}`, async (page) => {
      const size = await cdp.evaluate(page, `(async () => {
        document.body.innerHTML = ${JSON.stringify(html)};
        await Promise.all([...document.images].map((i) => i.decode()));
        const r = document.querySelector('table').getBoundingClientRect();
        return { width: Math.ceil(r.width), height: Math.ceil(r.height) };
      })()`, { awaitPromise: true });
      await page.send('Emulation.setDeviceMetricsOverride', { ...size, deviceScaleFactor: 1, mobile: false });
      const shot = await page.send('Page.captureScreenshot', { format: 'png' });
      writeFileSync(join(outDir, `${family}.png`), Buffer.from(shot.data, 'base64'));
    });
  }
} finally {
  cdp.closeServer();
}
console.log(`\ncapture matrix: ${requests.length} images, manifest.json, metrics.json, metrics.md and ${Object.keys(MATRIX_FAMILIES).length} contact sheets written`);
