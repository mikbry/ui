// #1214: the capture matrix's validation, metrics (with synthetic controls) and
// family table. No browser, build or GPU.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { deflateSync } from 'node:zlib';
import { chunk } from './png-fixture.mjs';
import { checkShotReport, faceFileFor, isCaptureImageOf, matrixKey, validateMatrixCaptures } from './compare-lib.mjs';
import { familyShotReport, MATRIX_FAMILIES, matrixFamilyOf, SHOT_TARGETS } from './parity-targets.mjs';
import { comparableCurvature, compareToReference, cornerCurvature, CORNERS, decodePixels, textInk } from './matrix-metrics.mjs';
import { FONT_FILES, matrixRequests, metricsTable, redact, SOURCES } from './matrix-jobs.mjs';

const WHITE = [255, 255, 255];
const BLACK = [10, 10, 10];
const GREY = [229, 229, 229];
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);

/** An RGB PNG whose pixel (x, y) is `paint(x, y)`. */
function png(width, height, paint) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  const raw = Buffer.alloc(height * (1 + width * 3));
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) raw.set(paint(x, y).map(Math.round), y * (1 + width * 3) + 1 + x * 3);
  }
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}

/** Signed distance to a rounded rectangle (negative inside). */
function distanceTo(x, y, box, radius) {
  const qx = Math.abs(x - (box.x + box.width / 2)) - box.width / 2 + radius;
  const qy = Math.abs(y - (box.y + box.height / 2)) - box.height / 2 + radius;
  return Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - radius;
}
/** Fraction of pixel (x, y) inside the rounded rectangle (8x8 samples). */
function coverage(x, y, box, radius) {
  let inside = 0;
  for (let i = 0; i < 8; i += 1) for (let j = 0; j < 8; j += 1) if (distanceTo(x + (i + 0.5) / 8, y + (j + 0.5) / 8, box, radius) <= 0) inside += 1;
  return inside / 64;
}

const BOX = { x: 20, y: 20, width: 200, height: 80 };
const filled = (radius) => decodePixels(png(260, 130, (x, y) => mix(WHITE, BLACK, coverage(x, y, BOX, radius))));
const expectedInsets = (radius) => Array.from({ length: 16 }, (_, row) => (row + 0.5 >= radius ? 0 : radius - Math.sqrt(radius ** 2 - (radius - row - 0.5) ** 2)));
const close = (actual, expected, tolerance, label) => actual.forEach((v, i) => assert.ok(Math.abs(v - expected[i]) <= tolerance, `${label} row ${i}: ${v} vs ${expected[i].toFixed(2)}`));

test('corner curvature: radius 14 and radius 8 give distinct values close to the geometry', () => {
  const [big, small] = [14, 8].map((r) => ({ corners: cornerCurvature(filled(r), BOX), r }));
  for (const { corners, r } of [big, small]) for (const c of CORNERS) close(corners[c].insets, expectedInsets(r), 0.8, `r${r} ${c}`);
  for (const c of CORNERS) assert.ok(big.corners[c].sum - small.corners[c].sum > 12, `${c}: ${big.corners[c].sum} vs ${small.corners[c].sum}`);
});

// A 1px grey border on a white box on white, with shadcn's `shadow-sm`
// (0 1px 3px rgb(0 0 0/.1), 0 1px 2px -1px rgb(0 0 0/.1)), painted as CSS does:
// a Gaussian-blurred, offset copy of the rounded box, only outside the box.
const erf = (v) => {
  const t = 1 / (1 + 0.3275911 * Math.abs(v));
  const y = 1 - ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * Math.exp(-v * v);
  return Math.sign(v) * y;
};
const shadowAlpha = (x, y, box, radius) => [[0, 1.5], [1, 1]].reduce((under, [spread, sigma]) => {
  const shifted = { x: box.x + spread, y: box.y + 1 + spread, width: box.width - 2 * spread, height: box.height - 2 * spread };
  const alpha = 0.1 * 0.5 * (1 - erf(distanceTo(x + 0.5, y + 0.5, shifted, radius - spread) / (sigma * Math.SQRT2)));
  return 1 - (1 - under) * (1 - alpha);
}, 0);
const card = (radius) => decodePixels(png(260, 130, (x, y) => {
  const outer = coverage(x, y, BOX, radius);
  const inner = coverage(x, y, { x: BOX.x + 1, y: BOX.y + 1, width: BOX.width - 2, height: BOX.height - 2 }, radius - 1);
  const outside = mix(WHITE, [0, 0, 0], shadowAlpha(x, y, BOX, radius));
  return mix(mix(outside, GREY, outer), WHITE, inner);
}));

// The inner contour of a 1px border: radius - 1, from the first row below the border.
const innerInsets = (radius) => expectedInsets(radius - 1).slice(0, 15);
const BORDER = { width: 1, clear: 20 };

test('corner curvature: a shadowed white card on white gives the border radius at all four corners', () => {
  for (const radius of [14, 8]) {
    const [corners] = comparableCurvature([{ image: card(radius), box: BOX }], BORDER);
    for (const c of ['topLeft', 'topRight']) {
      assert.equal(corners[c].contour, 'outer');
      close(corners[c].insets, expectedInsets(radius), 1.2, `r${radius} ${c}`);
    }
    // The downward shadow is as dark as the bottom border, so the outer contour
    // is lost there; the inner one is measured, never the shadow.
    for (const c of ['bottomLeft', 'bottomRight']) {
      assert.match(cornerCurvature(card(radius), BOX)[c].reason ?? '', /no distinguishable edge/);
      assert.equal(corners[c].contour, 'inner');
      close(corners[c].insets, innerInsets(radius), 0.8, `r${radius} ${c}`);
    }
  }
});

test('corner curvature: sources compared together use one contour per corner', () => {
  const sources = [{ image: card(14), box: BOX }, { image: filled(14), box: BOX }];
  const [shadowed, plain] = comparableCurvature(sources, BORDER);
  for (const c of CORNERS) assert.equal(shadowed[c].contour, plain[c].contour, c);
  // An unbordered box never changes contour.
  assert.ok(comparableCurvature(sources)[0].bottomLeft.reason);
});

test('corner curvature: a half-covered side column is not read as curvature', () => {
  // A square box whose left side falls inside a pixel, painted snapped to the
  // next whole pixel as Chrome does: every row is straight, so every inset is 0.
  const fractional = { x: 20.56, y: 20, width: 200, height: 80 };
  const image = decodePixels(png(260, 130, (x, y) => mix(WHITE, BLACK, coverage(x, y, { ...BOX, x: 21 }, 0))));
  const { topLeft } = cornerCurvature(image, fractional);
  assert.equal(topLeft.sum, 0, JSON.stringify(topLeft));
});

test('corner curvature: a box with no edge gives a reason, never 0', () => {
  const blank = decodePixels(png(260, 130, () => WHITE));
  for (const c of Object.values(cornerCurvature(blank, BOX))) {
    assert.ok(c.reason);
    assert.equal(c.sum, undefined);
  }
});

const LINE = { x: 10, y: 10, width: 80, height: 14 };
const glyphs = (strength, background = WHITE, color = BLACK) => decodePixels(png(100, 40, (x, y) => (
  x >= 12 && x < 80 && x % 4 < 2 && y >= 12 && y < 22 ? mix(background, color, strength) : background
)));

test('text ink: 25% less ink gives ratio 0.75; identical input gives ratio 1 and difference 0', () => {
  for (const [background, color] of [[WHITE, BLACK], [BLACK, [250, 250, 250]]]) {
    const full = textInk(glyphs(1, background, color), LINE, color);
    const light = textInk(glyphs(0.75, background, color), LINE, color);
    assert.equal(Math.round(full.ink), 340);
    assert.ok(Math.abs(light.ink / full.ink - 0.75) < 0.01, `${light.ink / full.ink}`);
  }
  const image = card(14);
  const value = { ink: textInk(glyphs(1), LINE, BLACK), corners: comparableCurvature([{ image, box: BOX }], BORDER)[0] };
  const same = compareToReference(value, value);
  assert.equal(same.ink.ratio, 1);
  assert.equal(same.corners.topLeft.difference, 0);
  assert.ok(same.corners.topLeft.rowDifferences.every((d) => d === 0));
  assert.equal(same.corners.bottomLeft.difference, 0);
});

test('text ink: an indistinguishable colour or out-of-image bounds give a reason', () => {
  assert.match(textInk(glyphs(1), LINE, WHITE).reason, /indistinguishable/);
  assert.match(textInk(glyphs(1), { x: 90, y: 0, width: 40, height: 10 }, BLACK).reason, /leave the image/);
});

const DIGESTS = { 'Lato-Regular.ttf': 'aa', 'Lato-Medium.ttf': 'bb', 'Lato-Bold.ttf': 'cc' };
const good = (request) => ({
  image: { ok: true, width: request.width, height: request.height },
  observed: {
    theme: request.theme,
    state: request.state,
    direction: 'ltr',
    viewport: { width: request.width, height: request.height },
    scale: 1,
    font: { resolved: 'Lato', loaded: true, digests: { 'Lato-Medium.ttf': 'bb' } },
    box: { x: 0, y: 0, width: 10, height: 10 },
    text: { string: request.string, lineCount: 1, bounds: { x: 1, y: 1, width: 5, height: 5 }, ...(request.source === 'graphics' ? {} : { fontWeight: '500' }) },
  },
});

test('validation: font, scale, state and a missing image are named failures with source and field', () => {
  const requests = matrixRequests(DIGESTS);
  const captures = () => Object.fromEntries(requests.map((r) => [matrixKey(r), good(r)]));
  assert.deepEqual(validateMatrixCaptures(requests, captures()), []);
  const target = requests.find((r) => r.family === 'button' && r.state === 'focus-visible' && r.source === 'web');
  const cases = {
    'font.digest': (c) => { c.observed.font.digests = { 'Lato-Medium.ttf': 'other' }; },
    'font.resolved': (c) => { c.observed.font.resolved = 'Helvetica'; },
    scale: (c) => { c.observed.scale = 2; },
    state: (c) => { c.observed.state = 'idle'; },
    theme: (c) => { c.observed.theme = 'sepia'; },
    viewport: (c) => { c.observed.viewport.width = 500; },
    direction: (c) => { c.observed.direction = 'rtl'; },
    'image.size': (c) => { c.image.width = 2560; },
    'text.string': (c) => { c.observed.text.string = 'Keyboard'; },
    'text.lineCount': (c) => { c.observed.text.lineCount = 2; },
  };
  for (const [field, break_] of Object.entries(cases)) {
    const set = captures();
    break_(set[matrixKey(target)]);
    const failures = validateMatrixCaptures(requests, set);
    assert.deepEqual(failures.map((f) => [f.source, f.family, f.field]), [['web', 'button', field]], field);
  }
  const set = captures();
  delete set[matrixKey(target)];
  const [missing] = validateMatrixCaptures(requests, set);
  assert.deepEqual([missing.source, missing.field, missing.actual], ['web', 'image', 'missing']);
});

test('validation: the face of the measured text itself must be loaded, not just any Lato face', () => {
  assert.deepEqual([300, 400, 450, 500, 600, 700, 900].map((w) => faceFileFor(w, FONT_FILES)),
    ['Regular', 'Regular', 'Medium', 'Medium', 'Bold', 'Bold', 'Bold'].map((f) => `Lato-${f}.ttf`));
  const [request] = matrixRequests(DIGESTS).filter((r) => r.family === 'input' && r.source === 'web');
  const failures = (fontWeight, digests) => {
    const capture = good(request);
    capture.observed.text.fontWeight = fontWeight;
    capture.observed.font.digests = digests;
    return validateMatrixCaptures([request], { [matrixKey(request)]: capture }).map((f) => f.field);
  };
  assert.deepEqual(failures('600', { 'Lato-Bold.ttf': 'cc' }), []);
  assert.deepEqual(failures('400', { 'Lato-Medium.ttf': 'bb' }), ['font.face']);
  assert.deepEqual(failures(undefined, { 'Lato-Medium.ttf': 'bb' }), ['font.face']);
});

test('the Input report names the font of the placeholder it measures, not of the field', () => {
  const names = ['document', 'getComputedStyle', 'innerWidth', 'innerHeight', 'devicePixelRatio'];
  const saved = names.map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)]);
  const field = {
    placeholder: 'Keyboard focus', parentElement: null, matches: () => false, contains: () => false, closest: () => null,
    getBoundingClientRect: () => ({ x: 24, y: 192, width: 320, height: 36 }),
  };
  const context = { fillRect() {}, measureText: () => ({ width: 95 }), getImageData: () => ({ data: [0, 0, 0, 255] }) };
  const report = (placeholderFamily) => {
    const stubs = {
      document: {
        querySelectorAll: () => [field], activeElement: null, body: {}, documentElement: { dataset: { smoke: 'pass' } },
        createElement: () => ({ getContext: () => context }),
        fonts: Object.assign([{ family: 'Lato', weight: '400', status: 'loaded' }], { check: () => true }),
      },
      getComputedStyle: (el, pseudo) => ({
        fontFamily: pseudo === '::placeholder' ? placeholderFamily : 'Lato, sans-serif',
        fontWeight: '400', fontSize: '14px', lineHeight: '20px', direction: 'ltr', color: '#000', backgroundColor: '#fff', getPropertyValue: () => '',
      }),
      innerWidth: 1280, innerHeight: 260, devicePixelRatio: 1,
    };
    for (const name of names) Object.defineProperty(globalThis, name, { value: stubs[name], configurable: true, writable: true });
    return familyShotReport('input', 'mikui');
  };
  const pair = { theme: 'light', state: 'idle', direction: 'ltr', viewport: { width: 1280, height: 260 } };
  try {
    assert.deepEqual(checkShotReport(report('Lato, sans-serif'), pair), []);
    assert.deepEqual(checkShotReport(report('Arial'), pair), ['the measured text does not resolve to a loaded Lato face (Arial)']);
  } finally {
    for (const [name, descriptor] of saved) {
      if (descriptor) Object.defineProperty(globalThis, name, descriptor);
      else delete globalThis[name];
    }
  }
});

test('no family and state is exempt from the ink metric', () => {
  for (const [family, entry] of Object.entries(MATRIX_FAMILIES)) assert.equal(entry.noInk, undefined, family);
});

test('family table: six families, 8 family/state pairs, 48 images, aliases and fixed states', () => {
  assert.deepEqual(Object.keys(MATRIX_FAMILIES), ['card', 'button', 'input', 'badge', 'scroll', 'toggle']);
  assert.deepEqual(Object.entries(MATRIX_FAMILIES).flatMap(([f, e]) => Object.keys(e.focus).map((s) => `${f}:${s}`)),
    ['card:idle', 'button:idle', 'button:focus-visible', 'input:idle', 'input:focus-visible', 'badge:idle', 'scroll:idle', 'toggle:idle']);
  const requests = matrixRequests(DIGESTS);
  assert.equal(requests.length, 48);
  assert.equal(new Set(requests.map(matrixKey)).size, 48);
  assert.deepEqual(SOURCES, ['reference', 'web', 'graphics']);
  for (const [name, entry] of Object.entries(MATRIX_FAMILIES)) {
    assert.equal(matrixFamilyOf(SHOT_TARGETS[name].selector), name);
    assert.ok(entry.string && entry.height && entry.sheetWidth);
  }
  assert.equal(matrixFamilyOf(SHOT_TARGETS['input-group'].selector), null);
});

test('a family shot report is checked for theme, state and font; input-group stays separate', () => {
  const report = {
    component: 'button', ready: true, theme: 'light', state: 'idle', direction: 'ltr',
    viewport: { width: 1280, height: 140, dpr: 1 }, editorFamily: 'Lato, sans-serif',
    fonts: { faces: [{ family: 'Lato', weight: '500', status: 'loaded' }] },
    box: { width: 100, height: 36 }, text: { bounds: { width: 90, height: 20 } },
  };
  const pair = { theme: 'light', state: 'idle', direction: 'ltr', viewport: { width: 1280, height: 140 } };
  assert.deepEqual(checkShotReport(report, pair), []);
  assert.deepEqual(checkShotReport(report, { ...pair, state: 'focus-visible' }), ['state idle != focus-visible']);
  assert.deepEqual(checkShotReport(report, { ...pair, theme: 'dark' }), ['theme light != dark']);
});

test('paired capture names never cross from input to input-group', () => {
  assert.ok(isCaptureImageOf('input', 'input-shadcn-light-desktop-idle.png'));
  assert.ok(!isCaptureImageOf('input', 'input-group-shadcn-light-desktop-idle.png'));
});

test('metrics.md lists a reason for every missing value; outputs are redacted', () => {
  const corners = Object.fromEntries(CORNERS.map((c) => [c, { reason: 'no edge' }]));
  const rows = SOURCES.map((source) => ({ family: 'badge', state: 'idle', theme: 'light', source, ink: { reason: 'caret' }, corners }));
  const table = metricsTable(rows);
  assert.match(table, /\| badge \| idle \| light \| n\/a \[1\]/);
  assert.match(table, /^1\. caret$/m);
  assert.match(table, /^2\. no edge$/m);
  assert.equal(redact('/home/someone/repo/x by someone', [['/home/someone/repo', '<repo>']], [['someone', '<user>']]), '<repo>/x by <user>');
  // A short user name never rewrites a word that contains it.
  assert.equal(redact('mikui-parity-matrix/1 run by mik', [], [['mik', '<user>']]), 'mikui-parity-matrix/1 run by <user>');
});
