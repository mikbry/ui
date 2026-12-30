// #1320: the rules of the protected list on synthetic runs. No browser, no build.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, unlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { compareRest, THRESHOLDS, UNREAD, WIDTH } from './viewer-diff.mjs';
import { formatWrong, judgeStructure, knownWrong, parseWrong, structureReport, WRONG_FILE, wrongGrowth } from './viewer-lock-structure.mjs';
import { addEntries, formatLock, growth, growthSince, judge, LOCK_FILE, lockReport, MIN_RUNS, parseLock } from './viewer-lock.mjs';

const here = resolve(fileURLToPath(import.meta.url), '..');
const registered = { alert: ['demo', 'rtl'], carousel: ['plugin'], 'navigation-menu': ['demo'] };
const rest = 'dom/alert/demo/light/rest';
const hover = 'dom/alert/demo/light/hover-0';
const matching = { status: 'measured', differs: false, share: 0 };
const differing = { status: 'measured', differs: true, share: 0.01 };
const unmeasured = { status: 'not-measured', reason: 'capture failed' };

/** A result under a list key; `rest` goes to the rows, anything else to the states. */
const item = (key, result = matching) => {
  const [renderer, component, example, theme, slot] = key.split('/');
  const [state, n] = slot.split('-');
  return { renderer, component, example, theme, ...(slot !== 'rest' && { state, n: Number(n) }), result };
};
let made = 0;
const run = (items, extra = {}) => ({
  id: `run-${++made}`, revision: { head: 'a'.repeat(40), dirty: false, built: true }, platform: 'linux', adapter: { vendor: 'mesa' }, width: WIDTH, thresholds: { ...THRESHOLDS },
  partial: [], unstable: [], brokenImages: [], rows: items.filter(i => !i.state), states: items.filter(i => i.state), ...extra,
});
const lock = (list = [], extra = {}) => ({ adapter: 'linux-software', protected: list, removed: {}, notProtected: {}, ...extra });
const verdict = (list, got, options) => judge(lock(list), got, { registered, ...options });
const reasons = got => got.failures.map(f => f.reason);
const runs = (items, extra) => Array.from({ length: MIN_RUNS }, () => run(items, extra));

test('the list is written sorted with one entry per line, and read strictly', () => {
  const text = formatLock(lock([rest, hover], { removed: { 'dom/alert/rtl/light/rest': 'a: "b":' } }));
  assert.ok(text.includes(`\n  "${hover}",\n  "${rest}"\n`));
  assert.deepEqual(parseLock(text).protected, [hover, rest]);
  assert.deepEqual(parseLock(readFileSync(join(here, LOCK_FILE), 'utf8')).adapter, 'linux-software');
  const bad = (change, message) => assert.throws(() => parseLock(JSON.stringify({ ...lock(), ...change })), message);
  bad({ threshold: 0.1 }, /unknown field/);
  bad({ protected: ['dom/alert/demo/light'] }, /malformed key/);
  bad({ protected: ['dom/alert/*/light/rest'] }, /malformed key/);
  bad({ protected: [rest, rest] }, /duplicate key/);
  bad({ protected: [rest], removed: { [rest]: 'x' } }, /duplicate key/);
  bad({ removed: { [rest]: 'x' }, notProtected: { [rest]: 'y' } }, /duplicate key/);
  bad({ removed: { [rest]: ' ' } }, /no reason/);
  bad({ notProtected: { [rest]: '' } }, /no reason/);
  assert.throws(() => parseLock(`{"adapter":"a","protected":[],"removed":{"${rest}":"x","${rest}":"y"},"notProtected":{}}`), /duplicate key/);
});

test('only one measured result that does not differ passes', () => {
  assert.equal(verdict([rest, hover], run([item(rest), item(hover)])).ok, true);
  const fails = (items, reason) => assert.deepEqual(reasons(verdict([hover], run(items))), [reason]);
  fails([], 'no result');
  fails([item(hover, differing)], 'differs');
  fails([item(hover, { status: 'measured' })], 'differs');
  fails([item(hover, unmeasured)], 'not measured: capture failed');
  fails([item(hover, { status: 'not-applicable' })], 'not applicable: neither side reacts');
  fails([item(hover), item(hover)], 'more than one result');
  const whole = { renderer: 'dom', component: 'alert', example: '*', theme: 'light', state: 'hover+focus', n: 0, result: unmeasured };
  fails([whole], 'not measured: capture failed');
  fails([whole, item(hover)], 'not measured: capture failed');
  // Another batch, state kind or theme says nothing about it.
  assert.equal(verdict([hover], run([item(hover), { ...whole, examples: ['rtl'] }, { ...whole, state: 'open' }, { ...whole, theme: 'dark' }])).ok, true);
});

test('a match from a pane that never held still or had broken images fails, on either side', () => {
  const key = 'webgpu/alert/demo/light/rest';
  const of = extra => reasons(verdict([key], run([item(key)], extra), { renderers: ['webgpu'] }));
  for (const side of ['WebGPU', 'reference']) {
    assert.deepEqual(of({ unstable: [`alert light ${side}`] }), ['the pane never held still']);
    assert.deepEqual(of({ brokenImages: [`alert ${side}: 1`] }), ['images in the pane did not load']);
  }
  // Another theme, renderer or component says nothing about it, nor does a late read of another entry.
  assert.deepEqual(of({
    unstable: ['alert dark WebGPU', 'alert light DOM', 'alert-dialog light WebGPU'], brokenImages: ['alert DOM: 1', 'alert-dialog WebGPU: 1'],
  }), []);
  const late = item('webgpu/alert/rtl/light/hover-1', { status: 'not-measured', reason: UNREAD });
  assert.equal(verdict([key], run([item(key), late]), { renderers: ['webgpu'] }).ok, true);
});

test('an example no longer registered fails, also when the run has a result for it', () => {
  const gone = 'dom/alert/gone/light/rest';
  assert.deepEqual(reasons(verdict([gone], run([item(gone)]))), ['the example is no longer registered']);
  assert.deepEqual(reasons(verdict([rest], null)), ['no result']);
});

test('a run on another adapter, width or thresholds, and an empty list, fail as a whole', () => {
  for (const extra of [{ platform: 'darwin' }, { adapter: null }, { width: 320 }, { thresholds: { ...THRESHOLDS, wrong: 200 } }]) {
    const got = verdict([rest], run([item(rest)], extra));
    assert.equal(got.ok, false);
    assert.equal(got.problems.length, 1);
  }
  assert.equal(verdict([], run([])).ok, false);
  assert.equal(verdict([rest], run([item(rest)]), { renderers: ['webgpu'] }).ok, false);
});

test('the limit is that of compareRest: the list and the gate have none of their own', () => {
  const image = pixels => {
    const data = Buffer.alloc(640 * 280 * 3, 255);
    data.fill(0, 100 * 640 * 3, (100 * 640 + pixels) * 3);
    return { width: 640, height: 280, channels: 3, data };
  };
  // 640 x 280 x 0.002 = 358.4 pixels.
  const of = pixels => verdict([rest], run([item(rest, compareRest(image(0), image(pixels)))])).ok;
  assert.equal(of(358), true);
  assert.equal(of(359), false);
});

test('add takes what matches in every run, and lists what it cannot rely on', () => {
  const keys = {
    ok: rest, differs: hover, unmeasured: 'dom/alert/demo/light/hover-1', none: 'dom/alert/demo/light/open-0',
    mixed: 'dom/alert/demo/light/focus-0', flaky: 'dom/alert/demo/dark/rest', absent: 'dom/alert/demo/dark/hover-0',
    focus: 'dom/alert/rtl/light/focus-0', open: 'dom/alert/rtl/light/open-0', rtl: 'dom/alert/rtl/light/rest',
    moves: 'dom/carousel/plugin/light/rest', toggles: 'dom/navigation-menu/demo/dark/open-0',
  };
  const each = n => [
    item(keys.ok), item(keys.differs, differing), item(keys.unmeasured, n === 1 ? unmeasured : matching),
    item(keys.none, { status: 'not-applicable' }), item(keys.mixed, n ? matching : { status: 'not-applicable' }),
    item(keys.flaky, n === 2 ? differing : matching), ...(n ? [item(keys.absent)] : []),
    item(keys.focus), item(keys.open), item(keys.rtl), item(keys.moves), item(keys.toggles),
  ];
  const got = addEntries(lock([], { notProtected: { [keys.differs]: 'old', [keys.ok]: 'old' } }), [0, 1, 2].map(n => run(each(n))));
  assert.deepEqual(got.added, [keys.ok, keys.rtl]);
  assert.deepEqual(got.lock.notProtected, {
    [keys.unmeasured]: 'not measured: capture failed', [keys.mixed]: 'not applicable in some runs only',
    [keys.flaky]: 'did not give the same result in every run', [keys.absent]: 'did not give the same result in every run',
    [keys.focus]: "the control driven is the example's language picker", [keys.open]: "the control driven is the example's language picker",
    [keys.moves]: 'the example moves by itself',
    [keys.toggles]: 'the menu opens on hover after 200 ms and a click toggles it, so a slow click closes it',
  });
  assert.equal(got.refused.differs, 1);
  assert.equal(got.refused['not applicable: neither side reacts'], 1);
  parseLock(formatLock(got.lock));
});

test('add refuses a pane that never held still or had broken images, on either side', () => {
  const key = 'webgpu/alert/demo/light/rest';
  for (const [extra, added] of [
    [{ unstable: ['alert light WebGPU'] }, 0], [{ unstable: ['alert light reference'] }, 0],
    [{ brokenImages: ['alert WebGPU: 1'] }, 0], [{ brokenImages: ['alert reference: 2'] }, 0],
    [{ unstable: ['alert light DOM', 'alert dark WebGPU'], brokenImages: ['alert DOM: 1'] }, 1],
  ]) {
    const got = addEntries(lock(), [run([item(key)]), run([item(key)], extra), run([item(key)])]);
    assert.equal(got.added.length, added, JSON.stringify(extra));
    assert.equal(Object.keys(got.lock.notProtected).length, 1 - added);
  }
});

test('add leaves out a whole canvas pane that was read late once', () => {
  const same = 'webgpu/alert/demo/light/hover-0', other = 'webgpu/alert/demo/dark/hover-0', dom = 'dom/alert/demo/light/hover-0';
  const late = run([same, other, dom].map(key => item(key)).concat(item('webgpu/alert/rtl/light/hover-1', { status: 'not-measured', reason: UNREAD })));
  const good = () => run([same, other, dom].map(key => item(key)));
  const got = addEntries(lock(), [good(), late, good()]);
  assert.deepEqual(got.added, [dom, other]);
  assert.match(got.lock.notProtected[same], /not read in time/);
});

test('the first hover of an RTL example is never added, the second is', () => {
  const got = addEntries(lock(), runs([item('dom/alert/rtl/light/hover-0'), item('dom/alert/rtl/light/hover-1')]));
  assert.deepEqual(got.added, ['dom/alert/rtl/light/hover-1']);
});

test('add needs enough runs of one clean revision, adapter, width and thresholds', () => {
  const good = () => run([item(rest)]);
  assert.throws(() => addEntries(lock(), [good(), good()]), /at least 3 runs/);
  for (const [extra, message] of [
    [{ revision: { head: 'b'.repeat(40), dirty: false, built: true } }, /one revision/], [{ revision: { head: 'a'.repeat(40), dirty: true } }, /uncommitted/],
    [{ platform: 'darwin' }, /the list on linux-software/], [{ width: 320 }, /px wide/], [{ thresholds: {} }, /thresholds/],
    [{ partial: ['replaced panes'] }, /replaced panes/], [{ id: undefined }, /no id/],
    [{ revision: { head: 'a'.repeat(40), dirty: false, built: false } }, /not made with a viewer built from its revision/],
  ]) assert.throws(() => addEntries(lock(), [good(), good(), run([item(rest)], extra)]), message);
  // A copy of a result file is not another run.
  const one = good();
  assert.throws(() => addEntries(lock(), [good(), one, structuredClone(one)]), /same run is given twice/);
  assert.throws(() => addEntries(lock(), [one, one, one]), /same run is given twice/);
});

test('add --only: a refused exact key is an error, a prefix is cut at a slash', () => {
  const other = 'dom/alert-dialog/demo/light/rest';
  const got = runs([item(rest), item(hover, differing), item(other)]);
  assert.deepEqual(addEntries(lock(), got, { only: ['dom/alert'] }).added, [rest]);
  assert.deepEqual(addEntries(lock(), got, { only: ['dom/alert', 'dom/alert-dialog/'] }).added, [other, rest]);
  assert.throws(() => addEntries(lock(), got, { only: [hover] }), /hover-0 is refused: differs/);
  assert.throws(() => addEntries(lock(), got, { only: ['dom/alert/demo/light/open-0'] }), /open-0: no result/);
  assert.throws(() => addEntries(lock(), got, { only: ['dom/ale'] }), /nothing in the runs/);
});

test('add never takes an entry off, and moves a removed key back only when it matches', () => {
  const list = lock([rest], { removed: { [hover]: 'why' } });
  const bad = addEntries(list, runs([item(rest, differing), item(hover, unmeasured)]));
  assert.deepEqual(bad.lock, list);
  assert.match(bad.warnings[0], /is protected and does not match: differs/);
  assert.throws(() => addEntries(list, runs([item(rest, differing)]), { only: [rest] }), /is protected and does not match: differs/);
  const good = addEntries(list, runs([item(rest), item(hover)]));
  assert.deepEqual(good.lock.protected, [rest, hover]);
  assert.deepEqual(good.lock.removed, {});
});

test('the list only grows, or a removal gives its reason', () => {
  const base = lock([rest, hover], { removed: { 'dom/alert/rtl/light/rest': 'old' } });
  const kept = { 'dom/alert/rtl/light/rest': 'old' };
  assert.deepEqual(growth(base, base).problems, []);
  assert.match(growth(base, lock([rest], { removed: kept })).problems[0], /no longer protected/);
  const removed = growth(base, lock([rest], { removed: { ...kept, [hover]: 'moved' } }));
  assert.deepEqual(removed.problems, []);
  assert.deepEqual(removed.removals.map(r => [r.key, r.isNew]), [[hover, true], ['dom/alert/rtl/light/rest', false]]);
  assert.match(growth(base, lock([rest, hover])).problems[0], /record is gone/);
  assert.deepEqual(growth(base, lock([rest, hover, 'dom/alert/rtl/light/rest'])).problems, []);
  assert.match(growth(base, { ...base, adapter: 'darwin-hardware' }).problems[0], /adapter changed/);
});

test('growth reads the base from git, and never passes without it', () => {
  const root = mkdtempSync(join(tmpdir(), 'viewer-lock-'));
  const git = (...args) => execFileSync('git', ['-C', root, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', '-c', 'commit.gpgsign=false', ...args], { encoding: 'utf8' }).trim();
  const write = list => writeFileSync(join(root, LOCK_FILE), formatLock(list));
  const commit = () => { git('add', '-A'); git('commit', '-q', '--allow-empty', '-m', 'x'); return git('rev-parse', 'HEAD'); };
  try {
    git('init', '-q');
    const empty = commit();
    write(lock([rest]));
    const listed = commit();
    assert.equal(growthSince(empty, root).first, true);
    assert.deepEqual(growthSince(listed, root).problems, []);
    for (const ref of ['nothing', '0'.repeat(40), '', '--all']) assert.throws(() => growthSince(ref, root), /cannot resolve/);
    write(lock());
    assert.equal(growthSince(listed, root).problems.length, 1);
    write(lock([], { removed: { [rest]: 'why' } }));
    assert.deepEqual(growthSince(listed, root).problems, []);
    const removed = commit();
    write(lock());
    assert.match(growthSince(removed, root).problems[0], /record is gone/);
    unlinkSync(join(root, LOCK_FILE));
    assert.throws(() => growthSince(listed, root), /ENOENT/);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

// ---- the structure of the protected examples (#1426) ----

const keyboard = { part: 'focused control "Save"', property: 'keyboard', expected: 'reaches it', actual: 'is not reached with the Tab key', count: 1, level: 'wrong' };
const read = (state, findings = [], extra = {}) => ({ component: 'alert', example: 'demo', theme: 'light', renderer: 'dom', state, findings, notCompared: [], ...extra });
/** A run in which the picture of `rest` matches, with these structural reads in place of clean ones. */
const structured = (...reads) => run([item(rest)], {
  registered,
  structure: [...['rest', 'rest-2x', 'keyboard', 'keyboard-viewer'].filter(state => !reads.some(r => r.state === state)).map(state => read(state)), ...reads],
});
const listed = (wrong = {}, raised = {}) => ({ raised, wrong });
const structureOf = (got, known = listed(), keys = [rest]) => judgeStructure(keys, known, got);
const entry = 'dom/alert/demo/light/keyboard';

test('a new wrong finding fails a protected example whose picture matches', () => {
  assert.equal(structureOf(structured()).ok, true);
  const unreachable = structured(read('keyboard', [keyboard]));
  assert.equal(verdict([rest], unreachable).ok, true);
  const got = structureOf(unreachable);
  assert.equal(got.ok, false);
  assert.deepEqual(got.failures.map(f => [f.entry, f.property, f.known, f.count]), [[entry, 'keyboard', 0, 1]]);
  assert.match(structureReport(got), /FAIL[^]*light\/keyboard` keyboard of focused control "Save", 1 instead of 0: focused control "Save" is not reached with the Tab key/);
  const jumps = { part: 'thumb', property: 'moves', expected: 'takes 150 ms', actual: 'jumps', level: 'wrong' };
  assert.equal(structureOf(structured(read('motion', [jumps]))).ok, false);
  // Only a wrong finding counts, and only in an entry that is protected.
  assert.equal(structureOf(structured(read('keyboard', [{ ...keyboard, level: 'small' }]))).ok, true);
  assert.equal(structureOf(structured(read('open', [keyboard]), read('hover-0', [keyboard]), read('motion', [keyboard], { example: 'rtl' }))).ok, true);
  assert.equal(structureOf(structured(read('hover-0', [keyboard])), listed(), [rest, hover]).ok, false);
  const open = 'dom/alert/demo/light/open-0';
  for (const state of ['open', 'chosen']) assert.equal(structureOf(structured(read('open'), read(state, [keyboard])), listed(), [open]).ok, false);
});

/** The finding about the ink of these texts, as `compareStructure` states it, and what the list has of them. */
const texts = (...names) => {
  const members = names.map(name => `text "${name}" at 1x`);
  const listedNames = `${names.slice(0, 3).map(name => `"${name}"`).join(', ')}${names.length > 3 ? ', …' : ''}`;
  return read('rest', [{ part: names.length > 1 ? `${names.length} texts (${listedNames}) at 1x` : members[0], property: 'ink', expected: '', actual: 'lighter', level: 'wrong', ...(names.length > 1 && { members }) }]);
};
const inks = (...names) => Object.fromEntries(names.map(name => [`text "${name}" at 1x`, 1]));

test('what was wrong already passes, and one more of it does not', () => {
  const known = listed({ [rest]: { ink: inks('a', 'b', 'c', 'd') } });
  assert.equal(structureOf(structured(texts('a', 'b', 'c', 'd')), known).ok, true);
  assert.deepEqual(structureOf(structured(texts('a', 'b', 'c', 'd', 'e')), known).failures.map(f => [f.part, f.known, f.count]), [['text "e" at 1x', 0, 1]]);
  // One less is no new finding, although the words of the group are others, and those of the last text alone too.
  for (const left of [['a', 'b', 'c'], ['d']]) {
    const less = structureOf(structured(texts(...left)), known);
    assert.deepEqual([less.ok, less.better], [true, ['a', 'b', 'c', 'd'].filter(name => !left.includes(name)).map(name => `${rest} ink: text "${name}" at 1x`)]);
  }
  // Another property of the same entry is new.
  assert.equal(structureOf(structured(read('rest', [keyboard])), known).ok, false);
});

test('a part that was repaired makes no room for another that broke', () => {
  const width = part => ({ part, property: 'width', expected: 100, actual: 120, level: 'wrong' });
  const known = listed({ [rest]: { width: { 'button "Save"': 1 } } });
  assert.equal(structureOf(structured(read('rest', [width('button "Save"')])), known).ok, true);
  const swapped = structureOf(structured(read('rest', [width('button "Cancel"')])), known);
  assert.deepEqual([swapped.ok, swapped.failures.map(f => f.part), swapped.better], [false, ['button "Cancel"'], [`${rest} width: button "Save"`]]);
  // Also where the words of the group do not name it: both runs say 4 texts ("a", "b", "c", …).
  const cut = structureOf(structured(texts('a', 'b', 'c', 'e')), listed({ [rest]: { ink: inks('a', 'b', 'c', 'd') } }));
  assert.deepEqual([cut.ok, cut.failures.map(f => f.part)], [false, ['text "e" at 1x']]);
  const controls = (...names) => ({ ...keyboard, part: names[0], count: names.length, members: names });
  const walk = structureOf(structured(read('keyboard', [controls('one', 'three')])), listed({ [entry]: { keyboard: { one: 1, two: 1 } } }));
  assert.deepEqual([walk.ok, walk.failures.map(f => f.part)], [false, ['three']]);
  // Of parts that moved together only those that are wrong by themselves are known: the first can still become wrong.
  const moved = wrong => ({ part: '3 texts and controls ("a", "b", "c")', property: 'place', expected: '', actual: 'moved 0 right, 4 down', level: 'wrong', members: ['a', 'b', 'c'], ...(wrong && { wrong }) });
  const some = knownWrong([rest], listed(), [structured(read('rest', [moved(['b', 'c'])]))]);
  assert.deepEqual(some.wrong, { [rest]: { place: { b: 1, c: 1 } } });
  assert.equal(structureOf(structured(read('rest', [moved(['b', 'c'])])), some).ok, true);
  assert.deepEqual(structureOf(structured(read('rest', [moved()])), some).failures.map(f => f.part), ['a']);
  // A part that is missing is not the one that is there too much.
  const presence = actual => read('rest', [{ part: 'separator 2', property: 'presence', expected: '', actual, level: 'wrong' }]);
  const missing = knownWrong([rest], listed(), [structured(presence('missing'))]);
  assert.deepEqual([presence('missing'), presence('present')].map(got => structureOf(structured(got), missing).ok), [true, false]);
});

test('parts of one name are counted, and a group that does not name its parts is refused', () => {
  const zero = { part: 'input "0"', property: 'height', expected: 32, actual: 20, level: 'wrong' };
  const known = listed({ [rest]: { height: { 'input "0"': 2 } } });
  assert.equal(structureOf(structured(read('rest', [zero, zero])), known).ok, true);
  assert.deepEqual(structureOf(structured(read('rest', [zero, zero, zero])), known).failures.map(f => [f.known, f.count]), [[2, 3]]);
  const [group] = texts('a', 'b').findings;
  for (const unnamed of [{ ...group, members: undefined }, { ...group, members: undefined, part: 'texts "a", "b"' }, { ...keyboard, count: 2 }]) {
    const got = structured(read('rest', [unnamed]));
    assert.throws(() => structureOf(got), /does not name each part/);
    assert.throws(() => knownWrong([rest], listed(), [got]), /does not name each part/);
  }
});

test('the walk from pane to pane is judged as a state of its own, and listed', () => {
  const state = 'dom/alert/demo/light/keyboard-viewer';
  for (const [reads, property] of [[[read('keyboard-viewer', [keyboard])], 'keyboard'], [[read('keyboard-viewer', [], { findings: undefined, reason: 'pane failed to load' })], 'not read']]) {
    assert.deepEqual(structureOf(structured(...reads)).failures.map(f => [f.entry, f.property]), [[state, property]]);
    const list = knownWrong([rest], listed(), [structured(...reads)]);
    assert.deepEqual(parseWrong(formatWrong(list)), list);
    assert.equal(structureOf(structured(...reads), list).ok, true);
  }
  const without = structured();
  without.structure = without.structure.filter(r => r.state !== 'keyboard-viewer');
  assert.deepEqual(structureOf(without).failures.map(f => [f.entry, f.property]), [[state, 'not read']]);
});

test('a structure that was not read is no pass', () => {
  const failed = got => structureOf(got).failures.map(f => [f.entry, f.property]);
  const unread = { findings: undefined, reason: 'browser stopped responding' };
  assert.deepEqual(failed(structured(read('keyboard', [], unread))), [[entry, 'not read']]);
  // One about a whole pane reaches the examples it covers; without any, there is no result.
  assert.deepEqual(failed(structured(read('keyboard', [], { ...unread, example: '*' }))), [[entry, 'not read']]);
  assert.deepEqual(failed(structured(read('keyboard', [], { ...unread, example: '*', examples: ['rtl'] }))), [[entry, 'not read']]);
  assert.deepEqual(failed(structured(read('keyboard'), read('keyboard', [], { ...unread, example: '*', examples: ['rtl'] }))), []);
  const known = listed({ [entry]: { 'not read': { 'the state': 1 } } });
  assert.deepEqual(structureOf(structured(read('keyboard', [], unread)), known), { ok: true, problems: [], failures: [], better: [], unread: [entry], unseen: [] });
  // Once it is read, it is judged as any other.
  assert.deepEqual(structureOf(structured(read('keyboard', [keyboard])), known).failures.map(f => [f.entry, f.property]), [[entry, keyboard.property]]);
  const now = structureOf(structured(read('keyboard')), known);
  assert.deepEqual([now.ok, now.better, now.unread], [true, [`${entry} not read: the state`], []]);
  assert.equal(structureOf(run([item(rest)], { registered, structure: [] })).ok, false);
  assert.equal(structureOf({ ...structured(), partial: ['structure'] }).ok, false);
  assert.equal(judgeStructure([rest], listed(), structured(), ['another adapter']).ok, false);
});

test('the known wrong findings are the most of any run, and rise only with a new reason', () => {
  const list = knownWrong([rest], listed({}, { ink: 'why' }), [structured(), structured(read('keyboard', [keyboard, keyboard])), structured(read('keyboard', [keyboard, { ...keyboard, part: 'other' }]))]);
  assert.deepEqual(list, listed({ [entry]: { keyboard: { [keyboard.part]: 2, other: 1 } } }, { ink: 'why' }));
  const of = (count, raised) => listed({ [entry]: { keyboard: { one: count } } }, raised);
  assert.deepEqual(wrongGrowth(of(3), of(2)), []);
  assert.deepEqual(wrongGrowth(of(3), listed()), []);
  assert.match(wrongGrowth(of(3), of(4))[0], /light\/keyboard keyboard: one rose to 4/);
  // Another part in place of a known one is a new one.
  assert.match(wrongGrowth(of(1), listed({ [entry]: { keyboard: { two: 1 } } }))[0], /keyboard: two rose to 1/);
  assert.equal(wrongGrowth(listed(), of(1)).length, 1);
  for (const name of [entry, 'keyboard']) {
    assert.deepEqual(wrongGrowth(of(3), of(4, { [name]: 'a new measure' })), []);
    // The reason of an earlier rise is none for this one.
    assert.equal(wrongGrowth(of(3, { [name]: 'a new measure' }), of(4, { [name]: 'a new measure' })).length, 1);
  }
});

test('the known wrong findings are read strictly, and the stored ones are of protected examples', () => {
  const text = formatWrong(listed({ [entry]: { moves: { b: 1, a: 1 }, keyboard: { a: 2 } } }));
  assert.deepEqual(parseWrong(text).wrong, { [entry]: { keyboard: { a: 2 }, moves: { a: 1, b: 1 } } });
  assert.throws(() => parseWrong(formatWrong(listed({ 'dom/alert/demo/light/none': { ink: { a: 1 } } }))), /malformed entry/);
  for (const counts of [{}, { ink: {} }, { ink: 1 }, { ink: { a: 0 } }, { ink: { a: 1.5 } }]) assert.throws(() => parseWrong(formatWrong(listed({ [entry]: counts }))), /needs a count/);
  assert.throws(() => parseWrong(formatWrong(listed({}, { ink: ' ' }))), /no reason/);
  assert.throws(() => parseWrong('{}'), /raised and wrong/);
  assert.throws(() => parseWrong(text.replace(' "wrong": {\n', ` "wrong": {\n  "${entry}": {"ink":{"a":1}},\n`)), /not as/);
  const { wrong } = parseWrong(readFileSync(join(here, WRONG_FILE), 'utf8'));
  const pane = key => key.slice(0, key.lastIndexOf('/'));
  const panes = new Set(parseLock(readFileSync(join(here, LOCK_FILE), 'utf8')).protected.map(pane));
  assert.deepEqual(Object.keys(wrong).filter(name => !panes.has(pane(name))), []);
});

test('growth compares the known wrong findings with those of the base', () => {
  const root = mkdtempSync(join(tmpdir(), 'viewer-lock-'));
  const git = (...args) => execFileSync('git', ['-C', root, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', '-c', 'commit.gpgsign=false', ...args], { encoding: 'utf8' }).trim();
  const write = count => writeFileSync(join(root, WRONG_FILE), formatWrong(listed({ [entry]: { keyboard: { one: count } } })));
  const commit = () => { git('add', '-A'); git('commit', '-q', '-m', 'x'); return git('rev-parse', 'HEAD'); };
  try {
    git('init', '-q');
    writeFileSync(join(root, LOCK_FILE), formatLock(lock([rest])));
    const before = commit();
    // The first list has nothing to compare with.
    write(2);
    assert.deepEqual(growthSince(before, root).problems, []);
    const base = commit();
    write(3);
    assert.match(growthSince(base, root).problems[0], /rose to 3/);
    write(1);
    assert.deepEqual(growthSince(base, root).problems, []);
    // A base whose list has no parts, only counts: said of the base, not of the list here.
    writeFileSync(join(root, WRONG_FILE), JSON.stringify({ raised: {}, wrong: { [entry]: { keyboard: 1 } } }));
    const older = commit();
    write(1);
    assert.throws(() => growthSince(older, root), new RegExp(`the list of ${older} cannot be compared with.*needs a count for each part`));
    unlinkSync(join(root, WRONG_FILE));
    assert.match(growthSince(base, root).problems[0], /is gone/);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test('the report counts what is protected and shows failures and removals', () => {
  const list = lock([rest, hover], { removed: { 'dom/alert/rtl/light/rest': 'gone for now' }, notProtected: { 'dom/alert/rtl/light/open-0': 'why' } });
  const got = judge(list, run([item(rest, { ...differing, height: { expected: 10, actual: 12 } }), item(hover)]), { registered, renderers: ['dom'] });
  const text = lockReport(list, got, registered);
  assert.match(text, /DOM: 1 of 4 registered examples protected; entries: rest 1, hover-0 1, hover-1 0/);
  assert.match(text, /demo\/light\/rest`: differs; height 12 instead of 10; share 1\.00 %/);
  assert.match(text, /rtl\/light\/rest`: gone for now/);
  assert.match(text, /- why: 1/);
  assert.match(text, /<details>/);
});

test('the report lists the differences that nobody sees under a heading, and they fail nothing', () => {
  const reason = 'nobody sees it: the role is link, in the reference button';
  const got = structureOf(structured(read('keyboard', [], { notCompared: [{ reason, count: 2 }, { reason: 'the pane states no panel', count: 1 }] })));
  assert.equal(got.ok, true);
  assert.ok(structureReport(got).endsWith(`## Differences that nobody sees\n\n- ${reason}: 2\n`));
});
