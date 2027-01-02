// The rules of the viewer comparison for structure and text, without a browser.
// A read is `{ rows, texts, controls, unnamed }` of a page (structure-read.mjs),
// or what `exampleRead` keeps of it for one example. A value one side cannot state is
// reported as not compared, never as equal.
import { THRESHOLDS } from './viewer-diff.mjs';
import { compareEdge, EDGE_SAME, edgeOf, ROUGH_SAME } from './viewer-edge.mjs';
import { GLYPH_GRID, GLYPH_SAME, glyphOf, INK_LEAST, INK_SAME, inkApart, inkOf, inkRows } from './viewer-ink.mjs';
import { apart, COLOUR_SAME, COLOUR_SMALL, colourWords, compareSurface } from './viewer-surface.mjs';
import { centre, contains } from './viewer-pairing.mjs';
import { describeFinding, NOBODY } from './viewer-verdicts.mjs';
import { compareRows } from './viewer-tables.mjs';

export { describeFinding };

// Places and sizes, in CSS pixels.
export const PLACE_SAME = 1;
export const PLACE_SMALL = 3;
// Widths of a text. Of 2,246 equal texts in the same size and weight, two DOM
// panes measured none differently and the two renderers none by more than 1 px.
export const WIDTH_SAME = 1.5;
export { COLOUR_SAME, COLOUR_SMALL };
// Controls with other names, and no text to tell them by, are the same one only this close.
const PAIR_NEAR = 48;
// What is drawn without a name is a part only this close: room for a line that stands some
// pixels off, and less than from a part to the next of its kind, so that it takes no neighbour's place.
const DRAWN_NEAR = 24;
// Its width and height differ by no more than this, or a fifth of the larger: enough to report
// a size, and a line is never a box.
const DRAWN_SIZE = 4;
// Texts whose vertical centres are this close are on one line.
const LINE = 3;
// From this many, equal shifts or equal differences are one finding.
const SHIFTED = 3;
const ALIKE = 4;
// The same for parts that are missing or extra.
const ABSENT = 6;
// Parts that are a missing one without a partner even when they paint nothing;
// and those that the canvas inspection can name, which names no other.
export const INTERACTIVE = new Set(['button', 'input', 'select', 'checkbox', 'radio', 'switch', 'slider', 'link', 'tab', 'menuitem', 'option']);
const CANVAS_NAMED = new Set(['button', 'input', 'select', 'checkbox', 'radio', 'switch', 'slider', 'link', 'option']);
// Wrappers that paint nothing of their own, by kind or as the read states it
// (`bare`): one without a partner is not a missing part.
const WRAPPERS = new Set(['group']);
const PRESENT = 'present';
const MISSING = 'missing';

const squash = text => String(text).replace(/\s+/g, '');
// Without the mark of a cut at its end.
const bare = text => squash(text).replace(/(…|\.\.\.)$/, '');
const cx = item => item.x + item.width / 2;
const cy = item => item.y + item.height / 2;
const rtl = text => /[\u0590-\u08ff]/.test(text);
const round = v => Math.round(v * 10) / 10;
const level = (difference, same, small) => (difference <= same + 0.05 ? null : difference <= small + 0.05 ? 'small' : 'wrong');
const placeLevel = difference => level(Math.abs(difference), PLACE_SAME, PLACE_SMALL);

// ---- one example of a page ----

const ownerOf = (rows, item) => rows.find(r => cx(item) >= r.x && cx(item) < r.x + r.width && cy(item) >= r.y && cy(item) < r.y + r.height);
const identity = item => `${item.kind ?? ''}|${item.text ?? item.label}`;

/** Whether `before` had the item, at the same place in the same row. */
function seenIn(before) {
  const places = new Map();
  const placed = (rows, item) => {
    const row = ownerOf(rows, item);
    return { row: row?.id, x: item.x - (row?.x ?? 0), y: item.y - (row?.y ?? 0) };
  };
  for (const item of [...before.texts, ...before.controls, ...before.unnamed ?? []]) {
    const key = identity(item);
    if (!places.has(key)) places.set(key, []);
    places.get(key).push(placed(before.rows, item));
  }
  return (rows, item) => {
    const at = placed(rows, item);
    return places.get(identity(item))?.some(p => p.row === at.row && Math.abs(p.x - at.x) <= 2 && Math.abs(p.y - at.y) <= 2) ?? false;
  };
}

const ownScrolls = (page, row) => page.scrolls?.filter(({ box }) => ownerOf(page.rows, box) === row && cy(box) - row.y >= THRESHOLDS.titlePx);

/** Whether something in the example `id` of the page can be scrolled. */
export function scrollsIn(page, id) {
  const row = page.rows.find(r => r.id === id);
  return Boolean(row && ownScrolls(page, row)?.length);
}

/**
 * What the example `id` has, relative to its row: what is in the row below the
 * viewer's title, and with `before`, a read of the same page before the example
 * was opened, whatever appeared since, wherever it is. Null without the row.
 */
export function exampleRead(page, id, before = null) {
  const row = page.rows.find(r => r.id === id);
  if (!row) return null;
  const seen = before && seenIn(before);
  const fresh = item => Boolean(seen) && !seen(page.rows, item);
  const own = item => fresh(item) || (ownerOf(page.rows, item) === row && cy(item) - row.y >= THRESHOLDS.titlePx);
  const box = item => ({ x: round(item.x - row.x), y: round(item.y - row.y), width: round(item.width), height: round(item.height) });
  // What appeared inside the panel is its content.
  const relative = item => ({ ...item, ...box(item), ...(page.panel && fresh(item) && ownerOf([page.panel], item) && { inPanel: true }) });
  const placedBar = ({ box: within, track, thumb, ...entry }) => ({ ...entry, box: box(within), ...(track && { track: box(track) }), ...(thumb && { thumb: box(thumb) }) });
  return {
    ...(page.canvas && { canvas: true }),
    // The bars are read only in a browser that shows its own.
    ...(page.barKind && { barKind: page.barKind, bars: ownScrolls(page, row)?.map(placedBar) ?? null }),
    background: page.background,
    // The control that was opened, its panel and the window, placed as the rest.
    ...(page.opened && { ...(page.atPointer && { atPointer: true }), opened: box(page.opened), window: box({ x: 0, y: 0, ...page.window }), ...(page.panel && { panel: box(page.panel) }) }),
    rows: [{ id, x: 0, y: 0, width: round(row.width), height: round(row.height) }],
    texts: page.texts.filter(own).map(relative),
    controls: page.controls.filter(own).map(relative),
    ...(page.unnamed && { unnamed: page.unnamed.filter(own).map(relative) }),
    ...(page.tableRows && { tableRows: page.tableRows.filter(own).map(relative) }),
    ...(page.spinners && { spinners: page.spinners.filter(own).map(relative) }),
  };
}

// ---- a panel against the control that opened it ----

/** The side of the control that the panel is on; `over` where they overlap. */
function sideOf(panel, control) {
  if (panel.y >= control.y + control.height - PLACE_SMALL) return 'below';
  if (panel.y + panel.height <= control.y + PLACE_SMALL) return 'above';
  if (panel.x >= control.x + control.width - PLACE_SMALL) return 'right';
  return panel.x + panel.width <= control.x + PLACE_SMALL ? 'left' : 'over';
}

/** From the control to the panel on that side; over it, from top to top. */
const gapOf = (side, p, c) => (side === 'below' ? p.y - c.y - c.height : side === 'above' ? c.y - p.y - p.height
  : side === 'right' ? p.x - c.x - c.width : side === 'left' ? c.x - p.x - p.width : p.y - c.y);
/** Along the edge that the two share: from edge to edge at the start and the end, and between the centres. */
function offsetsOf(panel, control, side) {
  const [at, size] = side === 'left' || side === 'right' ? ['y', 'height'] : ['x', 'width'];
  const start = panel[at] - control[at], end = start + panel[size] - control[size];
  return { start, centre: (start + end) / 2, end };
}
const closest = offsets => Object.keys(offsets).reduce((a, b) => (Math.abs(offsets[b]) < Math.abs(offsets[a]) - PLACE_SAME ? b : a));
/** The edges of the window that the panel is over. */
const leaves = ({ panel: p, window: w }) => [['left', w.x - p.x], ['top', w.y - p.y],
  ['right', p.x + p.width - w.x - w.width], ['bottom', p.y + p.height - w.y - w.height]].filter(([, by]) => by > PLACE_SAME).map(([edge]) => edge);

// A panel that stands at an edge of the window keeps at most this from it.
const AT_EDGE = 16;
const insets = ({ panel: p, window: w }) => ({ left: p.x - w.x, top: p.y - w.y, right: w.x + w.width - p.x - p.width, bottom: w.y + w.height - p.y - p.height });
/** Whether a panel reaches along `edge` from side to side, with the same room left at both ends. */
function across(read, edge) {
  const at = insets(read), [a, b] = edge === 'bottom' || edge === 'top' ? ['left', 'right'] : ['top', 'bottom'];
  return at[a] <= AT_EDGE && Math.abs(at[a] - at[b]) <= PLACE_SMALL;
}
/**
 * Where the window places a panel, whatever its control: at an edge, along which it
 * reaches from side to side with the same room left at both ends, as a sheet or a
 * drawer does, or in the middle, as a dialog. Null where neither is so, and for a panel
 * that is in the middle only by being beside its control.
 */
function windowPlace(read) {
  const at = insets(read);
  const edge = ['bottom', 'top', 'right', 'left'].filter(edge => at[edge] <= AT_EDGE && across(read, edge))
    .sort((a, b) => Math.abs(at[a]) - Math.abs(at[b]))[0];
  if (edge) return { edge };
  const { panel, opened, window: w } = read;
  const side = sideOf(panel, opened);
  if (side !== 'over' && gapOf(side, panel, opened) <= AT_EDGE) return null;
  return Math.abs(cx(panel) - cx(w)) <= PLACE_SMALL && Math.abs(cy(panel) - cy(w)) <= PLACE_SMALL ? { edge: null } : null;
}
/** A place against the window, in words. */
function placeName(read, place) {
  if (place) return place.edge ? `at its ${place.edge}` : 'in its centre';
  const out = leaves(read);
  return out.length ? `over its ${out.join(' and ')}` : `off its centre by ${round(cx(read.panel) - cx(read.window))}, ${round(cy(read.panel) - cy(read.window))}`;
}

/** Where a panel that opened at the pointer is from it, across and down. The pointer was in the middle of the control. */
function fromPointer({ panel, opened }) {
  return [['x', 'width', cx, 'left of', 'right of'], ['y', 'height', cy, 'above', 'below']].map(([at, size, middle, before, after]) => {
    const lead = panel[at] - middle(opened), trail = lead + panel[size];
    if (lead >= -PLACE_SMALL) return { axis: at, side: after, gap: lead };
    return trail <= PLACE_SMALL ? { axis: at, side: before, gap: -trail } : { axis: at, side: 'over', gap: lead };
  });
}

/** Where the panel is: against the window where that places it, against the pointer or else its control. */
function placePanel(reference, pane, add, notCompared) {
  if (!reference.opened) return;
  if (!reference.panel || !pane.panel) return notCompared(`${reference.panel ? 'the pane' : 'the reference'} states no panel`);
  // Room decides the side a panel takes.
  if (['width', 'height'].some(size => reference.window[size] !== pane.window[size])) return notCompared('the two panes had windows of another size');
  // A panel above its control stands higher for being higher: the size says why.
  for (const size of ['width', 'height']) add('panel', size, reference.panel[size], pane.panel[size], placeLevel(pane.panel[size] - reference.panel[size]));
  const out = leaves(pane);
  const outside = () => out.length && !leaves(reference).length && add('panel', 'window', 'inside', `over its ${out.join(' and ')}`, 'wrong');
  // What opened at the pointer is its own wherever it is, also in the middle of the window.
  if (reference.atPointer) {
    outside();
    const now = fromPointer(pane);
    fromPointer(reference).forEach(({ axis, side, gap }, i) => {
      if (side !== now[i].side) add('panel', `${axis} side of the pointer`, side, now[i].side, 'wrong');
      else add('panel', `${axis} from the pointer`, round(gap), round(now[i].gap), placeLevel(now[i].gap - gap));
    });
    return;
  }
  let [placed, has] = [reference, pane].map(windowPlace);
  // One that left its edge and still reaches from side to side is told by its distance from it.
  if (!has && placed?.edge && across(pane, placed.edge)) has = placed;
  if (!placed && has?.edge && across(reference, has.edge)) placed = has;
  // Placed otherwise, a panel has no alignment or gap to compare.
  if (Boolean(placed) !== Boolean(has) || placed?.edge !== has?.edge) return add('panel', 'window place', placeName(reference, placed), placeName(pane, has), 'wrong');
  outside();
  if (placed) {
    const { edge } = placed;
    if (edge) add('panel', `gap to the window's ${edge}`, ...[reference, pane].map(read => round(insets(read)[edge])), placeLevel(insets(pane)[edge] - insets(reference)[edge]));
    return;
  }
  const [side, now] = [reference, pane].map(read => sideOf(read.panel, read.opened));
  add('panel', 'side', side, now, side === now ? null : 'wrong');
  if (side === now) add('panel', 'gap', ...[reference, pane].map(read => round(gapOf(side, read.panel, read.opened))), placeLevel(gapOf(side, pane.panel, pane.opened) - gapOf(side, reference.panel, reference.opened)));
  // On sides that do not face each other, the two do not share an edge.
  if (side !== now && ![side, now].every(s => s === 'above' || s === 'below') && ![side, now].every(s => s === 'left' || s === 'right')) return;
  const [here, there] = [reference, pane].map(read => offsetsOf(read.panel, read.opened, side));
  // As wide as its control, a panel shares every edge with it: the one that the pane keeps counts.
  const shared = Object.keys(here).filter(edge => Math.abs(here[edge]) <= PLACE_SAME);
  const aligned = shared.length ? shared.reduce((a, b) => (Math.abs(there[b]) < Math.abs(there[a]) ? b : a)) : closest(here);
  const other = placeLevel(there[aligned] - here[aligned]) === 'wrong' ? closest(there) : aligned;
  // Start is on the right in a right-to-left script.
  const mirrored = side !== 'left' && side !== 'right' && reference.texts.some(t => t.inPanel && rtl(t.text));
  const word = edge => (mirrored ? { start: 'end', end: 'start' }[edge] ?? edge : edge);
  if (other !== aligned) add('panel', 'alignment', word(aligned), word(other), 'wrong');
  else add('panel', 'offset', round(here[aligned]), round(there[aligned]), placeLevel(there[aligned] - here[aligned]));
}

/** Whether the box of a part is that of the panel, whose size the panel's findings state. */
const isPanel = (item, panel) => Boolean(panel) && ['x', 'y', 'width', 'height'].every(side => Math.abs(item[side] - panel[side]) <= PLACE_SAME);

/** The pane with the content of its panel where that of the reference's is: it is compared within the panel. */
function withinPanel(reference, pane) {
  if (!reference.panel || !pane.panel) return pane;
  const [dx, dy] = ['x', 'y'].map(at => reference.panel[at] - pane.panel[at]);
  const moved = list => list?.map(item => (item.inPanel ? { ...item, x: round(item.x + dx), y: round(item.y + dy), from: item } : item));
  return { ...pane, panel: { ...pane.panel, x: reference.panel.x, y: reference.panel.y }, texts: moved(pane.texts), controls: moved(pane.controls), ...(pane.unnamed && { unnamed: moved(pane.unnamed) }) };
}

// ---- scrollbars ----

// Thickness and room up to this are the same; there is no "small" for them.
const BAR_SAME = 1;
// A thumb is so thin that one pixel more is seen.
const THUMB_SAME = 0.5;
const AXIS = { y: ['vertical', 'width', 'height', 'x', 'y', 'left', 'right'], x: ['horizontal', 'height', 'width', 'y', 'x', 'top', 'bottom'] };

/** The side of its box that a bar is on, its distance from it and from the start of the box, and its size. */
function barOf({ box, axis, track, thumb }) {
  const [, across, along, at, from, before, after] = AXIS[axis];
  const first = track[at] + track[across] / 2 < box[at] + box[across] / 2;
  return {
    side: first ? before : after,
    gap: first ? track[at] - box[at] : box[at] + box[across] - track[at] - track[across],
    start: track[from] - box[from], thickness: track[across], length: track[along],
    'thumb thickness': thumb?.[across], 'thumb length': thumb?.[along],
  };
}

// The reference's bars as parts: compared as bars, since the browser's own are no elements.
const BAR_PARTS = /^scroll-area-(scrollbar|thumb)$/;
// The borders of a part that scrolls are no wider than this together.
const BORDERS = 4;

const overlap = (a, b) => [['x', 'width'], ['y', 'height']].every(([at, size]) => a[at] < b[at] + b[size] && b[at] < a[at] + a[size]);

/**
 * The boxes of one axis that scroll, paired by place, only where they overlap;
 * one without a partner has `undefined` beside it.
 */
function scrollPairs(reference, pane, axis) {
  const [a, b] = [reference, pane].map(read => read.bars.filter(entry => entry.axis === axis).map(entry => ({ ...entry.box, entry })));
  const pairs = [];
  nearest(a, b, pairs, Infinity, overlap);
  const paired = new Set(pairs.flat());
  return [...pairs, ...a.filter(x => !paired.has(x)).map(x => [x]), ...b.filter(y => !paired.has(y)).map(y => [undefined, y])];
}

/**
 * The parts around the boxes that scroll, as pairs: the same parts, also where
 * a bar beside the content gives one of them another size.
 */
function scrollParts(reference, pane) {
  if (!reference.bars || !pane.bars) return [];
  const around = (read, box) => read.controls.filter(c => !BAR_PARTS.test(c.slot)
    && [['x', 'width'], ['y', 'height']].every(([at, size]) => c[at] <= box[at] + PLACE_SAME && c[at] + c[size] >= box[at] + box[size] - PLACE_SAME && c[size] <= box[size] + BORDERS))
    .sort((a, b) => b.width * b.height - a.width * a.height)[0];
  const pairs = [];
  for (const axis of Object.keys(AXIS)) {
    for (const [x, y] of scrollPairs(reference, pane, axis)) {
      const [a, b] = [x && around(reference, x), y && around(pane, y)];
      if (a && b && !pairs.flat().some(c => c === a || c === b)) pairs.push([a, b]);
    }
  }
  return pairs;
}

/** Findings for the scrollbars of the boxes that scroll, those of an axis paired by place. */
function compareBars(reference, pane, add, notCompared) {
  if (!reference.barKind || !pane.barKind) return;
  if (!reference.bars || !pane.bars) return notCompared(`${reference.bars ? 'the pane' : 'the reference'} states no scrollbars`);
  for (const axis of Object.keys(AXIS)) {
    const pairs = scrollPairs(reference, pane, axis);
    pairs.forEach(([x, y], i) => {
      const [was, is] = [x?.entry, y?.entry];
      const name = `${AXIS[axis][0]} scrollbar${pairs.length > 1 ? ` ${i + 1}` : ''}`;
      const [had, has] = [was, is].map(entry => Boolean(entry?.bar));
      if (had !== has) return add(name, 'presence', had ? PRESENT : MISSING, has ? PRESENT : MISSING, 'wrong');
      if (!had) return;
      if (reference.barKind !== pane.barKind) notCompared('one browser draws its bars over the content and the other beside it: the room is not compared');
      else if (was.room === undefined || is.room === undefined) notCompared(`${is.room === undefined ? 'the pane' : 'the reference'} states no room that a bar takes; the sizes of its parts show it`);
      else add(name, 'room taken', round(was.room), round(is.room), level(Math.abs(is.room - was.room), BAR_SAME, BAR_SAME));
      if (!was.track || !is.track) return notCompared('the browser does not state where its own bar is that it draws over the content');
      const [expected, actual] = [was, is].map(barOf);
      add(name, 'side', expected.side, actual.side, expected.side === actual.side ? null : 'wrong');
      for (const property of ['gap', 'start', 'thickness', 'length', 'thumb thickness', 'thumb length']) {
        const [e, f] = [expected[property], actual[property]];
        if (e === undefined || f === undefined) notCompared(`the ${property} of a bar that the browser draws is not known`);
        else {
          const same = { thickness: BAR_SAME, 'thumb thickness': THUMB_SAME }[property];
          add(name, property === 'gap' ? 'gap to the edge' : property, round(e), round(f), same ? level(Math.abs(f - e), same, same) : placeLevel(f - e));
        }
      }
    });
  }
}

// The same part with the same difference: a size that a bar changed on both sides says nothing new.
const statement = ({ part, property, expected, actual }) => JSON.stringify([part, property,
  ...(typeof expected === 'number' ? [round(actual - expected)] : [expected, actual])]);

/** Of a result, what `before` did not state already: the findings that are not there, and the reasons beyond its count. */
export function beyond(result, before) {
  if (!result.findings || !before?.findings) return result;
  const said = new Set(before.findings.map(statement));
  const counted = new Map(before.notCompared.map(({ reason, count }) => [reason, count]));
  return {
    ...result, findings: result.findings.filter(f => !said.has(statement(f))),
    notCompared: result.notCompared.map(({ reason, count }) => ({ reason, count: count - (counted.get(reason) ?? 0) })).filter(({ count }) => count > 0),
  };
}

// ---- pairing ----

export const reading = (a, b) => (Math.abs(cy(a) - cy(b)) > LINE ? cy(a) - cy(b) : a.x - b.x);

function linesOf(texts) {
  const lines = [];
  for (const item of [...texts].sort((a, b) => cy(a) - cy(b))) {
    const line = lines.at(-1);
    if (line && cy(item) - cy(line.at(-1)) <= LINE) line.push(item);
    else lines.push([item]);
  }
  return lines.map(line => line.sort((a, b) => a.x - b.x));
}

const grouped = (items, key) => {
  const groups = new Map();
  for (const item of items) {
    const name = key(item);
    if (!groups.has(name)) groups.set(name, []);
    groups.get(name).push(item);
  }
  return groups;
};

const distance = (a, b) => Math.hypot(cx(a) - cx(b), cy(a) - cy(b));

/** Pairs by nearest centre and size, of those that `fits`; what has no partner stays. */
function nearest(left, right, pairs, limit = Infinity, fits = () => true) {
  const apart = (a, b) => distance(a, b) + Math.abs(a.width - b.width) + Math.abs(a.height - b.height);
  const candidates = left.flatMap(a => right.map(b => ({ a, b, d: apart(a, b) })))
    .filter(({ a, b }) => distance(a, b) <= limit && fits(a, b)).sort((p, q) => p.d - q.d);
  const taken = new Set();
  for (const { a, b } of candidates) {
    if (taken.has(a) || taken.has(b)) continue;
    taken.add(a).add(b);
    pairs.push([a, b]);
  }
}

/** Equal texts, in reading order when both sides have as many of them. */
function pairEqual(reference, pane) {
  const pairs = [];
  const others = grouped(pane, t => t.text);
  for (const [text, list] of grouped(reference, t => t.text)) {
    const same = others.get(text) ?? [];
    if (same.length === list.length) {
      same.sort(reading);
      list.sort(reading).forEach((item, i) => pairs.push([item, same[i]]));
    } else {
      // By place; where that is far, the whole moved, and reading order says more.
      const near = [];
      nearest(list, same, near, PAIR_NEAR);
      if (near.length === Math.min(list.length, same.length)) pairs.push(...near);
      else {
        same.sort(reading);
        list.sort(reading).slice(0, same.length).forEach((item, i) => pairs.push([item, same[i]]));
      }
    }
  }
  return pairs;
}

/** Neighbours on a line in the order they are read. */
const inOrder = items => (items.some(t => rtl(t.text)) ? [...items].reverse() : items);

/** Where the text of `item` has spaces and where its parts are cut, by the letters before each place. */
function gapsOf(item) {
  const spaces = new Set(), cuts = new Set();
  let letters = 0;
  for (const { text } of item.parts ?? [item]) {
    if (letters) cuts.add(letters);
    for (const [i, word] of text.trim().split(/\s+/).entries()) {
      if (i) spaces.add(letters);
      letters += word.length;
    }
  }
  return { spaces, cuts };
}

/** Whether a space inside one item is not there on the other side. At a cut it says nothing. */
function spacedOtherwise(a, b) {
  const [x, y] = [a, b].map(gapsOf);
  const lost = (from, to) => [...from.spaces].some(at => !to.spaces.has(at) && !to.cuts.has(at));
  return lost(x, y) || lost(y, x);
}

/**
 * Every run of neighbours on a line, by the text it joins to: at most 12 items,
 * where letters painted one by one count as one item together. With `wanted`
 * only the runs of these texts.
 */
function runsOf(texts, wanted = null) {
  const runs = new Map();
  const longest = wanted && Math.max(0, ...[...wanted.keys()].map(key => key.length));
  for (const line of linesOf(texts)) {
    const single = line.map(t => squash(t.text).length === 1);
    for (let from = 0; from < line.length; from++) {
      for (let to = from + 1, count = 0; to <= line.length; to++) {
        if (!single[to - 1] || to - 1 === from || !single[to - 2]) count++;
        if (count > 12) break;
        const items = line.slice(from, to);
        const key = squash(inOrder(items).map(t => t.text).join(''));
        if (wanted && key.length > longest) break;
        if (wanted && !wanted.has(key)) continue;
        if (!runs.has(key)) runs.set(key, []);
        runs.get(key).push(items);
      }
    }
  }
  return runs;
}

// The step of single letters at even distances, as of code on the canvas, with
// whole steps between words. The width stated of such a letter can be another
// than the room it takes.
function pitchOf(items) {
  if (items.length < 3 || items.some(t => t.text.length !== 1)) return null;
  const at = items.map(t => t.x).sort((a, b) => a - b);
  const steps = at.slice(1).map((x, i) => x - at[i]);
  const least = Math.min(...steps);
  if (least <= 0.5) return null;
  const places = [0];
  for (const step of steps) places.push(places.at(-1) + Math.round(step / least));
  const pitch = (at.at(-1) - at[0]) / places.at(-1);
  return at.every((x, i) => Math.abs(x - at[0] - places[i] * pitch) <= 0.5) ? pitch : null;
}

/** Fragments as one text: their common box, and the style of the longest. */
function joined(items) {
  if (items.length === 1) return items[0];
  const pitch = pitchOf(items);
  const main = items.reduce((a, b) => (b.text.length > a.text.length ? b : a));
  const x = Math.min(...items.map(t => t.x)), y = Math.min(...items.map(t => t.y));
  return {
    ...main, text: items.map(t => t.text).join(' '), parts: inOrder(items), x, y,
    ...(items.some(t => t.capped) && { capped: true }),
    width: pitch ? Math.max(...items.map(t => t.x)) + pitch - x : Math.max(...items.map(t => t.x + t.width)) - x, height: Math.max(...items.map(t => t.y + t.height)) - y,
  };
}

/** Texts that the two sides cut differently; of two with the same words the nearer. */
function pairRuns(reference, pane) {
  const pairs = [];
  const taken = new Set();
  const own = runsOf(reference);
  const others = runsOf(pane, own);
  const candidates = [...own].flatMap(([key, list]) => list.flatMap(a => (others.get(key) ?? []).map(b => ({ a, b, key }))))
    .sort((p, q) => q.key.length - p.key.length || (p.a.length + p.b.length) - (q.a.length + q.b.length)
      || distance(p.a[0], p.b[0]) - distance(q.a[0], q.b[0]));
  for (const { a, b } of candidates) {
    if ([...a, ...b].some(t => taken.has(t))) continue;
    for (const t of [...a, ...b]) taken.add(t);
    pairs.push([joined(a), joined(b)]);
  }
  return { pairs, reference: reference.filter(t => !taken.has(t)), pane: pane.filter(t => !taken.has(t)) };
}

/** Blocks of the same text whose lines break elsewhere. Taken whole, before lines are paired. */
function pairWrapped(reference, pane) {
  // Each block as its lines, the fragments of one line joined.
  const blocks = list => [...grouped(list.filter(t => t.block), t => t.block).values()].map(items => {
    const lines = linesOf(items).map(joined);
    lines.items = items;
    return lines;
  });
  const key = lines => squash(lines.map(t => t.text).join(''));
  const others = grouped(blocks(pane), key);
  const wrapped = [];
  const taken = new Set();
  const breaks = lines => lines.map(t => squash(t.text)).join('\n');
  for (const lines of blocks(reference)) {
    const other = others.get(key(lines))?.shift();
    if (!other || breaks(other) === breaks(lines)) continue;
    for (const t of [...lines.items, ...other.items]) taken.add(t);
    wrapped.push([lines, other]);
  }
  return { wrapped, reference: reference.filter(t => !taken.has(t)), pane: pane.filter(t => !taken.has(t)) };
}

/**
 * The pieces that together are the line `whole` with its visible words `shown`,
 * as one that is painted glyph by glyph; none where they do not have them all.
 */
function piecesOf(texts, shown, whole) {
  const pieces = inOrder([...texts].sort((a, b) => a.x - b.x));
  const at = pieces.map(t => t.text).map(squash).join('').indexOf(shown);
  if (at < 0) return [];
  // Where the line starts in what they join to: a neighbour can reach into it.
  const start = at - Math.max(0, whole.indexOf(shown));
  let next = 0;
  const own = pieces.filter(t => {
    const from = next;
    next += squash(t.text).length;
    return from >= start && from < start + whole.length;
  });
  return whole.includes(bare(own.map(t => t.text).join(''))) ? own : [];
}

/**
 * The visible words that the other side must have: all of them, without the
 * letter at an edge that cuts a word, of which only the middle says it is seen.
 */
function certain({ text, clipped }) {
  const from = clipped.indexOf(text), inWord = at => /\S/.test(clipped[at] ?? ' ');
  if (from < 0) return bare(text);
  return bare(text).slice(inWord(from - 1) ? 1 : 0, inWord(from + text.length) ? -1 : undefined);
}

/**
 * Takes from both sides the texts that are clipped on one and stated whole by
 * the canvas on the other, in one text or in pieces that together have all of the
 * visible words: what of them is visible there is not known.
 */
function pairClipped(reference, pane, canvas, notCompared) {
  const taken = new Set();
  for (const [list, others] of canvas ? [[reference, pane], [pane, reference]] : []) {
    for (const item of list.filter(t => t.clipped)) {
      const [shown, whole] = [certain(item), bare(item.clipped)];
      // Where the whole line lies, of which the box is the visible part.
      const [from, width] = item.full ?? [0, item.width];
      const left = item.x + from;
      const near = others.filter(t => !taken.has(t) && !t.clipped && Math.abs(cy(t) - cy(item)) <= Math.max(t.height, item.height) / 2
        && t.x < left + width && t.x + t.width > left && bare(t.text) && (whole.includes(bare(t.text)) || bare(t.text).includes(whole)))
        .sort((a, b) => Math.abs(a.x - left) - Math.abs(b.x - left));
      const one = near.find(t => bare(t.text).includes(shown));
      const found = one ? [one] : piecesOf(near, shown, whole);
      if (!found.length) continue;
      for (const t of [item, ...found]) taken.add(t);
      notCompared('the canvas states a line whole that is clipped in part');
    }
  }
  return [reference, pane].map(list => list.filter(t => !taken.has(t)));
}

/** The texts of both sides as pairs and as wrapped blocks, and those without a partner. */
export function pairTexts(reference, pane, canvas, notCompared) {
  const rest = pairClipped(reference, pane, canvas, notCompared);
  const wrapped = pairWrapped(...rest.map(list => list.filter(t => t.text)));
  const equal = pairEqual(wrapped.reference, wrapped.pane);
  const used = new Set(equal.flat());
  const cut = pairRuns(wrapped.reference.filter(t => !used.has(t)), wrapped.pane.filter(t => !used.has(t)));
  // A clipped line with nothing visible has no text to pair here.
  const [hidden, paneHidden] = rest.map(list => list.filter(t => !t.text));
  return { wrapped: wrapped.wrapped, pairs: [...equal, ...cut.pairs], reference: [...cut.reference, ...hidden], pane: [...cut.pane, ...paneHidden] };
}

/** The same, for two sides with a panel: within the panel and behind it first, then what is left across the two. */
function pairLayers(reference, pane, canvas, notCompared) {
  const found = [true, false].map(layer => pairTexts(...[reference, pane].map(list => list.filter(t => Boolean(t.inPanel) === layer)), canvas, notCompared));
  const across = pairTexts(...['reference', 'pane'].map(side => found.flatMap(part => part[side])), canvas, notCompared);
  return { ...across, wrapped: [...found, across].flatMap(part => part.wrapped), pairs: [...found, across].flatMap(part => part.pairs) };
}

/** The smallest of the controls that holds the text. */
const holding = (controls, t) => controls.filter(c => cx(t) >= c.x && cx(t) <= c.x + c.width && cy(t) >= c.y && cy(t) <= c.y + c.height)
  .sort((a, b) => a.width * a.height - b.width * b.height)[0];

/** Whether one label holds the other, as "Go to the Next Month" holds "Next month". */
function similar(a, b) {
  const [x, y] = [a, b].map(c => squash(c.label).toLowerCase());
  return Math.min(x.length, y.length) >= 4 && (x.includes(y) || y.includes(x));
}

/** A wrapper has nothing of its own to go by: the same slot, or no slot and about the same box. */
const sameWrapper = (a, b) => (a.slot && b.slot ? a.slot === b.slot
  : distance(a, b) <= PAIR_NEAR && ['width', 'height'].every(size => Math.abs(a[size] - b[size]) <= PAIR_NEAR));

/**
 * Controls of one kind: by equal label, then by a label that holds the other,
 * by the paired texts they hold, close by, and where one side has no labels and as many are left, in reading order.
 */
function pairOneKind(a, b, texts) {
  const found = [];
  const labelled = grouped(b.filter(c => squash(c.label)), c => squash(c.label));
  for (const [label, list] of grouped(a.filter(c => squash(c.label)), c => squash(c.label))) nearest(list, labelled.get(label) ?? [], found);
  const rest = () => [a, b].map(list => list.filter(c => !found.flat().includes(c)));
  for (const c of rest()[0]) nearest([c], rest()[1].filter(other => similar(c, other)), found);
  const used = new Set(found.flat());
  for (const [t, u] of texts) {
    const own = holding(a, t), other = holding(b, u);
    if (!own || !other || used.has(own) || used.has(other)) continue;
    used.add(own).add(other);
    found.push([own, other]);
  }
  nearest(...rest(), found, PAIR_NEAR);
  const [left, right] = rest();
  if (left.length === right.length && [left, right].some(list => list.every(c => !squash(c.label)))) {
    right.sort(reading);
    found.push(...left.sort(reading).map((c, i) => [c, right[i]]));
  }
  return found;
}

function pairWrappers(a, b) {
  const found = [];
  const candidates = a.flatMap(x => b.filter(y => sameWrapper(x, y)).map(y => [x, y])).sort((p, q) => distance(...p) - distance(...q));
  for (const [x, y] of candidates) if (!found.flat().some(c => c === x || c === y)) found.push([x, y]);
  return found;
}

/**
 * Parts with one slot under two kinds, where neither side has it under both:
 * a role names one of them, and the slot says which part it is.
 */
function pairSlots(a, b) {
  const found = [];
  const named = (list, c) => list.some(other => other.kind === c.kind && other.slot === c.slot);
  const only = (list, others) => list.filter(c => c.slot && !INTERACTIVE.has(c.kind) && !named(others, c));
  for (const x of only(a, b)) nearest([x], only(b, a).filter(y => y.slot === x.slot && !found.flat().includes(y)), found);
  return found;
}

// A wrapper that paints nothing and holds nothing that does.
const empty = part => Boolean(part.bare && !part.holds);

/**
 * Parts that two DOM panes name differently: the same slot under another kind,
 * or the same box, but not a part that paints and one in which nothing is drawn,
 * by it or within it (`holds`). Not asked of what acts: there the kind is part of it.
 */
function pairOtherKinds(a, b) {
  const found = [];
  const free = list => list.filter(c => !INTERACTIVE.has(c.kind) && !found.flat().includes(c));
  for (const x of free(a)) if (x.slot) nearest([x], free(b).filter(y => y.slot === x.slot), found);
  for (const x of free(a)) {
    nearest([x], free(b).filter(y => !(empty(x) && !y.bare) && !(empty(y) && !x.bare) && ['x', 'y', 'width', 'height'].every(side => Math.abs(x[side] - y[side]) <= PLACE_SMALL)), found);
  }
  return found;
}

/** The words that are seen in the box of a control, of the texts of its side. */
const wordsIn = (c, texts) => squash(texts.filter(t => contains(c, centre(t))).sort(reading).map(t => t.text).join(''));
const equalWords = (x, y) => Boolean(x) && x === y;

// A part of the reference that does not act, as a row, and holds the control that the pane names.
const holds = (part, control) => !INTERACTIVE.has(part.kind) && INTERACTIVE.has(control.kind)
  && ['width', 'height'].every(size => part[size] >= control[size] - PLACE_SMALL);
const larger = (part, control) => ['width', 'height'].some(size => part[size] - control[size] > PLACE_SMALL);

/**
 * The pairs of `a`, of the reference, and `b` that are one control with another role: at the same
 * place, with the same name or the same words in sight, and where neither has another that fits.
 * Two that act are asked first: a part within one of them, as the label of a link, is not another
 * candidate. A part of the pane that does not act is never taken for a control of the reference:
 * the control is missing then. `shown` holds the texts of the two sides.
 */
function pairRoles(a, b, shown) {
  const one = fits => (x, y) => x.kind !== y.kind && fits(x, y)
    && (distance(x, y) <= PLACE_SMALL || contains(x, centre(y)) || contains(y, centre(x)))
    && (equalWords(squash(x.label), squash(y.label)) || equalWords(wordsIn(x, shown[0]), wordsIn(y, shown[1])));
  const found = [];
  const free = list => list.filter(c => !found.flat().includes(c));
  for (const same of [one((x, y) => INTERACTIVE.has(x.kind) && INTERACTIVE.has(y.kind)), one(holds)]) {
    const [own, others] = [free(a), free(b)];
    for (const x of own) {
      const [y, ...more] = others.filter(other => same(x, other));
      if (y && !more.length && own.filter(other => same(other, y)).length === 1) found.push([x, y]);
    }
  }
  return found;
}

const sameSize = (a, b) => ['width', 'height'].every(side => Math.abs(a[side] - b[side]) <= Math.max(DRAWN_SIZE, a[side] / 5, b[side] / 5));

/**
 * Controls of each kind, then what is left over across kinds, and then with what
 * the other side draws without a name: `unnamed` holds that of the pane and of the reference.
 */
function pairControls(reference, pane, texts, canvas, notCompared, unnamed, known, shown) {
  const pairs = [...known], missing = [], extra = [];
  const free = list => list.filter(c => !known.flat().includes(c));
  const slotted = canvas ? [] : pairSlots(free(reference), free(pane));
  pairs.push(...slotted);
  const taken = new Set(pairs.flat());
  const others = grouped(pane.filter(c => !taken.has(c)), c => c.kind);
  const own = grouped(reference.filter(c => !taken.has(c)), c => c.kind);
  const alone = [[], []];
  // Of the kinds that the canvas does not name, on either side.
  const nameless = [[], []];
  for (const kind of new Set([...own.keys(), ...others.keys()])) {
    const a = own.get(kind) ?? [], b = others.get(kind) ?? [];
    if (canvas && !CANVAS_NAMED.has(kind) && (!a.length || !b.length)) {
      [a, b].forEach((list, i) => nameless[i].push(...list));
      continue;
    }
    // What paints nothing has a box and no more to go by: a label of one holds those of the ones inside it.
    const wrapper = WRAPPERS.has(kind) || (!INTERACTIVE.has(kind) && [...a, ...b].every(c => c.bare));
    const found = wrapper ? pairWrappers(a, b) : pairOneKind(a, b, texts);
    const paired = new Set(found.flat());
    pairs.push(...found);
    [a, b].forEach((list, i) => alone[i].push(...list.filter(c => !paired.has(c))));
  }
  const across = canvas ? [] : pairOtherKinds(...alone);
  pairs.push(...across);
  const acrossed = new Set(across.flat());
  const roles = pairRoles(...[0, 1].map(i => [...alone[i].filter(c => !acrossed.has(c)), ...nameless[i]]), shown);
  for (const [a, b] of roles) {
    notCompared(`${NOBODY}the role is ${b.kind}, in the reference ${a.kind}`);
    if (holds(a, b) && larger(a, b)) notCompared('the reference names a row and the pane the control inside it: place, size, border and surface are not compared');
    else pairs.push([a, b]);
  }
  const paired = new Set([...acrossed, ...roles.flat()]);
  for (const [i, list] of [missing, extra].entries()) {
    const left = nameless[i].filter(c => !paired.has(c));
    // Where one part of a kind was found under another role, the canvas names them: another one is missing.
    const found = new Set(roles.map(pair => pair[i].kind));
    for (const kind of new Set(left.map(c => c.kind))) {
      if (!found.has(kind)) notCompared(`the ${i ? 'reference' : 'pane'} names no "${kind}" part`);
    }
    for (const c of left.filter(c => found.has(c.kind))) {
      if (WRAPPERS.has(c.kind)) notCompared(`a "${c.kind}" wrapper has no partner`);
      else list.push(c);
    }
    for (const c of alone[i].filter(c => !paired.has(c))) {
      if (WRAPPERS.has(c.kind)) notCompared(`a "${c.kind}" wrapper has no partner`);
      else if (INTERACTIVE.has(c.kind)) list.push(c);
      else if (c.bare) notCompared(`a "${c.kind}" wrapper has no partner`);
      // Only a slot names a part in both DOM panes: a cell or a status by its role does not.
      else if (!c.slot) notCompared(`a "${c.kind}" part with a role and no slot has no partner`);
      else list.push(c);
    }
  }
  // A part that does not act may be drawn there, only without its name.
  for (const [i, list] of canvas ? [] : [missing, extra].entries()) {
    const found = [];
    nearest(list.filter(c => !INTERACTIVE.has(c.kind)), unnamed[i] ?? [], found, DRAWN_NEAR, sameSize);
    for (const [part, drawn] of found) {
      list.splice(list.indexOf(part), 1);
      pairs.push(i ? [drawn, part] : [part, drawn]);
    }
  }
  return { pairs, missing, extra };
}

/**
 * The parts of two reads as `compareStructure` pairs them, each `[reference, pane, name]`,
 * for a change in time. The canvas names no part that does not act, as the thumb of a
 * switch: one is paired with what the canvas paints without a name, as between two DOM panes.
 * `known` are pairs of controls that are certain, as the two that were clicked.
 */
export function partPairs(reference, pane, known = []) {
  const silent = () => {};
  const texts = pairTexts(reference.texts, pane.texts, pane.canvas, silent).pairs;
  const { pairs } = pairControls(reference.controls, pane.controls, texts, pane.canvas, silent, [pane.unnamed, reference.unnamed], known, [reference.texts, pane.texts]);
  if (pane.canvas) {
    const taken = new Set(pairs.flat());
    nearest(reference.controls.filter(c => !taken.has(c) && !INTERACTIVE.has(c.kind) && !c.bare), pane.unnamed ?? [], pairs, DRAWN_NEAR, sameSize);
  }
  return [
    ...texts.map(([a, b]) => [a, b, textName(a)]),
    ...pairs.map(([a, b]) => [a, b, controlName(a.kind ? a : b, a.kind ? reference.controls : pane.controls)]),
  ];
}

// ---- findings ----

const quoted = text => `"${text.length > 40 ? `${text.slice(0, 39)}…` : text}"`;
const listed = texts => `${texts.slice(0, 3).map(quoted).join(', ')}${texts.length > 3 ? ', …' : ''}`;
const textName = t => `${t.role ?? 'text'} ${quoted(t.text)}`;
const controlName = (c, controls) => {
  if (c.label) return `${c.kind} ${quoted(c.label)}`;
  return `${c.kind} ${controls.filter(other => other.kind === c.kind).indexOf(c) + 1}`;
};
const over = ([r, g, b, a], ground) => [r, g, b].map((v, i) => v * a + ground[i] * (1 - a));
const UNKNOWN_SURFACE = 'the surface behind a translucent colour is not known';
/**
 * A colour with alpha and the solid colour it gives on the surface behind its
 * item (`ground`) are alike. Null when the same, `unknown` without a surface.
 */
function colourLevel(a, b, groundA, groundB) {
  let [x, y] = [a, b];
  if (Math.abs(a[3] - b[3]) * 255 > COLOUR_SAME) {
    if ((a[3] < 1 && !groundA) || (b[3] < 1 && !groundB)) return 'unknown';
    [x, y] = [[a, groundA], [b, groundB]].map(([c, ground]) => (c[3] < 1 ? over(c, ground) : c.slice(0, 3)));
  }
  return level(Math.max(...x.map((v, i) => Math.abs(v - y[i]) * (i === 3 ? 255 : 1))), COLOUR_SAME, COLOUR_SMALL);
}
const SIDES = ['top', 'right', 'bottom', 'left'];
// A border that is alike on all four edges is stated once.
const edgesOf = border => border.edges ?? SIDES.map(() => border);
const worse = (...levels) => (levels.includes('wrong') ? 'wrong' : levels.includes('small') ? 'small' : null);

/**
 * Findings for texts that the pane sets out differently: a line that is not one
 * line there, lines that are one there, and another order on a line. Returns the
 * pairs whose place this explains.
 */
function arrangement(pairs, add) {
  const explained = new Set();
  const other = new Map(pairs);
  const back = new Map(pairs.map(([a, b]) => [b, a]));
  const state = (items, ...finding) => add(`texts ${listed(items.map(t => t.text))}`, ...finding, 'wrong', items.map(textName));
  for (const line of linesOf(pairs.map(([a]) => a))) {
    if (line.length < 2) continue;
    const there = line.map(a => other.get(a));
    const rows = linesOf(there);
    if (rows.length > 1) {
      // A column: one below the other, all over about the same width.
      const column = rows.length === line.length && there.every(t => Math.abs(cx(t) - cx(there[0])) <= Math.max(t.width, there[0].width));
      state(line, 'arrangement', 'in a row', column ? 'in a column' : `in ${rows.length} rows`);
      for (const a of line) explained.add(a);
    } else if (rows[0].some((t, i) => back.get(t) !== line[i])) {
      state(line, 'order', line.map(t => t.text).join(' '), rows[0].map(t => t.text).join(' '));
      for (const a of line) explained.add(a);
    }
  }
  for (const line of linesOf(pairs.map(([, b]) => b))) {
    const here = line.map(b => back.get(b)).filter(a => !explained.has(a));
    if (here.length < 2 || linesOf(here).length < 2) continue;
    state(here, 'arrangement', `in ${linesOf(here).length} rows`, 'in one row');
    for (const a of here) explained.add(a);
  }
  return explained;
}

const EDGES = { left: t => t.x, centre: cx, right: t => t.x + t.width };

/** Stacked texts that share one edge in the reference and no longer do in the pane. */
function alignment(pairs, explained, add) {
  const free = pairs.filter(([a]) => !explained.has(a));
  for (const [edge, at] of Object.entries(EDGES)) {
    for (const group of grouped(free, ([a]) => Math.round(at(a))).values()) {
      // Two texts share an edge by chance often enough.
      if (group.length < 3 || linesOf(group.map(([a]) => a)).length < 3) continue;
      // Texts of one width share every edge: that says nothing about alignment.
      if (Object.values(EDGES).every(other => group.every(([a]) => Math.abs(other(a) - other(group[0][0])) <= PLACE_SAME))) continue;
      const spread = Math.max(...group.map(([, b]) => at(b))) - Math.min(...group.map(([, b]) => at(b)));
      if (placeLevel(spread) !== 'wrong') continue;
      const now = Object.entries(EDGES).find(([, other]) => group.every(([, b]) => Math.abs(other(b) - other(group[0][1])) <= PLACE_SAME))?.[0];
      add(`texts ${listed(group.map(([a]) => a.text))}`, 'alignment', edge, now ?? 'none', 'wrong', group.map(([a]) => textName(a)));
    }
  }
}

// ---- the ink of texts ----

const INK = 'ink';
// A text that is joined from pieces has one style only where all of them have it.
const oneStyle = t => (t.parts ?? []).every(p => p.size === t.size && p.weight === t.weight && String(p.color) === String(t.color));

// The boxes of a read that paint something.
const paintedBoxes = read => [...read.controls.filter(c => !c.bare), ...(read.unnamed ?? [])];
const holdsText = (box, t) => box.x - 0.5 <= t.x && box.x + box.width + 0.5 >= t.x + t.width && box.y <= cy(t) && box.y + box.height >= cy(t);
const smallestAround = (boxes, t) => boxes.filter(box => holdsText(box, t)).sort((a, b) => a.width * a.height - b.width * b.height)[0];

/**
 * The surface of each of two paired texts, as `inkRows` takes them; null where
 * the reference's text stands on no painted box. The pane's is its box of that
 * height around its text. Where it states none, as a canvas does of a card, it
 * lies about the text as the reference's does.
 */
function surfacesOf([a, b], [had, has]) {
  const box = smallestAround(had, a);
  if (!box) return null;
  // A canvas states no border: the reference's says what lies inside.
  const [top, , bottom] = box.border && box.border !== 'unseen' && box.border !== 'ring' ? edgesOf(box.border).map(edge => edge.width) : [0, 0, 0];
  const other = smallestAround(has.filter(own => Math.abs(own.height - box.height) <= 1), b);
  const y = other ? other.y : box.y + cy(b) - cy(a);
  return [[box.y, box.height], [y, other?.height ?? box.height]].map(([y, height]) => ({ y: y + top, height: height - top - bottom }));
}

/**
 * Of pairs of texts that are equal in words and style: those that the pane draws
 * lighter, and heavier, than the reference, each as one finding of the example.
 */
function compareInk(pairs, boxes, { scale, images: [had, has] }, canvas, add, notCompared) {
  const found = { lighter: [], heavier: [] };
  for (const [a, b] of pairs) {
    // The capture of the canvas does not have what the page draws over it.
    const over = canvas && !b.block?.startsWith('canvas ');
    const height = Math.max(a.height, b.height);
    const surfaces = surfacesOf([a, b], boxes);
    const rows = surfaces && inkRows(scale, [had.origin, has.origin], [a, b], height, surfaces);
    const expected = inkOf(had.image, scale, had.origin, a, a.ground, height, rows?.[0]);
    const actual = over ? { reason: 'the text is drawn by the page over the canvas' }
      : inkOf(has.image, scale, has.origin, b, b.ground === undefined ? a.ground : b.ground, height, rows?.[1]);
    const reason = expected.reason ?? actual.reason ?? (expected.ink < INK_LEAST ? 'too little of the text to measure' : null);
    if (reason) notCompared(`ink: ${reason}`);
    else if (Math.abs(actual.ink / expected.ink - 1) > INK_SAME) found[actual.ink < expected.ink ? 'lighter' : 'heavier'].push({ text: a.text, expected: expected.ink, actual: actual.ink });
  }
  for (const [word, list] of Object.entries(found)) {
    if (!list.length) continue;
    const sum = side => list.reduce((total, item) => total + item[side], 0);
    const names = list.map(item => `text ${quoted(item.text)} at ${scale}x`);
    add(list.length === 1 ? names[0] : `${list.length} texts (${listed(list.map(item => item.text))}) at ${scale}x`, INK, "the reference's ink",
      `${word}: ${Math.round(sum('actual') / sum('expected') * 100)} % of the reference's ink`, 'wrong', names);
  }
}

// ---- the glyphs of Spinners ----

// A canvas states a Spinner by its role; a DOM read lists those of the page beside its controls.
const spinnersOf = read => (read.canvas ? read.controls.filter(c => c.kind === 'status' && Math.abs(c.width - c.height) <= 0.5) : read.spinners ?? []);

/** Of paired Spinners, which paint nothing where the reference has ink, or have it in other places of the box. */
function compareSpinners(reference, pane, { scale, images: [had, has] }, add, notCompared) {
  if (!reference.spinners?.length) return;
  const skip = reason => notCompared(`Spinner: ${reason}`);
  const wanted = [...reference.spinners].sort(reading), own = spinnersOf(pane), pairs = [];
  nearest(wanted, own, pairs, PAIR_NEAR);
  for (const _ of wanted.slice(pairs.length)) skip('the pane names none at the place of one in the reference');
  for (const _ of own.slice(pairs.length)) skip('the reference has none at the place of one in the pane');
  for (const [a, b] of pairs) {
    const [expected, actual] = [[had, a], [has, b]].map(([picture, box]) => glyphOf(picture.image, scale, picture.origin, box, GLYPH_GRID));
    const name = `${wanted.length > 1 ? `Spinner ${wanted.indexOf(a) + 1}` : 'Spinner'} at ${scale}x`;
    if (!expected.reason && actual.blank) {
      add(name, 'glyph', 'painted', 'not to be seen', 'wrong');
      continue;
    }
    const reason = expected.reason ?? actual.reason;
    if (reason) {
      skip(reason);
      continue;
    }
    const elsewhere = inkApart(expected.cells, actual.cells);
    if (elsewhere > GLYPH_SAME) add(name, 'ink in other places', '0 %', `${Math.round(elsewhere * 100)} %`, 'wrong');
  }
}

// ---- the edges of parts ----

/**
 * Of paired parts `[a, b, name]` of which the reference states a border: how thick
 * and how even the line of each side is drawn, in its own box. The canvas states no
 * border: there the reference's says what to look for.
 */
function compareEdges(pairs, { scale, images: [had, has] }, canvas, add, notCompared) {
  const skip = reason => notCompared(`edge: ${reason}`);
  for (const [a, b, name] of pairs) {
    if (!a.border || a.border === 'unseen') continue;
    // The capture of the canvas does not have what the page draws over it.
    if (canvas && b.border !== null) {
      if (b.border !== 'unseen') skip('the part is drawn by the page over the canvas');
      continue;
    }
    if ([a.border, b.border].includes('ring')) {
      skip('the edge is a shadow, not a border');
      continue;
    }
    if (!canvas && (!b.border || b.border === 'unseen')) continue;
    const edges = edgesOf(a.border);
    const widths = edges.map(edge => edge.width);
    const own = canvas ? edges : edgesOf(b.border);
    // Another width is a finding of its own.
    if (!widths.some(Boolean) || own.some((edge, i) => edge.width !== widths[i])) continue;
    const radius = [a.radius, canvas ? a.radius : b.radius];
    const colours = [edges, own].map(list => [...new Set(list.filter(edge => edge.width).map(edge => String(edge.color)))]);
    const reason = [...edges, ...own].some(edge => edge.style) ? 'the line is dashed or dotted'
      : a.shadow || b.shadow ? 'a soft shadow lies beside the line'
      : colours.some(list => list.length > 1) ? 'the sides have other colours'
        : radius.some(r => !r) ? 'the radius of the corners is not known' : null;
    if (reason) {
      skip(reason);
      continue;
    }
    const [reference, pane] = [[had, a], [has, b]].map(([picture, part], i) => edgeOf(picture.image, scale, picture.origin, part,
      { widths, radius: radius[i], color: colours[i][0].split(',').map(Number) }));
    const found = compareEdge(reference, pane, widths.map(width => width * scale), Number(colours[0][0].split(',')[3]) < 1);
    if (found.reason) {
      skip(found.reason);
      continue;
    }
    const { expected, actual } = found;
    const state = (property, differs) => differs && add(`${name} at ${scale}x`, `edge ${property}`,
      ...[expected, actual].map(side => `${Math.round(side[property] * 100) / 100} device px`), 'wrong');
    state('thickness', Math.abs(actual.thickness / expected.thickness - 1) > EDGE_SAME);
    state('roughness', actual.roughness - expected.roughness > ROUGH_SAME);
  }
}

/**
 * The findings `{ part, property, expected, actual, level }` of one example in
 * one state, `level` being `small` or `wrong`, and what was not compared, as
 * `{ reason, count }`. A finding about several parts has in `members` the name of
 * each, as a finding about it alone has it in `part`; where only some of them are
 * wrong by themselves, `wrong` has the names of those.
 * With `ink`, `{ scale, images, only }`, the ink of the
 * texts and the edges of the parts too: `images` are `{ image, origin }` of the
 * reference and the pane, with `scale` pixels per CSS pixel and `origin` where the
 * read's row is in them. With `only`, nothing but ink and edges is stated.
 * Without `only`, and with `shown`, which is as `ink`, the colours of the
 * controls' surfaces, borders and rings too: with `open` in `shown`, only of the
 * control that was opened and of those in its panel. With `held` in `shown`, only
 * what the pointer or the focus on a control changed or should change is compared:
 * see `compareHeld`.
 */
export function compareStructure(reference, read, ink = null, shown = null) {
  const pane = withinPanel(reference, read);
  const findings = [], places = [], styles = [], absent = [], reasons = new Map();
  const add = (part, property, expected, actual, how, members = [part], levels = []) => {
    const wrong = members.filter((_, i) => levels[i] === 'wrong');
    if (how) findings.push({ part, property, expected, actual, level: how, ...(members.length > 1 && { members }), ...(wrong.length && wrong.length < members.length && { wrong }) });
  };
  const notCompared = reason => reasons.set(reason, (reasons.get(reason) ?? 0) + 1);

  const held = shown?.held;
  const within = item => !held || item.inPanel || isWithin(item, held.at);
  const [row] = reference.rows, [paneRow] = pane.rows;
  if (!held) add('example', 'height', row.height, paneRow.height, placeLevel(paneRow.height - row.height));
  placePanel(reference, read, add, notCompared);
  if (!held) compareBars(reference, read, add, notCompared);

  // The pairs to compare the ink of, and why some texts have none to compare.
  const inked = [], unseen = [];
  const pairing = reference.panel && pane.panel ? pairLayers : pairTexts;
  const found = pairing(reference.texts, pane.texts, pane.canvas, reason => { unseen.push(reason); notCompared(reason); });
  const texts = found.pairs.filter(([a]) => within(a));
  const [had, has] = [reference, pane].map(read => read.controls.filter(c => !BAR_PARTS.test(c.slot)));
  // Without the browser's own bars, the reference's elements have nothing to stand beside.
  if (!held && !reference.barKind && had.length + has.length < reference.controls.length + pane.controls.length) notCompared('scrollbars are compared only in the read with scrollbars, of examples at rest');
  const scrolled = pane.canvas ? [] : scrollParts(reference, pane);
  const controls = pairControls(had, has, found.pairs, pane.canvas, notCompared, [pane.unnamed, reference.unnamed], scrolled, [reference.texts, pane.texts]);
  // With `held`, the parts in the control, those around it that change with the
  // state, and of these, which side alone changes.
  const reacted = new Map();
  // A part around the control that states another edge with the state, and is not compared.
  const unread = part => {
    if (held?.rest && !within(part) && isWithin(held.at, part) && restated(part, held.rest.reads[0].controls)) notCompared(`the ${part.slot || part.kind} around the control changes and is not compared`);
  };
  controls.missing.forEach(unread);
  const pairs = !held ? controls.pairs : controls.pairs.filter(([a, b]) => {
    const part = a.kind ? a : b;
    const inner = within(part), outer = !inner && isWithin(held.at, part);
    const change = held.rest && a.kind && (inner || (outer && pictured(a, b.from ?? b, shown))) && changeOf(a, b.from ?? b, [reference, read], shown);
    if (outer && change && change.changed.some(list => list.length)) held.around.push(a);
    if (!inner && !held.around.some(other => samePart(other, a))) {
      if (change === false) unread(a);
      return false;
    }
    if (change && change.differs && !change.changed[0].length !== !change.changed[1].length) reacted.set(a, change.changed);
    return true;
  });
  const reacting = [...reacted.keys()];
  for (const [a, b] of found.wrapped.filter(([a]) => within(a[0]))) {
    const [expected, actual] = a.length === b.length ? [a, b].map(lines => lines.map(t => t.text).join(' / ')) : [a.length, b.length];
    add(textName(a[0]), 'lines', expected, actual, 'wrong');
    // A line break is a cut.
    const [here, there] = [a, b].map(lines => ({ text: lines.map(t => t.text).join(' '), parts: lines.flatMap(t => t.parts ?? [t]) }));
    if (spacedOtherwise(here, there)) add(textName(a[0]), 'text', here.text, there.text, 'wrong');
  }
  // A clipped line with nothing visible has no text to miss.
  for (const t of found.reference.filter(t => t.text && within(t))) absent.push({ kind: 'texts', name: textName(t), label: t.text, expected: PRESENT, actual: MISSING });
  for (const t of found.pane.filter(t => t.text && within(t))) absent.push({ kind: 'texts', name: textName(t), label: t.text, expected: MISSING, actual: PRESENT });

  // A panel lies over its page: rows and edges are those of one of the two.
  const explained = new Set();
  for (const layer of [true, false]) {
    const own = texts.filter(([a]) => Boolean(a.inPanel) === layer);
    const found = arrangement(own, held ? () => {} : add);
    alignment(own, found, held ? () => {} : add);
    for (const a of found) explained.add(a);
  }
  for (const [a, b] of texts) {
    const name = textName(a);
    if (!explained.has(a)) {
      // Lines start on the right in a right-to-left script.
      const [property, edge] = rtl(a.text) ? ['right edge', EDGES.right] : ['x', EDGES.left];
      places.push({ name, label: a.text, moves: [[property, edge(a), edge(b)], ['y', cy(a), cy(b)]] });
    }
    for (const [property, key] of [['font size', 'size'], ['font weight', 'weight']]) {
      if (a[key] !== b[key]) styles.push({ name, label: a.text, property, expected: a[key], actual: b[key], level: 'wrong' });
    }
    const spaced = spacedOtherwise(a, b);
    if (spaced) add(name, 'text', a.text, b.text, 'wrong');
    // Another size, weight, spacing or cut explains another width.
    else if (a.size === b.size && a.weight === b.weight && ![a, b].some(t => t.clipped || t.capped)) {
      add(name, 'width', round(a.width), round(b.width), level(Math.abs(b.width - a.width), WIDTH_SAME, PLACE_SMALL));
    }
    // A reaction of one side alone says it for the colours.
    const how = reacting.some(c => isWithin(a, c)) ? null : colourLevel(a.color, b.color, a.ground, b.ground);
    // Ink says something of its own only where words and stated style are equal.
    if (!spaced && !how && squash(a.text) === squash(b.text) && a.size === b.size && a.weight === b.weight && oneStyle(a) && oneStyle(b)) inked.push([a, b]);
    if (how === 'unknown') {
      unseen.push(UNKNOWN_SURFACE);
      notCompared(UNKNOWN_SURFACE);
    } else if (how) styles.push({ name, label: a.text, property: 'colour', expected: colourWords(a.color), actual: colourWords(b.color), level: how });
  }

  // Sizes of containers and labels, by the difference they share.
  const sizes = [];
  const edged = [];
  for (const c of controls.missing.filter(within)) absent.push({ kind: 'controls', name: controlName(c, reference.controls), label: c.label || c.kind, expected: PRESENT, actual: MISSING });
  for (const c of controls.extra.filter(within)) absent.push({ kind: 'controls', name: controlName(c, pane.controls), label: c.label || c.kind, expected: MISSING, actual: PRESENT });
  for (const [a, b] of pairs) {
    // Of a part and what is drawn without a name, the part says what it is.
    const [part, list] = a.kind ? [a, reference.controls] : [b, pane.controls];
    const name = controlName(part, list), label = part.label || part.kind;
    const resized = ['width', 'height'].some(size => placeLevel(b[size] - a[size]) === 'wrong');
    const interactive = INTERACTIVE.has(part.kind);
    places.push({ name, label, alone: interactive && resized, moves: [['x', a.x, b.x], ['y', a.y, b.y]] });
    const whole = isPanel(a, reference.panel) && isPanel(b, pane.panel);
    for (const size of whole ? [] : ['width', 'height']) {
      const how = placeLevel(b[size] - a[size]);
      if (interactive) add(name, size, a[size], b[size], how);
      else if (how) sizes.push({ name, label, property: size, expected: a[size], actual: b[size], level: how });
    }
    edged.push([a, b, name]);
    if (reacted.has(a)) {
      const [expected, actual] = reacted.get(a).map((list, i) => (list.length ? `changes its ${list.join(' and ')}` : i ? 'does not react' : 'does not'));
      add(name, 'reaction', expected, actual, 'wrong');
    }
    if (!a.border || !b.border) {
      notCompared(`${a.border ? 'the pane' : 'the reference'} cannot state the border of a control`);
      continue;
    }
    const hidden = [a.border, b.border].find(border => typeof border === 'string');
    if (hidden) {
      notCompared(hidden === 'ring' ? 'the edge of a control is a shadow, not a border' : 'a transparent control has no border of its own');
      continue;
    }
    const [here, there] = [a.border, b.border].map(edgesOf);
    const widths = here.map((edge, i) => ({ expected: edge.width, actual: there[i].width, how: edge.width === there[i].width ? null : 'wrong' }));
    const colours = here.map((edge, i) => {
      if (reacted.has(a)) return {};
      if (!edge.color || !there[i].color) return {};
      const how = colourLevel(edge.color, there[i].color, a.ground, b.ground);
      if (how === 'unknown') notCompared(UNKNOWN_SURFACE);
      return { expected: colourWords(edge.color), actual: colourWords(there[i].color), how: how === 'unknown' ? null : how };
    });
    for (const [property, list] of [['width', widths], ['colour', colours]]) {
      const alike = list.every(f => f.expected === list[0].expected && f.actual === list[0].actual && f.how === list[0].how);
      for (const [i, f] of (alike ? list.slice(0, 1) : list).entries()) {
        add(name, alike ? `border ${property}` : `border ${SIDES[i]} ${property}`, f.expected, f.actual, f.how);
      }
    }
  }

  // What moved together is one finding.
  const moved = places.map(p => ({ ...p, dx: p.moves[0][2] - p.moves[0][1], dy: p.moves[1][2] - p.moves[1][1] }))
    .filter(p => placeLevel(p.dx) || placeLevel(p.dy));
  while (moved.length) {
    const [first] = moved;
    // A control whose size is wrong too keeps its own findings.
    const together = first.alone ? [] : moved.filter(p => !p.alone && Math.abs(p.dx - first.dx) <= PLACE_SAME && Math.abs(p.dy - first.dy) <= PLACE_SAME);
    if (together.length >= SHIFTED) {
      for (const p of together) moved.splice(moved.indexOf(p), 1);
      const far = together.reduce((a, b) => (Math.hypot(b.dx, b.dy) > Math.hypot(a.dx, a.dy) ? b : a));
      const levels = together.map(p => worse(placeLevel(p.dx), placeLevel(p.dy)));
      add(`${together.length} texts and controls (${listed([...new Set(together.map(p => p.label))])})`, 'place',
        'as in the reference', `moved ${round(far.dx)} right, ${round(far.dy)} down`, worse(...levels), together.map(p => p.name), levels);
      continue;
    }
    moved.shift();
    // `y` of a text is its centre: the boxes of the two renderers differ in height.
    for (const [property, expected, actual] of first.moves) {
      add(first.name, property, round(expected), round(actual), placeLevel(actual - expected));
    }
  }

  for (const [list, what, from] of [[styles, 'texts', ALIKE], [sizes, 'parts', 2]]) {
    for (const group of grouped(list, s => `${s.property}|${s.expected}|${s.actual}`).values()) {
      if (group.length < from) findings.push(...group.map(({ name, label, ...s }) => ({ part: name, ...s })));
      else {
        const { property, expected, actual } = group[0];
        add(`${group.length} ${what} (${listed(group.map(s => s.label))})`, property, expected, actual, worse(...group.map(s => s.level)), group.map(s => s.name), group.map(s => s.level));
      }
    }
  }
  for (const group of grouped(absent, a => `${a.kind}|${a.actual}`).values()) {
    if (group.length < ABSENT) for (const a of group) add(a.name, 'presence', a.expected, a.actual, 'wrong');
    else add(`${group.length} ${group[0].kind} (${listed(group.map(a => a.label))})`, 'presence', group[0].expected, group[0].actual, 'wrong', group.map(a => a.name));
  }
  if (ink?.only) {
    findings.length = 0;
    reasons.clear();
    for (const reason of unseen) notCompared(`ink: ${reason}`);
  }
  if (ink && !ink.only) compareRows(reference, pane, found.pairs, ink, add, notCompared);
  if (ink) {
    compareInk(inked, [reference, pane].map(paintedBoxes), ink, pane.canvas, add, notCompared);
    compareEdges(edged, ink, pane.canvas, add, notCompared);
    compareSpinners(reference, pane, ink, add, notCompared);
  }
  // At 2x the colours are those of 1x.
  const surfaces = ink && !ink.only ? ink : shown;
  if (surfaces) compareSurfaces(edged.filter(([a]) => !reacted.has(a)), reference, read, surfaces, add, notCompared);
  return { findings, notCompared: [...reasons].map(([reason, count]) => ({ reason, count })) };
}

// ---- the surfaces of controls ----

/** Whether a control is in the panel, or is the one that was opened. */
const ofOpening = (a, { opened }) => a.inPanel || (opened && a.width <= opened.width + 2 && a.height <= opened.height + 2
  && cx(a) > opened.x && cx(a) < opened.x + opened.width && cy(a) > opened.y && cy(a) < opened.y + opened.height);

/** Whether a panel of one side lies over a control that is not in it: what is seen there is the panel. */
const covered = (item, { panel }) => !item.inPanel && Boolean(panel) && item.x < panel.x + panel.width - 1 && item.x + item.width > panel.x + 1
  && item.y < panel.y + panel.height - 1 && item.y + item.height > panel.y + 1;

const inOrderOf = (controls, item) => controls.filter(c => c.kind === item.kind).sort((p, q) => p.y - q.y || p.x - q.x).indexOf(item);
/** Whether two paired controls stand at another turn among the same number of their kind: then one may be taken for another. */
const swapped = (a, b, reference, pane) => {
  const [had, has] = [[reference, a], [pane, b]].map(([read, item]) => read.controls.filter(c => c.kind === item.kind).length);
  return a.kind === b.kind && had === has && inOrderOf(reference.controls, a) !== inOrderOf(pane.controls, b);
};

/**
 * Of paired controls `[a, b, name]`: the colours of surface, border and ring as
 * the two captures show them. `pane` is as read, not moved onto the reference's panel.
 */
function compareSurfaces(pairs, reference, pane, { scale, images, open, held }, add, notCompared) {
  const found = [];
  for (const [a, b, name] of pairs) {
    if (!a.kind || b.border === 'unseen' || (open && !ofOpening(a, reference))) continue;
    // What paints nothing and does not act has the surface of its page.
    if (a.bare && !INTERACTIVE.has(a.kind)) continue;
    const there = b.from ?? b;
    if ((open || held) && (covered(a, reference) || covered(there, pane))) {
      notCompared('surface: the control is under the panel');
      continue;
    }
    if (swapped(a, there, reference, pane)) {
      notCompared('surface: which control is which is not sure');
      continue;
    }
    const result = compareSurface(images, scale, a, there, [reference, pane], pane.canvas, INTERACTIVE.has(a.kind));
    for (const reason of result.skipped) notCompared(reason);
    for (const finding of result.found) found.push({ ...finding, name: a.is ? `${name}, ${a.is}` : name, label: a.label || a.kind });
  }
  for (const group of grouped(found, f => `${f.property}|${f.expected}|${f.actual}`).values()) {
    if (group.length < ALIKE) for (const f of group) add(f.name, f.property, f.expected, f.actual, f.level);
    else {
      const [{ property, expected, actual }] = group;
      add(`${group.length} parts (${listed(group.map(f => f.label))})`, property, expected, actual, worse(...group.map(f => f.level)), group.map(f => f.name), group.map(f => f.level));
    }
  }
}

// ---- a control under the pointer, or with the focus ----

// So far outside a box its ring is read. A side of it that a picture cuts would be
// read along what is left, where the ring of a control inside can be most of it.
const REACH = 5;

/** Whether the middle of `item` is in `box`, and it is not larger. */
const isWithin = (item, box) => cx(item) > box.x && cx(item) < box.x + box.width && cy(item) > box.y && cy(item) < box.y + box.height
  && item.width <= box.width + 2 && item.height <= box.height + 2;

const samePart = (a, b) => a.kind === b.kind && ['x', 'y', 'width', 'height'].every(side => Math.abs(a[side] - b[side]) <= 1);

/** Whether the boxes `a` and `b` of the two panes, with a ring around them, are wholly in their pictures. */
const pictured = (a, b, { scale, images, held: { rest } }) => [images, rest.images].every(list => [a, b].every((box, i) => {
  const { image, origin } = list[i];
  const [x, y] = [origin.x + box.x - REACH, origin.y + box.y - REACH];
  return x >= 0 && y >= 0 && (x + box.width + 2 * REACH) * scale <= image.width && (y + box.height + 2 * REACH) * scale <= image.height;
}));

/** Whether the part states another ring, border or ground than the same part among `before`. */
export const restated = (part, before) => {
  const was = before.find(other => samePart(other, part));
  const stated = c => JSON.stringify([c.ring, c.border, c.ground]);
  return Boolean(was) && stated(was) !== stated(part);
};

const rgba = ([r, g, b, a = 1]) => [r, g, b, a * 255];
/** Whether two colours are other ones; a ring that is not there is null. */
const otherColour = (a, b) => (a && b ? apart(rgba(a), rgba(b)) > COLOUR_SAME : Boolean(a) !== Boolean(b));

/**
 * Of the pair `a`, `b` in the reads of a state: `changed`, of each side, what is
 * not as at rest, and `differs`, whether the two sides are unlike in the state in
 * something of that.
 * Only what all four reads state is looked at. Null where the pair is not found at
 * rest, or is two other controls.
 */
function changeOf(a, b, reads, { scale, images, held: { rest } }) {
  const was = [a, b].map((c, i) => rest.reads[i].controls.find(other => samePart(other, c)));
  if (was.some(c => !c)) return null;
  const canvas = reads[1].canvas, acts = INTERACTIVE.has(a.kind);
  const before = compareSurface(rest.images, scale, ...was, rest.reads, canvas, acts).seen;
  const now = compareSurface(images, scale, a, b, reads, canvas, acts).seen;
  const colours = (read, box) => read.texts.filter(t => isWithin(t, box)).map(t => t.color);
  const texts = [a, b].map((box, i) => [colours(rest.reads[i], was[i]), colours(reads[i], box)]);
  const others = (one, two) => one.length === two.length && one.some((colour, i) => otherColour(colour, two[i]));
  const known = ['surface', 'border', 'ring'].filter(key => [...before, ...now].every(seen => seen[key] !== undefined));
  const changed = [0, 1].map(i => [...known.filter(key => otherColour(before[i][key], now[i][key])), ...(others(...texts[i]) ? ['text colour'] : [])]
    .map(key => (key === 'border' ? 'border colour' : key)));
  const moved = key => changed.some(list => list.includes(key === 'border' ? 'border colour' : key));
  const differs = known.some(key => moved(key) && otherColour(now[0][key], now[1][key])) || (moved('text colour') && others(texts[0][1], texts[1][1]));
  return { changed, differs };
}

/**
 * Whether the control hovered or focused in the pane is another than the
 * reference's: nowhere near it, of no kind that the reference's is, and with one
 * of that kind standing where the reference's is. `reads` and `boxes`, placed as
 * the reads, are those of the two sides.
 */
export function otherControl(reads, boxes) {
  const [a, b] = boxes;
  const meets = other => a.x < other.x + other.width && a.x + a.width > other.x && a.y < other.y + other.height && a.y + a.height > other.y;
  const [had, has] = reads.map((read, i) => read.controls.filter(c => ['x', 'y', 'width', 'height'].every(side => Math.abs(c[side] - boxes[i][side]) <= 1)).map(c => c.kind));
  return !meets(b) && !has.some(kind => had.includes(kind)) && reads[1].controls.some(c => had.includes(c.kind) && meets(c));
}

/**
 * Compares the `reference` and the `pane` read while a control is hovered or has
 * the focus: the control, the parts and texts in it, what stands around it and
 * changes, and a panel that opened. `shown` is `{ scale, images, held }`, `held`
 * being `{ at, rest }`: the box of the control, placed as the reads, and `{ reads,
 * images }` of the two panes at rest. What the same comparison finds at rest is
 * left out; what was not compared is all of the state's. Where one side alone
 * changes, and the two then differ, that is one finding.
 */
export function compareHeld(reference, pane, shown) {
  const { held: { at, rest }, scale } = shown;
  // The parts around the control that change: the state finds them, and rest is asked about the same.
  const around = [];
  const state = compareStructure(reference, pane, null, { ...shown, held: { at, rest, around } });
  const before = compareStructure(...rest.reads, null, { scale, images: rest.images, held: { at, around } });
  return { findings: beyond(state, before).findings, notCompared: state.notCompared };
}

/** The section of `table.md`: counts per component and the worst findings in words. */
export function structureSection(list) {
  if (!list?.length) return '';
  const rows = [...grouped(list, r => r.component)].map(([component, results]) => {
    const read = results.filter(r => r.findings);
    const count = how => read.reduce((n, r) => n + r.findings.filter(f => f.level === how).length, 0);
    const words = grouped(read.flatMap(r => r.findings.filter(f => f.level === 'wrong')
      .map(f => ({ words: `${r.example}${r.state === 'rest' ? '' : ` ${r.state}`}: ${describeFinding(f)}`, pane: `${r.renderer} ${r.theme}` }))), f => f.words);
    const worst = [...words].sort(([, a], [, b]) => b.length - a.length).slice(0, 5)
      .map(([text, where]) => `${text} (${[...new Set(where.map(f => f.pane))].sort().join(', ')})`);
    return `| ${component} | ${read.length}/${results.length} | ${count('wrong')} | ${count('small')} | ${worst.join('<br>').replaceAll('|', '\\|') || '–'} |`;
  });
  const skipped = new Map();
  for (const result of list) {
    for (const { reason, count } of result.notCompared ?? [{ reason: result.reason, count: 1 }]) skipped.set(reason, (skipped.get(reason) ?? 0) + count);
  }
  const kinds = [...new Set(list.flatMap(r => r.barKind ?? []))].sort();
  const bars = { classic: 'beside the content, taking room from it', overlay: 'over the content, taking no room' };
  const stated = [...skipped].sort();
  const counts = entries => (entries.length ? entries.map(([reason, n]) => `- ${reason}: ${n}`) : ['- nothing']);
  return [
    '## Structure and text',
    '',
    ...kinds.flatMap(kind => [`Examples that scroll were read again in a browser that shows its scrollbars (state \`scrollbars\`): it draws them ${bars[kind]}.`, '']),
    '| Component | Reads compared | Wrong | Small | Worst |',
    '|---|---|---|---|---|',
    ...rows,
    '',
    'Differences that nobody sees:',
    '',
    ...counts(stated.filter(([reason]) => reason.startsWith(NOBODY))),
    '',
    'Not compared:',
    '',
    ...counts(stated.filter(([reason]) => !reason.startsWith(NOBODY))),
    '',
  ].join('\n');
}
