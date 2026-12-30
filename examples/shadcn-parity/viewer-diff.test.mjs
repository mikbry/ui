// #1303: the comparison rules on synthetic images. No browser, no build.
import assert from 'node:assert/strict';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { openControl } from './compare-viewer.mjs';
import { decodePixels } from './matrix-metrics.mjs';
import {
  adapterKind, batchRows, compareRest, compareState, crop, encodePng, hasUnderline, isOneColour, layOver, loadRows, MAX_PANE_HEIGHT, openedOutside, record, recordRefusal,
  renderRecords, renderTable, runKey, sideBySide, summarise, THRESHOLDS,
} from './viewer-diff.mjs';

const here = resolve(fileURLToPath(import.meta.url), '..');

/** A white image with black rectangles `[x, y, w, h, grey?]`. */
function image(width, height, ...boxes) {
  const data = Buffer.alloc(width * height * 3, 255);
  for (const [x, y, w, h, grey = 0] of boxes) {
    for (let row = y; row < y + h; row++) data.fill(grey, (row * width + x) * 3, (row * width + x + w) * 3);
  }
  return { width, height, channels: 3, data };
}

test('rest: the row differs above 0.2 % of the full row, and the title space is not counted', () => {
  const reference = image(640, 280);
  assert.deepEqual(compareRest(reference, image(640, 280)), { status: 'measured', differs: false, share: 0 });
  assert.equal(compareRest(reference, image(640, 280, [0, 0, 640, THRESHOLDS.titlePx])).differs, false);
  // 640 x 280 x 0.002 = 358.4 pixels.
  assert.equal(compareRest(reference, image(640, 280, [0, 100, 358, 1])).differs, false);
  assert.equal(compareRest(reference, image(640, 280, [0, 100, 359, 1])).differs, true);
  // A luminance difference of 40 is not wrong, 41 is.
  assert.equal(compareRest(reference, image(640, 280, [0, 100, 640, 2, 215])).share, 0);
  assert.ok(compareRest(reference, image(640, 280, [0, 100, 640, 2, 214])).share > 0);
});

test('a missing hover underline is reported as a state, though it stays under the rest threshold', () => {
  for (const length of [100, 200]) {
    const rest = image(640, 280, [20, 40, length, 10, 0]);
    const hovered = image(640, 280, [20, 40, length, 10, 0], [20, 54, length, 1]);
    assert.equal(compareRest(hovered, rest).differs, false);
    const region = value => crop(value, 10, 30, length + 20, 34);
    const reference = { rest: region(rest), state: region(hovered) };
    const got = compareState('hover', reference, { rest: region(rest), state: region(rest) });
    assert.equal(got.differs, true);
    assert.ok(got.findings.includes('hover underline missing'), got.findings.join());
    assert.ok(got.findings.includes('no reaction'));
    assert.deepEqual(compareState('hover', reference, reference).findings, []);
  }
});

test('an underline is found in a wide trigger, and a filled hover background is not one', () => {
  const changed = (width, height, rows) => {
    const out = new Uint8Array(width * height);
    for (const [y, x, length] of rows) out.fill(1, y * width + x, y * width + x + length);
    return out;
  };
  assert.equal(hasUnderline(changed(420, 40, [[30, 10, 180]]), 420, 40), true);
  assert.equal(hasUnderline(changed(420, 40, Array.from({ length: 30 }, (_, y) => [y + 5, 10, 400])), 420, 40), false);
});

test('state findings: reaction, extent and a different drawing', () => {
  const rest = image(200, 60);
  const dot = image(200, 60, [10, 10, 10, 1]);
  const patch = image(200, 60, [10, 10, 100, 20]);
  const same = { rest, state: rest };
  assert.deepEqual(compareState('focus', same, same), { status: 'not-applicable' });
  assert.deepEqual(compareState('focus', { rest, state: patch }, same).findings, ['no reaction', 'drawn differently']);
  assert.deepEqual(compareState('focus', same, { rest, state: patch }).findings, ['extra reaction', 'drawn differently']);
  assert.ok(compareState('focus', { rest, state: patch }, { rest, state: dot }).findings.includes('reaction extent'));
  // Under 200 changed pixels in the reference, an opening is not one.
  assert.deepEqual(compareState('open', { rest, state: dot }, same), { status: 'not-applicable' });
  assert.deepEqual(compareState('open', same, { rest, state: patch }), { status: 'not-applicable' });
});

test('a missing backdrop blur is reported', () => {
  const stripes = Array.from({ length: 30 }, (_, i) => [i * 20 + 10, 20, 4, 40]);
  const popup = [220, 110, 200, 80, 180];
  const rest = image(640, 280, ...stripes);
  const blurred = image(640, 280, ...Array.from({ length: 30 }, (_, i) => [i * 20 + 8, 20, 8, 40, 200]), popup);
  // The blurred reference has soft edges; a pane that only dims keeps them.
  const soft = image(640, 280, popup);
  for (let i = 0; i < 30; i++) {
    for (let x = 0; x < 16; x++) {
      for (let y = 20; y < 60; y++) soft.data.fill(255 - Math.round(x < 8 ? x * 8 : (16 - x) * 8), (y * 640 + i * 20 + 4 + x) * 3, (y * 640 + i * 20 + 5 + x) * 3);
    }
  }
  const sharp = image(640, 280, ...stripes, popup);
  const box = { x: popup[0], y: popup[1], width: popup[2], height: popup[3] };
  assert.ok(compareState('open', { rest, state: soft }, { rest, state: sharp }, box).findings.includes('backdrop blur missing'));
  assert.ok(!compareState('open', { rest, state: soft }, { rest, state: soft }, box).findings.includes('backdrop blur missing'));
  assert.ok(!compareState('open', { rest, state: blurred }, { rest, state: blurred }, box).findings.includes('backdrop blur missing'));
});

test('missing data is never equal', () => {
  const some = image(10, 10);
  const other = image(10, 11);
  for (const got of [
    compareRest(null, some), compareRest(some, undefined), compareRest(some, other), compareRest(some, crop(some, 0, 5, 10, 10)),
    compareState('hover', { rest: some, state: some }, { rest: some }), compareState('open', null, { rest: some, state: some }),
    compareState('focus', { rest: some, state: some }, { rest: other, state: other }),
  ]) {
    assert.equal(got.status, 'not-measured');
    assert.ok(got.reason);
    assert.equal(got.differs, undefined);
  }
  assert.equal(isOneColour(some), true);
  assert.equal(isOneColour(image(10, 10, [1, 1, 1, 1])), false);
});

test('adapterKind', () => {
  assert.equal(adapterKind({ vendor: 'apple', architecture: 'metal-3' }), 'hardware');
  assert.equal(adapterKind({ vendor: 'google', architecture: 'swiftshader' }), 'software');
  assert.equal(adapterKind({ vendor: 'mesa', architecture: '' }), 'software');
  assert.equal(adapterKind({ vendor: 'x', description: 'llvmpipe (LLVM 17)' }), 'software');
  assert.equal(adapterKind({ vendor: 'nvidia', isFallbackAdapter: true }), 'software');
  assert.equal(adapterKind({ vendor: '' }), 'unknown');
  assert.equal(adapterKind(null), 'unknown');
  assert.equal(runKey({ adapter: null, platform: 'linux' }), null);
  assert.equal(runKey({ adapter: { vendor: 'mesa' }, platform: 'linux' }), 'linux-software');
});

const both = () => [measuredRow(false), measuredRow(false, { example: 'y' })];
const measuredRow = (differs, extra = {}) => ({ component: 'a', example: 'x', theme: 'light', renderer: 'dom', result: { status: 'measured', differs, share: differs ? 0.05 : 0 }, ...extra });
const run = (rows, over = {}) => ({
  revision: { head: 'abcdef0123456789', dirty: false, built: true, mergeBase: null }, browser: 'Chrome/1', adapter: { vendor: 'apple' },
  platform: 'darwin', date: '2026-01-01', width: 640, thresholds: THRESHOLDS, partial: [], themes: ['light'],
  registered: { a: ['x', 'y'] }, stateKinds: ['hover', 'focus', 'open'], unstable: [], rows, states: [], ...over,
});

test('the summary counts, and what was not measured is grouped by reason', () => {
  const got = summarise(run([measuredRow(true), measuredRow(false, { example: 'y' }),
    measuredRow(false, { renderer: 'webgpu', result: { status: 'not-measured', reason: 'WebGPU unavailable' } })], {
    states: [
      { component: 'a', example: 'x', theme: 'light', renderer: 'dom', state: 'hover', n: 0, result: { status: 'measured', differs: true, share: 0, findings: ['no reaction'] } },
      { component: 'a', example: 'x', theme: 'light', renderer: 'dom', state: 'focus', n: 0, result: { status: 'not-applicable' } },
    ],
  }));
  assert.deepEqual(got.components.a.dom.states, { measured: 1, differs: 1 });
  assert.deepEqual(got.components.a.dom.worst, { share: 0.05, id: 'x', theme: 'light' });
  assert.deepEqual(got.components.a.webgpu.measured, { light: 0 });
  assert.deepEqual(got.differing.dom, ['a/x/light', 'a/x/light/hover-0']);
  assert.deepEqual(got.notMeasured, { 'WebGPU rows: WebGPU unavailable': 1 });
});

test('a change is shown only against the same kind of adapter', () => {
  const before = record(run([measuredRow(false), measuredRow(false, { example: 'y' })]));
  const now = run([measuredRow(true), measuredRow(false, { example: 'y' })]);
  const line = table => table.split('\n').find(l => l.startsWith('| a |'));
  assert.match(line(renderTable(now, before)), /\| a \| 2\/2 \| 1 \(\+1\) \|/);
  for (const other of [null, { ...before, adapter: { vendor: 'mesa' } }, { ...before, platform: 'linux' }, { ...before, width: 800 }]) {
    const table = renderTable(now, other);
    assert.match(table, /no committed run on this kind of adapter/);
    assert.match(line(table), /\| a \| 2\/2 \| 1 \|/);
  }
});

const state = (over, differs = false) => ({ component: 'a', example: 'x', theme: 'light', renderer: 'dom', state: 'hover', n: 0,
  result: { status: 'measured', differs, share: 0, findings: [] }, ...over });
const missed = { result: { status: 'not-measured', reason: 'canvas not read in time' } };
const cells = (now, before) => renderTable(now, record(before)).split('\n').find(l => l.startsWith('| **Total**')).split('|').map(s => s.trim());

test('a change is counted over the results both runs have', () => {
  const both = [measuredRow(false), measuredRow(true, { example: 'y' })];
  // One result missing on either side neither hides the other changes nor counts as one.
  const lost = [measuredRow(true), measuredRow(true, { example: 'y', ...missed })];
  assert.equal(cells(run(lost), run(both))[3], '1 (+1)');
  assert.equal(cells(run(both), run(lost))[3], '1 (-1)');
  // So does an example that only one run has.
  assert.equal(cells(run(both), run([measuredRow(false)], { registered: { a: ['x'] } }))[3], '1 (+0)');
  assert.match(renderTable(run(lost), record(run(both))), /Left out: 1 not measured in this run, 0 not measured in that one/);
});

test('a state that no longer applies is an improvement, and an unreached one is not', () => {
  const extra = run(both(), { states: [state({}, true), state({ state: 'focus' }, true)] });
  const fixed = run(both(), { states: [state({ result: { status: 'not-applicable' } }), state({ state: 'focus' }, true)] });
  assert.equal(cells(fixed, extra)[4], '1/1 (-1)');
  assert.match(renderTable(fixed), /neither side reacts .*: DOM 1, WebGPU 0 states/);
  const unreached = run(both(), { states: [state({ example: '*', state: 'hover+focus', ...missed })] });
  assert.equal(cells(unreached, extra)[4], '0/0 (+0)');
  assert.equal(cells(run(both(), { states: [], stateKinds: ['open'] }), extra)[4], '0/0 (+0)');
  // The control is gone from the reference: nothing was sampled, and nothing says so.
  assert.equal(cells(run(both(), { states: [] }), extra)[4], '0/0 (+0)');
  assert.equal(cells(extra, run(both(), { states: [] }))[4], '2/2 (+0)');
});

test('a dark hover of seven levels is a reaction', () => {
  const rest = image(100, 40, [10, 10, 80, 20, 21]), hovered = image(100, 40, [10, 10, 80, 20, 28]);
  assert.deepEqual(compareState('hover', { rest, state: hovered }, { rest, state: rest }).findings, ['no reaction']);
});

test('a control that only looks hovered has not opened', () => {
  const rest = image(200, 100), control = { x: 20, y: 20, width: 60, height: 30 };
  assert.equal(openedOutside(rest, image(200, 100, [20, 20, 60, 30]), control), false);
  assert.equal(openedOutside(rest, image(200, 100, [20, 55, 100, 40]), control), true);
});

test('a control is released without waiting for the answer to its press', async () => {
  for (const [component, button] of [['accordion', 'left'], ['context-menu', 'right']]) {
    const log = [];
    const page = {
      async send(method, { type, button: used }) {
        log.push(used ? `${type} ${used}` : type);
        // A busy run gets the answer late.
        await new Promise(done => setTimeout(done, 20));
        log.push(`${type} answered`);
      },
    };
    await openControl({ page }, component, { x: 20, y: 20, width: 60, height: 30, slot: 'select-trigger' });
    assert.deepEqual(log.slice(0, 4), ['mouseMoved', 'mouseMoved answered', `mousePressed ${button}`, `mouseReleased ${button}`]);
  }
});

test('a run on a temporary merge commit names the two commits it was made of', () => {
  const revision = { head: 'c'.repeat(40), dirty: false, mergeBase: null, merged: ['a'.repeat(40), 'b'.repeat(40)] };
  const line = renderTable(run([], { revision })).split('\n').find(l => l.startsWith('- Revision:'));
  assert.equal(line, `- Revision: ${'c'.repeat(40)}; a test merge of ${'a'.repeat(40)} into ${'b'.repeat(40)}`);
});

test('only a whole run from a clean tree on a known adapter is recorded', () => {
  assert.equal(recordRefusal(run([])), null);
  assert.match(recordRefusal(run([], { partial: ['time budget'] })), /partial/);
  assert.match(recordRefusal(run([], { adapter: null })), /adapter/);
  assert.match(recordRefusal(run([], { revision: { head: 'a', dirty: true } })), /uncommitted/);
  assert.match(recordRefusal(run([], { revision: { head: null, dirty: null } })), /uncommitted/);
  assert.match(recordRefusal(run([], { revision: { head: 'a', dirty: false, built: false } })), /not built from this revision/);
  assert.match(recordRefusal(run([], { width: 800 })), /width/);
});

test('the committed table is what the committed runs render', t => {
  const [json, markdown] = ['viewer-comparison.json', 'VIEWER-COMPARISON.md'].map(name => join(here, name));
  if (!existsSync(json) && !existsSync(markdown)) return t.skip('no committed run yet');
  assert.equal(readFileSync(markdown, 'utf8'), renderRecords(JSON.parse(readFileSync(json, 'utf8'))));
});

test('an added row is compared without a change to the command', () => {
  const dir = mkdtempSync(join(tmpdir(), 'viewer-rows-'));
  try {
    cpSync(join(here, 'viewer-alert-rows.json'), join(dir, 'viewer-alert-rows.json'));
    const rows = JSON.parse(readFileSync(join(dir, 'viewer-alert-rows.json'), 'utf8'));
    writeFileSync(join(dir, 'viewer-alert-rows.json'), JSON.stringify([...rows, { id: 'added', label: 'Added', height: 90 }]));
    const got = loadRows(dir, ['alert']);
    assert.equal(got.length, rows.length + 1);
    assert.deepEqual(got.at(-1), { component: 'alert', id: 'added', height: 90 });
    assert.ok(loadRows(here).length > 300);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('rows are batched to fit the texture of every WebGPU adapter', () => {
  const total = rows => rows.reduce((sum, row) => sum + row.height, 0);
  const rows = loadRows(here, ['code-block']);
  assert.ok(total(rows) > MAX_PANE_HEIGHT);
  const batches = batchRows(rows);
  assert.ok(batches.length > 1);
  assert.ok(batches.every(batch => batch.length && total(batch) <= MAX_PANE_HEIGHT));
  assert.deepEqual(batches.flat(), rows);
  const of = (...heights) => batchRows(heights.map(height => ({ height })), 100).map(batch => batch.map(row => row.height));
  assert.deepEqual(of(60, 40, 1), [[60, 40], [1]]);
  assert.deepEqual(of(10, 150, 20, 30), [[10], [150], [20, 30]]);
});

test('a batch that was not measured does not change the count of the other one', () => {
  const states = [state({}, true), state({ example: 'y' }, true)];
  const lost = [state({}, true), state({ example: '*', examples: ['y'], state: 'hover+focus', ...missed })];
  assert.equal(cells(run(both(), { states: lost }), run(both(), { states }))[4], '1/1 (+0)');
  assert.equal(cells(run(both(), { states }), run(both(), { states: lost }))[4], '2/2 (+0)');
});

test('report images are real PNGs, and a missing pane is grey', () => {
  const sheet = sideBySide([image(4, 3), null, image(4, 3, [0, 0, 1, 1])]);
  const decoded = decodePixels(encodePng(sheet));
  assert.deepEqual([decoded.width, decoded.height], [24, 3]);
  assert.deepEqual(decoded.at(10, 0), [128, 128, 128]);
  assert.deepEqual(decoded.at(20, 0), [0, 0, 0]);
});

test('what is over a canvas is laid on it by its alpha', () => {
  const under = { width: 3, height: 1, channels: 4, data: Buffer.from([10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255]) };
  const over = { width: 3, height: 1, channels: 4, data: Buffer.from([200, 100, 0, 0, 200, 100, 0, 128, 200, 100, 0, 255]) };
  assert.deepEqual([...layOver(under, over).data], [10, 20, 30, 255, 105, 60, 15, 255, 200, 100, 0, 255]);
  // Nothing there: the canvas as it was read.
  assert.ok(layOver(under, { ...over, data: Buffer.alloc(12) }).data.equals(under.data));
  // A screenshot without alpha is opaque.
  assert.deepEqual([...layOver(under, { width: 3, height: 1, channels: 3, data: Buffer.alloc(9, 7) }).data.subarray(0, 4)], [7, 7, 7, 255]);
  assert.throws(() => layOver(under, { ...over, width: 2 }), /differ in size/);
});
