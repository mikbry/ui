// The rows of a table, which the canvas does not name: each is found by the texts
// of its cells, and its ground and the line at its lower edge are read in the
// pictures of both panes. Without a browser.
import { groundOf } from './viewer-ink.mjs';
import { apart, COLOUR_SAME, colourApart, colourWords, surfaceOf } from './viewer-surface.mjs';

// A line is not thicker than this, in CSS pixels; more is a ground of its own.
const LINE_MOST = 3;
// Under the last row, the line is looked for this much further than the row's edge:
// enough for the border of a box around the table, short of the next example's.
const BELOW = 2.5;
// Widths of one line that are the same, and how many times more a wider smoothed one covers.
const WIDE_SAME = 0.6;
const WIDER = 1.6;

const cx = item => item.x + item.width / 2;
const cy = item => item.y + item.height / 2;
const holds = (box, item) => cx(item) >= box.x && cx(item) < box.x + box.width && cy(item) >= box.y && cy(item) < box.y + box.height;
const span = (list, at, size) => {
  const from = Math.min(...list.map(item => item[at]));
  return [from, Math.max(...list.map(item => item[at] + item[size])) - from];
};

const rowsOf = read => [...read.tableRows ?? []].sort((a, b) => a.y - b.y || a.x - b.x);
const textsIn = (read, row) => read.texts.filter(t => t.text && holds(row, t)).sort((a, b) => a.x - b.x);
export const rowName = (reference, row) => `row "${textsIn(reference, row).map(t => t.text).join('')}"`;

/**
 * Of each row of the reference, `{ row, name, sides }`: its texts that have a
 * partner in the pane, as each side has them, or `{ row, name, reason }`.
 */
function found(reference, pairs) {
  return rowsOf(reference).map(row => {
    const name = rowName(reference, row);
    const own = pairs.filter(([a]) => holds(row, a));
    if (!own.length) return { row, name, reason: 'no text of a table row has a partner' };
    const sides = [0, 1].map(i => own.map(pair => pair[i]));
    const spread = list => Math.max(...list.map(cy)) - Math.min(...list.map(cy));
    if (spread(sides[1]) > spread(sides[0]) + LINE_MOST) return { row, name, reason: 'the texts of a table row are not on one line in the pane' };
    return { row, name, sides };
  });
}

// What is left out of a row's picture: its texts, and the controls in it. Parts
// that hold a text without acting, as a cell, are its ground.
const ACTS = new Set(['button', 'input', 'select', 'checkbox', 'radio', 'switch', 'slider', 'link', 'badge']);
const masked = (read, box) => [...read.texts, ...read.controls.filter(c => ACTS.has(c.kind))]
  .map(item => ({ x: item.x - box.x, y: item.y - box.y, width: item.width, height: item.height }));

/** The band of a row's texts, a little wider than they are. */
function bandOf(texts) {
  const [x, width] = span(texts, 'x', 'width'), [y, height] = span(texts, 'y', 'height');
  return { x: x - 4, y, width: width + 8, height };
}

/** `{ surface }`, the colour that most of the row has beside and between its texts, or `{ reason }`. */
function groundIn({ image, origin }, scale, read, texts) {
  const band = bandOf(texts);
  const got = surfaceOf(image, scale, origin, band, { inset: 0, masks: masked(read, band) });
  return got.reason ? { reason: 'the ground of a table row cannot be told in the picture' } : got;
}

/**
 * The line between the middle of the row's texts and `end`: `{ colour, cover,
 * smoothed }`, null without one, or `{ reason }`. It is unlike the ground above it
 * and unlike that below it, so a step from one ground to another is none. Letters
 * never have most of a pixel row, and the rows of a pane may leave them no room.
 */
function lineBelow({ image, origin }, scale, read, texts, ground, end) {
  const band = bandOf(texts);
  const top = band.y + band.height / 2;
  const masks = read.controls.filter(c => ACTS.has(c.kind));
  const [left, right] = [Math.max(0, Math.round((origin.x + band.x) * scale)), Math.min(image.width, Math.round((origin.x + band.x + band.width) * scale))];
  const profile = [];
  for (let y = Math.ceil((origin.y + top) * scale); y < Math.floor((origin.y + end) * scale); y++) {
    if (y < 0 || y >= image.height) break;
    const at = (y + 0.5) / scale - origin.y;
    const across = masks.filter(m => at >= m.y - 1 && at <= m.y + m.height + 1);
    const pixels = [];
    for (let x = left; x < right; x++) {
      const place = (x + 0.5) / scale - origin.x;
      if (across.some(m => place >= m.x - 1 && place <= m.x + m.width + 1)) continue;
      const i = (y * image.width + x) * image.channels;
      pixels.push([image.data[i], image.data[i + 1], image.data[i + 2]]);
    }
    if (pixels.length) profile.push(groundOf(pixels).colour);
  }
  if (profile.length < 2) return { reason: 'there is no room to look for the line below a table row' };
  const under = profile.at(-1);
  const line = profile.filter(c => apart(c, ground) > COLOUR_SAME && apart(c, under) > COLOUR_SAME);
  if (!line.length) return null;
  if (line.length > LINE_MOST * scale) return { reason: 'what is below a table row is too thick to be a line' };
  const colour = line.reduce((a, b) => (apart(b, ground) > apart(a, ground) ? b : a));
  return {
    colour,
    cover: line.reduce((sum, c) => sum + apart(c, ground), 0) / scale,
    smoothed: line.some(c => apart(c, colour) > COLOUR_SAME),
  };
}

const lineWords = line => (line ? `${colourWords(line.colour)}` : 'none');

/**
 * Of the rows at rest: their ground and the line below each. `pairs` are the
 * paired texts of the two reads, and `images` those of `compareStructure`'s `ink`.
 */
export function compareRows(reference, pane, pairs, { scale, images }, add, notCompared) {
  const rows = found(reference, pairs);
  const reads = [reference, pane];
  rows.forEach((item, n) => {
    if (item.reason) return notCompared(item.reason);
    const { row, name, sides } = item;
    const grounds = sides.map((texts, i) => groundIn(images[i], scale, reads[i], texts));
    const reason = grounds.find(g => g.reason)?.reason;
    if (reason) return notCompared(reason);
    const [expected, actual] = grounds.map(g => g.surface);
    add(name, 'ground', colourWords(expected), colourWords(actual), colourApart(apart(expected, actual)));
    // The row that follows it in the same table.
    const next = rows.slice(n + 1).find(other => Math.abs(other.row.y - row.y - row.height) <= 2 && other.row.x < row.x + row.width && other.row.x + other.row.width > row.x);
    // Half a row under the texts of the last one, by the reference's row or by how
    // far apart the pane's rows stand.
    const room = row.y + row.height - Math.max(...sides[0].map(cy));
    const before = rows[n - 1]?.sides;
    const lines = sides.map((texts, i) => {
      const own = Math.max(...texts.map(cy));
      const half = i && before ? (own - Math.max(...before[i].map(cy))) / 2 : 0;
      return lineBelow(images[i], scale, reads[i], texts, grounds[i].surface, next?.sides ? Math.min(...next.sides[i].map(cy)) : own + Math.max(room, half) + BELOW);
    });
    const unread = lines.find(line => line?.reason)?.reason;
    if (unread) return notCompared(unread);
    const [here, there] = lines;
    if (!here !== !there) add(name, 'line below', here ? 'a line' : 'none', there ? 'a line' : 'none', 'wrong');
    else if (here) {
      // The last row of a reference without a border of its own: what is seen there is not the row's.
      if (!next && row.line === false) notCompared('the line below the last table row is that of a box around the table: whether the row has one too cannot be told');
      // A smoothed line has two pixels for one: there only what it covers of the ground says its width.
      const smoothed = here.smoothed || there.smoothed;
      const wide = [here, there].map((line, i) => line.cover / apart(line.colour, grounds[i].surface));
      if (smoothed ? Math.max(here.cover, there.cover) > WIDER * Math.min(here.cover, there.cover) : Math.abs(wide[0] - wide[1]) > WIDE_SAME) {
        add(name, 'line below', ...wide.map(px => `${Math.round(px * 10) / 10} px wide`), 'wrong');
      }
      if (here.smoothed || there.smoothed) notCompared('the line below a table row is not on whole pixels: its colour is not compared');
      else add(name, 'line below', lineWords(here), lineWords(there), colourApart(apart(here.colour, there.colour)));
    }
  });
}

// ---- a row under the pointer ----

/** Of `texts`, those that no control of `read` holds. */
export const outsideControls = (read, texts) => texts.filter(t => !read.controls.some(c => ACTS.has(c.kind) && holds(c, t)));

/**
 * The rows to put the pointer on, `{ n, row, texts }`: the first of the body and
 * the first of the footer, each with its texts that no control holds.
 */
export function hoverRows(reference) {
  const rows = rowsOf(reference);
  return ['tbody', 'tfoot'].flatMap((section, n) => {
    const row = rows.find(r => r.section === section);
    return row ? [{ n, row, texts: outsideControls(reference, textsIn(reference, row)) }] : [];
  });
}

/**
 * What the pointer on the row `target` changes of the grounds of all rows.
 * `reads` are those of the reference and the pane at rest, `pairs` their paired
 * texts, and `rest` and `hover` the two pictures of each.
 */
export function compareRowHover(reads, pairs, target, { scale, rest, hover }) {
  const findings = [], reasons = new Map();
  const notCompared = reason => reasons.set(reason, (reasons.get(reason) ?? 0) + 1);
  const add = (part, property, expected, actual, level) => level && findings.push({ part, property, expected, actual, level });
  for (const { row, name, sides, reason } of found(reads[0], pairs)) {
    if (reason) { notCompared(reason); continue; }
    const grounds = [rest, hover].map(images => sides.map((texts, i) => groundIn(images[i], scale, reads[i], texts)));
    const unread = grounds.flat().find(g => g.reason)?.reason;
    if (unread) { notCompared(unread); continue; }
    const [before, now] = grounds.map(list => list.map(g => g.surface));
    const changed = [0, 1].map(i => apart(before[i], now[i]) > COLOUR_SAME);
    if (changed[0] !== changed[1]) {
      const [expected, actual] = changed.map((so, i) => (so ? 'changes its ground' : i ? 'does not react' : 'does not'));
      add(name, 'reaction', expected, actual, 'wrong');
    } else if (changed[0]) add(name, 'hover ground', colourWords(now[0]), colourWords(now[1]), colourApart(apart(now[0], now[1])));
    else if (row.y === target.row.y && row.x === target.row.x) notCompared('the ground of a hovered row changes too little to be seen, on both sides');
  }
  return { findings, notCompared: [...reasons].map(([reason, count]) => ({ reason, count })) };
}
