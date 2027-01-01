// The rules of `packages.mjs` on made-up members, manifests and packages.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { gzipSync } from 'node:zlib';
import { checkContents, checkManifest, checkMembers, filesOf, linksOf, EXTRA_FILES, LICENCE, MAX_PACKED, REPOSITORY, table } from './packages.mjs';
import { PUBLISHED } from './published-crates.mjs';

const dependency = (name, req = '^1.2.0', kind = null, target = null) => ({ name, req, kind, target });
const member = (name, dependencies = [], { publish = null, folder = `crates/${name}`, version = '1.2.0' } = {}) =>
  ({ name, dependencies, publish, folder, version });

/** `base` and `top`, which needs it, with `more` members. */
const members = ({ base = {}, top = [dependency('base'), dependency('base', '*', 'dev')], more = [] } = {}) =>
  [member('base', [], base), member('top', top), ...more];
const faultsOf = (options, list = ['base', 'top']) => checkMembers(members(options), '1.2.0', list);
const one = (faults, pattern) => {
  assert.equal(faults.length, 1, faults.join('\n'));
  assert.match(faults[0], pattern);
};

test('members that are right', () => {
  assert.deepEqual(faultsOf(), []);
});

test('the publishable members are those of the list', () => {
  one(faultsOf({ more: [member('other')] }), /^other: can be published and is not in the list/);
  one(faultsOf({ base: { publish: [] } }), /^base: in the list to publish, and not a member/);
  assert.deepEqual(faultsOf({ more: [member('other', [], { publish: [] })] }), []);
  // A list of registries is not `publish = false`.
  for (const publish of [['crates-io'], ['elsewhere']]) {
    one(faultsOf({ more: [member('other', [], { publish })] }), /^other: can be published and is not in the list/);
  }
  assert.deepEqual(faultsOf({ base: { publish: ['crates-io'] } }), []);
});

test('a published crate has the version of the workspace', () => {
  one(faultsOf({ base: { version: '1.1.0' } }), /^base: has version 1\.1\.0/);
});

test('a dependency on a member has the version of the workspace', () => {
  for (const req of ['*', '^1.1.0', '=1.2.0']) {
    one(faultsOf({ top: [dependency('base', req)] }), /^top: dependency on base has the requirement/);
  }
  one(faultsOf({ top: [dependency('base', '*', 'build')] }), /requirement "\*"/);
  one(faultsOf({ top: [dependency('base', '*', null, 'cfg(unix)')] }), /on base for cfg\(unix\) has the requirement/);
  // Not a member.
  assert.deepEqual(faultsOf({ top: [dependency('serde', '^1')] }), []);
});

test('the rule holds below `crates/`, not for the examples', () => {
  const tool = folder => ({ more: [member('tool', [dependency('base', '*')], { publish: [], folder })] });
  one(faultsOf(tool('crates/tool')), /^tool: dependency on base/);
  assert.deepEqual(faultsOf(tool('examples/tool')), []);
});

test('only the bindings for Python need no version of the common example', () => {
  const list = name => checkMembers([
    member('showcase-common', [], { publish: [], folder: 'examples/showcase-common' }),
    member(name, [dependency('showcase-common', '*')], { publish: [] }),
  ], '1.2.0', []);
  assert.deepEqual(list('mikui-py'), []);
  one(list('mikui-c'), /^mikui-c: dependency on showcase-common/);
});

test('a development dependency of a published crate has no version', () => {
  one(faultsOf({ top: [dependency('base', '^1.2.0', 'dev')] }), /^top: development dependency on base has the version/);
});

test('each crate of the list comes after those that it needs', () => {
  one(faultsOf({}, ['top', 'base']), /^top: dependency on base: base comes after it/);
  // A development dependency sets no order.
  assert.deepEqual(faultsOf({ top: [dependency('base', '*', 'dev')] }, ['top', 'base']), []);
});

test('a published crate needs only crates of the list', () => {
  const tool = member('tool', [], { publish: [] });
  one(faultsOf({ top: [dependency('tool')], more: [tool] }), /^top: dependency on tool: tool is not in the list/);
});

test('the list has 15 crates, each once', () => {
  assert.equal(new Set(PUBLISHED).size, 15);
  assert.equal(PUBLISHED.length, 15);
});

const manifest = changes => checkManifest({
  name: 'one', description: 'A crate.', repository: REPOSITORY, readme: true, keywords: ['gui'], categories: ['gui'],
  rust_version: '1.80', rustVersion: '1.80', license: LICENCE, licences: { 'LICENSE-MIT': { regular: true, equal: true }, 'LICENSE-APACHE': { regular: true, equal: true } },
  ...changes,
});

test('a manifest that is right', () => {
  assert.deepEqual(manifest({}), []);
  assert.deepEqual(manifest({ keywords: ['a', 'b2', 'c_d', 'e+f', `g-${'h'.repeat(18)}`] }), []);
});

test('each thing that a manifest lacks', () => {
  one(manifest({ description: null }), /no description/);
  one(manifest({ repository: 'https://example.invalid' }), /the repository is/);
  one(manifest({ readme: false }), /no README/);
  one(manifest({ keywords: [] }), /0 keywords/);
  one(manifest({ keywords: ['a', 'b', 'c', 'd', 'e', 'f'] }), /6 keywords/);
  for (const keyword of ['1a', '-a', 'a b', 'é', 'a'.repeat(21)]) one(manifest({ keywords: [keyword] }), /is not valid/);
  one(manifest({ categories: [] }), /no category/);
  one(manifest({ license: 'MIT' }), /the licence is MIT/);
  one(manifest({ rust_version: null }), /minimum Rust version is not set, not 1\.80/);
  one(manifest({ rust_version: '1.79' }), /minimum Rust version is 1\.79/);
});

test('a README of another folder has no relative link', () => {
  assert.deepEqual(manifest({ links: ['/docs/a.md', '#part', 'https://example.invalid/a', 'mailto:a@example.invalid'] }), []);
  for (const link of ['docs/a.md', './a.md', '../a.md']) one(manifest({ links: [link] }), /has the relative link/);
});

test('the links of a README are read, not its code', () => {
  const text = '[a](docs/a.md) [`b`](/b.md#x) ![c](c.png)\n<img src="d.png">\n[e]: e.md\n`[f](f.md)`\n```md\n[g](g.md)\n```\n[h](h.md)';
  assert.deepEqual(linksOf(text), ['docs/a.md', '/b.md#x', 'c.png', 'd.png', 'e.md', 'h.md']);
});

test('each licence file is a regular file equal to the root\'s', () => {
  const licences = apache => ({ 'LICENSE-MIT': { regular: true, equal: true }, 'LICENSE-APACHE': apache });
  one(manifest({ licences: licences({ regular: false, equal: false }) }), /LICENSE-APACHE is missing or not a regular file/);
  one(manifest({ licences: licences({ regular: true, equal: false }) }), /LICENSE-APACHE differs/);
});

test('a notice of other work is a regular file equal to its source', () => {
  const notices = file => ({ 'LICENSE-shadcn-ui.txt': file });
  assert.deepEqual(manifest({ notices: notices({ regular: true, equal: true }) }), []);
  one(manifest({ notices: notices({ regular: false, equal: false }) }), /LICENSE-shadcn-ui\.txt is missing or not a regular file/);
  one(manifest({ notices: notices({ regular: true, equal: false }) }), /LICENSE-shadcn-ui\.txt differs from examples\/shadcn-parity/);
});

test('the crates with values of shadcn/ui pack its licence', () => {
  for (const name of ['mikui-web', 'mikui-style', 'mikui-core', 'mikui-graphics']) {
    const others = EXTRA_FILES[name].map(([entry]) => entry).filter(entry => typeof entry === 'string');
    assert.deepEqual(checkContents(name, [...BASE, ...others], 100), []);
    one(checkContents(name, [...BASE, ...others.filter(entry => entry !== 'LICENSE-shadcn-ui.txt')], 100), /has no LICENSE-shadcn-ui\.txt/);
  }
});

const BASE = ['Cargo.toml', 'Cargo.toml.orig', 'Cargo.lock', '.cargo_vcs_info.json', 'README.md', 'LICENSE-MIT', 'LICENSE-APACHE', 'src/lib.rs'];
const EXTRA = { one: [['build.rs', 'x'], [/^assets\/[^/]+\.ttf$/, 'x'], ['tests/data/LICENCE.txt', 'x'], ['logo.png', 'x']] };
const packed = (more, bytes = 100) => checkContents('one', [...BASE, ...more], bytes, EXTRA);

test('a package that is right', () => {
  assert.deepEqual(packed(['build.rs', 'assets/a.ttf', 'tests/data/LICENCE.txt', 'src/area/tests/case.rs']), []);
});

test('a file that is not expected', () => {
  one(packed(['notes.txt']), /packs notes\.txt, which is not expected/);
  one(packed(['assets/a.otf']), /not expected/);
  // The table is of one crate.
  one(checkContents('two', [...BASE, 'build.rs'], 100, EXTRA), /^two: packs build\.rs/);
});

test('no picture and no report, whatever the table says', () => {
  for (const extension of ['png', 'jpg', 'JPEG', 'gif', 'webp', 'avif', 'bmp', 'ico', 'pdf']) {
    one(packed([`src/a.${extension}`]), /packs the picture/);
  }
  one(packed(['logo.png']), /packs the picture logo\.png/);
  one(packed(['src/reports/run.txt']), /packs the report/);
});

test('a text in `src/` only with a reason', () => {
  for (const path of ['src/area/probe-results.txt', 'src/area/probe-validation.md']) {
    one(packed([path]), /packs the text src\/area\/probe/);
    assert.deepEqual(checkContents('one', [...BASE, path], 100, { one: [[path, 'x']] }), []);
  }
});

test('nothing from the folders of tests, examples, tools and documents', () => {
  for (const folder of ['tests', 'examples', 'tools', 'docs']) one(packed([`${folder}/a.rs`]), new RegExp(`from ${folder}/`));
});

test('the listed examples do not count as from `examples/`, and every other file there does', () => {
  const listed = ['examples/examples.toml', 'examples/a.rs'];
  assert.deepEqual(checkContents('one', [...BASE, ...listed], 100, EXTRA, listed), []);
  one(checkContents('one', [...BASE, ...listed, 'examples/b.rs'], 100, EXTRA, listed), /packs examples\/b\.rs, from examples\//);
  one(checkContents('one', [...BASE, 'examples/a.png'], 100, EXTRA, ['examples/a.png']), /packs the picture/);
});

test('the README and both licences are in the package', () => {
  for (const file of ['README.md', 'LICENSE-MIT', 'LICENSE-APACHE']) {
    one(checkContents('one', BASE.filter(path => path !== file), 100, EXTRA), new RegExp(`has no ${file}`));
  }
});

test('the package is under 10 MiB', () => {
  assert.deepEqual(packed([], MAX_PACKED - 1), []);
  one(packed([], MAX_PACKED), /must be under 10\.00 MiB/);
});

// One entry of a tar: its header of 512 bytes, then its data in blocks of 512.
function entry(name, content, { type = '0', prefix = '' } = {}) {
  const header = Buffer.alloc(512);
  header.write(name, 0, 100);
  header.write(content.length.toString(8).padStart(11, '0'), 124);
  header.write(type, 156);
  header.write('ustar\0', 257);
  header.write(prefix, 345);
  const data = Buffer.alloc(Math.ceil(content.length / 512) * 512);
  data.write(content);
  return Buffer.concat([header, data]);
}

test('the files of a package are read', () => {
  const long = `one-1.2.0/src/${'a'.repeat(120)}.rs`;
  const crate = gzipSync(Buffer.concat([
    entry('one-1.2.0/Cargo.toml', 'x'.repeat(600)),
    entry('lib.rs', 'abc', { prefix: 'one-1.2.0/src' }),
    entry('././@LongLink', `${long}\0`, { type: 'L' }),
    entry(long.slice(0, 100), 'ab'),
    entry('after.rs', ''),
    Buffer.alloc(1024),
  ]));
  assert.deepEqual(filesOf(crate), [
    { path: 'Cargo.toml', size: 600 },
    { path: 'src/lib.rs', size: 3 },
    { path: long.slice('one-1.2.0/'.length), size: 2 },
    { path: 'after.rs', size: 0 },
  ]);
});

test('the table', () => {
  assert.match(table([{ name: 'one', files: 3, unpacked: 2048, packed: 3 * 1024 * 1024 }]), /\| one \| 3 \| 2\.0 KiB \| 3\.00 MiB \|$/);
});
