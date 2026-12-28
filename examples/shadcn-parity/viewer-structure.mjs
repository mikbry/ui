// The rules of the viewer comparison for structure and text, without a browser.
// A read is `{ rows, texts, controls }` of a page (structure-read.mjs), or what
// `exampleRead` keeps of it for one example. A value one side cannot state is
// reported as not compared, never as equal.
import { THRESHOLDS } from './viewer-diff.mjs';

// Places and sizes, in CSS pixels.
export const PLACE_SAME = 1;
export const PLACE_SMALL = 3;
// The largest channel difference of a colour, out of 255.
export const COLOUR_SAME = 3;
export const COLOUR_SMALL = 16;
// Controls with other names, and no text to tell them by, are the same one only this close.
const PAIR_NEAR = 48;
// Texts whose vertical centres are this close are on one line.
const LINE = 3;
// From this many, equal shifts or equal differences are one finding.
const SHIFTED = 3;
const ALIKE = 4;
// The same for parts that are missing or extra.
const ABSENT = 6;
// Parts that a pane must have, whatever it calls its containers; and those of
// them that the canvas inspection can name.
const INTERACTIVE = new Set(['button', 'input', 'select', 'checkbox', 'radio', 'switch', 'slider', 'link', 'tab', 'menuitem', 'option']);
const CANVAS_NAMED = new Set(['button', 'input', 'select', 'checkbox', 'radio', 'switch', 'slider', 'link', 'option']);
// Wrappers that paint nothing of their own: one without a partner is not a missing part.
const WRAPPERS = new Set(['group']);
const PRESENT = 'present';
const MISSING = 'missing';

const squash = text => String(text).replace(/\s+/g, '');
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
  for (const item of [...before.texts, ...before.controls]) {
    const key = identity(item);
    if (!places.has(key)) places.set(key, []);
    places.get(key).push(placed(before.rows, item));
  }
  return (rows, item) => {
    const at = placed(rows, item);
    return places.get(identity(item))?.some(p => p.row === at.row && Math.abs(p.x - at.x) <= 2 && Math.abs(p.y - at.y) <= 2) ?? false;
  };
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
  const own = item => {
    if (seen && !seen(page.rows, item)) return true;
    return ownerOf(page.rows, item) === row && cy(item) - row.y >= THRESHOLDS.titlePx;
  };
  const relative = item => ({ ...item, x: round(item.x - row.x), y: round(item.y - row.y), width: round(item.width), height: round(item.height) });
  return {
    ...(page.canvas && { canvas: true }),
    background: page.background,
    rows: [{ id, x: 0, y: 0, width: round(row.width), height: round(row.height) }],
    texts: page.texts.filter(own).map(relative),
    controls: page.controls.filter(own).map(relative),
  };
}

// ---- pairing ----

const reading = (a, b) => (Math.abs(cy(a) - cy(b)) > LINE ? cy(a) - cy(b) : a.x - b.x);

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

/** Pairs by nearest centre and size; what has no partner stays. */
function nearest(left, right, pairs, limit = Infinity) {
  const apart = (a, b) => distance(a, b) + Math.abs(a.width - b.width) + Math.abs(a.height - b.height);
  const candidates = left.flatMap(a => right.map(b => ({ a, b, d: apart(a, b) })))
    .filter(({ a, b }) => distance(a, b) <= limit).sort((p, q) => p.d - q.d);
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

/** Every run of neighbours on a line, by the text it joins to. */
function runsOf(texts) {
  const runs = new Map();
  for (const line of linesOf(texts)) {
    for (let from = 0; from < line.length; from++) {
      for (let to = from + 1; to <= Math.min(line.length, from + 12); to++) {
        const items = line.slice(from, to);
        const ordered = items.some(t => rtl(t.text)) ? [...items].reverse() : items;
        const key = squash(ordered.map(t => t.text).join(''));
        if (!runs.has(key)) runs.set(key, []);
        runs.get(key).push(items);
      }
    }
  }
  return runs;
}

/** Fragments as one text: their common box, and the style of the longest. */
function joined(items) {
  if (items.length === 1) return items[0];
  const main = items.reduce((a, b) => (b.text.length > a.text.length ? b : a));
  const x = Math.min(...items.map(t => t.x)), y = Math.min(...items.map(t => t.y));
  return {
    ...main, text: items.map(t => t.text).join(' '), x, y,
    width: Math.max(...items.map(t => t.x + t.width)) - x, height: Math.max(...items.map(t => t.y + t.height)) - y,
  };
}

/** Texts that the two sides cut differently. */
function pairRuns(reference, pane) {
  const pairs = [];
  const taken = new Set();
  const others = runsOf(pane);
  const candidates = [...runsOf(reference)].flatMap(([key, list]) => list.flatMap(a => (others.get(key) ?? []).map(b => ({ a, b, key }))))
    .sort((p, q) => q.key.length - p.key.length || (p.a.length + p.b.length) - (q.a.length + q.b.length));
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

/** Controls of each kind. */
function pairControls(reference, pane, texts, canvas, notCompared) {
  const pairs = [], missing = [], extra = [];
  const others = grouped(pane, c => c.kind);
  const own = grouped(reference, c => c.kind);
  for (const kind of new Set([...own.keys(), ...others.keys()])) {
    const a = own.get(kind) ?? [], b = others.get(kind) ?? [];
    const unnamed = !INTERACTIVE.has(kind) || (canvas && !CANVAS_NAMED.has(kind));
    if (unnamed && (!a.length || !b.length)) {
      notCompared(a.length ? `the pane names no "${kind}" part` : `the reference names no "${kind}" part`);
      continue;
    }
    const found = WRAPPERS.has(kind) ? pairWrappers(a, b) : pairOneKind(a, b, texts);
    const paired = new Set(found.flat());
    pairs.push(...found);
    const alone = [a.filter(c => !paired.has(c)), b.filter(c => !paired.has(c))];
    if (WRAPPERS.has(kind)) alone.flat().forEach(() => notCompared(`a "${kind}" wrapper has no partner`));
    else {
      missing.push(...alone[0]);
      extra.push(...alone[1]);
    }
  }
  return { pairs, missing, extra };
}

// ---- findings ----

const quoted = text => `"${text.length > 40 ? `${text.slice(0, 39)}…` : text}"`;
const listed = texts => `${texts.slice(0, 3).map(quoted).join(', ')}${texts.length > 3 ? ', …' : ''}`;
const textName = t => `${t.role ?? 'text'} ${quoted(t.text)}`;
const controlName = (c, controls) => {
  if (c.label) return `${c.kind} ${quoted(c.label)}`;
  return `${c.kind} ${controls.filter(other => other.kind === c.kind).indexOf(c) + 1}`;
};
const colourWords = ([r, g, b, a]) => `rgb(${r} ${g} ${b}${a < 1 ? ` / ${a}` : ''})`;
const over = ([r, g, b, a], ground) => [r, g, b].map((v, i) => v * a + ground[i] * (1 - a));
/** A colour with alpha and the solid colour it gives on the page's background are alike. */
function colourLevel(a, b, ground) {
  const [x, y] = Math.abs(a[3] - b[3]) * 255 > COLOUR_SAME ? [over(a, ground), over(b, ground)] : [a, b];
  return level(Math.max(...x.map((v, i) => Math.abs(v - y[i]) * (i === 3 ? 255 : 1))), COLOUR_SAME, COLOUR_SMALL);
}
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
  const name = items => `texts ${listed(items.map(t => t.text))}`;
  for (const line of linesOf(pairs.map(([a]) => a))) {
    if (line.length < 2) continue;
    const there = line.map(a => other.get(a));
    const rows = linesOf(there);
    if (rows.length > 1) {
      // A column: one below the other, all over about the same width.
      const column = rows.length === line.length && there.every(t => Math.abs(cx(t) - cx(there[0])) <= Math.max(t.width, there[0].width));
      add(name(line), 'arrangement', 'in a row', column ? 'in a column' : `in ${rows.length} rows`, 'wrong');
      for (const a of line) explained.add(a);
    } else if (rows[0].some((t, i) => back.get(t) !== line[i])) {
      add(name(line), 'order', line.map(t => t.text).join(' '), rows[0].map(t => t.text).join(' '), 'wrong');
      for (const a of line) explained.add(a);
    }
  }
  for (const line of linesOf(pairs.map(([, b]) => b))) {
    const here = line.map(b => back.get(b)).filter(a => !explained.has(a));
    if (here.length < 2 || linesOf(here).length < 2) continue;
    add(name(here), 'arrangement', `in ${linesOf(here).length} rows`, 'in one row', 'wrong');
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
      add(`texts ${listed(group.map(([a]) => a.text))}`, 'alignment', edge, now ?? 'none', 'wrong');
    }
  }
}

/**
 * The findings `{ part, property, expected, actual, level }` of one example in
 * one state, `level` being `small` or `wrong`, and what was not compared, as
 * `{ reason, count }`.
 */
export function compareStructure(reference, pane) {
  const findings = [], places = [], styles = [], absent = [], reasons = new Map();
  const add = (part, property, expected, actual, how) => how && findings.push({ part, property, expected, actual, level: how });
  const notCompared = reason => reasons.set(reason, (reasons.get(reason) ?? 0) + 1);

  const [row] = reference.rows, [paneRow] = pane.rows;
  add('example', 'height', row.height, paneRow.height, placeLevel(paneRow.height - row.height));

  const wrapped = pairWrapped(reference.texts, pane.texts);
  const equal = pairEqual(wrapped.reference, wrapped.pane);
  const used = new Set(equal.flat());
  const cut = pairRuns(wrapped.reference.filter(t => !used.has(t)), wrapped.pane.filter(t => !used.has(t)));
  const texts = [...equal, ...cut.pairs];
  for (const [a, b] of wrapped.wrapped) {
    const [expected, actual] = a.length === b.length ? [a, b].map(lines => lines.map(t => t.text).join(' / ')) : [a.length, b.length];
    add(textName(a[0]), 'lines', expected, actual, 'wrong');
  }
  for (const t of cut.reference) absent.push({ kind: 'texts', name: textName(t), label: t.text, expected: PRESENT, actual: MISSING });
  for (const t of cut.pane) absent.push({ kind: 'texts', name: textName(t), label: t.text, expected: MISSING, actual: PRESENT });

  const explained = arrangement(texts, add);
  alignment(texts, explained, add);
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
    const how = colourLevel(a.color, b.color, reference.background);
    if (how) styles.push({ name, label: a.text, property: 'colour', expected: colourWords(a.color), actual: colourWords(b.color), level: how });
  }

  const controls = pairControls(reference.controls, pane.controls, texts, pane.canvas, notCompared);
  // Sizes of containers and labels, by the difference they share.
  const sizes = [];
  for (const c of controls.missing) absent.push({ kind: 'controls', name: controlName(c, reference.controls), label: c.label || c.kind, expected: PRESENT, actual: MISSING });
  for (const c of controls.extra) absent.push({ kind: 'controls', name: controlName(c, pane.controls), label: c.label || c.kind, expected: MISSING, actual: PRESENT });
  for (const [a, b] of controls.pairs) {
    const name = controlName(a, reference.controls);
    const resized = ['width', 'height'].some(size => placeLevel(b[size] - a[size]) === 'wrong');
    const interactive = INTERACTIVE.has(a.kind);
    places.push({ name, label: a.label || a.kind, alone: interactive && resized, moves: [['x', a.x, b.x], ['y', a.y, b.y]] });
    for (const size of ['width', 'height']) {
      const how = placeLevel(b[size] - a[size]);
      if (interactive) add(name, size, a[size], b[size], how);
      else if (how) sizes.push({ name, label: a.label || a.kind, property: size, expected: a[size], actual: b[size], level: how });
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
    add(name, 'border width', a.border.width, b.border.width, a.border.width === b.border.width ? null : 'wrong');
    if (a.border.color && b.border.color) {
      add(name, 'border colour', colourWords(a.border.color), colourWords(b.border.color), colourLevel(a.border.color, b.border.color, reference.background));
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
      add(`${together.length} texts and controls (${listed([...new Set(together.map(p => p.label))])})`, 'place',
        'as in the reference', `moved ${round(first.dx)} right, ${round(first.dy)} down`, worse(placeLevel(first.dx), placeLevel(first.dy)));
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
        const { property, expected, actual, level: how } = group[0];
        add(`${group.length} ${what} (${listed(group.map(s => s.label))})`, property, expected, actual, how);
      }
    }
  }
  for (const group of grouped(absent, a => `${a.kind}|${a.actual}`).values()) {
    if (group.length < ABSENT) for (const a of group) add(a.name, 'presence', a.expected, a.actual, 'wrong');
    else add(`${group.length} ${group[0].kind} (${listed(group.map(a => a.label))})`, 'presence', group[0].expected, group[0].actual, 'wrong');
  }
  return { findings, notCompared: [...reasons].map(([reason, count]) => ({ reason, count })) };
}

/** A finding in plain words. */
export function describeFinding({ part, property, expected, actual }) {
  const is = /^\d/.test(part) ? 'are' : 'is';
  if (property === 'presence') return `${part} ${is} ${actual === MISSING ? 'missing' : 'there, and not in the reference'}`;
  if (property === 'arrangement') return `${part} are ${actual}, in the reference ${expected}`;
  if (property === 'place') return `${part} ${actual}`;
  return `${part}: ${property} is ${actual}, in the reference ${expected}`;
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
  return [
    '## Structure and text',
    '',
    '| Component | Reads compared | Wrong | Small | Worst |',
    '|---|---|---|---|---|',
    ...rows,
    '',
    'Not compared:',
    '',
    ...(skipped.size ? [...skipped].sort().map(([reason, n]) => `- ${reason}: ${n}`) : ['- nothing']),
    '',
  ].join('\n');
}
