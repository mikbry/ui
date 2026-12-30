// #1426: a protected example may get no new `wrong` structural finding. What was
// wrong when this began is in viewer-lock-wrong.json, a list that only shrinks.
// No browser: it judges a finished run. Usage: README.md "Lock the matching examples".
import { RENDERERS } from './viewer-results.mjs';
import { describeFinding, examplesOf, hasStructure } from './viewer-verdicts.mjs';

export const WRONG_FILE = 'viewer-lock-wrong.json';
/** Stands for a property where a read is missing: that is no pass either. */
export const NOT_READ = 'not read';

const STATE = '(?:rest|rest-2x|scrollbars|motion|keyboard|hover-\\d|focus-\\d|open|open-own|chosen)';
const ENTRY = new RegExp(`^(?:${RENDERERS.join('|')})/[a-z0-9-]+/[a-z0-9-]+/(?:light|dark)/${STATE}$`);
const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const own = (object, key) => (Object.hasOwn(object, key) ? object[key] : undefined);
const sorted = object => Object.fromEntries(Object.keys(object).sort().map(key => [key, object[key]]));

// ---- the list ----

/** The one way the list is written: sorted, one entry per line. */
export function formatWrong({ raised, wrong }) {
  const lines = Object.entries(sorted(wrong)).map(([entry, counts]) => `  ${JSON.stringify(entry)}: ${JSON.stringify(sorted(counts))}`);
  return `{\n "raised": ${JSON.stringify(sorted(raised))},\n "wrong": {\n${lines.join(',\n')}\n }\n}\n`;
}

/** `{ raised: { entry or property: reason }, wrong: { entry: { property: count } } }`. */
export function parseWrong(text) {
  const fail = message => { throw new Error(`${WRONG_FILE}: ${message}`); };
  let list;
  try { list = JSON.parse(text); } catch { fail('not JSON'); }
  if (!isObject(list) || Object.keys(list).sort().join() !== 'raised,wrong' || !isObject(list.raised) || !isObject(list.wrong)) fail('needs the objects raised and wrong');
  for (const [name, reason] of Object.entries(list.raised)) if (typeof reason !== 'string' || !reason.trim()) fail(`no reason for ${name}`);
  for (const [entry, counts] of Object.entries(list.wrong)) {
    if (!ENTRY.test(entry)) fail(`malformed entry ${JSON.stringify(entry)}`);
    if (!isObject(counts) || !Object.keys(counts).length || !Object.values(counts).every(n => Number.isInteger(n) && n > 0)) fail(`${entry} needs a count for each property`);
  }
  // Also refuses an entry that is there twice, of which JSON.parse keeps the last.
  if (formatWrong(list) !== text) fail('not as `viewer-lock.mjs known` writes it');
  return list;
}

// ---- judging a run ----

/** The slot of the lock under which a structural state is protected. */
const slotOf = state => (state === 'open' || state === 'chosen' ? 'open-0' : /^(?:hover|focus)-\d$/.test(state) ? state : 'rest');

/** The states that a run must have read for a protected key. `motion` is only there where something can be clicked. */
function statesOf(key) {
  const [, , , theme, slot] = key.split('/');
  if (slot === 'open-0') return ['open'];
  if (slot !== 'rest') return [slot];
  return theme === 'light' ? ['rest', 'rest-2x', 'keyboard'] : ['rest'];
}

/** How many parts a finding is about: "5 texts (…)" are five. */
const partsOf = ({ part, count }) => count ?? Number(/^(\d+) (?:texts|controls|parts)\b/.exec(part)?.[1] ?? 1);

/** What is wrong in the protected entries of a run: `{ entry: { property: { count, words } } }`. */
function wrongIn(run, protectedKeys) {
  const keys = new Set(protectedKeys), read = new Set(), found = {};
  const add = (entry, property, count, words) => {
    const at = (found[entry] ??= {})[property] ??= { count: 0, words: [] };
    at.count += count;
    at.words.push(words);
  };
  for (const result of run.structure) {
    for (const example of examplesOf(result, run.registered)) {
      const pane = `${result.renderer}/${result.component}/${example}/${result.theme}`;
      if (!keys.has(`${pane}/${slotOf(result.state)}`)) continue;
      const entry = `${pane}/${result.state}`;
      read.add(entry);
      if (!result.findings) add(entry, NOT_READ, 1, result.reason ?? 'no reason given');
      else for (const f of result.findings) if (f.level === 'wrong') add(entry, f.property, partsOf(f), describeFinding(f));
    }
  }
  for (const key of protectedKeys) {
    for (const state of statesOf(key)) {
      const entry = `${key.slice(0, key.lastIndexOf('/'))}/${state}`;
      if (!read.has(entry)) add(entry, NOT_READ, 1, 'no result');
    }
  }
  return found;
}

/**
 * Judges the protected entries of a full run against the list. `problems` are
 * those of the run as a whole. A read that the list has as not read is not judged.
 */
export function judgeStructure(protectedKeys, { wrong }, run, problems = []) {
  const all = [...problems];
  if (!hasStructure(run)) all.push('the run did not read the structure');
  if (!protectedKeys.length) all.push('the list protects nothing');
  if (all.length) return { ok: false, problems: all, failures: [], better: [], unread: [] };
  const found = wrongIn(run, protectedKeys);
  const failures = [], better = [], unread = [];
  for (const entry of [...new Set([...Object.keys(found), ...Object.keys(wrong)])].sort()) {
    const now = found[entry] ?? {}, known = own(wrong, entry) ?? {};
    if (known[NOT_READ]) { unread.push(entry); continue; }
    for (const [property, { count, words }] of Object.entries(now)) {
      const was = own(known, property) ?? 0;
      if (count > was) failures.push({ entry, property, known: was, count, words });
    }
    // Nothing is known of an entry that was not read.
    if (!now[NOT_READ]) for (const [property, was] of Object.entries(known)) if ((now[property]?.count ?? 0) < was) better.push(`${entry} ${property}`);
  }
  return { ok: !failures.length, problems: [], failures, better, unread };
}

/** The list of what is wrong in `runs`, the most of any of them; `raised` is kept. */
export function knownWrong(protectedKeys, { raised }, runs) {
  const wrong = {};
  for (const run of runs) {
    if (!hasStructure(run)) throw new Error('a run did not read the structure');
    for (const [entry, properties] of Object.entries(wrongIn(run, protectedKeys))) {
      const counts = wrong[entry] ??= {};
      for (const [property, { count }] of Object.entries(properties)) counts[property] = Math.max(counts[property] ?? 0, count);
    }
  }
  return { raised, wrong };
}

/**
 * Why `current` may not follow `base`: a count that rose, unless `raised` has a
 * reason for the entry or the property that `base` did not have already.
 */
export function wrongGrowth(base, current) {
  const excused = name => own(current.raised, name) !== undefined && own(current.raised, name) !== own(base.raised, name);
  return Object.entries(current.wrong).flatMap(([entry, counts]) => Object.entries(counts)
    .filter(([property, count]) => count > (own(own(base.wrong, entry) ?? {}, property) ?? 0) && !excused(entry) && !excused(property))
    .map(([property, count]) => `${entry} ${property} rose to ${count} in ${WRONG_FILE}, with no new reason in "raised"`));
}

export function structureReport({ ok, problems, failures, better, unread }) {
  const list = items => (items.length ? items.map(item => `- ${item}`) : ['- none']);
  return `${[
    `# Structure of the protected examples: ${ok ? 'pass' : 'FAIL'}`, '',
    ...(problems.length ? ['The run fails as a whole:', '', ...list(problems), ''] : []),
    `## New wrong findings: ${failures.length}`, '',
    ...list(failures.map(({ entry, property, known, count, words }) => `\`${entry}\` ${property}, ${count} instead of ${known}: ${words.join('; ')}`)), '',
    `## Better than ${WRONG_FILE}, which can be lowered: ${better.length}`, '', ...list(better), '',
    `## Not judged, because the list has them as not read: ${unread.length}`, '', ...list(unread),
  ].join('\n')}\n`;
}
