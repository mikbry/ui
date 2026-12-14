// Verify the captured compositor samples, rather than nominal timer delays.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { readFile } from 'node:fs/promises';

// Compare with #706 even when the current checkout already has the border fix.
const root = new URL('../../../', import.meta.url);
const baseline = '8a7ceaa0e065757a9819a13d22aca1b35e5fa881:docs/reports/focus-ring-461/measurements.json';
const before = JSON.parse(execFileSync('git', ['show', baseline], { cwd: root, encoding: 'utf8' }));
const capture = process.env.FOCUS_CAPTURE_OUT != null
  ? resolve(process.env.FOCUS_CAPTURE_OUT, 'measurements.json')
  : new URL('target/focus-ring-461/measurements.json', root);
const after = JSON.parse(await readFile(capture, 'utf8'));
assert.equal(after.results.length, 8);
for (const record of after.results) {
  assert.equal(record.samples.length, 6, record.label);
  assert.equal(record.setup.reducedMedia, record.reduced);
  if (record.pane === 'webgpu') assert.equal(record.setup.reducedRuntime, record.reduced);
  const expected = record.theme === 'light' ? [161, 161, 161, 255] : [115, 115, 115, 255];
  const focused = record.samples.filter(s => s.requestedDelayMs >= 0);
  for (const sample of focused) assert.deepEqual(sample.border, expected, record.label);
  const settled = focused.at(-1);
  const at150 = focused.find(s => s.requestedDelayMs === 150);
  assert.deepEqual(at150.ring, settled.ring, record.label);
  if (record.pane === 'webgpu' && record.reduced) {
    for (const sample of focused) assert.deepEqual(sample.ring, settled.ring, record.label);
  } else {
    assert.notDeepEqual(focused[0].ring, settled.ring, record.label);
  }
  const baseline = before.results.find(r => r.label === record.label);
  assert.ok(baseline, record.label);
  const maxBorderError = samples => Math.max(...samples
    .filter(s => s.requestedDelayMs >= 0)
    .flatMap(s => s.border.slice(0, 3).map((v, i) => Math.abs(v - expected[i]))));
  console.log(`${record.label}: max sampled border error ${maxBorderError(baseline.samples)} -> ${maxBorderError(record.samples)}`);
}
console.log('PASS: 40 focused border samples, normal intermediate halos, reduced canvas endpoints, and 150 ms requested-delay endpoints.');
