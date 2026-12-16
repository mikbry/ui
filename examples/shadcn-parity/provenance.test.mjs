// #276: sourceIdentity against a real temporary git repository, so committed
// versus dirty production/fixture source and untracked overlay files are
// distinguished the way the runner records them.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { sourceIdentity, bundleIdentity, sha256 } from './provenance.mjs';

const git = (root, ...args) => execFileSync('git', ['-C', root, ...args], { stdio: 'ignore' });

test('sourceIdentity separates committed from dirty and sees untracked overlay files', () => {
  const root = mkdtempSync(join(tmpdir(), 'parity-prov-'));
  try {
    mkdirSync(join(root, 'crates/web'), { recursive: true });
    mkdirSync(join(root, 'examples/shadcn-parity'), { recursive: true });
    writeFileSync(join(root, 'crates/web/styles.css'), 'a{}');
    writeFileSync(join(root, 'examples/shadcn-parity/mikui.css'), 'b{}');
    git(root, 'init', '-q');
    git(root, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', 'add', '-A');
    git(root, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', 'commit', '-q', '-m', 'init');

    const clean = sourceIdentity(root);
    assert.equal(clean.available, true);
    assert.equal(clean.production.dirty, false);
    assert.equal(clean.fixture.dirty, false);

    writeFileSync(join(root, 'crates/web/styles.css'), 'a{color:red}');
    const modified = sourceIdentity(root);
    assert.equal(modified.production.dirty, true);
    assert.deepEqual(modified.production.dirtyPaths, ['crates/web/styles.css']);
    assert.equal(modified.fixture.dirty, false);
    assert.notEqual(modified.digest, clean.digest);

    // An untracked overlay file counts, and different content differs.
    writeFileSync(join(root, 'crates/web/new.rs'), 'x');
    const withNew = sourceIdentity(root);
    assert.ok(withNew.production.dirtyPaths.includes('crates/web/new.rs'));
    writeFileSync(join(root, 'crates/web/new.rs'), 'y');
    assert.notEqual(sourceIdentity(root).digest, withNew.digest);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('sourceIdentity reports unavailable outside a git repository', () => {
  const dir = mkdtempSync(join(tmpdir(), 'parity-nogit-'));
  try {
    assert.deepEqual(sourceIdentity(dir), { available: false });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('bundleIdentity digests the served files and changes when one changes', () => {
  const dir = mkdtempSync(join(tmpdir(), 'parity-bundle-'));
  try {
    mkdirSync(join(dir, 'pkg'));
    writeFileSync(join(dir, 'pkg/shadcn_parity_bg.wasm'), 'one');
    const first = bundleIdentity(dir);
    assert.equal(first.files['pkg/shadcn_parity_bg.wasm'], sha256('one'));
    assert.ok(first.missing.includes('dist/shadcn.css'));
    writeFileSync(join(dir, 'pkg/shadcn_parity_bg.wasm'), 'two');
    assert.notEqual(bundleIdentity(dir).digest, first.digest);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

import { buildNativeCandidate, stampNativeManifest, crossCheckTrees, buildInputsAt, BUILD_INPUT_PATHS } from './native-provenance.mjs';

const h40 = (c) => c.repeat(40);
const goodBuild = {
  schema: 'mikui-parity-native-build/1', verified: true, dirtyPaths: '0', productionMatchesCandidate: true, inputsMatchCandidate: true, buildInputs: 'Cargo.lock=' + 'a'.repeat(40), candidateBuildInputs: 'Cargo.lock=' + 'a'.repeat(40), binarySha256: 'a'.repeat(64),
  productionTree: h40('1'), candidateProductionTree: h40('1'), head: h40('2'), candidate: h40('3'),
  parityFixtureTree: h40('4'), screenshotTree: h40('5'), profile: 'dev', lane: 'slug',
};

test('native evidence is a baseline only with a hashed executable, tree ids that agree, a head and a clean tree', () => {
  const ok = buildNativeCandidate({ build: goodBuild, stampedAt: 'x' });
  assert.equal(ok.evidence, 'baseline');
  assert.equal(ok.binary.sha256, 'a'.repeat(64));
  // The binary's own verified flag is never enough.
  const forged = { ...goodBuild, binarySha256: null };
  assert.equal(buildNativeCandidate({ build: forged, stampedAt: 'x' }).evidence, 'unverified');
  assert.equal(buildNativeCandidate({ build: { verified: true }, stampedAt: 'x' }).evidence, 'unverified');
  assert.equal(buildNativeCandidate({ build: { ...goodBuild, productionTree: '' }, stampedAt: 'x' }).evidence, 'unverified');
  assert.equal(buildNativeCandidate({ build: { ...goodBuild, candidateProductionTree: h40('9') }, stampedAt: 'x' }).evidence, 'unverified');
  assert.equal(buildNativeCandidate({ build: { ...goodBuild, dirtyPaths: '3' }, stampedAt: 'x' }).evidence, 'unverified');
  assert.equal(buildNativeCandidate({ build: { ...goodBuild, dirtyPaths: 'unknown' }, stampedAt: 'x' }).evidence, 'unverified');
  assert.equal(buildNativeCandidate({ build: { ...goodBuild, schema: 'x' }, stampedAt: 'x' }).evidence, 'unverified');
});

test('negative control: a changed Cargo.lock or atoms-on-wgpu input is not a baseline even with equal production crates and zero dirty paths', () => {
  // The producer reports equal crates, dirtyPaths "0" and a hashed binary, but its
  // workspace build inputs differ from the candidate's (a committed lock or direct
  // dependency change that the old classifier could not see).
  const drift = { ...goodBuild, inputsMatchCandidate: false, buildInputs: 'Cargo.lock=' + 'b'.repeat(40), candidateBuildInputs: 'Cargo.lock=' + 'a'.repeat(40) };
  const out = buildNativeCandidate({ build: drift, stampedAt: 'x' });
  assert.equal(out.evidence, 'unverified');
  assert.match(out.reason, /build inputs/);
  // A manifest from a binary that predates the input report fails closed too.
  const { inputsMatchCandidate, buildInputs, candidateBuildInputs, ...legacy } = goodBuild;
  assert.equal(buildNativeCandidate({ build: legacy, stampedAt: 'x' }).evidence, 'unverified');
  // A forged boolean without equal reported inputs is not enough either.
  assert.equal(buildNativeCandidate({ build: { ...goodBuild, candidateBuildInputs: 'Cargo.lock=' + 'c'.repeat(40) }, stampedAt: 'x' }).evidence, 'unverified');
  // Control: the parity/screenshot fixture trees may differ from the candidate's overlay and stay a baseline.
  assert.equal(buildNativeCandidate({ build: { ...goodBuild, parityFixtureTree: h40('7'), screenshotTree: h40('8') }, stampedAt: 'x' }).evidence, 'baseline');
});

test('a manifest without a valid build block, or contradicted by the operator, is never a baseline', () => {
  const legacy = buildNativeCandidate({ build: null, stampedAt: 'x' });
  assert.equal(legacy.evidence, 'unverified');
  assert.equal(legacy.binary.sha256, null);
  const trees = (rev) => ({ revProduction: rev, candidateProduction: h40('1'), revInputs: goodBuild.buildInputs, candidateInputs: goodBuild.candidateBuildInputs, fixture: { 'examples/shadcn-parity': goodBuild.parityFixtureTree, 'examples/wgpu-screenshot': goodBuild.screenshotTree } });
  assert.equal(buildNativeCandidate({ rev: 'r', candidate: 'c', trees: trees(h40('8')), build: goodBuild, stampedAt: 'x' }).evidence, 'mismatch');
  const agreed = buildNativeCandidate({ rev: 'r', candidate: 'c', trees: trees(h40('1')), build: goodBuild, stampedAt: 'x' });
  assert.deepEqual([agreed.evidence, agreed.crossChecked], ['baseline', true]);
});

test('the native writer actually emits every build key the stamper reads (contract with the Rust producer)', () => {
  const rust = readFileSync(new URL('../wgpu-screenshot/src/bin/shadcn-parity-screenshot.rs', import.meta.url), 'utf8');
  for (const key of ['schema', 'lane', 'profile', 'head', 'productionTree', 'parityFixtureTree', 'screenshotTree', 'dirtyPaths', 'candidate', 'candidateProductionTree', 'productionMatchesCandidate', 'buildInputs', 'candidateBuildInputs', 'inputsMatchCandidate', 'binarySha256', 'verified']) {
    assert.ok(rust.includes(`\\"${key}\\"`), `producer must write build.${key}`);
  }
  assert.ok(rust.includes('mikui-parity-native-build/1'));
  assert.ok(existsSync(new URL('../wgpu-screenshot/build.rs', import.meta.url)), 'build.rs bakes the identity');
  for (const env of ['MIKUI_BUILD_HEAD', 'MIKUI_BUILD_PRODUCTION_TREE', 'MIKUI_BUILD_DIRTY_PATHS', 'MIKUI_BUILD_CANDIDATE_TREE', 'MIKUI_BUILD_INPUTS', 'MIKUI_BUILD_CANDIDATE_INPUTS', 'MIKUI_BUILD_INPUTS_MATCH_CANDIDATE']) {
    assert.ok(rust.includes(env) && readFileSync(new URL('../wgpu-screenshot/build.rs', import.meta.url), 'utf8').includes(env), env);
  }
});

test('stampNativeManifest refuses an aggregate canvas manifest', () => {
  assert.throws(() => stampNativeManifest({ shots: [] }, { candidate: {}, fileDigest: () => '' }), /component manifest/);
});

test('stampNativeManifest adds the candidate, a font block and per-PNG digests', () => {
  const m = { schema: 'mikui-parity-native/1', captures: [{ file: 'a.png', textLane: 'slug', font: 'Lato' }] };
  const out = stampNativeManifest(m, { candidate: { evidence: 'baseline' }, fileDigest: (f) => `d-${f}` });
  assert.equal(out.candidate.evidence, 'baseline');
  assert.deepEqual([out.font.family, out.font.normalized], ['Lato', true]);
  assert.equal(out.captures[0].sha256, 'd-a.png');
  assert.equal(m.captures[0].sha256, undefined);
});

import { BUNDLE_FILES } from './provenance.mjs';

test('the bundle covers the served fonts and the checkbox reference, not only wasm and css', () => {
  for (const file of ['dist/checkbox-reference.js', 'fonts/lato/Lato-Regular.ttf', 'fonts/lato/Lato-Medium.ttf', 'fonts/lato/Lato-Bold.ttf']) {
    assert.ok(BUNDLE_FILES.includes(file), file);
  }
  const dir = mkdtempSync(join(tmpdir(), 'parity-fonts-'));
  try {
    mkdirSync(join(dir, 'fonts/lato'), { recursive: true });
    writeFileSync(join(dir, 'fonts/lato/Lato-Bold.ttf'), 'one');
    const first = bundleIdentity(dir);
    writeFileSync(join(dir, 'fonts/lato/Lato-Bold.ttf'), 'two');
    assert.notEqual(bundleIdentity(dir).digest, first.digest);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('workspace build inputs (Cargo.lock, toolchain, npm lockfiles) change the source identity', () => {
  const root = mkdtempSync(join(tmpdir(), 'parity-ws-'));
  const c = (...a) => execFileSync('git', ['-C', root, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', ...a], { stdio: 'ignore' });
  try {
    mkdirSync(join(root, 'crates'), { recursive: true });
    mkdirSync(join(root, 'examples/shadcn-parity'), { recursive: true });
    writeFileSync(join(root, 'crates/a.rs'), 'a');
    writeFileSync(join(root, 'examples/shadcn-parity/m.css'), 'b');
    writeFileSync(join(root, 'Cargo.lock'), 'v1');
    c('init', '-q');
    c('add', '-A');
    c('commit', '-q', '-m', 'init');
    const clean = sourceIdentity(root);
    assert.deepEqual(clean.workspace.files, ['Cargo.lock']);
    assert.equal(clean.workspace.dirty, false);
    writeFileSync(join(root, 'Cargo.lock'), 'v2');
    const dirty = sourceIdentity(root);
    assert.equal(dirty.workspace.dirty, true);
    assert.deepEqual(dirty.workspace.dirtyPaths, ['Cargo.lock']);
    assert.equal(dirty.production.dirty, false);
    assert.notEqual(dirty.digest, clean.digest);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

// --- Cross-check binds the SUPPLIED revisions' scoped build inputs, not just crates (real git objects, no cargo) ---

function tempRepo() {
  const dir = mkdtempSync(join(tmpdir(), 'mikui-native-xcheck-'));
  const run = (...args) => execFileSync('git', ['-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', ...args], { encoding: 'utf8' }).trim();
  run('init', '-q');
  const write = (path, text) => { mkdirSync(join(dir, path, '..'), { recursive: true }); writeFileSync(join(dir, path), text); };
  write('crates/core/lib.rs', 'core\n');
  write('Cargo.toml', 'ws\n');
  write('Cargo.lock', 'lock1\n');
  write('examples/atoms-on-wgpu/Cargo.toml', 'atoms1\n');
  write('examples/shadcn-parity/fixture.txt', 'fx1\n');
  write('examples/wgpu-screenshot/main.rs', 'shot1\n');
  run('add', '-A'); run('commit', '-qm', 'base');
  const commit = (msg, edits) => { for (const [p, x] of Object.entries(edits)) write(p, x); run('add', '-A'); run('commit', '-qm', msg); return run('rev-parse', 'HEAD'); };
  return { dir, run, commit, git: (...a) => run(...a), base: run('rev-parse', 'HEAD') };
}

// A build block exactly as the producer would report it when built at `rev` against `candidate`.
const blockFor = (repo, rev, candidate, extra = {}) => {
  const x = crossCheckTrees(rev, candidate, repo.git);
  return {
    ...goodBuild, head: rev, candidate, productionTree: x.revProduction, candidateProductionTree: x.candidateProduction,
    buildInputs: x.revInputs, candidateBuildInputs: x.candidateInputs, inputsMatchCandidate: x.revInputs === x.candidateInputs,
    parityFixtureTree: x.fixture['examples/shadcn-parity'], screenshotTree: x.fixture['examples/wgpu-screenshot'], ...extra,
  };
};
const stampWith = (repo, build, rev, candidate) => buildNativeCandidate({ rev, candidate, trees: crossCheckTrees(rev, candidate, repo.git), build, stampedAt: 'x' });

test('the build input list matches the producer build.rs list', () => {
  const rs = readFileSync(new URL('../wgpu-screenshot/build.rs', import.meta.url), 'utf8');
  const block = rs.match(/const BUILD_INPUTS: &\[&str\] = &\[([\s\S]*?)\];/)[1];
  assert.deepEqual([...block.matchAll(/"([^"]+)"/g)].map((m) => m[1]), BUILD_INPUT_PATHS);
});

test('negative control: equal crates but a committed Cargo.lock or direct path-dependency drift in the SUPPLIED candidate is a mismatch, not a baseline', () => {
  const repo = tempRepo();
  try {
    const original = repo.base;
    const lockDrift = repo.commit('lock only', { 'Cargo.lock': 'lock2\n' });
    const atomsDrift = repo.commit('atoms only', { 'examples/atoms-on-wgpu/Cargo.toml': 'atoms2\n' });
    assert.equal(repo.git('rev-parse', `${original}:crates`), repo.git('rev-parse', `${lockDrift}:crates`));
    // Binary built at the original, honestly claiming the original as its candidate (as in the reproduction).
    const build = blockFor(repo, original, original);
    assert.equal(stampWith(repo, build, original, original).evidence, 'baseline');
    for (const drifted of [lockDrift, atomsDrift]) {
      const out = stampWith(repo, build, original, drifted);
      assert.equal(out.evidence, 'mismatch', drifted);
      assert.equal(out.crossChecked, false);
      assert.match(out.reason, /build inputs/);
    }
    // The drift on the REV side (operator names the wrong build commit) is caught the same way.
    assert.equal(stampWith(repo, build, lockDrift, original).evidence, 'mismatch');
    // A missing git answer fails closed.
    assert.equal(buildInputsAt('0'.repeat(40), repo.git), null);
    assert.equal(buildNativeCandidate({ rev: 'r', candidate: 'c', trees: { ...crossCheckTrees(original, original, repo.git), candidateInputs: null }, build, stampedAt: 'x' }).evidence, 'mismatch');
  } finally {
    rmSync(repo.dir, { recursive: true, force: true });
  }
});

test('positive overlay: a clean fixture-only successor with equal crates and equal build inputs stays a baseline and cross-checked', () => {
  const repo = tempRepo();
  try {
    const original = repo.base;
    const overlay = repo.commit('fixture overlay', { 'examples/shadcn-parity/fixture.txt': 'fx2\n', 'examples/wgpu-screenshot/main.rs': 'shot2\n' });
    const build = blockFor(repo, overlay, original);
    assert.equal(build.inputsMatchCandidate, true);
    const out = stampWith(repo, build, overlay, original);
    assert.deepEqual([out.evidence, out.crossChecked], ['baseline', true]);
    assert.notEqual(out.fixtureTrees['examples/shadcn-parity'], repo.git('rev-parse', `${original}:examples/shadcn-parity`));
  } finally {
    rmSync(repo.dir, { recursive: true, force: true });
  }
});

test('negative control: identical crates and lock inputs but a changed screenshot or parity source supplied as --rev is a mismatch; the true fixture overlay stays a baseline', () => {
  const repo = tempRepo();
  try {
    const original = repo.base;
    // Same crates, same build inputs; only the screenshot source differs.
    const screenshotChanged = repo.commit('screenshot source', { 'examples/wgpu-screenshot/main.rs': 'shot-changed\n' });
    const parityChanged = repo.commit('parity source', { 'examples/shadcn-parity/fixture.txt': 'fx-changed\n' });
    const x = (a, b) => crossCheckTrees(a, b, repo.git);
    assert.equal(x(original, original).revProduction, x(screenshotChanged, original).revProduction);
    assert.equal(x(original, original).revInputs, x(screenshotChanged, original).revInputs);
    // The executable was really built at `original` and records its own fixture trees.
    const build = blockFor(repo, original, original);
    assert.equal(stampWith(repo, build, original, original).evidence, 'baseline');
    for (const wrongRev of [screenshotChanged, parityChanged]) {
      const out = stampWith(repo, build, wrongRev, original);
      assert.equal(out.evidence, 'mismatch', wrongRev);
      assert.equal(out.crossChecked, false);
      assert.match(out.reason, /fixture trees/);
    }
    // Missing fixture trees fail closed.
    assert.equal(buildNativeCandidate({ rev: 'r', candidate: 'c', trees: { ...x(original, original), fixture: undefined }, build, stampedAt: 'x' }).evidence, 'mismatch');
    // True overlay: built at the screenshot-changed revision against the original candidate, rev supplied correctly.
    const overlayBuild = blockFor(repo, screenshotChanged, original);
    const ok = stampWith(repo, overlayBuild, screenshotChanged, original);
    assert.deepEqual([ok.evidence, ok.crossChecked], ['baseline', true]);
    // ...and naming the wrong build revision for that executable is caught.
    assert.equal(stampWith(repo, overlayBuild, original, original).evidence, 'mismatch');
  } finally {
    rmSync(repo.dir, { recursive: true, force: true });
  }
});
