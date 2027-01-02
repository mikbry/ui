// The comparison split into parts and joined again, against the unsplit run.
// No browser and no build: the runs are made up, or rebuilt from the records
// that are committed.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, mock, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { COMPARE_PARTS, joinRuns, order, partComponents, shareJoiner, sharesOf, WEIGHTS } from './compare-parts.mjs';
import { callDeadline, joinFolders, openBrowser, outOfTime, readIndex } from './compare-viewer.mjs';
import { record, recordRefusal, renderTable, THRESHOLDS, WIDTH } from './viewer-diff.mjs';
import { slotsOf } from './viewer-results.mjs';
import { documented } from './viewer.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const folder = mkdtempSync(join(tmpdir(), 'compare-parts-'));
after(() => rmSync(folder, { recursive: true, force: true }));

const HEAD = {
  schema: 'mikui-viewer-comparison/1', revision: { head: 'a'.repeat(40), dirty: false, built: true }, source: 'b'.repeat(64),
  browser: 'Chrome/1', adapter: { vendor: 'google', architecture: 'swiftshader' }, platform: 'linux', width: WIDTH,
  thresholds: THRESHOLDS, themes: ['light', 'dark'], stateKinds: ['hover', 'focus', 'open'],
};

function synthetic(components) {
  const rows = [], states = [];
  for (const [i, component] of components.entries()) {
    for (const theme of HEAD.themes) {
      for (const renderer of ['dom', 'webgpu']) {
        const at = { component, example: 'demo', theme, renderer };
        // Equal shares: which one is "worst" depends on the order.
        rows.push({ ...at, result: { status: 'measured', differs: i % 2 === 0, share: 0.01 } });
        states.push({ ...at, state: 'hover', n: 0, result: i % 3 === 0
          ? { status: 'not-measured', reason: 'DOM: time budget used up' }
          : { status: 'measured', differs: true, share: 0.02, findings: ['drawn differently'] } });
      }
    }
  }
  return {
    ...HEAD, id: 'whole', at: '2026-01-01T00:00:00.000Z', date: '2026-01-01', partial: ['time budget'],
    pictures: Object.fromEntries(components.map(c => [`${c}/demo-light`, [10, 10]])), differences: {},
    registered: Object.fromEntries(components.map(c => [c, ['demo']])),
    rows: rows.sort(order), states: states.sort(order), unstable: [`${components[0]} dom`], brokenImages: [],
  };
}

/** What a part that compared only `components` would have written. */
function partOf(run, components, index, of) {
  const own = list => list.filter(item => components.includes(item.component));
  const keys = object => Object.fromEntries(Object.entries(object).filter(([name]) => components.includes(name.split('/')[0])));
  const rows = own(run.rows), states = own(run.states);
  const budget = [...rows, ...states].some(item => item.result.reason?.endsWith('time budget used up'));
  return {
    ...run, id: `part-${index}`, part: { index, of }, partial: ['components', ...(budget ? ['time budget'] : [])],
    registered: keys(run.registered), pictures: keys(run.pictures), differences: keys(run.differences), rows, states,
    unstable: run.unstable.filter(name => components.includes(name.split(' ')[0])),
  };
}

const split = (run, count) => Array.from({ length: count }, (_, i) =>
  partOf(run, partComponents(Object.keys(run.registered), i + 1, count), i + 1, count));

function assertSame(joined, whole) {
  assert.deepEqual(joined.rows, whole.rows);
  assert.deepEqual(joined.states, whole.states);
  assert.deepEqual(Object.entries(joined.registered), Object.entries(whole.registered));
  assert.deepEqual(joined.partial, whole.partial);
  assert.deepEqual(joined.pictures, whole.pictures);
  assert.deepEqual(record(joined), record(whole));
  assert.equal(renderTable(joined, record(whole)), renderTable(whole, record(whole)));
}

test('the parts take every component once', () => {
  for (let count = 1; count <= 12; count++) {
    const parts = Array.from({ length: count }, (_, i) => partComponents(documented, i + 1, count));
    assert.deepEqual(parts.flat().sort(), [...documented].sort());
  }
  assert.deepEqual(Object.keys(WEIGHTS).filter(name => !documented.includes(name)), []);
});

test('the shares of a component take every example once, in order', () => {
  for (let count = 1; count <= 30; count++) {
    const rows = Array.from({ length: count }, (_, i) => ({ id: `row-${i}` }));
    const shares = sharesOf(rows);
    assert.deepEqual(shares.flat(), rows.map(row => row.id));
    assert.ok(shares.every(share => share.length && share.length <= 6), `${count} rows: ${shares.map(share => share.length)}`);
  }
});

test('a whole pane that fails in several shares is said once', () => {
  const rows = ['a', 'b', 'c'].map(id => ({ id }));
  const failed = examples => ({ component: 'x', example: '*', theme: 'light', examples, renderer: 'dom', state: 'open' });
  for (const split of [false, true]) {
    const joined = shareJoiner();
    const share = examples => joined([failed(examples)], { rows, split, examples });
    const [first] = share(['c']);
    assert.deepEqual(share(['a', 'b']), []);
    assert.deepEqual(first.examples, split ? ['a', 'b', 'c'] : undefined);
    assert.equal('examples' in first, split);
  }
});

test('the workflow has as many parts', () => {
  const workflow = readFileSync(join(here, '../../.github/workflows/ci.yml'), 'utf8');
  const job = /^  shadcn-parity-compare:\n((?:(?:    .*| *)\n)+)/m.exec(workflow)[1];
  assert.match(job, new RegExp(`^        part: \\[${Array.from({ length: COMPARE_PARTS }, (_, i) => i + 1).join(', ')}\\]$`, 'm'));
  assert.ok(job.includes(`--part \${{ matrix.part }}/${COMPARE_PARTS} `));
});

test('joined parts are the unsplit run, in any order', () => {
  const components = documented.slice(0, 9);
  const whole = synthetic(components);
  const parts = split(whole, 4);
  for (const shuffled of [parts, [...parts].reverse(), [parts[2], parts[0], parts[3], parts[1]]]) {
    assertSame(joinRuns(shuffled, { components }), { ...whole, partial: whole.partial });
  }
  assert.match(renderTable(joinRuns(parts, { components })), /DOM states: DOM: time budget used up: \d+/);
});

test('the committed records survive a split and a join', () => {
  const { runs } = JSON.parse(readFileSync(join(here, 'viewer-comparison.json'), 'utf8'));
  assert.ok(Object.keys(runs).length);
  for (const stored of Object.values(runs)) {
    const rows = [], states = [];
    for (const [component, examples] of Object.entries(stored.registered)) {
      for (const example of examples) {
        for (const theme of stored.summary.themes) {
          for (const renderer of ['dom', 'webgpu']) {
            for (const [slot, result] of Object.entries(slotsOf(stored, renderer, component, example, theme))) {
              const [state, n = 0] = slot.split('-');
              const at = { component, example, theme, renderer };
              if (state === 'rest') rows.push({ ...at, result });
              else states.push({ ...at, state, n: Number(n), result });
            }
          }
        }
      }
    }
    assert.ok(rows.length > 500 && states.length > 500, `${rows.length} rows, ${states.length} states`);
    const whole = {
      ...synthetic([]), ...stored, themes: stored.summary.themes, pictures: {}, differences: {}, partial: [],
      rows: rows.sort(order), states: states.sort(order), unstable: stored.unstable,
    };
    const components = Object.keys(stored.registered);
    const parts = split(whole, 4).reverse();
    const joined = joinRuns(parts, { components });
    assertSame(joined, { ...whole, unstable: joined.unstable });
    assert.deepEqual(joined.unstable, [...whole.unstable].sort());
  }
});

test('a join refuses parts that are not one run', () => {
  const components = documented.slice(0, 6);
  const parts = split(synthetic(components), 3);
  const refuses = (list, message) => assert.throws(() => joinRuns(list, { components }), message);
  const changed = change => [parts[0], { ...parts[1], ...change }, parts[2]];
  refuses(parts.slice(1), /every part must be there once/);
  refuses([...parts, parts[0]], /every part must be there once/);
  refuses(parts.slice(1).map(({ part, ...rest }) => rest), /no part has/);
  refuses(changed({ registered: parts[0].registered }), /is in two parts/);
  refuses(changed({ revision: { ...HEAD.revision, head: 'c'.repeat(40) } }), /differ in revision/);
  refuses(changed({ source: 'c' }), /differ in source/);
  refuses(changed({ platform: 'darwin' }), /differ in platform/);
  refuses(changed({ width: 320 }), /differ in width/);
  refuses(changed({ thresholds: { ...THRESHOLDS, wrong: 1 } }), /differ in thresholds/);
  refuses([], /no parts/);
});

test('parts of two machine images join, and the run says so', () => {
  const components = documented.slice(0, 6);
  const parts = split(synthetic(components), 3);
  const joined = change => joinRuns([parts[0], { ...parts[1], ...change }, parts[2]], { components, documented: components });
  assert.deepEqual(joined({}).partial, ['time budget']);
  const browsers = joined({ browser: 'Chrome/2' });
  assert.equal(browsers.browser, 'Chrome/1 and Chrome/2');
  assert.deepEqual(browsers.partial, ['time budget', 'different browsers']);
  assert.deepEqual(joined({ adapter: null }).partial, ['time budget', 'different graphics adapters']);
  assert.deepEqual(joined({ adapter: null }).adapter, HEAD.adapter);
  assert.match(recordRefusal({ ...browsers, revision: HEAD.revision }), /different browsers/);
});

/** Writes each part to a folder, with one picture per component. */
function write(name, parts) {
  return parts.map(part => {
    const out = join(folder, name, `part-${part.part.index}`);
    for (const picture of Object.keys(part.pictures)) {
      const file = join(out, 'images', part.id, `${picture}.png`);
      mkdirSync(join(file, '..'), { recursive: true });
      writeFileSync(file, picture);
    }
    mkdirSync(out, { recursive: true });
    writeFileSync(join(out, 'result.json'), JSON.stringify(part));
    return out;
  });
}

test('the pictures keep their names under the id of the joined run', () => {
  const components = documented.slice(0, 5);
  const folders = write('pictures', split(synthetic(components), 2));
  const out = join(folder, 'pictures/joined');
  const run = joinFolders(folders, out, { components });
  for (const component of components) {
    assert.equal(readFileSync(join(out, 'images', run.id, component, 'demo-light.png'), 'utf8'), `${component}/demo-light`);
  }
  assert.throws(() => joinFolders(folders, folders[0], { components }), /cannot be the folder of a part/);
  rmSync(join(folders[1], 'result.json'));
  assert.throws(() => joinFolders(folders, out, { components }), /produced no result/);
});

test('`--join` writes what the viewer and the job read, and fails without a part', () => {
  const whole = { ...synthetic(documented), partial: [] };
  for (const item of whole.states) item.result = { status: 'measured', differs: false, share: 0 };
  const folders = write('command', split(whole, COMPARE_PARTS));
  const out = join(folder, 'command/joined');
  const command = list => spawnSync(process.execPath, [join(here, 'compare-viewer.mjs'), '--join', ...list, '--out', out], { encoding: 'utf8' });
  const done = command(folders);
  assert.equal(done.status, 0, done.stderr);
  for (const name of ['result.json', 'table.md']) assert.ok(existsSync(join(out, name)), name);
  assert.equal(readIndex(out).runs.full.id, JSON.parse(readFileSync(join(out, 'result.json'), 'utf8')).id);
  const short = command(folders.slice(1));
  assert.equal(short.status, 1);
  assert.match(short.stderr, /every part must be there once/);
});

test('joined parts of one renderer show no change against the record', () => {
  // Both tables of a run of the machine whose record is committed.
  const tables = (name, parts) => {
    const out = join(folder, name, 'joined');
    const done = spawnSync(process.execPath, [join(here, 'compare-viewer.mjs'), '--join', ...write(name, parts), '--out', out], { encoding: 'utf8' });
    assert.equal(done.status, 0, done.stderr);
    return [readFileSync(join(out, 'table.md'), 'utf8'), renderTable(JSON.parse(readFileSync(join(out, 'result.json'), 'utf8')))];
  };
  const parts = split(synthetic(documented), COMPARE_PARTS);
  const [both, bothPlain] = tables('both', parts);
  assert.notEqual(both, bothPlain, 'a run of both renderers is held against the record');
  const dom = list => list.filter(item => item.renderer === 'dom');
  const [one, onePlain] = tables('one', parts.map(part => (
    { ...part, partial: [...part.partial, 'selection'], rows: dom(part.rows), states: dom(part.states) })));
  assert.equal(one, onePlain);
});

test('a time budget that ended in any of the reads makes the run partial', () => {
  const none = { rows: [], states: [], structure: [] };
  const spent = { result: { status: 'not-measured', reason: 'DOM: time budget used up' } };
  assert.equal(outOfTime({ ...none, rows: [spent] }), true);
  // Also where only the reading with scrollbars was cut short.
  assert.equal(outOfTime({ ...none, structure: [{ state: 'scrollbars', reason: 'reference: time budget used up' }] }), true);
  assert.equal(outOfTime({ ...none, structure: [{ state: 'rest', findings: [] }] }), false);
});

test('a page is not read any more once the time budget ended, in the middle of a control too', async () => {
  let spent = false;
  const sent = [];
  const cdp = { on() {}, send: async method => { sent.push(method); return { product: 'Chrome/1' }; } };
  const withPage = (_url, body) => body(cdp);
  const evaluate = async (page, expression) => { await page.send('Runtime.evaluate', { expression }); return expression; };
  const { page, close } = await openBrowser({ withPage, evaluate }, 1000, { expired: () => spent });
  assert.equal(await page.evaluate('before'), 'before');
  spent = true;
  sent.length = 0;
  // The reason by which `outOfTime` knows it.
  await assert.rejects(page.evaluate('after'), { message: 'time budget used up' });
  assert.deepEqual(sent, []);
  await page.send('Emulation.setEmulatedMedia');
  assert.deepEqual(sent, ['Emulation.setEmulatedMedia']);
  await close();
});

test('every browser of a run is told when its time budget ended', () => {
  const source = readFileSync(join(here, 'compare-viewer.mjs'), 'utf8');
  assert.match(source, /session = await openBrowser\(.*expired: context\.expired/);
});

test('the clock of a canvas stands before the first picture of a panel is taken', () => {
  const source = readFileSync(new URL('./compare-viewer.mjs', import.meta.url), 'utf8');
  const own = source.slice(source.indexOf('async function panelFramesOf('), source.indexOf('function panelRead('));
  const held = own.indexOf('window.__clock.hold()'), first = own.indexOf('pane.capture(');
  assert.ok(held > 0 && held < first, 'a canvas that never rests is ever further behind');
});

test('only the canvas panes that are slow to paint have a longer deadline', () => {
  for (const component of ['carousel', 'message-scroller', 'skeleton', 'spinner']) {
    assert.equal(callDeadline(component, 'webgpu', 60000), 180000, component);
    assert.equal(callDeadline(component, 'dom', 60000), 60000, component);
    assert.equal(callDeadline(component, 'reference', 60000), 60000, component);
  }
  assert.equal(callDeadline('button', 'webgpu', 60000), 60000);
  assert.equal(callDeadline(undefined, undefined, 60000), 60000);
  // A deadline that is longer already stays.
  assert.equal(callDeadline('carousel', 'webgpu', 300000), 300000);
});

test('a call gets the deadline of what is read when it is made, and no other', async () => {
  const cdp = { on() {}, send: method => (method === 'Runtime.evaluate' ? new Promise(() => {}) : Promise.resolve({ product: 'Chrome/1' })) };
  const withPage = (_url, body) => body(cdp);
  const carousel = { component: 'carousel', theme: 'light', pane: 'webgpu' };
  mock.timers.enable({ apis: ['setTimeout'] });
  try {
    // What is read, in order, in one browser, and how long a call that hangs then lasts.
    for (const [readings, ms] of [
      [[carousel], 180000],
      [[{ ...carousel, pane: 'dom' }], 60000],
      [[{ ...carousel, component: 'button' }], 60000],
      [[carousel, null], 60000],
      [[carousel, { ...carousel, component: 'button' }], 60000],
    ]) {
      const calls = [];
      const { page, close } = await openBrowser({ withPage }, 60000, { onCall: reading => calls.push(reading) });
      for (const reading of readings) {
        page.reading = reading;
        await page.send('Page.enable');
      }
      let failed = null;
      const call = page.send('Runtime.evaluate').catch(error => { failed = error; });
      mock.timers.tick(ms - 1);
      await new Promise(setImmediate);
      assert.equal(failed, null, `${ms}`);
      mock.timers.tick(1);
      await call;
      assert.equal(failed?.message, 'browser stopped responding');
      // A call that ran out of time is counted too.
      assert.equal(calls.length, readings.filter(Boolean).length + (readings.at(-1) ? 1 : 0));
      await close();
    }
  } finally { mock.timers.reset(); }
});

test('each load of a pane says what is read, before it calls the browser', () => {
  const source = readFileSync(join(here, 'compare-viewer.mjs'), 'utf8');
  const bodyOf = name => source.slice(source.indexOf(`async function ${name}(`)).split('\n}\n')[0];
  const load = bodyOf('loadPane');
  const set = load.indexOf('page.reading = { component, theme, pane };');
  assert.ok(set >= 0 && set < load.indexOf('page.send('), 'loadPane');
  // The viewer has all panes in one page: both loops over them say which one.
  for (const name of ['loadViewer', 'viewerKeyboardJob']) {
    assert.match(bodyOf(name), /for \(const \[pane.*\n(.*\n){0,3}? +page\.reading = \{ component, theme, pane \};/, name);
  }
});

test('a browser that serves the next job reads nothing of the last', () => {
  const source = readFileSync(join(here, 'compare-viewer.mjs'), 'utf8');
  assert.match(source, /session\.page\.reading = null;\n +return session\.page;/);
});
