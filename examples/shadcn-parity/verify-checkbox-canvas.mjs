// Offline gate for real Chrome captures; never equate size with visual parity.
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';

const root = new URL('../../docs/reports/checkbox-276/canvas-geometry/', import.meta.url);
const load = async name => JSON.parse(await readFile(new URL(`${name}/measurements.json`, root), 'utf8'));
const original = await load('before-slug');
const summary = { status: 'incomplete', crop: '40x40, DPR 1; channel tolerance 8', rows: [] };
const shared = ['crates/web/styles.css', 'crates/wgpu/src/components/checkbox.rs',
  'crates/wgpu/src/bridge.rs', 'crates/wgpu/src/theme.rs', 'crates/wgpu/src/walker.rs'];
const sha = data => createHash('sha256').update(data).digest('hex');

for (const lane of ['slug', 'bitmap']) {
  const before = await load(lane === 'slug' ? 'legacy-slug' : 'before-bitmap');
  const after = await load(`after-${lane}`);
  for (const [path, hash] of Object.entries(after.sourceSha256))
    assert.equal(hash, sha(await readFile(new URL(`../../${path}`, import.meta.url))), `${path}: final measured source`);
  assert.equal(after.canvasWasmSha256, sha(await readFile(new URL('./pkg-canvas/shadcn_parity_bg.wasm', import.meta.url))));
  assert.equal(after.domWasmSha256, sha(await readFile(new URL('./pkg/shadcn_parity_bg.wasm', import.meta.url))));
  for (const [report, size] of [[before, 18], [after, 16]]) {
    assert.equal(report.status, 'complete');
    assert.equal(report.domVisualGate, 'pass');
    assert.equal(report.canvasLane, lane);
    assert.equal(report.records.length, 6);
    assert.deepEqual(report.sourceSha256, after.sourceSha256, 'same source in controlled A/B');
    assert.equal(report.canvasWasmSha256, after.canvasWasmSha256, 'same bundle in controlled A/B');
    for (const [name, hash] of Object.entries(report.filmstripSha256)) {
      const directory = report === after ? `after-${lane}` : lane === 'slug' ? 'legacy-slug' : 'before-bitmap';
      assert.equal(hash, sha(await readFile(new URL(`${directory}/${name}`, root))), 'retained screenshot hash');
    }
    for (const path of shared) {
      assert.equal(report.sourceSha256[path], original.sourceSha256[path], `${path}: shared defaults preserved`);
      assert.equal(report.sourceSha256[path], sha(await readFile(new URL(`../../${path}`, import.meta.url))));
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
      for (const sample of record.samples.slice(0, 4)) {
        assert.equal(sample.paint.horizontal.span, size, `${lane}/${record.theme}/${sample.state} painted width`);
        assert.equal(sample.paint.vertical.span, size, `${lane}/${record.theme}/${sample.state} painted height`);
      }
      for (let i = 1; i < 4; i++) {
        assert.equal(record.centers[i][0] - record.centers[i-1][0], size + 16, 'box plus unchanged gap');
        assert.equal(record.centers[i][1], record.centers[0][1]);
      }
    }
  }
  for (const theme of ['light', 'dark']) {
    const record = (report, pane = 'webgpu') => report.records.find(r => r.theme === theme && r.pane === pane);
    const states = report => report.comparisons.find(r => r.theme === theme && r.pane === 'webgpu').states;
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
summary.status = 'pass';
await writeFile(new URL('summary.json', root), JSON.stringify(summary, null, 2) + '\n');
console.log('PASS: Chrome 18→16px geometry in both text lanes/themes; trusted input, DOM parity and shared colors preserved; full canvas parity remains open.');
