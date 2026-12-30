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
function pixelsOf(image, box, scale, [x, y]) {
  const left = Math.floor((box.x - x) * scale), top = Math.floor((box.y - y) * scale);
  const right = Math.ceil((box.x + box.width + x) * scale), bottom = Math.ceil((box.y + box.height + y) * scale);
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
 * and both texts of a pair are measured in the higher.
 */
export function inkOf(image, scale, origin, item, stated, height = item.height) {
  if (item.clipped || item.capped) return { reason: 'the text is clipped' };
  if (stated === null) return { reason: 'the surface behind the text is not known' };
  const box = { x: origin.x + item.x, y: origin.y + item.y + (item.height - height) / 2, width: item.width, height };
  const around = pixelsOf(image, box, scale, AROUND), pixels = pixelsOf(image, box, scale, EDGE);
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
