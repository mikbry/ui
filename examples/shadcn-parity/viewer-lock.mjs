// #1320: the parity viewer examples that match the reference are on a list
// (viewer-lock.json), and one of them differing fails. What "differs" means is
// viewer-diff.mjs's, unchanged. Usage: README.md "Lock the matching examples".
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { loadRows, PANE_NAMES, RENDERERS, runKey, THRESHOLDS, UNREAD, WIDTH } from './viewer-diff.mjs';
import { formatWrong, judgeStructure, knownWrong, parseWrong, structureReport, WRONG_FILE, wrongGrowth } from './viewer-lock-structure.mjs';

const here = resolve(fileURLToPath(import.meta.url), '..');
export const LOCK_FILE = 'viewer-lock.json';
/** The runs in a row that must agree before an entry is added. */
export const MIN_RUNS = 3;
const SLOTS = ['rest', 'hover-0', 'hover-1', 'focus-0', 'open-0'];
const KEY = new RegExp(`^(${RENDERERS.join('|')})/[a-z0-9-]+/[a-z0-9-]+/(light|dark)/(${SLOTS.join('|')})$`);

/** Entries that are never added, whatever the runs say. */
export const NEVER_ADDED = [
  { reason: "the control driven is the example's language picker", is: ({ example, slot }) => example === 'rtl' && ['hover-0', 'focus-0', 'open-0'].includes(slot) },
  { reason: 'the example moves by itself', is: ({ component, example }) => component === 'carousel' && example === 'plugin' },
  { reason: 'the menu opens on hover after 200 ms and a click toggles it, so a slow click closes it', is: ({ component, slot }) => component === 'navigation-menu' && slot === 'open-0' },
];

const parts = key => {
  const [renderer, component, example, theme, slot] = key.split('/');
  return { renderer, component, example, theme, slot };
};
const keyOf = ({ renderer, component, example, theme, state, n }) => `${renderer}/${component}/${example}/${theme}/${state ? `${state}-${n}` : 'rest'}`;
const sortedObject = object => Object.fromEntries(Object.keys(object).sort().map(key => [key, object[key]]));
const own = (object, key) => Object.hasOwn(object, key);

// ---- the list ----

/** The one way the list is written: sorted, one entry per line. */
export function formatLock({ adapter, protected: list, removed, notProtected }) {
  const data = { adapter, protected: [...list].sort(), removed: sortedObject(removed), notProtected: sortedObject(notProtected) };
  return `${JSON.stringify(data, null, 1)}\n`;
}

export function parseLock(text) {
  let lock;
  try { lock = JSON.parse(text); } catch { throw new Error(`${LOCK_FILE}: not JSON`); }
  const fail = message => { throw new Error(`${LOCK_FILE}: ${message}`); };
  const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);
  if (!isObject(lock)) fail('not an object');
  const fields = ['adapter', 'protected', 'removed', 'notProtected'];
  for (const field of Object.keys(lock)) if (!fields.includes(field)) fail(`unknown field ${field}`);
  for (const field of fields) if (!own(lock, field)) fail(`missing field ${field}`);
  if (typeof lock.adapter !== 'string' || !lock.adapter) fail('adapter must be a text');
  if (!Array.isArray(lock.protected)) fail('protected must be a list');
  for (const field of ['removed', 'notProtected']) if (!isObject(lock[field])) fail(`${field} must be an object`);
  // JSON.parse keeps the last of two equal names: count the names that are written.
  const written = [...text.matchAll(/"(?:[^"\\]|\\.)*"(\s*:)?/g)].filter(match => match[1]).length;
  if (written !== fields.length + Object.keys(lock.removed).length + Object.keys(lock.notProtected).length) fail('duplicate key');
  const seen = new Set();
  for (const key of [...lock.protected, ...Object.keys(lock.removed), ...Object.keys(lock.notProtected)]) {
    if (typeof key !== 'string' || !KEY.test(key)) fail(`malformed key ${JSON.stringify(key)}`);
    if (seen.has(key)) fail(`duplicate key ${key}`);
    seen.add(key);
  }
  for (const [key, reason] of [...Object.entries(lock.removed), ...Object.entries(lock.notProtected)]) {
    if (typeof reason !== 'string' || !reason.trim()) fail(`no reason for ${key}`);
  }
  return lock;
}

const readLock = (dir = here) => parseLock(readFileSync(join(dir, LOCK_FILE), 'utf8'));
const readWrong = (dir = here) => parseWrong(readFileSync(join(dir, WRONG_FILE), 'utf8'));

// ---- judging a run ----

/** The results of a run that answer for a key, one about the whole pane included. */
function resultsOf(run) {
  const exact = new Map(), whole = [];
  for (const item of [...run.rows, ...run.states]) {
    if (item.example === '*') { whole.push(item); continue; }
    const key = keyOf(item);
    exact.set(key, [...(exact.get(key) ?? []), item]);
  }
  return key => {
    const { renderer, component, example, theme, slot } = parts(key);
    const covering = whole.filter(item => item.renderer === renderer && item.component === component && item.theme === theme
      && item.state.split('+').some(state => slot.startsWith(`${state}-`)) && (item.examples?.includes(example) ?? true));
    return [...covering, ...(exact.get(key) ?? [])];
  };
}

/** `matches`, `differs` or why there is no answer. Only one measured result can match. */
function verdictOf(results) {
  const [first] = results;
  if (!first) return 'no result';
  const unmeasured = results.find(item => item.result.status === 'not-measured');
  if (unmeasured) return `not measured: ${unmeasured.result.reason}`;
  if (results.length > 1) return 'more than one result';
  if (first.result.status === 'not-applicable') return 'not applicable: neither side reacts';
  if (first.result.status !== 'measured') return 'not measured';
  return first.result.differs === false ? 'matches' : 'differs';
}

/** Why the run as a whole cannot be judged against the list. */
function runProblems(lock, run) {
  const problems = [];
  if (runKey(run) !== lock.adapter) problems.push(`the run is on ${runKey(run) ?? 'an unknown adapter'}, the list on ${lock.adapter}`);
  if (run.width !== WIDTH) problems.push(`the run is ${run.width} px wide, not ${WIDTH}`);
  if (JSON.stringify(run.thresholds) !== JSON.stringify(THRESHOLDS)) problems.push('the run used other thresholds');
  return problems;
}

/** Why a pane of the key, on either side, gave no reliable image although it was measured. */
function incomplete(run, key) {
  const { renderer, component, theme } = parts(key);
  const sides = [PANE_NAMES.reference, PANE_NAMES[renderer]];
  if (sides.some(side => run.unstable.includes(`${component} ${theme} ${side}`))) return 'the pane never held still';
  if (sides.some(side => run.brokenImages.some(text => text.startsWith(`${component} ${side}: `)))) return 'images in the pane did not load';
  return null;
}

/**
 * Judges what the list protects of `renderers`. `registered` is what the viewer
 * has now, `{ component: [example] }`; `run` is null when nothing could be run.
 */
export function judge(lock, run, { registered, renderers = RENDERERS }) {
  const protectedKeys = [...lock.protected].sort().filter(key => renderers.includes(parts(key).renderer));
  const problems = run ? runProblems(lock, run) : [];
  if (!protectedKeys.length) problems.push(`the list protects nothing on ${renderers.map(r => PANE_NAMES[r]).join(' and ')}`);
  const results = run && resultsOf(run);
  const failures = [];
  for (const key of protectedKeys) {
    const { component, example } = parts(key);
    if (!registered[component]?.includes(example)) { failures.push({ key, reason: 'the example is no longer registered' }); continue; }
    const found = results ? results(key) : [];
    let reason = verdictOf(found);
    if (reason === 'matches') reason = incomplete(run, key) ?? reason;
    if (reason !== 'matches') failures.push({ key, reason, result: found[0]?.result });
  }
  return { ok: !problems.length && !failures.length, renderers, protectedKeys, problems, failures };
}

// ---- adding ----

const unsteady = (run, key) => {
  const { renderer, component, theme } = parts(key);
  // One late read in a pane: its other entries are the next to miss.
  if ([...run.rows, ...run.states].some(item => item.renderer === renderer && item.component === component && item.theme === theme
    && item.result.reason === UNREAD)) return 'the canvas of this pane was not read in time in a run';
  return incomplete(run, key);
};

function refuseRuns(lock, runs) {
  if (runs.length < MIN_RUNS) throw new Error(`add needs at least ${MIN_RUNS} runs, got ${runs.length}`);
  const [first] = runs;
  for (const run of runs) {
    if (!run.revision?.head || run.revision.head !== first.revision.head) throw new Error('the runs are not of one revision');
    if (run.revision.dirty !== false) throw new Error('a run has uncommitted changes');
    if (run.revision.built !== true) throw new Error('a run was not made with a viewer built from its revision');
    if (!run.id) throw new Error('a run has no id: it was made before runs had one');
    if (runs.filter(other => other.id === run.id).length > 1) throw new Error('the same run is given twice');
    if (run.partial?.includes('replaced panes')) throw new Error('a run has replaced panes');
    const problems = runProblems(lock, run);
    if (problems.length) throw new Error(problems.join('; '));
  }
}

/** Why a key matched in none or not all of the runs; `listed` says whether to keep that in the list. */
function refusal(key, runs, answers) {
  const verdicts = answers.map(results => verdictOf(results(key)));
  const never = NEVER_ADDED.find(rule => rule.is(parts(key)));
  if (never) return { reason: never.reason, listed: true };
  if (verdicts.every(v => v === 'matches')) {
    const reason = runs.map(run => unsteady(run, key)).find(Boolean);
    return reason ? { reason, listed: true } : null;
  }
  if (verdicts.every(v => v === 'differs')) return { reason: 'differs', listed: false };
  if (verdicts.every(v => v.startsWith('not applicable'))) return { reason: verdicts[0], listed: false };
  const unmeasured = [...new Set(verdicts.filter(v => v.startsWith('not measured')))].sort();
  if (unmeasured.length) return { reason: unmeasured.join('; '), listed: true };
  if (verdicts.every(v => v === 'no result')) return { reason: 'no result', listed: true };
  if (verdicts.some(v => v.startsWith('not applicable'))) return { reason: 'not applicable in some runs only', listed: true };
  return { reason: 'did not give the same result in every run', listed: true };
}

/** `only` holds key prefixes, cut at a `/` or a whole key. Throws without changing anything. */
export function addEntries(lock, runs, { only = [] } = {}) {
  refuseRuns(lock, runs);
  const answers = runs.map(resultsOf);
  const keys = new Set(lock.protected);
  for (const run of runs) for (const item of [...run.rows, ...run.states]) if (item.example !== '*') keys.add(keyOf(item));
  const within = (key, prefix) => key === prefix || key.startsWith(prefix.endsWith('/') ? prefix : `${prefix}/`);
  for (const prefix of only) {
    if (![...keys].some(key => within(key, prefix))) {
      const why = KEY.test(prefix) ? `: ${verdictOf(answers[0](prefix))}` : '';
      throw new Error(`nothing in the runs is ${prefix}${why}`);
    }
  }

  const before = new Set(lock.protected);
  const next = { adapter: lock.adapter, protected: [...lock.protected], removed: { ...lock.removed }, notProtected: { ...lock.notProtected } };
  const added = [], warnings = [], refused = {}, errors = [];
  for (const key of [...keys].sort()) {
    if (only.length && !only.some(prefix => within(key, prefix))) continue;
    const why = refusal(key, runs, answers);
    if (before.has(key)) {
      const verdicts = answers.map(results => verdictOf(results(key)));
      const bad = verdicts.find(v => v !== 'matches') ?? runs.map(run => unsteady(run, key)).find(Boolean);
      if (bad) (only.includes(key) ? errors : warnings).push(`${key} is protected and does not match: ${bad}`);
      continue;
    }
    if (!why) {
      added.push(key);
      next.protected.push(key);
      delete next.removed[key];
      delete next.notProtected[key];
      continue;
    }
    refused[why.reason] = (refused[why.reason] ?? 0) + 1;
    if (only.includes(key)) errors.push(`${key} is refused: ${why.reason}`);
    // A removed key keeps its own record: it may not be in two sections.
    if (own(next.removed, key)) continue;
    if (why.listed) next.notProtected[key] = why.reason;
    else delete next.notProtected[key];
  }
  if (errors.length) throw new Error(errors.join('\n'));
  const unreached = new Set(runs.flatMap(run => run.states.filter(item => item.example === '*')
    .map(item => `no control reached on ${PANE_NAMES[item.renderer]}, ${item.component} ${item.theme} ${item.state}: ${item.result.reason}`)));
  return { lock: next, added, refused, warnings: [...warnings, ...[...unreached].sort()] };
}

// ---- the list only grows ----

/** `base` is the list to compare with, or null when there was none. */
export function growth(base, current) {
  const problems = [];
  const kept = new Set(current.protected);
  if (base) {
    if (base.adapter !== current.adapter) problems.push(`the adapter changed from ${base.adapter} to ${current.adapter}`);
    for (const key of base.protected) {
      if (!kept.has(key) && !own(current.removed, key)) problems.push(`${key} is no longer protected and has no reason in "removed"`);
    }
    for (const key of Object.keys(base.removed)) {
      if (!kept.has(key) && !own(current.removed, key)) problems.push(`${key} is not protected again, and its "removed" record is gone`);
    }
  }
  const removals = Object.entries(sortedObject(current.removed))
    .map(([key, reason]) => ({ key, reason, isNew: !base || !own(base.removed, key) }));
  return { first: !base, problems, removals };
}

/** The list of `ref` against the one in `dir`; only a commit without the file is a first list. */
export function growthSince(ref, dir = here) {
  const git = (...args) => execFileSync('git', args, { cwd: dir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 64 * 1024 * 1024 });
  let commit;
  try { commit = git('rev-parse', '--verify', '--quiet', '--end-of-options', `${ref}^{commit}`).trim(); }
  catch { throw new Error(`cannot resolve ${ref || '(empty)'} to a commit`); }
  const current = readLock(dir);
  const at = (file, parse) => {
    if (!git('ls-tree', commit, '--', file).trim()) return null;
    const text = git('show', `${commit}:./${file}`);
    try { return parse(text); }
    catch (error) { throw new Error(`the list of ${ref} cannot be compared with, take a commit whose list has the form of today: ${error.message}`); }
  };
  const result = growth(at(LOCK_FILE, parseLock), current);
  // The known wrong findings only shrink; the first list of them has nothing to compare with.
  const known = at(WRONG_FILE, parseWrong);
  if (known) result.problems.push(...(existsSync(join(dir, WRONG_FILE)) ? wrongGrowth(known, readWrong(dir)) : [`${WRONG_FILE} is gone`]));
  return result;
}

// ---- the report ----

const count = (items, of) => items.reduce((counts, item) => ({ ...counts, [of(item)]: (counts[of(item)] ?? 0) + 1 }), {});

const detail = result => [
  result?.height && `height ${result.height.actual} instead of ${result.height.expected}`,
  result?.share !== undefined && `share ${(result.share * 100).toFixed(2)} %`,
  result?.findings?.length && result.findings.join(', '),
].filter(Boolean).join('; ');

export function lockReport(lock, verdict, registered) {
  const { renderers, protectedKeys, problems, failures } = verdict;
  const total = Object.values(registered).reduce((sum, ids) => sum + ids.length, 0);
  const listed = section => Object.entries(sortedObject(section)).filter(([key]) => renderers.includes(parts(key).renderer));
  const notProtected = listed(lock.notProtected);
  const lines = [`# Viewer lock: ${verdict.ok ? 'pass' : 'FAIL'}`, ''];
  for (const renderer of renderers) {
    const keys = protectedKeys.map(parts).filter(key => key.renderer === renderer);
    const examples = new Set(keys.map(key => `${key.component}/${key.example}`)).size;
    const slots = count(keys, key => key.slot);
    lines.push(`- ${PANE_NAMES[renderer]}: ${examples} of ${total} registered examples protected; entries: ${SLOTS.map(slot => `${slot} ${slots[slot] ?? 0}`).join(', ')}`);
  }
  if (problems.length) lines.push('', '## The run fails as a whole', '', ...problems.map(problem => `- ${problem}`));
  lines.push('', `## Failing entries: ${failures.length}`, '',
    ...failures.map(({ key, reason, result }) => `- \`${key}\`: ${[reason, detail(result)].filter(Boolean).join('; ')}`));
  const removed = Object.entries(sortedObject(lock.removed));
  lines.push('', `## Removed from the list: ${removed.length}`, '', ...removed.map(([key, reason]) => `- \`${key}\`: ${reason}`));
  lines.push('', `## Not protected, with a reason: ${notProtected.length}`, '',
    ...Object.entries(count(notProtected, ([, reason]) => reason)).sort().map(([reason, n]) => `- ${reason}: ${n}`));
  if (notProtected.length) {
    lines.push('', '<details><summary>All of them</summary>', '', ...notProtected.map(([key, reason]) => `- \`${key}\`: ${reason}`), '', '</details>');
  }
  return `${lines.join('\n')}\n`;
}

// ---- the command ----

const registry = () => {
  const out = {};
  for (const { component, id } of loadRows(here)) (out[component] ??= []).push(id);
  return out;
};

async function check(values) {
  const lock = readLock();
  const renderers = values.renderer ?? RENDERERS;
  for (const renderer of renderers) if (!RENDERERS.includes(renderer)) throw new Error(`--renderer: unknown value ${renderer}`);
  const registered = registry();
  const outDir = resolve(values.out ?? join(here, 'dist/viewer-lock'));
  mkdirSync(outDir, { recursive: true });
  const write = text => writeFileSync(join(outDir, 'lock.md'), text);
  let run = null;
  try {
    if (values.from) {
      if (values.from.length !== 1) throw new Error('check takes one --from');
      run = JSON.parse(readFileSync(values.from[0], 'utf8'));
    } else {
      const only = new Set(lock.protected.filter(key => {
        const { renderer, component, example } = parts(key);
        return renderers.includes(renderer) && registered[component]?.includes(example);
      }));
      const components = Object.keys(registered).filter(name => [...only].some(key => parts(key).component === name));
      if (components.length) {
        const jobs = values.jobs === undefined ? undefined : Number(values.jobs);
        if (jobs !== undefined && !(Number.isInteger(jobs) && jobs > 0)) throw new Error('--jobs needs a positive number');
        const { runComparison } = await import('./compare-viewer.mjs');
        try {
          // Pictures only: `structure` judges the reads of the full comparison, which has them already.
          run = await runComparison({ components, renderers, only, outDir, structure: false, ...(jobs && { jobs }) });
        } finally { (await import('./measure-input-text.mjs')).closeServer(); }
        writeFileSync(join(outDir, 'result.json'), `${JSON.stringify(run)}\n`);
      }
    }
  } catch (error) {
    write('# Viewer lock: FAIL\n\nThe comparison did not run; see the log.\n');
    throw error;
  }
  const verdict = judge(lock, run, { registered, renderers });
  const report = lockReport(lock, verdict, registered);
  write(report);
  console.log(report);
  return verdict.ok;
}

function add(values) {
  const files = values.from ?? [];
  const runs = files.map(file => JSON.parse(readFileSync(file, 'utf8')));
  const { lock, added, refused, warnings } = addEntries(readLock(), runs, { only: values.only });
  writeFileSync(join(here, LOCK_FILE), formatLock(lock));
  console.log(`added ${added.length}; protected ${lock.protected.length}`);
  for (const [reason, n] of Object.entries(refused).sort()) console.log(`refused, ${reason}: ${n}`);
  for (const warning of warnings) console.warn(`warning: ${warning}`);
  console.log(`written to ${relative(process.cwd(), join(here, LOCK_FILE))}`);
  return true;
}

/** Judges the structure of the protected examples in a finished full run. */
function structure(values) {
  if (values.from?.length !== 1) throw new Error('structure takes one --from');
  const lock = readLock();
  const run = JSON.parse(readFileSync(values.from[0], 'utf8'));
  const verdict = judgeStructure(lock.protected, readWrong(), run, runProblems(lock, run));
  const report = structureReport(verdict);
  const outDir = resolve(values.out ?? join(here, 'dist/viewer-lock'));
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, 'structure.md'), report);
  console.log(report);
  return verdict.ok;
}

/** Writes the list of known wrong findings anew; `growth` refuses one that rose without a reason. */
function known(values) {
  if (!values.from?.length) throw new Error('known needs --from');
  const lock = readLock();
  const runs = values.from.map(file => JSON.parse(readFileSync(file, 'utf8')));
  for (const run of runs) {
    const problems = runProblems(lock, run);
    if (problems.length) throw new Error(problems.join('; '));
  }
  writeFileSync(join(here, WRONG_FILE), formatWrong(knownWrong(lock.protected, readWrong(), runs)));
  console.log(`written to ${relative(process.cwd(), join(here, WRONG_FILE))}`);
  return true;
}

function grown(values) {
  if (values.base === undefined) throw new Error('growth needs --base <git ref>');
  const { first, problems, removals } = growthSince(values.base);
  if (first) console.log(`there is no ${LOCK_FILE} at ${values.base}: this is the first list`);
  console.log(`removed from the list: ${removals.length}`);
  for (const { key, reason, isNew } of removals) console.log(`- ${isNew ? '(new) ' : ''}${key}: ${reason}`);
  for (const problem of problems) console.error(problem);
  return !problems.length;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const [command, ...argv] = process.argv.slice(2);
    const many = { type: 'string', multiple: true }, one = { type: 'string' };
    const commands = {
      check: [check, { renderer: many, out: one, jobs: one, from: many }],
      add: [add, { from: many, only: many }],
      growth: [grown, { base: one }],
      structure: [structure, { from: many, out: one }],
      known: [known, { from: many }],
    };
    if (!Object.hasOwn(commands, command ?? '')) throw new Error('usage: viewer-lock.mjs check|add|growth|structure|known');
    const [body, options] = commands[command];
    if (!await body(parseArgs({ args: argv, options }).values)) process.exit(1);
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
