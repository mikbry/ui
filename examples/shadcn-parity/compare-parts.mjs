// The viewer comparison in parts: which components a part compares, and the
// join of the parts into the run that one process would have made. No browser.
import { randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { partition } from './checks.mjs';

/** The number of CI jobs: `shadcn-parity-compare` in `ci.yml` has this matrix. */
export const COMPARE_PARTS = 4;

/**
 * An estimate of the work per component: the rows and states that a CI run
 * measured on the two renderers. It is not a time. A new component gets
 * `DEFAULT_WEIGHT`.
 */
export const WEIGHTS = {
  accordion: 112, alert: 40, 'alert-dialog': 112, 'aspect-ratio': 24, attachment: 67, avatar: 56, badge: 44,
  breadcrumb: 104, bubble: 80, button: 180, calendar: 128, card: 72, carousel: 88, chart: 42, checkbox: 56,
  'code-block': 248, collapsible: 76, combobox: 158, command: 68, 'context-menu': 91, 'data-table': 28,
  'date-picker': 128, dialog: 96, direction: 16, drawer: 112, 'dropdown-menu': 204, empty: 88, field: 121,
  'hover-card': 63, input: 132, 'input-group': 140, 'input-otp': 54, item: 112, kbd: 56, label: 31, marker: 42,
  menubar: 96, message: 40, 'message-scroller': 160, 'native-select': 44, 'navigation-menu': 36, pagination: 56,
  popover: 80, progress: 32, questionnaire: 166, 'radio-group': 38, resizable: 11, 'scroll-area': 24, select: 74,
  separator: 28, sheet: 31, sidebar: 8, skeleton: 36, slider: 50, spinner: 56, switch: 48,
};
export const DEFAULT_WEIGHT = 80;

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
    unstable: union('unstable'),
    brokenImages: union('brokenImages'),
  };
}
