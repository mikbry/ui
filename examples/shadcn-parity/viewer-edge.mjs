// The line of a border in a capture of a pane, without a browser. Along the normal
// of the outline, at steps along its straight sides and around its corners, the
// coverage of the border's colour is summed, in device pixels. Smoothing keeps
// that sum wherever the line lies; a thin line does not, nor does a rough one.

// The line is looked for this far in and out of the box, in CSS pixels.
const SEARCH = 2;
// Along the outline and along its normal, in device pixels.
const STEP = 0.5;
const FINE = 0.25;
// The surface on each side of the line is read this far beyond half its width.
const BESIDE = 2;
// And to look for it closer, so that a ring beside it is no line of its own.
const NEAR = 1;
// Largest channel differences, of 255: of the border with the surfaces beside it, and
// of the two surfaces where a translucent border does not say which lies under it.
const CONTRAST = 16;
const SURFACE_SAME = 8;
// Pixels of one colour.
const SAME = 3;
// The least coverage, in the middle of a side, that is a line.
const LINE_LEAST = 0.15;
// Of the steps of a side, so many must have been measured.
const SIDE_LEAST = 0.6;

const mean = list => list.reduce((sum, v) => sum + v, 0) / list.length;

/** The colour at a point of the image, between the four pixels around it; null outside. */
function sample(image, x, y) {
  const u = x - 0.5, v = y - 0.5, left = Math.floor(u), top = Math.floor(v);
  if (left < 0 || top < 0 || left + 1 >= image.width || top + 1 >= image.height) return null;
  const fx = u - left, fy = v - top, { data, channels } = image;
  const i = (top * image.width + left) * channels, j = i + image.width * channels;
  return [0, 1, 2].map(c => (data[i + c] * (1 - fx) + data[i + channels + c] * fx) * (1 - fy)
    + (data[j + c] * (1 - fx) + data[j + channels + c] * fx) * fy);
}

/** The surfaces beside `t` on the normal at `p`, and the line from between them to the border's colour. */
function around(image, p, t, half, color) {
  const at = s => sample(image, p.x + p.nx * s, p.y + p.ny * s);
  const inner = at(t - half), outer = at(t + half);
  if (!inner || !outer) return { reason: 'the edge reaches the edge of the picture' };
  const [r, g, b, alpha] = color;
  if (alpha < 1 && inner.some((v, i) => Math.abs(v - outer[i]) > SURFACE_SAME)) return { reason: 'the surface under a translucent border is not known' };
  const d = [r, g, b].map((v, i) => v * alpha + inner[i] * (1 - alpha) - (inner[i] + outer[i]) / 2);
  if (Math.max(...d.map(Math.abs)) < CONTRAST) return { reason: 'too little contrast between the border and what is beside it' };
  const length = d.reduce((sum, v) => sum + v * v, 0);
  const along = (pixel, from) => d.reduce((sum, v, i) => sum + v * (pixel[i] - from[i]), 0) / length;
  return { at, inner, outer, along };
}

/** The sum of coverage along the normal at `p`, about the middle of what is there, from `start` on. */
function thicknessAt(image, p, half, color, start) {
  let t = start, sum = 0;
  for (let round = 0; round < 3; round++) {
    const beside = around(image, p, t, half, color);
    if (beside.reason) return beside;
    let weight = 0, moment = 0;
    sum = 0;
    for (let s = t - half + FINE / 2; s < t + half; s += FINE) {
      const pixel = beside.at(s);
      if (!pixel) return { reason: 'the edge reaches the edge of the picture' };
      const covered = beside.along(pixel, s < t ? beside.inner : beside.outer);
      sum += covered * FINE;
      weight += Math.max(0, covered);
      moment += Math.max(0, covered) * s;
    }
    if (weight * FINE > 0.25) t = Math.min(start + 1, Math.max(start - 1, moment / weight));
  }
  return { thickness: sum };
}

/**
 * The steps of the middle line of a border `wide` inside `box`, all in device
 * pixels: four straight sides from the top on, and the four corners from the top
 * right on, each a list of `{ x, y, nx, ny }` with the outward normal.
 */
function outline({ x, y, width, height }, radius, wide) {
  const [right, bottom] = [x + width, y + height];
  const [tl, tr, br, bl] = radius;
  // A square corner is a mitre, and no part of a side.
  const end = r => Math.max(r, 2 * wide + 1);
  const run = (from, to, point) => {
    const list = [];
    for (let at = from + STEP / 2; at < to; at += STEP) list.push(point(at));
    return list;
  };
  const corner = (r, cx, cy, from) => (r <= wide / 2 ? [] : run(0, (Math.PI / 2) * (r - wide / 2), at => {
    const angle = from + at / (r - wide / 2);
    const [nx, ny] = [Math.cos(angle), Math.sin(angle)];
    return { x: cx + nx * (r - wide / 2), y: cy + ny * (r - wide / 2), nx, ny };
  }));
  return {
    sides: [
      run(x + end(tl), right - end(tr), at => ({ x: at, y: y + wide / 2, nx: 0, ny: -1 })),
      run(y + end(tr), bottom - end(br), at => ({ x: right - wide / 2, y: at, nx: 1, ny: 0 })),
      run(x + end(bl), right - end(br), at => ({ x: at, y: bottom - wide / 2, nx: 0, ny: 1 })),
      run(y + end(tl), bottom - end(bl), at => ({ x: x + wide / 2, y: at, nx: -1, ny: 0 })),
    ],
    corners: [
      corner(tr, right - tr, y + tr, -Math.PI / 2), corner(br, right - br, bottom - br, 0),
      corner(bl, x + bl, bottom - bl, Math.PI / 2), corner(tl, x + tl, y + tl, Math.PI),
    ],
  };
}

/**
 * How far out of its place the line of one side lies, from the middle of the side;
 * null where there is no line, `{ reason }` where that cannot be told.
 */
function offsetOf(image, points, half, color, reach) {
  const middle = points.slice(Math.floor(points.length / 4), Math.ceil((points.length * 3) / 4));
  const scores = [];
  let reason = null;
  for (let t = -reach; t <= reach; t += FINE) {
    const found = [];
    for (const p of middle) {
      const beside = around(image, p, t, half, color);
      const pixel = beside.reason ? null : beside.at(t);
      if (pixel) found.push(beside.along(pixel, beside.inner.map((v, i) => (v + beside.outer[i]) / 2)));
      else reason = beside.reason;
    }
    if (found.length > middle.length / 2) scores.push({ t, score: mean(found) });
  }
  if (!scores.length) return { reason };
  const best = Math.max(...scores.map(s => s.score));
  return best < LINE_LEAST ? null : { offset: mean(scores.filter(s => s.score >= best * 0.98).map(s => s.t)) };
}

/**
 * The thickness at each step of the border of `item` in `image`, which has `scale`
 * pixels per CSS pixel and where `item` is placed from `origin`: `{ sides, corners }`,
 * a side being `{ values }` or `{ reason }`. `widths` are those of the four sides in
 * CSS pixels, `radius` of the four corners, and `color` that of the line.
 */
export function edgeOf(image, scale, origin, item, { widths, radius, color }) {
  const box = { x: (origin.x + item.x) * scale, y: (origin.y + item.y) * scale, width: item.width * scale, height: item.height * scale };
  const wide = Math.max(...widths) * scale, half = wide / 2 + BESIDE;
  const radii = radius.map(r => r * scale);
  // Each side is moved to where its line is.
  const found = outline(box, radii, wide).sides.map((points, i) => {
    if (!widths[i]) return { reason: 'the side has no border' };
    // A pill has no straight part at its ends.
    if (!points.length) return { reason: 'the side is too short', short: true };
    return offsetOf(image, points, wide / 2 + NEAR, color, SEARCH * scale);
  });
  const [top, right, bottom, left] = found.map(side => side?.offset ?? 0);
  const placed = outline({ x: box.x - left, y: box.y - top, width: box.width + left + right, height: box.height + top + bottom }, radii, wide);
  // Another radius than drawn puts a corner elsewhere: each step of it finds its line.
  const start = p => offsetOf(image, [p], wide / 2 + NEAR, color, SEARCH * scale)?.offset ?? 0;
  const read = (points, there, from = () => 0) => {
    // A line that is nowhere has no thickness.
    if (there === null) return { values: points.map(() => 0) };
    if (there.reason) return there;
    const results = points.map(p => thicknessAt(image, p, half, color, from(p)));
    const values = results.filter(r => !r.reason).map(r => r.thickness);
    return values.length >= points.length * SIDE_LEAST && values.length ? { values } : { reason: results.find(r => r.reason)?.reason ?? 'the side is too short' };
  };
  return {
    sides: placed.sides.map((points, i) => read(points, found[i])),
    // The corner after side `i` is between it and the next.
    corners: placed.corners.map((points, i) => read(points, found[i] === null && found[(i + 1) % 4] === null ? null : {}, start)),
  };
}

/**
 * `{ colour }` of the line of the border of `item`, `width` CSS pixels wide, as
 * the image paints it, or `{ reason }`. Only pixels that the line covers whole
 * count: no colour that only the smoothing made. `color` is that which the line
 * is looked for by; where none is found, it is read where the box puts it.
 */
export function lineColourOf(image, scale, origin, item, { width, radius, color }) {
  const box = { x: (origin.x + item.x) * scale, y: (origin.y + item.y) * scale, width: item.width * scale, height: item.height * scale };
  const wide = width * scale, reach = Math.ceil(wide / 2) + 2;
  const alike = (a, b) => a.every((v, i) => Math.abs(v - b[i]) <= SAME);
  const colours = [];
  let steps = 0, bare = false;
  for (const points of outline(box, radius.map(r => r * scale), wide).sides) {
    if (!points.length) continue;
    const there = offsetOf(image, points, wide / 2 + NEAR, color, SEARCH * scale)?.offset ?? 0;
    for (const p of points.filter((_, i) => i % Math.round(1 / STEP) === 0)) {
      // Whole pixels along the normal, about the middle of the line.
      const pixels = [];
      for (let s = -reach; s <= reach; s++) {
        const [x, y] = [p.x + p.nx * (there + s), p.y + p.ny * (there + s)].map(v => Math.floor(v) + 0.5);
        pixels.push(sample(image, x, y));
      }
      if (pixels.some(pixel => !pixel)) return { reason: 'the edge reaches the edge of the picture' };
      steps++;
      const [inner, outer] = [pixels[0], pixels.at(-1)];
      const run = pixels.filter(pixel => !alike(pixel, inner) && !alike(pixel, outer));
      if (run.length === Math.round(wide) && run.every(pixel => alike(pixel, run[0]))) colours.push(run[0]);
      else if (!run.length && alike(inner, outer)) colours.push(inner);
      else if (!run.length) bare = true;
    }
  }
  if (!colours.length || colours.length < steps * SIDE_LEAST) {
    return { reason: bare ? 'the border has the colour of a surface beside it' : 'the line is not on whole pixels' };
  }
  return { colour: [0, 1, 2].map(c => Math.round(colours.map(p => p[c]).sort((a, b) => a - b)[colours.length >> 1])) };
}

// The reference's side shows its line whole where its thickness is about that stated.
const WHOLE = [0.7, 1.35];
// A translucent one that is further off lies on another surface than is beside it: its
// colour is not known, and so is no thickness.
const WHOLE_TRANSLUCENT = [0.85, 1.15];
// How much thinner or thicker than the reference's, as a share, and how much rougher
// in device pixels, is the same. See the controls in viewer-structure.test.mjs.
export const EDGE_SAME = 0.15;
export const ROUGH_SAME = 0.04;

/** The standard deviation of the thickness along the way. */
const roughness = values => Math.sqrt(mean(values.map(v => (v - mean(values)) ** 2)));

const isWhole = (side, width, [least, most]) => Boolean(side.values?.length) && mean(side.values) >= width * least && mean(side.values) <= width * most;

/**
 * `{ expected, actual }` of the border of two sides, each `{ thickness, roughness }`
 * over what both have, or `{ reason }`. `reference` and `pane` are as `edgeOf`
 * gives them, `wide` is the stated width of each side in device pixels, and
 * `translucent` says that the reference's line is.
 */
export function compareEdge(reference, pane, wide, translucent = false) {
  const range = translucent ? WHOLE_TRANSLUCENT : WHOLE;
  const whole = reference.sides.map((side, i) => isWhole(side, wide[i], range));
  // A side without a straight part does not speak for the corners beside it.
  const open = i => whole[i] || reference.sides[i].short;
  const usable = [
    ...reference.sides.map((side, i) => [side, pane.sides[i], whole[i]]),
    ...reference.corners.map((side, i) => [side, pane.corners[i], isWhole(side, wide[i], range) && open(i) && open((i + 1) % 4)]),
  ];
  const kept = usable.filter(([a, b, shown]) => shown && a.values?.length && b.values?.length);
  if (!kept.length) {
    const reason = [...reference.sides, ...pane.sides].find(side => side.reason)?.reason;
    return { reason: reason ?? 'no side of the reference shows its line whole' };
  }
  const [expected, actual] = [0, 1].map(i => {
    const values = kept.flatMap(pair => pair[i].values);
    // Noise about no line at all can sum to less than nothing.
    return { thickness: Math.max(0, mean(values)), roughness: roughness(values) };
  });
  return { expected, actual };
}
