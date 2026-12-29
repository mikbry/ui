// The viewer comparison in parts: which components a part compares, and the
// join of the parts into the run that one process would have made. No browser.
import { randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { partition } from './checks.mjs';

/**
 * The number of CI jobs: `shadcn-parity-compare` in `ci.yml` has this matrix.
 * One machine can take three times as long as another for the same part, so
 * the parts are short.
 */
export const COMPARE_PARTS = 10;

/**
 * The seconds of each component in CI, summed over the workers of a part (four
 * at a time): the median of three runs, times what the reads in time, with the
 * keyboard and at 2x added (measured on six components, 1.9 for the others). A
 * run prints its own. A new component gets `DEFAULT_WEIGHT`.
 */
export const WEIGHTS = {
  accordion: 916, alert: 87, 'alert-dialog': 274, 'aspect-ratio': 54, attachment: 147, avatar: 116, badge: 62,
  breadcrumb: 189, bubble: 189, button: 166, calendar: 1755, card: 1140, carousel: 884, chart: 98,
  checkbox: 181, 'code-block': 3226, collapsible: 301, combobox: 616, command: 131, 'context-menu': 1998,
  'data-table': 179, 'date-picker': 349, dialog: 280, direction: 95, drawer: 564, 'dropdown-menu': 481,
  empty: 519, field: 629, 'hover-card': 179, input: 537, 'input-group': 822, 'input-otp': 500, item: 635,
  kbd: 112, label: 114, marker: 172, menubar: 257, message: 77, 'message-scroller': 1214, 'native-select': 69,
  'navigation-menu': 89, pagination: 104, popover: 201, progress: 50, questionnaire: 523, 'radio-group': 235,
  resizable: 25, 'scroll-area': 102, select: 168, separator: 54, sheet: 66, sidebar: 21, skeleton: 66,
  slider: 62, spinner: 56, switch: 89,
};
export const DEFAULT_WEIGHT = 400;

/** The components of part `index` (from 1) of `count`, in their given order. */
export function partComponents(components, index, count) {
  const entries = components.map(name => ({ name, seconds: WEIGHTS[name] ?? DEFAULT_WEIGHT }));
  return partition(entries, count)[index - 1].entries.map(entry => entry.name);
}

/** The order of the rows and states of a run. */
export const order = (a, b) => `${a.component}/${a.example}/${a.theme}/${a.renderer}/${a.state}/${a.n}`
  .localeCompare(`${b.component}/${b.example}/${b.theme}/${b.renderer}/${b.state}/${b.n}`);

// What the parts must share to be one run.
const SHARED = ['schema', 'revision', 'source', 'platform', 'width', 'thresholds', 'themes', 'stateKinds'];

// What two CI machines of one run can differ in, while their image is rolled
// out. No fault of the change, so the join says it and goes on. The run is then
// partial and cannot be recorded.
const MACHINE = { browser: 'different browsers', adapter: 'different graphics adapters' };

/**
 * The parts of one comparison as one run, under a new id. `components` are all
 * that the run has to cover, in the order of the table. Throws when a part is
 * missing, a component is there twice, or a part was measured differently.
 */
export function joinRuns(parts, { components, documented = components }) {
  if (!parts.length) throw new Error('no parts to join');
  const [first] = parts;
  for (const name of SHARED) {
    const other = parts.find(part => !isDeepStrictEqual(part[name], first[name]));
    if (other) throw new Error(`the parts differ in ${name}: ${JSON.stringify(first[name])} and ${JSON.stringify(other[name])}`);
  }
  if (parts.some(part => part.part)) {
    const count = first.part?.of;
    const indexes = parts.map(part => part.part?.index).sort((a, b) => a - b);
    if (parts.some(part => part.part?.of !== count) || !isDeepStrictEqual(indexes, Array.from({ length: count ?? 0 }, (_, i) => i + 1))) {
      throw new Error(`parts ${parts.map(part => `${part.part?.index}/${part.part?.of}`).join(', ')}: every part must be there once`);
    }
  }
  const registered = new Map();
  for (const part of parts) {
    for (const [component, rows] of Object.entries(part.registered)) {
      if (registered.has(component)) throw new Error(`${component} is in two parts`);
      registered.set(component, rows);
    }
  }
  const missing = components.filter(component => !registered.has(component));
  if (missing.length) throw new Error(`no part has ${missing.join(', ')}`);
  const unknown = [...registered.keys()].filter(component => !components.includes(component));
  if (unknown.length) throw new Error(`not components of this run: ${unknown.join(', ')}`);

  const partial = new Set(parts.flatMap(part => part.partial));
  partial.delete('components');
  if (documented.some(component => !components.includes(component)) || components.length !== documented.length) partial.add('components');
  const machine = {};
  for (const [name, reason] of Object.entries(MACHINE)) {
    machine[name] = parts.find(part => part[name])?.[name] ?? null;
    if (parts.some(part => !isDeepStrictEqual(part[name], first[name]))) partial.add(reason);
  }
  machine.browser = [...new Set(parts.map(part => part.browser).filter(Boolean))].sort().join(' and ') || null;
  const union = name => [...new Set(parts.flatMap(part => part[name]))].sort();
  const merged = name => Object.assign({}, ...parts.map(part => part[name]));
  const earliest = name => parts.map(part => part[name]).sort()[0];
  const { part: _, ...shared } = first;
  return {
    ...shared,
    ...machine,
    id: randomUUID(),
    at: earliest('at'),
    date: earliest('date'),
    partial: [...partial],
    pictures: merged('pictures'),
    differences: merged('differences'),
    registered: Object.fromEntries(components.map(component => [component, registered.get(component)])),
    rows: parts.flatMap(part => part.rows).sort(order),
    states: parts.flatMap(part => part.states).sort(order),
    structure: parts.flatMap(part => part.structure ?? []).sort(order),
    unstable: union('unstable'),
    brokenImages: union('brokenImages'),
  };
}
