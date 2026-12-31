import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { changedFiles, covers, decide, decideCode, EXCEPTIONS, isDocument } from './changes.mjs';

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
  assert.deepEqual(await run(), { code: false, 'full-matrix': false, scripts: false });
  assert.deepEqual(await run('ci:full-matrix', 'other'), { code: false, 'full-matrix': true, scripts: false });
  assert.deepEqual(await run('ci:scripts'), { code: false, 'full-matrix': false, scripts: true });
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

test('an API error turns both label outputs on, with a warning', async () => {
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
    assert.deepEqual(outputs, { code: false, 'full-matrix': true, scripts: true });
    assert.ok(lines.some(line => line.startsWith('::warning::')));
  }
});

test('an error of git is code', async () => {
  const repo = repository(['docs/a.md']);
  const unknown = 'a'.repeat(40);
  for (const [base, head] of [[repo.base, unknown], [unknown, repo.base], ['', repo.base], [repo.base, undefined]]) {
    const outputs = await decide(pullRequest(base, head), { cwd: repo.cwd, fetch: labelled(), log: quiet });
    assert.equal(outputs.code, true, `${base}...${head}`);
  }
  // No difference at all: an empty list.
  const same = await decide(pullRequest(repo.base, repo.base), { cwd: repo.cwd, fetch: labelled(), log: quiet });
  assert.equal(same.code, true);
});

test('a push runs everything and asks nothing', async () => {
  const outputs = await decide({ GITHUB_EVENT_NAME: 'push' }, { fetch: () => assert.fail('asked the API'), log: quiet });
  assert.deepEqual(outputs, { code: true, 'full-matrix': true, scripts: true });
});

test('the command line writes the three outputs', () => {
  const directory = mkdtempSync(join(tmpdir(), 'ci-outputs-'));
  temporary.push(directory);
  const file = join(directory, 'output');
  const run = spawnSync(process.execPath, [script], {
    encoding: 'utf8',
    env: { ...process.env, GITHUB_EVENT_NAME: 'push', GITHUB_OUTPUT: file },
  });
  assert.equal(run.status, 0, run.stderr);
  assert.equal(readFileSync(file, 'utf8'), 'code=true\nfull-matrix=true\nscripts=true\n');
});
