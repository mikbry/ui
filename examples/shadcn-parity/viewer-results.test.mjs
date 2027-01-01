// #1334: what a comparison result means for an example, and the local index.
// No browser, no build.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { exampleOptions, narrowRun, readIndex, writeLocal } from './compare-viewer.mjs';
import { compareRest, compareState, differenceImage, record, renderTable, THRESHOLDS, WIDTH } from './viewer-diff.mjs';
import { countsOf, entriesOf, isOlder, pickRun, protectedOf, readEntry, resultsData, shownStatus, slotsOf, standInsData, standInsOf, statusOf, statusWords, writeEntry } from './viewer-results.mjs';

const measured = (differs, extra) => ({ status: 'measured', differs, share: differs ? 0.05 : 0, ...extra });
const unmeasured = reason => ({ status: 'not-measured', reason });
const item = (renderer, theme, result, extra) => ({ component: 'a', example: 'x', renderer, theme, result, ...extra });
const RENDERERS = ['dom', 'webgpu'], THEMES = ['light', 'dark'];

/** A full run of `a/x` and `a/y` in which everything matches. */
function run(over = {}) {
  const rows = [], states = [];
  for (const renderer of RENDERERS) {
    for (const theme of THEMES) {
      for (const example of ['x', 'y']) {
        rows.push(item(renderer, theme, measured(false, { share: 0.0001 }), { example }));
        states.push(item(renderer, theme, measured(false), { example, state: 'hover', n: 0 }),
          item(renderer, theme, { status: 'not-applicable' }, { example, state: 'focus', n: 0 }));
      }
    }
  }
  return {
    id: 'run', at: '2026-01-02T10:00:00.000Z', revision: { head: 'aaaaaaaaaaaa', dirty: false }, adapter: { vendor: 'apple' },
    platform: 'darwin', date: '2026-01-02', width: WIDTH, thresholds: THRESHOLDS, partial: [], themes: THEMES,
    stateKinds: ['hover', 'focus', 'open'], registered: { a: ['x', 'y'] }, unstable: [], brokenImages: [], source: 'one',
    pictures: {}, differences: {}, rows, states, ...over,
  };
}
/** The run with some results replaced: `change(item)` returns a result or nothing. */
const changed = change => {
  const base = run();
  const apply = list => list.map(r => ({ ...r, result: change(r) || r.result }));
  return { ...base, rows: apply(base.rows), states: apply(base.states) };
};
const status = (kept, renderer = 'dom', example = 'x') => statusOf(kept, renderer, 'a', example).status;
const older = kept => { const { entries, ...rest } = kept; return rest; };

test('an entry is written as one line and read back', () => {
  const slots = {
    rest: measured(true, { share: 0.00227, height: { expected: 280, actual: 290.5 } }),
    'hover-0': measured(true, { share: 0, findings: ['no reaction', 'drawn differently'] }),
    'hover-1': measured(false, { share: 0 }),
    'focus-0': { status: 'not-applicable' },
    'open-0': unmeasured("reference: pane taller than the adapter's largest texture"),
    focus: unmeasured('focus did not reach the control in WebGPU'),
  };
  const text = writeEntry(slots);
  assert.ok(!text.includes('\n'));
  assert.match(text, /^rest differs 0\.227% height 280\/290\.5; hover-0 differs 0\.000% \[no reaction, drawn differently\]; hover-1 matches/);
  assert.deepEqual(readEntry(text), slots);
  assert.equal(readEntry(writeEntry({ rest: unmeasured('a; b') })).rest.reason, 'a, b');
  // The verdict is not derived from the rounded share.
  assert.equal(readEntry(writeEntry({ rest: measured(true, { share: 0.0020000001 }) })).rest.differs, true);
  assert.equal(readEntry('rest matches; hover-0 broken'), null);
  assert.equal(readEntry(undefined), null);
});

test('a result about a whole pane reaches every row it covers, and only those', () => {
  const star = (examples, state) => item('dom', 'light', unmeasured('reference: x'), { example: '*', state, n: 0, ...(examples && { examples }) });
  const all = entriesOf({ registered: { a: ['x', 'y', 'z'] }, rows: [], states: [star(null, 'hover+focus')] });
  assert.deepEqual(Object.keys(all.dom), ['a/x/light', 'a/y/light', 'a/z/light']);
  assert.equal(all.dom['a/z/light'], 'hover not measured (reference: x); focus not measured (reference: x)');
  const some = entriesOf({ registered: { a: ['x', 'y', 'z'] }, rows: [], states: [star(['y'], 'open')] });
  assert.deepEqual(some.dom, { 'a/y/light': 'open not measured (reference: x)' });
});

test('a record keeps the entries, the broken images and the source', () => {
  const kept = record(run({ brokenImages: ['a DOM: 1'] }));
  assert.equal(kept.source, 'one');
  assert.deepEqual(kept.brokenImages, ['a DOM: 1']);
  assert.equal(kept.entries.webgpu['a/y/dark'], 'rest matches 0.010%; hover-0 matches 0.000%; focus-0 n/a');
});

test('an example matches only when everything was measured', () => {
  const kept = record(run());
  assert.equal(status(kept), 'matches');
  assert.equal(status(null), 'unmeasured');
  assert.equal(status(kept, 'dom', 'z'), 'unmeasured');
  assert.equal(statusOf(kept, 'dom', 'b', 'x').status, 'unmeasured');
  const partly = statusOf(record(changed(r => r.theme === 'dark' && r.state === 'hover' && unmeasured('not reached'))), 'dom', 'a', 'x');
  assert.equal(statusWords(partly), 'not fully measured');
  assert.equal(statusWords(statusOf(null, 'dom', 'a', 'x')), 'not measured');
  // One entry that differs outweighs anything missing, in either theme.
  assert.equal(status(record(changed(r => (r.theme === 'dark' && !r.state ? measured(true)
    : r.state === 'hover' ? unmeasured('not reached') : null)))), 'differs');
});

test('absence is never a match', () => {
  const without = keep => { const base = run(); return record({ ...base, rows: base.rows.filter(keep), states: base.states.filter(keep) }); };
  // A renderer, a theme, a rest result, one renderer's state.
  assert.equal(status(without(r => r.renderer !== 'webgpu'), 'webgpu'), 'unmeasured');
  assert.equal(status(without(r => r.theme !== 'dark')), 'unmeasured');
  assert.equal(status(without(r => r.state || r.theme !== 'light')), 'unmeasured');
  assert.equal(status(without(r => !(r.renderer === 'webgpu' && r.state === 'hover')), 'webgpu'), 'unmeasured');
  assert.equal(status(record(run({ themes: ['light'] }))), 'unmeasured');
  assert.equal(status(record(run({ stateKinds: ['hover'] }))), 'unmeasured');
  assert.equal(status(record(run({ registered: { a: ['y'] } }))), 'unmeasured');
  // A whole pane that was not measured.
  const star = record({ ...run(), states: [...run().states, item('dom', 'dark', unmeasured('r'), { example: '*', state: 'open', n: 0 })] });
  assert.equal(status(star), 'unmeasured');
  assert.equal(status(star, 'webgpu'), 'matches');
  // A line that cannot be read.
  const broken = record(run());
  broken.entries.dom['a/x/light'] += '; ???';
  assert.equal(status(broken), 'unmeasured');
});

test('a record without entries says what differs and what is missing', () => {
  const kept = older(record(run()));
  assert.equal(status(kept), 'matches');
  assert.deepEqual(slotsOf(kept, 'dom', 'a', 'x', 'light').rest, { status: 'measured', differs: false });
  assert.equal(status(older(record(changed(r => r.renderer === 'dom' && r.state === 'focus' && measured(true))))), 'differs');
  assert.equal(status(older(record(changed(r => r.renderer === 'dom' && r.state === 'hover' && unmeasured('r'))))), 'unmeasured');
  assert.equal(status(older(record(changed(r => r.renderer === 'dom' && !r.state && unmeasured('r'))))), 'unmeasured');
  // A renderer that did not run has nothing in either list.
  const base = run();
  const domOnly = older(record({ ...base, rows: base.rows.filter(r => r.renderer === 'dom'), states: base.states.filter(r => r.renderer === 'dom') }));
  assert.equal(status(domOnly), 'matches');
  assert.equal(status(domOnly, 'webgpu'), 'unmeasured');
  for (const examples of [undefined, ['x']]) {
    const star = older(record({ ...run(), states: [...run().states, item('dom', 'dark', unmeasured('r'), { example: '*', state: 'hover+focus', n: 0, ...(examples && { examples }) })] }));
    assert.equal(status(star), 'unmeasured');
    assert.equal(status(star, 'dom', 'y'), examples ? 'matches' : 'unmeasured');
  }
});

/** A structural read of `a/x` and `a/y` in both themes and panes, with what `change(read)` returns laid on it. */
const structure = change => RENDERERS.flatMap(renderer => THEMES.flatMap(theme => ['x', 'y'].map(example => {
  const read = { component: 'a', example, theme, renderer, state: 'keyboard' };
  return { ...read, findings: [], notCompared: [], ...change(read) };
})));
const skipped = { part: 'focused control "Save"', property: 'keyboard', expected: 'reaches it', actual: 'is not reached with the Tab key', count: 1, level: 'wrong' };
const onDom = r => r.renderer === 'dom' && r.example === 'x' && r.theme === 'dark';

test('a wrong structure is the verdict of an example whose pictures match', () => {
  const words = 'keyboard: focused control "Save" is not reached with the Tab key; the reference reaches it';
  const got = run({ structure: structure(r => onDom(r) && { findings: [{ ...skipped, level: 'small' }, skipped] }) });
  const kept = JSON.parse(JSON.stringify(record(got)));
  assert.equal(kept.structure.dom['a/x/dark'], `wrong: ${words}`);
  assert.deepEqual(statusOf(kept, 'dom', 'a', 'x'), { status: 'wrong', measured: true, reason: `dark, ${words}` });
  assert.equal(status(kept, 'webgpu'), 'matches');
  assert.equal(status(kept, 'dom', 'y'), 'matches');
  const lines = renderTable(got).split('\n');
  assert.ok(lines.includes(`| a/x | wrong: dark, ${words} | matches |`), lines.filter(line => line.startsWith('| a/')).join('\n'));
  assert.ok(lines.includes('| a/y | matches | matches |'));
  // The viewer reads the same record, and counts no match.
  const data = resultsData({ summary: { runs: { one: kept } } });
  assert.equal(countsOf(data, { examples: {} }, 'a', ['x', 'y']).dom.matches, 1);
});

test('the worst level gives the verdict, and a structure that was not read is no match', () => {
  const of = (change, over) => statusOf(record(run({ structure: structure(r => (onDom(r) ? change : null)), ...over })), 'dom', 'a', 'x');
  const small = { findings: [{ ...skipped, level: 'small' }] };
  assert.equal(statusWords(of(small)), 'small difference');
  assert.match(of(small).reason, /^dark, keyboard: focused control/);
  const wrongPicture = changed(r => r.renderer === 'dom' && !r.state && measured(true));
  assert.deepEqual(of(small, { rows: wrongPicture.rows }), { status: 'differs', measured: true, reason: 'light, rest: 5.000 % wrong pixels' });
  assert.equal(of({ findings: [skipped] }, { rows: wrongPicture.rows }).status, 'wrong');
  const unread = of({ findings: undefined, reason: 'browser stopped responding' });
  assert.deepEqual([statusWords(unread), unread.reason], ['not fully measured', 'dark, keyboard: browser stopped responding']);
  // A read of a whole pane reaches its rows; an example with no read at all is a gap.
  const whole = record(run({ structure: [...structure(() => null), { component: 'a', example: '*', theme: 'dark', renderer: 'dom', state: 'motion', reason: 'x' }] }));
  assert.deepEqual([status(whole), status(whole, 'dom', 'y'), status(whole, 'webgpu')], ['unmeasured', 'unmeasured', 'matches']);
  assert.equal(status(record(run({ structure: structure(() => null).filter(r => !onDom(r)) }))), 'unmeasured');
  // A run that compared pictures only says nothing of it, as before.
  for (const over of [{}, { structure: [] }, { structure: structure(() => null), partial: ['structure'] }]) {
    const kept = record(run(over));
    assert.equal('structure' in kept, false);
    assert.equal(status(kept), 'matches');
  }
  assert.doesNotMatch(renderTable(run()), /Each example/);
});

const stamp = (digest, head ='aaaaaaaaaaaa', dirty = false) => ({ source: { digest, head, production: { dirty }, fixture: { dirty }, workspace: { dirty } } });

test('a result is older unless it is known to be from the running build', () => {
  const at = (source, revision) => ({ source, revision });
  const clean = { head: 'aaaaaaaaaaaa', dirty: false };
  assert.equal(isOlder(at('one', clean), stamp('one', 'b')), true);
  assert.equal(isOlder(at('one', clean), stamp('one')), false);
  // A commit after the build: the build is what was measured.
  assert.equal(isOlder(at('one', { head: 'b', dirty: false, build: clean }), stamp('one')), false);
  assert.equal(isOlder(at('one', { ...clean, build: { head: 'b', dirty: false } }), stamp('one')), true);
  assert.equal(isOlder(at('one', clean), stamp('two')), true);
  assert.equal(isOlder(at(undefined, clean), stamp('two')), false);
  assert.equal(isOlder(at('one', clean), stamp(undefined)), false);
  assert.equal(isOlder(at(undefined, clean), stamp('two', 'b')), true);
  assert.equal(isOlder(at(undefined, clean), stamp('two', 'aaaaaaaaaaaa', true)), true);
  assert.equal(isOlder(at(undefined, { ...clean, dirty: true }), stamp('two')), true);
  assert.equal(isOlder(at(undefined, { ...clean, dirty: null }), stamp('two')), true);
  assert.equal(isOlder(at(undefined, {}), stamp('two', undefined)), true);
  assert.equal(isOlder(at('one', clean), null), true);
});

const committed = (over = {}) => older({ ...record(run(over)) });
const local = (over = {}) => ({ ...record(run(over)), id: over.id ?? 'local', at: over.at ?? '2026-01-02T10:00:00.000Z' });
const pick = ({ summary = {}, index = {}, platform = 'darwin', build = stamp('one') }) =>
  pickRun(resultsData({ summary: { runs: summary }, index: { runs: index }, stamp: build }, platform), 'a', 'x')?.key ?? null;

test('one run speaks for an example', () => {
  const soft = { adapter: { vendor: 'mesa' } };
  // The running build first, then the newest.
  assert.equal(pick({ summary: { new: committed({ date: '2026-03-01', source: 'old' }), mine: committed() } }), 'mine');
  assert.equal(pick({ summary: { a: committed(), b: committed({ date: '2026-03-01' }) } }), 'b');
  // Local before committed on the same day; the later of two local runs.
  assert.equal(pick({ summary: { c: committed() }, index: { full: local() } }), 'full');
  assert.equal(pick({ summary: { c: committed({ date: '2026-03-01' }) }, index: { full: local() } }), 'c');
  assert.equal(pick({ index: { full: local(), 'a/x': { ...local({ at: '2026-01-02T11:00:00.000Z' }), example: 'a/x' } } }), 'a/x');
  // This platform, then hardware, then the key.
  assert.equal(pick({ summary: { a: committed({ platform: 'linux' }), b: committed() } }), 'b');
  assert.equal(pick({ summary: { a: committed(soft), b: committed() } }), 'b');
  assert.equal(pick({ summary: { b: committed(), a: committed() } }), 'a');
  // Only runs that do not cover it: none.
  assert.equal(pick({ summary: { a: committed({ registered: { a: ['y'] } }) } }), null);
  assert.equal(pick({}), null);
});

test('files with the wrong shape are left out, one run at a time', () => {
  for (const bad of [null, 1, 'x', [], { runs: null }, { runs: { a: null } }, { runs: { a: { registered: {} } } }]) {
    const data = resultsData({ summary: bad, index: bad, lock: bad, stamp: bad });
    assert.equal(pickRun(data, 'a', 'x'), null);
  }
  const data = resultsData({ summary: { runs: { bad: { registered: { a: ['x'] } }, good: committed() } } });
  assert.equal(pickRun(data, 'a', 'x').key, 'good');
});

test('protected entries are counted per renderer', () => {
  const lock = { adapter: 'linux-software', protected: ['dom/a/x/light/rest', 'dom/a/x/dark/open-0', 'dom/a/xx/light/rest', 'webgpu/a/y/light/rest'] };
  const { n, m } = protectedOf(lock, record(run()), 'dom', 'a', 'x');
  assert.deepEqual([n, m], [2, 7]);
  assert.equal(protectedOf(lock, record(run()), 'webgpu', 'a', 'x').n, 0);
  assert.deepEqual([protectedOf(lock, null, 'dom', 'a', 'x').n, protectedOf(lock, null, 'dom', 'a', 'x').m], [2, null]);
  assert.equal(protectedOf(null, null, 'dom', 'a', 'x').n, 0);
});

test('the counts of a component leave out what was not measured', () => {
  const data = resultsData({ summary: { runs: { a: committed() } } });
  assert.deepEqual(countsOf(data, { examples: {} }, 'a', ['x', 'y', 'z']).dom, { matches: 2, standIns: 0, unmeasured: 1, total: 3 });
});

test('a stand-in is never a match, on the renderer that shows it', () => {
  const list = standInsData({ examples: { 'a/x': [{ part: 'Select', shown: 'Native Select', missing: 'a Select', renderers: ['dom'] }] } });
  const kept = record(run());
  assert.equal(status(kept), 'matches');
  assert.equal(statusWords(shownStatus(kept, list, 'dom', 'a', 'x')), 'stand-in');
  assert.equal(shownStatus(kept, list, 'webgpu', 'a', 'x').status, 'matches');
  assert.equal(shownStatus(kept, list, 'dom', 'a', 'y').status, 'matches');
  assert.equal(shownStatus(null, list, 'dom', 'a', 'x').status, 'stand-in');
  assert.equal(shownStatus(record(changed(() => measured(true))), list, 'dom', 'a', 'x').status, 'stand-in');
  const data = resultsData({ summary: { runs: { a: committed() } } });
  assert.deepEqual(countsOf(data, list, 'a', ['x', 'y', 'z']).dom, { matches: 1, standIns: 1, unmeasured: 1, total: 3 });
});

test('a damaged list of stand-ins is refused, so none can show as a match', () => {
  const entry = { part: 'Select', shown: 'Native Select', missing: 'a Select', renderers: ['dom'] };
  const bad = [null, [], {}, { examples: [] }, { examples: { x: [entry] } }, { examples: { 'a/x': [] } }, { examples: { 'a/x': entry } },
    ...['part', 'shown', 'missing'].map(field => ({ examples: { 'a/x': [{ ...entry, [field]: ' ' }] } })),
    { examples: { 'a/x': [{ ...entry, renderers: [] }] } }, { examples: { 'a/x': [{ ...entry, renderers: ['console'] }] } }];
  for (const file of bad) assert.throws(() => standInsData(file), /expected shape/, JSON.stringify(file));
  const stored = standInsData(JSON.parse(readFileSync(new URL('./viewer-stand-ins.json', import.meta.url), 'utf8')));
  assert.equal(standInsOf(stored, 'dom', 'message-scroller', 'animation')[0].part, 'Select');
  // The Select examples are the real Select, and so is their language picker.
  assert.deepEqual(standInsOf(stored, 'dom', 'select', 'demo'), []);
  assert.deepEqual(standInsOf(stored, 'dom', 'select', 'rtl'), []);
  assert.deepEqual(standInsOf(stored, 'dom', 'native-select', 'demo'), []);
});

test('the index keeps the full run and single examples apart', () => {
  const dir = mkdtempSync(join(tmpdir(), 'viewer-index-'));
  const folder = key => join(dir, 'examples', key);
  const single = (example, at) => {
    mkdirSync(folder(example), { recursive: true });
    const one = run({ id: example + at, at, partial: ['components', 'selection'], pictures: { [`${example}-light`]: [640, 280] } });
    const [component, id] = example.split('/');
    for (const r of [...one.rows, ...one.states]) if (r.example === 'x') Object.assign(r, { component, example: id });
    return writeLocal(dir, one, example);
  };
  try {
    writeFileSync(join(dir, 'index.json'), '{ damaged');
    assert.deepEqual(readIndex(dir), { runs: {} });
    assert.equal(writeLocal(dir, run({ at: '2026-01-01T00:00:00.000Z' })), null);
    assert.equal(single('a/x', '2026-01-02T00:00:00.000Z'), null);
    let { runs } = readIndex(dir);
    assert.deepEqual(Object.keys(runs).sort(), ['a/x', 'full']);
    assert.equal(runs.full.at, '2026-01-01T00:00:00.000Z');
    assert.deepEqual(runs['a/x'].registered, { a: ['x'] });
    assert.deepEqual(Object.keys(runs['a/x'].entries.dom), ['a/x/dark', 'a/x/light']);
    assert.equal(runs['a/x'].summary.components.a.registered, 1);
    assert.equal(runs['a/x'].example, 'a/x');

    // A newer full run removes the older single results that it covers.
    single('a/y', '2026-01-09T00:00:00.000Z');
    single('b/z', '2026-01-02T00:00:00.000Z');
    writeLocal(dir, run({ at: '2026-01-05T00:00:00.000Z', partial: ['components'] }));
    ({ runs } = readIndex(dir));
    assert.deepEqual(Object.keys(runs).sort(), ['a/y', 'b/z', 'full']);
    assert.deepEqual([existsSync(folder('a/x')), existsSync(folder('a/y')), existsSync(folder('b/z'))], [false, true, true]);

    for (const over of [{ partial: ['themes'] }, { partial: ['states'] }, { partial: ['selection'] }, { partial: ['time budget'] },
      { partial: ['replaced panes'] }, { width: 800 }]) {
      assert.ok(writeLocal(dir, run({ id: 'refused', ...over })), JSON.stringify(over));
      assert.equal(readIndex(dir).runs.full.id, 'run');
    }

    // A run that measured nothing, however new, takes nothing away.
    const nothing = run({ id: 'nothing', at: '2027-01-01T00:00:00.000Z' });
    for (const item of [...nothing.rows, ...nothing.states]) item.result = unmeasured('pane did not load in time');
    const before = readFileSync(join(dir, 'index.json'), 'utf8');
    assert.equal(writeLocal(dir, nothing), 'nothing was measured');
    assert.equal(readFileSync(join(dir, 'index.json'), 'utf8'), before);
    assert.ok(existsSync(folder('a/y')));

    // A listed run replaces the pictures of the one before it.
    for (const id of ['run', 'next']) mkdirSync(join(dir, 'images', id), { recursive: true });
    assert.equal(writeLocal(dir, run({ id: 'next', at: '2026-01-06T00:00:00.000Z' })), null);
    assert.deepEqual(['run', 'next'].map(id => existsSync(join(dir, 'images', id))), [false, true]);
    assert.ok(writeLocal(dir, run({ partial: ['components', 'selection', 'time budget'] }), 'a/y'));
    assert.equal(readIndex(dir).runs['a/y'].at, '2026-01-09T00:00:00.000Z');
    assert.ok(!existsSync(join(dir, 'index.json.tmp')));
    assert.doesNotThrow(() => JSON.parse(readFileSync(join(dir, 'index.json'))));
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('one example is run in the panes of a full run', () => {
  const options = exampleOptions('button/size', { outDir: '/out', jobs: 1 });
  assert.deepEqual(options.components, ['button']);
  assert.equal(options.outDir, join('/out', 'examples', 'button', 'size'));
  assert.equal(options.pictures, 'measured');
  assert.equal(options.only.size, 2 * 2 * 7);
  assert.throws(() => exampleOptions('button/nope', {}), /no registered example "button\/nope"; rows of that component: .*size/);
  assert.throws(() => exampleOptions('nope', {}), /<component>\/<id>/);
  assert.deepEqual(narrowRun(run(), 'a/y').rows.map(r => r.example), Array(4).fill('y'));
});

function image(width, height, ...boxes) {
  const data = Buffer.alloc(width * height * 3, 255);
  for (const [x, y, w, h, grey = 0] of boxes) {
    for (let row = y; row < y + h; row++) data.fill(grey, (row * width + x) * 3, (row * width + x + w) * 3);
  }
  return { width, height, channels: 3, data };
}
const marked = ({ data }) => {
  let n = 0;
  for (let i = 0; i < data.length; i += 3) n += data[i] !== data[i + 1];
  return n;
};

test('the difference image marks exactly the pixels that the number counts', () => {
  const reference = image(200, 100, [10, 40, 50, 20]);
  const pane = image(200, 100, [12, 40, 50, 20], [0, 0, 200, 10]);
  const rest = compareRest(reference, pane);
  const atRest = differenceImage('rest', reference, pane);
  assert.equal(marked(atRest), 80);
  assert.equal(marked(atRest), Math.round(rest.share * 200 * 100));

  // For a state, only what was not already wrong at rest.
  const hovered = image(200, 100, [10, 40, 50, 20], [100, 50, 30, 10]);
  const sides = [{ rest: reference, state: hovered }, { rest: pane, state: pane }];
  const hover = compareState('hover', ...sides);
  assert.equal(marked(differenceImage('hover', ...sides)), Math.round(hover.share * 200 * 100));
  assert.equal(marked(differenceImage('hover', ...sides)), 300);

  // For `open`, within the box of what changed, at its place in the whole pane.
  const closed = image(400, 300, [10, 10, 20, 20]);
  const opening = [{ rest: closed, state: image(400, 300, [10, 10, 20, 20], [100, 100, 100, 60, 0]) },
    { rest: closed, state: image(400, 300, [10, 10, 20, 20], [120, 100, 100, 60, 0]) }];
  const open = compareState('open', ...opening);
  const picture = differenceImage('open', ...opening);
  assert.deepEqual([picture.width, picture.height], [400, 300]);
  assert.equal(marked(picture), 2 * 20 * 60);
  assert.equal(marked(picture), Math.round(open.share * 120 * 60));
  const at = (x, y) => [...picture.data.subarray((y * 400 + x) * 3, (y * 400 + x) * 3 + 3)];
  assert.notEqual(at(100, 100)[0], at(100, 100)[1]);
  assert.equal(at(150, 120)[0], at(150, 120)[1]);
});
