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
 * at a time), as one run had them; runners differ up to three times. A run
 * prints its own. Carousel's includes a browser that stops on the software
 * adapter and costs that time; combobox's was cut off by the time budget, so it
 * takes longer. A new component gets `DEFAULT_WEIGHT`.
 */
export const WEIGHTS = {
  accordion: 995, alert: 171, 'alert-dialog': 471, 'aspect-ratio': 80, attachment: 272, avatar: 121, badge: 107,
  breadcrumb: 197, bubble: 321, button: 246, calendar: 892, card: 813, carousel: 4502, chart: 80, checkbox: 176,
  'code-block': 1720, collapsible: 338, combobox: 2279, command: 170, 'context-menu': 3751, 'data-table': 423,
  'date-picker': 443, dialog: 280, direction: 120, drawer: 511, 'dropdown-menu': 359, empty: 524, field: 965,
  'hover-card': 602, input: 408, 'input-group': 789, 'input-otp': 451, item: 398, kbd: 293, label: 141, marker: 151,
  menubar: 290, message: 110, 'message-scroller': 3149, 'native-select': 162, 'navigation-menu': 133, pagination: 105,
  popover: 998, progress: 47, questionnaire: 1042, 'radio-group': 176, resizable: 44, 'scroll-area': 199, select: 606,
  separator: 69, sheet: 72, sidebar: 26, skeleton: 374, slider: 95, spinner: 348, switch: 1245,
};
export const DEFAULT_WEIGHT = 400;

// The examples of one `open` or `motion` job: a long job would be the last one running.
const SHARE = 4;

/** The ids of `rows` in shares of about `SHARE`, in their order. */
export function sharesOf(rows) {
  const count = Math.max(1, Math.round(rows.length / SHARE));
  return Array.from({ length: count }, (_, i) => rows.slice(Math.round((i * rows.length) / count), Math.round(((i + 1) * rows.length) / count)).map(row => row.id));
}

/**
 * Says a failure of a whole pane once, as one job would, where several shares of
 * it fail alike: the first entry gets the examples of the others.
 */
export function shareJoiner() {
  const seen = new Map();
  return (list, job) => list.filter(entry => {
    if (entry.example !== '*' || !job.examples || !entry.examples) return true;
    const { examples, ...rest } = entry;
    const key = JSON.stringify([job.rows[0].id, rest]);
    const first = seen.get(key);
    if (!first) { seen.set(key, entry); return true; }
    const all = new Set([...first.examples, ...examples]);
    first.examples = job.rows.map(row => row.id).filter(id => all.has(id));
    if (all.size === job.rows.length && !job.split) delete first.examples;
    return false;
  });
}

// How much of its component's time a job of each kind takes, for one theme and all
// examples. `motion` on the canvas was most of the longest components in CI.
const KIND_SHARES = { rest: 0.1926, open: 0.1444, ink: 0.0481, motion: 0.4815, keyboard: 0.0481, viewerKeyboard: 0.0372, bars: 0.0481 };

/** About how long a job takes: only the order of the jobs comes from it. `part` is its share of the examples. */
export const jobSeconds = (component, kind, part) => (WEIGHTS[component] ?? DEFAULT_WEIGHT) * KIND_SHARES[kind] * part;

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
