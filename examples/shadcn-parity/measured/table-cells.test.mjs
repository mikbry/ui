import assert from 'node:assert/strict';
import { after, test } from 'node:test';
import { closeServer } from '../measure-input-text.mjs';
import { compareShapes, compareTexts, expectedPaint, layersAt } from '../table-cells.mjs';

after(closeServer);

const CLEAR = [0, 0, 0, 0];
const MUTED = [0.9, 0.9, 0.9, 1];
const LINE = [0.8, 0.8, 0.8, 1];
const color = value => ({ clear: CLEAR, muted: MUTED, line: LINE })[value];
const cell = (ground, bottom, top = '0px') => ({ style: {
  'background-color': ground,
  'border-top-width': top, 'border-top-color': 'line',
  'border-bottom-width': bottom, 'border-bottom-color': 'line',
} });
const boxes = {
  section: { x: 0, y: 0, width: 400, height: 73 },
  rows: [{ x: 0, y: 0, width: 400, height: 37 }, { x: 0, y: 37, width: 400, height: 36 }],
};
const white = [1, 1, 1];
// A hovered first row with a line under it, and a last row without one.
const expected = expectedPaint({ rows: [cell('muted', '1px'), cell('clear', '0px')], section: cell('clear', '0px') },
  boxes, color, 1);
const quad = (rect, fill) => ({ kind: 'quad', rect, fill, border: null });
const ground = quad([0, 0, 400, 37], MUTED);
const line = quad([0, 37, 400, 1], LINE);

function shapes(list, controls = []) {
  const found = [];
  compareShapes((what, want, got) => found.push(`${what}: ${want} / ${got}`), list, controls, expected,
    { backdrop: white, linear: false, scale: 1 });
  return found;
}

test('the fills and lines of the cells pass', () => {
  assert.deepEqual(shapes([ground, line]), []);
});

test('a control\'s own shapes are left out', () => {
  assert.deepEqual(shapes([ground, quad([8, 10, 16, 16], LINE), line], [{ x: 8, y: 10, width: 16, height: 16 }]), []);
});

test('a line under the last row is a difference', () => {
  const [found, ...more] = shapes([ground, line, quad([0, 73, 400, 1], LINE)]);
  assert.match(found, /^unexpected shape/);
  assert.equal(more.length, 0);
});

test('a missing line, a wrong ground and a covered line are differences', () => {
  assert.match(shapes([ground])[0], /the line under row 1: shapes/);
  assert.match(shapes([quad([0, 0, 400, 37], LINE), line])[0], /colour given to the painter/);
  assert.match(shapes([line, ground]).join(), /order/);
});

test('a line takes the ground of the row its pixel lies on', () => {
  // The edge at 37 is whole: the line starts on the second row.
  assert.deepEqual(layersAt('the line under row 1', expected).under, []);
  const half = { ...boxes, rows: [{ ...boxes.rows[0], height: 36.5 }, { ...boxes.rows[1], y: 36.5 }] };
  const snapped = expectedPaint({ rows: [cell('muted', '1px'), cell('clear', '0px')], section: cell('clear', '0px') },
    half, color, 1);
  assert.deepEqual(layersAt('the line under row 1', snapped).under, [MUTED]);
});

const holder = { box: { x: 100, y: 0, width: 100, height: 40 }, part: 'head' };
const theirs = {
  canvas: { x: 0, y: 0, width: 400, height: 40 },
  texts: [{ text: 'Head', x: 508, y: 111, width: 30, height: 17, holder: { x: 500, y: 100, width: 100, height: 40 },
    color: [0, 0, 0, 1], size: 14, weight: 500 }],
};
const painted = {
  text: 'Head', x: 108, y: 9.5, width: 84, height: 20, size: 14, weight: 500, opacity: 1,
  color: [0, 0, 0, 1], lines: [['Head', 108, 138]],
};

function texts(text, options = {}) {
  const found = [];
  const count = compareTexts((what, want, got) => found.push(`${what}: ${want} / ${got}`), theirs, [text], [holder],
    { mirrored: false, ...options });
  return { count, found };
}

test('a text in its place with its look passes', () => {
  assert.deepEqual(texts(painted), { count: 1, found: [] });
});

test('a text out of place, too light or missing is a difference', () => {
  assert.match(texts({ ...painted, lines: [['Head', 112, 142]] }).found.join(), /start: 8 \/ 12/);
  assert.match(texts({ ...painted, weight: 400 }).found.join(), /weight: 500 \/ 400/);
  assert.match(texts({ ...painted, color: [0.5, 0.5, 0.5, 1] }).found.join(), /colour/);
  assert.match(texts({ ...painted, text: 'Other' }).found.join(), /painted \/ none/);
});

test('a button\'s label is no text of the table', () => {
  const label = { ...painted, text: 'Open', x: 250, width: 30 };
  const found = [];
  compareTexts((what, want, got) => found.push(what), theirs, [painted, label], [holder],
    { mirrored: false, controls: [{ x: 250, y: 0, width: 30, height: 40 }] });
  assert.deepEqual(found, []);
});
