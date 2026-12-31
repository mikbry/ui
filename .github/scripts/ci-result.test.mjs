import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { evaluate, GATES } from './ci-result.mjs';

const script = fileURLToPath(new URL('./ci-result.mjs', import.meta.url));

// A `needs` context in which everything succeeded, then the given changes.
function needs({ outputs = {}, jobs = {} } = {}) {
  const all = Object.fromEntries(Object.keys(GATES).map(job => [job, { result: 'success', outputs: {} }]));
  all.changes.outputs = { code: 'true', 'full-matrix': 'true', scripts: 'true', packages: 'true', ...outputs };
  for (const [job, result] of Object.entries(jobs)) all[job] = { ...all[job], result };
  return all;
}
const judge = value => evaluate(JSON.stringify(value));
const redJobs = value => judge(value).rows.filter(row => !row.ok).map(row => row.job);
const gatedBy = output => Object.keys(GATES).filter(job => GATES[job].includes(output));
const skipped = jobs => Object.fromEntries(jobs.map(job => [job, 'skipped']));

test('green when every job succeeded', () => {
  assert.equal(judge(needs()).ok, true);
});

test('green for documents only: every code job skipped', () => {
  const run = needs({ outputs: { code: 'false', 'full-matrix': 'false', scripts: 'false', packages: 'false' }, jobs: skipped([...gatedBy('code'), ...gatedBy('scripts')]) });
  assert.equal(judge(run).ok, true);
});

test('green when a label is absent and its jobs are skipped', () => {
  assert.equal(judge(needs({ outputs: { 'full-matrix': 'false' }, jobs: skipped(['windows-uia']) })).ok, true);
  assert.equal(judge(needs({ outputs: { scripts: 'false' }, jobs: skipped(gatedBy('scripts')) })).ok, true);
  assert.deepEqual(gatedBy('packages'), ['publish-rehearsal', 'outside-project']);
  assert.equal(judge(needs({ outputs: { packages: 'false' }, jobs: skipped(gatedBy('packages')) })).ok, true);
});

test('red for a failed, cancelled or unknown result', () => {
  for (const result of ['failure', 'cancelled', 'neutral', '', undefined]) {
    for (const job of ['fmt', 'cargo-deny', 'browser-scripts']) {
      const run = needs();
      run[job].result = result;
      assert.deepEqual(redJobs(run), [job], `${job}: ${result}`);
    }
  }
});

test('red for a skip that nothing explains', () => {
  for (const job of Object.keys(GATES)) {
    assert.deepEqual(redJobs(needs({ jobs: skipped([job]) })), [job]);
  }
  // Switched off by another gate than its own.
  assert.deepEqual(redJobs(needs({ outputs: { scripts: 'false' }, jobs: skipped(['fmt']) })), ['fmt']);
  // A job without a gate is never skipped on purpose.
  const off = { code: 'false', 'full-matrix': 'false', scripts: 'false', packages: 'false' };
  assert.deepEqual(redJobs(needs({ outputs: off, jobs: skipped(['cargo-deny']) })), ['cargo-deny']);
});

test('red when `changes` failed, was cancelled or skipped', () => {
  for (const result of ['failure', 'cancelled', 'skipped']) {
    const run = needs({ jobs: { changes: result } });
    run.changes.outputs = {};
    assert.ok(redJobs(run).includes('changes'), result);
  }
  const half = needs({ outputs: { code: 'false' }, jobs: { changes: 'failure', fmt: 'skipped' } });
  assert.ok(redJobs(half).includes('changes'));
});

test('red when an output of `changes` is not `true` or `false`', () => {
  for (const name of ['code', 'full-matrix', 'scripts', 'packages']) {
    for (const value of ['', 'TRUE', 'yes', false, undefined]) {
      assert.deepEqual(redJobs(needs({ outputs: { [name]: value } })), ['changes'], `${name}: ${value}`);
    }
  }
});

test('red for malformed or empty input', () => {
  for (const text of ['', '{', 'null', '[]', '{}', '"x"', '3']) {
    assert.equal(evaluate(text).ok, false, text);
  }
  for (const entry of [null, 'success', []]) {
    assert.deepEqual(redJobs({ ...needs(), fmt: entry }), ['fmt']);
  }
});

test('red when a job of the table is missing from the needs', () => {
  for (const job of Object.keys(GATES)) {
    const run = needs();
    delete run[job];
    assert.ok(redJobs(run).includes(job), job);
  }
});

test('the command line prints, writes the table and exits with the verdict', () => {
  const directory = mkdtempSync(join(tmpdir(), 'ci-result-'));
  try {
    for (const [value, status] of [[needs(), 0], [needs({ jobs: { test: 'failure' } }), 1]]) {
      const file = join(directory, `summary-${status}.md`);
      const run = spawnSync(process.execPath, [script], {
        encoding: 'utf8',
        env: { ...process.env, NEEDS: JSON.stringify(value), GITHUB_STEP_SUMMARY: file },
      });
      assert.equal(run.status, status, run.stderr);
      assert.match(run.stdout, status ? /^RED test: failure, did not succeed$/m : /^ok  test: success, succeeded$/m);
      assert.match(readFileSync(file, 'utf8'), status ? /CI result: red/ : /CI result: green/);
    }
    const empty = spawnSync(process.execPath, [script], { env: { ...process.env, NEEDS: '', GITHUB_STEP_SUMMARY: '' } });
    assert.equal(empty.status, 1);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});
