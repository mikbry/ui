import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { evaluate, GATES } from './ci-result.mjs';
import { TESTED_JOBS } from './tested.mjs';

const script = fileURLToPath(new URL('./ci-result.mjs', import.meta.url));

// A `needs` context in which everything succeeded, then the given changes.
function needs({ outputs = {}, jobs = {} } = {}) {
  const all = Object.fromEntries(Object.keys(GATES).map(job => [job, { result: 'success', outputs: {} }]));
  all.changes.outputs = { code: 'true', 'full-matrix': 'true', scripts: 'true', packages: 'true', reference: 'all', ...outputs };
  for (const [job, result] of Object.entries(jobs)) all[job] = { ...all[job], result };
  return all;
}
// A pull request, unless an event is given: `undefined` is one of them.
const judge = (value, ...event) => evaluate(JSON.stringify(value), ...(event.length ? event : ['pull_request']));
const redJobs = (value, ...event) => judge(value, ...event).rows.filter(row => !row.ok).map(row => row.job);
const list = jobs => `|${jobs.join('|')}|`;
const FULL = ['schedule', 'workflow_dispatch', 'merge_group', '', undefined];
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
        env: { ...process.env, GITHUB_EVENT_NAME: 'pull_request', NEEDS: JSON.stringify(value), GITHUB_STEP_SUMMARY: file },
      });
      assert.equal(run.status, status, run.stderr);
      assert.match(run.stdout, status ? /^RED test: failure, did not succeed$/m : /^ok  test: success, succeeded$/m);
      assert.match(readFileSync(file, 'utf8'), status ? /CI result: red/ : /CI result: green/);
    }
    const empty = spawnSync(process.execPath, [script], { env: { ...process.env, NEEDS: '', GITHUB_STEP_SUMMARY: '' } });
    assert.equal(empty.status, 1);
    // The event is read from the environment.
    const left = needs({ outputs: { tested: '|browser-scripts|' }, jobs: skipped(['browser-scripts']) });
    for (const [event, status] of [['push', 0], ['schedule', 1], ['pull_request', 1]]) {
      const run = spawnSync(process.execPath, [script], {
        env: { ...process.env, GITHUB_EVENT_NAME: event, NEEDS: JSON.stringify(left), GITHUB_STEP_SUMMARY: '' },
      });
      assert.equal(run.status, status, event);
    }
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

// ---- `tested` and `reference` ------------------------------------------------

test('a night run and a run by hand: red for any skip, whatever the outputs say', () => {
  for (const event of FULL) {
    assert.equal(judge(needs(), event).ok, true, `${event}`);
    for (const job of Object.keys(GATES)) {
      assert.deepEqual(redJobs(needs({ jobs: skipped([job]) }), event), [job], `${event}: ${job}`);
    }
    for (const name of ['code', 'full-matrix', 'scripts', 'packages']) {
      assert.deepEqual(redJobs(needs({ outputs: { [name]: 'false' } }), event), ['changes'], `${event}: ${name}`);
    }
    for (const reference of ['none', '|tool|', '|tool|shadcn-nova/badge|']) {
      assert.deepEqual(redJobs(needs({ outputs: { reference } }), event), ['changes'], `${event}: ${reference}`);
    }
    assert.deepEqual(redJobs(needs({ outputs: { tested: '|browser-scripts|' } }), event), ['changes'], `${event}`);
    const run = needs({ outputs: { tested: '|browser-scripts|', reference: 'none', code: 'false' },
      jobs: skipped(['browser-scripts', 'shadcn-parity-reference', 'fmt']) });
    assert.deepEqual(redJobs(run, event), ['changes', 'fmt', 'shadcn-parity-reference', 'browser-scripts'], `${event}`);
  }
});

test('only a push may leave out tested jobs', () => {
  const run = needs({ outputs: { tested: '|browser-scripts|' }, jobs: skipped(['browser-scripts']) });
  assert.equal(judge(run, 'push').ok, true);
  assert.deepEqual(redJobs(run, 'pull_request'), ['changes', 'browser-scripts']);
  // Also when nothing was skipped.
  assert.deepEqual(redJobs(needs({ outputs: { tested: '|browser-scripts|' } }), 'pull_request'), ['changes']);
});

test('`tested` switches off each job of `TESTED_JOBS`, and only the one that it names', () => {
  assert.deepEqual(gatedBy('tested').sort(), [...TESTED_JOBS].sort());
  for (const named of TESTED_JOBS) {
    assert.equal(judge(needs({ outputs: { tested: list([named]) }, jobs: skipped([named]) }), 'push').ok, true, named);
    for (const other of Object.keys(GATES).filter(job => job !== named && job !== 'changes')) {
      const run = needs({ outputs: { tested: list([named]) }, jobs: skipped([other]) });
      assert.deepEqual(redJobs(run, 'push'), [other], `${named} does not switch off ${other}`);
    }
  }
});

test('a part of a name does not switch off another job', () => {
  for (const [named, other] of [
    ['shadcn-parity-compare', 'shadcn-parity-compare-table'],
    ['shadcn-parity-compare-table', 'shadcn-parity-compare'],
  ]) {
    const run = needs({ outputs: { tested: list([named]) }, jobs: skipped([other]) });
    assert.deepEqual(redJobs(run, 'push'), [other], named);
  }
});

test('red for a `tested` that names something else or has another form', () => {
  for (const tested of [
    '|fmt|', '|terminal-scripts|', '|browser-scripts|unknown|', '|shadcn-parity|', 'browser-scripts', '|browser-scripts',
    'browser-scripts|', 'xbrowser-scriptsx', '||', '|', '|browser-scripts||', ' ', '|browser-scripts|\n', true, 1, [], {},
  ]) {
    assert.deepEqual(redJobs(needs({ outputs: { tested } }), 'push'), ['changes'], JSON.stringify(tested));
    // And it switches off nothing.
    const run = needs({ outputs: { tested }, jobs: skipped(['browser-scripts']) });
    assert.deepEqual(redJobs(run, 'push'), ['changes', 'browser-scripts'], JSON.stringify(tested));
  }
});

test('an empty `tested` may be left out of the JSON', () => {
  for (const tested of ['', undefined, null]) {
    for (const event of ['push', 'pull_request', 'schedule']) {
      assert.equal(judge(needs({ outputs: { tested } }), event).ok, true, `${event}: ${tested}`);
    }
  }
});

test('`reference=none` switches off the reference job alone', () => {
  for (const event of ['push', 'pull_request']) {
    assert.equal(judge(needs({ outputs: { reference: 'none' }, jobs: skipped(['shadcn-parity-reference']) }), event).ok, true);
    for (const job of Object.keys(GATES).filter(job => !['changes', 'shadcn-parity-reference'].includes(job))) {
      assert.deepEqual(redJobs(needs({ outputs: { reference: 'none' }, jobs: skipped([job]) }), event), [job], job);
    }
    // Any other value runs it.
    for (const reference of ['all', '|tool|', '|tool|shadcn-nova/badge|']) {
      const run = needs({ outputs: { reference }, jobs: skipped(['shadcn-parity-reference']) });
      assert.deepEqual(redJobs(run, event), ['shadcn-parity-reference'], reference);
      assert.equal(judge(needs({ outputs: { reference } }), event).ok, true, reference);
    }
  }
});

test('red for a `reference` that is missing or has another form', () => {
  for (const reference of [undefined, null, '', 'None', 'none\n', '|tool', 'tool', '|tool|x|', '|shadcn-nova/badge|', true]) {
    for (const event of ['push', 'pull_request', 'schedule']) {
      assert.deepEqual(redJobs(needs({ outputs: { reference } }), event), ['changes'], `${event}: ${reference}`);
    }
  }
});

test('the reason of a skip is in the row', () => {
  const run = needs({ outputs: { tested: '|browser-scripts|', reference: 'none' },
    jobs: skipped(['browser-scripts', 'shadcn-parity-reference']) });
  const reason = job => judge(run, 'push').rows.find(row => row.job === job).reason;
  assert.match(reason('browser-scripts'), /^skipped: tested \(passed on this tree/);
  assert.match(reason('shadcn-parity-reference'), /^skipped: reference=none \(/);
});
