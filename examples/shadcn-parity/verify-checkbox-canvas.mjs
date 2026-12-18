// Offline gate for real Chrome captures; never equate size with visual parity.
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { measurePaint, assertBoxGeometry, geometryNegativeControls } from './checkbox-pixels.mjs';
import { decodeFilmstrip } from './checkbox-png.mjs';
import { buildSources } from './checkbox-sources.mjs';

assert(process.argv.slice(2).every(arg => arg === '--retained'), 'known verifier arguments');
// Retained mode rechecks historical captures. The workflow's separate live
// step tests the current dev bundle, which may have newer sources.
const retainedOnly = process.argv.includes('--retained');

const root = new URL('../../docs/reports/checkbox-276/canvas-geometry/', import.meta.url);
const load = async name => JSON.parse(await readFile(new URL(`main-71fd/${name}/measurements.json`, root), 'utf8'));
const original = JSON.parse(await readFile(new URL('before-slug/measurements.json', root), 'utf8'));
const reconciliation = JSON.parse(await readFile(new URL('source-reconciliation.json', root), 'utf8'));
const summary = { status: 'incomplete', crop: '40x40, DPR 1; channel tolerance 8', rows: [] };
// The retained captures key their sources by the paths they had when they
// were recorded, before the crate moved from crates/wgpu to crates/graphics
// (#1179). Look them up under those names; read files at their current path.
const recorded = path => `crates/wgpu/src/${path}`;
const currentPath = path => path.replace(/^crates\/wgpu\//, 'crates/graphics/');
const shared = ['crates/web/styles.css', recorded('components/checkbox.rs'),
  recorded('bridge.rs'), recorded('theme.rs')];
const sha = data => createHash('sha256').update(data).digest('hex');
const currentBuildSources = retainedOnly ? null : await buildSources();
let geometryControls = 0;
// The walker changed upstream only in cfg(test) probes and Badge assertions.
// Pin both audited versions; never relabel the historical capture's sources.
const walker = recorded('walker.rs');
const verifier = 'examples/shadcn-parity/verify-checkbox-canvas.mjs';
const assertDigest = (hash, label) => assert.match(hash ?? '', /^[a-f0-9]{64}$/, label);
for (const path of [walker, ...shared])
  assertDigest(original.sourceSha256[path], `${path}: recorded under its capture-time path`);
assert.equal(original.sourceSha256[walker], reconciliation.historicalWalkerSha256);
async function verifySourceMap(entries, label) {
  assert(Object.keys(entries).length > 0, `${label}: source inventory`);
  for (const [path, hash] of Object.entries(entries)) {
    assertDigest(hash, `${path}: ${label} digest`);
    // The verifier runs after capture and is not an input to its pixels.
    if (!retainedOnly && path !== verifier)
      assert.equal(sha(await readFile(new URL(`../../${currentPath(path)}`, import.meta.url))), hash, `${path}: ${label}`);
  }
}
await verifySourceMap(reconciliation.reconciledFilesSha256, 'reconciled main source');

for (const lane of ['slug', 'bitmap']) {
  const before = await load(lane === 'slug' ? 'legacy-slug' : 'before-bitmap');
  const after = await load(`after-${lane}`);
  await verifySourceMap(after.sourceSha256, 'measured source');
  assert(Object.keys(after.buildSourceSha256).length > 0, 'measured Rust source inventory');
  for (const [path, hash] of Object.entries(after.buildSourceSha256))
    assertDigest(hash, `${path}: measured Rust digest`);
  assert.equal(after.sourceSha256[walker], reconciliation.landedWalkerSha256);
  assert.equal(after.buildSourceSha256[walker], reconciliation.landedWalkerSha256);
  assertDigest(after.canvasWasmSha256, 'captured canvas bundle digest');
  assertDigest(after.domWasmSha256, 'captured DOM bundle digest');
  if (!retainedOnly) {
    assert.deepEqual(after.buildSourceSha256, currentBuildSources, 'complete measured Rust build sources');
    assert.equal(after.canvasWasmSha256, sha(await readFile(new URL('./pkg-canvas/shadcn_parity_bg.wasm', import.meta.url))));
    assert.equal(after.domWasmSha256, sha(await readFile(new URL('./pkg/shadcn_parity_bg.wasm', import.meta.url))));
  }
  for (const [report, size] of [[before, 18], [after, 16]]) {
    assert.equal(report.status, 'complete');
    assert.equal(report.domVisualGate, 'pass');
    assert.equal(report.canvasGeometryGate, 'pass');
    assert.equal(report.geometryRequired, true);
    assert.equal(report.canvasVisualParity, 'not-established');
    assert.equal(report.canvasLane, lane);
    assert.equal(report.records.length, 6);
    assert.deepEqual(report.sourceSha256, after.sourceSha256, 'same source in controlled A/B');
    assert.deepEqual(report.buildSourceSha256, after.buildSourceSha256, 'same Rust build sources in controlled A/B');
    assert.equal(report.canvasWasmSha256, after.canvasWasmSha256, 'same bundle in controlled A/B');
    assert.equal(report.domWasmSha256, after.domWasmSha256, 'same DOM bundle in controlled A/B');
    const directory = report === after ? `after-${lane}` : lane === 'slug' ? 'legacy-slug' : 'before-bitmap';
    for (const [name, hash] of Object.entries(report.filmstripSha256)) {
      assert.equal(hash, sha(await readFile(new URL(`main-71fd/${directory}/${name}`, root))), 'retained screenshot hash');
    }
    for (const path of shared) {
      assertDigest(report.sourceSha256[path], `${path}: shared source digest`);
      assert.equal(report.sourceSha256[path], original.sourceSha256[path], `${path}: shared defaults preserved`);
    }
    for (const record of report.records) {
      assert.equal(record.samples.length, 9);
      assert(record.inputEvents.length > 0 && record.inputEvents.every(e => e.trusted));
      assert(record.inputEvents.some(e => e.key === ' ' && e.repeat));
      if (record.pane !== 'webgpu') {
        for (const state of record.samples[0].observed.states) {
          assert.equal(state.width, 16); assert.equal(state.height, 16);
        }
        continue;
      }
      assert.equal(record.lane.hasSlugFont, String(lane === 'slug'));
      if (lane === 'slug') assert(record.lane.slugBytes > 0);
      const screenshotCrop = decodeFilmstrip(await readFile(new URL(`main-71fd/${directory}/webgpu-${record.theme}.png`, root)));
      for (const [index, sample] of record.samples.slice(0, 4).entries()) {
        const pixels = screenshotCrop(index);
        assertBoxGeometry(pixels, size);
        assert.deepEqual(measurePaint(pixels).paint, sample.paint, 'independently decoded screenshot paint');
        assert.deepEqual(geometryNegativeControls(pixels, size), sample.geometryProof.negativeControls);
        geometryControls += 4;
        assert.equal(sample.geometryProof.status, 'pass');
        assert.equal(sample.geometryProof.size, size);
        assert.deepEqual(sample.geometryProof.negativeControls, ['wrong-size', 'blank', 'shift-x-2', 'shift-y-2']);
        assert.equal(sample.geometry.tolerance, 0);
        for (const axis of ['horizontal', 'vertical'])
          assert.deepEqual(sample.geometry[axis], { first: (40-size)/2, last: (40+size)/2-1, span: size });
        assert.equal(sample.paint.horizontal.span, size, `${lane}/${record.theme}/${sample.state} painted width`);
        assert.equal(sample.paint.vertical.span, size, `${lane}/${record.theme}/${sample.state} painted height`);
      }
      for (let i = 1; i < 4; i++) {
        assert.equal(record.centers[i][0] - record.centers[i-1][0], size + 16, 'box plus unchanged gap');
        assert.equal(record.centers[i][1], record.centers[0][1]);
      }
    }
    for (const comparison of report.comparisons.filter(r => r.pane === 'mikui')) {
      assert.equal(comparison.states.length, 9);
      for (const state of comparison.states) {
        assert.equal(typeof state.meanAbsoluteRgbError, 'number');
        assert(state.meanAbsoluteRgbError <= 0.2, 'retained strict DOM mean RGB error');
        assert.equal(state.mismatchedPixels, 0, 'retained strict DOM channel tolerance');
      }
    }
  }
  for (const theme of ['light', 'dark']) {
    const record = (report, pane = 'webgpu') => report.records.find(r => r.theme === theme && r.pane === pane);
    const states = report => report.comparisons.find(r => r.theme === theme && r.pane === 'webgpu').states
      .map(({ pixelEvidence, ...metrics }) => metrics);
    // The true pre-edit Slug capture and same-bundle 18px replay must agree.
    if (lane === 'slug') {
      assert.deepEqual(states(original), states(before), 'legacy replay reproduces pre-edit visual errors');
      assert.deepEqual(record(original).samples.map(s => s.paint), record(before).samples.map(s => s.paint));
    } else {
      assert.deepEqual(states(before), states(await load('legacy-slug')), 'legacy Checkbox errors agree across text lanes');
      assert.deepEqual(states(after), states(await load('after-slug')), 'candidate Checkbox errors agree across text lanes');
    }
    for (let i = 0; i < 9; i++) {
      const a = record(before).samples[i], b = record(after).samples[i];
      assert.equal(a.state, b.state);
      assert.deepEqual(a.paint.center, b.paint.center, 'center state color preserved');
      // The fixed inset probe crosses marker-edge antialiasing when a
      // filled box shrinks. It is a fill probe only for unchecked/disabled
      // states; retain all other values as measurements, not equality claims.
      if (['unchecked', 'disabled', 'focus-unchecked', 'click-unchecked', 'disabled-click'].includes(a.state))
        assert.deepEqual(a.paint.inset, b.paint.inset, 'unfilled interior color preserved');
    }
    const average = report => states(report).reduce((sum, s) => sum + s.meanAbsoluteRgbError, 0) / 9;
    assert(average(after) < average(before), 'aggregate visual error improves');
    assert(states(after).some(s => s.mismatchedPixels > 0), 'remaining visual gaps are explicit');
    summary.rows.push({ lane, theme, beforeSize: [18, 18], afterSize: [16, 16],
      beforeMeanRgbError: average(before), afterMeanRgbError: average(after),
      states: states(after).map((s, i) => ({ state: s.state,
        beforeMeanRgbError: states(before)[i].meanAbsoluteRgbError,
        afterMeanRgbError: s.meanAbsoluteRgbError,
        beforeMismatchedPixels: states(before)[i].mismatchedPixels,
        afterMismatchedPixels: s.mismatchedPixels })) });
  }
}
assert.equal(geometryControls, 128, 'all retained screenshot negative controls executed');
summary.geometryNegativeControls = geometryControls;
summary.status = 'pass';
await writeFile(new URL('main-71fd/summary.json', root), JSON.stringify(summary, null, 2) + '\n');
console.log(`PASS: ${retainedOnly ? 'retained' : 'current-bundle'} Chrome 18→16px screenshot geometry in both text lanes/themes, including blank/wrong-size/displaced negative controls; trusted input, DOM parity and shared colors preserved; full canvas parity remains open.`);
