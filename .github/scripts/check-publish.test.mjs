// The parts of `scripts/check-publish.mjs` that need no cargo.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { neededBy, orderFaults, publishArguments, publishEnvironment, secondsOf, stepOf } from '../../scripts/check-publish.mjs';
import { PUBLISHED } from './published-crates.mjs';

test('cargo publish is never asked without --dry-run', () => {
  for (const options of [[], ['--allow-dirty']]) assert.throws(() => publishArguments(options), /without --dry-run/);
  for (const other of ['--token', '--no-verify', '--dry-run=false', '--']) {
    assert.throws(() => publishArguments(['--dry-run', other]), /unknown argument/);
  }
  const args = publishArguments(['--dry-run']);
  assert.deepEqual(args.slice(0, 3), ['publish', '--dry-run', '--locked']);
  assert.deepEqual(args.slice(3), PUBLISHED.flatMap(name => ['-p', name]));
  assert.equal(PUBLISHED.length, 15);
});

test('cargo gets no token, plain output and a small build', () => {
  const env = publishEnvironment({
    PATH: 'p', CARGO_REGISTRY_TOKEN: 'a', CARGO_REGISTRIES_MINE_TOKEN: 'b',
    CARGO_TERM_COLOR: 'always', CARGO_PROFILE_DEV_DEBUG: 'line-tables-only',
  });
  assert.deepEqual(env, { PATH: 'p', CARGO_TERM_COLOR: 'never', CARGO_PROFILE_DEV_DEBUG: '0', CARGO_INCREMENTAL: '0' });
});

test('the lines of cargo that start a step', () => {
  assert.deepEqual(stepOf('   Packaging mikui-text v0.10.0 (/a b/crates/text)'), { phase: 'Packaging', name: 'mikui-text' });
  assert.deepEqual(stepOf('   Verifying mikui v1.0.0-rc.1 (D:\\a\\crates\\mikui)'), { phase: 'Verifying', name: 'mikui' });
  assert.deepEqual(stepOf('   Uploading mikui v0.10.0 (/a/crates/mikui)'), { phase: 'Uploading', name: 'mikui' });
  for (const line of [
    '    Packaged 63 files, 1.0MiB (280.7KiB compressed)',
    '   Compiling mikui-text v0.10.0',
    '   Compiling mikui-text v0.10.0 (/t/package/mikui-text-0.10.0)',
    'warning: aborting upload due to dry run',
  ]) {
    assert.equal(stepOf(line), undefined, line);
  }
});

// Each crate needs the one before it in the list.
const metadata = {
  packages: PUBLISHED.map((name, i) => ({
    name,
    dependencies: [
      { name: 'serde', kind: null },
      ...(i ? [{ name: PUBLISHED[i - 1], kind: i % 2 ? 'build' : null }] : []),
      { name: 'mikui', kind: 'dev' },
    ],
  })),
};
const steps = (packed, checked = packed) => [
  ...packed.map(name => ({ phase: 'Packaging', name })),
  ...checked.map(name => ({ phase: 'Verifying', name })),
];

test('a crate needs its published dependencies, without those for development', () => {
  const needed = neededBy(metadata);
  assert.deepEqual(needed.get(PUBLISHED[0]), []);
  assert.deepEqual(needed.get(PUBLISHED[2]), [PUBLISHED[1]]);
  assert.throws(() => neededBy({ packages: metadata.packages.slice(1) }), /is not in the workspace/);
});

test('the right order has no fault', () => {
  assert.deepEqual(orderFaults(steps(PUBLISHED), neededBy(metadata)), []);
  // Another order that is as right: two crates that do not need each other.
  const free = new Map([['a', []], ['b', []], ['c', ['a', 'b']]]);
  assert.deepEqual(orderFaults(steps(['b', 'a', 'c'], ['a', 'b', 'c']), free), []);
});

test('a missing crate is a fault', () => {
  const needed = neededBy(metadata);
  const last = PUBLISHED.at(-1);
  assert.deepEqual(orderFaults(steps(PUBLISHED, PUBLISHED.slice(0, -1)), needed), [`${last} was not checked`]);
  assert.deepEqual(orderFaults(steps(PUBLISHED.slice(1), PUBLISHED), needed), [`${PUBLISHED[0]} was not packed`]);
  assert.equal(orderFaults([], needed).length, 2 * PUBLISHED.length);
});

test('a crate before one that it needs is a fault', () => {
  const [first, second, ...rest] = PUBLISHED;
  const swapped = [second, first, ...rest];
  assert.deepEqual(orderFaults(steps(PUBLISHED, swapped), neededBy(metadata)),
    [`${second} was checked before ${first}, which it needs`]);
  assert.deepEqual(orderFaults(steps(swapped, PUBLISHED), neededBy(metadata)),
    [`${second} was packed before ${first}, which it needs`]);
});

test('a step lasts until the next one, or until cargo ends', () => {
  const [a, b] = PUBLISHED;
  const times = secondsOf([
    { phase: 'Packaging', name: a, at: 1000 },
    { phase: 'Packaging', name: b, at: 1500 },
    { phase: 'Verifying', name: a, at: 2000 },
    { phase: 'Verifying', name: b, at: 5000 },
    { phase: 'Uploading', name: a, at: 9000 },
  ], 60_000);
  assert.deepEqual(times.get(a), { Packaging: 0.5, Verifying: 3 });
  assert.deepEqual(times.get(b), { Packaging: 0.5, Verifying: 4 });
  assert.deepEqual(secondsOf([{ phase: 'Verifying', name: a, at: 0 }], 2000).get(a), { Packaging: 0, Verifying: 2 });
});
