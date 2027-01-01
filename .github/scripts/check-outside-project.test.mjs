// The parts of `scripts/check-outside-project.mjs` that need no cargo.
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { channelOf, compareFeatures, featuresOf, firstRustBlock, isVersion, manifests, minimumEnvironment } from '../../scripts/check-outside-project.mjs';
import { PUBLISHED } from './published-crates.mjs';

test('the first Rust block is taken as it is, with LF line ends', () => {
  const text = '```bash\nls\n```\n\n```rust\nfn main() {\n\n    run()\n}\n```\n\n```rust\nsecond\n```\n';
  const code = 'fn main() {\n\n    run()\n}\n';
  assert.equal(firstRustBlock(text), code);
  assert.equal(firstRustBlock(text.replaceAll('\n', '\r\n')), code);
  assert.throws(() => firstRustBlock('```toml\n```\n'), /no ```rust block/);
});

test('the README of the repository has such a block', () => {
  assert.match(firstRustBlock(readFileSync(new URL('../../README.md', import.meta.url), 'utf8')), /fn main\(\)/);
});

test('the manifests patch every crate and ask for no feature', () => {
  const texts = manifests('1.2.0', PUBLISHED.map(name => ({ name, path: `../crates/${name}-1.2.0` })));
  for (const name of PUBLISHED) {
    assert.ok(texts.workspace.includes(`\n${name} = { path = "../crates/${name}-1.2.0" }\n`), name);
  }
  assert.match(texts.workspace, /\[profile\.dev\]\ndebug = 0\nincremental = false\n/);
  assert.match(texts.plain, /\[dependencies\]\nmikui = "1\.2\.0"\n$/);
  assert.match(texts.starts, /\nmikui = "1\.2\.0"\n/);
  for (const name of ['mikui-graphics', 'mikui-core', 'mikui-runtime', 'mikui-native']) {
    assert.ok(texts.starts.includes(`\n${name} = { version = "1.2.0", default-features = false }\n`), name);
  }
  assert.match(texts.starts, /\[target\.'cfg\(target_os = "macos"\)'\.dependencies\]\nmikui-native /);
});

test('the package of each example needs only mikui, with its default features', () => {
  const { examples, workspace, plain } = manifests('1.2.0', [], ['hello', 'live_table']);
  assert.match(workspace, /^members = \["plain", "starts", "example-hello", "example-live_table"\]$/m);
  assert.deepEqual(Object.keys(examples), ['hello', 'live_table']);
  for (const [name, text] of Object.entries(examples)) {
    assert.equal(text, `[package]\nname = "example-${name}"\nversion = "0.0.0"\nedition = "2021"\npublish = false\n\n[dependencies]\nmikui = "1.2.0"\n`);
  }
  assert.match(plain, /^name = "plain"$/m);
});

test('the build with the minimum version gets no help from cargo', () => {
  const env = { PATH: 'p', RUSTUP_TOOLCHAIN: '9.9', CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS: 'fallback' };
  assert.deepEqual(minimumEnvironment(env, '1.2'), {
    PATH: 'p', CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS: 'allow', RUSTUP_TOOLCHAIN: '1.2',
  });
  // Resolver 3 would choose older dependencies.
  const { workspace, plain } = manifests('1.2.0', []);
  assert.match(workspace, /^resolver = "2"$/m);
  assert.doesNotMatch(workspace + plain, /rust-version/);
});

test('the outside project takes the Rust version of the repository', () => {
  const text = readFileSync(new URL('../../rust-toolchain.toml', import.meta.url), 'utf8');
  assert.match(channelOf(text), /^\d+\.\d+\.\d+$/);
  assert.equal(channelOf('[toolchain]\r\nchannel = "1.2.3"\r\n'), '1.2.3');
  assert.throws(() => channelOf('[toolchain]\n'), /names no channel/);
});

test('the version of rustc is compared as a whole', () => {
  const printed = 'rustc 1.2.3 (abc 2000-01-01)';
  for (const minimum of ['1.2', '1.2.3']) assert.equal(isVersion(printed, minimum), true, minimum);
  for (const minimum of ['1.20', '1.2.4', '1.3']) assert.equal(isVersion(printed, minimum), false, minimum);
  assert.equal(isVersion('rustc 1.20.0 (abc 2000-01-01)', '1.2'), false);
});

// ordered-float 5.5 needs a newer Rust than our minimum, and wgpu-hal takes it.
test('each published crate that always needs wgpu holds ordered-float back', () => {
  const crates = new URL('../../crates/', import.meta.url);
  const found = readdirSync(crates).filter(folder => {
    const path = new URL(`${folder}/Cargo.toml`, crates);
    const text = existsSync(path) ? readFileSync(path, 'utf8').replaceAll('\r\n', '\n') : '';
    const dependencies = /^\[dependencies\]\n((?:(?!\[).*\n)*)/m.exec(text)?.[1] ?? '';
    if (!PUBLISHED.includes(/^name = "(.+)"$/m.exec(text)?.[1]) || !/^wgpu = (?!.*optional)/m.test(dependencies)) return false;
    assert.match(text, /^\[target\.'cfg\(any\(\)\)'\.dependencies\]\nordered-float = \{ version = ">=5\.3, <5\.5"/m, folder);
    return true;
  });
  assert.deepEqual(found.sort(), ['graphics', 'vector2d-wgpu']);
});

const tree = (...features) => [
  'mikui-graphics v1.2.0 (/x/mikui-graphics-1.2.0)',
  ...features.map(feature => `├── mikui-graphics feature "${feature}"\n│   └── mikui v1.2.0`),
  '└── mikui-graphics-more feature "other"',
].join('\n');

test('the features of a crate are read from the tree', () => {
  assert.deepEqual(featuresOf(tree('winit', 'slug', 'winit'), 'mikui-graphics'), ['slug', 'winit']);
  assert.throws(() => featuresOf('warning: nothing to print', 'mikui-graphics'), /not in the build/);
});

test('one more feature in starts is a fault', () => {
  assert.equal(compareFeatures('mikui-graphics', tree('slug', 'winit'), tree('winit', 'slug')), undefined);
  assert.match(compareFeatures('mikui-graphics', tree('slug'), tree('slug', 'default')), /\[slug\] in plain and \[default, slug\] in starts/);
});
