import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { compareWalks, outOfView } from './viewer-keyboard.mjs';
import { describeFinding } from './viewer-structure.mjs';

const saved = pane => JSON.parse(readFileSync(new URL(`./structure-fixtures/button-demo-light-keyboard-${pane}.json`, import.meta.url), 'utf8'));
const words = results => [...results].flatMap(([id, r]) => r.findings.map(f => `${id}: ${describeFinding(f)}`));

test('the saved walk of WebGPU is named, with the example, the control, the side and the distance', () => {
  const found = words(compareWalks(saved('reference'), saved('webgpu')));
  assert.equal(found[0], 'outline: focused control "Outline" is 58 px below the window; the reference scrolls it into view');
  assert.ok(found.includes('button-group: focused control "Go Back" is 958 px below the window, the first of 5 such controls; the reference scrolls them into view'), found.join('\n'));
  assert.deepEqual(found.map(line => line.split(':')[0]),
    ['outline', 'secondary', 'ghost', 'destructive', 'link', 'icon', 'with-icon', 'rounded', 'button-group']);
});

test('one finding about several controls names each of them', () => {
  const [finding] = compareWalks(saved('reference'), saved('webgpu')).get('button-group').findings;
  assert.equal(finding.members.length, 5);
  assert.equal(finding.members[0], finding.part);
  assert.ok(finding.members.every(name => /^focused control ".+"$/.test(name)));
  const [alone] = compareWalks(saved('reference'), saved('webgpu')).get('outline').findings;
  assert.equal(alone.members, undefined);
});

test('the reference against itself has no finding', () => {
  const results = compareWalks(saved('reference'), saved('reference'));
  assert.deepEqual(words(results), []);
  assert.deepEqual([...results.values()].flatMap(r => r.notCompared), []);
});

const window = { width: 640, height: 500 };
const at = (y, height = 32) => ({ x: 10, y, width: 80, height });
const step = (box, shown = box) => ({ box, shown });

test('1 px out of the window passes, 3 px does not', () => {
  assert.equal(outOfView(step(at(469)), window), null);
  assert.equal(outOfView(step(at(-1)), window), null);
  assert.equal(outOfView(step(at(471)), window).words, 'is 3 px below the window');
  assert.equal(outOfView(step(at(-3)), window).words, 'is 3 px above the window');
  assert.equal(outOfView(step({ ...at(10), x: 563 }), window).words, 'is 3 px right of the window');
});

test('a control higher than the window passes when it fills the window', () => {
  assert.equal(outOfView(step(at(-100, 700)), window), null);
  assert.equal(outOfView(step(at(0, 700)), window), null);
  assert.equal(outOfView(step(at(100, 700)), window).words, 'is 300 px below the window');
});

test('a control that a scroll area cuts is hidden in it', () => {
  assert.equal(outOfView(step(at(100), at(100, 12)), window).words, 'is 20 px below the edge of what scrolls around it');
  assert.equal(outOfView(step(at(100), at(120, 12)), window).words, 'is 20 px above the edge of what scrolls around it');
});

test('a control that is never reached is named only when the walk ended by itself', () => {
  const reference = saved('reference'), pane = saved('reference');
  const outline = pane.controls.findIndex(c => c.label === 'Outline');
  pane.steps = pane.steps.filter(s => s.control !== outline);
  assert.deepEqual(words(compareWalks(reference, pane)), ['outline: focused control "Outline" is not reached with the Tab key; the reference reaches it']);
  const cut = compareWalks(reference, { ...pane, ended: 'cap' });
  assert.deepEqual(words(cut), []);
  assert.deepEqual(cut.get('outline').notCompared, [{ reason: 'the walk of the pane did not end by itself', count: 1 }]);
});

test('where the reference does not show the control, nothing is compared', () => {
  const reference = saved('reference');
  for (const s of reference.steps) s.shown = { ...s.shown, height: 0 };
  const results = compareWalks(reference, saved('webgpu'));
  assert.deepEqual(words(results), []);
  assert.equal(results.get('outline').notCompared[0].reason, 'the reference itself does not show the focused control');
});

test('what is no control is not taken for the control with the same number', () => {
  const reference = saved('reference');
  const outline = reference.controls.findIndex(c => c.label === 'Outline');
  reference.steps.unshift({ ...reference.steps[0], control: -1, other: outline, row: 'outline' });
  assert.ok(words(compareWalks(reference, saved('webgpu'))).some(line => line.startsWith('outline: focused control "Outline"')));
});

/** A page with one example and one control, and the walk of a canvas over the same example. */
const pair = (control, controls, steps) => {
  const window = { width: 640, height: 500 }, rows = [{ id: 'one', x: 0, y: 0, width: 640, height: 900 }];
  const box = ({ x, y, width, height }) => ({ x, y, width, height });
  const reference = { window, rows, ended: 'left', controls: [{ row: 'one', label: '', slot: '', ...control }], steps: [{ control: 0, row: 'one', name: 'x', box: at(100), shown: at(100) }] };
  const pane = { canvas: true, window, rows, ended: 'left', controls, steps: steps.map(s => (s.control < 0 ? s : { box: box(controls[s.control]), shown: box(controls[s.control]), ...s })) };
  return compareWalks(reference, pane).get('one');
};

test('a box that a canvas states twice has one stop, on either of the two', () => {
  const box = { x: 100, y: 700, width: 256, height: 32 };
  const got = pair({ acts: 'combobox', label: 'Country', ...box }, [{ kind: 'combobox', label: 'Country', ...box }, { kind: 'input', label: 'Search', ...box }], [{ control: 1 }]);
  assert.deepEqual(got.findings.map(describeFinding), ['focused control "Country" is 232 px below the window; the reference scrolls it into view']);
});

test('a radio is compared with the group that a canvas focuses', () => {
  const got = pair({ acts: 'radio', x: 100, y: 700, width: 16, height: 16 }, [{ kind: 'radio_group', label: '', x: 100, y: 696, width: 160, height: 72 }], [{ control: 0 }]);
  assert.deepEqual(got.findings.map(describeFinding), ['focused control "x" is 268 px below the window; the reference scrolls it into view']);
});

test('a control is not called unreached where the canvas focuses something that it does not state', () => {
  const box = { x: 100, y: 100, width: 192, height: 32 }, controls = [{ kind: 'input', label: 'Code', ...box }];
  const got = pair({ acts: 'textbox', label: 'Code', ...box }, controls, [{ control: -1, at: { x: 110, y: 120 } }]);
  assert.deepEqual([got.findings, got.notCompared.length], [[], 1]);
  assert.match(describeFinding(pair({ acts: 'textbox', label: 'Code', ...box }, controls, []).findings[0]), /is not reached with the Tab key/);
});
