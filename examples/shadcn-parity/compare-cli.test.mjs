// #276: the --component pre-flight, exercised through the real CLI. These
// never open Chrome or start the fixture server: unknown ids must fail fast
// and planned ids must answer with a structured unverified result.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('./compare-computed-styles.mjs', import.meta.url));
const run = (...args) => spawnSync(process.execPath, [script, ...args], { encoding: 'utf8', timeout: 15000 });

test('an unknown component fails fast with the supported list and exit 2', () => {
  const r = run('--component', 'bogus');
  assert.equal(r.status, 2);
  assert.match(r.stderr, /unknown --component "bogus"/);
  assert.match(r.stderr, /supported: .*button/);
  assert.doesNotMatch(r.stdout, /captured/);
});

test('a known page without a fixture writes an unverified-only report and exits 0', () => {
  const dir = mkdtempSync(join(tmpdir(), 'parity-cli-'));
  try {
    const path = join(dir, 'popover.json');
    const r = run('--component', 'popover', '--report', path);
    assert.equal(r.status, 0);
    const report = JSON.parse(readFileSync(path, 'utf8'));
    assert.equal(report.schema, 'mikui-parity-result/1');
    assert.deepEqual(report.results, []);
    assert.equal(report.summary.measured, 0);
    assert.equal(report.unverified[0].component, 'popover');
    assert.equal(report.unverified[0].status, 'unverified');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// #276: --verify runs without Chrome; an unreadable manifest is unverified.
test('--verify on an unreadable manifest reports unverified and exits 1', () => {
  const dir = mkdtempSync(join(tmpdir(), 'parity-verify-'));
  try {
    const out = join(dir, 'v.json');
    const r = run('--verify', join(dir, 'missing.json'), '--report', out);
    assert.equal(r.status, 1);
    const v = JSON.parse(readFileSync(out, 'utf8'));
    assert.equal(v.schema, 'mikui-parity-verification/1');
    assert.equal(v.status, 'unverified');
    assert.equal(v.problems[0].code, 'manifest-unreadable');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
