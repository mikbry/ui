// The rules for a change in time, without a browser: how a part gets from the
// click to where it ends, in the reference and in a pane.
import { COLOUR_SAME, INTERACTIVE, PLACE_SAME, partPairs, reading } from './viewer-structure.mjs';

// The times after the click that are read, in milliseconds.
export const TIMES = [0, 25, 50, 75, 100, 150, 200, 300, 500];

// Shares of the way. A pane is at the end when it is this close to it.
export const END_SAME = 0.02;
// How far the share may be from all that the reference had in the frame before: a pane
// that is read one frame late is inside, one with another curve is not.
export const CURVE_SAME = 0.1;
export const FRAME = 16;
// What a read rounds off, in CSS pixels and in colour levels: it widens both limits, as a
// share of the way.
// An opacity is in hundredths: a part is as opaque as at the end within those of `END_SAME`.
const ROUNDING = { place: 0.1, size: 0.1, colour: 1, opacity: 0.1 };
const SAME = { place: PLACE_SAME, size: PLACE_SAME, colour: COLOUR_SAME, opacity: 100 * END_SAME };
const LISTS = ['texts', 'controls', 'unnamed'];

const VALUES = {
  place: ({ x, y }) => (x === undefined ? undefined : [x, y]),
  size: ({ width, height }) => (width === undefined ? undefined : [width, height]),
  // Only the parts of a panel state one, from 0 to 1.
  opacity: ({ opacity }) => (opacity === undefined ? undefined : [100 * opacity]),
  // A text has its colour, a part that of its background.
  colour: (part, list) => {
    const [r, g, b, a = 1] = (list === 'texts' ? part.color : part.ground) ?? [];
    return r === undefined ? undefined : [r, g, b, a * 255];
  },
};

// What a part is in another read of the same side: its name, and which of that name.
const nameOf = part => `${part.kind ?? ''}|${part.slot ?? ''}|${part.text ?? part.label ?? ''}`;
const sameName = (read, list, part) => (read[list] ?? []).filter(other => nameOf(other) === nameOf(part));

/**
 * One property of a part of the end read of `side`: its value before the click, at each
 * of `TIMES` and at the end. A control that is not there yet has no size; where else it
 * cannot be read, the value is missing.
 */
function track(side, list, part, property) {
  const nth = sameName(side.end, list, part).indexOf(part);
  const at = read => {
    const found = sameName(read, list, part)[nth];
    if (found) return VALUES[property](found, list);
    return property === 'size' && list === 'controls' ? [part.width, 0] : undefined;
  };
  return { before: at(side.before), frames: side.frames.map(at), end: at(side.end) };
}

const apart = (a, b) => Math.max(...a.map((v, i) => Math.abs(v - b[i])));

/** How one property gets from the first read after the click to the end. */
function wayOf({ before, frames, end }, property) {
  if (!end || !frames[0]) return null;
  const start = frames[0];
  const far = apart(start, end);
  if (far <= SAME[property] + 0.05) return { moves: false, changed: Boolean(before) && apart(before, end) > SAME[property] + 0.05 };
  const delta = end.map((v, i) => v - start[i]);
  const square = delta.reduce((sum, v) => sum + v * v, 0);
  const shares = frames.map(v => v && v.reduce((sum, x, i) => sum + (x - start[i]) * delta[i], 0) / square);
  const rounding = ROUNDING[property] / far;
  // The first time from which it stays at the end.
  const last = shares.findLastIndex(share => share !== undefined && Math.abs(1 - share) > END_SAME + rounding);
  return { moves: true, shares, rounding, far, duration: TIMES[last + 1] ?? Infinity };
}

/** The share at `time`, straight between two reads. */
function shareAt(shares, time) {
  const i = TIMES.findLastIndex(t => t <= time);
  const [a, b] = [shares[i], shares[i + 1] ?? shares[i]];
  return a + (b - a) * ((time - TIMES[i]) / ((TIMES[i + 1] ?? Infinity) - TIMES[i]));
}

/** The time at which the pane is farthest outside what the reference had in the frame before. */
function curveOf(expected, actual) {
  let worst = null;
  for (const [i, time] of TIMES.entries()) {
    const share = actual.shares[i];
    if (!time || time >= expected.duration || share === undefined) continue;
    const from = Math.max(0, time - FRAME);
    const had = [from, time, ...TIMES.filter(t => t > from && t < time)].map(t => shareAt(expected.shares, t)).filter(Number.isFinite);
    const out = Math.max(Math.min(...had) - share, share - Math.max(...had)) - expected.rounding - actual.rounding;
    if (out > CURVE_SAME && !(worst?.out >= out)) worst = { out, time, had: expected.shares[i], has: share };
  }
  return worst;
}

const takes = duration => (duration === Infinity ? `takes more than ${TIMES.at(-1)} ms` : `takes ${duration} ms`);
const still = way => (way.changed ? 'jumps to the end at once' : 'does not change');

/** The first of `moves`, `duration` and `curve` that differs in one property, or null. */
function differenceOf(expected, actual) {
  if (expected.moves !== actual.moves) {
    const [had, has] = [expected, actual].map(way => (way.moves ? takes(way.duration) : still(way)));
    return { rank: 0, property: 'moves', expected: had, actual: has };
  }
  if (expected.duration !== actual.duration) return { rank: 1, property: 'duration', expected: takes(expected.duration), actual: takes(actual.duration) };
  const curve = curveOf(expected, actual);
  const way = share => `${Math.round(share * 100)} % of the way after ${curve.time} ms`;
  return curve && { rank: 2, property: 'curve', expected: `is ${way(curve.had)}`, actual: `is ${way(curve.has)}` };
}

/**
 * What moves or goes over time and is in no pair: it has no partner, as a text that the two
 * sides cut differently, or it is gone at the end, as what closes.
 */
function unpaired(side, paired, notCompared) {
  for (const list of LISTS.filter(list => list !== 'unnamed')) {
    for (const part of side.end[list] ?? []) {
      if (paired.has(part)) continue;
      const moves = Object.keys(VALUES).some(property => {
        const values = track(side, list, part, property);
        return wayOf(values, property)?.moves || (values.end && values.frames.some(value => !value));
      });
      if (moves) notCompared('a part that changes over time has no partner');
    }
    const gone = new Set();
    for (const read of side.frames) {
      for (const part of read[list] ?? []) {
        const [had, has] = [read, side.end].map(other => sameName(other, list, part).length);
        if (had > has) gone.add(`${nameOf(part)}|${had}`);
      }
    }
    for (const _ of gone) notCompared('a part that is gone at the end of a change is not compared over time');
  }
}

/** The control of the end read that was clicked: the smallest that held the point `clicked` before. */
function clickedOf({ before, end, clicked }) {
  if (!clicked) return null;
  const { x, y } = clicked;
  const [control] = before.controls.filter(c => INTERACTIVE.has(c.kind) && x >= c.x && x <= c.x + c.width && y >= c.y && y <= c.y + c.height)
    .sort((a, b) => a.width * a.height - b.width * b.height);
  return control ? sameName(end, 'controls', control)[sameName(before, 'controls', control).indexOf(control)] : null;
}

/**
 * The controls that are certain to be the same: the two that were clicked, and where one side
 * has no labels and both have as many, all of their kind in reading order. By place, rows
 * that one side sets higher would be compared with their neighbours.
 */
function knownPairs(reference, pane) {
  const [a, b] = [reference, pane].map(clickedOf);
  if (!a || !b || a.kind !== b.kind) return [];
  const lists = [reference, pane].map(side => side.end.controls.filter(c => c.kind === a.kind).sort(reading));
  const inOrder = lists[0].length === lists[1].length && lists[0].indexOf(a) === lists[1].indexOf(b) && lists.some(list => list.every(c => !c.label));
  return inOrder ? lists[0].map((c, i) => [c, lists[1][i]]) : [[a, b]];
}

/**
 * The finding of one part, or null. `waysOf(property)` is how each side gets there, the
 * reference first; `kind` is what the part is in the reasons of what is not compared.
 */
function findingOf(name, properties, waysOf, notCompared, kind) {
  const found = [];
  for (const property of properties) {
    const ways = waysOf(property);
    const [expected, actual] = ways;
    if (!ways.some(way => way?.moves)) {
      if (property === 'place' && ways.includes(null)) notCompared(`${kind} that is not there at the start of a change is not compared over time`);
      continue;
    }
    if (!expected || !actual) {
      notCompared(`${expected ? 'the pane' : 'the reference'} states no ${property} of ${kind} that changes over time`);
      continue;
    }
    const difference = differenceOf(expected, actual);
    const weight = Math.max(...ways.map(way => (way.moves ? way.far / SAME[property] : 0)));
    if (difference) found.push({ ...difference, weight, name: `${name}, ${property}` });
  }
  const [first] = found.sort((p, q) => p.rank - q.rank || q.weight - p.weight);
  return first ? { part: first.name, property: first.property, expected: first.expected, actual: first.actual, level: 'wrong' } : null;
}

/** Reasons with how often each was given. */
function reasonsOf() {
  const reasons = new Map();
  return { notCompared: reason => reasons.set(reason, (reasons.get(reason) ?? 0) + 1), listed: () => [...reasons].map(([reason, count]) => ({ reason, count })) };
}

const PANEL_PARTS = { panel: ['place', 'size', 'opacity'], backdrop: ['opacity'] };

/**
 * `{ findings, notCompared }` of a panel that a control opens: `reference` and `pane` are
 * `{ before, frames, end }` of `{ panel, backdrop }`, the two pairs that are known. What
 * is not there before the click and does not move has jumped there.
 */
export function comparePanels(reference, pane) {
  const findings = [], { notCompared, listed } = reasonsOf();
  for (const [part, properties] of Object.entries(PANEL_PARTS)) {
    const [had, has] = [reference, pane].map(side => side.end[part]);
    if (!had || !has) {
      if (had || has) notCompared(`${had ? 'the pane' : 'the reference'} states no ${part}`);
      continue;
    }
    const waysOf = property => [reference, pane].map(side => {
      const at = read => read[part] && VALUES[property](read[part]);
      const way = wayOf({ before: at(side.before), frames: side.frames.map(at), end: at(side.end) }, property);
      return way && !way.moves && !at(side.before) ? { ...way, changed: true } : way;
    });
    const finding = findingOf(part, properties, waysOf, notCompared, `a ${part}`);
    if (finding) findings.push(finding);
  }
  return { findings, notCompared: listed() };
}

/**
 * `{ findings, notCompared }` of one example: `reference` and `pane` are
 * `{ before, frames, end }`, reads before the click, at `TIMES` after it and at the
 * end, and `clicked`, the point of the click. A part has one finding: the first of `moves`, `duration` and `curve` that
 * differs, of the property that goes farthest.
 */
export function compareMotion(reference, pane) {
  const findings = [], { notCompared, listed } = reasonsOf();
  const pairs = partPairs(reference.end, pane.end, knownPairs(reference, pane));
  const paired = new Set(pairs.flatMap(([a, b]) => [a, b]));
  for (const side of [reference, pane]) unpaired(side, paired, notCompared);
  for (const [a, b, name] of pairs) {
    const [one, other] = [[reference.end, a], [pane.end, b]].map(([read, part]) => LISTS.find(list => read[list]?.includes(part)));
    // Texts that are joined from pieces are in no read as one: their pieces are listed above.
    if (!one || !other) continue;
    const tracks = property => [[reference, one, a], [pane, other, b]].map(side => wayOf(track(...side, property), property));
    const finding = findingOf(name, Object.keys(VALUES), tracks, notCompared, 'a part');
    if (finding) findings.push(finding);
  }
  return { findings, notCompared: listed() };
}
