// #1214: the capture matrix's two metrics, as pure functions over decoded
// pixels. Definitions: README.md "Capture matrix".
import { inflateSync } from 'node:zlib';
import { decodePng } from './compare-lib.mjs';

/** Decodes a non-interlaced 8-bit RGB/RGBA PNG to `{ width, height, channels, data, at(x, y) -> [r, g, b] }`. */
export function decodePixels(bytes) {
  const info = decodePng(bytes);
  if (!info.ok) throw new Error(`cannot decode PNG: ${info.reason}`);
  const buf = Buffer.from(bytes);
  const idat = [];
  let channels = 3;
  for (let offset = 8; offset + 12 <= buf.length;) {
    const length = buf.readUInt32BE(offset);
    const type = buf.toString('latin1', offset + 4, offset + 8);
    if (type === 'IHDR') channels = buf[offset + 8 + 9] === 6 ? 4 : 3;
    if (type === 'IDAT') idat.push(buf.subarray(offset + 8, offset + 8 + length));
    offset += 12 + length;
  }
  const { width, height } = info;
  const stride = width * channels;
  const raw = inflateSync(Buffer.concat(idat));
  const data = Buffer.alloc(stride * height);
  const paeth = (a, b, c) => {
    const p = a + b - c;
    const [da, db, dc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)];
    if (da <= db && da <= dc) return a;
    return db <= dc ? b : c;
  };
  for (let y = 0; y < height; y += 1) {
    const filter = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x += 1) {
      const i = y * stride + x;
      const a = x >= channels ? data[i - channels] : 0;
      const b = y ? data[i - stride] : 0;
      const c = y && x >= channels ? data[i - stride - channels] : 0;
      const predictor = filter === 1 ? a : filter === 2 ? b : filter === 3 ? (a + b) >> 1 : filter === 4 ? paeth(a, b, c) : 0;
      data[i] = (raw[y * (stride + 1) + 1 + x] + predictor) & 255;
    }
  }
  return {
    width,
    height,
    channels,
    data,
    at(x, y) {
      if (x < 0 || y < 0 || x >= width || y >= height) return null;
      const i = y * stride + x * channels;
      return [data[i], data[i + 1], data[i + 2]];
    },
  };
}

const distance = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

/** Smallest colour distance (RGB, 0..441) at which an edge or a text line is told apart. */
export const MIN_CONTRAST = 8;

/**
 * Text ink: the sum over the line's bounds of |pixel - background| divided by
 * |text colour - background|, in "fully covered pixels". The background is the
 * most frequent colour inside the bounds.
 */
export function textInk(image, bounds, color) {
  const x0 = Math.floor(bounds.x);
  const x1 = Math.ceil(bounds.x + bounds.width);
  const y0 = Math.floor(bounds.y);
  const y1 = Math.ceil(bounds.y + bounds.height);
  const pixels = [];
  const counts = new Map();
  for (let y = y0; y < y1; y += 1) {
    for (let x = x0; x < x1; x += 1) {
      const p = image.at(x, y);
      if (!p) return { reason: 'the text bounds leave the image' };
      pixels.push(p);
      const key = (p[0] << 16) | (p[1] << 8) | p[2];
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
  }
  if (pixels.length === 0) return { reason: 'the text bounds are empty' };
  const [mode] = [...counts].reduce((best, entry) => (entry[1] > best[1] ? entry : best));
  const background = [mode >> 16, (mode >> 8) & 255, mode & 255];
  const full = distance(color, background);
  if (full < MIN_CONTRAST) return { reason: `the text colour is indistinguishable from its background (distance ${full.toFixed(1)})` };
  const ink = pixels.reduce((sum, p) => sum + distance(p, background), 0) / full;
  return { ink, background };
}

export const CORNERS = ['topLeft', 'topRight', 'bottomRight', 'bottomLeft'];
export const MAX_ROWS = 16;

/**
 * One corner. Each pixel row is scanned from just outside the box inward, to
 * where the colour first covers half the way from the outside level to the edge
 * (border, or fill) level. The inset is that point measured from the same
 * point on the middle row, where the side is straight.
 *
 * Top corners: rows run down from the top edge; "outside" is the pixel beside
 * the box on that same row (so a focus halo is part of the outside level) and
 * "edge" the pixel at the middle of that vertical side.
 *
 * Bottom corners: rows run up from the bottom edge; both levels are read at the
 * middle of the bottom side, "outside" just below the box. That is where a
 * downward shadow is darkest, so the shadow can never pass for the edge; when
 * it is as dark as the border, no edge can be told apart and that is reported.
 */
function cornerInsets(image, box, corner) {
  const right = corner.endsWith('Right');
  const bottom = corner.startsWith('bottom');
  const edgeX = right ? box.x + box.width : box.x;
  const dirX = right ? -1 : 1;
  const firstColumn = right ? Math.ceil(edgeX) - 1 : Math.floor(edgeX);
  const firstRow = bottom ? Math.round(box.y + box.height) - 1 : Math.round(box.y);
  const rows = Math.min(MAX_ROWS, Math.floor(box.height / 2));
  const maxSteps = Math.min(48, Math.floor(box.width / 2));
  const midX = Math.floor(box.x + box.width / 2);
  const midY = Math.floor(box.y + box.height / 2);
  // The side pixel: the column whose centre is just inside the box.
  const sideColumn = right ? Math.round(edgeX) - 1 : Math.round(edgeX);
  const edge = bottom ? image.at(midX, firstRow) : image.at(sideColumn, midY);
  const below = bottom ? image.at(midX, Math.ceil(box.y + box.height)) : null;
  if (!edge || (bottom && !below)) return { reason: 'the box or its surround leaves the image' };
  const atBottom = bottom ? 'bottom' : 'top';
  const lowContrast = `no distinguishable edge at the ${atBottom} corners (contrast between edge and outside below ${MIN_CONTRAST})`;
  // Where row `y`, scanned from outside, first covers half the way to `level`.
  const crossingOf = (y, outside, level) => {
    const axis = level.map((v, i) => v - outside[i]);
    const length = axis.reduce((sum, v) => sum + v * v, 0);
    let previous = 0;
    for (let step = 0; step < maxSteps; step += 1) {
      const p = image.at(firstColumn + dirX * step, y);
      if (!p) return null;
      const t = p.reduce((sum, v, i) => sum + (v - outside[i]) * axis[i], 0) / length;
      if (t >= 0.5) return firstColumn + dirX * (step - 1) + 0.5 + dirX * ((0.5 - previous) / (t - previous));
      previous = t;
    }
    return null;
  };
  // Insets count from the straight side as it is painted (the middle row), so
  // that pixel snapping of a fractional box is not read as curvature.
  const sideEdge = image.at(sideColumn, midY);
  const sideOutside = image.at(firstColumn - dirX, midY);
  if (!sideEdge || !sideOutside) return { reason: 'no pixel outside the box on this side' };
  if (distance(sideEdge, sideOutside) < MIN_CONTRAST) return { reason: lowContrast };
  const straight = crossingOf(midY, sideOutside, sideEdge);
  if (straight === null) return { reason: 'no edge found on the straight side' };
  const insets = [];
  for (let row = 0; row < rows; row += 1) {
    const y = firstRow + (bottom ? -row : row);
    const outside = bottom ? below : image.at(firstColumn - dirX, y);
    if (!outside) return { reason: 'no pixel outside the box on this side' };
    if (distance(edge, outside) < MIN_CONTRAST) return { reason: lowContrast };
    const crossing = crossingOf(y, outside, edge);
    if (crossing === null) return { reason: `the edge never reaches half contrast on row ${row} from the ${atBottom}` };
    insets.push(Math.round(Math.max(0, dirX * (crossing - straight)) * 100) / 100);
  }
  return { insets, sum: Math.round(insets.reduce((a, b) => a + b, 0) * 100) / 100 };
}

/**
 * One corner of a bordered box, on the border's inner contour: a curve of
 * radius `radius - width`, which no shadow or halo outside the box touches.
 * Rows covered by the horizontal border itself are skipped. Each row is scanned
 * from `clear` px inside the box (fill, before any text) outward to where the
 * colour first covers half the way from the fill to the border.
 */
function innerCornerInsets(image, box, corner, { width, clear }) {
  const right = corner.endsWith('Right');
  const bottom = corner.startsWith('bottom');
  const dirX = right ? -1 : 1;
  const edgeX = right ? box.x + box.width : box.x;
  // The outermost column and row whose centres are inside the box.
  const sideColumn = right ? Math.round(edgeX) - 1 : Math.round(edgeX);
  const firstRow = bottom ? Math.round(box.y + box.height) - 1 : Math.round(box.y);
  const midY = Math.floor(box.y + box.height / 2);
  const rows = Math.min(MAX_ROWS, Math.floor(box.height / 2));
  const start = sideColumn + dirX * clear;
  const edge = image.at(sideColumn, midY);
  const crossingOf = (y) => {
    const fill = image.at(start, y);
    if (!edge || !fill || distance(edge, fill) < MIN_CONTRAST) return { reason: `the border is not distinguishable from the fill (contrast below ${MIN_CONTRAST})` };
    const axis = edge.map((v, i) => v - fill[i]);
    const length = axis.reduce((sum, v) => sum + v * v, 0);
    let previous = 0;
    for (let step = 0; step <= clear; step += 1) {
      const p = image.at(start - dirX * step, y);
      const t = p.reduce((sum, v, i) => sum + (v - fill[i]) * axis[i], 0) / length;
      if (t >= 0.5) return { x: start - dirX * (step - 1) + 0.5 - dirX * ((0.5 - previous) / (t - previous)) };
      previous = t;
    }
    return { reason: 'the border is never reached from inside' };
  };
  const straight = crossingOf(midY);
  if (straight.reason) return straight;
  const insets = [];
  for (let row = width; row < rows; row += 1) {
    const found = crossingOf(firstRow + (bottom ? -row : row));
    if (found.reason) return { reason: `${found.reason} on row ${row} from the ${bottom ? 'bottom' : 'top'}` };
    insets.push(Math.round(Math.max(0, dirX * (found.x - straight.x)) * 100) / 100);
  }
  return { insets, firstRow: width, sum: Math.round(insets.reduce((a, b) => a + b, 0) * 100) / 100 };
}

/** Corner curvature of the measured box, per corner, on the outer contour. */
export function cornerCurvature(image, box) {
  return Object.fromEntries(CORNERS.map((corner) => [corner, { contour: 'outer', ...cornerInsets(image, box, corner) }]));
}

/**
 * The corners of the same box in several sources (`[{ image, box }]`), always
 * one contour per corner for all of them. A bordered box (`border`:
 * `{ width, clear }`) takes the inner contour where any source cannot be
 * measured on the outer one.
 */
export function comparableCurvature(sources, border = null) {
  const results = sources.map(({ image, box }) => cornerCurvature(image, box));
  if (border) {
    for (const corner of CORNERS) {
      if (results.every((r) => r[corner].reason === undefined)) continue;
      sources.forEach(({ image, box }, i) => { results[i][corner] = { contour: 'inner', ...innerCornerInsets(image, box, corner, border) }; });
    }
  }
  return results;
}

const round = (v, digits = 3) => Math.round(v * 10 ** digits) / 10 ** digits;

/**
 * Adds each source's ratio (ink) and differences (corner sums and rows) to the
 * reference. A metric the capture or the reference lacks keeps a reason.
 */
export function compareToReference(value, reference) {
  const ink = value.ink.reason !== undefined ? value.ink : {
    value: round(value.ink.ink),
    ...(reference.ink.reason !== undefined
      ? { ratioReason: `reference: ${reference.ink.reason}` }
      : { ratio: round(value.ink.ink / reference.ink.ink) }),
  };
  const corners = Object.fromEntries(CORNERS.map((corner) => {
    const own = value.corners[corner];
    const base = reference.corners[corner];
    if (own.reason !== undefined) return [corner, own];
    if (base.reason !== undefined) return [corner, { ...own, differenceReason: `reference: ${base.reason}` }];
    return [corner, {
      ...own,
      difference: round(own.sum - base.sum, 2),
      rowDifferences: own.insets.slice(0, base.insets.length).map((v, i) => round(v - base.insets[i], 2)),
    }];
  }));
  return { ink, corners };
}
