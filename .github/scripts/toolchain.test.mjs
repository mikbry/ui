// The Rust version is written down once, in `rust-toolchain.toml`, and every job
// that uses Rust takes it from there.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { runLines } from './ci-checks.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const read = path => readFileSync(root + path, 'utf8');

const WORKFLOWS = readdirSync(`${root}.github/workflows`).filter(name => /\.ya?ml$/.test(name))
  .map(name => `.github/workflows/${name}`);
const ACTIONS = readdirSync(`${root}.github/actions`).map(name => `.github/actions/${name}/action.yml`);
const RUST_ACTION = './.github/actions/rust';

const withoutComments = text => text.split('\n').filter(line => !/^\s*#/.test(line)).join('\n');

// The steps of each job, each as its own text. A step starts with `- ` at the
// indentation of the first one below `steps:`.
function stepsOfJobs(text) {
  const jobs = new Map();
  let job, indent, inJobs = false, inSteps = false;
  for (const line of withoutComments(text).split('\n')) {
    if (line === 'jobs:') { inJobs = true; continue; }
    if (!inJobs || !line.trim()) continue;
    const header = /^  ([\w-]+):\s*$/.exec(line);
    if (header) {
      jobs.set(header[1], job = []);
      inSteps = false;
    } else if (/^    steps:\s*$/.test(line)) {
      inSteps = true;
      indent = undefined;
    } else if (inSteps) {
      const start = /^( +)- /.exec(line);
      indent ??= start?.[1].length;
      if (line.search(/\S/) < indent) inSteps = false;
      else if (start?.[1].length === indent) job.push(line);
      else job[job.length - 1] += `\n${line}`;
    }
  }
  return jobs;
}

const usesOf = step => /^\s*(?:- )?uses:\s*(\S+)/m.exec(step)?.[1];
const commandsOf = step => runLines(step).map(([, line]) => line);

const RUST_COMMAND = /(^|[\s;&|(])(cargo|rustc|wasm-pack)(\s|$)|build\.sh\b|run-test-legs\.mjs\b|check-(publish|outside-project)\.mjs\b/;
// Actions that call the Rust of the runner.
const RUST_ACTIONS = /^rustsec\/audit-check@/;

// Whether a command uses Rust, itself or through a shell script of the repository.
function commandUsesRust(command) {
  if (RUST_COMMAND.test(command)) return true;
  return (command.match(/[\w./-]+\.sh\b/g) ?? []).some(path => existsSync(root + path)
    && RUST_COMMAND.test(withoutComments(read(path))));
}

function stepUsesRust(step) {
  const uses = usesOf(step);
  if (uses === RUST_ACTION) return false;
  if (uses?.startsWith('./')) return commandsOf(read(`${uses.slice(2)}/action.yml`)).some(commandUsesRust);
  return RUST_ACTIONS.test(uses ?? '') || commandsOf(step).some(commandUsesRust);
}

const jobs = WORKFLOWS.flatMap(path => [...stepsOfJobs(read(path))].map(([name, steps]) => ({ path, name, steps })));
const rustJobs = jobs.filter(job => job.steps.some(stepUsesRust));
const isMsrv = job => job.path.endsWith('/ci.yml') && job.name === 'msrv';

test('the scan finds the jobs that use Rust', () => {
  assert.ok(rustJobs.length >= 21, `found ${rustJobs.length} jobs`);
  for (const name of ['clippy', 'test', 'windows-uia', 'cargo-audit', 'terminal-scripts', 'browser-scripts', 'measure', 'msrv']) {
    assert.ok(rustJobs.some(job => job.name === name), name);
  }
});

test('every job that uses Rust installs it first, after the checkout', () => {
  for (const { path, name, steps } of rustJobs) {
    const where = `${path}: ${name}`;
    const checkout = steps.findIndex(step => usesOf(step)?.startsWith('actions/checkout@'));
    const install = steps.findIndex(step => usesOf(step) === RUST_ACTION);
    const first = steps.findIndex(stepUsesRust);
    assert.ok(checkout >= 0, `${where} has no checkout`);
    assert.ok(install > checkout, `${where} does not use ${RUST_ACTION} after the checkout`);
    // `msrv` checks the version it got, which is not a use of it.
    if (!isMsrv({ path, name })) assert.ok(first > install, `${where} uses Rust before it installs it`);
  }
});

test('a workflow with Rust jobs turns incremental compilation off', () => {
  for (const path of new Set(rustJobs.map(job => job.path))) {
    assert.match(read(path), /^env:\n(  .*\n)*  CARGO_INCREMENTAL: 0$/m, path);
  }
});

test('a job that does not use Rust installs none', () => {
  for (const job of jobs.filter(job => !rustJobs.includes(job))) {
    assert.ok(job.steps.every(step => usesOf(step) !== RUST_ACTION), `${job.path}: ${job.name}`);
  }
});

test('no workflow or action names a Rust version or channel', () => {
  for (const path of [...WORKFLOWS, ...ACTIONS]) {
    const text = withoutComments(read(path));
    assert.doesNotMatch(text, /toolchain@/, path);
    assert.doesNotMatch(text, /@(stable|beta|nightly)\b/, path);
    assert.doesNotMatch(text, /(^|\s)\+(stable|beta|nightly|\d+\.\d+)/m, path);
    assert.doesNotMatch(text, /^\s*(toolchain|rust-version):/m, path);
    for (const [, line] of runLines(text)) {
      assert.doesNotMatch(line, /\b1\.\d{2,3}(\.\d+)?\b/, path);
      assert.doesNotMatch(line, /\b(rustup|cargo|rustc)\b.*\s(stable|beta|nightly)\b/, path);
      assert.doesNotMatch(line, /RUSTUP_TOOLCHAIN=["']?(stable|beta|nightly|\d)/, path);
    }
    assert.doesNotMatch(text, /^\s*RUSTUP_TOOLCHAIN:/m, path);
  }
});

test('the toolchain file names an exact version and what CI needs', () => {
  const file = read('rust-toolchain.toml');
  assert.match(file, /^channel = "\d+\.\d+\.\d+"$/m);
  assert.match(file, /^profile = "minimal"$/m);
  assert.match(file, /^components = \["rustfmt", "clippy"\]$/m);
  assert.match(file, /^targets = \["wasm32-unknown-unknown"\]$/m);
});

test('`msrv` sets the version of Cargo.toml and asserts it before the checks', () => {
  const { steps } = rustJobs.find(isMsrv);
  const find = pattern => steps.findIndex(step => commandsOf(step).some(line => pattern.test(line)));
  const set = find(/^echo "RUSTUP_TOOLCHAIN=\$version" >> "\$GITHUB_ENV"$/);
  const install = steps.findIndex(step => usesOf(step) === RUST_ACTION);
  const assertion = find(/^\[\[ "\$\(rustc -V\)" == "rustc \$RUSTUP_TOOLCHAIN"\[\.\\ \]\* \]\]$/);
  const check = find(/^cargo /);
  assert.ok(set >= 0 && commandsOf(steps[set]).some(line => /^version=.*rust-version.* Cargo\.toml\)"$/.test(line)),
    'the version is not read from Cargo.toml');
  assert.ok(set < install, 'the version is set after the installation');
  assert.ok(install < assertion && assertion < check, 'no assertion between the installation and the checks');
  // The lockfile hides a dependency whose newest version needs a newer Rust.
  const fresh = find(/^node scripts\/check-outside-project\.mjs --minimum$/);
  assert.ok(assertion < fresh, 'no check without the lockfile');

  // Only this job replaces the version of the file.
  for (const job of jobs.filter(job => !isMsrv(job))) {
    assert.ok(job.steps.every(step => !step.includes('RUSTUP_TOOLCHAIN')), `${job.path}: ${job.name}`);
  }
});

test('`cargo-deny` removes the file before its container starts', () => {
  const steps = jobs.find(job => job.name === 'cargo-deny').steps;
  const remove = steps.findIndex(step => commandsOf(step).includes('rm rust-toolchain.toml'));
  const action = steps.findIndex(step => usesOf(step)?.startsWith('EmbarkStudios/cargo-deny-action@'));
  assert.ok(remove >= 0 && remove < action);
});

test('Dependabot proposes new Rust versions, and nothing else', () => {
  const text = withoutComments(read('.github/dependabot.yml')).trim();
  assert.equal(text, [
    'version: 2',
    'updates:',
    '  - package-ecosystem: rust-toolchain',
    '    directory: /',
    '    schedule:',
    '      interval: weekly',
    '    labels:',
    '      - ci:full-matrix',
  ].join('\n'));
});

// ---- the script of the action, with a rustup and a rustc of its own ----------

const temporary = [];
after(() => temporary.forEach(directory => rmSync(directory, { recursive: true, force: true })));

// `failures` installations fail before one succeeds.
function install({ failures = 0, actual = '1.2.3', override } = {}) {
  const directory = mkdtempSync(join(tmpdir(), 'ci-rust-'));
  temporary.push(directory);
  // With the line ends of a Windows checkout.
  writeFileSync(join(directory, 'rust-toolchain.toml'), '[toolchain]\r\nchannel = "1.2.3"\r\n');
  const fake = (name, body) => {
    writeFileSync(join(directory, name), `#!/bin/sh\n${body}\n`);
    chmodSync(join(directory, name), 0o755);
  };
  fake('rustup', `echo "$*" >> calls\n[ "$(wc -l < calls)" -gt ${failures} ]`);
  fake('rustc', `echo "rustc ${actual} (abc 2000-01-01)"`);
  fake('sleep', ':');
  const env = { ...process.env, PATH: `${directory}${delimiter}${process.env.PATH}` };
  delete env.RUSTUP_TOOLCHAIN;
  if (override) env.RUSTUP_TOOLCHAIN = override;
  const script = commandsOf(read('.github/actions/rust/action.yml')).join('\n');
  const run = spawnSync('bash', ['-c', script], { cwd: directory, env, encoding: 'utf8' });
  const calls = readFileSync(join(directory, 'calls'), 'utf8').trim().split('\n');
  return { status: run.status, output: run.stdout + run.stderr, calls };
}

test('the action installs what the file says, and prints the version', () => {
  const run = install();
  assert.equal(run.status, 0, run.output);
  assert.deepEqual(run.calls, ['toolchain install --profile minimal --no-self-update']);
  assert.match(run.output, /^rustc 1\.2\.3 /m);
});

test('the action tries a failed download again, a few times', () => {
  const recovered = install({ failures: 3 });
  assert.equal(recovered.status, 0, recovered.output);
  assert.equal(recovered.calls.length, 4);
  const lost = install({ failures: 4 });
  assert.equal(lost.status, 1, lost.output);
  assert.equal(lost.calls.length, 4);
});

test('the action fails when another version is in use', () => {
  for (const actual of ['1.2.30', '1.3.0']) assert.equal(install({ actual }).status, 1, actual);
});

test('the action installs the version of RUSTUP_TOOLCHAIN when it is set', () => {
  const run = install({ override: '1.0', actual: '1.0.7' });
  assert.equal(run.status, 0, run.output);
  assert.deepEqual(run.calls, ['toolchain install 1.0 --profile minimal --no-self-update']);
  assert.equal(install({ override: '1.0' }).status, 1);
});
