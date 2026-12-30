// What a person sees of a control in a capture of a pane, without a browser: the
// colour of its surface, of the line of its border and of the ring outside it. A
// box is placed from `origin`, in an image of `scale` pixels per CSS pixel.
import { lineColourOf } from './viewer-edge.mjs';
import { groundOf } from './viewer-ink.mjs';

// The largest channel difference of a colour, out of 255.
export const COLOUR_SAME = 3;
export const COLOUR_SMALL = 16;
// So much of what is left of the inside must have one colour, and so many pixels.
const MAJORITY = 0.5;
const PIXELS_LEAST = 20;
// What is inside a control is left out when it covers no more than this of it: a
// larger one is the control's own surface, as the indicator of a checkbox.
const INNER_MOST = 0.6;
// Sizes that differ by more than this, or a fifth of the larger, make the two other
// controls: what is inside one is not where it is in the other.
const SIZE_SAME = 4;
// The band of a ring that only the pane may have, and the widths of one ring that
// are the same, in CSS pixels. A half pixel moves two opposite sides against each
// other and adds nothing; 1 px less is 1 px. See viewer-surface.test.mjs.
const RING = { from: 0, to: 3 };
export const RING_SAME = 0.6;

export const apart = (a, b) => Math.max(...a.map((v, i) => Math.abs(v - b[i])));
const median = list => [0, 1, 2].map(c => list.map(p => p[c]).sort((a, b) => a - b)[list.length >> 1]);
const pixelAt = ({ data, width, height, channels }, x, y) => {
  if (x < 0 || y < 0 || x >= width || y >= height) return null;
  const i = (Math.floor(y) * width + Math.floor(x)) * channels;
  return [data[i], data[i + 1], data[i + 2]];
};
export const colourWords = ([r, g, b, a = 1]) => `rgb(${r} ${g} ${b}${a < 1 ? ` / ${a}` : ''})`;
export const colourApart = difference => (difference <= COLOUR_SAME ? null : difference <= COLOUR_SMALL ? 'small' : 'wrong');

/**
 * `{ surface }`, the colour that most of the inside of `box` has, or `{ reason }`.
 * `inset` is left out along the edges, and `masks`, boxes placed from the box's
 * own corner, everywhere. `radius` are those of the four corners, all in CSS pixels.
 */
export function surfaceOf(image, scale, origin, box, { inset = 1, radius = [0, 0, 0, 0], masks = [] } = {}) {
  const left = (origin.x + box.x) * scale, top = (origin.y + box.y) * scale;
  const [width, height] = [box.width * scale, box.height * scale];
  const by = inset * scale;
  const [tl, tr, br, bl] = radius.map(r => Math.max(0, r * scale - by));
  const out = (x, y) => {
    const [w, h] = [width - 2 * by, height - 2 * by];
    const r = y < h / 2 ? (x < w / 2 ? tl : tr) : (x < w / 2 ? bl : br);
    const dx = r - Math.min(x, w - x), dy = r - Math.min(y, h - y);
    return dx > 0 && dy > 0 && Math.hypot(dx, dy) > r;
  };
  const covered = (x, y) => masks.some(m => x >= (m.x - 1) * scale && x <= (m.x + m.width + 1) * scale && y >= (m.y - 1) * scale && y <= (m.y + m.height + 1) * scale);
  const pixels = [];
  for (let y = Math.ceil(top + by - 0.25); y + 1 <= top + height - by + 0.25; y++) {
    for (let x = Math.ceil(left + by - 0.25); x + 1 <= left + width - by + 0.25; x++) {
      if (out(x + 0.5 - left - by, y + 0.5 - top - by) || covered(x + 0.5 - left, y + 0.5 - top)) continue;
      const pixel = pixelAt(image, x, y);
      if (!pixel) return { reason: 'the control reaches the edge of the picture' };
      pixels.push(pixel);
    }
  }
  if (pixels.length < PIXELS_LEAST * scale ** 2) return { reason: 'too little of the inside is left beside texts and controls' };
  const { colour, share } = groundOf(pixels);
  return share < MAJORITY ? { reason: 'no one colour has most of the inside, as with a picture or a gradient' } : { surface: colour };
}

/**
 * The band `from` to `to` CSS pixels outside `box`: `{ colour, ground, width }`,
 * the colour at its middle, that beyond it, and how wide the first is drawn, in
 * CSS pixels, over its straight sides. `near` are boxes that no side may run into.
 */
export function ringOf(image, scale, origin, box, { from, to }, radius = [0, 0, 0, 0], near = []) {
  const left = (origin.x + box.x) * scale, top = (origin.y + box.y) * scale;
  const right = left + box.width * scale, bottom = top + box.height * scale;
  const reach = Math.ceil(to * scale) + 2, mid = Math.floor(((from + to) / 2) * scale);
  const [tl, tr, br, bl] = radius.map(r => r * scale);
  const sides = [
    [left, right, tl, tr, (at, d) => [at, top - d]], [top, bottom, tr, br, (at, d) => [right + d, at]],
    [left, right, bl, br, (at, d) => [at, bottom + d]], [top, bottom, tl, bl, (at, d) => [left - d, at]],
  ];
  const profiles = [];
  for (const [start, end, a, b, place] of sides) {
    // A pill has no straight part: its middle is straight enough.
    let [first, last] = [start + a + 1, end - b - 1];
    if (last - first < 2) [first, last] = [(start + end) / 2 - 1, (start + end) / 2 + 1];
    const band = [place(first, 0), place(last, reach)].map(([x, y]) => [x / scale - origin.x, y / scale - origin.y]);
    const [x0, x1] = [band[0][0], band[1][0]].sort((p, q) => p - q), [y0, y1] = [band[0][1], band[1][1]].sort((p, q) => p - q);
    if (near.some(n => n.x < x1 - 0.5 && n.x + n.width > x0 + 0.5 && n.y < y1 - 0.5 && n.y + n.height > y0 + 0.5)) continue;
    const profile = [];
    for (let d = 0; d <= reach; d++) {
      const found = [];
      for (let at = Math.floor(first) + 0.5; at < last; at++) {
        const pixel = pixelAt(image, ...place(at, d + 0.5));
        if (pixel) found.push(pixel);
      }
      if (!found.length) break;
      profile.push(median(found));
    }
    if (profile.length > reach) profiles.push(profile);
  }
  if (!profiles.length) return { reason: 'another control or the edge of the picture is where the ring would be' };
  const colour = median(profiles.map(p => p[mid])), ground = median(profiles.map(p => p[reach]));
  const line = colour.map((v, i) => v - ground[i]), length = line.reduce((sum, v) => sum + v * v, 0);
  const covered = profile => profile.slice(0, reach).reduce((sum, pixel) => sum
    + (length ? Math.min(1, Math.max(0, pixel.reduce((all, v, i) => all + (v - profile[reach][i]) * line[i], 0) / length)) : 0), 0);
  // What the two pixels at the edge differ from the ground by, the lesser: a ring starts at its box.
  const solid = Math.min(...[0, 1].map(d => apart(median(profiles.map(p => p[d])), ground)));
  // A thinner band than 2 px has a pixel of its own only from a box on whole pixels.
  const smoothed = (to - from) * scale < 2 && [left, top, right, bottom].some(v => Math.abs(v - Math.round(v)) > 0.25);
  return { colour, ground, solid, ...(smoothed && { smoothed }), width: profiles.reduce((sum, p) => sum + covered(p), 0) / profiles.length / scale };
}

const inside = (item, box) => item.x >= box.x - 1 && item.y >= box.y - 1 && item.x + item.width <= box.x + box.width + 1 && item.y + item.height <= box.y + box.height + 1;
const relative = (item, box) => ({ x: item.x - box.x, y: item.y - box.y, width: item.width, height: item.height });

/** Of the texts and controls of one side, what lies on the surface of `box`, placed from its corner. */
const onSurface = ({ texts, controls }, box) => [
  ...texts.filter(t => inside(t, box)),
  ...controls.filter(c => c !== box && inside(c, box) && c.width * c.height <= INNER_MOST * box.width * box.height),
].map(item => relative(item, box));
/** The other controls beside `box`: none that holds it or lies in it. */
const beside = ({ controls }, box) => controls.filter(c => c !== box && !inside(c, box) && !inside(box, c));

/**
 * What differs in the surface, the border and the ring of one pair of controls:
 * `{ found, skipped, seen }`, `found` being `{ property, expected, actual, level }`
 * and `seen`, of each side, the colours `{ surface, border, ring }` that could be
 * read or are stated, `ring` being null where there is none.
 * `pictures` are `{ image, origin }` of the reference and the pane, `reads` their
 * `{ texts, controls }`, and `a` and `b` the control in each. `canvas` states no
 * border: there the reference's says where to look.
 */
export function compareSurface(pictures, scale, a, b, reads, canvas, acts = true) {
  const found = [], skipped = [], seen = [{}, {}];
  const see = (property, i, colour) => { if (colour !== undefined) seen[i][property] = colour; };
  const add = (property, expected, actual, level) => level && found.push({ property, expected, actual, level });
  const colours = (property, expected, actual) => add(property, colourWords(expected), colourWords(actual), colourApart(apart(expected, actual)));
  // Another size can be another part, as a whole row for the circle in it: no box to look at.
  if (['width', 'height'].some(size => Math.abs(a[size] - b[size]) > Math.max(SIZE_SAME, a[size] / 5, b[size] / 5))) return { found, seen, skipped: ['surface, border and ring: the two controls have other sizes'] };
  const sides = [[pictures[0], a], [pictures[1], b]];
  const edges = a.border && typeof a.border === 'object' ? a.border.edges ?? [a.border] : [];
  const wide = Math.max(0, ...edges.map(edge => edge.width));
  const radius = a.radius ?? a.corners;
  const masks = [a, b].flatMap((box, i) => onSurface(reads[i], box));
  const [had, has] = sides.map(([{ image, origin }, box]) => surfaceOf(image, scale, origin, box, { inset: wide + 1, radius, masks }));
  [had, has].forEach(({ surface }, i) => see('surface', i, surface));
  [a, b].forEach(({ border }, i) => see('border', i, border?.width ? border.color : undefined));
  if (had.reason || has.reason) skipped.push(`surface: ${had.reason ?? has.reason}`);
  else colours('surface', had.surface, has.surface);

  // Of a border that both state, the stated colours are compared.
  if (canvas && b.border === null && wide) {
    const [first] = edges;
    if (a.border.edges || first.style) skipped.push('border colour: the sides differ, or the line is dashed or dotted');
    else {
      const line = sides.map(([{ image, origin }, box]) => lineColourOf(image, scale, origin, box, { width: wide, radius: radius ?? [0, 0, 0, 0], color: first.color }));
      line.forEach(({ colour }, i) => see('border', i, colour));
      if (line[0].reason || line[1].reason) skipped.push(`border colour: ${line[0].reason ?? line[1].reason}`);
      else colours('border colour', line[0].colour, line[1].colour);
    }
  }

  const near = [a, b].flatMap((box, i) => beside(reads[i], box).map(c => relative(c, box)));
  // A pane can draw the reference's ring as a border: then its box holds the line.
  const held = !canvas && a.ring && !b.ring && b.border?.width === a.ring.to - a.ring.from ? b.border.width : 0;
  const rings = sides.map(([{ image, origin }, box], i) => {
    const by = i ? held : 0;
    const outer = { x: box.x + by, y: box.y + by, width: box.width - 2 * by, height: box.height - 2 * by };
    return ringOf(image, scale, origin, outer, a.ring ?? RING, radius, near.map(n => ({ ...n, x: n.x + box.x, y: n.y + box.y })));
  });
  const reason = rings[0].reason ?? rings[1].reason;
  if (reason) {
    if (a.ring) skipped.push(`ring: ${reason}`);
    return { found, skipped, seen };
  }
  const contrast = rings.map(ring => apart(ring.colour, ring.ground));
  const [expected, actual] = rings;
  rings.forEach((ring, i) => see('ring', i, contrast[i] <= COLOUR_SAME ? null : ring.smoothed ? undefined : ring.colour));
  if (a.ring && contrast[0] > COLOUR_SAME) {
    if (contrast[1] <= COLOUR_SAME) add('ring', 'present', 'missing', 'wrong');
    // Neither a colour nor a width that only the smoothing made.
    else if (expected.smoothed || actual.smoothed) skipped.push('ring colour: the line is not on whole pixels');
    else {
      colours('ring colour', expected.colour, actual.colour);
      const words = ring => `${Math.round(ring.width * 10) / 10} px wide`;
      add('ring', words(expected), words(actual), Math.abs(actual.width - expected.width) > RING_SAME ? 'wrong' : null);
    }
  } else if (a.ring) skipped.push('ring: the reference shows none where it states one');
  // A soft shadow is fainter than any ring of a theme.
  // Beside what does not act, as a line in a menu, a highlight would look like one.
  // The border of a box around, a few pixels out, is not one: not where the band is the
  // reference's colour and only the ground differs, nor a line that stands off the box.
  else if (acts && contrast[0] <= COLOUR_SAME && contrast[1] > COLOUR_SMALL && actual.solid > COLOUR_SMALL && apart(actual.colour, expected.colour) > COLOUR_SMALL) add('ring', 'missing', 'present', 'wrong');
  return { found, skipped, seen };
}
