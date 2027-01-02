// Which browser jobs may a run on `main` leave out, because the same job already
// passed on the same tree in the run of the pull request?
//
// A pull request run tests a merge commit and uploads an artifact whose name
// says which: `ci-tested-<tree>-<base>`. After a squash merge onto a `main`
// that has not moved, the pushed commit has that tree and that parent.
//
// Every doubt leaves out nothing: more CI than needed is safe, less is not.
//
// Command line: `node .github/scripts/tested.mjs record`, in a pull request run.
import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

export const TESTED_JOBS = [
  'wasm32-browser-tests',
  'shadcn-parity-tools',
  'shadcn-parity-build',
  'shadcn-parity-browser',
  'shadcn-parity-measured',
  'shadcn-parity-reference',
  'shadcn-parity-compare',
  'shadcn-parity-compare-table',
  'shadcn-parity-lock',
  'browser-scripts',
];

// The table reads the parts of its own run.
const COMPARE = ['shadcn-parity-compare', 'shadcn-parity-compare-table'];
const BUILD_USERS = [
  'shadcn-parity-browser', 'shadcn-parity-measured', 'shadcn-parity-reference', ...COMPARE, 'shadcn-parity-lock',
];
// The key of the build cache of `main`, which only the build job saves.
const CACHE_KEY_FILES = ['Cargo.lock', 'rust-toolchain.toml'];
// What records and decides must be what `main` had.
const OWN_FOLDERS = ['.github/workflows/', '.github/actions/', '.github/scripts/'];

const PREFIX = 'ci-tested-';
const PER_PAGE = 30;
const TRIES = 3;

// For the log: text from outside must not look like a command of the runner.
const quoted = value => JSON.stringify(value) ?? 'undefined';

const isCommitId = value => typeof value === 'string' && /^([0-9a-f]{40}|[0-9a-f]{64})$/.test(value);

// An answer that says no. Any other error means that there was no usable answer.
class Doubt extends Error {}

// Read from the commit itself, which names its parents in a shallow clone too.
function readCommit(commit, cwd) {
  const text = execFileSync('git', ['cat-file', 'commit', commit], { cwd, encoding: 'utf8', stdio: 'pipe' });
  const header = text.split('\n\n')[0].split('\n').map(line => line.split(' '));
  const values = key => header.filter(([name]) => name === key).map(([, value]) => value);
  return { tree: values('tree')[0], parents: values('parent') };
}

const nameFor = (tree, base) => `${PREFIX}${tree}-${base}`;

export function recordName({ cwd } = {}) {
  const { tree, parents } = readCommit('HEAD', cwd);
  if (parents.length !== 2) throw new Error(`HEAD is not a merge of two parents, it has ${parents.length}`);
  return nameFor(tree, parents[0]);
}

const pause = milliseconds => new Promise(resolve => setTimeout(resolve, milliseconds));

// One request, tried again when another try can help.
function client({ api, token, fetch, wait }) {
  return async path => {
    for (let attempt = 1; ; attempt += 1) {
      let failure;
      let final = false;
      try {
        const response = await fetch(`${api}${path}`, {
          headers: {
            accept: 'application/vnd.github+json',
            authorization: `Bearer ${token}`,
            'user-agent': 'ci-tested',
          },
          signal: AbortSignal.timeout(30_000),
        });
        if (response.ok) return await response.json();
        failure = `the API answered ${Number(response.status)}`;
        final = !(response.status >= 500 || response.status === 429);
      } catch (error) {
        failure = error.message;
      }
      if (final || attempt === TRIES) throw new Error(`${failure} (${quoted(path)}, try ${attempt})`);
      await wait(attempt * 1000);
    }
  };
}

// All entries of a paged list, or an error.
async function list(get, path, key) {
  const entries = [];
  let total;
  for (let page = 1; total === undefined || entries.length < total; page += 1) {
    const answer = await get(`${path}${path.includes('?') ? '&' : '?'}per_page=${PER_PAGE}&page=${page}`);
    const found = answer?.[key];
    if (!Array.isArray(found) || !Number.isInteger(answer.total_count) || answer.total_count < 0) {
      throw new Error(`the API answer has no list of ${key}`);
    }
    if (total !== undefined && answer.total_count !== total) throw new Error(`the number of ${key} changed between pages`);
    total = answer.total_count;
    entries.push(...found);
    if (found.length === 0) break;
  }
  if (entries.length !== total) throw new Error(`read ${entries.length} of ${total} ${key}`);
  if (new Set(entries.map(entry => entry?.id)).size !== total || entries.some(entry => !Number.isInteger(entry?.id))) {
    throw new Error(`the ids of the ${key} are not unique numbers`);
  }
  return entries;
}

// The tree of the pushed commit, when the push can be compared at all.
function checkPush({ before, sha, paths, cwd }) {
  for (const [name, value] of [['before', before], ['sha', sha]]) {
    if (!isCommitId(value)) throw new Doubt(`${name} is not a commit id: ${quoted(value)}`);
  }
  if (/^0+$/.test(before)) throw new Doubt('a first push has no commit before it');
  const { tree, parents } = readCommit(sha, cwd);
  if (parents.length !== 1 || parents[0] !== before) {
    throw new Doubt('the push is not one commit on top of the commit before it');
  }
  if (!Array.isArray(paths)) throw new Doubt('the changed files of the push are not known');
  if (paths.length === 0) throw new Doubt('the list of changed files is empty');
  const own = paths.find(path => OWN_FOLDERS.some(folder => path.startsWith(folder)));
  if (own !== undefined) throw new Doubt(`the push changes what runs and decides in CI: ${quoted(own)}`);
  return tree;
}

// The head of the one pull request that this commit merged.
async function mergedHead(get, { repository, sha, wait }) {
  let pulls;
  for (let attempt = 1; attempt <= TRIES; attempt += 1) {
    pulls = await get(`/repos/${repository}/commits/${sha}/pulls?per_page=${PER_PAGE}`);
    if (!Array.isArray(pulls)) throw new Error('the API answer has no list of pull requests');
    // A commit that was pushed a moment ago may not be linked yet.
    if (pulls.length > 0 || attempt === TRIES) break;
    await wait(attempt * 5000);
  }
  if (pulls.length !== 1) throw new Doubt(`the commit has ${pulls.length} pull requests, not one`);
  const [pull] = pulls;
  if (!pull?.merged_at) throw new Doubt('the pull request is not merged');
  if (pull.base?.ref !== 'main') throw new Doubt(`the base of the pull request is ${quoted(pull.base?.ref)}, not "main"`);
  if (pull.merge_commit_sha !== sha) throw new Doubt('the pull request was merged as another commit');
  // A fork runs its own workflow and can give an artifact any name.
  const from = pull.head?.repo?.full_name;
  if (from !== repository) throw new Doubt(`the head of the pull request is not in this repository: ${quoted(from ?? null)}`);
  if (!isCommitId(pull.head.sha)) throw new Error('the pull request has no head commit');
  return pull.head.sha;
}

// The run that counts, and the cancelled runs beside it.
async function findRuns(get, { repository, head }) {
  const all = await list(get, `/repos/${repository}/actions/runs?head_sha=${head}&event=pull_request`, 'workflow_runs');
  const runs = all.filter(run => String(run.path).split('@')[0] === '.github/workflows/ci.yml');
  if (runs.length === 0) throw new Doubt('the head of the pull request has no run of ci.yml');
  const open = runs.find(run => run.status !== 'completed');
  if (open) throw new Doubt(`run ${open.id} is not completed: ${quoted(open.status)}`);
  if (runs.some(run => Number.isNaN(Date.parse(run.created_at)))) throw new Error('a run has no creation time');
  if (runs.some(run => !Number.isInteger(run.run_number))) throw new Error('a run has no number');
  // Opening a pull request with labels starts several runs in one second. The
  // number of a workflow's runs only goes up.
  const [newest, ...others] = runs.toSorted((a, b) => (
    Date.parse(b.created_at) - Date.parse(a.created_at) || b.run_number - a.run_number));
  if (others.some(run => run.run_number >= newest.run_number)) {
    throw new Doubt('the time and the number of the runs do not say the same run is the newest');
  }
  if (newest.conclusion !== 'success') {
    throw new Doubt(`the newest run ${newest.id} ended in ${quoted(newest.conclusion)}`);
  }
  const bad = others.find(run => run.conclusion !== 'success' && run.conclusion !== 'cancelled');
  if (bad) throw new Doubt(`another run of the head, ${bad.id}, ended in ${quoted(bad.conclusion)}`);
  return { newest, cancelled: others.filter(run => run.conclusion === 'cancelled') };
}

// The base counts too: `shadcn-parity-lock` compares lists with it.
async function checkRecord(get, { repository, run, expected }) {
  const artifacts = await list(get, `/repos/${repository}/actions/runs/${run}/artifacts`, 'artifacts');
  const records = artifacts.filter(artifact => String(artifact.name).startsWith(PREFIX));
  if (records.length !== 1) throw new Doubt(`run ${run} has ${records.length} records, not one`);
  const [record] = records;
  if (record.expired !== false) throw new Doubt(`the record of run ${run} has expired`);
  if (record.name !== expected) {
    throw new Doubt(`run ${run} tested another tree or base: ${quoted(record.name)}, not ${quoted(expected)}`);
  }
}

// `<job>`, or `<job> (<part>)` for a job of a matrix.
const isEntryOf = (job, { name }) => name === job || (String(name).startsWith(`${job} (`) && name.endsWith(')'));

const succeeded = entry => entry.status === 'completed' && entry.conclusion === 'success';

// Why the job did not pass, or `undefined`. A run that starts only the failed
// jobs again copies the passed ones into the new attempt. So a part passed
// without a rerun when it has a first attempt and no attempt of it failed.
function whyNotPassed(job, entries, cancelled) {
  const own = entries.filter(entry => isEntryOf(job, entry));
  if (own.length === 0) return 'it is not in the newest run';
  for (const name of new Set(own.map(entry => entry.name))) {
    const attempts = own.filter(entry => entry.name === name);
    const failed = attempts.find(entry => !succeeded(entry));
    if (failed) {
      return `${quoted(name)} is ${quoted(failed.conclusion ?? failed.status)} in attempt ${quoted(failed.run_attempt)}`;
    }
    if (!attempts.some(entry => entry.run_attempt === 1)) return `${quoted(name)} has no first attempt`;
  }
  for (const { run, jobs } of cancelled) {
    const failed = jobs.find(entry => isEntryOf(job, entry)
      && !['success', 'cancelled', 'skipped'].includes(entry.conclusion));
    if (failed) return `${quoted(failed.name)} is ${quoted(failed.conclusion)} in the cancelled run ${run}`;
  }
  return undefined;
}

// For each job of `TESTED_JOBS`, why it runs; a job without a reason is left
// out, unless it is in `off`.
function reasons(entries, cancelled, paths, off) {
  const why = new Map();
  for (const job of TESTED_JOBS) {
    const reason = whyNotPassed(job, entries, cancelled);
    if (reason) why.set(job, reason);
  }
  for (const job of COMPARE) {
    const other = COMPARE.find(name => name !== job);
    if (!why.has(job) && why.has(other)) why.set(job, `it goes with ${other}, which runs`);
  }
  if (!why.has('shadcn-parity-build')) {
    // A job that is switched off does not use the build.
    const user = BUILD_USERS.find(job => why.has(job) && !off.includes(job));
    const key = paths.find(path => CACHE_KEY_FILES.includes(path.slice(path.lastIndexOf('/') + 1)));
    if (user) why.set('shadcn-parity-build', `${user} runs and uses its build`);
    else if (key !== undefined) why.set('shadcn-parity-build', `it saves the build cache for the new ${quoted(key)}`);
  }
  return why;
}

// `off`: jobs that something else has already switched off in this run. They
// are no users of the build, and are not in the result.
export async function decideTested(options) {
  const log = options?.log ?? console.log;
  try {
    const {
      api, repository, token, before, sha, paths, cwd, off = [], fetch = globalThis.fetch, wait = pause,
    } = options;
    const tree = checkPush({ before, sha, paths, cwd });
    const get = client({ api, token, fetch, wait });
    const head = await mergedHead(get, { repository, sha, wait });
    const { newest, cancelled } = await findRuns(get, { repository, head });
    await checkRecord(get, { repository, run: newest.id, expected: nameFor(tree, before) });

    const jobsOf = run => list(get, `/repos/${repository}/actions/runs/${run}/jobs?filter=all`, 'jobs');
    const entries = await jobsOf(newest.id);
    const beside = [];
    for (const { id } of cancelled) beside.push({ run: id, jobs: await jobsOf(id) });

    const why = reasons(entries, beside, paths, off);
    for (const job of TESTED_JOBS) {
      if (off.includes(job)) log(`${job} is switched off in this run`);
      else log(why.has(job) ? `${job} runs: ${why.get(job)}` : `${job} is left out: it passed on this tree in run ${newest.id}`);
    }
    return TESTED_JOBS.filter(job => !why.has(job) && !off.includes(job));
  } catch (error) {
    const reason = String(error?.message).replace(/[\r\n]+/g, ' ');
    log(`${error instanceof Doubt ? '' : '::warning::'}No job is left out: ${reason}`);
    return [];
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv[2] !== 'record') throw new Error('usage: tested.mjs record');
  appendFileSync(process.env.GITHUB_OUTPUT, `name=${recordName({ cwd: process.cwd() })}\n`);
}
