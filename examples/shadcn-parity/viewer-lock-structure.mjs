// #1426: a protected example may get no new `wrong` structural finding. What was
// wrong when this began is in viewer-lock-wrong.json, a list that only shrinks.
// No browser: it judges a finished run. Usage: README.md "Lock the matching examples".
import { RENDERERS } from './viewer-results.mjs';
import { describeFinding, examplesOf, hasStructure, NOBODY } from './viewer-verdicts.mjs';

export const WRONG_FILE = 'viewer-lock-wrong.json';
/** Stands for a property where a read is missing: that is no pass either. */
export const NOT_READ = 'not read';
// What such a property is said of, in place of a part.
const WHOLE = 'the state';

const STATE = '(?:rest|rest-2x|scrollbars|motion|keyboard|keyboard-viewer|hover-\\d|hover-row-\\d|focus-\\d|open|open-own|chosen)';
const ENTRY = new RegExp(`^(?:${RENDERERS.join('|')})/[a-z0-9-]+/[a-z0-9-]+/(?:light|dark)/${STATE}$`);
const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const own = (object, key) => (Object.hasOwn(object, key) ? object[key] : undefined);
const sorted = (object, of = value => value) => Object.fromEntries(Object.keys(object).sort().map(key => [key, of(object[key])]));

// ---- the list ----

/** The one way the list is written: sorted, one entry per line. */
export function formatWrong({ raised, wrong }) {
  const lines = Object.entries(sorted(wrong)).map(([entry, properties]) => `  ${JSON.stringify(entry)}: ${JSON.stringify(sorted(properties, sorted))}`);
  return `{\n "raised": ${JSON.stringify(sorted(raised))},\n "wrong": {\n${lines.join(',\n')}\n }\n}\n`;
}

/**
 * `{ raised: { entry or property: reason }, wrong: { entry: { property: { part: count } } } }`:
 * the count is over 1 only where an example has several parts of one name.
 */
export function parseWrong(text) {
  const fail = message => { throw new Error(`${WRONG_FILE}: ${message}`); };
  let list;
  try { list = JSON.parse(text); } catch { fail('not JSON'); }
  if (!isObject(list) || Object.keys(list).sort().join() !== 'raised,wrong' || !isObject(list.raised) || !isObject(list.wrong)) fail('needs the objects raised and wrong');
  for (const [name, reason] of Object.entries(list.raised)) if (typeof reason !== 'string' || !reason.trim()) fail(`no reason for ${name}`);
  const filled = value => isObject(value) && Object.keys(value).length > 0;
  for (const [entry, properties] of Object.entries(list.wrong)) {
    if (!ENTRY.test(entry)) fail(`malformed entry ${JSON.stringify(entry)}`);
    if (!filled(properties) || !Object.values(properties).every(parts => filled(parts) && Object.values(parts).every(n => Number.isInteger(n) && n > 0))) fail(`${entry} needs a count for each part of each property`);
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
  return theme === 'light' ? ['rest', 'rest-2x', 'keyboard', 'keyboard-viewer'] : ['rest'];
}

/**
 * The parts that a finding is about, by name. How many parts share a finding changes
 * when one of them is repaired, so the words of a group are no name; one that does not
 * name its parts could hide a new one among them, and is refused. Of parts that are
 * not all wrong by themselves, those that are: another that becomes wrong later is new.
 */
function partsOf({ part, property, actual, count, members, wrong }) {
  if (!members && (count > 1 || /^(?:\d+ (?:texts|controls|parts)\b|texts ")/.test(part))) throw new Error(`the run does not name each part of "${part}" (${property}): compare again`);
  // A part that is missing and one that is there too much are two.
  return (wrong ?? members ?? [part]).map(name => (property === 'presence' ? `${name}, ${actual === 'missing' ? 'missing' : 'extra'}` : name));
}

/** What is wrong in the protected entries of a run: `{ entry: { property: { part: { count, words } } } }`. */
function wrongIn(run, protectedKeys) {
  const keys = new Set(protectedKeys), read = new Set(), found = {};
  const add = (entry, property, part, words) => {
    const at = ((found[entry] ??= {})[property] ??= {})[part] ??= { count: 0, words };
    at.count++;
  };
  for (const result of run.structure) {
    for (const example of examplesOf(result, run.registered)) {
      const pane = `${result.renderer}/${result.component}/${example}/${result.theme}`;
      if (!keys.has(`${pane}/${slotOf(result.state)}`)) continue;
      const entry = `${pane}/${result.state}`;
      read.add(entry);
      if (!result.findings) add(entry, NOT_READ, WHOLE, result.reason ?? 'no reason given');
      else for (const f of result.findings) if (f.level === 'wrong') for (const part of partsOf(f)) add(entry, f.property, part, describeFinding(f));
    }
  }
  for (const key of protectedKeys) {
    for (const state of statesOf(key)) {
      const entry = `${key.slice(0, key.lastIndexOf('/'))}/${state}`;
      if (!read.has(entry)) add(entry, NOT_READ, WHOLE, 'no result');
    }
  }
  return found;
}

/** `[entry, property, part, value]` of each part in `wrong`. */
const each = wrong => Object.entries(wrong).flatMap(([entry, properties]) => Object.entries(properties)
  .flatMap(([property, parts]) => Object.entries(parts).map(([part, value]) => [entry, property, part, value])));
/** What `wrong` has of one part, or undefined. */
const at = (wrong, entry, property, part) => own(own(own(wrong, entry) ?? {}, property) ?? {}, part);

/** The reasons of the protected entries that state a difference which cannot be seen, with their counts. */
function unseenIn(run, protectedKeys) {
  const keys = new Set(protectedKeys), counts = new Map();
  for (const result of run.structure) {
    if (!examplesOf(result, run.registered).some(example => keys.has(`${result.renderer}/${result.component}/${example}/${result.theme}/${slotOf(result.state)}`))) continue;
    for (const { reason, count } of result.notCompared ?? []) if (reason.startsWith(NOBODY)) counts.set(reason, (counts.get(reason) ?? 0) + count);
  }
  return [...counts].sort().map(([reason, count]) => `${reason}: ${count}`);
}

/**
 * Judges the protected entries of a full run against the list, part by part: a part
 * that was repaired makes no room for another. `problems` are
 * those of the run as a whole. A read that the list has as not read is not judged while it is
 * missing in the run too: once it is there, all that is wrong in it is new.
 */
export function judgeStructure(protectedKeys, { wrong }, run, problems = []) {
  const all = [...problems];
  if (!hasStructure(run)) all.push('the run did not read the structure');
  if (!protectedKeys.length) all.push('the list protects nothing');
  if (all.length) return { ok: false, problems: all, failures: [], better: [], unread: [], unseen: [] };
  const found = wrongIn(run, protectedKeys);
  const isUnread = entry => Boolean(own(wrong, entry)?.[NOT_READ] && own(found, entry)?.[NOT_READ]);
  const unread = Object.keys(wrong).filter(isUnread).sort();
  const failures = each(sorted(found)).filter(([entry]) => !isUnread(entry))
    .map(([entry, property, part, { count, words }]) => ({ entry, property, part, known: at(wrong, entry, property, part) ?? 0, count, words }))
    .filter(({ known, count }) => count > known);
  // Nothing is known of an entry that was not read.
  const better = each(sorted(wrong)).filter(([entry]) => !isUnread(entry) && !own(found, entry)?.[NOT_READ])
    .filter(([entry, property, part, was]) => (at(found, entry, property, part)?.count ?? 0) < was)
    .map(([entry, property, part]) => `${entry} ${property}: ${part}`);
  return { ok: !failures.length, problems: [], failures, better, unread, unseen: unseenIn(run, protectedKeys) };
}

/** The list of what is wrong in `runs`, the most of any of them; `raised` is kept. */
export function knownWrong(protectedKeys, { raised }, runs) {
  const wrong = {};
  for (const run of runs) {
    if (!hasStructure(run)) throw new Error('a run did not read the structure');
    for (const [entry, property, part, { count }] of each(wrongIn(run, protectedKeys))) {
      const counts = (wrong[entry] ??= {})[property] ??= {};
      counts[part] = Math.max(counts[part] ?? 0, count);
    }
  }
  return { raised, wrong };
}

/**
 * Why `current` may not follow `base`: a part that is new or more often there, unless `raised` has a
 * reason for the entry or the property that `base` did not have already.
 */
export function wrongGrowth(base, current) {
  const excused = name => own(current.raised, name) !== undefined && own(current.raised, name) !== own(base.raised, name);
  return each(current.wrong)
    .filter(([entry, property, part, count]) => count > (at(base.wrong, entry, property, part) ?? 0) && !excused(entry) && !excused(property))
    .map(([entry, property, part, count]) => `${entry} ${property}: ${part} rose to ${count} in ${WRONG_FILE}, with no new reason in "raised"`);
}

export function structureReport({ ok, problems, failures, better, unread, unseen }) {
  const list = items => (items.length ? items.map(item => `- ${item}`) : ['- none']);
  return `${[
    `# Structure of the protected examples: ${ok ? 'pass' : 'FAIL'}`, '',
    ...(problems.length ? ['The run fails as a whole:', '', ...list(problems), ''] : []),
    `## New wrong findings: ${failures.length}`, '',
    ...list(failures.map(({ entry, property, part, known, count, words }) => `\`${entry}\` ${property} of ${part}, ${count} instead of ${known}: ${words}`)), '',
    `## Better than ${WRONG_FILE}, which can lose them: ${better.length}`, '', ...list(better), '',
    `## Not judged, because the list has them as not read: ${unread.length}`, '', ...list(unread), '',
    '## Differences that nobody sees', '', ...list(unseen),
  ].join('\n')}\n`;
}
