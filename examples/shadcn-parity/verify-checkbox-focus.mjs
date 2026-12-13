// Independent compositor recheck of the opt-in #276 palette/focus candidate.
// Archived geometry evidence remains owned by verify-checkbox-canvas --retained.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { decodeFilmstrip } from './checkbox-png.mjs';
import { measurePaint, assertBoxGeometry, geometryNegativeControls } from './checkbox-pixels.mjs';
import { buildSources } from './checkbox-sources.mjs';

const root = resolve(process.argv[2] ?? 'docs/reports/checkbox-276/canvas-focus/space-repeat-shell');
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const sources = await buildSources();
const reports = [];
const canvasCrops = new Map();
let controls = 0;
for (const lane of ['slug', 'bitmap']) for (const paint of ['legacy', 'measured']) {
  const dir = resolve(root, `${paint}-${lane}`);
  const report = JSON.parse(await readFile(resolve(dir, 'measurements.json'), 'utf8'));
  assert.equal(report.status, 'complete');
  assert.equal(report.canvasPaint, paint);
  assert.equal(report.canvasLane, lane);
  assert.equal(report.canvasGeometry, 'measured');
  assert.equal(report.geometryRequired, true);
  assert.equal(report.canvasGeometryGate, 'pass');
  assert.equal(report.domVisualGate, 'pass');
  assert.equal(report.canvasVisualParity, 'not-established');
  assert.deepEqual(report.buildSourceSha256, sources, 'current Rust build inputs');
  for (const [path, hash] of Object.entries(report.sourceSha256)) {
    // The independent verifier does not produce the captured pixels.
    if (path === 'examples/shadcn-parity/verify-checkbox-focus.mjs') continue;
    assert.equal(sha(await readFile(path)), hash, `${path}: current capture input`);
  }
  for (const [field, path] of [['domWasmSha256', 'pkg'], ['canvasWasmSha256', 'pkg-canvas']])
    assert.equal(report[field], sha(await readFile(`examples/shadcn-parity/${path}/shadcn_parity_bg.wasm`)));
  const crops = new Map();
  assert.equal(report.records.length, 6);
  for (const record of report.records) {
    const name = `${record.pane}-${record.theme}.png`;
    const png = await readFile(resolve(dir, name));
    assert.equal(sha(png), report.filmstripSha256[name]);
    const crop = decodeFilmstrip(png);
    crops.set(`${record.pane}-${record.theme}`, crop);
    assert.equal(record.samples.length, 9);
    assert(record.inputEvents.length > 0 && record.inputEvents.every(e => e.trusted));
    assert(record.inputEvents.some(e => e.key === ' ' && e.repeat));
    if (record.pane !== 'webgpu') continue;
    canvasCrops.set(`${paint}-${lane}-${record.theme}`, crop);
    assert.deepEqual(record.spaceGesture.phases.map(p => p.phase), ['keydown', 'repeat-1', 'repeat-2', 'repeat-3', 'keyup']);
    for (const phase of record.spaceGesture.phases) {
      assert.equal(phase.focused, 'Checkbox: checked');
      assert.deepEqual(phase.position, record.spaceGesture.position);
      assert.equal(phase.submissions, record.spaceGesture.phases[0].submissions);
    }
    const spaces = record.inputEvents.filter(e => e.type === 'keydown' && e.code === 'Space');
    assert.equal(spaces.length, 4);
    assert(spaces.every(e => e.defaultPrevented && e.focusedAfter === 'Checkbox: checked'));
    assert.deepEqual(spaces.map(e => e.repeat), [false, true, true, true]);
    assert.equal(record.unrelatedSpace.focusedBefore, 'RadioGroup');
    assert.equal(record.unrelatedSpace.trusted, true);
    assert.equal(record.unrelatedSpace.repeat, true);
    assert.equal(record.unrelatedSpace.defaultPrevented, false);
    assert.equal(record.lane.hasSlugFont, String(lane === 'slug'));
    if (lane === 'slug') assert(record.lane.slugBytes > 0);
    const surfaces = record.lane.gpu.configurations.filter(c => c.canvasId === 'mikui-canvas');
    assert(surfaces.length > 0);
    assert(surfaces.every(c => record.lane.gpu.adapters[c.adapterIndex]?.deviceRequested));
    for (let i = 0; i < 9; i++) {
      const sample = record.samples[i], pixels = crop(i);
      assert.deepEqual(measurePaint(pixels).paint, sample.paint, 'independently decoded paint');
      if (i < 4) {
        assertBoxGeometry(pixels, 16);
        assert.deepEqual(geometryNegativeControls(pixels, 16), sample.geometryProof.negativeControls);
        controls += 4;
      }
      if (paint === 'measured') {
        const span = ['focus-unchecked', 'space-checked', 'click-unchecked'].includes(sample.state) ? 22 : 16;
        assert.equal(measurePaint(pixels).geometry.horizontal.span, span, `${sample.state}: actual box/halo extent`);
      }
    }
  }
  // Recompute every retained metric from independently decoded screenshots.
  for (const comparison of report.comparisons) {
    const actual = crops.get(`${comparison.pane}-${comparison.theme}`);
    const reference = crops.get(`shadcn-${comparison.theme}`);
    for (let i = 0; i < 9; i++) {
      const a = actual(i), b = reference(i);
      let error = 0, mismatches = 0;
      for (let p = 0; p < a.length; p += 4) {
        let max = 0;
        for (let c = 0; c < 3; c++) { const d = Math.abs(a[p+c] - b[p+c]); error += d; max = Math.max(max, d); }
        if (max > 8) mismatches++;
      }
      assert.equal(comparison.states[i].pixelEvidence, 'measured');
      assert.equal(comparison.states[i].meanAbsoluteRgbError, error / 4800);
      assert.equal(comparison.states[i].mismatchedPixels, mismatches);
      if (comparison.pane === 'mikui') {
        assert(error / 4800 <= 0.2); assert.equal(mismatches, 0);
      }
    }
  }
  reports.push(report);
}
assert.equal(controls, 128);
for (const report of reports.slice(1)) {
  assert.equal(report.canvasWasmSha256, reports[0].canvasWasmSha256);
  assert.equal(report.domWasmSha256, reports[0].domWasmSha256);
}
for (const theme of ['light', 'dark']) for (const paint of ['legacy', 'measured']) {
  const slug = canvasCrops.get(`${paint}-slug-${theme}`);
  const bitmap = canvasCrops.get(`${paint}-bitmap-${theme}`);
  for (let i = 0; i < 9; i++) {
    assert.deepEqual(slug(i), bitmap(i), `${paint}/${theme}/${i}: identical Canvas RGBA across text lanes`);
  }
}
console.log('PASS: independent current-source screenshot, DOM, 16px geometry, trusted input, adapter/device and focus extent checks in both themes/text lanes; 128 negative controls. Full canvas parity is not established.');
