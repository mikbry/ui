// The test legs, their runner, their matrix in the workflow and the caches.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { main } from './run-test-legs.mjs';
import { argumentsOf, GROUPS, LEGS } from './test-legs.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const read = path => readFileSync(root + path, 'utf8');
const workflow = read('.github/workflows/ci.yml');
const jobOf = name => new RegExp(`^  ${name}:\\n((?:(?:    .*)?\\n)+)`, 'm').exec(workflow)[1];

test('every leg is in exactly one group, and no group is empty', () => {
  assert.equal(LEGS.length, 19);
  assert.equal(new Set(LEGS.map(leg => leg.name)).size, LEGS.length, 'a leg is listed twice');
  for (const leg of LEGS) assert.ok(GROUPS.includes(leg.group), `${leg.name}: ${leg.group}`);
  for (const group of GROUPS) assert.ok(LEGS.some(leg => leg.group === group), group);
});

test('the matrix has exactly the groups of the list, and no group cancels another', () => {
  const job = jobOf('test');
  assert.deepEqual(/^        group: \[(.*)\]$/m.exec(job)[1].split(', '), GROUPS);
  assert.match(job, /^      fail-fast: false$/m);
  assert.match(job, /^        run: node \.github\/scripts\/run-test-legs\.mjs --group \$\{\{ matrix\.group \}\}$/m);
});

test('the Linux steps of `mikui-graphics-compile` run in its group, also after a failed leg', () => {
  const { group } = LEGS.find(leg => leg.name === 'mikui-graphics-compile');
  const job = jobOf('test');
  const before = `runner.os == 'Linux' && matrix.group == '${group}'`;
  assert.ok(job.includes(`bridge\n        if: ${before}\n`), 'headers');
  assert.ok(job.indexOf('AT-SPI bridge') < job.indexOf('run: node .github/scripts/run-test-legs.mjs'), 'the headers come first');
  for (const name of ['winit platform with a display', 'accessibility tests without a display']) {
    assert.ok(job.includes(`${name}\n        if: \${{ !cancelled() && ${before} }}\n`), name);
  }
});

test('macOS excludes `mikui-py` from the workspace leg only', () => {
  for (const leg of LEGS) {
    const linux = argumentsOf(leg, 'linux');
    assert.deepEqual(linux, ['test', ...leg.args, '--locked'], leg.name);
    const expected = leg.name === 'workspace-default' ? ['test', ...leg.args, '--exclude', 'mikui-py', '--locked'] : linux;
    assert.deepEqual(argumentsOf(leg, 'darwin'), expected, leg.name);
  }
});

// ---- the runner, with a `cargo` of its own ----------------------------------

const temporary = [];
after(() => temporary.forEach(directory => rmSync(directory, { recursive: true, force: true })));

// Logs its arguments and fails for the packages `b` and `d`.
function run(argv, options) {
  const directory = mkdtempSync(join(tmpdir(), 'ci-legs-'));
  temporary.push(directory);
  const command = join(directory, 'cargo');
  writeFileSync(command, '#!/bin/sh\necho "$*" >> "$CALLS"\ncase "$3" in b) exit 101;; d) kill -9 $$;; esac\n');
  chmodSync(command, 0o755);
  const env = { ...process.env, CALLS: join(directory, 'calls'), GITHUB_STEP_SUMMARY: join(directory, 'summary'), GITHUB_ACTIONS: 'true' };
  const legs = ['a', 'b', 'c', 'd', 'e'].map(name => ({ group: 'g', name, args: ['-p', name] }));
  legs.push({ group: 'other', name: 'f', args: ['-p', 'f'] });
  const lines = [];
  const status = main(argv, { legs, command, env, system: 'linux', log: line => lines.push(line), ...options });
  const content = name => { try { return readFileSync(join(directory, name), 'utf8'); } catch { return ''; } };
  return { status, output: lines.join('\n'), calls: content('calls').split('\n').filter(Boolean), summary: content('summary') };
}

test('the runner goes on after a failure and names all of them', () => {
  const { status, output, calls, summary } = run(['--group', 'g']);
  assert.equal(status, 1);
  assert.deepEqual(calls, ['a', 'b', 'c', 'd', 'e'].map(name => `test -p ${name} --locked`));
  assert.match(output, /^::error::FAILED b after \d+ s: exit 101$/m);
  assert.match(output, /^::error::FAILED d after \d+ s: SIGKILL$/m);
  assert.match(output, /^::group::a\ncargo test -p a --locked\n::endgroup::\nPASS a in \d+ s$/m);
  assert.match(summary, /2 of 5 failed/);
  assert.match(summary, /^\| b \| \*\*exit 101\*\* \| \d+ \|$/m);
  assert.match(summary, /^\| e \| passed \| \d+ \|$/m);
});

test('a leg that hangs is stopped with what it started, and the next one runs', () => {
  const directory = mkdtempSync(join(tmpdir(), 'ci-hang-'));
  temporary.push(directory);
  const command = join(directory, 'cargo');
  writeFileSync(command, `#!/bin/sh\n[ "$3" = a ] || exit 0\nsleep 60 &\necho $! > "${directory}/child"\nwait\n`);
  chmodSync(command, 0o755);
  // The first start of a new file can take seconds: the system checks it.
  assert.equal(spawnSync(command).status, 0);
  const { status, output } = run(['--group', 'g'], { command, limit: 3 });
  assert.equal(status, 1);
  assert.match(output, /^::error::FAILED a after \d+ s: stopped after 3 s$/m);
  assert.match(output, /^PASS b /m);
  const child = Number(readFileSync(join(directory, 'child'), 'utf8'));
  const state = spawnSync('ps', ['-o', 'stat=', '-p', String(child)], { encoding: 'utf8' }).stdout.trim();
  assert.ok(state === '' || state.startsWith('Z'), `the child of the leg still runs: ${state}`);
});

test('a group that passes exits 0', () => {
  assert.equal(run(['--group', 'other']).status, 0);
});

test('a command that does not start is a failure', () => {
  const { status, output } = run(['--group', 'other'], { command: '/does/not/exist' });
  assert.equal(status, 1);
  assert.match(output, /FAILED f after \d+ s: did not start/);
});

test('an unknown or missing group runs nothing and is an error', () => {
  for (const argv of [[], ['--group'], ['--group', 'nothing'], ['g']]) {
    const { status, calls } = run(argv);
    assert.equal(status, 2, argv.join(' '));
    assert.deepEqual(calls, []);
  }
});

// ---- the caches --------------------------------------------------------------

const workflows = readdirSync(`${root}.github/workflows`).map(name => `.github/workflows/${name}`);
const actions = readdirSync(`${root}.github/actions`).map(name => `.github/actions/${name}/action.yml`);
const CACHE = '.github/actions/cargo-cache/action.yml';
const ON_MAIN = "github.event_name == 'push' && github.ref == 'refs/heads/main'";

test('only `cargo-cache` uses `actions/cache`', () => {
  for (const path of [...workflows, ...actions].filter(path => path !== CACHE)) {
    assert.doesNotMatch(read(path), /uses:\s*actions\/cache\b/, path);
  }
});

// `setup-node` with `cache: npm` saves in every run. It is small, and it is the
// one exception.
test('no cargo cache is saved outside a push to `main`', () => {
  const steps = read(CACHE).split(/^  steps:$/m)[1].split(/^    - /m).slice(1);
  const uses = steps.map(step => /uses: (\S+)/.exec(step)[1]);
  assert.deepEqual(uses, ['actions/cache@v4', 'actions/cache/restore@v4', 'actions/cache@v4', 'actions/cache/restore@v4']);
  const conditions = steps.map(step => /^if: (.*)$/m.exec(step)[1]);
  for (const [i, target] of [[0, 'true'], [2, 'false']]) {
    const saves = `inputs.save == 'true' && ${ON_MAIN}`;
    assert.equal(conditions[i], `inputs.target == '${target}' && ${saves}`);
    assert.equal(conditions[i + 1], `inputs.target == '${target}' && !(${saves})`);
    // An entry is found only with the paths and the key it was saved with.
    const withOf = step => step.slice(step.indexOf('with:')).split('\n').filter(line => !/^\s*#/.test(line));
    assert.deepEqual(withOf(steps[i]), withOf(steps[i + 1]));
  }
  for (const [i, step] of steps.entries()) {
    // A build belongs to one compiler; the downloaded crates do not.
    const rust = i < 2 ? "${{ hashFiles('rust-toolchain.toml') }}-" : '';
    const prefix = `\${{ runner.os }}-cargo-\${{ inputs.name }}-${rust}`;
    assert.ok(step.includes(`        key: ${prefix}\${{ hashFiles('**/Cargo.lock') }}\n`), `key of step ${i}`);
    assert.match(step.slice(step.indexOf('restore-keys: |\n')), new RegExp(`^restore-keys: \\|\\n +${prefix.replace(/[$.*{}()|]/g, '\\$&')}\\s*(#.*\\s*)?$`), `restore-keys of step ${i}`);
  }
});

test('only the listed jobs keep `target`, and they prune it last', () => {
  const jobs = workflow.split(/^jobs:$/m)[1].split(/^  (?=[\w-]+:$)/m).slice(1)
    .map(text => [text.slice(0, text.indexOf(':')), text.split('\n').filter(line => !/^\s*(#|$)/.test(line))]);
  const full = [], savers = [];
  for (const [name, lines] of jobs) {
    const at = lines.findIndex(line => line.endsWith('uses: ./.github/actions/cargo-cache'));
    if (at < 0) continue;
    const inputs = [];
    for (let i = at + 2; lines[i]?.startsWith('          '); i++) inputs.push(lines[i].trim());
    if (!inputs.includes("target: 'false'")) {
      full.push(name);
      assert.equal(lines.at(-1).trim(), '- uses: ./.github/actions/cargo-prune', name);
    } else {
      assert.ok(inputs.includes('name: registry'), name);
      if (!inputs.includes("save: 'false'")) {
        savers.push(name);
        assert.ok(lines.some(line => line.endsWith('run: cargo fetch --locked')), `${name} saves an incomplete entry`);
      }
    }
  }
  assert.deepEqual(full, ['clippy', 'test', 'shadcn-parity-build']);
  // One for each system that has such jobs.
  assert.deepEqual(savers, ['windows-uia', 'mikui-backend-matrix']);
});

test('the workflow keeps line numbers only', () => {
  assert.match(workflow, /^env:\n(  .*\n)*  CARGO_PROFILE_DEV_DEBUG: line-tables-only$/m);
});
