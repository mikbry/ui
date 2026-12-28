// The rules of the structure and text comparison, without a browser. The
// fixtures are reads of examples as `compare-viewer.mjs --reads` writes them,
// from a build that had the faults.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { joinRuns } from './compare-parts.mjs';
import { compareStructure, describeFinding, exampleRead, structureSection } from './viewer-structure.mjs';

const folder = new URL('structure-fixtures/', import.meta.url);
const fixture = name => JSON.parse(readFileSync(new URL(`${name}.json`, folder), 'utf8'));

/** The findings of a fixture, which must be of this example and state. */
function faults(example, state, pane) {
  const [component, id] = example.split('/');
  const [reference, own] = ['reference', pane].map(name => fixture(`${component}-${id}-light-${state}-${name}`));
  for (const read of [reference, own]) assert.deepEqual([read.component, read.example, read.state], [component, id, state]);
  return compareStructure(reference, own).findings;
}
const has = (findings, part, property, expected, actual, level = 'wrong') => assert.ok(
  findings.some(f => f.part.startsWith(part) && f.property === property && f.expected === expected && f.actual === actual && f.level === level),
  `no ${level} ${part} ${property} ${expected} -> ${actual} in\n${findings.map(describeFinding).join('\n')}`,
);

test('a chosen value that is not red as the reference has it', () => {
  for (const pane of ['dom', 'webgpu']) has(faults('select/invalid', 'chosen', pane), 'text "Apple"', 'colour', 'rgb(231 0 11)', 'rgb(10 10 10)');
});

test('text and placeholder of an input that are smaller', () => {
  has(faults('input/demo', 'rest', 'dom'), 'placeholder "sk-..."', 'font size', 16, 14);
});

test('an input that is narrower and stands elsewhere', () => {
  const findings = faults('input/rtl', 'rest', 'dom');
  has(findings, 'input "sk-..."', 'x', 160, 203.9);
  has(findings, 'input "sk-..."', 'width', 320, 232.3);
  has(findings, '3 parts', 'width', 320, 232.3);
  has(findings, 'placeholder "sk-..."', 'x', 437, 395.2);
});

test('weekdays in a column where the reference has a row', () => {
  const findings = faults('date-picker/demo', 'open', 'webgpu');
  has(findings, 'texts "Su", "Mo", "Tu"', 'arrangement', 'in a row', 'in a column');
  assert.match(findings.map(describeFinding).join('\n'), /texts "Su", "Mo", "Tu", … are in a column, in the reference in a row/);
});

test('a month button that the two sides name differently has moved, and is not missing', () => {
  const findings = faults('date-picker/demo', 'open', 'webgpu');
  assert.deepEqual(findings.filter(f => f.property === 'presence' && /Month/i.test(f.part)), []);
  has(findings, 'button "Go to the Next Month"', 'y', 68, 117);
});

test('a day and its button, named differently on the two sides, move together', () => {
  const [reference, pane] = ['reference', 'webgpu'].map(name => fixture(`date-picker-demo-light-open-${name}`));
  const day = (read, label) => {
    const button = read.controls.find(c => c.label === label);
    return { ...read, texts: [], controls: [button] };
  };
  const names = ['Sunday, December 6th, 2026', '2026-12-06'];
  const alone = compareStructure(day(reference, names[0]), day(pane, names[1])).findings;
  assert.ok(alone.every(f => f.property === 'presence'), 'far apart and named differently without a text');
  // With its text, the button is that of the day, so both moved by the same amount.
  const findings = compareStructure(reference, pane).findings;
  assert.ok(findings.some(f => f.property === 'place' && f.part.includes('"6", "7", "8"')));
  assert.ok(!findings.some(f => f.part.startsWith('button "Sunday, December 6th') && f.property !== 'place'));
});

test('a read against itself has no finding', () => {
  const names = readdirSync(folder);
  assert.ok(names.length >= 8);
  for (const name of names) {
    const read = fixture(name.replace(/\.json$/, ''));
    assert.deepEqual(compareStructure(read, read).findings, [], name);
  }
});

// ---- the rules on small reads ----

const black = [0, 0, 0, 1];
const text = (content, x, y = 40, more = {}) => ({ text: content, x, y, width: content.length * 8, height: 20, size: 14, weight: 400, color: black, ...more });
const control = (kind, x, more = {}) => ({ kind, slot: kind, label: '', x, y: 40, width: 100, height: 32, border: { width: 0, color: null }, ...more });
const read = (texts, controls = [], more = {}) => ({ rows: [{ id: 'demo', x: 0, y: 0, width: 640, height: 200 }], background: [255, 255, 255], texts, controls, ...more });
const compare = (a, b) => compareStructure(read(...a), read(...b));
const words = (a, b) => compare(a, b).findings.map(describeFinding);

test('fragments on one line are the text they join to, in either pane', () => {
  const whole = [text('Jan 20, 2026 - Feb 09, 2026', 100, 40, { width: 180 })];
  const cut = [text('Jan 20, 2026', 100, 40, { width: 80 }), text(' - ', 180, 40, { width: 20 }), text('Feb 09, 2026', 200, 40, { width: 80 })];
  assert.deepEqual(words([whole], [cut]), []);
  assert.deepEqual(words([cut], [whole]), []);
});

test('a text box of another height with the same centre is in place', () => {
  assert.deepEqual(words([[text('Name', 10, 41.5, { height: 17 })]], [[text('Name', 10, 40)]]), []);
});

test('wrapped text is compared by line, and another wrapping is one finding', () => {
  const lines = [text('one two', 10, 40, { block: 'a' }), text('three', 10, 60, { block: 'a' })];
  assert.deepEqual(words([lines], [lines.map(t => ({ ...t, block: 'b' }))]), []);
  assert.deepEqual(words([lines], [[text('one two three', 10, 40, { block: 'b' })]]), ['text "one two": lines is 1, in the reference 2']);
  // A paragraph of several fragments, as with a bold word in it.
  const rich = [text('one', 10, 40, { block: 'a' }), text('two', 42, 40, { block: 'a', weight: 500 }), text('three', 10, 60, { block: 'a' })];
  assert.deepEqual(words([rich], [[text('one two three', 10, 40, { block: 'b' })]]), ['text "one two": lines is 1, in the reference 2']);
  // As many lines, broken at another word.
  const other = [text('one', 10, 40, { block: 'b' }), text('two three', 10, 60, { block: 'b' })];
  assert.deepEqual(words([lines], [other]), ['text "one two": lines is one / two three, in the reference one two / three']);
});

test('texts that moved together are one finding', () => {
  const at = dy => ['a', 'b', 'c', 'd'].map((name, i) => text(name, 10 + i * 40, 40 + dy));
  assert.deepEqual(words([at(0)], [at(12)]), ['4 texts and controls ("a", "b", "c", …) moved 0 right, 12 down']);
});

test('another order, and a column that became a row', () => {
  assert.deepEqual(words([[text('a', 10), text('b', 50)]], [[text('b', 10), text('a', 50)]]).slice(0, 1), ['texts "a", "b": order is b a, in the reference a b']);
  const column = [text('a', 10, 40), text('b', 10, 70)];
  assert.ok(words([column], [[text('a', 10, 40), text('b', 30, 40)]]).includes('texts "a", "b" are in one row, in the reference in 2 rows'));
});

test('stacked texts that lose their common edge', () => {
  const start = [text('a', 10, 40), text('longer', 10, 70), text('mid', 10, 100)];
  const centred = [text('a', 30, 40), text('longer', 10, 70), text('mid', 22, 100)];
  assert.ok(words([start], [centred]).includes('texts "a", "longer", "mid": alignment is centre, in the reference left'));
});

test('a place or size up to 1 px is the same, up to 3 px small, more is wrong', () => {
  const level = dx => compare([[text('a', 10)]], [[text('a', 10 + dx)]]).findings.map(f => f.level);
  assert.deepEqual([1, 2, 3, 3.5].map(level), [[], ['small'], ['small'], ['wrong']]);
  const sized = width => compare([[], [control('button', 10)]], [[], [control('button', 10, { width })]]).findings.map(f => `${f.property} ${f.level}`);
  assert.deepEqual([101, 103, 104].map(sized), [[], ['width small'], ['width wrong']]);
});

test('a colour up to 3 of 255 is the same, up to 16 small, more is wrong', () => {
  const level = color => compare([[text('a', 10)]], [[text('a', 10, 40, { color })]]).findings.map(f => f.level);
  assert.deepEqual([3, 4, 16, 17].map(v => level([v, 0, 0, 1])), [[], ['small'], ['small'], ['wrong']]);
  // Half black on white, and the grey that it gives, are alike.
  assert.deepEqual(compare([[text('a', 10, 40, { color: [0, 0, 0, 0.5] })]], [[text('a', 10, 40, { color: [128, 128, 128, 1] })]]).findings, []);
});

test('any other size or weight is wrong', () => {
  assert.deepEqual(words([[text('a', 10)]], [[text('a', 10, 40, { size: 14.5, weight: 500 })]]),
    ['text "a": font size is 14.5, in the reference 14', 'text "a": font weight is 500, in the reference 400']);
});

test('missing and extra parts are wrong', () => {
  assert.deepEqual(words([[text('a', 10)], [control('switch', 10)]], [[text('b', 10)]]),
    ['text "a" is missing', 'text "b" is there, and not in the reference', 'switch 1 is missing']);
});

test('a repeated text in a part that moved far is paired in reading order', () => {
  const days = [text('1', 100, 140), text('December', 100, 40)];
  const moved = [text('1', 100, 440), text('1', 100, 540), text('December', 100, 340)];
  assert.deepEqual(words([days], [moved]).filter(w => w.includes('moved') || w.includes(': y')),
    ['text "1": y is 450, in the reference 150', 'text "December": y is 350, in the reference 50']);
});

test('controls with other names, far apart, are a missing and an extra one', () => {
  const button = (x, label) => control('button', x, { label });
  assert.deepEqual(words([[], [button(10, 'Back')]], [[], [button(400, 'Next')]]),
    ['button "Back" is missing', 'button "Next" is there, and not in the reference']);
  assert.deepEqual(compare([[], [button(10, 'Back')]], [[], [button(12, 'Previous')]]).findings.map(f => f.property), ['x']);
});

test('wrappers of other slots are not one part', () => {
  const wrapper = (slot, height) => control('group', 10, { slot, height });
  const got = compare([[], [wrapper('field', 40)]], [[], [wrapper('select-group', 180)]]);
  assert.deepEqual(got.findings, []);
  assert.deepEqual(got.notCompared, [{ reason: 'a "group" wrapper has no partner', count: 2 }]);
});

test('containers that changed alike are one finding', () => {
  const parts = width => ['field', 'label', 'hint'].map((kind, i) => control(kind, 10, { y: 40 + i * 40, width }));
  assert.deepEqual(words([[], parts(320)], [[], parts(232)]), ['3 parts ("field", "label", "hint"): width is 232, in the reference 320']);
});

test('what one side cannot state is not compared, with the reason', () => {
  const bordered = control('button', 10, { border: { width: 1, color: black } });
  const got = compare([[], [bordered]], [[], [control('button', 10, { border: null })]]);
  assert.deepEqual(got.findings, []);
  assert.deepEqual(got.notCompared, [{ reason: 'the pane cannot state the border of a control', count: 1 }]);
  // A part that the pane has no name for is not a missing part.
  const named = compare([[], [control('field-label', 10), control('menuitem', 200)]], [[], [], { canvas: true }]);
  assert.deepEqual(named.findings, []);
  assert.deepEqual(named.notCompared.map(n => n.reason), ['the pane names no "field-label" part', 'the pane names no "menuitem" part']);
});

test('an example has its row below the title, and after opening what appeared', () => {
  const rows = [{ id: 'one', x: 0, y: 0, width: 640, height: 100 }, { id: 'two', x: 0, y: 100, width: 640, height: 100 }];
  const before = { rows, texts: [text('Title', 0, 0), text('Trigger', 10, 40), text('Other', 10, 140)], controls: [] };
  const names = page => page.texts.map(t => `${t.text} ${t.y}`);
  assert.deepEqual(names(exampleRead(before, 'two')), ['Other 40']);
  // The popup of "one" lies over "two"; a row that moved down is not new.
  const open = { rows: [rows[0], { ...rows[1], y: 130 }], texts: [...before.texts.slice(0, 2), text('Other', 10, 170), text('Option', 10, 150)], controls: [] };
  assert.deepEqual(names(exampleRead(open, 'one', before)), ['Trigger 40', 'Option 150']);
  assert.equal(exampleRead(before, 'three'), null);
});

test('the table counts per component and says the worst in words, and parts join', () => {
  const entry = { component: 'input', example: 'demo', theme: 'light', renderer: 'dom', state: 'rest', ...compare([[text('a', 10)]], [[]]) };
  const table = structureSection([entry, { ...entry, renderer: 'webgpu', findings: undefined, notCompared: undefined, reason: 'pane failed to load' }]);
  assert.match(table, /\| input \| 1\/2 \| 1 \| 0 \| demo: text "a" is missing \(dom light\) \|/);
  assert.match(table, /- pane failed to load: 1/);
  assert.equal(structureSection([]), '');
  const part = (component, structure) => ({ registered: { [component]: ['demo'] }, partial: [], rows: [], states: [], unstable: [], brokenImages: [], structure });
  // A part without the list still joins.
  const joined = joinRuns([part('input', [entry]), part('alert', undefined)], { components: ['input', 'alert'] });
  assert.deepEqual(joined.structure, [entry]);
});
