import assert from 'node:assert/strict';

export const cropSize = 40;
export const visualTolerance = 8;
const rgb = (pixels, x, y) => pixels.slice((y * cropSize + x) * 4, (y * cropSize + x) * 4 + 3);

// Compositor RGB bytes, independent of layout/debug sizes. A visual-diff
// tolerance is not a visibility floor: dim disabled paint can be <=8 bytes
// from its background. Keep that result explicit; measure geometry separately.
export function midline(pixels, horizontal, tolerance) {
  assert.equal(pixels.length, cropSize * cropSize * 4);
  const background = horizontal ? rgb(pixels, 0, 20) : rgb(pixels, 20, 0);
  const deltas = Array.from({ length: cropSize }, (_, p) => Math.max(...
    (horizontal ? rgb(pixels, p, 20) : rgb(pixels, 20, p)).map((v, c) => Math.abs(v - background[c]))));
  const ink = deltas.flatMap((d, p) => d > tolerance ? [p] : []);
  return { extent: ink.length ? { first: ink[0], last: ink.at(-1), span: ink.at(-1) - ink[0] + 1 } : null,
    maxChannelDelta: Math.max(...deltas), background };
}

export function measurePaint(pixels) {
  const horizontal = midline(pixels, true, visualTolerance);
  const vertical = midline(pixels, false, visualTolerance);
  return {
    paint: { horizontal: horizontal.extent, vertical: vertical.extent,
      background: rgb(pixels, 0, 0), center: rgb(pixels, 20, 20), inset: rgb(pixels, 15, 20) },
    contrast: { tolerance: visualTolerance, horizontal, vertical },
    // Exact byte differences are usable for geometry on this uniform fixture
    // background. Never feed this threshold into the DOM visual comparison.
    geometry: { tolerance: 0, horizontal: midline(pixels, true, 0).extent,
      vertical: midline(pixels, false, 0).extent },
  };
}

export function assertBoxGeometry(pixels, size) {
  const { geometry } = measurePaint(pixels);
  const expected = { first: (cropSize - size) / 2, last: (cropSize + size) / 2 - 1, span: size };
  for (const axis of ['horizontal', 'vertical'])
    assert.deepEqual(geometry[axis], expected, `${axis}: independently painted ${size}px centered box`);
  return geometry;
}

// Run on the actual screenshot bytes, not a reconstruction from the expected
// size. A blank crop, wrong size and displaced crop must all fail the proof.
export function geometryNegativeControls(pixels, size) {
  assert.throws(() => assertBoxGeometry(pixels, size === 16 ? 18 : 16));
  const blank = Array.from({ length: cropSize * cropSize }, () => [...pixels.slice(0, 3), 255]).flat();
  assert.throws(() => assertBoxGeometry(blank, size));
  for (const horizontal of [true, false]) {
    const shifted = blank.slice();
    for (let y = 0; y < cropSize - 2; y++) for (let x = 0; x < cropSize - 2; x++) {
      const from = (y * cropSize + x) * 4;
      const to = ((y + (horizontal ? 0 : 2)) * cropSize + x + (horizontal ? 2 : 0)) * 4;
      shifted.splice(to, 4, ...pixels.slice(from, from + 4));
    }
    assert.throws(() => assertBoxGeometry(shifted, size));
  }
  return ['wrong-size', 'blank', 'shift-x-2', 'shift-y-2'];
}
