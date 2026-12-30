// #1334: what the last comparison says about each example, on the viewer's rows.
// Imported by Node, so nothing here touches the DOM when loaded.
import { icon } from './viewer-controls.mjs';
import { copyButton } from './viewer-source.mjs';

export const RENDERERS = ['dom', 'webgpu'];
export const PANE_NAMES = { reference: 'reference', dom: 'DOM', webgpu: 'WebGPU' };
const THEMES = ['light', 'dark'];
const KINDS = ['hover', 'focus', 'open'];
const ID = /^[a-z0-9-]+$/;

const softwareNames = /swiftshader|llvmpipe|lavapipe|software|basic render|^mesa$/i;

export function adapterKind(info) {
  if (!info) return 'unknown';
  const names = [info.vendor, info.architecture, info.device, info.description];
  if (info.isFallbackAdapter || names.some(name => softwareNames.test(name ?? ''))) return 'software';
  return info.vendor ? 'hardware' : 'unknown';
}

// ---- what a record keeps of each entry ----

// `rest`, `hover-0` ...; without a number, a whole kind that was not measured.
const rank = slot => {
  const [kind, n] = slot.split('-');
  return ['rest', ...KINDS].indexOf(kind) * 100 + Number(n ?? -1);
};
const bySlot = (a, b) => rank(a) - rank(b);

/** One line for one example in one theme: `{ slot: result }` of the comparison. */
export function writeEntry(slots) {
  return Object.keys(slots).sort(bySlot).map(slot => {
    const { status, differs, share, height, findings, reason } = slots[slot];
    if (status === 'not-applicable') return `${slot} n/a`;
    if (status !== 'measured') return `${slot} not measured (${String(reason).replaceAll(';', ',')})`;
    return [slot, differs ? 'differs' : 'matches', share !== undefined && `${(share * 100).toFixed(3)}%`,
      height && `height ${height.expected}/${height.actual}`, findings?.length && `[${findings.join(', ')}]`].filter(Boolean).join(' ');
  }).join('; ');
}

const SLOT_TEXT = /^(rest|(?:hover|focus|open)(?:-\d+)?) (?:(n\/a)|not measured \((.*)\)|(differs|matches)(?: ([\d.]+)%)?(?: height ([\d.]+)\/([\d.]+))?(?: \[(.*)\])?)$/;

/** The reverse of `writeEntry`, or null: a line read in part could hide a difference. */
export function readEntry(text) {
  if (typeof text !== 'string') return null;
  const slots = {};
  for (const part of text.split('; ')) {
    const match = part.match(SLOT_TEXT);
    if (!match) return null;
    const [, slot, na, reason, verdict, share, expected, actual, findings] = match;
    slots[slot] = na ? { status: 'not-applicable' }
      : reason !== undefined ? { status: 'not-measured', reason }
        : {
          status: 'measured', differs: verdict === 'differs',
          ...(share && { share: Number(share) / 100 }),
          ...(expected && { height: { expected: Number(expected), actual: Number(actual) } }),
          ...(findings && { findings: findings.split(', ') }),
        };
  }
  return slots;
}

/** `entries` of a record: a result about a whole pane (`*`) reaches every row it covers. */
export function entriesOf({ registered, rows, states }) {
  const entries = Object.fromEntries(RENDERERS.map(renderer => [renderer, {}]));
  for (const { component, example, theme, renderer, state, n, examples, result } of [...rows, ...states]) {
    const whole = example === '*';
    for (const id of whole ? examples ?? registered[component] ?? [] : [example]) {
      const slots = entries[renderer][`${component}/${id}/${theme}`] ??= {};
      for (const slot of whole ? state.split('+') : [state ? `${state}-${n}` : 'rest']) slots[slot] = result;
    }
  }
  return Object.fromEntries(RENDERERS.map(renderer => [renderer,
    Object.fromEntries(Object.keys(entries[renderer]).sort().map(key => [key, writeEntry(entries[renderer][key])]))]));
}

// ---- what a run says about an example ----

const covers = (run, component, example) => Array.isArray(run.registered[component]) && run.registered[component].includes(example);

/** `{ slot: result }`. A record without `entries` says only what differs and what is missing. */
export function slotsOf(run, renderer, component, example, theme) {
  const { summary, entries } = run;
  if (!covers(run, component, example) || !summary.themes.includes(theme)) return {};
  const key = `${component}/${example}/${theme}`;
  if (entries) return readEntry(entries[renderer]?.[key]) ?? {};
  const differing = new Set(summary.differing[renderer]), missing = new Set(summary.missing[renderer]);
  // A renderer with nothing measured at rest may not have run at all.
  const ran = summary.components[component]?.[renderer]?.measured?.[theme] > 0;
  const slots = {};
  for (const slot of ['rest', ...summary.sampled[key]?.split(' ') ?? []]) {
    const name = slot === 'rest' ? key : `${key}/${slot}`;
    if (differing.has(name)) slots[slot] = { status: 'measured', differs: true };
    else if (missing.has(name)) slots[slot] = { status: 'not-measured' };
    else if (ran) slots[slot] = { status: 'measured', differs: false };
  }
  for (const kind of KINDS) {
    if (missing.has(`${key}/${kind}`) || missing.has(`${component}/*/${theme}/${kind}`)) slots[kind] = { status: 'not-measured' };
  }
  return slots;
}

/**
 * `{ level, reason }` of the structural reads of an example in one theme, as
 * `structureEntries` of viewer-verdicts.mjs wrote it: `wrong`, `small`, `same` or
 * `unread`. Null for a record that compared pictures only.
 */
export function structureOf(run, renderer, component, example, theme) {
  if (!run?.structure) return null;
  const [, level = 'unread', reason] = /^(wrong|small|same|unread)(?:: (.*))?$/s.exec(run.structure[renderer]?.[`${component}/${example}/${theme}`] ?? '') ?? [];
  return { level, reason: reason ?? (level === 'unread' ? 'the structure was not read' : undefined) };
}

/** Why the picture of a slot differs. */
const pictureReason = ({ findings, height, share }) => (findings?.length ? findings.join(', ')
  : height ? `height ${height.actual} instead of ${height.expected}`
    : share === undefined ? 'the picture' : `${(share * 100).toFixed(3)} % wrong pixels`);

/**
 * Over both themes: `wrong` or `small` by the structure, `differs` by the picture,
 * with the first `reason`. What was found outranks what is missing. `measured`
 * tells "not fully measured" from "not measured".
 */
export function statusOf(run, renderer, component, example) {
  let differs = false, measured = false;
  const reasons = {};
  let gap = !run || !KINDS.every(kind => run.stateKinds?.includes(kind));
  for (const theme of run ? THEMES : []) {
    const structure = structureOf(run, renderer, component, example, theme);
    if (structure) {
      gap ||= structure.level === 'unread';
      reasons[structure.level] ??= `${theme}, ${structure.reason}`;
    }
    const slots = slotsOf(run, renderer, component, example, theme);
    const off = Object.keys(slots).sort(bySlot).find(slot => slots[slot].differs);
    if (off) reasons.differs ??= `${theme}, ${off}: ${pictureReason(slots[off])}`;
    // An entry that only the other renderer has is missing here.
    const others = RENDERERS.flatMap(other => Object.keys(slotsOf(run, other, component, example, theme)));
    gap ||= !slots.rest || others.some(slot => (slot === 'rest' || slot.includes('-')) && !slots[slot]);
    for (const result of Object.values(slots)) {
      if (result.status === 'measured') { measured = true; differs ||= result.differs; }
      else if (result.status !== 'not-applicable') gap = true;
    }
  }
  const status = reasons.wrong ? 'wrong' : differs ? 'differs' : reasons.small ? 'small' : gap ? 'unmeasured' : 'matches';
  const reason = reasons[status === 'unmeasured' ? 'unread' : status];
  return { status, measured, ...(reason && { reason }) };
}

export const statusWords = ({ status, measured }) => (status === 'unmeasured' ? (measured ? 'not fully measured' : 'not measured')
  : status === 'small' ? 'small difference' : status);

// ---- stand-ins (#1367) ----

/**
 * What an example shows in place of the reference's component on one renderer:
 * `[{ part, shown, missing }]`. The list is `viewer-stand-ins.json`; the tests in
 * `src/viewer_stand_ins.rs` compare it with what the examples mount.
 */
export const standInsOf = (standIns, renderer, component, example) =>
  (standIns.examples[`${component}/${example}`] ?? []).filter(entry => entry.renderers.includes(renderer));

/** Refuses a list of another shape: without it a stand-in could show as a match. */
export function standInsData(file) {
  const text = value => typeof value === 'string' && value.trim() !== '';
  const whole = isObject(file?.examples) && Object.entries(file.examples).every(([key, entries]) => key.split('/').length === 2
    && key.split('/').every(part => ID.test(part)) && Array.isArray(entries) && entries.length
    && entries.every(entry => isObject(entry) && text(entry.part) && text(entry.shown) && text(entry.missing)
      && Array.isArray(entry.renderers) && entry.renderers.length && entry.renderers.every(renderer => RENDERERS.includes(renderer))));
  if (!whole) throw Error('viewer-stand-ins.json does not have the expected shape');
  return file;
}

/** `statusOf`, except that a stand-in is never a match, whatever its picture. */
export function shownStatus(run, standIns, renderer, component, example) {
  const picture = statusOf(run, renderer, component, example);
  const entries = standInsOf(standIns, renderer, component, example);
  return { ...picture, ...(entries.length && { status: 'stand-in' }), entries };
}

/** The revision of the build that a run measured, or of the checkout when that is not known. */
export const revisionOf = run => run.revision?.build ?? run.revision;

/** Whether a result is from another revision or other sources than the running build. */
export function isOlder(run, stamp) {
  const source = stamp?.source;
  const revision = revisionOf(run);
  if (source?.head && revision?.head !== source.head) return true;
  if (run.source && source?.digest) return run.source !== source.digest;
  const clean = [source?.production, source?.fixture, source?.workspace].every(part => part?.dirty === false);
  return !(clean && source.head && revision?.head === source.head && revision.dirty === false);
}

const isObject = value => Boolean(value) && typeof value === 'object' && !Array.isArray(value);
const isRun = run => isObject(run) && isObject(run.registered) && isObject(run.summary) && Array.isArray(run.summary.themes)
  && isObject(run.summary.components) && isObject(run.summary.sampled) && Object.values(run.summary.sampled).every(states => typeof states === 'string')
  && Array.isArray(run.stateKinds)
  && RENDERERS.every(r => Array.isArray(run.summary.differing?.[r]) && Array.isArray(run.summary.missing?.[r]))
  && [run.entries, run.structure].every(lines => lines === undefined || isObject(lines));
const runsOf = file => Object.entries(isObject(file?.runs) ? file.runs : {}).filter(([, run]) => isRun(run));

/** The loaded files, with whatever has the wrong shape left out. */
export function resultsData({ summary, index, lock, stamp } = {}, platform = null) {
  return {
    committed: runsOf(summary),
    local: runsOf(index).filter(([key, run]) => typeof run.id === 'string' && (key === 'full' || key === run.example)),
    lock: Array.isArray(lock?.protected) ? lock : null,
    stamp: isObject(stamp) ? stamp : null,
    platform,
  };
}

const KIND_ORDER = { hardware: 0, software: 1, unknown: 2 };

/** The one run that speaks for an example, or null. */
export function pickRun({ committed, local, stamp, platform }, component, example) {
  const candidates = [...local.map(([key, run]) => ({ key, run, local: true })), ...committed.map(([key, run]) => ({ key, run, local: false }))]
    .filter(({ run }) => covers(run, component, example))
    .map(item => ({ ...item, older: isOlder(item.run, stamp) }));
  const day = ({ run }) => String(run.at ?? run.date ?? '').slice(0, 10);
  return candidates.sort((a, b) => a.older - b.older
    || day(b).localeCompare(day(a))
    || b.local - a.local
    || String(b.run.at ?? '').localeCompare(String(a.run.at ?? ''))
    || (b.run.platform === platform) - (a.run.platform === platform)
    || KIND_ORDER[adapterKind(a.run.adapter)] - KIND_ORDER[adapterKind(b.run.adapter)]
    || a.key.localeCompare(b.key))[0] ?? null;
}

/** `n` protected entries of `m` on one renderer; `m` is null without a result to count. */
export function protectedOf(lock, run, renderer, component, example) {
  const prefix = `${renderer}/${component}/${example}/`;
  const listed = (lock?.protected ?? []).filter(key => String(key).startsWith(prefix)).map(key => key.slice(prefix.length));
  if (!run) return { n: listed.length, m: null, listed };
  const all = new Set(listed);
  for (const theme of THEMES) {
    for (const other of RENDERERS) {
      for (const slot of Object.keys(slotsOf(run, other, component, example, theme))) {
        if (slot === 'rest' || slot.includes('-')) all.add(`${theme}/${slot}`);
      }
    }
  }
  return { n: listed.length, m: all.size, listed };
}

export function countsOf(data, standIns, component, ids) {
  return Object.fromEntries(RENDERERS.map(renderer => {
    const statuses = ids.map(id => shownStatus(pickRun(data, component, id)?.run, standIns, renderer, component, id).status);
    return [renderer, {
      matches: statuses.filter(s => s === 'matches').length,
      standIns: statuses.filter(s => s === 'stand-in').length,
      unmeasured: statuses.filter(s => s === 'unmeasured').length,
      total: ids.length,
    }];
  }));
}

// ---- the page ----

/** Every file is optional: without it, results are "not measured". */
export async function loadResults() {
  const optional = async file => {
    try {
      const response = await fetch(new URL(file, import.meta.url), { cache: 'no-store' });
      return response.ok ? await response.json() : null;
    } catch {
      return null;
    }
  };
  const [summary, lock, stamp, index] = await Promise.all(['./viewer-comparison.json', './viewer-lock.json', './pkg/build-stamp.json',
    './dist/viewer-comparison/index.json'].map(optional));
  const agent = navigator.userAgent;
  const platform = /Mac/.test(agent) ? 'darwin' : /Windows/.test(agent) ? 'win32' : /Linux/.test(agent) ? 'linux' : null;
  return resultsData({ summary, lock, stamp, index }, platform);
}

const ICONS = { matches: 'check', small: 'approximately', differs: 'not-equal', wrong: 'cross', unmeasured: 'dash', 'stand-in': 'swap' };
const THEME_NAMES = { light: 'Light', dark: 'Dark' };

function element(tag, className, ...children) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...children);
  return node;
}

const short = head => (typeof head === 'string' ? head.slice(0, 9) : 'an unknown revision');
const slotName = slot => (slot === 'rest' ? 'at rest' : slot.replace(/-(\d+)$/, (_, n) => ` ${Number(n) + 1}`));
const command = (component, example) => `node examples/shadcn-parity/compare-viewer.mjs --example ${component}/${example}`;

function summaryOf(data, standIns, component, example) {
  const picked = pickRun(data, component, example);
  return {
    picked,
    sides: RENDERERS.map(renderer => ({
      renderer,
      ...shownStatus(picked?.run, standIns, renderer, component, example),
      lock: protectedOf(data.lock, picked?.run, renderer, component, example),
    })),
  };
}

const entriesWord = ({ n, m }) => (m === null ? `${n} ${n === 1 ? 'entry' : 'entries'}` : `${n} of ${m} entries`);

/** Why there is no picture, with the command that makes one. */
function noPicture(why, component, example) {
  const code = element('code', '', command(component, example));
  return element('div', 'result-none', element('p', '', why), element('div', 'result-command', code, copyButton('the command', code.textContent, code)));
}

function figure(caption, alt, src, pane) {
  const image = element('img');
  image.alt = alt;
  image.src = src;
  const frame = element('div', 'result-crop', image);
  const { index, width, height } = pane;
  frame.style.aspectRatio = `${width} / ${height}`;
  frame.style.maxWidth = `${width}px`;
  // Without an index the file is the picture; else one pane of the three in it, 6px apart.
  if (index !== undefined) {
    frame.classList.add('result-pane');
    image.style.width = `${(3 * width + 12) / width * 100}%`;
    image.style.marginLeft = `${-index * (width + 6) / width * 100}%`;
  }
  return element('figure', '', element('figcaption', '', caption), frame);
}

function pictures({ picked, component, example, theme, slot, renderer, result, name }) {
  const none = why => noPicture(why, component, example);
  if (result?.status === 'not-applicable') return element('div', 'result-none', element('p', '', `${noReaction(slot)}, so there is no picture.`));
  if (result?.status !== 'measured') return none('Not measured, so there is no picture.');
  if (!picked.local) return none('There is no local run for this result, so there is no picture.');
  const key = `${component}/${example}-${theme}${slot === 'rest' ? '' : `-${slot}`}`;
  const size = picked.run.pictures?.[key];
  if (!Array.isArray(size) || !size.every(n => Number.isFinite(n) && n > 0) || ![component, example, slot, picked.run.id].every(part => ID.test(part))) {
    return none('This run saved no picture of it.');
  }
  const [width, height] = size;
  const folder = picked.key === 'full' ? '' : `examples/${component}/${example}/`;
  const file = suffix => new URL(`./dist/viewer-comparison/${folder}images/${picked.run.id}/${component}/${key.split('/')[1]}${suffix}.png`, import.meta.url).href;
  const what = `${name}, ${theme}, ${slotName(slot)}`;
  const figures = [
    figure('Reference', `Reference: ${what}`, file(''), { index: 0, width, height }),
    figure(`Mik/ui ${PANE_NAMES[renderer]}`, `Mik/ui ${PANE_NAMES[renderer]}: ${what}`, file(''), { index: RENDERERS.indexOf(renderer) + 1, width, height }),
  ];
  if (picked.run.differences?.[key]?.includes(renderer)) {
    figures.push(figure('Difference', `Difference of ${PANE_NAMES[renderer]} from the reference: ${what}`, file(`-${renderer}-diff`), { width, height }));
  }
  const row = element('div', 'result-pictures', ...figures);
  for (const image of row.querySelectorAll('img')) {
    image.addEventListener('error', () => row.replaceWith(none('The picture could not be loaded.')), { once: true });
  }
  return row;
}

/** For opening, only the reference was tried. */
const noReaction = slot => (slot.startsWith('open') ? 'Nothing opens in the reference' : 'Neither side reacts');

function numbers(run, slot, result, isProtected) {
  const lines = [];
  if (!result) lines.push('No result in this run.');
  else if (result.status === 'not-applicable') lines.push(`${noReaction(slot)}.`);
  else if (result.status !== 'measured') lines.push(`Reason: ${result.reason ?? 'not kept'}`);
  else {
    const limit = run.thresholds?.[slot === 'rest' ? 'rowShare' : 'stateShare'];
    if (result.share === undefined) lines.push('Numbers not kept.');
    else lines.push(`Wrong pixels: ${(result.share * 100).toFixed(3)} %${limit === undefined ? '' : ` (limit ${+(limit * 100).toFixed(3)} %)`}`);
    if (result.findings?.length) lines.push(`Findings: ${result.findings.join(', ')}`);
    if (result.height) lines.push(`Height: expected ${result.height.expected} px, got ${result.height.actual} px`);
  }
  if (isProtected) lines.push('Protected.');
  return element('ul', 'result-numbers', ...lines.map(line => element('li', '', line)));
}

const resultWord = (result, slot, standIn) => (result?.status === 'measured' ? (result.differs ? 'differs' : standIn ? 'same picture' : 'matches')
  : result?.status === 'not-applicable' ? (slot.startsWith('open') ? 'not tried' : 'neither side reacts') : 'not measured');

function provenance(data, { picked, sides }, component) {
  const lines = [];
  if (picked) {
    const { run, older } = picked;
    const revision = revisionOf(run);
    const gpu = [run.adapter?.vendor, run.adapter?.architecture, run.adapter?.device, run.adapter?.description].filter(Boolean).join(' ');
    const facts = [
      ['Revision', short(revision?.head) + (revision?.dirty ? ' with uncommitted changes' : '')],
      ['Date', run.date ?? 'unknown'],
      ['Browser', run.browser ?? 'unknown'],
      ['Graphics adapter', `${gpu || 'not reported'} (${adapterKind(run.adapter)})`],
      ['From', picked.local ? 'local run' : 'committed summary'],
    ];
    lines.push(element('dl', '', ...facts.flatMap(([term, value]) => [element('dt', '', term), element('dd', '', String(value))])));
    if (older) {
      const build = data.stamp?.source?.head;
      lines.push(element('p', 'result-older', `Older result: it is from ${short(revision?.head)}, the running build is from ${short(build)}`
        + `${build && build === revision?.head ? ', and one of them has other or uncommitted sources' : ''}.`));
    }
    const own = list => (Array.isArray(list) ? list.filter(line => String(line).startsWith(`${component} `)) : []);
    if (own(run.unstable).length) lines.push(element('p', 'result-note', `A pane of this component never held still: ${own(run.unstable).join(', ')}.`));
    if (own(run.brokenImages).length) lines.push(element('p', 'result-note', `A pane of this component had images that did not load: ${own(run.brokenImages).join(', ')}.`));
    const left = KINDS.filter(kind => !run.stateKinds?.includes(kind));
    if (left.length) lines.push(element('p', 'result-note', `This run did not include these states: ${left.join(', ')}.`));
  } else lines.push(element('p', '', 'No run has a result for this example.'));
  const listed = sides.filter(side => side.lock.n);
  if (listed.length) {
    lines.push(element('p', '', `Protected by viewer-lock.json (${data.lock.adapter ?? 'unknown adapter'}): `
      + `${listed.map(side => `${PANE_NAMES[side.renderer]} ${entriesWord(side.lock)}`).join(', ')}.`));
  }
  return lines;
}

function sections(data, { picked, sides }, component, example, name) {
  const all = [];
  for (const theme of THEMES) {
    const results = picked ? RENDERERS.map(renderer => slotsOf(picked.run, renderer, component, example, theme)) : [{}, {}];
    // At rest is listed even without a result.
    const slots = [...new Set(['rest', ...results.flatMap(Object.keys)])].sort(bySlot);
    for (const slot of slots) {
      // A whole kind that one renderer lacks stands for its numbered entries there.
      const found = results.map(map => map[slot] ?? map[slot.split('-')[0]]);
      all.push({ theme, slot, found });
    }
  }
  const first = Math.max(0, all.findIndex(({ found }) => found.some(result => result?.differs)));
  return all.map(({ theme, slot, found }, index) => {
    const title = `${THEME_NAMES[theme]} · ${slotName(slot)}`;
    const summary = element('summary', '', element('span', 'result-title', title),
      element('span', 'result-short', RENDERERS.map((renderer, i) => `${PANE_NAMES[renderer]} ${resultWord(found[i], slot, sides[i].entries.length)}`).join(', ')));
    const details = element('details', '', summary);
    details.dataset.entry = `${theme}/${slot}`;
    const fill = () => {
      if (details.childElementCount > 1) return;
      details.append(...RENDERERS.map((renderer, i) => {
        const result = found[i];
        const isProtected = sides[i].lock.listed.includes(`${theme}/${slot}`);
        const side = element('div', 'result-side', element('h3', '', `${PANE_NAMES[renderer]}: ${resultWord(result, slot, sides[i].entries.length)}`),
          numbers(picked?.run, slot, result, isProtected),
          picked ? pictures({ picked, component, example, theme, slot, renderer, result, name })
            : noPicture('There is no local run for this example, so there is no picture.', component, example));
        side.dataset.renderer = renderer;
        return side;
      }));
    };
    details.addEventListener('toggle', () => { if (details.open) fill(); });
    if (index === first) {
      details.open = true;
      fill();
    }
    return details;
  });
}

/** Which component is missing, and what is shown instead. */
function standInNotes(sides) {
  const notes = new Map();
  for (const { renderer, entries } of sides) {
    for (const { part, shown, missing } of entries) {
      const text = `${shown} in place of ${part}. Missing: ${missing}`;
      notes.set(text, [...notes.get(text) ?? [], PANE_NAMES[renderer]]);
    }
  }
  if (!notes.size) return [];
  const list = element('ul', '', ...[...notes].map(([text, names]) => element('li', '', `${names.join(' and ')}: ${text}`)));
  return [element('div', 'result-stand-ins', element('h3', '', 'Stand-in'), list,
    element('p', '', 'The numbers below compare pictures only. They never make a stand-in a match.'))];
}

/** The first reason of each renderer that has one, for a run that read the structure. */
const reasonNotes = ({ picked, sides }) => (picked?.run.structure ? sides.filter(side => side.reason)
  .map(side => element('p', 'result-reason', `${PANE_NAMES[side.renderer]}, ${statusWords(side)}: ${side.reason}`)) : []);

/** The row buttons, the component's counts and the panel they open. */
export function resultsView(data, standIns) {
  const dialog = document.querySelector('#result-dialog');
  const title = dialog.querySelector('h2');
  const verdict = dialog.querySelector('header p');
  const body = dialog.querySelector('.result-body');
  let opener;
  dialog.addEventListener('click', event => {
    if (event.target === dialog) dialog.close();
  });
  dialog.addEventListener('close', () => opener?.focus({ preventScroll: true }));

  function show(button, component, example, name) {
    const summary = summaryOf(data, standIns, component, example);
    opener = button;
    title.textContent = name;
    verdict.textContent = summary.sides.map(side => `${PANE_NAMES[side.renderer]}: ${statusWords(side)}`).join(' · ');
    body.replaceChildren(...reasonNotes(summary), ...standInNotes(summary.sides), ...provenance(data, summary, component), ...sections(data, summary, component, example, name));
    dialog.showModal();
    body.scrollTop = 0;
  }

  return {
    button(component, example, name) {
      const { picked, sides } = summaryOf(data, standIns, component, example);
      const listed = sides.reduce((sum, side) => sum + side.lock.n, 0);
      const of = picked && sides.reduce((sum, side) => sum + side.lock.m, 0);
      const label = [
        `Result of ${name}: ${sides.map(side => `${PANE_NAMES[side.renderer]} ${statusWords(side)}`).join(', ')}`,
        listed && `protected ${entriesWord({ n: listed, m: of })}`,
      ].filter(Boolean).join(', ') + (picked?.older ? ' (older result)' : '');
      const button = element('button', 'icon-button show-result', ...sides.map(side => {
        const mark = element('span', 'result-mark', icon(ICONS[side.status]));
        mark.dataset.renderer = side.renderer;
        mark.dataset.status = side.status;
        return mark;
      }));
      button.type = 'button';
      button.dataset.result = `${component}/${example}`;
      if (listed) button.dataset.protected = '';
      button.setAttribute('aria-label', label);
      button.dataset.tooltip = label;
      button.setAttribute('aria-haspopup', 'dialog');
      button.addEventListener('click', () => show(button, component, example, name));
      return button;
    },
    counts(component, ids) {
      if (!ids.length) return null;
      const counts = countsOf(data, standIns, component, ids);
      return element('span', 'result-counts', ...RENDERERS.map(renderer => {
        const { matches, standIns: replaced, unmeasured, total } = counts[renderer];
        const line = element('span', '', `${PANE_NAMES[renderer]} ${matches} of ${total} match`);
        if (replaced) line.append(', ', element('span', 'result-gap', `${replaced} stand-in${replaced === 1 ? '' : 's'}`));
        if (unmeasured) line.append(', ', element('span', 'result-gap', `${unmeasured} not measured`));
        line.dataset.renderer = renderer;
        return line;
      }));
    },
  };
}
