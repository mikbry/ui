// Compact review evidence; raw verifier inputs stay in the ignored target.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { decodeFilmstrip } from './checkbox-png.mjs';

const root = resolve(process.argv[2]);
const adapter = process.argv[3];
assert(['metal', 'swiftshader'].includes(adapter));
const verification = execFileSync(process.execPath, [fileURLToPath(new URL('./verify-checkbox-focus.mjs', import.meta.url)),
  root, '--indicators', `--adapter=${adapter}`], { encoding: 'utf8' }).trim();
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const runs = [];
for (const lane of ['slug', 'bitmap']) for (const variant of ['baseline', 'reference']) {
  const dir = resolve(root, `${variant}-${lane}`);
  const bytes = await readFile(resolve(dir, 'measurements.json'));
  const report = JSON.parse(bytes);
  runs.push({ lane, variant, report, dir, measurementsSha256: sha(bytes) });
}
const summary = {
  adapter, verification, canvasVisualParity: 'not-established',
  browser: runs[0].report.browser, environment: runs[0].report.environment,
  browserExecutable: runs[0].report.browserExecutable,
  reference: runs[0].report.reference, referenceSha256: runs[0].report.referenceSha256,
  dependencyLockSha256: runs[0].report.dependencyLockSha256,
  buildSourceManifestSha256: sha(JSON.stringify(runs[0].report.buildSourceSha256)),
  domWasmSha256: runs[0].report.domWasmSha256, canvasWasmSha256: runs[0].report.canvasWasmSha256,
  rawRuns: runs.map(({ lane, variant, measurementsSha256, report }) => ({ lane, variant, measurementsSha256,
    filmstripSha256: report.filmstripSha256 })),
  themes: [],
};
for (const theme of ['light', 'dark']) {
  const entries = [];
  for (const lane of ['slug', 'bitmap']) {
    const pair = runs.filter(r => r.lane === lane);
    const metrics = pair.map(({ report }) => report.comparisons.find(c => c.pane === 'webgpu' && c.theme === theme).states);
    entries.push({ lane, states: metrics[0].map((s, i) => ({ state: s.state,
      meanRgbError: [s.meanAbsoluteRgbError, metrics[1][i].meanAbsoluteRgbError],
      pixelsOver8: [s.mismatchedPixels, metrics[1][i].mismatchedPixels] })) });
  }
  const run = runs.find(r => r.lane === 'slug' && r.variant === 'reference');
  const canvas = decodeFilmstrip(await readFile(resolve(run.dir, `webgpu-${theme}.png`)));
  const reference = decodeFilmstrip(await readFile(resolve(run.dir, `shadcn-${theme}.png`)));
  const leftovers = [1, 2].map(index => {
    const a = canvas(index), b = reference(index);
    const regions = Object.fromEntries(['interior', 'box-edge', 'outside-box'].map(name =>
      [name, { pixels: 0, absoluteRgbError: 0, pixelsOver8: 0, maxChannelDelta: 0 }]));
    for (let y = 0; y < 40; y++) for (let x = 0; x < 40; x++) {
      const box = x >= 12 && x < 28 && y >= 12 && y < 28;
      const interior = x >= 13 && x < 27 && y >= 13 && y < 27;
      const r = regions[interior ? 'interior' : box ? 'box-edge' : 'outside-box'];
      const delta = [0, 1, 2].map(c => Math.abs(a[(y * 40 + x) * 4 + c] - b[(y * 40 + x) * 4 + c]));
      const max = Math.max(...delta);
      r.pixels++; r.absoluteRgbError += delta.reduce((s, d) => s + d, 0);
      r.pixelsOver8 += Number(max > 8); r.maxChannelDelta = Math.max(r.maxChannelDelta, max);
    }
    return { state: ['unchecked', 'checked', 'mixed'][index], regions };
  });
  const referenceStates = run.report.records.find(r => r.pane === 'shadcn' && r.theme === theme).samples[0].observed.states;
  summary.themes.push({ theme, comparisons: entries, candidateSlugLeftovers: leftovers,
    referenceIndicators: { checked: referenceStates[1].indicator, mixed: referenceStates[2].indicator },
    renderedAdapters: run.report.records.find(r => r.pane === 'webgpu' && r.theme === theme).lane.gpu });
}
// Optional second verified adapter: compare Canvas bytes, never the two
// independently captured shadcn references. Text lanes already agree exactly.
if (process.argv[4]) {
  const other = resolve(process.argv[4]);
  execFileSync(process.execPath, [fileURLToPath(new URL('./verify-checkbox-focus.mjs', import.meta.url)),
    other, '--indicators', `--adapter=${adapter === 'metal' ? 'swiftshader' : 'metal'}`]);
  summary.crossAdapterCanvas = [];
  for (const variant of ['baseline', 'reference']) for (const theme of ['light', 'dark']) {
    const name = `${variant}-slug/webgpu-${theme}.png`;
    const a = decodeFilmstrip(await readFile(resolve(root, name)));
    const b = decodeFilmstrip(await readFile(resolve(other, name)));
    const states = Array.from({ length: 9 }, (_, i) => {
      const aa = a(i), bb = b(i); let maxChannelDelta = 0, unequalPixels = 0;
      for (let p = 0; p < aa.length; p += 4) {
        const max = Math.max(...[0, 1, 2, 3].map(c => Math.abs(aa[p+c] - bb[p+c])));
        maxChannelDelta = Math.max(maxChannelDelta, max); unequalPixels += Number(max > 0);
      }
      return { index: i, maxChannelDelta, unequalPixels };
    });
    summary.crossAdapterCanvas.push({ variant, theme, lane: 'slug', states });
  }
}
console.log(JSON.stringify(summary, null, 2));
