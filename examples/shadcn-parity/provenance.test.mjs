// #276: sourceIdentity against a real temporary git repository, so committed
// versus dirty production/fixture source and untracked overlay files are
// distinguished the way the runner records them.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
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

import { buildNativeCandidate, stampNativeManifest } from './native-provenance.mjs';

const goodBuild = {
  verified: true, dirtyPaths: '0', productionMatchesCandidate: true, binarySha256: 'abc',
  productionTree: 't1', candidateProductionTree: 't1', head: 'h', candidate: 'c',
  parityFixtureTree: 'p', screenshotTree: 's', profile: 'dev', lane: 'slug',
};

test('native evidence is a baseline only when the binary reports a clean, candidate-matching, hashed build', () => {
  const ok = buildNativeCandidate({ build: goodBuild, stampedAt: 'x' });
  assert.equal(ok.evidence, 'baseline');
  assert.equal(ok.binary.source, 'binary-generated');
  assert.equal(ok.binary.sha256, 'abc');
  assert.equal(buildNativeCandidate({ build: { ...goodBuild, verified: false, dirtyPaths: '3' }, stampedAt: 'x' }).evidence, 'unverified');
  assert.equal(buildNativeCandidate({ build: { ...goodBuild, verified: false, productionMatchesCandidate: false }, stampedAt: 'x' }).evidence, 'unverified');
  assert.equal(buildNativeCandidate({ build: { ...goodBuild, verified: false, binarySha256: null }, stampedAt: 'x' }).evidence, 'unverified');
});

test('a manifest without a binary-generated build block, or contradicted by the operator, is never a baseline', () => {
  const legacy = buildNativeCandidate({ rev: 'r', candidate: 'c', trees: { revProduction: 't1', candidateProduction: 't1', fixture: {} }, build: null, stampedAt: 'x' });
  assert.equal(legacy.evidence, 'unverified');
  assert.equal(legacy.binary.sha256, null);
  const contradicted = buildNativeCandidate({ rev: 'r', candidate: 'c', trees: { revProduction: 'other', candidateProduction: 't1', fixture: {} }, build: goodBuild, stampedAt: 'x' });
  assert.equal(contradicted.evidence, 'mismatch');
  const agreed = buildNativeCandidate({ rev: 'r', candidate: 'c', trees: { revProduction: 't1', candidateProduction: 't1', fixture: {} }, build: goodBuild, stampedAt: 'x' });
  assert.deepEqual([agreed.evidence, agreed.crossChecked], ['baseline', true]);
});

test('stampNativeManifest adds the candidate, a font block and per-PNG digests', () => {
  const m = { schema: 'mikui-parity-native/1', captures: [{ file: 'a.png', textLane: 'slug', font: 'Lato' }] };
  const out = stampNativeManifest(m, { candidate: { evidence: 'baseline' }, fileDigest: (f) => `d-${f}` });
  assert.equal(out.candidate.evidence, 'baseline');
  assert.deepEqual([out.font.family, out.font.normalized], ['Lato', true]);
  assert.equal(out.captures[0].sha256, 'd-a.png');
  assert.equal(m.captures[0].sha256, undefined);
});
