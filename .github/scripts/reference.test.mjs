import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { posix } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { generate } from '../../examples/shadcn-parity/measured/generate.mjs';
import { covers } from './changes.mjs';
import { ALL, decideReference, NONE, TOOL, wants } from './reference.mjs';

const script = fileURLToPath(new URL('./reference.mjs', import.meta.url));
const root = fileURLToPath(new URL('../../', import.meta.url));
const read = path => readFileSync(root + path, 'utf8');
const tracked = execFileSync('git', ['ls-files', '-z'], { cwd: root, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 })
  .split('\0').filter(Boolean);
const trackedSet = new Set(tracked);

const parity = 'examples/shadcn-parity/';
const measured = `${parity}measured/`;
const nova = `${measured}shadcn-nova/`;
const decided = (paths, options) => decideReference(paths, options).reference;
const of = path => decided([path]);
const runsTool = value => value === 'all' || value.startsWith('|tool|');
const badge = '|tool|shadcn-nova/badge|';

test('a doubt is `all`', () => {
  for (const paths of [undefined, []]) assert.equal(decided(paths), 'all');
  for (const path of [
    'unknown.mjs', 'shadcn-nova/unknown.json', 'shadcn-nova/unknown.md.txt', 'shadcn-nova/deeper/badge.spec.json',
    'new-system/badge.spec.json', 'fixture/page.html', 'fixture/other.json', 'badge.spec.json', 'verify-new.mjs',
    'shadcn-nova/badge.spec.json\n', 'shadcn-nova/badge.json.orig',
  ]) {
    assert.equal(of(measured + path), 'all', JSON.stringify(path));
  }
});

// The names come from pull requests and reach $GITHUB_OUTPUT and a step.
test('a name that is not plain is `all`, also beside a plain one', () => {
  const exists = () => true;
  for (const name of ['a\nreference=none', 'a\n', 'a b', 'a|b', '$(x)', 'A', 'a.b', 'a_b', '']) {
    for (const path of [`${nova}${name}.spec.json`, `${nova}${name}.json`, `${measured}${name}/badge.spec.json`]) {
      const result = decideReference([`${nova}badge.json`, path], { exists });
      assert.equal(result.reference, 'all', JSON.stringify(path));
      assert.doesNotMatch(result.why, /\n/);
    }
  }
});

test('the system must be in the checkout', () => {
  assert.equal(decided([`${nova}badge.spec.json`], { exists: () => false }), 'all');
  assert.equal(decided([`${nova}badge.spec.json`], { cwd: `${root}.github` }), 'all');
});

// [changed files, value]
const CASES = [
  [['crates/core/src/lib.rs'], 'none'],
  [['docs/a.json', `${parity}shadcn-source.css`, `${parity}src/lib.rs`, `${parity}Cargo.toml`, 'Cargo.lock'], 'none'],
  [[`${measured}card-cells.test.mjs`], 'none'],
  [[`${measured}measure.mjs`], 'all'],
  [[`${nova}system.json`], 'all'],
  [[`${parity}viewer-reference/reference.tsx`], 'all'],
  [[`${parity}viewer-reference/examples/new file.tsx`], 'all'],
  [[`${parity}viewer-badge-rows.json`], 'all'],
  [[`${parity}viewer-pane.mjs`], 'all'],
  [[`${parity}tokens.css`], 'all'],
  [[`${parity}fonts/lato/new.ttf`], 'all'],
  [[`${parity}images/item/new.png`], 'all'],
  [[`${parity}assets/shadcn1.png`], 'all'],
  [[`${parity}reference-digests.json`], 'all'],
  [[`${parity}build.sh`], 'all'],
  [[`${parity}reference/package-lock.json`], 'all'],
  [['examples/web-showcase/package-lock.json'], 'all'],
  [['.github/chrome-version'], 'all'],
  [['.github/workflows/ci.yml'], 'all'],
  [['.github/actions/parity-setup/action.yml'], 'all'],
  [['.github/actions/chrome/action.yml'], 'all'],
  [['.github/scripts/reference.mjs'], 'all'],
  // Its `covers` is used here, and it lists the changed files.
  [['.github/scripts/changes.mjs'], 'all'],
  [[`${parity}reference/package.json`], 'all'],
  [['examples/web-showcase/package.json'], 'all'],
  [[`${parity}block-reference-hosts.sh`], 'all'],
  [[`${parity}webgpu-warm-up.mjs`], 'all'],
  [['crates/web/styles.css'], '|tool|'],
  [[`${measured}fixture/acme/widget.spec.json`, `${measured}fixture/acme/system.json`], '|tool|'],
  [['crates/style/src/measured/shadcn_nova/switch.rs'], '|tool|'],
  [[`${parity}tabs-cells.mjs`], '|tool|'],
  ...['generate', 'shapes', 'positions', 'content', 'style', 'verify', 'verify-canvas', 'verify-panel', 'verify-panel-canvas',
    'verify-positions', 'generate.test', 'measure.test', 'stylesheet.test']
    .map(name => [[`${measured}${name}.mjs`], '|tool|']),
  [[`${nova}tabs-positions.json`], '|tool|'],
  [[`${nova}tabs-positions.cases.json`], '|tool|'],
  [[`${nova}select-positions.cases.json`], '|tool|'],
  [[`${nova}gone-motion.json`], '|tool|'],
  [[`${nova}gone.cases.json`], '|tool|'],
  [[`${nova}input-text.json`], '|tool|'],
  [[`${nova}verify-seconds.json`], '|tool|'],
  [[`${nova}badge.spec.json`], badge],
  [[`${nova}badge.json`], badge],
  [[`${nova}select-motion.json`], '|tool|shadcn-nova/select-motion|'],
  [[`${nova}tabs.json`, `${nova}badge.spec.json`, `${nova}badge.json`, 'crates/web/styles.css'],
    '|tool|shadcn-nova/badge|shadcn-nova/tabs|'],
  // The widest answer wins.
  [[`${nova}badge.json`, `${measured}measure.mjs`], 'all'],
];

test('each rule', () => {
  for (const [paths, value] of CASES) assert.equal(decided(paths), value, paths.join(' '));
});

test('a deleted spec is not named, and the tool still runs', () => {
  const exists = path => path.endsWith('/system.json');
  assert.equal(decided([`${nova}gone.spec.json`], { exists }), '|tool|');
  assert.equal(decided([`${nova}gone.json`, `${nova}gone.spec.json`], { exists }), '|tool|');
  // Data alone, of no known kind and without a spec.
  assert.equal(decided([`${nova}gone.json`], { exists }), 'all');
});

test('`wants`', () => {
  for (const value of ['all', undefined, '', 'nothing', '|tool', 'tool', '|tool|x|', '|tool|shadcn-nova/tabs| ', 'None']) {
    assert.equal(wants(value, 'shadcn-nova/badge'), true, JSON.stringify(value));
  }
  assert.equal(wants(badge, 'shadcn-nova/badge'), true);
  assert.equal(wants('none', 'shadcn-nova/badge'), false);
  assert.equal(wants('|tool|', 'shadcn-nova/badge'), false);
  assert.equal(wants('|tool|shadcn-nova/badge-size|', 'shadcn-nova/badge'), false);
});

test('the command line', () => {
  const run = (reference, ...args) => spawnSync(process.execPath, [script, ...args],
    { encoding: 'utf8', env: { ...process.env, REFERENCE: reference } });
  const yes = run(badge, 'wants', 'shadcn-nova/badge');
  assert.deepEqual([yes.status, yes.stdout], [0, 'yes\n']);
  const no = run(badge, 'wants', 'shadcn-nova/tabs');
  assert.deepEqual([no.status, no.stdout], [1, 'no\n']);
  for (const args of [[], ['wants'], ['want', 'shadcn-nova/badge'], ['wants', 'badge'], ['wants', 'a/b', 'c/d']]) {
    assert.equal(run(badge, ...args).status, 2, args.join(' '));
  }
});

// ---- against the repository --------------------------------------------------

// The relative imports of a script, as paths from the root.
function imports(path) {
  const text = read(path);
  const found = [
    ...text.matchAll(/^\s*(?:import|export)\s+(?:[^'";]*?\sfrom\s+)?['"](\.[^'"]+)['"]/gm),
    ...text.matchAll(/\bimport\(\s*['"](\.[^'"]+)['"]/g),
  ].map(match => posix.join(posix.dirname(path), match[1]));
  // A build output that a page imports.
  return found.filter(target => !target.startsWith(`${parity}pkg-canvas/`));
}

function closure(...entries) {
  const seen = new Set(entries);
  for (const path of seen) {
    assert.ok(trackedSet.has(path), `${path} is not tracked`);
    if (/\.(mjs|js|ts|tsx)$/.test(path)) for (const next of imports(path)) seen.add(next);
  }
  return [...seen];
}

test('what the measuring imports is `all`', () => {
  const files = closure(`${measured}measure.mjs`);
  assert.ok(files.length >= 5, `found ${files.length} files`);
  for (const path of files) assert.equal(of(path), 'all', path);
});

test('what the tests of the tool import runs them', () => {
  const files = closure(...['generate', 'measure', 'stylesheet'].map(name => `${measured}${name}.test.mjs`));
  assert.ok(files.length >= 15, `found ${files.length} files`);
  for (const path of files) assert.ok(runsTool(of(path)), path);
});

test('the processes that are started are read', () => {
  const started = path => [...read(path).matchAll(/join\(here, '([\w.-]+\.mjs)'/g)]
    .map(match => posix.join(posix.dirname(path), match[1]));
  const ofTests = ['generate', 'measure', 'stylesheet'].flatMap(name => started(`${measured}${name}.test.mjs`));
  assert.ok(ofTests.length >= 3, `found ${ofTests.length}`);
  for (const path of ofTests) assert.ok(runsTool(of(path)), path);
  const ofBrowser = started(`${parity}start-browser.mjs`);
  assert.ok(ofBrowser.length >= 1);
  for (const path of ofBrowser) assert.equal(of(path), 'all', path);
});

// `generate.test.mjs` reads the text of each of these.
test('every script of the measured folder runs the tests of the tool', () => {
  const files = tracked.filter(path => covers(`${measured}*`, path) && path.endsWith('.mjs') && !path.endsWith('.test.mjs'));
  assert.ok(files.length >= 10, `found ${files.length} files`);
  for (const path of files) assert.ok(runsTool(of(path)), path);
});

test('what the reference page loads from outside its folder is `all`', () => {
  const folder = `${parity}viewer-reference/`;
  const sources = tracked.filter(path => path.startsWith(folder) && /\.(tsx?|mjs|html|css)$/.test(path));
  const outside = new Set();
  const add = target => { if (!target.startsWith(folder)) outside.add(target); };
  for (const path of sources) {
    if (/\.(tsx?|mjs)$/.test(path)) imports(path).forEach(add);
    // An address in the page is read from the folder of the page.
    for (const [, address] of read(path).matchAll(/(?:src|href)=["'](\.\.\/[^"'$?{}]+)["']/g)) add(posix.join(folder, address));
  }
  for (const [, address] of read(`${parity}tokens.css`).matchAll(/url\(["']?(\.[^"')]+)/g)) add(posix.join(parity, address));
  // Not a page that is measured.
  outside.delete(`${parity}dist/scroll-area-both.js`);
  assert.ok(outside.size >= 50, `found ${outside.size} files`);
  for (const path of outside) {
    // An import may leave out the ending.
    const file = [path, `${path}.ts`, `${path}.tsx`].find(name => trackedSet.has(name));
    assert.ok(file, `${path} is not tracked`);
    assert.equal(of(file), 'all', file);
  }
});

test('what `generate` writes runs the tests of the tool', () => {
  const paths = [...generate().keys()];
  assert.ok(paths.length >= 10, `found ${paths.length} files`);
  for (const path of paths) assert.ok(runsTool(of(path)), path);
});

test('every spec of the repository gives itself', () => {
  const specs = tracked.filter(path => covers(`${measured}*/*`, path) && path.endsWith('.spec.json'));
  assert.ok(specs.length >= 20, `found ${specs.length} specs`);
  for (const path of specs) {
    const spec = path.slice(measured.length, -'.spec.json'.length);
    assert.equal(of(path), `|tool|${spec}|`, path);
    const data = path.replace('.spec.json', '.json');
    if (trackedSet.has(data)) assert.equal(of(data), `|tool|${spec}|`, data);
  }
});

test('what a system pins is `all`', () => {
  const systems = tracked.filter(path => path.startsWith(measured) && path.endsWith('/system.json'));
  assert.ok(systems.length >= 2, `found ${systems.length} systems`);
  for (const system of systems) {
    for (const pin of JSON.parse(read(system)).pin) {
      const files = tracked.filter(path => path === parity + pin || path.startsWith(`${parity}${pin}/`));
      assert.ok(files.length, `${system} pins ${pin}, which is not tracked`);
      for (const path of files) assert.equal(of(path), 'all', path);
    }
  }
});

test('each entry of the lists names a tracked file', () => {
  for (const entry of [...ALL, ...TOOL, ...NONE]) {
    assert.ok(tracked.some(path => covers(entry, path)), `no file for ${entry}`);
  }
});
