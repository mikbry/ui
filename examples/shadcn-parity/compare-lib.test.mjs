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
