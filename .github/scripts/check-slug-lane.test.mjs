// The rules of `check-slug-lane.mjs` on made-up trees. No cargo.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { check, declaredFeatures, parseArguments, readTree, treeArguments, verdict } from './check-slug-lane.mjs';

const line = (features, name = 'mikui-graphics', again = '') =>
  `${name} v1.2.0 (/work/crates/graphics)|${features}${again}`;
const tree = (...lines) => ['app v1.2.0 (/work/examples/app)|', ...lines, 'serde v1.0.0|default,std', ''].join('\n');
const ON = tree(line('default,slug,winit'));
const OFF = tree(line('winit'));

const metadata = (features = { default: ['slug'], slug: [], winit: [] }, name = 'mikui-graphics') =>
  JSON.stringify({ packages: [{ name: 'app', features: {} }, { name, features }] });
const ran = stdout => ({ status: 0, stdout, stderr: '' });
const failed = { status: 101, stdout: '', stderr: 'error: first\n\nCaused by:\n  last words\n' };

/** A stand-in for cargo, with what each of its two commands gives. */
const cargo = ({ treeRun = ran(ON), metadataRun = ran(metadata()) } = {}) =>
  args => (args[0] === 'tree' ? treeRun : metadataRun);
const args = (expect, ...more) => ['--package', 'app', ...more, '--expect', expect];
const codes = options => ['on', 'off'].map(expect => check(args(expect), cargo(options)).code);

test('the lane on', () => {
  assert.deepEqual(codes({ treeRun: ran(ON) }), [0, 1]);
});

test('the lane off', () => {
  assert.deepEqual(codes({ treeRun: ran(OFF) }), [1, 0]);
});

test('the message says what was found', () => {
  assert.equal(check(args('off', '--features', 'x', '--no-default-features'), cargo({ treeRun: ran(OFF) })).message,
    'the feature `slug` of mikui-graphics is off for app --features x --no-default-features');
  assert.equal(check(args('off'), cargo()).message,
    '::error::the feature `slug` of mikui-graphics is on for app, and must be off');
});

test('a line that cargo has shown before ends in (*)', () => {
  assert.deepEqual(readTree(tree(line('winit,slug', 'mikui-graphics', ' (*)'))), [['winit', 'slug']]);
  assert.deepEqual(codes({ treeRun: ran(tree(line('slug', 'mikui-graphics', ' (*)'))) }), [0, 1]);
});

test('two equal lines', () => {
  const twice = tree(line('slug,winit'), line('slug,winit', 'mikui-graphics', ' (*)'));
  assert.equal(readTree(twice).length, 2);
  assert.deepEqual(codes({ treeRun: ran(twice) }), [0, 1]);
});

test('a name that only begins like the feature', () => {
  assert.deepEqual(codes({ treeRun: ran(tree(line('slug-something,no-slug,winit'))) }), [1, 0]);
});

test('a crate that only begins like the crate', () => {
  const near = line('slug', 'mikui-graphics-x');
  assert.deepEqual(readTree(tree(near)), []);
  assert.deepEqual(codes({ treeRun: ran(tree(near, line('winit'))) }), [1, 0]);
});

test('an empty feature list', () => {
  for (const empty of [line(''), line('', 'mikui-graphics', ' (*)')]) {
    assert.deepEqual(readTree(tree(empty)), [[]]);
    assert.deepEqual(codes({ treeRun: ran(tree(empty)) }), [1, 0]);
  }
});

test('the command of cargo tree', () => {
  assert.deepEqual(treeArguments(parseArguments(args('on'))),
    ['tree', '-p', 'app', '--locked', '--color', 'never', '--prefix', 'none', '-f', '{p}|{f}']);
  assert.deepEqual(treeArguments(parseArguments(args('on', '--features', 'a,b', '--no-default-features'))).slice(0, 6),
    ['tree', '-p', 'app', '--features', 'a,b', '--no-default-features']);
});

test('the declared features are those of the crate', () => {
  assert.deepEqual(declaredFeatures(metadata()), ['default', 'slug', 'winit']);
  assert.equal(verdict(parseArguments(args('off')), ['winit'], OFF).code, 2);
});

// Each of these must stay 2, above all with `--expect off`.
const CANNOT_TELL = {
  'no line of the crate': [{ treeRun: ran(tree()) }, /has no line of mikui-graphics/],
  'an empty tree': [{ treeRun: ran('') }, /has no line/],
  'only a crate with a longer name': [{ treeRun: ran(tree(line('winit', 'mikui-graphics-x'))) }, /has no line/],
  'two lines that disagree': [{ treeRun: ran(tree(line('winit'), line('slug,winit'))) }, /disagree/],
  'an undeclared feature, tree off': [{ treeRun: ran(OFF), metadataRun: ran(metadata({ winit: [] })) }, /declares no feature/],
  'an undeclared feature, tree on': [{ metadataRun: ran(metadata({ 'slug-x': [] })) }, /declares no feature/],
  'cargo tree fails': [{ treeRun: failed }, /cargo tree failed: error: first \/ Caused by: \/ last words/],
  'cargo tree fails after a tree': [{ treeRun: { ...failed, stdout: OFF } }, /cargo tree failed/],
  'cargo cannot start': [{ treeRun: { status: null, error: new Error('spawnSync cargo ENOENT') } }, /ENOENT/],
  'cargo is stopped': [{ treeRun: { status: null, signal: 'SIGKILL', stdout: OFF, stderr: '' } }, /stopped by SIGKILL/],
  'cargo metadata fails': [{ treeRun: ran(OFF), metadataRun: failed }, /cargo metadata failed/],
};

for (const [name, [options, why]] of Object.entries(CANNOT_TELL)) {
  test(`cannot tell: ${name}`, () => {
    for (const expect of ['on', 'off']) {
      const { code, message } = check(args(expect), cargo(options));
      assert.equal(code, 2, message);
      assert.match(message, /^::error::/);
      assert.match(message, why);
    }
  });
}

const FAULTS = {
  'nothing': [],
  'no package': ['--expect', 'off'],
  'no expectation': ['--package', 'app'],
  'an expectation that is not on or off': ['--package', 'app', '--expect', 'no'],
  'an unknown argument': args('off', '--target', 'x'),
  'a bare word': args('off', 'app'),
  'the form with =': ['--package=app', '--expect', 'off'],
  'a package twice': args('off', '--package', 'app'),
  'features twice': args('off', '--features', 'a', '--features', 'b'),
  'an expectation twice': args('off', '--expect', 'off'),
  '--no-default-features twice': args('off', '--no-default-features', '--no-default-features'),
  'a package with no value': ['--expect', 'off', '--package'],
  'features with no value': ['--package', 'app', '--features', '--expect', 'off'],
  'an empty value': args('off', '--features', ''),
  'an expectation with no value': ['--package', 'app', '--expect'],
};

for (const [name, argv] of Object.entries(FAULTS)) {
  test(`cannot tell: ${name}`, () => {
    const { code, message } = check(argv, () => assert.fail('cargo must not run'));
    assert.equal(code, 2, message);
    assert.match(message, /^::error::cannot tell: /);
  });
}
