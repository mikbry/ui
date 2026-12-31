// The parts of `scripts/check-outside-project.mjs` that need no cargo.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { compareFeatures, featuresOf, firstRustBlock, manifests } from '../../scripts/check-outside-project.mjs';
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
