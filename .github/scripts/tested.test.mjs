import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { decideTested, recordName, TESTED_JOBS } from './tested.mjs';

const script = fileURLToPath(new URL('./tested.mjs', import.meta.url));
const temporary = [];
after(() => temporary.forEach(directory => rmSync(directory, { recursive: true, force: true })));

function directory() {
  const path = mkdtempSync(join(tmpdir(), 'ci-tested-'));
  temporary.push(path);
  return path;
}

// A repository of its own, without the settings or `GIT_*` variables of the caller.
const gitEnv = {
  ...Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith('GIT_'))),
  GIT_CONFIG_GLOBAL: '/dev/null',
  GIT_CONFIG_NOSYSTEM: '1',
  GIT_AUTHOR_NAME: 'test', GIT_AUTHOR_EMAIL: 'test@example.invalid',
  GIT_COMMITTER_NAME: 'test', GIT_COMMITTER_EMAIL: 'test@example.invalid',
};

// `base` on `main`, `head` on a branch, `merge` of the two as a pull request run
// checks it out, and `squash` as the push to `main`: the tree of `merge`.
function repository() {
  const cwd = directory();
  const git = (...args) => execFileSync('git', args, { cwd, env: gitEnv, encoding: 'utf8' }).trim();
  const commit = file => {
    writeFileSync(join(cwd, file), `${file}\n`);
    git('add', '-A');
    git('commit', '-q', '-m', 'step');
    return git('rev-parse', 'HEAD');
  };
  git('init', '-q', '-b', 'main');
  const base = commit('a');
  git('checkout', '-q', '-b', 'topic');
  const head = commit('b');
  git('checkout', '-q', '--detach', base);
  git('merge', '-q', '--no-ff', '-m', 'merge', head);
  const merge = git('rev-parse', 'HEAD');
  const squash = git('commit-tree', `${merge}^{tree}`, '-p', base, '-m', 'squash');
  return { cwd, git, commit, base, head, merge, squash, tree: git('rev-parse', `${merge}^{tree}`) };
}

const repo = repository();
const record = recordName({ cwd: repo.cwd });

// One entry of the list of jobs of a run.
const job = (name, conclusion = 'success', attempt = 1, status = 'completed') => (
  { name, conclusion, run_attempt: attempt, status });

// Each job of `TESTED_JOBS`, some as a matrix, and two others.
const NAMES = [
  'wasm32-browser-tests', 'shadcn-parity-tools', 'shadcn-parity-build',
  'shadcn-parity-browser (1)', 'shadcn-parity-browser (2)', 'shadcn-parity-measured (1)', 'shadcn-parity-reference (1)',
  'shadcn-parity-compare (1)', 'shadcn-parity-compare (2)', 'shadcn-parity-compare-table',
  'shadcn-parity-lock (dom)', 'shadcn-parity-lock (webgpu)', 'browser-scripts', 'ci-result', 'fmt',
];
const passed = () => NAMES.map(name => job(name));
// The jobs of `passed`, with the entries of one name replaced.
const withEntries = (name, ...entries) => [...passed().filter(entry => entry.name !== name), ...entries];

const run = (id, conclusion = 'success', minute = id, more = {}) => ({
  id, conclusion, status: 'completed', path: '.github/workflows/ci.yml', run_number: minute * 100 + id,
  created_at: `2000-01-01T00:${String(minute).padStart(2, '0')}:00Z`, ...more,
});

const pull = (more = {}) => ({
  number: 7, merged_at: '2000-01-01T01:00:00Z', base: { ref: 'main' }, merge_commit_sha: repo.squash,
  head: { sha: repo.head, repo: { full_name: 'o/r' } }, ...more,
});

// What the API holds. `jobs` is by run id.
const world = (more = {}) => ({
  pulls: [pull()],
  runs: [run(2)],
  artifacts: [{ name: 'parity-build', expired: false }, { name: record, expired: false }],
  jobs: { 2: passed() },
  ...more,
});

const json = body => ({ ok: true, status: 200, json: async () => body });

// Answers the four requests and pages the lists; anything else fails the test.
function server(data, asked = []) {
  return async (url, options) => {
    asked.push({ url, options });
    const { pathname, searchParams } = new URL(url);
    if (pathname === `/repos/o/r/commits/${repo.squash}/pulls`) return json(data.pulls);
    const page = Number(searchParams.get('page'));
    const size = Number(searchParams.get('per_page'));
    const paged = (key, entries, first) => json({
      total_count: entries.length,
      [key]: entries.map((entry, i) => ({ id: first + i, ...entry })).slice((page - 1) * size, page * size),
    });
    if (pathname === '/repos/o/r/actions/runs') return paged('workflow_runs', data.runs, 1);
    const [, id, what] = pathname.match(/^\/repos\/o\/r\/actions\/runs\/(\d+)\/(artifacts|jobs)$/) ?? [];
    if (what === 'artifacts') return paged('artifacts', data.artifacts, 100);
    if (what === 'jobs' && data.jobs[id]) return paged('jobs', data.jobs[id], Number(id) * 1000);
    return assert.fail(`unexpected request: ${url}`);
  };
}

async function decided(data = world(), more = {}) {
  const lines = [];
  const waits = [];
  const jobs = await decideTested({
    api: 'https://api.invalid', repository: 'o/r', token: 'token', before: repo.base, sha: repo.squash,
    paths: ['b'], cwd: repo.cwd, fetch: server(data), log: line => lines.push(line),
    wait: async milliseconds => { waits.push(milliseconds); }, ...more,
  });
  return { jobs, lines, waits };
}

const without = (...names) => TESTED_JOBS.filter(name => !names.includes(name));

// No job is left out, and the one line says why.
async function doubt(data, reason, { warning = false, ...more } = {}) {
  const { jobs, lines } = await decided(data, more);
  assert.deepEqual(jobs, [], `${reason}`);
  assert.equal(lines.length, 1, lines.join('\n'));
  assert.match(lines[0], reason);
  assert.equal(lines[0].startsWith('::warning::'), warning, lines[0]);
  assert.doesNotMatch(lines[0], /\n/);
}

// Some jobs run, each with its reason; the others are left out.
async function runs(data, expected, more = {}) {
  const { jobs, lines } = await decided(data, more);
  assert.deepEqual(jobs, without(...Object.keys(expected)), lines.join('\n'));
  assert.equal(lines.length, TESTED_JOBS.length);
  for (const name of TESTED_JOBS) {
    const line = lines.find(text => text.startsWith(`${name} `));
    if (name in expected) assert.match(line, expected[name]);
    else assert.match(line, /is left out: it passed on this tree in run \d+$/);
  }
}

test('a job that is switched off does not make the build run', async () => {
  const off = ['shadcn-parity-reference'];
  // The pull request skipped both.
  const skipped = (...names) => passed().map(entry => (names.some(name => entry.name.startsWith(name))
    ? job(entry.name, 'skipped') : entry));
  const { jobs, lines } = await decided(world({ jobs: { 2: skipped('shadcn-parity-reference') } }), { off });
  assert.deepEqual(jobs, without('shadcn-parity-reference'), lines.join('\n'));
  assert.ok(lines.includes('shadcn-parity-reference is switched off in this run'), lines.join('\n'));
  // Switched off, it is not in the result, also when it passed.
  assert.deepEqual((await decided(world(), { off })).jobs, without('shadcn-parity-reference'));
  // Another user still makes the build run, and so does a new cache key.
  assert.deepEqual((await decided(world({ jobs: { 2: skipped('shadcn-parity-reference', 'shadcn-parity-measured') } }), { off })).jobs,
    without('shadcn-parity-reference', 'shadcn-parity-measured', 'shadcn-parity-build'));
  assert.deepEqual((await decided(world(), { off, paths: ['Cargo.lock'] })).jobs,
    without('shadcn-parity-reference', 'shadcn-parity-build'));
  // A build that did not pass runs all the same.
  assert.deepEqual((await decided(world({ jobs: { 2: skipped('shadcn-parity-reference', 'shadcn-parity-build') } }), { off })).jobs,
    without('shadcn-parity-reference', 'shadcn-parity-build'));
});

// The build runs whenever one of these does.
const needsBuild = { 'shadcn-parity-build': /runs and uses its build/ };

test('the same tree, all passed: the ten jobs are left out', async () => {
  assert.equal(TESTED_JOBS.length, 10);
  await runs(world(), {});
});

test('the requests', async t => {
  const timeout = t.mock.method(AbortSignal, 'timeout');
  const asked = [];
  await decided(world({ runs: [run(1, 'cancelled'), run(2)], jobs: { 1: [], 2: passed() } }), {
    fetch: server(world({ runs: [run(1, 'cancelled'), run(2)], jobs: { 1: [], 2: passed() } }), asked),
  });
  const root = 'https://api.invalid/repos/o/r';
  assert.deepEqual(asked.map(({ url }) => url), [
    `${root}/commits/${repo.squash}/pulls?per_page=30`,
    `${root}/actions/runs?head_sha=${repo.head}&event=pull_request&per_page=30&page=1`,
    `${root}/actions/runs/2/artifacts?per_page=30&page=1`,
    `${root}/actions/runs/2/jobs?filter=all&per_page=30&page=1`,
    `${root}/actions/runs/1/jobs?filter=all&per_page=30&page=1`,
  ]);
  for (const { options } of asked) {
    assert.equal(options.headers.authorization, 'Bearer token');
    assert.ok(options.signal instanceof AbortSignal);
  }
  assert.deepEqual(timeout.mock.calls.map(call => call.arguments), asked.map(() => [30_000]));
});

test('`browser-scripts` was skipped in the pull request: it runs, the others are left out', async () => {
  await runs(world({ jobs: { 2: withEntries('browser-scripts', job('browser-scripts', 'skipped')) } }),
    { 'browser-scripts': /"browser-scripts" is "skipped" in attempt 1/ });
});

test('a job that did not pass runs', async () => {
  for (const [entries, reason] of [
    [[job('wasm32-browser-tests', 'failure')], /is "failure"/],
    [[job('wasm32-browser-tests', 'cancelled')], /is "cancelled"/],
    [[job('wasm32-browser-tests', null, 1, 'in_progress')], /is "in_progress"/],
    [[job('wasm32-browser-tests', 'success', 1, 'queued')], /is "success"/],
    [[], /not in the newest run/],
    [[job('wasm32 browser tests')], /not in the newest run/],
  ]) {
    await runs(world({ jobs: { 2: withEntries('wasm32-browser-tests', ...entries) } }),
      { 'wasm32-browser-tests': reason });
  }
});

test('one part of a matrix takes out its job, also under the unexpanded name', async () => {
  for (const entries of [
    withEntries('shadcn-parity-browser (2)', job('shadcn-parity-browser (2)', 'failure')),
    [...passed(), job('shadcn-parity-browser (${{ matrix.part }})', 'skipped')],
  ]) {
    await runs(world({ jobs: { 2: entries } }), { 'shadcn-parity-browser': /is "(failure|skipped)"/, ...needsBuild });
  }
});

test('a name that only looks like a job does not count for it', async () => {
  const entries = [
    ...passed().filter(entry => !entry.name.startsWith('shadcn-parity-browser') && entry.name !== 'browser-scripts'),
    job('shadcn-parity-browser-extra'), job('shadcn-parity-browser (1) extra'), job('test (browser-scripts)'),
  ];
  await runs(world({ jobs: { 2: entries } }), {
    'shadcn-parity-browser': /not in the newest run/,
    'browser-scripts': /not in the newest run/,
    ...needsBuild,
  });
});

// A cut of the list of a run of which the failed job was started again: the
// passed jobs are copied into the second attempt.
const RERUN = [
  job('shadcn-parity-browser (6)'), job('shadcn-parity-browser (7)', 'failure'), job('ci-result', 'failure'),
  job('shadcn-parity-browser (6)', 'success', 2), job('shadcn-parity-browser (7)', 'success', 2),
  ...['wasm32-browser-tests', 'browser-scripts'].flatMap(name => [job(name), job(name, 'success', 2)]),
];

test('a part that passed only in a second attempt runs; the copied jobs still count', async () => {
  const entries = [...passed().filter(entry => !RERUN.some(other => other.name === entry.name)
    && !entry.name.startsWith('shadcn-parity-browser')), ...RERUN];
  await runs(world({ jobs: { 2: entries } }), {
    'shadcn-parity-browser': /"shadcn-parity-browser \(7\)" is "failure" in attempt 1/,
    ...needsBuild,
  });
});

test('a part without a first attempt did not pass', async () => {
  const entries = withEntries('shadcn-parity-browser (2)', job('shadcn-parity-browser (2)', 'success', 2));
  await runs(world({ jobs: { 2: entries } }), { 'shadcn-parity-browser': /has no first attempt/, ...needsBuild });
});

test('a part that failed in a later attempt did not pass', async () => {
  const entries = [...passed(), job('browser-scripts', 'failure', 2)];
  await runs(world({ jobs: { 2: entries } }), { 'browser-scripts': /is "failure" in attempt 2/ });
});

test('no usable answer', async () => {
  const answers = [
    [async () => { throw new Error('no\nnetwork'); }, /no network .*try 3/, 2],
    [async () => ({ ok: false, status: 502 }), /answered 502 .*try 3/, 2],
    [async () => ({ ok: false, status: 429 }), /answered 429 .*try 3/, 2],
    [async () => ({ ok: true, json: async () => JSON.parse('<') }), /JSON.*try 3/, 2],
    [async () => ({ ok: false, status: 403 }), /answered 403 .*try 1/, 0],
    [async () => ({ ok: false, status: 404 }), /answered 404 .*try 1/, 0],
    [async () => json({ message: 'no' }), /no list of pull requests/, 0],
  ];
  for (const [answer, reason, pauses] of answers) {
    let tries = 0;
    const fetch = async () => { tries += 1; return answer(); };
    await doubt(world(), reason, { warning: true, fetch });
    assert.equal(tries, pauses + 1, `${reason}`);
    assert.equal((await decided(world(), { fetch: answer })).waits.length, pauses, `${reason}`);
  }
});

// Fails the first `count` requests for the jobs.
function failing(count, data = world()) {
  const answer = server(data);
  let failed = 0;
  return async (url, options) => {
    if (url.includes('/jobs?') && failed < count) {
      failed += 1;
      return { ok: false, status: 502 };
    }
    return answer(url, options);
  };
}

test('502 twice, then an answer', async () => {
  const { jobs, waits } = await decided(world(), { fetch: failing(2) });
  assert.deepEqual(jobs, TESTED_JOBS);
  assert.equal(waits.length, 2);
  assert.ok(waits.every(milliseconds => milliseconds > 0));
});

test('502 three times', async () => {
  await doubt(world(), /answered 502 .*jobs.*try 3/, { warning: true, fetch: failing(3) });
});

test('without `wait`, a timer is used', async () => {
  const start = Date.now();
  const { jobs } = await decided(world(), { fetch: failing(1), wait: undefined });
  assert.deepEqual(jobs, TESTED_JOBS);
  assert.ok(Date.now() - start >= 900);
});

// Changes the answer for the jobs.
function altered(change, data = world()) {
  const answer = server(data);
  return async (url, options) => {
    const response = await answer(url, options);
    if (!url.includes('/jobs?')) return response;
    const body = await response.json();
    return json(change(body, Number(new URL(url).searchParams.get('page'))));
  };
}

// More than one page of jobs: the last entry is on the second one.
const many = last => [...passed(), ...Array.from({ length: 30 }, (_, i) => job(`other (${i})`)), last];

test('more than one page', async () => {
  const data = world({ jobs: { 2: many(job('browser-scripts', 'failure', 2)) } });
  await runs(data, { 'browser-scripts': /in attempt 2/ });
});

test('a list that does not add up', async () => {
  const data = () => world({ jobs: { 2: many(job('other')) } });
  for (const [change, reason] of [
    [body => ({ ...body, total_count: body.total_count + 1 }), /read 46 of 47 jobs/],
    [body => ({ ...body, total_count: body.total_count - 1 }), /read 46 of 45 jobs/],
    [(body, page) => ({ ...body, total_count: body.total_count + page }), /changed between pages/],
    [body => ({ ...body, total_count: undefined }), /no list of jobs/],
    [body => ({ total_count: body.total_count }), /no list of jobs/],
    [body => ({ ...body, jobs: body.jobs.map(entry => ({ ...entry, id: 1 })) }), /not unique/],
    [body => ({ ...body, jobs: body.jobs.map(({ id, ...entry }) => entry) }), /not unique/],
    [body => ({ ...body, jobs: body.jobs.map(entry => ({ ...entry, id: `${entry.id}` })) }), /not unique numbers/],
  ]) {
    await doubt(data(), reason, { warning: true, fetch: altered(change, data()) });
  }
});

test('the pull request of the commit', async () => {
  for (const [pulls, reason] of [
    [[pull(), pull({ number: 8 })], /has 2 pull requests/],
    [[], /has 0 pull requests/],
    [[pull({ merged_at: null })], /is not merged/],
    [[pull({ base: { ref: 'other\n' } })], /base of the pull request is "other\\n"/],
    [[pull({ merge_commit_sha: repo.merge })], /merged as another commit/],
    [[pull({ head: { sha: repo.head, repo: { full_name: 'fork/r' } } })], /not in this repository: "fork\/r"/],
    [[pull({ head: { sha: repo.head, repo: null } })], /not in this repository: null/],
  ]) {
    await doubt(world({ pulls }), reason);
  }
  await doubt(world({ pulls: [pull({ head: { sha: 'x&y', repo: { full_name: 'o/r' } } })] }),
    /no head commit/, { warning: true });
});

test('the runs of the head', async () => {
  for (const [list, reason] of [
    [[], /no run of ci\.yml/],
    [[run(2, 'success', 2, { path: '.github/workflows/other.yml' })], /no run of ci\.yml/],
    [[run(2, null, 2, { status: 'in_progress' })], /run 2 is not completed: "in_progress"/],
    [[run(1, null, 1, { status: 'queued' }), run(2)], /run 1 is not completed/],
    [[run(2, 'failure')], /newest run 2 ended in "failure"/],
    [[run(2, 'cancelled')], /newest run 2 ended in "cancelled"/],
    [[run(1), run(2, 'cancelled')], /newest run 2 ended in "cancelled"/],
    [[run(3, 'failure', 1), run(2, 'success', 9)], /another run of the head, 3, ended in "failure"/],
    [[run(1, 'timed_out'), run(2)], /ended in "timed_out"/],
    // Of two in one second, the one with the higher number is the newest.
    [[run(1), run(3, 'cancelled', 5), run(2, 'success', 5)], /newest run 3 ended in "cancelled"/],
    [[run(1, 'success', 5), run(2, 'success', 5, { run_number: 501 })], /do not say the same run is the newest/],
    [[run(1, 'success', 1, { run_number: 900 }), run(2)], /do not say the same run is the newest/],
  ]) {
    await doubt(world({ runs: list }), reason);
  }
  await doubt(world({ runs: [run(2, 'success', 2, { created_at: undefined })] }), /no creation time/, { warning: true });
  await doubt(world({ runs: [run(2, 'success', 2, { run_number: undefined })] }), /no number/, { warning: true });
});

test('the newest run counts by its time, and its path may name a ref', async () => {
  const path = '.github/workflows/ci.yml@refs/pull/7/merge';
  const list = [run(2, 'success', 9, { path }), run(3, 'success', 1), run(4, 'failure', 30, { path: 'x.yml' })];
  await runs(world({ runs: list }), {});
});

test('two runs in one second: the higher number counts, and the cancelled one is read too', async () => {
  const list = [run(1, 'cancelled', 5), run(2, 'success', 5)];
  await runs(world({ runs: list, jobs: { 1: [], 2: passed() } }), {});
  await runs(world({ runs: list, jobs: { 1: [job('browser-scripts', 'failure')], 2: passed() } }),
    { 'browser-scripts': /in the cancelled run 1/ });
});

test('a commit without a pull request is asked for again', async () => {
  const data = world();
  const late = answers => {
    let asked = 0;
    return async (url, options) => {
      if (new URL(url).pathname.endsWith('/pulls')) { asked += 1; if (asked <= answers) return json([]); }
      return server(data)(url, options);
    };
  };
  const found = await decided(data, { fetch: late(2) });
  assert.deepEqual(found.jobs, TESTED_JOBS, found.lines.join('\n'));
  assert.deepEqual(found.waits, [5000, 10000]);
  const never = await decided(data, { fetch: late(3) });
  assert.deepEqual(never.jobs, []);
  assert.match(never.lines.join('\n'), /has 0 pull requests/);
  assert.deepEqual(never.waits, [5000, 10000]);
});

test('a cancelled older run takes out the jobs that failed in it', async () => {
  const data = older => world({ runs: [run(1, 'cancelled'), run(2)], jobs: { 1: older, 2: passed() } });
  await runs(data([job('browser-scripts'), job('shadcn-parity-tools', 'cancelled'), job('wasm32-browser-tests', 'skipped'),
    job('fmt', 'failure')]), {});
  for (const conclusion of ['failure', 'timed_out', null]) {
    await runs(data([job('shadcn-parity-browser (2)', conclusion), job('shadcn-parity-browser (2)', 'success', 2)]),
      { 'shadcn-parity-browser': /in the cancelled run 1/, ...needsBuild });
  }
});

test('the record of the newest run', async () => {
  const named = name => ({ name, expired: false });
  for (const [artifacts, reason] of [
    [[named('parity-build')], /has 0 records/],
    [[named(record), named(record)], /has 2 records/],
    [[named(record), { name: 'ci-tested-other', expired: true }], /has 2 records/],
    [[{ name: record, expired: true }], /has expired/],
    [[named(`ci-tested-${repo.base}-${repo.base}`)], /another tree or base/],
    [[named(`ci-tested-${repo.tree}-${repo.head}`)], /another tree or base/],
  ]) {
    await doubt(world({ artifacts }), reason);
  }
});

test('the push', async () => {
  const { cwd, git, commit } = repository();
  git('checkout', '-q', 'main');
  const first = commit('c');
  const second = commit('d');
  const base = git('rev-parse', `${first}^`);
  for (const [before, sha, reason] of [
    [base, second, /not one commit/],
    [repo.base, repo.merge, /not one commit/],
    ['0'.repeat(40), repo.squash, /first push/],
    [repo.squash, repo.squash, /not one commit/],
    ['', repo.squash, /before is not a commit id: ""/],
    [undefined, repo.squash, /before is not a commit id/],
    [repo.base, 'HEAD', /sha is not a commit id: "HEAD"/],
  ]) {
    await doubt(world(), reason, { before, sha, cwd: sha === second ? cwd : repo.cwd });
  }
  await doubt(world(), /cat-file/, { warning: true, sha: 'a'.repeat(40) });
});

test('the changed files of the push', async () => {
  await doubt(world(), /not known/, { paths: undefined });
  await doubt(world(), /list of changed files is empty/, { paths: [] });
  for (const path of ['.github/workflows/ci.yml', '.github/actions/rust/action.yml', '.github/scripts/x\n.mjs']) {
    await doubt(world(), /changes what runs and decides in CI: "\.github\//, { paths: ['b', path] });
  }
  await runs(world(), {}, { paths: ['.github/dependabot.yml', 'x/.github/scripts/a'] });
});

test('it never throws', async () => {
  const lines = [];
  assert.deepEqual(await decideTested({ log: line => lines.push(line) }), []);
  assert.equal(lines.length, 1);
  // A fault of the caller is a doubt too.
  await doubt(world(), /startsWith is not a function/, { warning: true, paths: [5] });
});

test('the comparison and its table are one unit', async () => {
  for (const [entry, failed, other] of [
    ['shadcn-parity-compare (2)', 'shadcn-parity-compare', 'shadcn-parity-compare-table'],
    ['shadcn-parity-compare-table', 'shadcn-parity-compare-table', 'shadcn-parity-compare'],
  ]) {
    await runs(world({ jobs: { 2: withEntries(entry, job(entry, 'failure')) } }), {
      [failed]: /is "failure"/,
      [other]: new RegExp(`goes with ${failed}, which runs`),
      ...needsBuild,
    });
  }
});

test('the build runs when any job that uses it runs', async () => {
  for (const [name, user] of [
    ['shadcn-parity-browser (1)', 'shadcn-parity-browser'],
    ['shadcn-parity-measured (1)', 'shadcn-parity-measured'],
    ['shadcn-parity-reference (1)', 'shadcn-parity-reference'],
    ['shadcn-parity-lock (dom)', 'shadcn-parity-lock'],
  ]) {
    await runs(world({ jobs: { 2: withEntries(name, job(name, 'skipped')) } }),
      { [user]: /is "skipped"/, ...needsBuild });
  }
  // Not for a job that builds for itself.
  await runs(world({ jobs: { 2: withEntries('shadcn-parity-tools', job('shadcn-parity-tools', 'failure')) } }),
    { 'shadcn-parity-tools': /is "failure"/ });
});

test('the build that did not pass runs, whatever its users did', async () => {
  await runs(world({ jobs: { 2: withEntries('shadcn-parity-build', job('shadcn-parity-build', 'failure')) } }),
    { 'shadcn-parity-build': /is "failure"/ });
});

test('the build runs for a new key of its cache', async () => {
  for (const path of ['Cargo.lock', 'x/y/Cargo.lock', 'rust-toolchain.toml']) {
    await runs(world(), { 'shadcn-parity-build': /saves the build cache/ }, { paths: ['b', path] });
  }
  await runs(world(), {}, { paths: ['Cargo.toml', 'a-Cargo.lock', 'Cargo.lock.orig'] });
});

test('the record names the tree of the merge and its first parent', () => {
  assert.equal(record, `ci-tested-${repo.tree}-${repo.base}`);
  // A shallow clone has no parents to walk, and the commit still names them.
  const shallow = directory();
  execFileSync('git', ['clone', '-q', '--depth', '1', `file://${repo.cwd}`, shallow], { env: gitEnv });
  assert.equal(recordName({ cwd: shallow }), record);
});

test('the command line', () => {
  const output = join(directory(), 'output');
  const command = cwd => spawnSync(process.execPath, [script, 'record'],
    { cwd, encoding: 'utf8', env: { ...gitEnv, GITHUB_OUTPUT: output } });
  const plain = repository();
  plain.git('checkout', '-q', 'topic');
  const failed = command(plain.cwd);
  assert.notEqual(failed.status, 0);
  assert.match(failed.stderr, /not a merge of two parents/);
  assert.equal(existsSync(output), false);
  const done = command(repo.cwd);
  assert.equal(done.status, 0, done.stderr);
  assert.equal(readFileSync(output, 'utf8'), `name=${record}\n`);
  assert.notEqual(spawnSync(process.execPath, [script], { cwd: repo.cwd }).status, 0);
});
