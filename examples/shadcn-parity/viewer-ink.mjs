// The ink of a text in a capture of a pane, without a browser: for each pixel of
// its box, how far it lies on the line from the ground's colour to the text's
// colour, 0 to 1, summed, in CSS px². Stated size, weight and colour can be equal
// and a text still be drawn lighter.

// How much more or less ink than the reference's is the same. Of texts in the
// reference's font, one moved by up to half a pixel changed it by 1.2 % at most, and
// weight 400 against 500 by 8 % at least, both at 1x and at 2x.
export const INK_SAME = 0.05;
// Around the box of a text, for the edges that are smoothed; above and below also
// for the tails that reach out of a line box.
const EDGE = [1, 2];
// The ground is read a little further out, and must be this much of what is there.
const AROUND = [2, 3];
const GROUND_SHARE = 0.4;
// Largest channel differences, of 255: of one ground with another, and of a text with its ground.
const GROUND_SAME = 8;
const CONTRAST = 32;
// A pixel this far off the line is of something else; so many of the box's pixels may be.
// Chrome on Linux smooths letters by colour: left and right of a stem the channels are
// off to opposite sides. So a pixel is judged by the mean of it and its neighbours in the row.
const OFF_LINE = 40;
const OFF_SHARE = 0.01;
// Less ink than this in the reference's, as of a full stop, tells nothing.
export const INK_LEAST = 4;

const apart = (a, b) => Math.max(...a.map((v, i) => Math.abs(v - b[i])));

/** The box grown by `by` CSS pixels, in pixels of the image; null where it leaves the image. */
function pixelsOf(image, box, scale, [x, y], rows) {
  const left = Math.floor((box.x - x) * scale), right = Math.ceil((box.x + box.width + x) * scale);
  let [top, bottom] = [Math.floor((box.y - y) * scale), Math.ceil((box.y + box.height + y) * scale)];
  if (rows) [top, bottom] = [Math.max(top, rows.within[0], rows.own?.[0] ?? -Infinity), Math.min(bottom, rows.within[1], rows.own?.[1] ?? Infinity)];
  if (left < 0 || top < 0 || right > image.width || bottom > image.height) return null;
  const out = [];
  for (let y = top; y < bottom; y++) {
    for (let x = left; x < right; x++) {
      const i = (y * image.width + x) * image.channels;
      out.push([image.data[i], image.data[i + 1], image.data[i + 2]]);
    }
  }
  return Object.assign(out, { width: right - left });
}

/** The box that a text of `height` is measured in, placed in the image. */
const boxOf = (origin, item, height) => ({ x: origin.x + item.x, y: origin.y + item.y + (item.height - height) / 2, width: item.width, height });

/**
 * For two texts that stand on a surface `{ y, height }`, the inside of its
 * borders: null where neither window leaves it. Else, for each, the rows to
 * measure: the reference's, cut to its surface, and as many from the top of the
 * other surface. A page beyond a surface can have the colour of its text.
 */
export function inkRows(scale, origins, items, height, surfaces) {
  const sides = surfaces.map((surface, i) => {
    const top = (origins[i].y + surface.y) * scale, box = boxOf(origins[i], items[i], height);
    // Rows that lie wholly on the surface.
    const within = [Math.ceil(top - 0.01), Math.floor(top + surface.height * scale + 0.01)];
    return { within, window: [Math.floor((box.y - EDGE[1]) * scale), Math.ceil((box.y + height + EDGE[1]) * scale)] };
  });
  if (sides.every(({ within, window }) => window[0] >= within[0] && window[1] <= within[1])) return null;
  const [{ within: [first], window }] = sides;
  const room = Math.min(...sides.map(({ within }) => within[1] - within[0]));
  const from = Math.max(0, window[0] - first), to = Math.min(room, window[1] - first);
  return sides.map(({ within }) => ({ within, own: [within[0] + from, within[0] + to] }));
}

/** The colour that most of the pixels have, and its share of them. */
export function groundOf(pixels) {
  const counts = new Map();
  for (const [r, g, b] of pixels) {
    const key = (r << 16) | (g << 8) | b;
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const [key] = [...counts].reduce((a, b) => (b[1] > a[1] ? b : a));
  const colour = [key >> 16, (key >> 8) & 255, key & 255];
  return { colour, share: pixels.filter(p => apart(p, colour) <= 3).length / pixels.length };
}

/**
 * `{ ink }` of the text `item`, or `{ reason }` where it cannot be told. `image`
 * has `scale` pixels per CSS pixel, and `item` is placed from its `origin`.
 * `stated` is the surface that a page names behind the text. The box is `height`
 * high about the middle of the item: two panes state line boxes of other heights,
 * and both texts of a pair are measured in the higher. `rows` is what `inkRows`
 * gives for this one.
 */
export function inkOf(image, scale, origin, item, stated, height = item.height, rows = null) {
  if (item.clipped || item.capped) return { reason: 'the text is clipped' };
  if (stated === null) return { reason: 'the surface behind the text is not known' };
  const box = boxOf(origin, item, height);
  const around = pixelsOf(image, box, scale, AROUND, rows && { within: rows.within });
  const pixels = pixelsOf(image, box, scale, EDGE, rows);
  if (!around || !pixels) return { reason: 'the text reaches the edge of the picture' };
  const { colour: ground, share } = groundOf(around);
  if (share < GROUND_SHARE) return { reason: 'a picture or no one colour is behind the text' };
  if (stated && apart(ground, stated) > GROUND_SAME) return { reason: 'another colour is behind the text than the page states' };
  const [r, g, b, alpha] = item.color;
  const line = [r, g, b].map((v, i) => (v - ground[i]) * alpha);
  if (Math.max(...line.map(Math.abs)) < CONTRAST) return { reason: 'too little contrast between the text and its ground' };
  const length = line.reduce((sum, v) => sum + v * v, 0);
  let ink = 0;
  const beside = pixels.map(pixel => {
    const from = pixel.map((v, i) => v - ground[i]);
    const at = Math.min(1, Math.max(0, from.reduce((sum, v, i) => sum + v * line[i], 0) / length));
    ink += at;
    return from.map((v, i) => v - at * line[i]);
  });
  const off = beside.filter((_, n) => {
    const column = n % pixels.width;
    const near = beside.slice(n - (column > 0), n + 1 + (column < pixels.width - 1));
    return Math.hypot(...line.map((_, i) => near.reduce((sum, v) => sum + v[i], 0) / near.length)) > OFF_LINE;
  }).length;
  if (off > OFF_SHARE * pixels.length) return { reason: 'something else is drawn in the box of the text' };
  return { ink: ink / scale ** 2 };
}
