// #276: the --component pre-flight, exercised through the real CLI. These
// never open Chrome or start the fixture server: unknown ids must fail fast
// and planned ids must answer with a structured unverified result.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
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

test('--verify on valid JSON with the wrong shape reports unverified instead of throwing', () => {
  const dir = mkdtempSync(join(tmpdir(), 'parity-verify-shape-'));
  try {
    for (const [name, body] of [['pairs-object', { schema: 'mikui-parity-captures/1', component: 'input-group', pairs: {} }], ['array', []], ['number', 7]]) {
      const manifest = join(dir, `${name}.json`);
      writeFileSync(manifest, JSON.stringify(body));
      const out = join(dir, `${name}-v.json`);
      const r = run('--verify', manifest, '--report', out);
      assert.equal(r.status, 1, `${name}: ${r.stderr}`);
      assert.doesNotMatch(r.stderr, /TypeError/);
      const v = JSON.parse(readFileSync(out, 'utf8'));
      assert.equal(v.status, 'unverified');
    }
    const bad = join(dir, 'bad.json');
    writeFileSync(bad, '{ not json');
    assert.equal(run('--verify', bad, '--report', join(dir, 'bad-v.json')).status, 1);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// #276: scenario flags apply to Input Group only; everything else is an explicit exit 2 (no Chrome).
test('direction/group-width with another component or the full matrix is rejected with exit 2', () => {
  for (const args of [['--component', 'button', '--direction', 'rtl'], ['--component', 'popover', '--group-width', '160'], ['--direction', 'rtl']]) {
    const r = run(...args);
    assert.equal(r.status, 2, args.join(' '));
    assert.match(r.stderr, /not supported for/);
    assert.doesNotMatch(r.stdout, /captured/);
  }
});

test('invalid scenario flag values exit 2', () => {
  assert.equal(run('--component', 'input-group', '--group-width', 'abc').status, 2);
  assert.equal(run('--component', 'input-group', '--group-width', '0').status, 2);
  assert.equal(run('--component', 'input-group', '--direction', 'up').status, 2);
});

// #276: one report lifecycle. These never need generated WASM or a browser: the
// invalidation happens before the bundle preflight, so a clean checkout (CI before build) behaves the same.
const seeded = { schema: 'mikui-parity-result/1', run: { outcome: 'clean', exitCode: 0 }, summary: { measured: 5, gap: 0 }, results: [{ status: 'pass' }] };

test('an invocation that fails early never leaves the older passing report, and keeps it aside', () => {
  for (const args of [['--component', 'input-group', '--direction', 'rtl', '--group-width', '160'], ['--component', 'bogus'], ['--direction', 'sideways']]) {
    const dir = mkdtempSync(join(tmpdir(), 'parity-stale-'));
    try {
      const path = join(dir, 'result.json');
      writeFileSync(path, JSON.stringify(seeded));
      const r = spawnSync(process.execPath, [script, ...args, '--report', path], { encoding: 'utf8', timeout: 30000, env: { ...process.env, CHROME_BIN: '/nonexistent/chrome' } });
      assert.notEqual(r.status, 0, args.join(' '));
      const marker = JSON.parse(readFileSync(path, 'utf8'));
      assert.notEqual(marker.run.outcome, 'clean');
      assert.ok(['incomplete', 'failed'].includes(marker.run.outcome), marker.run.outcome);
      assert.match(marker.run.invocationId, /^[0-9a-f-]{36}$/);
      assert.equal(marker.summary.measured, 0);
      assert.deepEqual(marker.results, []);
      assert.match(marker.command, new RegExp(`--report ${path.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`));
      const kept = readdirSync(dir).filter((n) => n.startsWith('result.json.superseded-'));
      assert.equal(kept.length, 1);
      assert.equal(JSON.parse(readFileSync(join(dir, kept[0]), 'utf8')).summary.measured, 5);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }
});

test('a failed verify invocation never leaves an older verified report', () => {
  const dir = mkdtempSync(join(tmpdir(), 'parity-verify-'));
  try {
    const path = join(dir, 'verify.json');
    writeFileSync(path, JSON.stringify({ schema: 'mikui-parity-verification/1', status: 'verified', problems: [] }));
    const r = spawnSync(process.execPath, [script, '--verify', join(dir, 'missing-captures.json'), '--report', path], { encoding: 'utf8', timeout: 30000 });
    assert.equal(r.status, 1);
    const out = JSON.parse(readFileSync(path, 'utf8'));
    assert.notEqual(out.status, 'verified');
    assert.match(out.run.invocationId, /^[0-9a-f-]{36}$/);
    assert.equal(readdirSync(dir).filter((n) => n.startsWith('verify.json.superseded-')).length, 1);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the planned-component report shares the invocation id and a final outcome', () => {
  const dir = mkdtempSync(join(tmpdir(), 'parity-planned-'));
  try {
    const path = join(dir, 'popover.json');
    assert.equal(run('--component', 'popover', '--report', path).status, 0);
    const out = JSON.parse(readFileSync(path, 'utf8'));
    assert.deepEqual([out.run.outcome, out.run.exitCode], ['unverified-only', 0]);
    assert.match(out.run.invocationId, /^[0-9a-f-]{36}$/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('an unknown --reference-font exits 2 before any browser work', () => {
  const r = run('--component', 'input-group', '--reference-font', 'comic-sans');
  assert.equal(r.status, 2);
  assert.match(r.stderr, /--reference-font must be one of lato, geist/);
});

// #276 round 6: a requested screenshot output that cannot be produced is a failure, and the active
// capture publication is invalidated and bound to the same invocation, with history preserved.
test('--out-dir for a component without paired screenshots fails instead of finishing clean', () => {
  const dir = mkdtempSync(join(tmpdir(), 'parity-out-'));
  try {
    const path = join(dir, 'result.json');
    writeFileSync(path, JSON.stringify(seeded));
    const r = spawnSync(process.execPath, [script, '--component', 'button', '--out-dir', join(dir, 'shots'), '--report', path], { encoding: 'utf8', timeout: 30000, env: { ...process.env, CHROME_BIN: '/nonexistent/chrome' } });
    assert.notEqual(r.status, 0);
    const out = JSON.parse(readFileSync(path, 'utf8'));
    assert.notEqual(out.run.outcome, 'clean');
    assert.ok(['failed', 'incomplete'].includes(out.run.outcome));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('an early failure replaces only the active capture manifest, with the same invocation id, and keeps the old one aside', () => {
  const dir = mkdtempSync(join(tmpdir(), 'parity-manifest-'));
  const other = mkdtempSync(join(tmpdir(), 'parity-history-'));
  try {
    const shots = join(dir, 'shots');
    mkdirSync(shots);
    const oldManifest = { schema: 'mikui-parity-captures/1', component: 'input-group', pairs: [{ stale: true }] };
    writeFileSync(join(shots, 'input-group-captures.json'), JSON.stringify(oldManifest));
    writeFileSync(join(other, 'input-group-captures.json'), JSON.stringify(oldManifest));
    const path = join(dir, 'result.json');
    const r = spawnSync(process.execPath, [script, '--component', 'input-group', '--out-dir', shots, '--report', path], { encoding: 'utf8', timeout: 30000, env: { ...process.env, CHROME_BIN: '/nonexistent/chrome' } });
    assert.notEqual(r.status, 0);
    const report = JSON.parse(readFileSync(path, 'utf8'));
    const active = JSON.parse(readFileSync(join(shots, 'input-group-captures.json'), 'utf8'));
    assert.equal(active.invocationId, report.run.invocationId);
    assert.deepEqual(active.pairs, []);
    assert.ok(['failed', 'incomplete'].includes(active.run.outcome));
    const kept = readdirSync(join(shots, 'superseded'));
    assert.equal(kept.length, 1);
    assert.deepEqual(JSON.parse(readFileSync(join(shots, 'superseded', kept[0]), 'utf8')).pairs, [{ stale: true }]);
    // A different, historical run directory is untouched.
    assert.deepEqual(JSON.parse(readFileSync(join(other, 'input-group-captures.json'), 'utf8')), oldManifest);
  } finally {
    rmSync(dir, { recursive: true, force: true });
    rmSync(other, { recursive: true, force: true });
  }
});
