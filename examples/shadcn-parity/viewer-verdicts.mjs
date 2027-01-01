// #1426: what the structural reads of a run say about each example, in words:
// what a record keeps of them, and the verdicts in `table.md`.
import { PANE_NAMES, RENDERERS, statusOf, statusWords } from './viewer-results.mjs';

// The findings of viewer-motion.mjs, and `reaction`, when a control is hovered or
// focused: they are stated as what each side does.
const DOES = ['moves', 'duration', 'curve', 'reaction'];

/** How a reason begins that states a difference between the panes which cannot be seen. */
export const NOBODY = 'nobody sees it: ';

/** A finding in plain words. */
export function describeFinding({ part, property, expected, actual, count, entry = '' }) {
  const is = /^\d/.test(part) ? 'are' : 'is';
  // The walk with the Tab key: the first control by name, and how many there are like it.
  if (property === 'keyboard') {
    const more = count > 1 ? `, the first of ${count} such controls` : '';
    return `${part}${entry} ${actual}${more}; the reference ${count > 1 ? expected.replace(/\bit\b/, 'them') : expected}`;
  }
  if (property === 'presence') return `${part} ${is} ${actual === 'missing' ? 'missing' : 'there, and not in the reference'}`;
  if (property === 'arrangement') return `${part} are ${actual}, in the reference ${expected}`;
  if (property === 'place') return `${part} ${actual}`;
  if (property === 'ink') return `${part} ${is} ${actual}`;
  if (DOES.includes(property)) return `${part} ${actual}; the reference ${expected}`;
  return `${part}: ${property} is ${actual}, in the reference ${expected}`;
}

/** The examples that a result is about: one about a whole pane (`*`) is about every row it covers. */
export const examplesOf = ({ component, example, examples }, registered) => (example === '*' ? examples ?? registered[component] ?? [] : [example]);

/** Whether a run read the structure of its panes at all. */
export const hasStructure = run => Boolean(run.structure?.length) && !run.partial?.includes('structure');

// The state whose reason is given first.
const STATES = ['rest', 'rest-2x', 'scrollbars', 'open', 'open-own', 'chosen', 'hover-0', 'hover-1', 'hover-row-0', 'hover-row-1', 'focus-0', 'motion', 'keyboard', 'keyboard-viewer'];
// What a line of the table calls a state whose name says too little.
const SAID = { 'keyboard-viewer': 'keyboard from pane to pane' };
const rank = ({ state }) => (STATES.includes(state) ? STATES.indexOf(state) : STATES.length);

/** The worst level of an example's reads and the first reason for it, as one line. */
function lineOf(reads) {
  const sorted = [...reads].sort((a, b) => rank(a) - rank(b));
  for (const level of ['wrong', 'small']) {
    for (const { state, findings } of sorted) {
      const found = findings?.find(f => f.level === level);
      if (found) return `${level}: ${SAID[state] ?? state}: ${describeFinding(found)}`;
    }
  }
  const unread = sorted.find(read => !read.findings);
  return unread ? `unread: ${SAID[unread.state] ?? unread.state}: ${unread.reason}` : 'same';
}

/**
 * `{ renderer: { "component/example/theme": line } }`, which `structureOf` of
 * viewer-results.mjs reads; undefined for a run that compared pictures only.
 */
export function structureEntries(run) {
  if (!hasStructure(run)) return undefined;
  const reads = Object.fromEntries(RENDERERS.map(renderer => [renderer, {}]));
  for (const read of run.structure) {
    for (const id of examplesOf(read, run.registered)) (reads[read.renderer][`${read.component}/${id}/${read.theme}`] ??= []).push(read);
  }
  return Object.fromEntries(RENDERERS.map(renderer => [renderer,
    Object.fromEntries(Object.keys(reads[renderer]).sort().map(key => [key, lineOf(reads[renderer][key])]))]));
}

const cell = text => text.replace(/\s+/g, ' ').replaceAll('|', '\\|');

/** The section of the table with one line per example, of a record that has the structure; else nothing. */
export function verdictSection(kept) {
  if (!kept.structure) return '';
  const rows = Object.entries(kept.registered).flatMap(([component, ids]) => ids.map(id => {
    const cells = RENDERERS.map(renderer => {
      const status = statusOf(kept, renderer, component, id);
      return cell([statusWords(status), status.reason].filter(Boolean).join(': '));
    });
    return `| ${component}/${id} | ${cells.join(' | ')} |`;
  }));
  return [
    '## Each example',
    '',
    'Over both themes and all states, with the first reason. "Differs" is said of the picture alone.',
    '',
    `| Example | ${RENDERERS.map(renderer => PANE_NAMES[renderer]).join(' | ')} |`,
    '|---|---|---|',
    ...rows,
    '',
    '',
  ].join('\n');
}
