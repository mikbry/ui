// The seven Select examples in the DOM and WebGPU panes against the reference
// pane of the same run: the closed trigger, then the same keys and pointer
// input with the open list compared after every step.
//
// The name of a trigger is compared where the reference has one. The reference
// leaves most of its triggers unnamed; ours must have the name listed here.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_API} from './canvas-paint.mjs';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const origin = `http://127.0.0.1:${port}`;
const PAGES = {reference: 'viewer-reference/index.html', dom: 'mikui.html', webgpu: 'webgpu.html'};
const rows = JSON.parse(readFileSync(new URL('./viewer-select-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 32;
const ids = rows.map(row => row.id);
const NAMES = {demo: 'Fruit', 'align-item': 'Fruit', groups: 'Produce', scrollable: 'Timezone',
  disabled: 'Fruit', invalid: 'Fruit', rtl: 'اختر فاكهة'};
const PICKER = 'Hebrew (עברית)';
// Pages at once, one browser each.
const BESIDE = 6;
const TOLERANCE = 0.5;

// Runs in a DOM page. `root` holds one example.
function domState(root) {
  const trigger = document.querySelector(`${root} [data-slot=select-trigger]:not([data-name=language-selector])`);
  if (!trigger) return {missing: true};
  const open = trigger.getAttribute('aria-expanded') === 'true';
  const panel = open ? document.querySelector('[data-slot=select-content][data-open]') : null;
  const box = element => {
    const {x, y, width, height} = element.getBoundingClientRect();
    return [x, y, width, height];
  };
  const active = document.activeElement;
  const at = box(trigger);
  const label = element => element.textContent.trim();
  const options = panel ? [...panel.querySelectorAll('[role=option]')] : [];
  const state = {
    open,
    shown: label(trigger.querySelector('[data-slot=select-value]')),
    placeholder: trigger.hasAttribute('data-placeholder'),
    disabled: trigger.disabled,
    invalid: trigger.getAttribute('aria-invalid') === 'true',
    direction: getComputedStyle(trigger).direction,
    trigger: at,
    focus: active === trigger ? 'trigger' : active?.getAttribute('role') === 'option' ? `option ${label(active)}`
      : panel && (active === panel || panel.contains(active)) ? 'list' : 'elsewhere',
  };
  if (!panel) return state;
  const [px, py, width, tall] = box(panel);
  return {...state,
    entries: [...panel.querySelectorAll('[data-slot=select-label],[role=option],[data-slot=select-separator]')]
      .map(e => e.getAttribute('role') === 'option' ? label(e)
        : e.dataset.slot === 'select-label' ? `# ${label(e)}` : '---'),
    highlighted: options.filter(o => o.hasAttribute('data-highlighted')).map(label).join(),
    chosen: options.filter(o => o.getAttribute('aria-selected') === 'true').map(label).join(),
    panel: [px - at[0], py - at[1], width, tall],
    items: options.map(o => { const [x, y, w, h] = box(o); return [x - px, y - py, w, h]; }),
  };
}

// Runs in the canvas page: the same, as the canvas says it.
async function canvasState(api, id) {
  const controls = JSON.parse(api.debug_example_controls());
  const part = controls.find(p => p.kind === 'select' && p.example === id && p.id !== 'language-selector');
  const frame = document.querySelector('canvas').getBoundingClientRect();
  const list = JSON.parse(api.debug_select_lists())
    .find(l => Math.abs(l.trigger[0] - part.x) < 1 && Math.abs(l.trigger[1] - part.y) < 1);
  if (!list) return {missing: true};
  const [x, y, width, tall] = list.trigger;
  const state = {
    open: list.open,
    shown: list.shown,
    placeholder: list.placeholder,
    disabled: !!part.disabled,
    invalid: !!part.invalid,
    direction: part.direction,
    trigger: [x + frame.x, y + frame.y, width, tall],
    focus: document.activeElement?.tagName === 'CANVAS' && list.focus || 'elsewhere',
  };
  if (!list.open) return state;
  const [px, py, pw, ph] = list.panel;
  let item = 0, heading = 0;
  return {...state,
    entries: list.parts.map(([name]) => name === 'select-item' ? list.items[item++].label
      : name === 'select-label' ? `# ${list.headings[heading++]}`
        : name === 'select-separator' ? '---' : null).filter(entry => entry !== null),
    highlighted: list.highlighted ?? '',
    chosen: list.selected ?? '',
    panel: [px - x, py - y, pw, ph],
    items: list.items.map(({rect: [ix, iy, w, h]}) => [ix - px, iy - py, w, h]),
  };
}

const KEYS = {ArrowDown: ['ArrowDown', 40], End: ['End', 35], Home: ['Home', 36],
  Escape: ['Escape', 27], Enter: ['Enter', 13, '\r']};

function tools(cdp, side) {
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const canvas = side === 'webgpu';
  const root = id => side === 'reference' ? `[data-example=${id}]` : `.sample-id-${id}`;
  const state = id => read(canvas
    ? `(async () => (${canvasState})(${CANVAS_API}, ${JSON.stringify(id)}))()`
    : `(${domState})(${JSON.stringify(root(id))})`);
  // A list takes the focus, moves and closes a moment after the input.
  async function settled(id) {
    await delay(100);
    await read('Promise.all(document.getAnimations().map(a => a.finished.catch(() => {}))).then(() => 1)');
    const still = async () => {
      let last;
      for (let attempt = 0; attempt < 30; attempt++) {
        const now = await state(id);
        // An expanded trigger may be ahead of its panel.
        if ((!now.open || now.entries) && JSON.stringify(now) === JSON.stringify(last)) return now;
        last = now;
        await delay(70);
      }
      return last;
    };
    const found = await still();
    // A list takes and gives back the focus later still, on a busy machine
    // after it looks still.
    if (found.open ? found.focus !== 'trigger' : !/^(option|list$)/.test(found.focus)) return found;
    await delay(700);
    return still();
  }
  const mouse = (type, at, buttons = 0) => cdp.send('Input.dispatchMouseEvent',
    {type, ...at, buttons, ...(type !== 'mouseMoved' && {button: 'left', clickCount: 1})});
  const move = ([x, y, width, height]) => mouse('mouseMoved', {x: x + width / 2, y: y + height / 2});
  // Both are sent at once: waiting for a busy page to answer the first would
  // make a long press of it, which chooses the item under the pointer.
  async function press(box) {
    const at = {x: box[0] + box[2] / 2, y: box[1] + box[3] / 2};
    await move(box);
    await Promise.all([mouse('mousePressed', at, 1), mouse('mouseReleased', at)]);
  }
  async function key(name) {
    const [code, vk, text] = KEYS[name] ?? ['', name.toUpperCase().charCodeAt(0), name];
    const event = {key: name, code, windowsVirtualKeyCode: vk};
    await cdp.send('Input.dispatchKeyEvent', {type: 'keyDown', ...event, ...(text && {text})});
    await cdp.send('Input.dispatchKeyEvent', {type: 'keyUp', ...event});
  }
  // On a busy machine the list before may still be leaving, and its backdrop
  // would take the press; and the reference opens its list in a later frame.
  // One that never opens is compared as closed.
  async function pressOpen(id, box) {
    const [x, y] = [box[0] + box[2] / 2, box[1] + box[3] / 2];
    const free = () => canvas || read(`!!document.elementFromPoint(${x}, ${y})?.closest('[data-slot=select-trigger]')`);
    for (let attempt = 0; attempt < 50 && !await free(); attempt++) await delay(100);
    await press(box);
    for (let attempt = 0; attempt < 50 && !(await state(id)).open; attempt++) await delay(100);
  }
  return {read, canvas, root, state, settled, move, press, pressOpen, key};
}

// The accessible name the browser computes for a DOM trigger, and the one the
// canvas has for its own.
async function nameOf(cdp, page, id) {
  if (page.canvas) {
    return page.read(`(async () => JSON.parse((${CANVAS_API}).debug_example_controls())
      .find(p => p.kind === 'select' && p.example === ${JSON.stringify(id)} && p.id !== 'language-selector').name ?? '')()`);
  }
  const {root} = await cdp.send('DOM.getDocument', {depth: 0});
  const {nodeId} = await cdp.send('DOM.querySelector', {nodeId: root.nodeId,
    selector: `${page.root(id)} [data-slot=select-trigger]:not([data-name=language-selector])`});
  const {nodes} = await cdp.send('Accessibility.getPartialAXTree', {nodeId, fetchRelatives: false});
  return nodes[0].name?.value ?? '';
}

// The box of an option of the open list, on the page.
const option = (state, label) => {
  const at = state.entries.filter(e => e !== '---' && !e.startsWith('# ')).indexOf(label);
  const [x, y, width, height] = state.items[at];
  return [state.trigger[0] + state.panel[0] + x, state.trigger[1] + state.panel[1] + y, width, height];
};
const OUTSIDE = [0, 0, 8, 8];

async function exercise(page, id, record) {
  const step = async (name, act) => {
    await act();
    const state = await page.settled(id);
    record(`${id}: ${name}`, state);
    return state;
  };
  const {trigger} = await page.state(id);
  if (id === 'disabled') {
    // The press leaves the focus where it was: the key must not go to the
    // Select before this one.
    await page.read('document.activeElement?.blur()');
    await step('press the disabled trigger', () => page.press(trigger));
    await step('ArrowDown', () => page.key('ArrowDown'));
    return;
  }
  let open = await step('press the trigger', () => page.pressOpen(id, trigger));
  assert.ok(open.open, `${id} did not open: ${JSON.stringify({trigger, open})}`);
  const options = open.entries.filter(e => e !== '---' && !e.startsWith('# '));
  // The last option's first letter, so that every language has one to type.
  const letter = options.at(-1)[0].toLowerCase();
  for (const key of ['ArrowDown', 'End', 'Home', letter]) await step(`open, ${key}`, () => page.key(key));
  await step('Escape', () => page.key('Escape'));
  await step(`closed, ${letter}`, () => page.key(letter));
  await delay(800);
  await step('closed, ArrowDown', () => page.key('ArrowDown'));
  await step('ArrowDown', () => page.key('ArrowDown'));
  await step('Enter', () => page.key('Enter'));
  open = await step('press again', () => page.pressOpen(id, trigger));
  // The second option, which every list has in view.
  await step('pointer to an option', () => page.move(option(open, options[1])));
  await step('press the option', () => page.press(option(open, options[1])));
  await step('press once more', () => page.pressOpen(id, trigger));
  await step('press outside', () => page.press(OUTSIDE));
}

// The Switch of `align-item`, and the list without and with the alignment.
async function alignSwitch(page, record) {
  const id = 'align-item';
  const toggle = () => page.read(page.canvas
    ? `(async () => {
        const part = JSON.parse((${CANVAS_API}).debug_example_controls()).find(p => p.kind === 'toggle' && p.example === '${id}');
        const frame = document.querySelector('canvas').getBoundingClientRect();
        return {box: [part.x + frame.x, part.y + frame.y, part.width, part.height], checked: part.checked};
      })()`
    : `(() => {
        const element = document.querySelector('${page.root(id)} [role=switch]');
        const {x, y, width, height} = element.getBoundingClientRect();
        return {box: [x, y, width, height],
          checked: element.getAttribute('aria-checked') === 'true' || element.checked === true};
      })()`);
  const {trigger, shown} = await page.state(id);
  for (const aligned of [false, true]) {
    await page.press((await toggle()).box);
    await delay(300);
    const {checked} = await toggle();
    assert.equal(checked, aligned, 'the Align Item switch did not change');
    const name = aligned ? 'aligned again' : 'not aligned';
    await page.pressOpen(id, trigger);
    const open = await page.settled(id);
    record(`${id}: ${name}, open`, open);
    assert.equal(open.shown, shown, 'the Align Item switch lost the choice');
    // A list that is aligned lies over its trigger; the other one below it.
    assert.equal(open.panel[1] < trigger[3], aligned, `${name}: the list is at ${open.panel}`);
    await page.key('Escape');
    record(`${id}: ${name}, Escape`, await page.settled(id));
  }
}

// Choose in `rtl`, change the language and look at the choice.
async function language(cdp, page, record) {
  const id = 'rtl';
  const press = async () => {
    await page.pressOpen(id, (await page.state(id)).trigger);
    return page.settled(id);
  };
  await press();
  // With keys: the last option is not in view until the list has grown.
  await page.key('End');
  await page.settled(id);
  await page.key('Enter');
  record('rtl: chosen before the language change', await page.settled(id));
  const before = await page.read('performance.timeOrigin');
  const center = element => `(() => {
    const {x, y, width, height} = ${element}.getBoundingClientRect();
    return [x, y, width, height];
  })()`;
  if (page.canvas) {
    const picker = () => page.read(`(async () => {
      const part = JSON.parse((${CANVAS_API}).debug_example_controls()).find(p => p.id === 'language-selector');
      const frame = document.querySelector('canvas').getBoundingClientRect();
      const box = r => [r.x + frame.x, r.y + frame.y, r.width, r.height];
      const row = part.rows?.find(row => row.label === ${JSON.stringify(PICKER)});
      return {trigger: box(part), row: row && box(row)};
    })()`);
    await page.press((await picker()).trigger);
    await delay(300);
    await page.press((await picker()).row);
    await waitForPaneReload(cdp, before, 'he');
  } else if (await page.read("!!document.querySelector('#language-selector select')")) {
    await page.read(`(() => {
      const select = document.querySelector('#language-selector select');
      select.value = 'he';
      select.dispatchEvent(new Event('change', {bubbles: true}));
    })()`);
    await waitForPaneReload(cdp, before, 'he');
  } else {
    await page.press(await page.read(center("document.querySelector('[data-example=rtl] [data-name=language-selector]')")));
    await delay(400);
    await page.press(await page.read(center(`[...document.querySelectorAll('[role=option]')]
      .find(o => o.textContent.trim() === ${JSON.stringify(PICKER)})`)));
    await delay(400);
  }
  record('rtl: after the language change', await page.settled(id));
  record('rtl: open after the language change', await press());
  await page.key('Escape');
}

async function run(side, width, theme) {
  const found = [];
  const record = (name, value) => found.push([name, value]);
  await withPage(`${origin}/${PAGES[side]}?component=select&theme=${theme}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    await cdp.send('Emulation.setFocusEmulationEnabled', {enabled: true});
    await delay(500);
    const page = tools(cdp, side);
    assert.equal(await page.read('document.documentElement.scrollWidth <= document.documentElement.clientWidth'),
      true, `${side} ${width}px overflows`);
    const closed = [];
    for (const id of ids) closed.push(await page.state(id));
    const missing = ids.filter((_, i) => closed[i].missing);
    if (missing.length) throw new Error(`no Select with a list of its own (a native one?) in: ${missing.join(', ')}`);
    for (const [i, id] of ids.entries()) {
      record(`${id}: closed`, closed[i]);
      record(`${id}: name`, await nameOf(cdp, page, id));
    }
    for (const id of ids) await exercise(page, id, record);
    await alignSwitch(page, record);
    await language(cdp, page, record);
  });
  return found;
}

const same = (theirs, ours) => typeof theirs === 'number' ? Math.abs(theirs - ours) <= TOLERANCE
  : Array.isArray(theirs) ? Array.isArray(ours) && ours.length === theirs.length && theirs.every((value, i) => same(value, ours[i]))
    : theirs === ours;
const short = value => JSON.stringify(value, (_, v) => typeof v === 'number' ? Math.round(v * 100) / 100 : v);

function differences(context, reference, ours) {
  const found = [];
  reference.forEach(([name, theirs], i) => {
    const [ourName, mine] = ours[i] ?? [];
    if (ourName !== name) return found.push(`${context} ${name}: ours stopped at ${ourName}`);
    if (name.endsWith(': name')) {
      const expected = theirs || NAMES[name.split(':')[0]];
      if (mine !== expected) found.push(`${context} ${name}: ${short(mine)}, expected ${short(expected)}`);
      return;
    }
    for (const property of new Set([...Object.keys(theirs), ...Object.keys(mine)])) {
      if (!same(theirs[property], mine[property])) {
        found.push(`${context} ${name}, ${property}: reference ${short(theirs[property])}, ours ${short(mine[property])}`);
      }
    }
  });
  return found;
}

try {
  const runs = [320, 840].flatMap(width => ['light', 'dark'].flatMap(theme =>
    Object.keys(PAGES).map(side => ({side, width, theme}))));
  const results = new Map();
  const failures = [];
  const queue = [...runs];
  await Promise.all(Array.from({length: BESIDE}, async () => {
    for (let next = queue.shift(); next; next = queue.shift()) {
      const {side, width, theme} = next;
      const context = `${side} ${width}px ${theme}`;
      try {
        results.set(context, await run(side, width, theme));
      } catch (error) {
        failures.push(`${context}: ${error.message.split('\n')[0]}`);
      }
    }
  }));
  let states = 0;
  for (const {side, width, theme} of runs.filter(one => one.side !== 'reference')) {
    const reference = results.get(`reference ${width}px ${theme}`);
    const ours = results.get(`${side} ${width}px ${theme}`);
    if (!reference || !ours) continue;
    states += reference.length;
    failures.push(...differences(`${side} ${width}px ${theme}`, reference, ours));
  }
  if (failures.length) {
    for (const line of failures.slice(0, 60)) console.error(line);
    console.error(`${failures.length} differences from the reference`);
    process.exitCode = 1;
  } else {
    console.log(`Verified Select: ${states} states of the DOM and WebGPU panes are the reference's`);
  }
} finally {
  closeServer();
}
