// #406: `node --test examples/shadcn-parity/compare-lib.test.mjs` — pure
// logic, no browser/Chrome needed. Values below are real `getComputedStyle`
// output captured from compare-computed-styles.mjs's own first run against
// this fixture (see its module doc), not invented strings, so a change to
// Tailwind's shadow-composition format or this fixture's CSS that breaks
// the normalizer is caught here before a real run ever has to.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { splitTopLevel, normalizeBoxShadow, valuesMatch, isComparable, diffReports, buildCases, partitionFindings } from './compare-lib.mjs';

test('splitTopLevel ignores commas inside a color function', () => {
  assert.deepEqual(
    splitTopLevel('rgba(0, 0, 0, 0.05) 0px 1px 2px 0px, oklab(0.556 0 0 / 0.5) 0px 0px 0px 3px', ','),
    ['rgba(0, 0, 0, 0.05) 0px 1px 2px 0px', 'oklab(0.556 0 0 / 0.5) 0px 0px 0px 3px'],
  );
});

test('normalizeBoxShadow strips Tailwind 4\'s inert zero-geometry ring/inset layers', () => {
  const shadcnShadowXs =
    'rgba(0, 0, 0, 0) 0px 0px 0px 0px, rgba(0, 0, 0, 0) 0px 0px 0px 0px, ' +
    'rgba(0, 0, 0, 0) 0px 0px 0px 0px, rgba(0, 0, 0, 0) 0px 0px 0px 0px, ' +
    'rgba(0, 0, 0, 0.05) 0px 1px 2px 0px';
  assert.equal(normalizeBoxShadow(shadcnShadowXs), 'rgba(0, 0, 0, 0.05) 0px 1px 2px 0px');
});

test('normalizeBoxShadow keeps a real ring layer alongside the shadow layer', () => {
  const shadcnFocusRing =
    'rgba(0, 0, 0, 0) 0px 0px 0px 0px, rgba(0, 0, 0, 0) 0px 0px 0px 0px, ' +
    'rgba(0, 0, 0, 0) 0px 0px 0px 0px, oklab(0.708 0 0 / 0.5) 0px 0px 0px 3px, ' +
    'rgba(0, 0, 0, 0.05) 0px 1px 2px 0px';
  assert.equal(
    normalizeBoxShadow(shadcnFocusRing),
    'oklab(0.708 0 0 / 0.5) 0px 0px 0px 3px, rgba(0, 0, 0, 0.05) 0px 1px 2px 0px',
  );
});

test('normalizeBoxShadow passes through mikui\'s own already-single-layer value unchanged', () => {
  assert.equal(normalizeBoxShadow('rgba(0, 0, 0, 0.05) 0px 1px 2px 0px'), 'rgba(0, 0, 0, 0.05) 0px 1px 2px 0px');
});

test('normalizeBoxShadow maps "none" through unchanged', () => {
  assert.equal(normalizeBoxShadow('none'), 'none');
});

test('valuesMatch treats sub-epsilon px differences as equal, not larger ones', () => {
  assert.equal(valuesMatch('197px', '197px'), true);
  assert.equal(valuesMatch('197px', '197.4px'), true);
  assert.equal(valuesMatch('197px', '198px'), false);
});

test('valuesMatch is a strict string compare for non-length values', () => {
  assert.equal(valuesMatch('oklch(0.985 0 0)', 'oklch(0.985 0 0)'), true);
  assert.equal(valuesMatch('oklch(0.985 0 0)', 'oklch(0.922 0 0)'), false);
  assert.equal(valuesMatch('normal', '20px'), false);
});

test('isComparable suppresses a border color only when both sides have 0px width', () => {
  assert.equal(
    isComparable('borderTopColor', { borderTopWidth: '0px' }, { borderTopWidth: '0px' }),
    false,
  );
  assert.equal(
    isComparable('borderTopColor', { borderTopWidth: '1px' }, { borderTopWidth: '0px' }),
    true,
  );
  assert.equal(isComparable('fontSize', {}, {}), true);
});

test('diffReports catches #399\'s input-height regression if it were ever reintroduced', () => {
  const targets = [{ name: 'input-default', mikui: '.x', shadcn: '.y' }];
  const properties = ['height'];
  const reports = {
    'light-desktop-button': {
      mikui: { 'input-default': { height: '32px' } }, // the pre-#399 bug: shorter than shadcn's h-9
      shadcn: { 'input-default': { height: '36px' } },
    },
  };
  const findings = diffReports(reports, targets, properties);
  assert.equal(findings.length, 1);
  assert.equal(findings[0].property, 'height');
});

test('diffReports reports nothing once both sides match', () => {
  const targets = [{ name: 'input-default', mikui: '.x', shadcn: '.y' }];
  const properties = ['height'];
  const reports = {
    'light-desktop-button': {
      mikui: { 'input-default': { height: '36px' } },
      shadcn: { 'input-default': { height: '36px' } },
    },
  };
  assert.deepEqual(diffReports(reports, targets, properties), []);
});

// #590: buildCases is diffReports's own comparison, replayed into a flat
// pass/fail case list keyed by `${target}/${property}` (no combo suffix)
// instead of only reporting mismatches — the shape
// `compare-computed-styles.mjs --export` writes for
// `examples/shadcn-parity/src/conformance.rs`'s `mikui_conformance::Report`
// to read back.

test('buildCases emits one pass case per comparable property when both sides match', () => {
  const targets = [{ name: 'input-default', mikui: '.x', shadcn: '.y' }];
  const properties = ['height'];
  const reports = {
    'light-desktop-button': {
      mikui: { 'input-default': { height: '36px' } },
      shadcn: { 'input-default': { height: '36px' } },
    },
  };
  assert.deepEqual(buildCases(reports, targets, properties), [
    { case_id: 'input-default/height', outcome: 'pass', detail: null },
  ]);
});

test('buildCases emits a fail case with mikui/shadcn values in its detail on a mismatch', () => {
  const targets = [{ name: 'input-default', mikui: '.x', shadcn: '.y' }];
  const properties = ['height'];
  const reports = {
    'light-desktop-button': {
      mikui: { 'input-default': { height: '32px' } },
      shadcn: { 'input-default': { height: '36px' } },
    },
  };
  const cases = buildCases(reports, targets, properties);
  assert.equal(cases.length, 1);
  assert.equal(cases[0].case_id, 'input-default/height');
  assert.equal(cases[0].outcome, 'fail');
  assert.match(cases[0].detail, /mikui "32px" vs shadcn "36px"/);
});

test('buildCases shares one case_id across every combo a gap appears in', () => {
  const targets = [{ name: 'input-default', mikui: '.x', shadcn: '.y' }];
  const properties = ['height'];
  const reports = {
    'light-desktop-button': {
      mikui: { 'input-default': { height: '32px' } },
      shadcn: { 'input-default': { height: '36px' } },
    },
    'dark-desktop-button': {
      mikui: { 'input-default': { height: '32px' } },
      shadcn: { 'input-default': { height: '36px' } },
    },
  };
  const cases = buildCases(reports, targets, properties);
  assert.equal(cases.length, 2);
  assert.deepEqual(cases.map((c) => c.case_id), ['input-default/height', 'input-default/height']);
  assert.ok(cases.every((c) => c.outcome === 'fail'));
});

// #411: partitionFindings is the allowlist gate compare-computed-styles.mjs
// uses against known-gaps.mjs's KNOWN_GAPS so the CI job #411 wires in can
// gate on a *new* regression without failing on the 34 pre-existing gaps
// that run already finds (see known-gaps.mjs's own doc).

test('partitionFindings sorts a finding matching a known-gaps key into known', () => {
  const findings = [{ target: 'card', property: 'borderTopLeftRadius', combo: 'light-desktop-button', mikui: '10px', shadcn: '14px' }];
  const knownGaps = { 'card/borderTopLeftRadius': 'reason' };
  const { known, unknown, staleKeys } = partitionFindings(findings, knownGaps);
  assert.deepEqual(known, findings);
  assert.deepEqual(unknown, []);
  assert.deepEqual(staleKeys, []);
});

test('partitionFindings sorts a finding with no known-gaps key into unknown', () => {
  const findings = [{ target: 'card', property: 'height', combo: 'light-desktop-button', mikui: '198px', shadcn: '197px' }];
  const { known, unknown } = partitionFindings(findings, {});
  assert.deepEqual(known, []);
  assert.deepEqual(unknown, findings);
});

test('partitionFindings reports a known-gaps key that matched nothing this run as stale', () => {
  const findings = [];
  const knownGaps = { 'card/height': 'a gap that no longer reproduces' };
  const { known, unknown, staleKeys } = partitionFindings(findings, knownGaps);
  assert.deepEqual(known, []);
  assert.deepEqual(unknown, []);
  assert.deepEqual(staleKeys, ['card/height']);
});

test('partitionFindings keys on target/property only, matching every combo a gap appears in', () => {
  const findings = [
    { target: 'card', property: 'height', combo: 'light-desktop-button', mikui: '198px', shadcn: '197px' },
    { target: 'card', property: 'height', combo: 'dark-narrow-input', mikui: '198px', shadcn: '197px' },
  ];
  const knownGaps = { 'card/height': 'reason' };
  const { known, unknown, staleKeys } = partitionFindings(findings, knownGaps);
  assert.equal(known.length, 2);
  assert.deepEqual(unknown, []);
  assert.deepEqual(staleKeys, []);
});

test('buildCases skips a non-comparable border-color pair the same way diffReports does', () => {
  const targets = [{ name: 'card', mikui: '.x', shadcn: '.y' }];
  const properties = ['borderTopColor', 'borderTopWidth'];
  const reports = {
    'light-desktop-button': {
      mikui: { card: { borderTopColor: 'rgb(1, 2, 3)', borderTopWidth: '0px' } },
      shadcn: { card: { borderTopColor: 'rgb(4, 5, 6)', borderTopWidth: '0px' } },
    },
  };
  const cases = buildCases(reports, targets, properties);
  assert.deepEqual(cases.map((c) => c.case_id), ['card/borderTopWidth']);
});

// #276: bounding boxes and the `mikui-parity-result/1` contract.
import { diffBounds, buildResult, parseCombo, stateOf, componentOf } from './compare-lib.mjs';

const boxes = (w, h, x = null, y = null) => ({ x, y, width: w, height: h });

test('diffBounds compares size always and position only when both sides have it', () => {
  const targets = [{ name: 'g' }];
  const bounds = {
    'light-desktop-button': {
      mikui: { g: boxes(100, 43, 0, 0) },
      shadcn: { g: boxes(100, 36, 0, 3) },
    },
  };
  const f = diffBounds(bounds, targets, ['x', 'y', 'width', 'height']);
  assert.deepEqual(f.map((x) => x.property), ['bounds.y', 'bounds.height']);
  const sizeOnly = { 'a-b-c': { mikui: { g: boxes(10, 10) }, shadcn: { g: boxes(10, 12) } } };
  assert.deepEqual(diffBounds(sizeOnly, targets, ['x', 'y', 'width', 'height']).map((x) => x.property), ['bounds.height']);
});

test('combo, component and state helpers', () => {
  assert.deepEqual(parseCombo('dark-narrow-input-group'), { theme: 'dark', viewport: 'narrow', focusMode: 'input-group', scenario: { id: 'default', direction: 'ltr', groupWidth: null } });
  assert.equal(componentOf({ name: 'button-default' }), 'button');
  assert.equal(componentOf({ name: 'input-group-inline', component: 'input-group' }), 'input-group');
  assert.equal(stateOf({ name: 'button-focus-target', focusMode: 'button' }, 'button'), 'focus-visible');
  assert.equal(stateOf({ name: 'button-focus-target', focusMode: 'button' }, 'input'), 'idle');
  assert.equal(stateOf({ name: 'input-disabled' }, 'button'), 'disabled');
});

test('buildResult emits pass/gap rows, flags known gaps and lists unverified work', () => {
  const targets = [{ name: 'input-invalid', component: 'input' }];
  const reports = {
    'light-desktop-button': {
      mikui: { 'input-invalid': { height: '36px', color: 'red' } },
      shadcn: { 'input-invalid': { height: '36px', color: 'blue' } },
    },
  };
  const bounds = {
    'light-desktop-button': {
      mikui: { 'input-invalid': boxes(300, 43) },
      shadcn: { 'input-invalid': boxes(300, 36) },
    },
  };
  const out = buildResult({
    reports, bounds, targets, properties: ['height', 'color'], boundsFields: ['width', 'height'],
    knownGaps: { 'input-invalid/color': 'why' },
    unverified: [{ component: 'popover-overlay', backend: 'dom', state: 'open', reason: 'r' }],
    reference: { pin: 'p' }, command: 'c',
  });
  assert.equal(out.schema, 'mikui-parity-result/1');
  assert.deepEqual(out.summary, { measured: 4, pass: 2, gap: 2, knownGap: 1, unverified: 1 });
  const color = out.results.find((r) => r.property === 'color');
  assert.deepEqual(
    { c: color.component, s: color.state, t: color.theme, v: color.viewport, d: color.direction, b: color.backend, k: color.known },
    { c: 'input', s: 'invalid', t: 'light', v: 'desktop', d: 'ltr', b: 'dom', k: true },
  );
  assert.equal(out.results.find((r) => r.property === 'bounds.height').known, false);
  assert.equal(out.unverified[0].status, 'unverified');
});

test('outline paint properties are not compared while outline-style is none on both sides', () => {
  const none = { outlineStyle: 'none' };
  assert.equal(isComparable('outlineColor', none, none), false);
  assert.equal(isComparable('outlineColor', none, { outlineStyle: 'solid' }), true);
});

// #276: a --component run must not report unrelated known gaps as stale.
import { scopeKnownGaps } from './compare-lib.mjs';

test('scopeKnownGaps keeps only gaps of selected targets so unrelated entries are not stale', () => {
  const known = { 'input-group-inline/height': 'a', 'button-default/bounds.width': 'b', 'toggle-group-item-2 (board)/color': 'c' };
  const selected = [{ name: 'button-default' }];
  const scoped = scopeKnownGaps(known, selected);
  assert.deepEqual(Object.keys(scoped), ['button-default/bounds.width']);
  const finding = { target: 'button-default', property: 'bounds.width' };
  const { unknown, staleKeys } = partitionFindings([finding], scoped);
  assert.deepEqual(unknown, []);
  assert.deepEqual(staleKeys, []);
  // Unscoped, the same run would flag the unrelated keys as stale.
  assert.equal(partitionFindings([finding], known).staleKeys.length, 2);
  // A full selection keeps the whole map, so stale detection still works.
  const all = [{ name: 'input-group-inline' }, { name: 'button-default' }, { name: 'toggle-group-item-2 (board)' }];
  assert.equal(Object.keys(scopeKnownGaps(known, all)).length, 3);
});

test('platform-optional known gaps are not stale where tolerated, other missing entries still are', () => {
  const known = { 'button-default/bounds.width': 'text', 'card/height': 'real' };
  const optional = new Set(['button-default/bounds.width']);
  const { staleKeys, unknown } = partitionFindings([], known, optional);
  assert.deepEqual(staleKeys, ['card/height']);
  assert.deepEqual(unknown, []);
  // Still classified as known when it does reproduce.
  const hit = partitionFindings([{ target: 'button-default', property: 'bounds.width' }], known, optional);
  assert.equal(hit.known.length, 1);
});

// #276: component resolution and the Chrome retry helper.
import { resolveComponent, buildUnverifiedResult, withRetry, supportedComponents } from './compare-lib.mjs';

const T = [{ name: 'button-default' }, { name: 'input-default' }, { name: 'scroll-area' }, { name: 'ig', component: 'input-group' }];

test('resolveComponent separates supported, aliased, planned and unknown ids', () => {
  const ctx = { targets: T, planned: ['popover', 'dialog'] };
  assert.deepEqual(supportedComponents(T), ['button', 'input', 'input-group', 'scroll']);
  assert.deepEqual(resolveComponent('button', ctx), { status: 'supported', component: 'button' });
  assert.deepEqual(resolveComponent('text-field', ctx), { status: 'supported', component: 'input' });
  assert.deepEqual(resolveComponent('scroll-area', ctx), { status: 'supported', component: 'scroll' });
  assert.deepEqual(resolveComponent('popover', ctx), { status: 'unverified', component: 'popover' });
  const unknown = resolveComponent('bogus', ctx);
  assert.equal(unknown.status, 'unknown');
  assert.deepEqual(unknown.supported, ['button', 'input', 'input-group', 'scroll']);
});

test('buildUnverifiedResult keeps the result schema with no measured rows', () => {
  const r = buildUnverifiedResult({
    component: 'popover',
    unverified: [{ component: 'popover', backend: 'native-wgpu', state: 'open', reason: 'x' }, { component: 'other', backend: 'dom', state: 'a', reason: 'y' }],
    reference: { pin: 'p' },
    command: 'c',
  });
  assert.equal(r.schema, 'mikui-parity-result/1');
  assert.deepEqual(r.results, []);
  assert.equal(r.summary.measured, 0);
  assert.equal(r.summary.unverified, 2);
  assert.ok(r.unverified.every((u) => u.status === 'unverified' && u.component === 'popover'));
});

test('withRetry retries a transient failure once and returns the last result', async () => {
  const seen = [];
  const ok = await withRetry(async (n) => { seen.push(n); return { status: n === 1 ? null : 0 }; }, (r) => r.status !== 0, { onRetry: () => seen.push('retry') });
  assert.deepEqual(seen, [1, 'retry', 2]);
  assert.equal(ok.status, 0);
  // Persistent failure: one retry only, and the failure is returned, not hidden.
  let calls = 0;
  const bad = await withRetry(async () => { calls += 1; return { status: 1 }; }, (r) => r.status !== 0);
  assert.equal(calls, 2);
  assert.equal(bad.status, 1);
  // A success is never retried.
  calls = 0;
  await withRetry(async () => { calls += 1; return { status: 0 }; }, (r) => r.status !== 0);
  assert.equal(calls, 1);
});

// #276: paired capture jobs and manifest.
import { captureJobs, captureFileName, buildCaptureManifest } from './compare-lib.mjs';

test('captureJobs covers theme x viewport x state with the measured focus modes', () => {
  const shot = { selector: '.x', focus: { idle: 'button', 'focus-visible': 'input-group' }, height: 420 };
  const viewports = [{ name: 'desktop', width: 1280 }, { name: 'narrow', width: 500 }];
  const jobs = captureJobs(shot, ['light', 'dark'], viewports);
  assert.equal(jobs.length, 8);
  assert.deepEqual(jobs[0], { theme: 'light', viewport: 'desktop', width: 1280, height: 420, state: 'idle', focus: 'button', direction: 'ltr' });
  assert.ok(jobs.some((j) => j.viewport === 'narrow' && j.theme === 'dark' && j.state === 'focus-visible' && j.focus === 'input-group'));
});

test('buildCaptureManifest pairs reference and Mikui files and never claims a comparison', () => {
  const jobs = [{ theme: 'dark', viewport: 'narrow', width: 500, height: 420, state: 'idle', focus: 'button' }];
  const m = buildCaptureManifest({ component: 'input-group', jobs, reference: { pin: 'p' }, command: 'c' });
  assert.equal(m.schema, 'mikui-parity-captures/1');
  assert.equal(m.compared, false);
  assert.deepEqual(m.pairs[0].viewport, { name: 'narrow', width: 500, height: 420, scale: 1 });
  assert.equal(m.pairs[0].shadcn, 'input-group-shadcn-dark-narrow-idle.png');
  assert.equal(m.pairs[0].mikui, captureFileName('input-group', 'mikui', jobs[0]));
  assert.deepEqual([m.pairs[0].direction, m.pairs[0].backend], ['ltr', 'dom']);
});

// #276: candidate provenance. Old builds and old PNGs must never read as
// evidence for a new build.
import { evidenceStatus, buildCandidate, verifyCaptureManifest } from './compare-lib.mjs';

const src = (digest, dirty = false) => ({
  available: true, head: 'h', branch: 'b', digest,
  production: { tree: 't1', dirty, dirtyPaths: dirty ? ['crates/web/styles.css'] : [], dirtyDigest: dirty ? 'dd' : null },
  fixture: { tree: 't2', dirty: false, dirtyPaths: [], dirtyDigest: null },
});
const bun = (digest) => ({ digest, files: { 'pkg/shadcn_parity_bg.wasm': digest }, missing: [], builtAt: '2026-12-15T00:00:00.000Z' });
const stampOf = (sourceDigest, bundleDigest) => ({ source: src(sourceDigest), bundle: bun(bundleDigest) });

test('evidenceStatus is current only when stamp, source and bundle all agree', () => {
  assert.equal(evidenceStatus({ stamp: stampOf('s1', 'b1'), source: src('s1'), bundle: bun('b1') }).evidence, 'current');
  assert.equal(evidenceStatus({ stamp: stampOf('s1', 'b1'), source: src('s2'), bundle: bun('b1') }).evidence, 'stale');
  assert.equal(evidenceStatus({ stamp: stampOf('s1', 'b1'), source: src('s1'), bundle: bun('b2') }).evidence, 'stale');
  assert.equal(evidenceStatus({ stamp: null, source: src('s1'), bundle: bun('b1') }).evidence, 'unknown');
  assert.equal(evidenceStatus({ stamp: stampOf('s1', 'b1'), source: { available: false }, bundle: bun('b1') }).evidence, 'unknown');
});

test('buildCandidate distinguishes committed production source from a dirty overlay', () => {
  const clean = buildCandidate({ source: src('s1'), bundle: bun('b1'), stamp: stampOf('s1', 'b1') });
  const dirty = buildCandidate({ source: src('s3', true), bundle: bun('b1'), stamp: stampOf('s1', 'b1') });
  assert.equal(clean.source.production.dirty, false);
  assert.equal(dirty.source.production.dirty, true);
  assert.deepEqual(dirty.source.productionDirtyPaths, ['crates/web/styles.css']);
  assert.equal(dirty.evidence, 'stale');
  assert.equal(clean.bundle.digest, 'b1');
});

test('result and capture manifests carry the candidate block', () => {
  const candidate = buildCandidate({ source: src('s1'), bundle: bun('b1'), stamp: stampOf('s1', 'b1') });
  const m = buildCaptureManifest({
    component: 'input-group',
    jobs: [{ theme: 'light', viewport: 'desktop', width: 1280, height: 420, state: 'idle', focus: 'button' }],
    reference: {}, command: 'c', candidate,
    digests: { 'input-group-shadcn-light-desktop-idle.png': 'x', 'input-group-mikui-light-desktop-idle.png': 'y' },
  });
  assert.equal(m.candidate.bundle.digest, 'b1');
  assert.deepEqual(m.pairs[0].sha256, { shadcn: 'x', mikui: 'y' });
});


// #276: valid capture manifests, same-page observation, and fresh verification.
import { validateCaptureManifest, checkShotReport, buildVerificationResult, stillCurrent, fontBlock } from './compare-lib.mjs';

const H = (c) => c.repeat(64);
const okReport = (over = {}) => ({
  ready: true,
  viewport: { width: 1280, height: 420, dpr: 1 },
  group: { x: 24, y: 48, width: 320, height: 36 },
  direction: { group: 'ltr', editor: 'ltr' },
  placement: { startBeforeEnd: true },
  focus: { withinGroup: false, editorFocused: false, active: 'BODY' },
  editorFamily: 'Lato, sans-serif',
  fonts: { declared: 'Lato, sans-serif', override: 'Lato', faces: [{ family: 'Lato', weight: '400', status: 'loaded' }] },
  ...over,
});
const goodPair = (over = {}) => ({
  theme: 'light', viewport: { name: 'desktop', width: 1280, height: 420, scale: 1 }, state: 'idle', direction: 'ltr', groupWidth: null, backend: 'dom',
  shadcn: 'a.png', mikui: 'b.png', sha256: { shadcn: H('a'), mikui: H('b') },
  observed: { shadcn: okReport(), mikui: okReport() }, ...over,
});
const INV = '0b2f6c1e-5d3a-4c8e-9a1f-7e6d5c4b3a29';
const mkManifest = (candidate, pairs = [goodPair()]) => ({ schema: 'mikui-parity-captures/1', invocationId: INV, component: 'input-group', compared: false, candidate, pairs });
const disk = (over = {}) => {
  const m = { 'a.png': H('a'), 'b.png': H('b'), ...over };
  return (f) => (f in m ? m[f] : null);
};
const cand = (s, b) => buildCandidate({ source: src(s), bundle: bun(b), stamp: stampOf(s, b), served: { checked: true, mismatched: [], notServed: [] } });
const goodPng = () => ({ ok: true, width: 1280, height: 420 });
const verify = (manifest, digestOf, current, extra = {}) =>
  buildVerificationResult({ manifest, manifestSha256: 'm', digestOf, pngInfoOf: goodPng, current, verifiedAt: 't', ...extra });

test('validateCaptureManifest rejects the wrong schema, empty or missing pairs and path-like names', () => {
  const c = cand('s1', 'b1');
  assert.deepEqual(validateCaptureManifest(mkManifest(c)), []);
  assert.equal(validateCaptureManifest({ ...mkManifest(c), schema: 'x' })[0].code, 'invalid-manifest');
  assert.equal(validateCaptureManifest(mkManifest(c, []))[0].code, 'empty-capture-set');
  assert.equal(validateCaptureManifest({ schema: 'mikui-parity-captures/1', component: 'input-group' })[0].code, 'invalid-manifest');
  assert.ok(validateCaptureManifest(mkManifest(c, [goodPair({ mikui: '../evil.png' })])).some((p) => /plain .png/.test(p.detail)));
  assert.ok(validateCaptureManifest(mkManifest(c, [goodPair(), goodPair()])).some((p) => /repeats/.test(p.detail)));
  assert.ok(validateCaptureManifest(mkManifest(c, [goodPair({ sha256: { shadcn: 'x', mikui: H('b') } })])).some((p) => /sha256/.test(p.detail)));
  assert.equal(validateCaptureManifest(mkManifest(c, [goodPair({ observed: undefined })]))[0].code, 'no-observation');
});

test('checkShotReport enforces readiness, viewport, group width, direction, placement and focus', () => {
  const pair = { direction: 'ltr', state: 'idle', viewport: { width: 1280, height: 420 }, groupWidth: null };
  assert.deepEqual(checkShotReport(okReport(), pair), []);
  assert.match(checkShotReport(okReport({ ready: false }), pair)[0], /self-check/);
  assert.match(checkShotReport(okReport({ viewport: { width: 1000 } }), pair).join(), /viewport width/);
  assert.match(checkShotReport(okReport(), { ...pair, groupWidth: 160 }).join(), /group width/);
  assert.match(checkShotReport(okReport({ direction: { group: 'rtl', editor: 'rtl' } }), pair).join(), /direction/);
  const rtl = { ...pair, direction: 'rtl' };
  assert.match(checkShotReport(okReport({ direction: { group: 'rtl', editor: 'rtl' } }), rtl).join(), /start addon/);
  assert.deepEqual(checkShotReport(okReport({ direction: { group: 'rtl', editor: 'rtl' }, placement: { startBeforeEnd: false } }), rtl), []);
  assert.match(checkShotReport(okReport(), { ...pair, state: 'focus-visible' }).join(), /not the focus-visible/);
  // A focused button inside the group is not the editor.
  assert.match(checkShotReport(okReport({ focus: { withinGroup: true, editorFocused: false, active: 'BUTTON' } }), { ...pair, state: 'focus-visible' }).join(), /BUTTON/);
  assert.deepEqual(checkShotReport(okReport({ focus: { withinGroup: true, editorFocused: true, active: 'INPUT' } }), { ...pair, state: 'focus-visible' }), []);
  assert.match(checkShotReport(okReport({ viewport: { width: 1280, height: 300, dpr: 1 } }), pair).join(), /viewport height/);
  assert.match(checkShotReport(okReport({ viewport: { width: 1280, height: 420, dpr: 2 } }), pair).join(), /pixel ratio/);
  assert.match(checkShotReport(okReport({ fonts: undefined }), pair).join(), /well-formed font faces/);
  assert.match(checkShotReport(okReport({ fonts: { declared: 'Lato', faces: [{ family: 'Lato', status: 'error' }] } }), pair).join(), /no Lato face loaded or one failed/);
  assert.match(checkShotReport(null, pair)[0], /no shot report/);
});

test('verification: matching manifest, PNGs, source, bundle and observation is verified', () => {
  const c = cand('s1', 'b1');
  const r = verify(mkManifest(c), disk(), c);
  assert.equal(r.schema, 'mikui-parity-verification/1');
  assert.equal(r.status, 'verified');
  assert.deepEqual(r.problems, []);
});

test('verification: an empty capture set or invalid schema is never verified', () => {
  const c = cand('s1', 'b1');
  const empty = verify(mkManifest(c, []), disk(), c);
  assert.equal(empty.status, 'unverified');
  assert.ok(empty.problems.some((p) => p.code === 'empty-capture-set'));
  assert.equal(verify({ ...mkManifest(c), schema: 'other' }, disk(), c).status, 'unverified');
});

test('verification: a failed per-capture observation (readiness, direction, focus) is not verified', () => {
  const c = cand('s1', 'b1');
  const bad = mkManifest(c, [goodPair({ observed: { shadcn: okReport({ ready: false }), mikui: okReport() } })]);
  const r = verify(bad, disk(), c);
  assert.equal(r.status, 'unverified');
  assert.ok(r.problems.some((p) => p.code === 'capture-check-failed'));
});

test('verification: unlisted PNGs in the capture directory are not verified', () => {
  const c = cand('s1', 'b1');
  const r = verify(mkManifest(c), disk(), c, { unlisted: ['input-group-old.png'] });
  assert.equal(r.status, 'unverified');
  assert.ok(r.problems.some((p) => p.code === 'unlisted-file'));
});

test('verification: stale source and changed served bundle are stale, not verified', () => {
  const old = mkManifest(cand('s1', 'b1'));
  assert.equal(verify(old, disk(), cand('s2', 'b1')).status, 'stale');
  assert.equal(verify(old, disk(), cand('s1', 'b2')).status, 'stale');
});

test('verification: tampered or missing PNG fails and names the file', () => {
  const c = cand('s1', 'b1');
  const changed = verify(mkManifest(c), disk({ 'b.png': H('z') }), c);
  assert.equal(changed.status, 'failed');
  assert.deepEqual(changed.problems.map((p) => [p.code, p.detail]), [['png-changed', 'b.png']]);
  assert.equal(verify(mkManifest(c), disk({ 'a.png': null }), c).problems[0].code, 'png-missing');
});

test('verification: missing expected identity or provenance stays unverified', () => {
  const c = cand('s1', 'b1');
  const noStamp = buildCandidate({ source: src('s1'), bundle: bun('b1'), stamp: null });
  assert.equal(verify(mkManifest(c), disk(), noStamp).status, 'unverified');
  const noGit = buildCandidate({ source: { available: false }, bundle: bun('b1'), stamp: stampOf('s1', 'b1') });
  assert.ok(verify(mkManifest(c), disk(), noGit).problems.some((p) => p.code === 'expected-identity-missing'));
  assert.equal(verify(mkManifest(c), disk(), null).status, 'unverified');
  assert.equal(verify(mkManifest(undefined), disk(), c).status, 'unverified');
  assert.equal(verify(null, disk(), c).status, 'unverified');
});

test('stillCurrent: a stored verified result is only current if a fresh run matches exactly', () => {
  const c = cand('s1', 'b1');
  const stored = verify(mkManifest(c), disk(), c);
  assert.equal(stillCurrent(stored, verify(mkManifest(c), disk(), c)), true);
  assert.equal(stillCurrent(stored, verify(mkManifest(c), disk({ 'a.png': H('z') }), c)), false);
  assert.equal(stillCurrent(stored, verify(mkManifest(c), disk(), cand('s2', 'b1'))), false);
  assert.equal(stillCurrent(stored, verify(mkManifest(c), disk(), cand('s1', 'b2'))), false);
  assert.equal(stillCurrent(stored, null), false);
});

const faces1 = (status) => ({ override: 'Lato', faces: [{ family: 'Lato', weight: '400', status }] });
test('fontBlock records the declared override and whether the Lato faces actually loaded (unused faces may stay unloaded)', () => {
  const reports = { k: { shadcn: { t: { fontFamily: 'Lato, sans-serif' } }, mikui: { t: { fontFamily: 'ui-sans-serif, system-ui' } } } };
  const loaded = { k: { shadcn: { override: 'Lato', faces: [{ family: 'Lato', weight: '400', status: 'loaded' }] }, mikui: { override: '', faces: [] } } };
  const f = fontBlock(reports, loaded);
  assert.deepEqual([f.shadcn.normalized, f.shadcn.loadStatus.loaded, f.shadcn.override.declared], [true, true, true]);
  assert.deepEqual([f.mikui.normalized, f.mikui.loadStatus.loaded], [false, false]);
  const notLoaded = fontBlock(reports, { k: { shadcn: { override: 'Lato', faces: [{ family: 'Lato', weight: '400', status: 'error' }] }, mikui: { faces: [] } } });
  assert.equal(notLoaded.shadcn.normalized, false);
  const partial = fontBlock(reports, { k: { shadcn: { faces: [{ family: 'Lato', status: 'loaded' }, { family: 'Lato', status: 'unloaded' }] }, mikui: { faces: [] } } });
  assert.equal(partial.shadcn.normalized, true);
  // No pane observation at all is never `normalized`, and the gap is recorded rather than dropped.
  const none = fontBlock(reports).shadcn;
  assert.deepEqual([none.loadStatus.loaded, none.loadStatus.missingObservations, none.normalized], [null, ['k'], false]);
  assert.equal(fontBlock(reports, { k: { shadcn: faces1('loaded') } }).shadcn.normalized, true);
  assert.equal(fontBlock(reports, { k: { shadcn: faces1('loaded') } }).mikui.normalized, false, 'a missing mikui pane observation');
  assert.equal(fontBlock({}).shadcn.normalized, null);
});

test('captureJobs expands directions and names RTL files apart; manifest keeps observations per side', () => {
  const shot = { selector: '.x', focus: { idle: 'button' }, height: 420 };
  const jobs = captureJobs(shot, ['light'], [{ name: 'desktop', width: 1280 }], [160], ['ltr', 'rtl']);
  assert.equal(captureFileName('input-group', 'mikui', jobs[0]), 'input-group-mikui-light-desktop-idle-gw160.png');
  assert.equal(captureFileName('input-group', 'mikui', jobs[1]), 'input-group-mikui-light-desktop-idle-gw160-rtl.png');
  const observed = { [`mikui:${captureFileName('input-group', 'mikui', jobs[1])}`]: okReport() };
  const m = buildCaptureManifest({ component: 'input-group', jobs, reference: {}, command: 'c', observed, font: { x: 1 } });
  const rtl = m.pairs.find((p) => p.direction === 'rtl');
  assert.equal(rtl.observed.mikui.ready, true);
  assert.equal(rtl.observed.shadcn, null);
  assert.equal(m.compared, false);
  assert.equal(captureJobs(shot, ['light'], [{ name: 'd', width: 1 }]).length, 1);
});

test('result rows carry a unique scenario key and an aliased focus target adds no duplicate idle rows', () => {
  const t = [
    { name: 'a-inline', component: 'c', mikui: '.x', shadcn: '.y' },
    { name: 'a-ring', component: 'c', mikui: '.x', shadcn: '.y', focusMode: 'ring' },
  ];
  const rep = (v) => ({ mikui: { 'a-inline': { color: v }, 'a-ring': { color: v } }, shadcn: { 'a-inline': { color: v }, 'a-ring': { color: v } } });
  const res = buildResult({
    reports: { 'light-desktop-button': rep('red'), 'light-desktop-ring': rep('red') },
    bounds: {}, targets: t, properties: ['color'], boundsFields: [], knownGaps: {}, unverified: [], reference: {}, command: 'c',
  });
  const keys = res.results.map((r) => r.scenarioKey);
  assert.equal(new Set(keys).size, keys.length);
  assert.equal(res.results.filter((r) => r.target === 'a-ring').length, 1);
  assert.equal(res.results.find((r) => r.target === 'a-ring').state, 'focus-visible');
  assert.equal(res.scenario.groupWidth, 'default');
});

// #276 round 2: real PNG decoding, malformed shapes, incomplete or unstable bundles.
import { deflateSync } from 'node:zlib';
import { decodePng, checkServed, safePairs } from './compare-lib.mjs';

const crcTable = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
const crc = (b) => {
  let c = 0xffffffff;
  for (const x of b) c = crcTable[(c ^ x) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
const chunk = (type, data) => {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, 'latin1');
  const tail = Buffer.alloc(4);
  tail.writeUInt32BE(crc(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, tail]);
};
const makePng = (w, h) => {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const row = Buffer.concat([Buffer.from([0]), Buffer.alloc(w * 4, 255)]);
  const raw = Buffer.concat(Array.from({ length: h }, () => row));
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
};

test('decodePng accepts a real PNG and reports its actual dimensions', () => {
  const r = decodePng(makePng(7, 5));
  assert.deepEqual([r.ok, r.width, r.height], [true, 7, 5]);
});

test('decodePng rejects zero-byte, text, truncated, corrupt-CRC and wrong-data payloads', () => {
  assert.equal(decodePng(Buffer.alloc(0)).ok, false);
  assert.match(decodePng(Buffer.from('this is not a png at all, just text of some length yes')).reason, /signature/);
  const good = makePng(4, 4);
  assert.match(decodePng(good.subarray(0, good.length - 20)).reason, /truncated|IEND/);
  const corrupt = Buffer.from(good);
  corrupt[20] ^= 0xff;
  assert.match(decodePng(corrupt).reason, /CRC/);
  // Valid chunks but image data that does not match the declared size.
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(9, 0);
  ihdr.writeUInt32BE(9, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const lying = Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(Buffer.alloc(10))), chunk('IEND', Buffer.alloc(0))]);
  assert.match(decodePng(lying).reason, /does not match the dimensions/);
});

test('verification decodes each PNG and rejects bogus payloads and wrong dimensions even when digests match', () => {
  const c = cand('s1', 'b1');
  const m = mkManifest(c);
  const info = (map) => (f) => map[f];
  const real = decodePng(makePng(1280, 420));
  assert.equal(verify(m, disk(), c, { pngInfoOf: info({ 'a.png': real, 'b.png': real }) }).status, 'verified');
  const empty = verify(m, disk(), c, { pngInfoOf: info({ 'a.png': decodePng(Buffer.alloc(0)), 'b.png': real }) });
  assert.equal(empty.status, 'failed');
  assert.equal(empty.problems[0].code, 'png-invalid');
  const text = verify(m, disk(), c, { pngInfoOf: info({ 'a.png': real, 'b.png': decodePng(Buffer.from('plain text payload, not an image of any kind')) }) });
  assert.equal(text.status, 'failed');
  assert.equal(text.files.find((f) => f.file === 'b.png').state, 'invalid-png');
  const wrong = verify(m, disk(), c, { pngInfoOf: info({ 'a.png': real, 'b.png': decodePng(makePng(1280, 300)) }) });
  assert.equal(wrong.status, 'failed');
  assert.match(wrong.problems[0].detail, /1280x300, expected 1280x420/);
  assert.equal(wrong.files.find((f) => f.file === 'b.png').height, 300);
});

test('malformed manifest shapes give a structured unverified result without throwing', () => {
  const c = cand('s1', 'b1');
  for (const bad of [{ schema: 'mikui-parity-captures/1', component: 'input-group', pairs: {}, candidate: c }, { schema: 'mikui-parity-captures/1', component: 'input-group', pairs: [null, 5, 'x'], candidate: c }, { schema: 'mikui-parity-captures/1', component: 'input-group', pairs: [goodPair()], candidate: 'nope' }, [], 7, 'text']) {
    const r = verify(bad, disk(), c);
    assert.equal(r.status, 'unverified', JSON.stringify(bad).slice(0, 60));
    assert.ok(r.problems.length > 0);
  }
  assert.deepEqual(safePairs({ pairs: {} }), []);
  assert.deepEqual(safePairs({ pairs: [null, { a: 1 }, 3] }), [{ a: 1 }]);
});

test('an incomplete bundle, unserved or differently served bytes and a changed Tailwind install are never current', () => {
  const full = bun('b1');
  const tool = (digest, complete = true) => ({ digest, complete, tailwind: {}, shadcnSourceCssSha256: 'x', node: 'v' });
  const stamp = { ...stampOf('s1', 'b1'), tooling: tool('t1') };
  const ok = { stamp, source: src('s1'), bundle: full, tooling: tool('t1'), served: { checked: true, mismatched: [], notServed: [] } };
  assert.equal(evidenceStatus(ok).evidence, 'current');
  const missingFont = { ...full, missing: ['fonts/lato/Lato-Bold.ttf'] };
  const m1 = evidenceStatus({ ...ok, bundle: missingFont });
  assert.equal(m1.evidence, 'unknown');
  assert.match(m1.reason, /Lato-Bold/);
  assert.equal(evidenceStatus({ ...ok, served: { checked: true, mismatched: ['pkg/shadcn_parity_bg.wasm'], notServed: [] } }).evidence, 'stale');
  assert.equal(evidenceStatus({ ...ok, served: { checked: true, mismatched: [], notServed: ['dist/shadcn.css'] } }).evidence, 'unknown');
  assert.equal(evidenceStatus({ ...ok, tooling: tool('t2') }).evidence, 'stale');
  assert.equal(evidenceStatus({ ...ok, tooling: tool('t1', false) }).evidence, 'unknown');
  // A candidate that never compared served bytes cannot verify captures.
  const unchecked = buildCandidate({ source: src('s1'), bundle: bun('b1'), stamp: stampOf('s1', 'b1') });
  assert.ok(verify(mkManifest(unchecked), disk(), unchecked).problems.some((p) => p.code === 'served-not-checked'));
});

test('checkServed compares served digests with the hashed bundle and flags files never requested', () => {
  const files = { 'a.js': 'h1', 'b.css': 'h2', 'c.wasm': 'h3' };
  const served = { '/a.js': new Set(['h1']), '/b.css': new Set(['h2', 'other']) };
  const r = checkServed(files, served);
  assert.deepEqual(r.mismatched, ['b.css']);
  assert.deepEqual(r.notServed, ['c.wasm']);
});

import { KNOWN_GAPS as KG, CANDIDATE_DEPENDENT_GAPS as CDG, OUTLINE_GAP_KEYS as OGK, KNOWN_GAP_VALUE_SCOPES as KGVS } from './known-gaps.mjs';

test('the #1150 outline gaps are plain, value-scoped, stale-checked known gaps (not candidate-dependent)', () => {
  assert.equal(OGK.length, 6);
  assert.deepEqual(CDG, []);
  for (const key of OGK) {
    assert.match(KG[key], /forced-colors/);
    assert.equal(Object.hasOwn(KGVS[key], 'requiresCandidate'), false, key);
    // Absent is stale even without a stamped candidate; the scoped value is known without one.
    assert.deepEqual(partitionFindings([], { [key]: KG[key] }, new Set(), KGVS, {}).staleKeys, [key]);
    const [target, property] = key.split('/');
    const known = { target, property, combo: 'light-desktop-input', theme: 'light', mikui: KGVS[key].mikui[0], shadcn: Array.isArray(KGVS[key].shadcn) ? KGVS[key].shadcn[0] : KGVS[key].shadcn.light[0] };
    assert.equal(partitionFindings([known], { [key]: KG[key] }, new Set(), KGVS, {}).known.length, 1, key);
    assert.equal(partitionFindings([{ ...known, mikui: 'dashed' }], { [key]: KG[key] }, new Set(), KGVS, {}).unknown.length, 1, key);
  }
});

import { candidateOptionalKeys, isStampedCandidate } from './compare-lib.mjs';
import { CANDIDATE_PRODUCTION_TREES as CPT } from './known-gaps.mjs';

test('candidate-dependent gaps are required only on a finished, checked, current stamped candidate', () => {
  const listed = Object.keys(CPT)[0];
  const keys = [...OGK];
  const full = (over = {}) => ({
    evidence: 'current',
    build: { sourceDigest: 's', bundleDigest: 'b' },
    served: { checked: true, mismatched: [], notServed: [] },
    source: { production: { tree: listed, dirty: false } },
    ...over,
  });
  const all = Object.fromEntries(keys.map((k) => [k, KG[k]]));
  // Stamped candidate: nothing may be absent, so the missing rows are stale there...
  const required = candidateOptionalKeys(full(), keys, CPT);
  assert.equal(required.size, 0);
  assert.deepEqual(partitionFindings([], all, required).staleKeys.sort(), [...keys].sort());
  assert.equal(isStampedCandidate(full(), CPT), true);
  // ...while the base tree, an unlisted tree, a dirty overlay, no candidate and every kind of
  // unverified evidence stay tolerant AND never bless the exception values.
  const unverified = [
    full({ source: { production: { tree: '0'.repeat(40), dirty: false } } }),
    full({ source: { production: { tree: listed, dirty: true } } }),
    full({ evidence: 'stale' }),
    full({ evidence: 'unknown' }),
    full({ build: null }),
    full({ served: { checked: false } }),
    full({ served: { checked: true, mismatched: ['pkg/a.wasm'], notServed: [] } }),
    full({ served: { checked: true, mismatched: [], notServed: ['dist/shadcn.css'] } }),
    full({ served: { checked: true } }),
    null,
    {},
  ];
  for (const candidate of unverified) {
    assert.equal(isStampedCandidate(candidate, CPT), false, JSON.stringify(candidate));
    const optional = candidateOptionalKeys(candidate, keys, CPT);
    assert.equal(optional.size, keys.length);
    assert.deepEqual(partitionFindings([], all, optional).staleKeys, []);
  }
  // Both stamped candidates are listed with their full SHAs.
  assert.ok(Object.values(CPT).every((sha) => /^[0-9a-f]{40}$/.test(sha)));
});

test('buildCandidate never turns an unchecked or malformed served record into checked evidence', () => {
  const base = { source: src('s1'), bundle: bun('b1'), stamp: stampOf('s1', 'b1') };
  const unchecked = buildCandidate({ ...base, served: { checked: false, mismatched: [], notServed: [] } });
  assert.deepEqual(unchecked.served, { checked: false });
  assert.equal(unchecked.evidence, 'unknown');
  const malformed = buildCandidate({ ...base, served: { mismatched: 'x', notServed: [] } });
  assert.equal(malformed.evidence, 'unknown');
  const good = buildCandidate({ ...base, served: { checked: true, mismatched: [], notServed: [] } });
  assert.deepEqual([good.evidence, good.served.checked], ['current', true]);
});

// #276 round 3 (Sol on 514482ca): verified needs a clean served-byte check, strict PNG and font
// observations, and the forced-colors exceptions scoped to measured values.
import { inValueScope, fontFromObserved } from './compare-lib.mjs';
import { KNOWN_GAP_VALUE_SCOPES as VS } from './known-gaps.mjs';

test('a verified verdict needs a completed, clean served-byte check', () => {
  const c = cand('s1', 'b1');
  assert.equal(verify(mkManifest(c), disk(), c).status, 'verified');
  const { served, ...rest } = c;
  const noServed = verify(mkManifest(rest), disk(), c);
  assert.equal(noServed.status, 'unverified');
  assert.ok(noServed.problems.some((p) => p.code === 'served-not-checked'));
  const dirty = verify(mkManifest({ ...c, served: { checked: true, mismatched: ['pkg/a.wasm'], notServed: ['dist/shadcn.css'] } }), disk(), c);
  assert.equal(dirty.status, 'unverified');
  assert.ok(dirty.problems.some((p) => p.code === 'served-bytes-unclean'));
});

test('decodePng rejects an illegal scanline filter even when every CRC is correct', () => {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(2, 0);
  ihdr.writeUInt32BE(2, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const row = (filter) => Buffer.concat([Buffer.from([filter]), Buffer.alloc(8, 255)]);
  const png = (raw) => Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
  assert.equal(decodePng(png(Buffer.concat([row(0), row(4)]))).ok, true);
  const bad = decodePng(png(Buffer.concat([row(0), row(5)])));
  assert.equal(bad.ok, false);
  assert.match(bad.reason, /illegal filter type 5/);
});

test('malformed font observations give a structured problem, never a throw', () => {
  const pair = { direction: 'ltr', state: 'idle', viewport: { width: 1280, height: 420 }, groupWidth: null };
  for (const fonts of [{ declared: 'Lato', faces: [null] }, { faces: [1] }, { faces: 'x' }, { faces: [{ family: 5, status: 'loaded' }] }, null]) {
    const problems = checkShotReport(okReport({ fonts }), pair);
    assert.ok(problems.some((p) => /font/.test(p)), JSON.stringify(fonts));
  }
  assert.equal(fontFromObserved(okReport({ fonts: { faces: [null] } })), null);
  // Missing computed editor family, or an empty face list while declaring Lato, is not evidence.
  assert.match(checkShotReport(okReport({ editorFamily: undefined }), pair).join(), /font-family/);
  assert.match(checkShotReport(okReport({ fonts: { declared: 'Lato', faces: [] } }), pair).join(), /no Lato face loaded/);
  // A pinned-default page with no @font-face is a legitimate observation.
  assert.deepEqual(checkShotReport(okReport({ editorFamily: 'ui-sans-serif, system-ui', fonts: { declared: 'ui-sans-serif', faces: [] } }), pair), []);
  // Wild shapes are caught rather than thrown.
  assert.match(checkShotReport({ viewport: 5, group: 'x', direction: null, placement: [], focus: 3, fonts: 7 }, pair).join(), /./);
});

test('the six forced-colors gaps are known only at their measured values and theme, whatever the candidate context', () => {
  const key = 'input-group-textarea-control/outlineStyle';
  const colorKey = 'input-group-textarea-control/outlineColor';
  const f = (property, mikui, shadcn, theme = 'light') => ({ target: 'input-group-textarea-control', property, mikui, shadcn, theme });
  const yes = { candidate: true };
  assert.equal(inValueScope(key, f('outlineStyle', 'solid', 'none'), VS, yes), true);
  assert.equal(inValueScope(key, f('outlineStyle', 'dashed', 'none'), VS, yes), false);
  // The scope no longer depends on a stamped candidate (#1150 is the code under test): the measured values are known on any tree.
  assert.equal(inValueScope(key, f('outlineStyle', 'solid', 'none'), VS), true);
  assert.equal(inValueScope(key, f('outlineStyle', 'solid', 'none'), VS, { candidate: false }), true);
  assert.equal(inValueScope(key, f('outlineStyle', 'dashed', 'none'), VS, { candidate: false }), false);
  // Theme: the light row may not accept the dark reference colour, and vice versa.
  const light = 'oklab(0.708 0 0 / 0.5)';
  const dark = 'oklab(0.556 0 0 / 0.5)';
  const clear = 'rgba(0, 0, 0, 0)';
  assert.equal(inValueScope(colorKey, f('outlineColor', clear, light, 'light'), VS, yes), true);
  assert.equal(inValueScope(colorKey, f('outlineColor', clear, dark, 'light'), VS, yes), false);
  assert.equal(inValueScope(colorKey, f('outlineColor', clear, dark, 'dark'), VS, yes), true);
  assert.equal(inValueScope(colorKey, f('outlineColor', clear, light, 'dark'), VS, yes), false);
  assert.equal(inValueScope(colorKey, { ...f('outlineColor', clear, light), theme: undefined }, VS, yes), false);
  // partitionFindings classifies from the combo's theme and the candidate context.
  const known = { [colorKey]: KG[colorKey] };
  const row = (combo, shadcn) => ({ combo, target: 'input-group-textarea-control', property: 'outlineColor', mikui: clear, shadcn });
  const part = (findings, ctx) => partitionFindings(findings, known, new Set(), VS, ctx);
  assert.equal(part([row('light-desktop-input-group', light)], yes).known.length, 1);
  assert.equal(part([row('light-desktop-input-group', dark)], yes).unknown.length, 1);
  assert.equal(part([row('light-desktop-input-group', light)], { candidate: false }).known.length, 1);
  assert.equal(part([row('light-desktop-input-group', dark)], { candidate: false }).unknown.length, 1);
  // Result rows agree with the CLI classification.
  const t = [{ name: 'input-group-textarea-control', component: 'input-group', mikui: '.x', shadcn: '.y' }];
  const res = (combo, a, b, scopeContext) => buildResult({ scopeContext, valueScopes: VS, knownGaps: known, reports: { [combo]: { mikui: { 'input-group-textarea-control': { outlineColor: a } }, shadcn: { 'input-group-textarea-control': { outlineColor: b } } } }, bounds: {}, targets: t, properties: ['outlineColor'], boundsFields: [], unverified: [], reference: {}, command: 'c' }).results[0];
  assert.equal(res('light-desktop-button', clear, light, yes).known, true);
  assert.equal(res('light-desktop-button', clear, dark, yes).known, false);
  assert.equal(res('light-desktop-button', clear, light, { candidate: false }).known, true);
  assert.equal(res('light-desktop-button', clear, dark, { candidate: false }).known, false);
  assert.equal(partitionFindings([], known, new Set(), VS, yes).staleKeys.length, 1);
});

// #276: requested direction / group-width scenarios for the measured (computed + bounds) comparison.
import { scenarioOf, buildScenarios, comboKey, scenarioSupport, knownGapsFor, partitionByScenario } from './compare-lib.mjs';

test('scenario ids: the default keeps legacy combo keys, others are explicit and round-trip', () => {
  assert.deepEqual(buildScenarios().map((s) => s.id), ['default']);
  assert.deepEqual(buildScenarios(['ltr'], []).map((s) => s.id), ['default']);
  assert.deepEqual(buildScenarios(['ltr', 'rtl'], [160, 320]).map((s) => s.id), ['ltr-gw160', 'ltr-gw320', 'rtl-gw160', 'rtl-gw320']);
  assert.deepEqual(buildScenarios(['rtl'], []).map((s) => s.id), ['rtl']);
  assert.deepEqual(buildScenarios([], [240]).map((s) => s.id), ['ltr-gw240']);
  const def = scenarioOf();
  assert.equal(comboKey('dark', 'narrow', 'input-group', def), 'dark-narrow-input-group');
  for (const sc of buildScenarios(['ltr', 'rtl'], [null, 160])) {
    const parsed = parseCombo(comboKey('light', 'desktop', 'input-group', sc));
    assert.deepEqual([parsed.theme, parsed.viewport, parsed.focusMode], ['light', 'desktop', 'input-group']);
    assert.deepEqual(parsed.scenario, sc);
  }
});

test('unsupported component/flag combinations are explicit', () => {
  const rtl = buildScenarios(['rtl'], []);
  assert.equal(scenarioSupport('input-group', rtl).ok, true);
  assert.equal(scenarioSupport('button', buildScenarios([], [160])).ok, false);
  assert.match(scenarioSupport('button', rtl).message, /not supported for component "button"; supported components: input-group/);
  assert.match(scenarioSupport(null, rtl).message, /the full matrix/);
  assert.equal(scenarioSupport('button', buildScenarios()).ok, true);
  assert.equal(scenarioSupport(null, buildScenarios()).ok, true);
});

test('default/LTR known gaps never bless RTL or narrow results', () => {
  const target = 'input-group-inline';
  const known = { [`${target}/bounds.width`]: 'macOS text advance' };
  const f = (combo) => ({ combo, target, property: 'bounds.width', mikui: '1', shadcn: '2' });
  const findings = [f('light-desktop-input-group'), f('light-desktop-input-group@rtl'), f('light-desktop-input-group@ltr-gw160')];
  const scenarios = buildScenarios(['ltr', 'rtl'], [null, 160]);
  const part = partitionByScenario(findings, { scenarios, defaultGaps: known });
  assert.deepEqual(part.known.map((x) => x.combo), ['light-desktop-input-group']);
  assert.deepEqual(part.unknown.map((x) => x.combo).sort(), ['light-desktop-input-group@ltr-gw160', 'light-desktop-input-group@rtl']);
  // An explicit per-scenario map is the only way to classify a non-default gap, and is keyed to that scenario.
  assert.deepEqual(knownGapsFor(scenarioOf('rtl'), known, {}), {});
  const withRtl = partitionByScenario(findings, { scenarios, defaultGaps: known, scenarioGaps: { rtl: known } });
  assert.deepEqual(withRtl.known.map((x) => x.combo).sort(), ['light-desktop-input-group', 'light-desktop-input-group@rtl']);
  // Stale: default entries are judged only for the default scenario and only when staleCheck is on.
  assert.deepEqual(partitionByScenario([], { scenarios: [scenarioOf()], defaultGaps: known }).staleKeys, [`${target}/bounds.width`]);
  assert.deepEqual(partitionByScenario([], { scenarios: [scenarioOf()], defaultGaps: known, staleCheck: false }).staleKeys, []);
  assert.deepEqual(partitionByScenario([], { scenarios: [scenarioOf('rtl')], defaultGaps: known }).staleKeys, []);
});

test('result rows carry the requested scenario and only default rows use the legacy known-gaps map', () => {
  const t = [{ name: 'input-group-inline', component: 'input-group', mikui: '.x', shadcn: '.y' }];
  const known = { 'input-group-inline/bounds.width': 'legacy' };
  const mk = (combo) => ({ [combo]: { mikui: { 'input-group-inline': { x: 0, y: 0, width: 1, height: 1 } }, shadcn: { 'input-group-inline': { x: 0, y: 0, width: 2, height: 1 } } } });
  const scenarios = buildScenarios(['ltr', 'rtl'], [160]);
  const res = buildResult({
    scenarios, knownGaps: known, reports: {}, targets: t, properties: [], unverified: [], reference: {}, command: 'c',
    bounds: { ...mk('light-desktop-input-group@ltr-gw160'), ...mk('light-desktop-input-group@rtl-gw160') }, boundsFields: ['width'],
  });
  const rows = res.results.filter((r) => r.property === 'bounds.width');
  const by = Object.fromEntries(rows.map((r) => [r.direction, r]));
  assert.equal(by.ltr.groupWidth, 160);
  assert.equal(by.rtl.groupWidth, 160);
  assert.notEqual(by.ltr.scenarioKey, by.rtl.scenarioKey);
  assert.match(by.rtl.scenarioKey, /\/rtl\/gw160\//);
  assert.equal(by.ltr.known, false);
  assert.equal(by.rtl.known, false);
  assert.deepEqual(res.scenarios.map((s) => s.id), ['ltr-gw160', 'rtl-gw160']);
  assert.ok(res.scenarios.every((s) => /never reused/.test(s.knownGaps)));
});

// #276 round 4 (Sol on 8483da17): typed served arrays, strict PNG formats, selected-target fonts,
// recorded run outcome, and no stale output after a failed invocation.
import { servedProblem, commandLine, deriveUnverified, incompleteResult, supersede, FACE_STATUSES, evidenceStatus as evStatus } from './compare-lib.mjs';
import { mkdtempSync, writeFileSync as wf, readFileSync, readdirSync, existsSync as ex, rmSync as rm } from 'node:fs';
import { tmpdir as td } from 'node:os';
import { join as j } from 'node:path';

test('a malformed served record never verifies and never throws', () => {
  for (const served of [{ checked: true }, { checked: true, mismatched: [{}], notServed: [{}] }, { checked: true, mismatched: 'x', notServed: [] }, { checked: true, mismatched: [], notServed: 'y' }, { checked: true, mismatched: [1], notServed: [] }, { checked: 'true', mismatched: [], notServed: [] }, { checked: true, mismatched: ['a'], notServed: [] }, null, undefined, 7]) {
    assert.ok(servedProblem(served), JSON.stringify(served));
    const c = { ...cand('s1', 'b1'), served };
    const v = verify(mkManifest(c), disk(), cand('s1', 'b1'));
    assert.notEqual(v.status, 'verified', JSON.stringify(served));
    assert.ok(v.problems.some((p) => /^served-/.test(p.code)));
    assert.equal(verifyCaptureManifest(mkManifest(c), { digestOf: disk(), current: cand('s1', 'b1') }).ok, false);
  }
  assert.equal(servedProblem({ checked: true, mismatched: [], notServed: [] }), null);
  // The runtime side is typed too: a malformed record is unknown evidence, not a TypeError.
  assert.equal(evStatus({ stamp: stampOf('s1', 'b1'), source: src('s1'), bundle: bun('b1'), served: { mismatched: 'x' } }).evidence, 'unknown');
});

test('decodePng rejects unsupported PNG formats even with valid CRCs', () => {
  const png = (mutate, raw = Buffer.concat([Buffer.from([0]), Buffer.alloc(4, 255)])) => {
    const ihdr = Buffer.alloc(13);
    ihdr.writeUInt32BE(1, 0);
    ihdr.writeUInt32BE(1, 4);
    ihdr[8] = 8;
    ihdr[9] = 6;
    mutate(ihdr);
    return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
  };
  assert.equal(decodePng(png(() => {})).ok, true);
  const bad = (name, buf, re) => { const r = decodePng(buf); assert.equal(r.ok, false, name); assert.match(r.reason, re, name); };
  bad('color type 7', png((h) => { h[9] = 7; }, Buffer.from([0, 0])), /unsupported PNG encoding \(color type 7/);
  bad('depth 3', png((h) => { h[8] = 3; }), /unsupported PNG encoding/);
  bad('rgb depth 4', png((h) => { h[9] = 2; h[8] = 4; }), /unsupported PNG encoding/);
  bad('compression', png((h) => { h[10] = 1; }), /compression\/filter method \(1\/0\)/);
  bad('filter method', png((h) => { h[11] = 1; }), /compression\/filter method \(0\/1\)/);
  bad('interlace 2', png((h) => { h[12] = 2; }), /interlace method 2/);
  bad('interlaced', png((h) => { h[12] = 1; }, Buffer.concat([Buffer.from([0]), Buffer.alloc(4, 255)])), /interlace method 1/);
  bad('extra data', png(() => {}, Buffer.concat([Buffer.from([0]), Buffer.alloc(4, 255), Buffer.from([0])])), /length does not match/);
  bad('indexed', png((h) => { h[9] = 3; h[8] = 8; }, Buffer.from([0, 0])), /unsupported PNG encoding/);
});

test('font summary follows the selected targets and rejects unknown face statuses', () => {
  const rep = (target, family) => ({ mikui: { [target]: { fontFamily: family } }, shadcn: { [target]: { fontFamily: family } } });
  const lato = 'Lato, sans-serif';
  const faces = (status) => ({ override: lato, faces: [{ family: 'Lato', weight: '400', status }] });
  const fr = (status) => ({ mikui: faces(status), shadcn: faces(status) });
  const sel = [{ name: 'editor' }];
  // A Lato card alongside a system-ui editor: the selected editor decides, not the first target.
  const mixed = { c: { mikui: { card: { fontFamily: lato }, editor: { fontFamily: 'system-ui' } }, shadcn: { card: { fontFamily: lato }, editor: { fontFamily: 'system-ui' } } } };
  assert.equal(fontBlock(mixed, { c: fr('loaded') }, sel).mikui.normalized, false);
  assert.equal(fontBlock(mixed, { c: fr('loaded') }, [{ name: 'card' }]).mikui.normalized, true);
  // Scenarios that disagree on the selected family are reported as mixed and not normalized.
  const two = { a: rep('editor', lato), 'b@rtl': rep('editor', 'system-ui') };
  const b = fontBlock(two, { a: fr('loaded'), 'b@rtl': fr('loaded') }, sel).mikui;
  assert.deepEqual([b.mixed, b.normalized], [true, false]);
  // Every observation must be loaded and well-typed.
  assert.equal(fontBlock({ a: rep('editor', lato), b: rep('editor', lato) }, { a: fr('loaded'), b: fr('loading') }, sel).mikui.normalized, false);
  // A combo whose pane observation is missing blocks normalization.
  assert.equal(fontBlock({ a: rep('editor', lato), b: rep('editor', lato) }, { a: fr('loaded') }, sel).mikui.normalized, false);
  const weird = fontBlock({ a: rep('editor', lato) }, { a: fr('bogus') }, sel).mikui;
  assert.deepEqual([weird.normalized, weird.loadStatus.invalid], [false, true]);
  assert.ok(!FACE_STATUSES.includes('bogus'));
  assert.equal(fontBlock({ a: rep('editor', lato) }, { a: { faces: [null] } }, sel).mikui.normalized, false);
});

test('the result records the actual command, outcome, stale keys and derives RTL coverage from measurement', () => {
  assert.equal(commandLine({ component: 'input-group', reportPath: 'r.json', themeArg: 'light', directions: ['rtl', 'rtl'], groupWidths: [160, 240], outDir: 'o' }), 'node examples/shadcn-parity/compare-computed-styles.mjs --component input-group --theme light --direction rtl --group-width 160 --group-width 240 --out-dir o --report r.json');
  assert.equal(commandLine({ reportPath: 'r.json' }), 'node examples/shadcn-parity/compare-computed-styles.mjs --report r.json');
  const entries = [{ component: 'input-group', backend: 'dom', state: 'rtl', reason: 'x' }, { component: 'button', backend: 'dom', state: 'rtl', reason: 'y' }, { component: 'input-group', backend: 'native-wgpu', state: 'all', reason: 'z' }];
  const both = ['light', 'dark'];
  const only = (sc, mt) => deriveUnverified(entries, { scenarios: sc, measuredThemes: mt, allThemes: both }).map((u) => `${u.component}/${u.backend}/${u.state}`);
  assert.deepEqual(only(buildScenarios(['rtl'], []), both), ['button/dom/rtl', 'input-group/native-wgpu/all']);
  assert.deepEqual(only(buildScenarios(), both), ['input-group/dom/rtl', 'button/dom/rtl', 'input-group/native-wgpu/all']);
  const partial = deriveUnverified(entries, { scenarios: buildScenarios(['rtl'], []), measuredThemes: ['light'], allThemes: both });
  assert.match(partial[0].reason, /only in the light theme/);
  const res = buildResult({ run: { outcome: 'stale-known-gaps', exitCode: 1, newMismatches: 0, staleKeys: ['a/b'] }, scenarios: buildScenarios(['rtl'], []), knownGaps: {}, reports: {}, bounds: {}, targets: [], properties: [], boundsFields: [], unverified: [], reference: {}, command: 'node x --direction rtl' });
  assert.deepEqual([res.run.outcome, res.run.exitCode, res.run.staleKeys], ['stale-known-gaps', 1, ['a/b']]);
  assert.match(res.command, /--direction rtl/);
});

test('a failed invocation leaves an explicit incomplete marker, and older output is moved aside, not left passing', () => {
  const dir = mkdtempSync(j(td(), 'parity-run-'));
  try {
    const report = j(dir, 'result.json');
    wf(report, JSON.stringify({ schema: 'mikui-parity-result/1', summary: { measured: 9, gap: 0 }, results: [{ status: 'pass' }] }));
    const moved = supersede(report);
    assert.ok(moved && /result\.json\.superseded-/.test(moved));
    assert.equal(ex(report), false);
    assert.equal(JSON.parse(readFileSync(moved, 'utf8')).summary.measured, 9, 'history preserved');
    const marker = incompleteResult({ component: 'input-group', command: 'node x' });
    assert.deepEqual([marker.run.outcome, marker.run.exitCode, marker.summary.measured, marker.results.length, marker.candidate], ['incomplete', null, 0, 0, null]);
    // A second supersede never overwrites the first.
    wf(report, '{}');
    const again = supersede(report);
    assert.notEqual(again, moved);
    assert.equal(readdirSync(dir).filter((n) => n.includes('superseded')).length, 2);
    assert.equal(supersede(j(dir, 'missing.json')), null);
    // Captures move into a sibling directory.
    wf(j(dir, 'a.png'), 'x');
    const into = supersede(j(dir, 'a.png'), j(dir, 'superseded'));
    assert.ok(ex(into) && !ex(j(dir, 'a.png')));
  } finally {
    rm(dir, { recursive: true, force: true });
  }
});

// #276: pin-faithful Latin reference font mode (Geist v1.10.0), reference pane only.
import { REFERENCE_FONTS, referenceFontIdentity, sha256 as sha } from './provenance.mjs';
import { readFileSync as rf } from 'node:fs';
import { fileURLToPath as fup } from 'node:url';

test('the staged Geist files are exactly the pinned v1.10.0 bytes and a change is reported, not substituted', () => {
  const id = referenceFontIdentity(undefined, 'geist');
  assert.equal(id.ok, true, id.problems.join('; '));
  assert.equal(REFERENCE_FONTS.geist.files['fonts/geist/Geist-Regular.woff2'], '67134cb0365180315035d6495c16472aba5131a1199d45f3a269145212bf046e');
  assert.deepEqual(Object.keys(REFERENCE_FONTS.geist.files).map((f) => f.split('-')[1]), ['Regular.woff2', 'Medium.woff2', 'SemiBold.woff2', 'Bold.woff2']);
  const dir = mkdtempSync(j(td(), 'geist-'));
  try {
    const bad = referenceFontIdentity(dir, 'geist');
    assert.equal(bad.ok, false);
    assert.ok(bad.problems.some((p) => /missing/.test(p)));
    assert.equal(referenceFontIdentity(undefined, 'nope').ok, false);
    assert.equal(referenceFontIdentity(undefined, 'lato').ok, true);
  } finally {
    rm(dir, { recursive: true, force: true });
  }
  const here = fup(new URL('.', import.meta.url));
  const css = rf(j(here, 'fonts/geist/geist.css'), 'utf8');
  for (const w of [400, 500, 600, 700]) assert.match(css, new RegExp(`font-weight: ${w};`));
  assert.match(rf(j(here, 'fonts/geist/OFL.txt'), 'utf8'), /SIL OPEN FONT LICENSE/i);
  // Opt-in only: the reference page loads Geist solely under ?refFont=geist, and the product page never.
  const shadcn = rf(j(here, 'shadcn.html'), 'utf8');
  assert.match(shadcn, /get\('refFont'\) === 'geist'/);
  assert.doesNotMatch(rf(j(here, 'mikui.html'), 'utf8'), /geist/i);
  assert.doesNotMatch(rf(j(here, 'tokens.css'), 'utf8'), /geist/i);
});

test('geist mode is labelled pin-faithful, never normalized, and the product stays Lato', () => {
  const lato = 'Lato, sans-serif';
  const geist = 'Geist, ui-sans-serif, system-ui, sans-serif';
  const reports = { a: { mikui: { e: { fontFamily: lato } }, shadcn: { e: { fontFamily: geist } } } };
  const faces = (family, status = 'loaded') => ({ override: family, faces: [{ family, weight: '400', status }] });
  const fr = { a: { mikui: faces('Lato'), shadcn: faces('Geist') } };
  const b = fontBlock(reports, fr, [{ name: 'e' }], 'geist');
  assert.deepEqual([b.shadcn.mode, b.shadcn.pinFaithful, b.shadcn.normalized], ['pin-faithful-latin', true, false]);
  assert.deepEqual([b.mikui.mode, b.mikui.normalized, b.mikui.pinFaithful], ['normalized-lato', true, null]);
  // Geist declared but not loaded, or a fallback family: not pin-faithful.
  assert.equal(fontBlock(reports, { a: { mikui: faces('Lato'), shadcn: faces('Geist', 'error') } }, [{ name: 'e' }], 'geist').shadcn.pinFaithful, false);
  const fallback = { a: { mikui: reports.a.mikui, shadcn: { e: { fontFamily: 'system-ui' } } } };
  assert.equal(fontBlock(fallback, fr, [{ name: 'e' }], 'geist').shadcn.pinFaithful, false);
  // Default mode is unchanged: the Lato pane stays the labelled normalization diagnostic.
  const dflt = fontBlock({ a: rep2(lato) }, { a: { mikui: faces('Lato'), shadcn: faces('Lato') } }, [{ name: 'e' }]);
  assert.deepEqual([dflt.shadcn.mode, dflt.shadcn.normalized, dflt.shadcn.pinFaithful], ['normalized-lato', true, null]);
  assert.equal(buildResult({ referenceFont: 'geist', scenarios: buildScenarios(), knownGaps: {}, reports: {}, bounds: {}, targets: [], properties: [], boundsFields: [], unverified: [], reference: {}, command: 'c' }).font.referenceFont, 'geist');
  assert.match(commandLine({ component: 'input-group', referenceFont: 'geist', reportPath: 'r.json' }), /--reference-font geist/);
  assert.doesNotMatch(commandLine({ component: 'input-group', reportPath: 'r.json' }), /reference-font/);
  function rep2(f) { return { mikui: { e: { fontFamily: f } }, shadcn: { e: { fontFamily: f } } }; }
});

test('a capture page must really use the expected reference face', () => {
  const pair = { direction: 'ltr', state: 'idle', viewport: { width: 1280, height: 420 }, groupWidth: null };
  const geist = (status, family = 'Geist, system-ui') => okReport({ editorFamily: family, fonts: { declared: family, faces: [{ family: 'Geist', weight: '400', status }] } });
  assert.deepEqual(checkShotReport(geist('loaded'), pair, { expectFamily: 'Geist' }), []);
  assert.match(checkShotReport(geist('error'), pair, { expectFamily: 'Geist' }).join(), /no Geist face loaded/);
  assert.match(checkShotReport(geist('loaded', 'Lato, sans-serif'), pair, { expectFamily: 'Geist' }).join(), /to resolve to Geist, got Lato/);
  assert.match(checkShotReport(okReport({ editorFamily: 'system-ui', fonts: { faces: [] } }), pair, { expectFamily: 'Geist' }).join(), /to resolve to Geist/);
  const m = buildCaptureManifest({ component: 'input-group', jobs: [], reference: { pin: 'p' }, command: 'c', referenceFont: { mode: 'geist', family: 'Geist', release: 'vercel/geist-font v1.10.0', files: {} } });
  assert.equal(m.reference.font.mode, 'geist');
  assert.equal(m.font.mode, 'pin-faithful-latin');
  assert.equal(buildCaptureManifest({ component: 'x', jobs: [], reference: {}, command: 'c' }).font.mode, 'normalized-lato');
});

test('decodePng supports only the producer contract (8-bit RGB/RGBA, non-interlaced) and rejects indexed input', () => {
  const png = (color, depth, raw, { plte = null, plteAfterIdat = false } = {}) => {
    const ihdr = Buffer.alloc(13);
    ihdr.writeUInt32BE(2, 0);
    ihdr.writeUInt32BE(1, 4);
    ihdr[8] = depth;
    ihdr[9] = color;
    const idat = chunk('IDAT', deflateSync(raw));
    const chunks = [chunk('IHDR', ihdr)];
    if (plte && !plteAfterIdat) chunks.push(chunk('PLTE', plte));
    chunks.push(idat);
    if (plte && plteAfterIdat) chunks.push(chunk('PLTE', plte));
    chunks.push(chunk('IEND', Buffer.alloc(0)));
    return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), ...chunks]);
  };
  const rgb = Buffer.concat([Buffer.from([0]), Buffer.alloc(6, 255)]);
  const rgba = Buffer.concat([Buffer.from([0]), Buffer.alloc(8, 255)]);
  assert.equal(decodePng(png(2, 8, rgb)).ok, true);
  assert.equal(decodePng(png(6, 8, rgba)).ok, true);
  // Sol's two invalid indexed examples: PLTE after IDAT, and a pixel index beyond a one-entry palette.
  const afterIdat = decodePng(png(3, 8, Buffer.from([0, 0, 0]), { plte: Buffer.from([1, 2, 3]), plteAfterIdat: true }));
  assert.equal(afterIdat.ok, false);
  assert.match(afterIdat.reason, /PLTE after IDAT|unsupported PNG encoding/);
  const outOfRange = decodePng(png(3, 8, Buffer.from([0, 0, 1]), { plte: Buffer.from([1, 2, 3]) }));
  assert.equal(outOfRange.ok, false);
  assert.match(outOfRange.reason, /unsupported PNG encoding/);
  // Valid indexed, grayscale, 16-bit and interlaced files are unsupported too, not guessed at.
  for (const [name, bytes] of [['valid indexed', png(3, 8, Buffer.from([0, 0, 0]), { plte: Buffer.from([1, 2, 3]) })], ['grayscale', png(0, 8, Buffer.from([0, 0, 0]))], ['16-bit rgb', png(2, 16, Buffer.concat([Buffer.from([0]), Buffer.alloc(12)]))]]) {
    assert.match(decodePng(bytes).reason, /unsupported PNG encoding/, name);
  }
});

test('page font observations with an unknown face status are rejected beside a loaded face', () => {
  const pair = { direction: 'ltr', state: 'idle', viewport: { width: 1280, height: 420 }, groupWidth: null };
  const faces = [{ family: 'Lato', weight: '400', status: 'loaded' }, { family: 'Lato', weight: '700', status: 'bogus' }];
  const r = okReport({ fonts: { declared: 'Lato', faces } });
  assert.equal(fontFromObserved(r), null);
  assert.match(checkShotReport(r, pair).join(), /well-formed font faces/);
});

// #276 round 6 (Sol on 3d564c33): explicit boolean proof, exact Geist/Lato resolution, offline mode agreement.
test('served proof must say checked: true; other values are never promoted to current evidence', () => {
  const base = { source: src('s1'), bundle: bun('b1'), stamp: stampOf('s1', 'b1') };
  for (const checked of ['false', 'true', null, undefined, 0, 1, 'yes']) {
    const c = buildCandidate({ ...base, served: { checked, mismatched: [], notServed: [] } });
    assert.deepEqual(c.served, { checked: false }, String(checked));
    assert.notEqual(c.evidence, 'current', String(checked));
    const listed = { ...c, build: { sourceDigest: 's', bundleDigest: 'b' }, source: { production: { tree: Object.keys(CPT)[0], dirty: false } } };
    assert.equal(isStampedCandidate(listed, CPT), false, String(checked));
  }
  const ok = buildCandidate({ ...base, served: { checked: true, mismatched: [], notServed: [] } });
  assert.deepEqual([ok.evidence, ok.served.checked], ['current', true]);
});

test('geist reference mode: exact resolved family and a face with that exact name, never a look-alike or a Lato pair', () => {
  const lato = 'Lato, sans-serif';
  const face = (family, status = 'loaded') => ({ family, weight: '400', status });
  const rep = (shadcnFamily, shadcnFaces) => ({
    c: { mikui: { e: { fontFamily: lato } }, shadcn: { e: { fontFamily: shadcnFamily } } },
  });
  const fonts = (shadcnFaces) => ({ c: { mikui: { override: 'Lato', faces: [face('Lato')] }, shadcn: { override: 'x', faces: shadcnFaces } } });
  const sel = [{ name: 'e' }];
  const geist = (reportsFamily, faces) => fontBlock(rep(reportsFamily), fonts(faces), sel, 'geist').shadcn;
  assert.equal(geist('Geist, ui-sans-serif', [face('Geist')]).pinFaithful, true);
  assert.equal(geist('"Geist", system-ui', [face('Geist')]).pinFaithful, true);
  // Sol: `system-ui, Geist` resolves to system-ui; a face named NotGeist is not Geist.
  assert.equal(geist('system-ui, Geist', [face('Geist')]).pinFaithful, false);
  assert.equal(geist('Geist, system-ui', [face('NotGeist')]).pinFaithful, false);
  assert.equal(geist('Geist, system-ui', [face('Geist Mono')]).pinFaithful, false);
  assert.equal(geist('NotGeist, system-ui', [face('Geist')]).pinFaithful, false);
  assert.equal(geist(lato, [face('Lato')]).pinFaithful, false, 'the Lato diagnostic is not pin-faithful');
  // Lato mode is exact too.
  assert.equal(fontBlock({ c: { mikui: { e: { fontFamily: 'system-ui, Lato' } }, shadcn: { e: { fontFamily: lato } } } }, { c: { mikui: { faces: [face('Lato')] }, shadcn: { faces: [face('Lato')] } } }, sel).mikui.normalized, false);
});

import { SHOT_TARGETS } from './parity-targets.mjs';
test('a Geist capture manifest is labelled pin-faithful, and offline verification rejects mode/observation disagreement', () => {
  const geistObs = (family, faceFamily, status = 'loaded') => okReport({ editorFamily: family, fonts: { declared: family, faces: [{ family: faceFamily, weight: '400', status }] } });
  const latoObs = geistObs('Lato, sans-serif', 'Lato');
  const job = captureJobs(SHOT_TARGETS['input-group'], ['light'], [{ name: 'desktop', width: 1280 }], [null], ['ltr'])[0];
  const make = (reference, shadcnObs, mikuiObs) => buildCaptureManifest({
    component: 'input-group', jobs: [job], reference: { pin: 'p' }, command: 'c', referenceFont: reference,
    observed: { [`shadcn:${captureFileName('input-group', 'shadcn', job)}`]: shadcnObs, [`mikui:${captureFileName('input-group', 'mikui', job)}`]: mikuiObs },
  });
  const geistRef = { mode: 'geist', family: 'Geist', release: 'r', files: {} };
  const good = make(geistRef, geistObs('Geist, system-ui', 'Geist'), latoObs);
  assert.equal(good.font.mode, 'pin-faithful-latin');
  assert.deepEqual([good.font.shadcn.pinFaithful, good.font.shadcn.normalized, good.font.mikui.normalized], [true, false, true]);
  const fontProblems = (m) => validateCaptureManifest(m).filter((p) => p.code === 'font-mode-mismatch');
  // The captured pair's shape is what the validator looks at; reuse the real pair fields.
  const withPair = (m) => ({ ...m, pairs: m.pairs.map((p) => ({ ...p, sha256: { shadcn: 'a'.repeat(64), mikui: 'b'.repeat(64) }, viewport: { width: 1280, height: 420 } })) });
  assert.deepEqual(fontProblems(withPair(good)), []);
  // Declares Geist, but both observations show Lato (the same-font diagnostic): rejected.
  const latoBoth = withPair(make(geistRef, latoObs, latoObs));
  assert.ok(fontProblems(latoBoth).some((p) => /expected the computed editor font-family to resolve to Geist/.test(p.detail)));
  // A look-alike face or a fallback-first family is rejected too.
  assert.ok(fontProblems(withPair(make(geistRef, geistObs('Geist, system-ui', 'NotGeist'), latoObs))).length > 0);
  assert.ok(fontProblems(withPair(make(geistRef, geistObs('system-ui, Geist', 'Geist'), latoObs))).length > 0);
  // The product pane must stay Lato in Geist mode.
  assert.ok(fontProblems(withPair(make(geistRef, geistObs('Geist, system-ui', 'Geist'), geistObs('Geist, system-ui', 'Geist')))).length > 0);
  // The labelled summary must agree with the declared reference font, and the mode must be known.
  assert.ok(fontProblems({ ...withPair(good), font: { ...good.font, mode: 'normalized-lato' } }).length > 0);
  assert.ok(validateCaptureManifest({ ...withPair(good), reference: { pin: 'p', font: { mode: 'comic-sans' } } }).some((p) => /not lato or geist/.test(p.detail)));
  // Default Lato mode stays valid and labelled normalized.
  const lato = make(null, latoObs, latoObs);
  assert.equal(lato.font.mode, 'normalized-lato');
  assert.deepEqual(validateCaptureManifest(withPair(lato)).filter((p) => /font/.test(p.code)), []);
  // The invocation id is carried when given.
  assert.equal(buildCaptureManifest({ component: 'x', jobs: [], reference: {}, command: 'c', invocationId: 'abc' }).invocationId, 'abc');
});

test('computed font summary needs the selected target family in every measured combination', () => {
  const face = (family) => ({ override: family, faces: [{ family, weight: '400', status: 'loaded' }] });
  const both = (mikui, shadcn) => ({ mikui, shadcn });
  const sel = [{ name: 'e' }];
  const fonts = { a: both(face('Lato'), face('Geist')), b: both(face('Lato'), face('Geist')) };
  const full = { a: both({ e: { fontFamily: 'Lato' } }, { e: { fontFamily: 'Geist, system-ui' } }), b: both({ e: { fontFamily: 'Lato' } }, { e: { fontFamily: 'Geist, system-ui' } }) };
  assert.equal(fontBlock(full, fonts, sel, 'geist').shadcn.pinFaithful, true);
  // One combination lacks the selected target's fontFamily: never pin-faithful, and the gap is listed.
  const hole = { ...full, b: both({ e: { fontFamily: 'Lato' } }, { e: {} }) };
  const h = fontBlock(hole, fonts, sel, 'geist').shadcn;
  assert.deepEqual([h.pinFaithful, h.normalized], [false, false]);
  assert.deepEqual(h.incompleteFamilies, ['b: no selected target font-family']);
  // A combination with no selected target at all is incomplete too, for the Lato diagnostic as well.
  const empty = { ...full, b: both({}, {}) };
  assert.equal(fontBlock(empty, fonts, sel).mikui.normalized, false);
  assert.equal(fontBlock(empty, fonts, sel, 'geist').shadcn.pinFaithful, false);
});

// #276: the scroll-item scrollbar-gutter gap is a platform- and value-scoped known gap, not a global allowance.
import { KNOWN_GAPS, PLATFORM_ABSENT_GAPS, KNOWN_GAP_VALUE_SCOPES } from './known-gaps.mjs';
import { partitionFindings as partitionScroll } from './compare-lib.mjs';
import { readFileSync as readScrollFile } from 'node:fs';
test('scroll-item bounds.width is known only at the measured 308px vs 318px gutter and is stale-checked per platform', () => {
  const key = 'scroll-item (representative)/bounds.width';
  const finding = (mikui, shadcn, combo = 'light-desktop-button') => ({ target: 'scroll-item (representative)', property: 'bounds.width', combo, theme: 'light', mikui, shadcn });
  const optionalHere = (platform) => new Set(Object.entries(PLATFORM_ABSENT_GAPS).filter(([, p]) => p.includes(platform)).map(([k]) => k));
  const run = (findings, platform) => partitionScroll(findings, { [key]: KNOWN_GAPS[key] }, optionalHere(platform), KNOWN_GAP_VALUE_SCOPES, {});
  // Linux: the exact gutter pair is known; absence is STALE (Linux must reproduce it).
  assert.equal(run([finding('308px', '318px')], 'linux').known.length, 1);
  assert.deepEqual(run([], 'linux').staleKeys, [key]);
  // macOS: overlay scrollbars, no finding and no stale; the same gutter pair is still tolerated where it does appear.
  assert.deepEqual(run([], 'darwin').staleKeys, []);
  assert.equal(run([finding('308px', '318px')], 'darwin').known.length, 1);
  // Fail closed: any other value pair is unknown, on every platform (a different gutter, a width regression, a text advance).
  for (const platform of ['linux', 'darwin']) {
    for (const [m, s] of [['300px', '318px'], ['307px', '318px'], ['318px', '308px'], ['308px', '320px'], ['318px', '319px']]) {
      const r = run([finding(m, s)], platform);
      assert.equal(r.known.length, 0, `${m} vs ${s} on ${platform}`);
      assert.equal(r.unknown.length, 1, `${m} vs ${s} on ${platform}`);
    }
  }
  // The explanation names the real cause, not a text advance.
  assert.match(KNOWN_GAPS[key], /scrollbar gutter/);
  assert.doesNotMatch(KNOWN_GAPS[key], /Label text advance/);
  // The only Chrome version the explanation may name is the one the archived hosted Linux job actually ran.
  assert.match(KNOWN_GAPS[key], /Chrome 158\.0\.8127\.88/);
  assert.doesNotMatch(KNOWN_GAPS[key], /Chrome 159/);
  // Nothing else gained a platform or value allowance.
  assert.deepEqual(Object.keys(PLATFORM_ABSENT_GAPS).sort(), ['input-group-textarea-control/bounds.height', 'input-group-textarea-control/height', key]);
  assert.ok(Object.hasOwn(KNOWN_GAP_VALUE_SCOPES, key));
});

test('the recipes still differ the way the gutter explanation says (guard: change either and the rule must be re-derived)', () => {
  const read = (f) => readScrollFile(new URL(f, import.meta.url), 'utf8');
  const shadcn = read('shadcn.html');
  assert.match(shadcn, /\.parity-scroll-viewport \{ overflow: auto; scrollbar-width: none; \}/);
  assert.match(shadcn, /\.parity-scroll-viewport::-webkit-scrollbar \{ display: none; \}/);
  assert.match(shadcn, /\.parity-scroll-scrollbar \{ position: absolute;/);
  const web = readScrollFile(new URL('../../crates/web/styles.css', import.meta.url), 'utf8');
  assert.match(web, /:where\(\.scroll-area\) \{\s*overflow-y: auto;/);
  assert.match(web, /scrollbar-width: thin;/);
  assert.match(web, /:where\(\.scroll-area\)::-webkit-scrollbar \{\s*width: 10px;/);
  // 20rem container, 1px border each side: both panes share the 318px content box before any gutter.
  assert.match(read('mikui.css'), /\.scroll-area\.parity-scroll \{[^}]*width: 20rem;[^}]*border: 1px solid/);
});

// --- unmeasured applicable rows never pass; font audit sees a target missing everywhere; capture schema is strict ---
import { fontBlock as fontBlockR8, diffBounds as diffBoundsR8, diffReports as diffReportsR8, buildCases as buildCasesR8, buildResult as buildResultR8, partitionFindings as partitionR8, validateCaptureManifest as validateR8, verifyCaptureManifest as verifyR8, buildCaptureManifest as buildCaptureR8 } from './compare-lib.mjs';

test('an applicable row missing either or both values never passes and no allowlist can excuse it', () => {
  const targets = [{ name: 't1' }];
  const mk = (mikui, shadcn) => ({ 'light-desktop-button': { mikui: { t1: mikui }, shadcn: { t1: shadcn } } });
  for (const [label, reports] of [
    ['mikui missing', mk({ height: '36px' }, { height: '36px', color: 'red' })],
    ['shadcn missing', mk({ height: '36px', color: 'red' }, { height: '36px' })],
    ['both missing', mk({ height: '36px' }, { height: '36px' })],
    ['null both', mk({ height: '36px', color: null }, { height: '36px', color: null })],
  ]) {
    const findings = diffReportsR8(reports, targets, ['height', 'color']);
    assert.equal(findings.length, 1, label);
    assert.equal(findings[0].property, 'color');
    assert.equal(findings[0].missing, true, label);
    // Even a known-gap key for that property cannot make an unmeasured value known.
    const part = partitionR8(findings, { 't1/color': 'why' }, new Set(), {}, {});
    assert.equal(part.known.length, 0, label);
    assert.equal(part.unknown.length, 1, label);
    const cases = buildCasesR8(reports, targets, ['height', 'color']);
    assert.equal(cases.find((c) => c.case_id === 't1/color').outcome, 'fail', label);
    const out = buildResultR8({ reports, bounds: {}, targets, properties: ['height', 'color'], boundsFields: [], knownGaps: { 't1/color': 'why' }, unverified: [], reference: {}, command: 'c' });
    const row = out.results.find((r) => r.property === 'color');
    assert.deepEqual([row.status, row.known, row.missing], ['gap', false, true], label);
    assert.deepEqual([out.summary.pass, out.summary.gap, out.summary.knownGap], [1, 1, 0], label);
  }
  // A whole target absent from one pane is the same: every applicable property is a missing gap, not a crash or a pass.
  const absent = { 'light-desktop-button': { mikui: {}, shadcn: { t1: { height: '36px' } } } };
  assert.deepEqual(diffReportsR8(absent, targets, ['height']).map((f) => f.missing), [true]);
  // Measured, equal values still pass and inapplicable outline rows are still skipped.
  const fine = mk({ height: '36px', outlineStyle: 'none', outlineColor: 'x' }, { height: '36px', outlineStyle: 'none' });
  assert.deepEqual(diffReportsR8(fine, targets, ['height', 'outlineColor']), []);
  assert.equal(valuesMatch(undefined, undefined), false);
  assert.equal(valuesMatch('4px', '4px'), true);
});

test('bounds rows: a missing width/height, one-sided offset or absent target never passes; null offsets without a boundsRoot stay inapplicable', () => {
  const targets = [{ name: 't1' }];
  const run = (a, b) => diffBoundsR8({ c: { mikui: { t1: a }, shadcn: { t1: b } } }, targets, ['width', 'height', 'x', 'y']);
  assert.deepEqual(run({ x: null, y: null, width: 10, height: 5 }, { x: null, y: null, width: 10, height: 5 }), []);
  const missingWidth = run({ x: null, y: null, height: 5 }, { x: null, y: null, width: 10, height: 5 });
  assert.deepEqual(missingWidth.map((f) => [f.property, f.missing]), [['bounds.width', true]]);
  const oneSidedOffset = run({ x: 1, y: 2, width: 10, height: 5 }, { x: null, y: null, width: 10, height: 5 });
  assert.deepEqual(oneSidedOffset.map((f) => f.property).sort(), ['bounds.x', 'bounds.y']);
  assert.ok(oneSidedOffset.every((f) => f.missing));
  assert.ok(run(undefined, { x: null, y: null, width: 10, height: 5 }).some((f) => f.property === 'bounds.width' && f.missing));
  const both = run({ x: null, y: null, width: NaN, height: 5 }, { x: null, y: null, width: NaN, height: 5 });
  assert.deepEqual(both.map((f) => f.property), ['bounds.width']);
});

test('font audit: an applicable target with no computed fontFamily on either pane in every combo is detected even when other targets measure normally', () => {
  const face = (family) => ({ override: family, faces: [{ family, weight: '400', status: 'loaded' }] });
  const both = (mikui, shadcn) => ({ mikui, shadcn });
  const fonts = { a: both(face('Lato'), face('Lato')), b: both(face('Lato'), face('Lato')) };
  const sel = [{ name: 'ok' }, { name: 'bare' }];
  const reports = {
    a: both({ ok: { fontFamily: 'Lato' }, bare: { height: '1px' } }, { ok: { fontFamily: 'Lato' }, bare: { height: '1px' } }),
    b: both({ ok: { fontFamily: 'Lato' }, bare: { height: '1px' } }, { ok: { fontFamily: 'Lato' }, bare: { height: '1px' } }),
  };
  const fb = fontBlockR8(reports, fonts, sel);
  for (const side of ['mikui', 'shadcn']) {
    assert.deepEqual(fb[side].incompleteFamilies, ['a: bare', 'b: bare'], side);
    assert.equal(fb[side].normalized, false, side);
  }
  // Control: when every applicable target carries it, the block is complete.
  const full = { a: both({ ok: { fontFamily: 'Lato' }, bare: { fontFamily: 'Lato' } }, { ok: { fontFamily: 'Lato' }, bare: { fontFamily: 'Lato' } }), b: both({ ok: { fontFamily: 'Lato' }, bare: { fontFamily: 'Lato' } }, { ok: { fontFamily: 'Lato' }, bare: { fontFamily: 'Lato' } }) };
  assert.deepEqual(fontBlockR8(full, fonts, sel).mikui.incompleteFamilies, []);
  // A selected target absent from both panes in every combo is still required (never inferred from keys observed).
  for (const side of ['mikui', 'shadcn']) assert.deepEqual(fontBlockR8(full, fonts, [...sel, { name: 'absent' }])[side].incompleteFamilies, ['a: absent', 'b: absent'], side);
  assert.equal(fontBlockR8(full, fonts, [...sel, { name: 'absent' }]).mikui.normalized, false);
  // And a non-selected target missing its family is ignored.
  const extra = { a: both({ ...full.a.mikui, other: { x: 1 } }, full.a.shadcn), b: full.b };
  assert.deepEqual(fontBlockR8(extra, fonts, sel).mikui.incompleteFamilies, []);
});

test('capture-only manifests: compared:false stays valid; compared:true, missing compared and any unsupported assertion are rejected', () => {
  const c = cand('s1', 'b1');
  assert.deepEqual(validateR8(mkManifest(c)), []);
  const codes = (m) => validateR8(m).map((p) => p.code);
  assert.ok(codes({ ...mkManifest(c), compared: true }).includes('unsupported-assertion'));
  assert.ok(validateR8({ ...mkManifest(c), compared: true }).some((p) => /compared is true/.test(p.detail)));
  assert.ok(codes({ ...mkManifest(c), compared: 'false' }).includes('unsupported-assertion'));
  const { compared, ...noCompared } = mkManifest(c);
  assert.ok(codes(noCompared).includes('unsupported-assertion'));
  // Other claims the schema does not define (a verdict, a pixel diff) are unsupported too, top level and per pair.
  assert.ok(validateR8({ ...mkManifest(c), verified: true }).some((p) => /manifest\.verified/.test(p.detail)));
  assert.ok(validateR8({ ...mkManifest(c), pixelMatch: 1 }).some((p) => /manifest\.pixelMatch/.test(p.detail)));
  assert.ok(validateR8(mkManifest(c, [goodPair({ identical: true })])).some((p) => /pairs\[0\]\.identical/.test(p.detail)));
  assert.ok(validateR8(mkManifest(c, [goodPair({ backend: 'native-wgpu' })])).some((p) => /backend/.test(p.detail)));
  // The consumer gate refuses a compared:true manifest even when every digest and the provenance agree.
  const m = { ...mkManifest(c), compared: true };
  const verdict = verifyR8(m, { digestOf: (f) => ({ 'a.png': H('a'), 'b.png': H('b') })[f] ?? null, current: null });
  assert.equal(verdict.ok, false);
  assert.ok(verdict.problems.some((p) => /unsupported-assertion/.test(p)));
  // A manifest the real builder writes passes the structural schema check (compared false).
  const built = buildCaptureR8({ component: 'input-group', jobs: [], reference: { pin: 'p' }, command: 'c' });
  assert.equal(built.compared, false);
  assert.ok(!validateR8(built).some((p) => p.code === 'unsupported-assertion'));
});

// --- bounds offsets derive from boundsRoot; the font audit requires every selected target ---
import { TARGETS as R9_TARGETS } from './parity-targets.mjs';
import { diffBounds as diffBoundsR9, buildResult as buildResultR9, fontBlock as fontBlockR9 } from './compare-lib.mjs';

test('rooted targets need numeric x/y on both panes: undefined or null offsets are unwaivable gaps even when width/height match; rootless targets keep the skip', () => {
  const inline = R9_TARGETS.find((t) => t.name === 'input-group-inline');
  assert.ok(inline.boundsRoot, 'the real input-group-inline target names a boundsRoot');
  const rootless = { name: 'plain', boundsRoot: null };
  const run = (target, a, b) => diffBoundsR9({ c: { mikui: { [target.name]: a }, shadcn: { [target.name]: b } } }, [target], ['width', 'height', 'x', 'y']);
  const wh = { width: 320, height: 36 };
  for (const [label, a, b] of [
    ['both undefined', wh, wh],
    ['both null', { ...wh, x: null, y: null }, { ...wh, x: null, y: null }],
    ['one side only', { ...wh, x: 4, y: 4 }, { ...wh, x: null, y: null }],
  ]) {
    const f = run(inline, a, b);
    assert.deepEqual(f.map((x) => [x.property, x.missing]), [['bounds.x', true], ['bounds.y', true]], label);
    const part = partitionR8(f, { [`${inline.name}/bounds.x`]: 'r', [`${inline.name}/bounds.y`]: 'r' }, new Set(), {}, {});
    assert.equal(part.known.length, 0, label);
    const out = buildResultR9({ reports: {}, bounds: { c: { mikui: { [inline.name]: a }, shadcn: { [inline.name]: b } } }, targets: [inline], properties: [], boundsFields: ['width', 'height', 'x', 'y'], knownGaps: { [`${inline.name}/bounds.x`]: 'r' }, unverified: [], reference: {}, command: 'c' });
    assert.deepEqual(out.results.filter((r) => r.status === 'gap').map((r) => [r.property, r.known, r.missing]), [['bounds.x', false, true], ['bounds.y', false, true]], label);
  }
  // Present, equal offsets pass; a real geometry mismatch is still a (non-missing) gap.
  assert.deepEqual(run(inline, { ...wh, x: 4, y: 4 }, { ...wh, x: 4, y: 4 }), []);
  assert.deepEqual(run(inline, { ...wh, x: 4, y: 4 }, { ...wh, x: 9, y: 4 }).map((x) => [x.property, Boolean(x.missing)]), [['bounds.x', false]]);
  // Genuinely rootless: no offsets on either pane is skipped; width/height still compared.
  assert.deepEqual(run(rootless, { ...wh, x: null, y: null }, { ...wh, x: null, y: null }), []);
  assert.deepEqual(run(rootless, wh, wh), []);
  assert.deepEqual(run(rootless, { width: 1, height: 36 }, wh).map((x) => x.property), ['bounds.width']);
});

test('the font audit requires all selected input-group targets, including one absent on both panes in every combination, and keeps the focus-ring target', () => {
  const groups = R9_TARGETS.filter((t) => t.component === 'input-group');
  assert.equal(groups.length, 14);
  assert.ok(groups.some((t) => t.focusMode === 'input-group'));
  const face = (family) => ({ override: family, faces: [{ family, weight: '400', status: 'loaded' }] });
  const side = (omit = []) => Object.fromEntries(groups.filter((t) => !omit.includes(t.name)).map((t) => [t.name, { fontFamily: 'Lato' }]));
  const mk = (omit) => ({ 'light-desktop-idle': { mikui: side(omit), shadcn: side(omit) }, 'dark-desktop-focus': { mikui: side(omit), shadcn: side(omit) } });
  const fonts = { 'light-desktop-idle': { mikui: face('Lato'), shadcn: face('Lato') }, 'dark-desktop-focus': { mikui: face('Lato'), shadcn: face('Lato') } };
  assert.deepEqual(fontBlockR9(mk([]), fonts, groups).mikui.incompleteFamilies, []);
  for (const missing of ['input-group-textarea-action', 'input-group-focus-ring']) {
    const fb = fontBlockR9(mk([missing]), fonts, groups);
    for (const s of ['mikui', 'shadcn']) {
      assert.deepEqual(fb[s].incompleteFamilies, [`light-desktop-idle: ${missing}`, `dark-desktop-focus: ${missing}`], `${s} ${missing}`);
      assert.equal(fb[s].normalized, false);
    }
  }
});

// #1208: release mode fails on a component without a measurement.
import { unverifiedOutcome, componentsWithoutMeasurements, RUN_MODES } from './compare-lib.mjs';

test('release mode fails an unmeasured component and names it; discovery keeps exit 0', () => {
  const r = unverifiedOutcome('release', 'chart');
  assert.equal(r.exitCode, 1);
  assert.notEqual(r.outcome, 'unverified-only');
  assert.match(r.message, /chart/);
  const d = unverifiedOutcome('discovery', 'chart');
  assert.equal(d.exitCode, 0);
  assert.equal(d.outcome, 'unverified-only');
  assert.deepEqual(RUN_MODES, ['discovery', 'release']);
});

test('componentsWithoutMeasurements names components with no captured values on both sides', () => {
  const targets = [{ name: 'button-a', component: 'button' }, { name: 'field-x', component: 'field' }];
  const reports = {
    c1: { mikui: { 'button-a': { fontSize: '1px' }, 'field-x': {} }, shadcn: { 'button-a': { fontSize: '1px' }, 'field-x': { fontSize: '1px' } } },
  };
  assert.deepEqual(componentsWithoutMeasurements(reports, targets), ['field']);
  assert.deepEqual(componentsWithoutMeasurements(reports, [targets[0]]), []);
});
