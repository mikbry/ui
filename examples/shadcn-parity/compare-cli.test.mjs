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

// #276 round 7: command-level regressions, all runnable from a clean archive (no bundle, no Chrome).
import { writeCaptureSet, makePng } from './png-fixture.mjs';
import { existsSync } from 'node:fs';

const verifyCli = (manifestPath, reportPath) => spawnSync(process.execPath, [script, '--verify', manifestPath, '--report', reportPath], { encoding: 'utf8', timeout: 30000 });
const withTmp = (name, fn) => {
  const dir = mkdtempSync(join(tmpdir(), name));
  try { return fn(dir); } finally { rmSync(dir, { recursive: true, force: true }); }
};

test('a requested --out-dir fails for planned and unimplemented components and the full matrix, creating nothing', () => {
  for (const args of [['--component', 'popover'], ['--component', 'button'], []]) {
    withTmp('parity-planned-out-', (dir) => {
      const report = join(dir, 'result.json');
      writeFileSync(report, JSON.stringify(seeded));
      const out = join(dir, 'shots');
      const r = spawnSync(process.execPath, [script, ...args, '--out-dir', out, '--report', report], { encoding: 'utf8', timeout: 30000, env: { ...process.env, CHROME_BIN: '/nonexistent/chrome' } });
      assert.notEqual(r.status, 0, args.join(' '));
      assert.match(r.stderr, /requested output cannot be produced/);
      const result = JSON.parse(readFileSync(report, 'utf8'));
      assert.equal(result.run.outcome, 'failed');
      assert.match(result.run.invocationId, /^[0-9a-f-]{36}$/);
      assert.equal(existsSync(out), false);
    });
  }
});

test('a staging failure still replaces the active report and manifest with failures carrying the invocation id', () => {
  withTmp('parity-staging-', (dir) => {
    const shots = join(dir, 'shots');
    mkdirSync(shots);
    writeFileSync(join(shots, 'superseded'), 'a file where the history directory must go');
    writeFileSync(join(shots, 'input-group-captures.json'), JSON.stringify({ schema: 'mikui-parity-captures/1', component: 'input-group', pairs: [{ old: true }], candidate: { evidence: 'current' } }));
    const report = join(dir, 'result.json');
    writeFileSync(report, JSON.stringify(seeded));
    const r = spawnSync(process.execPath, [script, '--component', 'input-group', '--out-dir', shots, '--report', report], { encoding: 'utf8', timeout: 30000, env: { ...process.env, CHROME_BIN: '/nonexistent/chrome' } });
    assert.notEqual(r.status, 0);
    const result = JSON.parse(readFileSync(report, 'utf8'));
    const manifest = JSON.parse(readFileSync(join(shots, 'input-group-captures.json'), 'utf8'));
    assert.notEqual(result.run.outcome, 'clean');
    assert.deepEqual(manifest.pairs, []);
    assert.equal(manifest.invocationId, result.run.invocationId);
  });
});

test('offline verification: capture sets without a valid invocation id are historical, never verified', () => {
  for (const invocationId of [undefined, '', 'not-a-uuid']) {
    withTmp('parity-historical-', (dir) => {
      const manifest = writeCaptureSet(dir, { manifest: { invocationId } });
      const out = join(dir, 'verify.json');
      const r = verifyCli(manifest, out);
      assert.equal(r.status, 1);
      const v = JSON.parse(readFileSync(out, 'utf8'));
      assert.notEqual(v.status, 'verified');
      assert.ok(v.problems.some((p) => p.code === 'historical-capture' || /invocation id/.test(p.detail)), JSON.stringify(v.problems));
    });
  }
  withTmp('parity-current-id-', (dir) => {
    const out = join(dir, 'verify.json');
    verifyCli(writeCaptureSet(dir), out);
    const v = JSON.parse(readFileSync(out, 'utf8'));
    assert.ok(!v.problems.some((p) => p.code === 'historical-capture'));
    assert.equal(v.run.invocationId.length, 36);
  });
});

test('offline verification: a malformed PLTE inside an otherwise supported RGB stream is rejected', () => {
  for (const [name, plte] of [['one byte', Buffer.from([1])], ['not RGB triples', Buffer.alloc(4)], ['too long', Buffer.alloc(771)], ['empty', Buffer.alloc(0)]]) {
    withTmp('parity-plte-', (dir) => {
      const out = join(dir, 'verify.json');
      const r = verifyCli(writeCaptureSet(dir, { png: { plte } }), out);
      assert.equal(r.status, 1, name);
      const v = JSON.parse(readFileSync(out, 'utf8'));
      assert.equal(v.status, 'failed', name);
      assert.ok(v.problems.some((p) => p.code === 'png-invalid' && /malformed PLTE/.test(p.detail)), name);
    });
  }
  withTmp('parity-plte-ok-', (dir) => {
    const out = join(dir, 'verify.json');
    verifyCli(writeCaptureSet(dir, { png: { plte: Buffer.from([1, 2, 3]) } }), out);
    assert.ok(!JSON.parse(readFileSync(out, 'utf8')).problems.some((p) => p.code === 'png-invalid'));
  });
  // The fixture itself is a real, supported PNG.
  assert.ok(makePng(2, 2).length > 40 && makePng(2, 2, { channels: 4 }).length > 40);
});

test('offline verification: both directions of the font-mode contract', () => {
  const problemsFor = (opts) => withTmp('parity-font-', (dir) => {
    const out = join(dir, 'verify.json');
    verifyCli(writeCaptureSet(dir, opts), out);
    return JSON.parse(readFileSync(out, 'utf8')).problems.filter((p) => p.code === 'font-mode-mismatch');
  });
  const geistRef = { reference: { pin: 'p', font: { mode: 'geist' } }, font: { mode: 'pin-faithful-latin' } };
  // Diagnostic (default) mode must prove Lato on BOTH panes: a Geist reference observation is rejected.
  assert.ok(problemsFor({ shadcn: ['Geist, system-ui', 'Geist'] }).length > 0);
  assert.ok(problemsFor({ mikui: ['Geist, system-ui', 'Geist'] }).length > 0);
  assert.deepEqual(problemsFor({}), []);
  // Canonical Geist mode must prove exact Geist on the reference and Lato on the product.
  assert.deepEqual(problemsFor({ manifest: geistRef, shadcn: ['Geist, system-ui', 'Geist'] }), []);
  assert.ok(problemsFor({ manifest: geistRef }).length > 0, 'Lato on both sides declared as Geist');
  assert.ok(problemsFor({ manifest: geistRef, shadcn: ['system-ui, Geist', 'Geist'] }).length > 0);
  assert.ok(problemsFor({ manifest: geistRef, shadcn: ['Geist, system-ui', 'NotGeist'] }).length > 0);
  assert.ok(problemsFor({ manifest: geistRef, shadcn: ['Geist, system-ui', 'Geist'], mikui: ['Geist, system-ui', 'Geist'] }).length > 0);
  // The label must agree with the declared mode.
  assert.ok(problemsFor({ manifest: { font: { mode: 'pin-faithful-latin' } } }).length > 0);
});

// #1208: release mode fails a component without a measurement; discovery does not.
test('release mode on a component without a measurement exits 1 and names it', () => {
  const dir = mkdtempSync(join(tmpdir(), 'parity-release-'));
  try {
    const path = join(dir, 'chart.json');
    const r = run('--mode', 'release', '--component', 'chart', '--report', path);
    assert.equal(r.status, 1);
    assert.match(r.stderr, /chart/);
    const report = JSON.parse(readFileSync(path, 'utf8'));
    assert.equal(report.run.outcome, 'release-unmeasured');
    assert.equal(report.run.exitCode, 1);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('discovery mode (explicit or default) on the same input still exits 0', () => {
  for (const extra of [[], ['--mode', 'discovery']]) {
    const r = run(...extra, '--component', 'chart');
    assert.equal(r.status, 0);
  }
});

test('an unknown --mode exits 2', () => {
  const r = run('--mode', 'bogus', '--component', 'chart');
  assert.equal(r.status, 2);
  assert.match(r.stderr, /--mode must be one of/);
});
