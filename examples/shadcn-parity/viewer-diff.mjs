// #1303: the rules of the viewer comparison, without a browser. Images are
// `{ width, height, channels, data }` with `data` a flat 8-bit buffer. Every
// comparison answers `measured` or `not-measured` (with a reason): missing data
// is never "equal".
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { deflateSync } from 'node:zlib';
import { chunk } from './png-fixture.mjs';
import { documented } from './viewer.mjs';
import { adapterKind, entriesOf, PANE_NAMES, RENDERERS } from './viewer-results.mjs';
import { structureEntries, verdictSection } from './viewer-verdicts.mjs';

export { adapterKind, PANE_NAMES, RENDERERS };

export const THRESHOLDS = {
  wrong: 40, // luminance difference above which a pixel is wrong
  changed: 3, // ... above which a state changed a pixel (a dark outline Button changes by 7 or 8)
  titlePx: 24, // the viewer's title space at the top of a row
  rowShare: 0.002,
  stateShare: 0.002,
  reactionPx: 6,
  openPx: 200,
  extentLow: 0.4,
  extentHigh: 2.5,
  blurReference: 0.75,
  blurMargin: 0.2,
};
/** The pane width of a recorded run: CI compares at this one. */
export const WIDTH = 640;

/** The viewer's own rows: `documented` plus `viewer-<component>-rows.json`. */
export function loadRows(directory, components = documented) {
  return components.flatMap(component => JSON.parse(readFileSync(join(directory, `viewer-${component}-rows.json`), 'utf8'))
    .map(({ id, height }) => ({ component, id, height })));
}

/** The largest texture that every WebGPU adapter supports: `maxTextureDimension2D` by default. */
export const MAX_PANE_HEIGHT = 8192;

/** Consecutive rows that fit in one pane. A taller row is alone in its batch. */
export function batchRows(rows, limit = MAX_PANE_HEIGHT) {
  const batches = [];
  let height = Infinity;
  for (const row of rows) {
    if (height + row.height > limit) {
      batches.push([]);
      height = 0;
    }
    batches.at(-1).push(row);
    height += row.height;
  }
  return batches;
}

/** The reason when the canvas pane's pixels did not arrive. */
export const UNREAD = 'canvas not read in time';

export const notMeasured = reason => ({ status: 'not-measured', reason });

/** PIL's convert('L') of the absolute difference. */
function lumDiff(a, i, b, j) {
  return (Math.abs(a[i] - b[j]) * 19595 + Math.abs(a[i + 1] - b[j + 1]) * 38470 + Math.abs(a[i + 2] - b[j + 2]) * 7471 + 32768) >> 16;
}

/** One byte per pixel: 1 where the two images differ by more than `threshold`. */
function mask(a, b, threshold) {
  const out = new Uint8Array(a.width * a.height);
  for (let p = 0, i = 0, j = 0; p < out.length; p++, i += a.channels, j += b.channels) {
    out[p] = lumDiff(a.data, i, b.data, j) > threshold ? 1 : 0;
  }
  return out;
}

const count = values => values.reduce((sum, v) => sum + v, 0);
const sized = images => {
  const [first] = images;
  if (images.some(image => !image?.data)) return 'missing image';
  if (images.some(image => image.width !== first.width || image.height !== first.height)) return 'image sizes differ';
  if (!first.width || !first.height) return 'empty image';
  return null;
};

export function crop(image, x, y, width, height) {
  if (!image || x < 0 || y < 0 || width <= 0 || height <= 0 || x + width > image.width || y + height > image.height) return null;
  const { channels } = image;
  const data = Buffer.alloc(width * height * channels);
  for (let row = 0; row < height; row++) {
    const from = ((y + row) * image.width + x) * channels;
    data.set(image.data.subarray(from, from + width * channels), row * width * channels);
  }
  return { width, height, channels, data };
}

/**
 * `over`, whose alpha is straight as in a PNG, laid on `under`: what a person sees
 * where `over` was captured without what is behind it. Without a fourth channel it
 * is opaque.
 */
export function layOver(under, over) {
  if (under.width !== over.width || under.height !== over.height) throw new Error('the two captures differ in size');
  const data = Buffer.from(under.data);
  for (let i = 0, j = 0; i < data.length; i += under.channels, j += over.channels) {
    const alpha = over.channels === 4 ? over.data[j + 3] : 255;
    if (!alpha) continue;
    for (let c = 0; c < 3; c++) data[i + c] = Math.round((over.data[j + c] * alpha + data[i + c] * (255 - alpha)) / 255);
  }
  return { width: under.width, height: under.height, channels: under.channels, data };
}

export function isOneColour({ data, channels }) {
  for (let i = channels; i < data.length; i++) if (data[i] !== data[i % channels]) return false;
  return true;
}

/** The wrong pixels of a row at rest: none in the title space. */
function wrongAtRest(reference, pane) {
  return mask(reference, pane, THRESHOLDS.wrong).fill(0, 0, THRESHOLDS.titlePx * reference.width);
}

/**
 * The pixels of a state that are wrong and were not at rest, within `box`: the
 * whole region, or for `open` around what changed on either side.
 */
function wrongInState(kind, reference, pane) {
  let images = [reference.rest, reference.state, pane.rest, pane.state];
  let box = { x: 0, y: 0, width: images[0].width, height: images[0].height };
  if (kind === 'open') {
    box = boundingBox([mask(images[0], images[1], THRESHOLDS.changed), mask(images[2], images[3], THRESHOLDS.changed)], box.width);
    images = images.map(image => crop(image, box.x, box.y, box.width, box.height));
  }
  const atRest = mask(images[0], images[2], THRESHOLDS.wrong);
  const newly = mask(images[1], images[3], THRESHOLDS.wrong);
  for (let p = 0; p < newly.length; p++) newly[p] &= atRest[p] ^ 1;
  return { box, images, newly };
}

const MARK = [230, 0, 110];

/**
 * The pixels that a result counts, over a faded grey reference. `reference` and
 * `pane` are as for `compareRest` (`kind` is `rest`) or `compareState`.
 */
export function differenceImage(kind, reference, pane) {
  const base = kind === 'rest' ? reference : reference.state;
  const { box, newly } = kind === 'rest'
    ? { box: { x: 0, y: 0, width: base.width, height: base.height }, newly: wrongAtRest(reference, pane) }
    : wrongInState(kind, reference, pane);
  const data = Buffer.alloc(base.width * base.height * 3);
  for (let p = 0; p < base.width * base.height; p++) {
    const i = p * base.channels;
    const grey = 255 - Math.round((255 - ((base.data[i] * 19595 + base.data[i + 1] * 38470 + base.data[i + 2] * 7471 + 32768) >> 16)) * 0.35);
    data.fill(grey, p * 3, p * 3 + 3);
  }
  for (let p = 0; p < newly.length; p++) {
    if (newly[p]) data.set(MARK, ((box.y + Math.floor(p / box.width)) * base.width + box.x + p % box.width) * 3);
  }
  return { width: base.width, height: base.height, channels: 3, data };
}

/** A row at rest: the share of wrong pixels below the title space, over the full row. */
export function compareRest(reference, pane) {
  const problem = sized([reference, pane]);
  if (problem) return notMeasured(problem);
  const share = count(wrongAtRest(reference, pane)) / (reference.width * reference.height);
  return { status: 'measured', differs: share > THRESHOLDS.rowShare, share };
}

/** A thin horizontal line carries most of what changed. */
export function hasUnderline(changed, width, height) {
  let total = 0;
  const lines = [];
  for (let y = 0; y < height; y++) {
    const n = count(changed.subarray(y * width, (y + 1) * width));
    total += n;
    if (n > 0.3 * width) lines.push(n);
  }
  return lines.length > 0 && lines.length <= 3 && count(lines) > 0.6 * total && Math.max(...lines) > 0.25 * width;
}

/** The bounding box of the set pixels of any of the masks. */
function boundingBox(masks, width) {
  let left = Infinity, top = Infinity, right = -1, bottom = -1;
  for (const m of masks) {
    for (let p = 0; p < m.length; p++) {
      if (!m[p]) continue;
      const x = p % width, y = (p - x) / width;
      left = Math.min(left, x); right = Math.max(right, x);
      top = Math.min(top, y); bottom = Math.max(bottom, y);
    }
  }
  return right < 0 ? null : { x: left, y: top, width: right - left + 1, height: bottom - top + 1 };
}

/** Whether opening a control changed more than the control itself (it is hovered and pressed). */
export function openedOutside(rest, state, control) {
  const changed = mask(rest, state, THRESHOLDS.changed);
  const left = control.x - 10, right = control.x + control.width + 10, top = control.y - 10, bottom = control.y + control.height + 10;
  let n = 0;
  for (let p = 0; p < changed.length; p++) {
    if (!changed[p]) continue;
    const x = p % rest.width, y = (p - x) / rest.width;
    if (x < left || x >= right || y < top || y >= bottom) n++;
  }
  return n >= THRESHOLDS.openPx;
}

/** Horizontal edge energy outside `box` (all of the image without one). */
function edgeEnergy({ width, height, channels, data }, box) {
  let sum = 0;
  for (let y = 0; y < height; y++) {
    let previous = null;
    for (let x = 0; x < width; x++) {
      if (box && x >= box.x && x < box.x + box.width && y >= box.y && y < box.y + box.height) { previous = null; continue; }
      const i = (y * width + x) * channels;
      const l = (data[i] * 19595 + data[i + 1] * 38470 + data[i + 2] * 7471 + 32768) >> 16;
      if (previous !== null) sum += Math.abs(l - previous);
      previous = l;
    }
  }
  return sum;
}

/**
 * One state of one control. `reference` and `pane` are `{ rest, state }`, each
 * the region around that side's own control (hover, focus) or the whole pane
 * (open). `popup` is the reference's popup box, for the backdrop blur rule.
 */
export function compareState(kind, reference, pane, popup = null) {
  let images = [reference?.rest, reference?.state, pane?.rest, pane?.state];
  const problem = sized(images);
  if (problem) return notMeasured(problem);
  const changed = [mask(images[0], images[1], THRESHOLDS.changed), mask(images[2], images[3], THRESHOLDS.changed)];
  const [refChanged, paneChanged] = changed.map(count);
  const min = kind === 'open' ? THRESHOLDS.openPx : THRESHOLDS.reactionPx;
  const refReacts = refChanged >= min, paneReacts = paneChanged >= min;
  // Nothing to compare when the reference does not react (and, outside open, nor does the pane).
  if (!refReacts && (kind === 'open' || !paneReacts)) return { status: 'not-applicable' };

  const findings = [];
  if (refReacts && !paneReacts) findings.push('no reaction');
  else if (!refReacts) findings.push('extra reaction');
  else {
    const ratio = paneChanged / refChanged;
    if (ratio < THRESHOLDS.extentLow || ratio > THRESHOLDS.extentHigh) findings.push('reaction extent');
  }

  const whole = images;
  const { box, images: within, newly } = wrongInState(kind, reference, pane);
  if (kind === 'hover') {
    const own = [mask(within[0], within[1], THRESHOLDS.changed), mask(within[2], within[3], THRESHOLDS.changed)];
    if (hasUnderline(own[0], box.width, box.height) && !hasUnderline(own[1], box.width, box.height)) findings.push('hover underline missing');
  }
  const share = count(newly) / (box.width * box.height);
  if (share > THRESHOLDS.stateShare) findings.push('drawn differently');

  if (kind === 'open') {
    const outside = popup && { x: popup.x - 30, y: popup.y - 30, width: popup.width + 60, height: popup.height + 60 };
    const [refRest, refOpen, paneRest, paneOpen] = whole.map(image => edgeEnergy(image, outside));
    if (refRest && paneRest && refOpen / refRest < THRESHOLDS.blurReference
        && paneOpen / paneRest - refOpen / refRest > THRESHOLDS.blurMargin) findings.push('backdrop blur missing');
  }
  return { status: 'measured', differs: findings.length > 0, share, findings };
}

export function runKey(run) {
  const kind = adapterKind(run.adapter);
  return kind === 'unknown' ? null : `${run.platform}-${kind}`;
}

const keyOf = ({ component, example, theme, state, n }) => `${component}/${example}/${theme}${state ? `/${state}-${n}` : ''}`;
const sorted = sets => Object.fromEntries(RENDERERS.map(renderer => [renderer, [...sets[renderer]].sort()]));

export function summarise(run) {
  const components = {};
  const differing = { dom: new Set(), webgpu: new Set() };
  const unmeasured = {};
  const missing = { dom: new Set(), webgpu: new Set() };
  const notApplicable = { dom: 0, webgpu: 0 };
  const sampled = {};
  const empty = () => ({ measured: {}, differs: {}, states: { measured: 0, differs: 0 }, worst: null });
  for (const [name, ids] of Object.entries(run.registered)) {
    components[name] = { registered: ids.length, dom: empty(), webgpu: empty() };
    for (const renderer of RENDERERS) {
      for (const theme of run.themes) components[name][renderer].measured[theme] = components[name][renderer].differs[theme] = 0;
    }
  }
  for (const [list, isState] of [[run.rows, false], [run.states, true]]) {
    for (const { component, example, theme, renderer, state, n, examples, result } of list) {
      if (isState && example !== '*') (sampled[`${component}/${example}/${theme}`] ??= new Set()).add(`${state}-${n}`);
      if (result.status === 'not-measured') {
        const reason = `${PANE_NAMES[renderer]} ${isState ? 'states' : 'rows'}: ${result.reason}`;
        unmeasured[reason] = (unmeasured[reason] ?? 0) + 1;
        // Example "*": no control of that state was reached in the whole pane, which
        // holds only `examples` when the component is compared in batches.
        if (example === '*') {
          for (const id of examples ?? ['*']) {
            for (const kind of state.split('+')) missing[renderer].add(`${component}/${id}/${theme}/${kind}`);
          }
        } else missing[renderer].add(keyOf({ component, example, theme, state, n }));
        continue;
      }
      if (result.status !== 'measured') {
        notApplicable[renderer]++;
        continue;
      }
      const cell = components[component][renderer];
      if (result.differs) differing[renderer].add(keyOf({ component, example, theme, state, n }));
      if (isState) {
        cell.states.measured++;
        cell.states.differs += result.differs ? 1 : 0;
        continue;
      }
      cell.measured[theme]++;
      if (!result.differs) continue;
      cell.differs[theme]++;
      if (!cell.worst || result.share > cell.worst.share) cell.worst = { share: result.share, id: example, theme };
    }
  }
  return {
    themes: run.themes,
    components,
    differing: sorted(differing),
    missing: sorted(missing),
    // The states looked for: one that is in neither list of a run was never sampled in it.
    sampled: Object.fromEntries(Object.entries(sampled).sort().map(([key, states]) => [key, [...states].sort().join(' ')])),
    notApplicable,
    notMeasured: Object.fromEntries(Object.entries(unmeasured).sort()),
  };
}

/** What is kept of a run: no images. */
export function record(run) {
  const { revision, browser, adapter, platform, date, width, thresholds, registered, stateKinds, unstable, brokenImages, source } = run;
  const structure = structureEntries(run);
  return {
    revision, browser, adapter, platform, date, width, thresholds, registered, stateKinds, unstable, brokenImages, source,
    summary: summarise(run), entries: entriesOf(run), ...(structure && { structure }),
  };
}

const NEVER_MEASURED = [
  'motion and transitions (animations are held still)',
  'the pressed state',
  'controls beyond those sampled per example (hover on two of different kind, focus and open on the first)',
  "opening, and mostly focus, of the component in an RTL example: the first control there is the example's language picker, so that is what is driven",
  'opening a disclosure that starts open: its first trigger closes it instead',
  'a small popup that is missing where the hover of its trigger alone changes about as many pixels',
  'other pane widths',
  'right-to-left beyond the RTL examples',
  'differences below the threshold: a small example in a tall row can stay under 0.2 %, so "does not differ" is not "identical"',
  'anything the page draws over the canvas: the canvas is read from its render attachment',
];

const comparable = (a, b) => a.platform === b.platform && a.width === b.width
  && adapterKind(a.adapter) !== 'unknown' && adapterKind(a.adapter) === adapterKind(b.adapter)
  && JSON.stringify(a.thresholds) === JSON.stringify(b.thresholds);

/** Whether a run had an answer for one result ("neither side reacts" is one). */
function answered({ registered, summary }) {
  const missing = Object.fromEntries(RENDERERS.map(renderer => [renderer, new Set(summary.missing[renderer])]));
  return (renderer, key) => {
    const [component, example, theme, state] = key.split('/');
    return Boolean(registered[component]?.includes(example)) && summary.themes.includes(theme) && !missing[renderer].has(key)
      && (!state || Boolean(summary.sampled[`${component}/${example}/${theme}`]?.split(' ').includes(state)));
  };
}

/** Changes in count, over the results that both runs have an answer for. */
function changes(current, base) {
  const inCurrent = answered(current), inBase = answered(base);
  return (component, renderer, theme) => {
    const wanted = key => {
      const [name, , itsTheme, state] = key.split('/');
      return name === component && (theme ? !state && itsTheme === theme : Boolean(state));
    };
    const count = (run, other) => run.summary.differing[renderer].filter(key => wanted(key) && other(renderer, key)).length;
    return count(current, inBase) - count(base, inCurrent);
  };
}

const signed = n => (n >= 0 ? `+${n}` : `${n}`);

function tableOf(current, baseline) {
  const { themes, components, notApplicable, notMeasured: reasons } = current.summary;
  const base = baseline && comparable(current, baseline) ? baseline : null;
  const change = base && changes(current, base);
  const names = Object.keys(components);
  const value = (name, renderer, theme) => {
    const cell = components[name][renderer];
    const [n, measured] = theme ? [cell.differs[theme], cell.measured[theme]] : [cell.states.differs, cell.states.measured];
    return { n, measured, delta: change ? change(name, renderer, theme) : null };
  };
  const show = ({ n, delta }, suffix = '') => `${n}${suffix}${delta === null ? '' : ` (${signed(delta)})`}`;
  const sum = cells => ({
    n: cells.reduce((s, c) => s + c.n, 0),
    measured: cells.reduce((s, c) => s + c.measured, 0),
    delta: change ? cells.reduce((s, c) => s + c.delta, 0) : null,
  });
  const columns = RENDERERS.map(renderer => ({
    renderer,
    themes: themes.map(theme => names.map(name => value(name, renderer, theme))),
    states: names.map(name => value(name, renderer)),
  }));
  const measured = (name, renderer) => themes.reduce((s, theme) => s + components[name][renderer].measured[theme], 0);
  const worst = w => (w ? `${(w.share * 100).toFixed(1)} % ${w.id} (${w.theme})` : '–');
  const header = ['Component', ...RENDERERS.flatMap(r => ['Measured', ...themes.map(t => `Differ ${t}`), 'States differ', 'Worst']
    .map(title => `${PANE_NAMES[r]} ${title.toLowerCase()}`))];
  const rows = names.map((name, i) => [name, ...columns.flatMap(column => [
    `${measured(name, column.renderer)}/${components[name].registered * themes.length}`,
    ...column.themes.map(cells => show(cells[i])),
    show(column.states[i], `/${column.states[i].measured}`),
    worst(components[name][column.renderer].worst),
  ])]);
  const allWorst = renderer => names.map(name => components[name][renderer].worst && { ...components[name][renderer].worst, id: `${name}/${components[name][renderer].worst.id}` })
    .filter(Boolean).sort((a, b) => b.share - a.share)[0];
  rows.push(['**Total**', ...columns.flatMap(column => {
    const states = sum(column.states);
    return [
      `${names.reduce((s, name) => s + measured(name, column.renderer), 0)}/${names.reduce((s, name) => s + components[name].registered * themes.length, 0)}`,
      ...column.themes.map(cells => show(sum(cells))),
      show(states, `/${states.measured}`),
      worst(allWorst(column.renderer)),
    ];
  })]);
  const size = run => RENDERERS.reduce((s, renderer) => s + run.summary.missing[renderer].filter(key => components[key.split('/')[0]]).length, 0);
  const note = base
    ? `Changes in brackets are against the committed run at ${baseline.revision?.head?.slice(0, 9) ?? 'an unknown revision'}, over the results both runs have. Left out: ${size(current)} not measured in this run, ${size(base)} not measured in that one.`
    : 'There is no committed run on this kind of adapter; no change is shown.';
  const missing = Object.entries(reasons).map(([reason, n]) => `- ${reason}: ${n}`);
  return [
    note,
    '',
    `| ${header.join(' | ')} |`,
    `|${header.map(() => '---').join('|')}|`,
    ...rows.map(row => `| ${row.join(' | ')} |`),
    '',
    'Not measured in this run:',
    '',
    ...(missing.length ? missing : ['- nothing']),
    '',
    `Not counted, because neither side reacts (for opening: the reference does not): ${RENDERERS.map(r => `${PANE_NAMES[r]} ${notApplicable[r]}`).join(', ')} states.`,
    '',
    ...(current.unstable.length ? [`Measured, but the pane never held still: ${current.unstable.join(', ')}.`, ''] : []),
    'Never measured by this check:',
    '',
    ...NEVER_MEASURED.map(line => `- ${line}`),
    '',
  ].join('\n');
}

function revisionLine(revision) {
  return [
    `${revision?.head ?? 'unknown'}${revision?.dirty ? ' (with uncommitted changes)' : ''}`,
    revision?.merged && `a test merge of ${revision.merged[0]} into ${revision.merged[1]}`,
    revision?.mergeBase && `merge base with origin/main: ${revision.mergeBase}`,
  ].filter(Boolean).join('; ');
}

function facts({ revision, browser, adapter, platform, date, width, thresholds }) {
  const gpu = adapter ? [adapter.vendor, adapter.architecture, adapter.device, adapter.description].filter(Boolean).join(' ') : '';
  return [
    `- Revision: ${revisionLine(revision)}`,
    `- Browser: ${browser ?? 'unknown'}`,
    `- Graphics adapter: ${gpu || 'not reported'} (${adapterKind(adapter)})`,
    `- Platform: ${platform}; date: ${date}; pane width: ${width}`,
    `- Thresholds: ${Object.entries(thresholds).map(([k, v]) => `${k} ${v}`).join(', ')}`,
  ].join('\n');
}

export function renderTable(run, baseline = null) {
  const kept = record(run);
  return `# Viewer comparison\n\n${facts(run)}\n\n${tableOf(kept, baseline)}${verdictSection(kept)}`;
}

/** VIEWER-COMPARISON.md from the committed records. */
export function renderRecords({ runs }) {
  const sections = Object.keys(runs).sort().map(key => `## ${key}\n\n${facts(runs[key])}\n\n${tableOf(runs[key], null).split('\n').slice(2).join('\n')}${verdictSection(runs[key])}`);
  return `# Viewer comparison: recorded runs\n\nGenerated by \`compare-viewer.mjs --record\`; do not edit. See README.md.\n\n${sections.join('\n')}`;
}

/** Why a run may not be recorded, or null. */
export function recordRefusal(run) {
  if (run.partial?.length) return `partial run (${run.partial.join(', ')})`;
  if (run.width !== WIDTH) return `the recorded pane width is ${WIDTH}`;
  if (!runKey(run)) return 'unknown graphics adapter';
  if (run.revision?.dirty !== false) return 'uncommitted changes under crates/ or examples/shadcn-parity';
  if (run.revision.built !== true) return 'the viewer was not built from this revision; run ./build.sh';
  return null;
}

export function encodePng({ width, height, channels, data }) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  header[9] = channels === 4 ? 6 : 2;
  const stride = width * channels;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) raw.set(data.subarray(y * stride, (y + 1) * stride), y * (stride + 1) + 1);
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', header), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}

/** reference | DOM | WebGPU, a few pixels apart; a missing pane is grey. */
export function sideBySide(images, gap = 6) {
  const present = images.filter(Boolean);
  const width = Math.max(...present.map(i => i.width));
  const height = Math.max(...present.map(i => i.height));
  const total = images.length * width + (images.length - 1) * gap;
  const data = Buffer.alloc(total * height * 3, 255);
  images.forEach((image, n) => {
    const left = n * (width + gap);
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const to = (y * total + left + x) * 3;
        if (!image) { data.fill(128, to, to + 3); continue; }
        if (x >= image.width || y >= image.height) continue;
        const from = (y * image.width + x) * image.channels;
        for (let c = 0; c < 3; c++) data[to + c] = image.data[from + c];
      }
    }
  });
  return { width: total, height, channels: 3, data };
}
