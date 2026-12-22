import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import {
  accessSync, constants, copyFileSync, cpSync, lstatSync, mkdtempSync, mkdirSync,
  readFileSync, rmSync, symlinkSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { test } from 'node:test';

const parity = 'examples/shadcn-parity';
const tailwind = 'examples/web-showcase';
const checkbox = `${parity}/reference`;
const viewer = `${parity}/viewer-reference`;
const projects = [tailwind, checkbox, viewer];
const esbuildBinary = '@esbuild/fixture-platform/bin/esbuild';
const tailwindBinding = '@tailwindcss/oxide/fixture.node';
const reachedWasm = 87;

const fakeNpm = `#!/usr/bin/env node
const { appendFileSync, cpSync, existsSync, rmSync } = require('node:fs');
const { basename, join } = require('node:path');

const [command, ...args] = process.argv.slice(2);
const project = args[args.indexOf('--prefix') + 1];
const modules = join(project, 'node_modules');
if (command === 'ci') {
  const name = basename(project);
  appendFileSync(process.env.PARITY_INSTALLS, JSON.stringify({name, args}) + '\\n');
  rmSync(modules, {recursive: true, force: true});
  cpSync(join(process.env.PARITY_PACKAGES, name), modules, {recursive: true, verbatimSymlinks: true});
} else if (command === 'ls') {
  // npm can see the installed package tree while the platform binary is missing.
  process.exitCode = existsSync(modules) ? 0 : 1;
} else if (command !== 'run' || args[0] !== 'build') {
  throw Error('Unexpected mocked npm invocation: ' + process.argv.slice(2).join(' '));
}
`;

const fakeTailwind = `#!/usr/bin/env node
import { existsSync } from 'node:fs';

const args = process.argv.slice(2);
if (args.includes('--help') || args.includes('--version')) {
  console.log('Tailwind fixture');
} else {
  if (!existsSync(new URL('../../oxide/fixture.node', import.meta.url))) {
    throw Error('Missing fixture Tailwind native binding');
  }
  console.log('.flex { display: flex; }');
}
`;

function write(path, contents, mode) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, contents, { mode });
}

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'mikui parity dependencies '));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const bin = join(root, 'bin');
  const packages = join(root, 'packages');
  const log = join(root, 'installs.jsonl');
  write(join(bin, 'npm.cjs'), fakeNpm, 0o755);
  symlinkSync('npm.cjs', join(bin, 'npm'));
  write(join(bin, 'wasm-pack'), `#!/bin/sh\nexit ${reachedWasm}\n`, 0o755);

  for (const project of projects) {
    const name = basename(project);
    const manifest = { name, version: '1.0.0', devDependencies: { 'fixture-dependency': '^1.0.0' } };
    write(join(root, project, 'package.json'), JSON.stringify(manifest));
    write(join(root, project, 'package-lock.json'), JSON.stringify({
      name, lockfileVersion: 3,
      packages: { '': manifest, 'node_modules/fixture-dependency': { version: '1.0.0', dev: true } },
    }));

    const installed = join(packages, name);
    if (project !== tailwind) {
      write(join(installed, esbuildBinary), '#!/bin/sh\nprintf "1.0.0\\n"\n', 0o755);
      write(join(installed, '.bin/esbuild'),
        `#!/bin/sh\nexec "$(dirname "$0")/../${esbuildBinary}" "$@"\n`, 0o755);
    }
    if (project !== checkbox) {
      write(join(installed, '@tailwindcss/cli/dist/index.mjs'), fakeTailwind, 0o755);
      write(join(installed, tailwindBinding), 'fixture native binding');
      mkdirSync(join(installed, '.bin'), { recursive: true });
      symlinkSync('../@tailwindcss/cli/dist/index.mjs', join(installed, '.bin/tailwindcss'));
    }
  }
  copyFileSync(new URL('./build.sh', import.meta.url), join(root, parity, 'build.sh'));

  function run(override) {
    writeFileSync(log, '');
    const env = {
      ...process.env,
      PATH: [bin, dirname(process.execPath), process.env.PATH].join(':'),
      PARITY_INSTALLS: log,
      PARITY_PACKAGES: packages,
    };
    delete env.TAILWIND_NODE_MODULES;
    if (override) env.TAILWIND_NODE_MODULES = override;
    const result = spawnSync('bash', [join(parity, 'build.sh')], {
      cwd: root, env, encoding: 'utf8', timeout: 15_000,
    });
    assert.ifError(result.error);
    const installs = readFileSync(log, 'utf8').trim().split('\n').filter(Boolean).map(line => JSON.parse(line));
    return { status: result.status, installs, output: result.stdout + result.stderr };
  }

  return { root, run, modules: project => join(root, project, 'node_modules') };
}

function expectInstalls(result, expected) {
  assert.equal(result.status, reachedWasm, result.output);
  assert.deepEqual(result.installs.map(install => install.name).sort(), expected.map(path => basename(path)).sort());
  for (const { args } of result.installs) {
    for (const flag of ['--include=dev', '--include=optional', '--bin-links']) {
      assert.ok(args.includes(flag), `Missing ${flag} in npm ci ${args.join(' ')}`);
    }
  }
}

function expectSafeFailure(result, expectedInstalls = []) {
  assert.ok(result.status > 0 && result.status !== reachedWasm, result.output);
  assert.deepEqual(result.installs.map(install => install.name), expectedInstalls);
}

test('installs each missing locked dependency tree and reuses a complete install', t => {
  const build = fixture(t);
  expectInstalls(build.run(), projects);
  expectInstalls(build.run(), []);
});

test('adopts an existing npm install only when the installed package versions match', t => {
  const build = fixture(t);
  for (const project of projects) {
    const modules = build.modules(project);
    cpSync(join(build.root, 'packages', basename(project)), modules, { recursive: true, verbatimSymlinks: true });
    const version = project === checkbox ? '1.0.1' : '1.0.0';
    write(join(modules, '.package-lock.json'), JSON.stringify({
      packages: { 'node_modules/fixture-dependency': { version, dev: true } },
    }));
  }
  expectInstalls(build.run(), [checkbox]);
});

test('reinstalls only the project whose lockfile changes', t => {
  const build = fixture(t);
  expectInstalls(build.run(), projects);
  const lockPath = join(build.root, viewer, 'package-lock.json');
  const lock = JSON.parse(readFileSync(lockPath, 'utf8'));
  lock.packages['node_modules/fixture-dependency'].version = '1.0.1';
  writeFileSync(lockPath, JSON.stringify(lock));
  expectInstalls(build.run(), [viewer]);
  expectInstalls(build.run(), []);
});

test('detects an external install even when the project lockfile is restored', t => {
  const build = fixture(t);
  expectInstalls(build.run(), projects);
  write(join(build.modules(viewer), '.package-lock.json'), JSON.stringify({
    packages: { 'node_modules/fixture-dependency': { version: '1.0.1', dev: true } },
  }));
  expectInstalls(build.run(), [viewer]);
  expectInstalls(build.run(), []);
});

for (const [tool, project, nativeFile] of [
  ['esbuild', checkbox, esbuildBinary],
  ['tailwindcss', tailwind, tailwindBinding],
]) {
  test(`repairs ${tool} when its launcher exists but its native dependency is missing`, t => {
    const build = fixture(t);
    expectInstalls(build.run(), projects);
    rmSync(join(build.modules(project), nativeFile));
    accessSync(join(build.modules(project), '.bin', tool), constants.X_OK);
    expectInstalls(build.run(), [project]);
  });
}

test('stops before build when npm ci leaves a native dependency broken', t => {
  const build = fixture(t);
  const binding = join(build.root, 'packages', basename(tailwind), tailwindBinding);
  const original = readFileSync(binding);
  rmSync(binding);
  expectSafeFailure(build.run(), [basename(tailwind)]);
  writeFileSync(binding, original);
  expectInstalls(build.run(), projects);
  expectInstalls(build.run(), []);
});

test('leaves an incomplete shared dependency symlink untouched', t => {
  const build = fixture(t);
  expectInstalls(build.run(), projects);
  const shared = join(build.root, 'shared modules');
  const modules = build.modules(tailwind);
  write(join(shared, 'sentinel'), 'shared');
  rmSync(modules, { recursive: true });
  symlinkSync(shared, modules);
  expectSafeFailure(build.run());
  assert.ok(lstatSync(modules).isSymbolicLink());
  assert.equal(readFileSync(join(shared, 'sentinel'), 'utf8'), 'shared');
});

test('refuses to repair an explicit Tailwind override that cannot compile', t => {
  const build = fixture(t);
  expectInstalls(build.run(), projects);
  const override = build.modules(tailwind);
  rmSync(join(override, tailwindBinding));
  expectSafeFailure(build.run(override));
  accessSync(join(override, '.bin/tailwindcss'), constants.X_OK);
});
