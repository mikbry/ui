// The widths an example authors (`max-w-*`, `w-full max-w-*`) take effect in
// all three panes: x and width of each example's outer box, and of the parts
// that fill it, against the reference pane, in this run.
// Run `./build.sh` first. Component names as arguments limit the run; the
// minimum count and the stale entries are then not checked.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

// A part is every box inside the example with that data-slot, class or canvas
// node kind, in order. A Slider of ours is one box that is its own track.
const item = {name: 'item', slot: 'item'};
const inputGroup = {name: 'input-group', slot: 'input-group'};
const track = {name: 'track', slot: 'slider-track', own: true};
const separator = {name: 'separator', slot: 'separator', horizontal: true};
// A Date Picker's trigger: ours by its class, the reference's as the button
// that has its popup.
// Not in the `time` row, where the browser's own time field, as wide as the
// machine's clock format needs, decides what is left for it.
const trigger = {name: 'trigger', slot: 'date-picker-example', reference: 'popover-trigger'};
const examples = {
  spinner: {demo: [item], 'input-group': [inputGroup], rtl: [item]},
  slider: {demo: [track], range: [track], multiple: [track], vertical: [track], controlled: [track], disabled: [track],
    rtl: [track]},
  switch: {description: [], 'choice-card': [], invalid: [], sizes: [], rtl: []},
  skeleton: {card: [], text: [], form: [], table: []},
  separator: {demo: [separator], list: [separator], rtl: [separator]},
  accordion: {demo: [], basic: [], multiple: [], borders: [], card: [], rtl: []},
  alert: {demo: [], basic: [], destructive: [], action: [], 'custom-colors': [], rtl: []},
  'aspect-ratio': {demo: [], square: [], portrait: [], rtl: []},
  attachment: {demo: [], image: []},
  bubble: {demo: [], variants: []},
  card: {demo: [], small: [], spacing: [], 'edge-to-edge': [], rtl: []},
  checkbox: {demo: [], group: [], rtl: []},
  'code-block': {demo: [], basic: [], tabs: []},
  collapsible: {demo: [], basic: [], settings: [], 'file-tree': [], rtl: []},
  combobox: {multiple: [], rtl: []},
  'date-picker': {demo: [trigger], time: [], 'natural-language': [], rtl: [trigger]},
  'input-group': {rtl: [inputGroup]},
  select: {invalid: []},
};
// Boxes that differ for a cause other than how a width is resolved. An entry
// that no longer differs fails.
const known = [
  {component: 'slider', row: 'multiple', box: 'track', panes: ['dom', 'gpu'], widths: [640, 320],
    cause: 'there is no three-thumb Slider: one Slider per value'},
  {component: 'slider', row: 'vertical', box: 'track', panes: ['dom', 'gpu'], widths: [640, 320],
    cause: 'there is no vertical Slider: two horizontal tracks'},
  {component: 'slider', row: 'rtl', box: 'track', panes: ['dom'], widths: [640, 320],
    cause: 'the browser gives a native range a side margin, which moves it in a column'},
  {component: 'checkbox', row: 'group', box: 'outer', panes: ['dom', 'gpu'], widths: [640],
    cause: 'the example authors w-full max-w-96; the reference group is as wide as its content'},
  {component: 'code-block', row: 'demo', box: 'outer', panes: ['dom', 'gpu'], widths: [640],
    cause: 'the example authors max-w-112; the reference authors max-w-lg'},
  {component: 'collapsible', row: 'demo', box: 'outer', panes: ['dom'], widths: [640],
    cause: 'the DOM stylesheet has no rule for max-w-87'},
  {component: 'collapsible', row: 'demo', box: 'outer', panes: ['gpu'], widths: [640],
    cause: 'the example authors max-w-87, 348 px; the reference is 350 px wide'},
  {component: 'collapsible', row: 'rtl', box: 'outer', panes: ['dom'], widths: [640],
    cause: 'the DOM stylesheet has no rule for max-w-87'},
  {component: 'collapsible', row: 'rtl', box: 'outer', panes: ['gpu'], widths: [640],
    cause: 'the example authors max-w-87, 348 px; the reference is 350 px wide'},
  {component: 'input-group', row: 'rtl', box: 'outer', panes: ['dom', 'gpu'], widths: [640, 320],
    cause: 'the reference example is a w-full max-w-sm box around its centred column; ours is the column'},
  {component: 'input-group', row: 'rtl', box: 'input-group', panes: ['dom'], widths: [640, 320],
    cause: 'the column is as wide as its content: the DOM add-on has no gap or end padding at its spinner, 283 px for 295'},
  {component: 'input-group', row: 'rtl', box: 'input-group', panes: ['gpu'], widths: [640, 320],
    cause: 'the column is as wide as its content: a canvas text field counts as wide as its placeholder, 261 px for 295'},
];
const widths = [640, 320];
const pages = {reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html'};

// In the reference and DOM pages: each example's box and the boxes inside it.
function pageBoxes(reference) {
  // An element's children that have boxes: those of a `display: contents`
  // wrapper stand for it, and what is not displayed is left out.
  const boxed = element => [...element.children].filter(child => !(child instanceof SVGElement)).flatMap(child => {
    const {display} = getComputedStyle(child);
    return display === 'contents' ? boxed(child) : display === 'none' ? [] : [child];
  });
  const describe = element => {
    const {x, width, height} = element.getBoundingClientRect();
    return {slot: element.dataset.slot, class: element.getAttribute('class') ?? '',
      select: ['native-select-wrapper', 'select-trigger'].includes(element.dataset.slot), box: [x, width, height],
      // Icons are left out: a turning one's box never stops changing.
      children: boxed(element).map(describe)};
  };
  if (reference) {
    return [...document.querySelectorAll('[data-example]')].map(row => {
      const root = row.firstElementChild;
      const example = root.classList.contains('rtl-example') ? root.lastElementChild : root;
      return {id: row.dataset.example, example: describe(example)};
    });
  }
  return [...document.querySelectorAll('.sample-row')].map(row => {
    let body = row.lastElementChild.firstElementChild;
    if (body.classList.contains('justify-center')) body = body.firstElementChild;
    const id = [...row.classList].find(name => name.startsWith('sample-id-')).slice('sample-id-'.length);
    return {id, example: describe(boxed(body)[0])};
  });
}

// The canvas's own layout result, in the page's coordinates.
const canvasBoxes = `import('./pkg-canvas/shadcn_parity.js').then(m => {
  const left = document.querySelector('canvas').getBoundingClientRect().x;
  const describe = ({kind, slot, class: name, box, children}) => ({slot: slot ?? (kind === 'view' ? undefined : kind),
    class: name, select: kind === 'select', box: box && [box[0] + left, box[2], box[3]], children: children.map(describe)});
  return JSON.parse(m.debug_example_boxes()).map(({id, example}) => ({id, example: describe(example)}));
})`;

// A right-to-left example of ours sits under its language picker and the boxes
// that centre it.
function exampleRoot(example) {
  const picker = example.children[0];
  if (!picker?.select && !picker?.children.some(child => child.select)) return example;
  let root = example.children.at(-1);
  while (/\bitems-center\b/.test(root.class) && /\bw-full\b/.test(root.class) && !/\bmax-w-/.test(root.class)) {
    root = root.children[0];
  }
  return root;
}

const within = (node, matches) => [node, ...node.children.flatMap(child => within(child, () => true))].filter(matches);

function partBoxes(root, part, pane) {
  const slot = pane === 'reference' && part.reference || part.slot;
  let found = within(root, node => node.slot === slot || node.class.split(' ').includes(slot));
  if (!found.length && part.own && pane !== 'reference') {
    found = within(root, node => node.slot === 'slider' || /(^| )slider( |$)/.test(node.class));
  }
  return found.map(node => node.box).filter(box => !part.horizontal || box && box[1] > box[2]);
}

// Loads into a page that is already open: starting a browser for each load
// takes longer than the check itself.
async function measure(cdp, pane, component, width) {
  const rows = Object.keys(examples[component]);
  // Set before the page loads, so that no box can be read at another width.
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 6000, deviceScaleFactor: 1, mobile: false});
  const previous = await evaluate(cdp, 'performance.timeOrigin');
  await cdp.send('Page.navigate', {url: `http://127.0.0.1:${port}/${pages[pane]}?component=${component}&theme=light`});
  await waitForPaneReload(cdp, previous);
  const read = () => evaluate(cdp, `document.fonts.ready.then(() => ${pane === 'gpu' ? canvasBoxes : `(${pageBoxes})(${pane === 'reference'})`})`,
    {awaitPromise: true});
  // The boxes are read once they stop changing.
  let last = [], still = false;
  for (let attempt = 0; attempt < 50 && !still; attempt++) {
    await delay(200);
    const now = await read();
    still = now.length >= rows.length && JSON.stringify(now) === JSON.stringify(last);
    last = now;
  }
  assert.ok(still, `${pane} ${component} ${width}px: the boxes were not there or kept changing`);
  const found = new Map(last.map(({id, example}) => [id, pane === 'reference' ? example : exampleRoot(example)]));
  for (const row of rows) assert.ok(found.get(row), `${pane} ${component} ${width}px: no ${row} example`);
  return found;
}

async function collect(pane, components) {
  const found = new Map();
  await withPage(`http://127.0.0.1:${port}/${pages[pane]}?component=${components[0]}&theme=light`, async cdp => {
    await cdp.send('Page.enable');
    for (const component of components) {
      for (const width of widths) found.set(`${component} ${width}`, await measure(cdp, pane, component, width));
    }
  });
  return found;
}

const chosen = process.argv.slice(2);
for (const id of chosen) assert.ok(examples[id], `${id} is not listed`);
const failures = [];
const used = new Set();
let compared = 0;
// x and width, in whole pixels for the message.
const shown = boxes => boxes.map(box => box ? `x ${Math.round(box[0])} width ${Math.round(box[1])}` : 'no box').join(', ');
const same = (ours, theirs) => ours.length === theirs.length && ours.every((box, i) => box && theirs[i]
  && Math.abs(box[0] - theirs[i][0]) <= 1 && Math.abs(box[1] - theirs[i][1]) <= 1);

try {
  const components = chosen.length ? chosen : Object.keys(examples);
  const panes = await Promise.all(['reference', 'dom', 'gpu'].map(pane => collect(pane, components)));
  for (const component of components) {
    for (const width of widths) {
      const [reference, dom, gpu] = panes.map(found => found.get(`${component} ${width}`));
      for (const [pane, ours] of [['dom', dom], ['gpu', gpu]]) {
        for (const [row, parts] of Object.entries(examples[component])) {
          for (const part of [{name: 'outer'}, ...parts]) {
            const boxes = (root, which) => part.slot ? partBoxes(root, part, which) : [root.box];
            const [theirs, mine] = [boxes(reference.get(row), 'reference'), boxes(ours.get(row), pane)];
            const where = `${pane} ${component} ${width}px ${row} ${part.name}`;
            if (!theirs.length) {
              failures.push(`${where}: the reference has no such part`);
              continue;
            }
            compared += theirs.length;
            const entry = known.find(entry => entry.component === component && entry.row === row
              && entry.box === part.name && entry.panes.includes(pane) && entry.widths.includes(width));
            if (same(mine, theirs)) {
              if (entry) failures.push(`${where}: listed as different and no longer is (${entry.cause})`);
            } else if (entry) {
              used.add(`${entry.component} ${entry.row} ${entry.box} ${pane} ${width}`);
              console.log(`differs: ${where}: ${entry.cause}`);
            } else {
              failures.push(`${where}: ${shown(mine)}; reference ${shown(theirs)}`);
            }
          }
        }
      }
    }
  }
  console.log(`compared ${compared} boxes`);
  if (!chosen.length) {
    for (const {component, row, box, panes, widths} of known) {
      for (const pane of panes) {
        for (const width of widths) {
          const key = `${component} ${row} ${box} ${pane} ${width}`;
          if (!used.has(key)) failures.push('unused entry in the list of differences: ' + key);
        }
      }
    }
    // A little under what runs today, so that rows cannot drop out unseen.
    if (compared < 345) failures.push(`only ${compared} boxes compared, expected at least 345`);
  }
  assert.equal(failures.length, 0, `${failures.length} failure(s):\n${failures.join('\n')}`);
  console.log('Verified authored widths');
} finally {
  closeServer();
}
