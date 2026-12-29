import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { decodePixels } from './matrix-metrics.mjs';
import { compareStructure } from './viewer-structure.mjs';
import { compareSurface, ringOf, surfaceOf } from './viewer-surface.mjs';
import { lineColourOf } from './viewer-edge.mjs';

const WHITE = [255, 255, 255], FIELD = [229, 229, 229], MUTED = [245, 245, 245], RED = [231, 0, 11], DARK = [23, 23, 23];
const origin = { x: 0, y: 0 };
const BOX = { x: 20, y: 20, width: 60, height: 24 };

/** Rounded boxes painted over white, smoothed by the share of each pixel that they cover. */
function paint(shapes, scale = 1, high = 64) {
  const [width, height, fine] = [100 * scale, high * scale, 8];
  const data = Buffer.alloc(width * height * 3, 255);
  for (const { x, y, width: w, height: h, radius = 0, color, alpha = 1 } of shapes) {
    for (let py = 0; py < height; py++) {
      for (let px = 0; px < width; px++) {
        let hit = 0;
        for (let j = 0; j < fine; j++) {
          for (let i = 0; i < fine; i++) {
            const cx = (px + (i + 0.5) / fine) / scale, cy = (py + (j + 0.5) / fine) / scale;
            if (cx < x || cx > x + w || cy < y || cy > y + h) continue;
            const dx = Math.max(0, x + radius - cx, cx - (x + w - radius)), dy = Math.max(0, y + radius - cy, cy - (y + h - radius));
            if (Math.hypot(dx, dy) <= radius) hit++;
          }
        }
        const cover = (hit / fine ** 2) * alpha;
        for (let c = 0; c < 3; c++) {
          const at = (py * width + px) * 3 + c;
          if (cover) data[at] = Math.round(data[at] * (1 - cover) + color[c] * cover);
        }
      }
    }
  }
  return { width, height, channels: 3, data };
}
const grow = (box, by) => ({ x: box.x - by, y: box.y - by, width: box.width + 2 * by, height: box.height + 2 * by });
/** An input: a ring, the line of its border and its surface. */
function field({ box = BOX, fill = WHITE, line = FIELD, ring = null, wide = 3, alpha = 0.2, over = [] } = {}) {
  return [
    ...(ring ? [{ ...grow(box, wide), radius: 6 + wide, color: ring, alpha }] : []),
    { ...box, radius: 6, color: line }, { ...grow(box, -1), radius: 5, color: fill }, ...over,
  ];
}
const move = (shapes, dx, dy) => shapes.map(s => ({ ...s, x: s.x + dx, y: s.y + dy }));
const part = (extra = {}) => ({
  kind: 'input', label: 'x', ...BOX, border: { width: 1, color: [...FIELD, 1] }, radius: [6, 6, 6, 6], ...extra,
});
const reads = (control, texts = []) => ({ texts, controls: [control] });
const compare = (a, b, { had, has, texts = [], canvas = true, scale = 1 }) => compareSurface(
  [{ image: paint(had, scale), origin }, { image: paint(has, scale), origin }], scale, a, b, [reads(a, texts), reads(b, texts)], canvas);
const painted = (extra = {}) => ({ kind: 'input', label: 'x', ...BOX, border: null, ...extra });
const properties = result => result.found.map(f => f.property);

test('equal controls, also moved by half a pixel, differ in nothing', () => {
  const invalid = part({ border: { width: 1, color: [...RED, 1] }, ring: { from: 0, to: 3 } });
  const shapes = field({ line: RED, ring: RED });
  for (const [dx, dy] of [[0, 0], [0.5, 0], [0, 0.5], [0.5, 0.5]]) {
    const result = compare(invalid, painted({ x: BOX.x + dx, y: BOX.y + dy }), { had: shapes, has: move(shapes, dx, dy) });
    assert.deepEqual(result.found, [], `${dx},${dy}`);
  }
});

test('another surface is found, and a neighbouring one of the theme as small', () => {
  const one = (fill, other) => compare(part(), painted(), { had: field({ fill }), has: field({ fill: other }) }).found;
  assert.deepEqual(one(MUTED, WHITE), [{ property: 'surface', expected: 'rgb(245 245 245)', actual: 'rgb(255 255 255)', level: 'small' }]);
  assert.equal(one(DARK, WHITE)[0].level, 'wrong');
  // A translucent fill is what it composites to.
  const tint = alpha => [...field(), { ...grow(BOX, -1), radius: 5, color: RED, alpha }];
  assert.deepEqual(compare(part(), painted(), { had: tint(0.2), has: tint(0.1) }).found.map(f => [f.property, f.level]), [['surface', 'wrong']]);
});

test('a gradient has no surface, and too little inside is refused', () => {
  const stripes = Array.from({ length: 58 }, (_, i) => ({ x: 21 + i, y: 21, width: 1, height: 22, color: [i * 4, i * 4, i * 4] }));
  assert.match(surfaceOf(paint([...field(), ...stripes]), 1, origin, BOX).reason, /no one colour/);
  assert.match(surfaceOf(paint(field()), 1, origin, BOX, { masks: [{ x: 0, y: 0, width: 60, height: 24 }] }).reason, /too little/);
});

test('texts and controls inside are left out of the surface', () => {
  const blot = { x: 24, y: 22, width: 50, height: 20, color: DARK };
  assert.deepEqual(surfaceOf(paint(field({ over: [blot] })), 1, origin, BOX), { surface: DARK });
  assert.deepEqual(surfaceOf(paint(field({ over: [blot] })), 1, origin, BOX, { masks: [{ x: 4, y: 2, width: 50, height: 20 }] }), { surface: WHITE });
  const text = { text: 'Words', x: 24, y: 22, width: 50, height: 20 };
  assert.deepEqual(compare(part(), painted(), { had: field({ over: [blot] }), has: field({ over: [blot] }), texts: [text] }).found, []);
});

test('the colour of a line that the pane does not state: whole pixels only', () => {
  const style = { width: 1, radius: [6, 6, 6, 6], color: [...RED, 1] };
  const read = (shapes, box = BOX) => lineColourOf(paint(shapes), 1, origin, box, style);
  assert.deepEqual(read(field({ line: RED })), { colour: RED });
  // Where the line is another colour or none, that colour is read.
  assert.deepEqual(read(field()), { colour: FIELD });
  assert.deepEqual(read(field({ line: WHITE })), { colour: WHITE });
  assert.match(read(move(field({ line: RED }), 0.5, 0.5), { ...BOX, x: 20.5, y: 20.5 }).reason, /whole pixels/);
  const invalid = part({ border: { width: 1, color: [...RED, 1] } });
  assert.deepEqual(compare(invalid, painted(), { had: field({ line: RED }), has: field() }).found,
    [{ property: 'border colour', expected: 'rgb(231 0 11)', actual: 'rgb(229 229 229)', level: 'wrong' }]);
  // A border that both state is compared as stated.
  assert.deepEqual(compare(invalid, invalid, { had: field({ line: RED }), has: field(), canvas: false }).found, []);
});

test('a ring that is missing, of another colour, narrower or only in the pane is found', () => {
  const invalid = part({ ring: { from: 0, to: 3 } });
  const one = has => compare(invalid, painted(), { had: field({ ring: RED }), has }).found;
  assert.deepEqual(one(field()).map(f => [f.property, f.actual, f.level]), [['ring', 'missing', 'wrong']]);
  assert.deepEqual(one(field({ ring: RED, alpha: 0.1 })).map(f => [f.property, f.level]), [['ring colour', 'wrong']]);
  assert.deepEqual(one(field({ ring: RED, wide: 2 })), [{ property: 'ring', expected: '3 px wide', actual: '2 px wide', level: 'wrong' }]);
  assert.deepEqual(properties(compare(part(), painted(), { had: field(), has: field({ ring: RED }) })), ['ring']);
  assert.deepEqual(properties(compare(part(), painted(), { had: field({ ring: RED }), has: field({ ring: RED }) })), []);
  // The border of a box around, 2 px out, is no ring of the control.
  const around = [{ ...grow(BOX, 3), radius: 9, color: DARK }, { ...grow(BOX, 2), radius: 8, color: WHITE }, ...field()];
  assert.deepEqual(properties(compare(part(), painted(), { had: field(), has: around })), []);
  // Nor one where the ground is read.
  const further = [{ ...grow(BOX, 6), radius: 12, color: FIELD }, { ...grow(BOX, 5), radius: 11, color: WHITE }, ...field()];
  assert.deepEqual(properties(compare(part(), painted(), { had: field(), has: further })), []);
  const half = ringOf(paint(move(field({ ring: RED }), 0.5, 0.5)), 1, origin, { ...BOX, x: 20.5, y: 20.5 }, { from: 0, to: 3 }, [6, 6, 6, 6]);
  assert.ok(Math.abs(half.width - 3) < 0.3, String(half.width));
  // No side of the box is free of another control.
  const near = [grow(BOX, 8)];
  assert.match(ringOf(paint(field()), 1, origin, BOX, { from: 0, to: 3 }, [0, 0, 0, 0], near).reason, /another control/);
});

test('a line that a DOM pane draws inside its box is the reference\'s ring', () => {
  const popup = part({ border: { width: 0, color: null }, ring: { from: 0, to: 1 } });
  const bordered = part({ x: BOX.x - 1, y: BOX.y - 1, width: BOX.width + 2, height: BOX.height + 2 });
  const shapes = field({ ring: FIELD, alpha: 1, wide: 1, line: WHITE });
  assert.deepEqual(compare(popup, bordered, { had: shapes, has: shapes, canvas: false }).found.filter(f => f.property.startsWith('ring')), []);
});

test('a 1 px ring on half a pixel states no colour and no width, only that it is there', () => {
  const popup = part({ border: { width: 0, color: null }, ring: { from: 0, to: 1 } });
  const shapes = field({ ring: DARK, alpha: 0.1, wide: 1, line: WHITE });
  const result = compare(popup, painted({ x: BOX.x + 0.5, y: BOX.y + 0.5 }), { had: shapes, has: move(shapes, 0.5, 0.5) });
  assert.deepEqual(result.found, []);
  assert.ok(result.skipped.includes('ring colour: the line is not on whole pixels'), String(result.skipped));
});

// Crops of one capture: an invalid input, of which neither pane draws the ring.
test('the missing ring of a captured invalid input is named on both renderers', () => {
  const read = name => ({ image: decodePixels(readFileSync(new URL(`./structure-fixtures/invalid-ring-${name}.png`, import.meta.url))), origin });
  const input = (y, height, extra = {}) => ({ kind: 'input', label: 'Error', x: 10, y, width: 320, height, ...extra });
  const line = { width: 1, color: [...RED, 1] };
  const a = input(8.1, 32, { border: line, radius: [10, 10, 10, 10], ring: { from: 0, to: 3 } });
  const panes = { dom: input(8.6, 27, { border: line, radius: [8, 8, 8, 8] }), webgpu: input(8.1, 36, { border: null }) };
  for (const [name, b] of Object.entries(panes)) {
    const { found } = compareSurface([read('reference'), read(name)], 1, a, b, [reads(a), reads(b)], name === 'webgpu');
    assert.deepEqual(found.filter(f => f.property === 'ring').map(f => [f.actual, f.level]), [['missing', 'wrong']], name);
  }
});

test('compareStructure names the state, and the parts that share a colour once', () => {
  const four = [0, 1, 2, 3].map(i => ({ ...BOX, x: 20, y: 20 + i * 40 }));
  const page = extra => ({ rows: [{ id: 'e', x: 0, y: 0, width: 100, height: 200 }], texts: [], background: WHITE,
    controls: four.map((box, i) => part({ ...box, label: `n${i}`, ...extra })) });
  const image = fill => paint(four.flatMap(box => field({ box, fill })), 1, 200);
  const pane = page({ border: null });
  const ink = { scale: 1, images: [image(MUTED), image(WHITE)].map(picture => ({ image: picture, origin })) };
  const { findings } = compareStructure(page({ is: 'disabled' }), { ...pane, canvas: true }, ink);
  assert.deepEqual(findings.map(f => [f.part, f.property]), [['4 parts ("n0", "n1", "n2", …)', 'surface']]);
  const alone = compareStructure({ ...page({ is: 'disabled' }), controls: [part({ is: 'disabled' })] }, { ...pane, canvas: true, controls: [painted()] }, ink);
  assert.deepEqual(alone.findings.map(f => f.part), ['input "x", disabled']);
});
