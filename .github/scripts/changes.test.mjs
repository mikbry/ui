import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { changedFiles, covers, decide, decideCode, decidePackages, EXCEPTIONS, isDocument, PACKAGE_PATHS } from './changes.mjs';
import { evaluate, GATES } from './ci-result.mjs';
import { recordName, TESTED_JOBS } from './tested.mjs';

const script = fileURLToPath(new URL('./changes.mjs', import.meta.url));
const temporary = [];
after(() => temporary.forEach(directory => rmSync(directory, { recursive: true, force: true })));

// A repository of its own, without the settings or `GIT_*` variables of the caller.
const gitEnv = {
  ...Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith('GIT_'))),
  GIT_CONFIG_GLOBAL: '/dev/null',
  GIT_CONFIG_NOSYSTEM: '1',
  GIT_AUTHOR_NAME: 'test', GIT_AUTHOR_EMAIL: 'test@example.invalid',
  GIT_COMMITTER_NAME: 'test', GIT_COMMITTER_EMAIL: 'test@example.invalid',
};

// `main` with the given files, and a branch `topic` that starts there.
function repository(files) {
  const cwd = mkdtempSync(join(tmpdir(), 'ci-changes-'));
  temporary.push(cwd);
  const git = (...args) => execFileSync('git', args, { cwd, env: gitEnv, encoding: 'utf8' }).trim();
  const write = (path, text = `${path}\n`) => {
    mkdirSync(dirname(join(cwd, path)), { recursive: true });
    writeFileSync(join(cwd, path), text);
  };
  const commit = () => {
    git('add', '-A');
    git('commit', '-q', '-m', 'step');
    return git('rev-parse', 'HEAD');
  };
  git('init', '-q', '-b', 'main');
  files.forEach(file => write(file));
  const base = commit();
  git('checkout', '-q', '-b', 'topic');
  return { cwd, git, write, commit, base };
}

const labelled = (...names) => async () => ({ ok: true, json: async () => ({ labels: names.map(name => ({ name })) }) });
const pullRequest = (base, head) => ({
  GITHUB_EVENT_NAME: 'pull_request', GITHUB_API_URL: 'https://api.invalid', GITHUB_REPOSITORY: 'o/r',
  PR_NUMBER: '7', PR_BASE_SHA: base, PR_HEAD_SHA: head, GH_TOKEN: 'token',
});
const quiet = () => {};

test('documents only', () => {
  assert.equal(decideCode(['docs/a.md', 'CHANGELOG.md', 'docs/reports/x/a b.png', '.vscode/settings.json']).code, false);
});

test('a README under examples is a document', () => {
  assert.equal(decideCode(['examples/python-example/README.md', 'crates/console/tools/README.md']).code, false);
});

test('one other file makes the list code', () => {
  assert.equal(decideCode(['docs/a.md', 'crates/core/src/lib.rs']).code, true);
});

test('the Rust version file is code', () => {
  assert.equal(isDocument('rust-toolchain.toml'), false);
  assert.equal(decideCode(['docs/a.md', 'rust-toolchain.toml']).code, true);
});

test('what is code', () => {
  for (const path of [
    'scripts/record-real-window.sh', '.cargo/audit.toml', '.github/workflows/ci.yml', '.github/scripts/changes.mjs',
    'docs/a.json', 'docs/a.toml', 'docs/a.rs', 'docs/a.mjs', 'docs/a.py', 'Cargo.toml', 'deny.toml',
    'crates/graphics/tests/goldens/A_1x.png', 'crates/text/LICENSE-MIT', 'x/docs/a.png', 'some/unknown-file', '.gitignore',
    'a.md.rs', 'docs',
  ]) {
    assert.equal(isDocument(path), false, path);
  }
});

// One known input for each exception, so that dropping an entry fails here even
// where no scan in `ci.test.mjs` sees the reader.
const INPUTS = [
  'README.md',
  'crates/core/README.md',
  'docs/architecture/0026-state-views-and-async.md',
  'docs/public-names.md',
  'docs/reports/native-overlays-1357/README.md',
  'docs/reports/overlay-accessibility-1339/README.md',
  'docs/reference-harness/goldens/a file.png',
  'docs/reports/checkbox-276/canvas-focus/README.md',
  'examples/shadcn-parity/oracle/COVERAGE.md',
  'examples/shadcn-parity/VIEWER-TEXTS.md',
  'examples/shadcn-parity/VIEWER-COMPARISON.md',
  'examples/shadcn-parity/fonts/lato/PROVENANCE.md',
  'examples/shadcn-parity/images/attachment/README.md',
  'examples/shadcn-parity/reference/README.md',
  'examples/shadcn-parity/viewer-reference/README.md',
];

test('each exception is code', () => {
  for (const path of INPUTS) {
    assert.equal(isDocument(path), false, path);
    assert.equal(decideCode([path]).code, true, path);
  }
  for (const entry of EXCEPTIONS) assert.ok(INPUTS.some(path => covers(entry, path)), `no input listed for ${entry}`);
});

test('what the check of the packages reads is code', () => {
  for (const path of ['LICENSE-MIT', 'LICENSE-APACHE', 'crates/core/LICENSE-MIT', 'crates/core/LICENSE-APACHE', 'crates/web/README.md']) {
    assert.equal(decideCode([path]).code, true, path);
  }
});

test('`*` stands for one name', () => {
  assert.equal(covers('crates/*/README.md', 'crates/a/README.md'), true);
  for (const path of ['crates/README.md', 'crates/a/b/README.md', 'crates/a/README.md.txt', 'x/a/README.md']) {
    assert.equal(covers('crates/*/README.md', path), false, path);
  }
});

test('an empty list is code', () => {
  assert.equal(decideCode([]).code, true);
});

test('what `main` gained since the branch started does not count', () => {
  const repo = repository(['crates/a.rs', 'docs/a.md']);
  repo.write('docs/a.md', 'more\n');
  const head = repo.commit();
  repo.git('checkout', '-q', 'main');
  repo.write('crates/a.rs', 'changed on main\n');
  const base = repo.commit();
  assert.deepEqual(changedFiles(base, head, { cwd: repo.cwd }), ['docs/a.md']);
});

test('a renamed or deleted source counts, and paths keep their spaces', () => {
  const repo = repository(['crates/moved.rs', 'crates/gone.rs']);
  mkdirSync(join(repo.cwd, 'docs'));
  repo.git('mv', 'crates/moved.rs', 'docs/moved.md');
  repo.git('rm', '-q', 'crates/gone.rs');
  repo.write('docs/with space é.md');
  const paths = changedFiles(repo.base, repo.commit(), { cwd: repo.cwd });
  assert.deepEqual(paths.sort(), ['crates/gone.rs', 'crates/moved.rs', 'docs/moved.md', 'docs/with space é.md']);
  assert.equal(decideCode(paths).code, true);
});

test('a file name cannot write a command into the log', async () => {
  const repo = repository(['docs/a.md']);
  repo.write('docs/x\n::error::y');
  const lines = [];
  const env = pullRequest(repo.base, repo.commit());
  const outputs = await decide(env, { cwd: repo.cwd, fetch: labelled(), log: line => lines.push(line) });
  assert.equal(outputs.code, true);
  assert.match(lines.join('\n'), /x\\n::error::y/);
  assert.doesNotMatch(lines.join('\n'), /^\s*::/m);
});

test('labels present and absent', async () => {
  const repo = repository(['docs/a.md']);
  repo.write('docs/a.md', 'more\n');
  const env = pullRequest(repo.base, repo.commit());
  const run = (...names) => decide(env, { cwd: repo.cwd, fetch: labelled(...names), log: quiet });
  const none = { code: false, 'full-matrix': false, scripts: false, packages: false, tested: '', reference: 'none' };
  assert.deepEqual(await run(), none);
  assert.deepEqual(await run('ci:full-matrix', 'other'), { ...none, 'full-matrix': true });
  assert.deepEqual(await run('ci:scripts'), { ...none, scripts: true });
  assert.deepEqual(await run('ci:packages'), { ...none, packages: true });
});

test('the labels are read from the pull request', async () => {
  const asked = [];
  await decide(pullRequest('', ''), {
    log: quiet,
    fetch: async (url, options) => {
      asked.push([url, options.headers.authorization]);
      return labelled()();
    },
  });
  assert.deepEqual(asked, [['https://api.invalid/repos/o/r/pulls/7', 'Bearer token']]);
});

test('an API error turns the outputs of the labels on, with a warning', async () => {
  const repo = repository(['docs/a.md']);
  repo.write('docs/a.md', 'more\n');
  const env = pullRequest(repo.base, repo.commit());
  const failures = [
    async () => { throw new Error('no network'); },
    async () => ({ ok: false, status: 403 }),
    async () => ({ ok: true, json: async () => ({ message: 'not found' }) }),
    async () => ({ ok: true, json: async () => JSON.parse('<') }),
  ];
  for (const fetch of failures) {
    const lines = [];
    const outputs = await decide(env, { cwd: repo.cwd, fetch, log: line => lines.push(line) });
    assert.deepEqual(outputs, { code: false, 'full-matrix': true, scripts: true, packages: true, tested: '', reference: 'none' });
    assert.ok(lines.some(line => line.startsWith('::warning::')));
  }
});

test('an error of git is code', async () => {
  const repo = repository(['docs/a.md']);
  const unknown = 'a'.repeat(40);
  for (const [base, head] of [[repo.base, unknown], [unknown, repo.base], ['', repo.base], [repo.base, undefined]]) {
    const outputs = await decide(pullRequest(base, head), { cwd: repo.cwd, fetch: labelled(), log: quiet });
    assert.equal(outputs.code, true, `${base}...${head}`);
    assert.equal(outputs.packages, true, `${base}...${head}`);
  }
  // No difference at all: an empty list.
  const same = await decide(pullRequest(repo.base, repo.base), { cwd: repo.cwd, fetch: labelled(), log: quiet });
  assert.equal(same.code, true);
  assert.equal(same.packages, true);
});

// One path for each name and each entry of `PACKAGE_PATHS`.
const OF_PACKAGES = [
  'Cargo.toml', 'crates/core/Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'build.rs', 'crates/graphics/build.rs',
  '.github/scripts/examples-list.mjs',
  '.github/scripts/published-crates.mjs',
  '.github/workflows/ci.yml',
  'README.md',
  'crates/graphics/tests/common/visible.rs',
  'crates/mikui/examples/examples.toml',
  'crates/mikui/renderer.rs',
  'crates/mikui/tests/fixtures/outside-project/main.rs',
  'scripts/check-outside-project.mjs',
  'scripts/check-publish.mjs',
];

test('what can change a package', () => {
  for (const path of OF_PACKAGES) assert.equal(decidePackages(['docs/a.md', path]).packages, true, path);
  for (const entry of PACKAGE_PATHS) assert.ok(OF_PACKAGES.some(path => covers(entry, path)), `no path listed for ${entry}`);
  for (const path of [
    'crates/core/src/lib.rs', 'docs/a.md', 'crates/core/README.md', 'docs/a.toml', 'crates/core/src/renderer.rs', 'x/Cargo.toml.orig',
    'a-build.rs', 'scripts/check-two-crates.sh', '.github/scripts/changes.mjs', '.github/workflows/other.yml',
  ]) {
    assert.equal(decidePackages([path]).packages, false, path);
  }
  assert.equal(decidePackages([]).packages, true);
});

test('a manifest in a pull request turns `packages` on', async () => {
  const repo = repository(['crates/a/Cargo.toml']);
  repo.write('crates/a/Cargo.toml', 'more\n');
  const outputs = await decide(pullRequest(repo.base, repo.commit()), { cwd: repo.cwd, fetch: labelled(), log: quiet });
  assert.deepEqual(outputs, { code: true, 'full-matrix': false, scripts: false, packages: true, tested: '', reference: 'none' });
});

const push = (before, sha) => ({ GITHUB_EVENT_NAME: 'push', PUSH_BEFORE: before, PUSH_SHA: sha });
// The API says no, so a push leaves nothing out.
const refused = async () => ({ ok: false, status: 403 });
const pushed = (env, cwd, log = quiet) => decide(env, { cwd, log, fetch: refused });

test('a push runs everything; `packages` follows its diff', async () => {
  const repo = repository(['Cargo.toml', 'docs/a.md']);
  repo.write('docs/a.md', 'more\n');
  const documents = repo.commit();
  const all = { code: true, 'full-matrix': true, scripts: true, tested: '', reference: 'none' };
  assert.deepEqual(await pushed(push(repo.base, documents), repo.cwd), { ...all, packages: false });
  repo.write('Cargo.toml', 'more\n');
  const manifest = repo.commit();
  assert.deepEqual(await pushed(push(documents, manifest), repo.cwd), { ...all, packages: true });
  // The whole push counts, not only its last commit.
  repo.write('docs/a.md', 'again\n');
  assert.deepEqual(await pushed(push(documents, repo.commit()), repo.cwd), { ...all, packages: true });
});

test('a push that replaced the branch compares the two ends', async () => {
  const repo = repository(['docs/a.md']);
  repo.write('Cargo.toml');
  const before = repo.commit();
  repo.git('checkout', '-q', 'main');
  repo.write('docs/a.md', 'more\n');
  assert.equal((await pushed(push(before, repo.commit()), repo.cwd)).packages, true);
});

test('a push without a usable diff turns `packages` on, with a warning', async () => {
  const repo = repository(['docs/a.md']);
  const unknown = 'a'.repeat(40);
  const cases = [['0'.repeat(40), repo.base], [unknown, repo.base], [repo.base, unknown], ['', repo.base], [undefined, undefined]];
  for (const [before, sha] of cases) {
    const lines = [];
    assert.equal((await pushed(push(before, sha), repo.cwd, line => lines.push(line))).packages, true, `${before}..${sha}`);
    assert.ok(lines.some(line => line.startsWith('::warning::')), `${before}..${sha}`);
  }
  // No difference at all: an empty list.
  assert.equal((await pushed(push(repo.base, repo.base), repo.cwd)).packages, true);
});

const EVERYTHING = { code: true, 'full-matrix': true, scripts: true, packages: true, tested: '', reference: 'all' };

test('the night run, a run by hand and any other event leave nothing out', async () => {
  for (const event of ['schedule', 'workflow_dispatch', 'merge_group', '', undefined]) {
    const env = { ...pullRequest('', ''), GITHUB_EVENT_NAME: event };
    const outputs = await decide(env, { fetch: () => assert.fail('asked the API'), log: quiet });
    assert.deepEqual(outputs, EVERYTHING, `${event}`);
    assert.equal(judged(event, outputs).ok, true, `${event}`);
    for (const job of Object.keys(GATES)) assert.equal(judged(event, outputs, [job]).ok, false, `${event}: ${job}`);
  }
});

test('a push with an unknown diff leaves nothing out', async () => {
  const repo = repository(['docs/a.md']);
  const outputs = await decide(push('a'.repeat(40), repo.base),
    { cwd: repo.cwd, fetch: () => assert.fail('asked the API'), log: quiet });
  assert.deepEqual(outputs, EVERYTHING);
});

test('the reference follows the diff of a pull request', async () => {
  const repo = repository(['docs/a.md']);
  repo.write('crates/web/styles.css');
  const outputs = await decide(pullRequest(repo.base, repo.commit()), { cwd: repo.cwd, fetch: labelled(), log: quiet });
  assert.deepEqual([outputs.tested, outputs.reference], ['', '|tool|']);
  const unknown = await decide(pullRequest('a'.repeat(40), repo.base), { cwd: repo.cwd, fetch: labelled(), log: quiet });
  assert.deepEqual([unknown.tested, unknown.reference], ['', 'all']);
});

// What `ci-result` says when these jobs were skipped and all others succeeded.
function judged(event, outputs, skipped = []) {
  const needs = Object.fromEntries(Object.keys(GATES).map(job => [job, { result: skipped.includes(job) ? 'skipped' : 'success' }]));
  // As `$GITHUB_OUTPUT` has them.
  needs.changes.outputs = Object.fromEntries(Object.entries(outputs).map(([name, value]) => [name, `${value}`]));
  return evaluate(JSON.stringify(needs), event);
}

// A push that squashed the one commit of a pull request onto an unmoved `main`,
// and the run of that pull request, in which `skipped` did not run.
async function merged(file, skipped, log = quiet) {
  const repo = repository(['docs/a.md']);
  repo.write(file);
  const head = repo.commit();
  const tree = repo.git('rev-parse', `${head}^{tree}`);
  const merge = repo.git('commit-tree', tree, '-p', repo.base, '-p', head, '-m', 'merge');
  repo.git('checkout', '-q', '--detach', merge);
  const record = recordName({ cwd: repo.cwd });
  const squash = repo.git('commit-tree', tree, '-p', repo.base, '-m', 'squash');
  const jobs = TESTED_JOBS.map((name, i) => (
    { id: i + 1, name, run_attempt: 1, status: 'completed', conclusion: skipped.includes(name) ? 'skipped' : 'success' }));
  const fetch = async url => {
    const { pathname } = new URL(url);
    const body = pathname.endsWith('/pulls') ? [{
      merged_at: 'then', base: { ref: 'main' }, merge_commit_sha: squash, head: { sha: head, repo: { full_name: 'o/r' } },
    }] : pathname.endsWith('/runs') ? {
      total_count: 1,
      workflow_runs: [{ id: 2, status: 'completed', conclusion: 'success', path: '.github/workflows/ci.yml', run_number: 2, created_at: '2000-01-01T00:00:00Z' }],
    } : pathname.endsWith('/artifacts') ? { total_count: 1, artifacts: [{ id: 3, name: record, expired: false }] }
      : { total_count: jobs.length, jobs };
    return { ok: true, json: async () => body };
  };
  const env = { ...push(repo.base, squash), GITHUB_API_URL: 'https://api.invalid', GITHUB_REPOSITORY: 'o/r', GH_TOKEN: 'token' };
  return decide(env, { cwd: repo.cwd, fetch, log });
}

const names = value => value.split('|').filter(Boolean);

test('a job that the pull request skipped runs on `main`', async () => {
  // `browser-scripts` without its label, on the same tree.
  const outputs = await merged('crates/a.rs', ['browser-scripts']);
  assert.equal(outputs.scripts, true);
  assert.deepEqual(names(outputs.tested), TESTED_JOBS.filter(job => !['browser-scripts', 'shadcn-parity-reference'].includes(job)));
  assert.equal(judged('push', outputs, [...names(outputs.tested), 'shadcn-parity-reference']).ok, true);
  assert.equal(judged('push', outputs, ['browser-scripts']).ok, false);
});

test('a push with nothing for the reference: skipped in the pull request, it does not make the build run', async () => {
  const lines = [];
  const outputs = await merged('crates/a.rs', ['shadcn-parity-reference'], line => lines.push(line));
  assert.equal(outputs.reference, 'none');
  assert.deepEqual(names(outputs.tested), TESTED_JOBS.filter(job => job !== 'shadcn-parity-reference'));
  assert.equal(judged('push', outputs, [...names(outputs.tested), 'shadcn-parity-reference']).ok, true);
  const log = lines.join('\n');
  assert.match(log, /^reference=none: ./m);
  assert.match(log, /^tested=\|wasm32-browser-tests\|.*: ./m);
});

test('a push whose diff the measuring reads: a skipped reference job runs, and the build with it', async () => {
  const outputs = await merged('examples/shadcn-parity/tokens.css', ['shadcn-parity-reference']);
  assert.equal(outputs.reference, 'all');
  assert.deepEqual(names(outputs.tested),
    TESTED_JOBS.filter(job => !['shadcn-parity-reference', 'shadcn-parity-build'].includes(job)));
});

test('the command line writes the outputs', () => {
  const directory = mkdtempSync(join(tmpdir(), 'ci-outputs-'));
  temporary.push(directory);
  for (const event of ['push', 'schedule']) {
    const file = join(directory, event);
    const run = spawnSync(process.execPath, [script], {
      encoding: 'utf8',
      env: { ...process.env, GITHUB_EVENT_NAME: event, PUSH_BEFORE: '', GITHUB_OUTPUT: file },
    });
    assert.equal(run.status, 0, run.stderr);
    assert.equal(readFileSync(file, 'utf8'),
      'code=true\nfull-matrix=true\nscripts=true\npackages=true\ntested=\nreference=all\n', event);
  }
});
