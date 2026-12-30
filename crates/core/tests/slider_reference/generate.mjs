// Writes cases.rs from the script's steps and the states it prints:
//   node examples/shadcn-parity/verify-slider-behaviour.mjs reference > states.txt
//   node crates/core/tests/slider_reference/generate.mjs states.txt
import fs from 'node:fs';
const here = new URL('.', import.meta.url);
const source = fs.readFileSync(new URL('../../../../examples/shadcn-parity/verify-slider-behaviour.mjs', here), 'utf8');
const block = source.slice(source.indexOf('const horizontal = '), source.indexOf('async function walk('));
const num = v => (Number.isInteger(v) ? `${v}.` : `${v}`);
const at = t => {
  const [dx, dy] = t.off ?? [0, 0];
  if (t.thumb !== undefined) return `At::Thumb(${t.thumb}, ${num(dx)}, ${num(dy)})`;
  if (t.beyond !== undefined) return `At::Beyond(${num(t.beyond)})`;
  return `At::Value(${num(t.value)})`;
};
const key = name => (name === 'Tab' ? 'Step::Tab(false)' : `Step::Key("${name}")`);
const shift = name => (name === 'Tab' ? 'Step::Tab(true)' : `Step::Key("Shift+${name}")`);
const down = t => `Step::Press(${at(t)})`;
const to = t => `Step::Drag(${at(t)})`;
const up = 'Step::Release';
const click = t => [down(t), up];
const drag = (from, ...through) => [down(from), ...through.map(to), up];
const tab = key('Tab');
const eachKey = ['ArrowRight', 'ArrowLeft', 'ArrowUp', 'ArrowDown'].flatMap(n => [key(n), shift(n)])
  .concat(['PageUp', 'PageDown', 'End', 'Home'].map(key));
const atEnds = [key('End'), key('ArrowRight'), key('ArrowUp'), shift('ArrowRight'), key('PageUp'),
  key('Home'), key('ArrowLeft'), key('ArrowDown'), shift('ArrowLeft'), key('PageDown')];
const CASES = new Function('key', 'shift', 'down', 'to', 'up', 'click', 'drag', 'tab', 'eachKey', 'atEnds',
  `${block}; return CASES;`)(key, shift, down, to, up, click, drag, tab, eachKey, atEnds);
const states = new Map();
for (const line of fs.readFileSync(process.argv[2], 'utf8').split('\n')) {
  const match = line.match(/^(.*?) \| (\d+) [^|]* \| (\{.*\})$/);
  if (!match) continue;
  if (!states.has(match[1])) states.set(match[1], []);
  states.get(match[1])[match[2]] = JSON.parse(match[3]);
}
const list = a => `&[${a.join(', ')}]`;
const state = s => {
  const focus = s.focus === 'before' ? 'BEFORE' : s.focus === 'after' ? 'AFTER' : s.focus === 'body' ? 'NOWHERE' : s.focus;
  if (typeof focus !== 'number' && !['BEFORE', 'AFTER', 'NOWHERE'].includes(focus)) throw new Error(`focus ${s.focus}`);
  return `(${list(s.values.map(num))}, ${focus}, ${list(s.top)})`;
};
let out = `// Written from the states that \`verify-slider-behaviour.mjs reference\` prints.
// Written by generate.mjs; do not edit by hand.
use super::{At, Case, Step, AFTER, BEFORE, NOWHERE};
pub const CASES: &[Case] = &[\n`;
let count = 0;
for (const c of CASES) {
  const s = states.get(c.name);
  if (!s || s.length !== c.steps.length + 1) throw new Error(`${c.name}: ${s?.length} states, ${c.steps.length} steps`);
  count += s.length;
  out += `    Case {
        name: ${JSON.stringify(c.name)},
        vertical: ${c.orientation === 'vertical'},
        rtl: ${c.dir === 'rtl'},
        range: (${num(c.min ?? 0)}, ${num(c.max ?? 100)}, ${num(c.step ?? 1)}),
        disabled: ${!!c.disabled},
        start: ${list(c.values.map(num))},
        steps: &[\n`;
  c.steps.forEach((step, i) => { out += `            (${step}, ${state(s[i + 1])}),\n`; });
  out += '        ],\n    },\n';
}
out += '];\n';
fs.writeFileSync(new URL('cases.rs', here), out);
console.log(CASES.length, 'cases', count, 'states');
