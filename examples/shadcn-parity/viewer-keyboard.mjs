// The rules for the walk with the Tab key, without a browser: each control that
// has the focus in view in the reference has it in view in a pane too.
import { centre, contains, findControl, inOrderControl, squash } from './viewer-pairing.mjs';

// How much of a control may be out of view, in CSS pixels.
export const HIDDEN_SAME = 1;

// Said of the first control of a walk that came from the pane before.
const ENTRY = ', the first after the pane before it,';

export const nothing = reason => ({ findings: [], notCompared: [{ reason, count: 1 }] });

/** What a step has the focus on. The controls and what is not among them are counted apart, both from 0. */
export const focusedIn = step => (step.control >= 0 ? `control ${step.control}` : `other ${step.other}`);

const overlap = (start, size, from, to) => Math.max(0, Math.min(start + size, to) - Math.max(start, from));

/**
 * Where the focused control of a step is out of view, as `{ distance, words }`, or null. It is in
 * view when all of it shows, or as much as the window holds. `shown` is what scroll areas leave of it.
 */
export function outOfView({ box, shown }, window) {
  const hidden = [['x', 'width'], ['y', 'height']].map(([at, size]) =>
    Math.min(box[size], window[size]) - overlap(shown[at], shown[size], 0, window[size]));
  if (Math.max(...hidden) <= HIDDEN_SAME) return null;
  // How far the far edge lies past the window.
  const past = [[box.y + box.height - window.height, 'below the window'], [-box.y, 'above the window'],
    [box.x + box.width - window.width, 'right of the window'], [-box.x, 'left of the window']].sort(([a], [b]) => b - a)[0];
  // Inside the window, a scroll area cuts it: on the side where it takes the most.
  const cut = [[box.y + box.height - shown.y - shown.height, 'below'], [shown.y - box.y, 'above'],
    [box.x + box.width - shown.x - shown.width, 'right of'], [shown.x - box.x, 'left of']].sort(([a], [b]) => b - a)[0];
  const [distance, side] = past[0] > HIDDEN_SAME ? past : [Math.max(...hidden), `${cut[1]} the edge of what scrolls around it`];
  return { distance: Math.round(distance), words: `is ${Math.round(distance)} px ${side}` };
}

/** `of`, `index` and the others as `findControl` and `inOrderControl` take a control of the reference. */
function targetOf({ rows, controls }, control) {
  const row = rows.find(r => r.id === control.row);
  const own = controls.filter(c => c.row === control.row);
  const alike = own.filter(c => c.acts === control.acts);
  return row && { row, control, index: own.filter(c => squash(c.label) === squash(control.label)).indexOf(control), acts: control.acts, nth: alike.indexOf(control), of: alike.length };
}

const sameBox = (a, b) => ['x', 'y', 'width', 'height'].every(side => Math.abs(a[side] - b[side]) <= 1);

/** What the walk focuses in the example of `row` that the canvas does not state as a control, each once. */
const unstated = (pane, row) => [...new Map(pane.steps.filter(s => s.control < 0 && s.at && contains(row, s.at)).map(s => [s.other, s])).values()];

/**
 * Of `open`, the controls that no stop of the walk was found for: those that a stop which the canvas
 * does not state may be on. Each such stop stands for one control, the nearest.
 */
function explained(open, pane) {
  const pairs = open.flatMap(control => unstated(pane, control.paneRow)
    .map(({ at, other }) => ({ control, other, distance: Math.hypot(at.x - control.at.x, at.y - control.at.y) })))
    .sort((a, b) => a.distance - b.distance);
  const controls = new Set(), stops = new Set();
  for (const { control, other } of pairs) if (!controls.has(control) && !stops.has(other)) { controls.add(control); stops.add(other); }
  return controls;
}

/**
 * The step of `pane` on the control of `target`, as `{ step }`, or why there is none: `{ reason }`,
 * `{ at, paneRow, found }` where the walk focused what the canvas does not state, or neither when it
 * went past it. A canvas may state one box twice, as a combobox and as its
 * field, may give the focus to a radio with its label or to the whole group, and may focus what it
 * does not state.
 */
function stopOf(target, pane) {
  const { control, row, acts } = target;
  const found = findControl(target, pane, pane.controls) ?? inOrderControl(target, pane, pane.controls);
  const own = found && pane.steps.find(s => s.control === pane.controls.indexOf(found));
  if (own) return { step: own };
  const paneRow = pane.canvas && pane.rows.find(r => r.id === row.id);
  if (paneRow) {
    const at = { x: paneRow.x + centre(control).x - row.x, y: paneRow.y + centre(control).y - row.y };
    const step = pane.steps.find(({ control: index }) => {
      const c = pane.controls[index];
      return c && (found ? sameBox(c, found) : acts === 'radio' && c.kind.startsWith(acts) && contains(c, at));
    });
    if (step) return { step };
    // The control that was found can be a part, as the text of a link or the thumb of a
    // slider, while the element over the canvas that has the focus belongs to the box around it.
    const around = pane.steps.find(s => s.holder && pane.controls[s.control] && contains(pane.controls[s.control], at));
    if (around) return { step: around };
    if (unstated(pane, paneRow).length) return { at, paneRow, found: Boolean(found) };
  }
  return found ? {} : { reason: 'control not found in the pane' };
}

/**
 * The first stop of a pane that was entered from the one before it, where it is out of view and
 * stands for no control of the reference (`claimed` are those that do): `{ id, name, words }`, or
 * null. `reason` in place of `words` where the canvas states no box of it.
 */
function lostEntry(reference, pane, claimed) {
  const step = pane.entered && pane.steps[0];
  if (!step || claimed.has(step)) return null;
  const control = pane.controls[step.control];
  const id = step.row ?? control?.row ?? pane.rows.find(r => contains(r, control ? centre(control) : step.at ?? { x: NaN, y: NaN }))?.id;
  if (!id) return null;
  if (!step.box) return { id, reason: 'the first focus after the pane before it has no box that the canvas states' };
  // Where the reference loses its own first stop, there is nothing to hold the pane to.
  const [first] = reference.steps;
  if (first?.box && outOfView(first, reference.window)) return null;
  const out = outOfView(step, pane.window);
  return out && { id, name: (control?.label || step.name || control?.kind || 'without a name').replace(/\s+/g, ' ').slice(0, 40), ...out };
}

/**
 * The walk of `pane` against that of the reference, for each example in which the reference
 * focuses something, and the one in which the pane is entered: `{ findings, notCompared }`, with at
 * most one finding of each sort. One about several controls names each in `members`.
 */
export function compareWalks(reference, pane) {
  const examples = new Map();
  const of = id => {
    if (!examples.has(id)) examples.set(id, { out: [], unreached: [], open: [], skipped: new Map() });
    return examples.get(id);
  };
  const skip = (example, reason) => example.skipped.set(reason, (example.skipped.get(reason) ?? 0) + 1);
  const done = new Set(), claimed = new Set();
  for (const step of reference.steps) {
    const key = focusedIn(step);
    if (done.has(key)) continue;
    done.add(key);
    const control = reference.controls[step.control];
    const target = control && targetOf(reference, control);
    if (!target) {
      if (step.row) skip(of(step.row), 'a focused element that is not read as a control');
      continue;
    }
    const example = of(control.row);
    if (outOfView(step, reference.window)) { skip(example, 'the reference itself does not show the focused control'); continue; }
    const { step: own, reason, ...stop } = stopOf(target, pane);
    if (reason) { skip(example, reason); continue; }
    const name = (control.label || step.name).replace(/\s+/g, ' ').slice(0, 40);
    if (stop.at) { example.open.push({ name, ...stop }); continue; }
    if (!own) {
      // A walk that was cut could still have got there.
      if (pane.ended === 'cap') skip(example, 'the walk of the pane did not end by itself');
      else example.unreached.push(name);
      continue;
    }
    claimed.add(own);
    const out = outOfView(own, pane.window);
    if (!out) continue;
    // Of a walk that came from the pane before, the first control leads and is named as that.
    if (pane.entered && own === pane.steps[0]) example.out.unshift({ name, ...out, entry: ENTRY });
    else example.out.push({ name, ...out });
  }
  for (const example of examples.values()) {
    const maybe = explained(example.open, pane);
    for (const control of example.open) {
      if (maybe.has(control)) skip(example, 'the pane focuses something in the example that it does not state as a control');
      else if (!control.found) skip(example, 'control not found in the pane');
      else if (pane.ended === 'cap') skip(example, 'the walk of the pane did not end by itself');
      else example.unreached.push(control.name);
    }
  }
  // A stop that the reference has nothing for takes a person out of view all the same.
  const lost = lostEntry(reference, pane, claimed);
  if (lost?.reason) skip(of(lost.id), lost.reason);
  else if (lost) of(lost.id).lost = lost;
  const finding = (names, actual, expected, entry) => {
    const members = names.map(name => `focused control "${name}"`);
    return { part: members[0], property: 'keyboard', expected, actual, count: members.length, level: 'wrong', ...(entry && { entry }), ...(members.length > 1 && { members }) };
  };
  return new Map([...examples].map(([id, { out, unreached, skipped, lost: entry }]) => [id, {
    findings: [
      ...(entry ? [finding([entry.name], entry.words, reference.steps.length ? 'shows the first control that it focuses' : 'focuses nothing there', ENTRY)] : []),
      ...(out.length ? [finding(out.map(o => o.name), out[0].words, 'scrolls it into view', out[0].entry)] : []),
      ...(unreached.length ? [finding(unreached, 'is not reached with the Tab key', 'reaches it')] : []),
    ],
    notCompared: [...skipped].map(([reason, count]) => ({ reason, count })),
  }]));
}
