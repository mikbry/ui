// Where an opened panel stands: side, place against its trigger and size, live
// against the reference, DOM and canvas. Scenes: enough room, the trigger at the
// top and at the bottom edge, a low window, a narrow window, and a scroll while
// the panel is open.
//
// Usage: node verify-panel-placement.mjs [component ...]
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const paths = { reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html' };
// 1 px, and room for the float arithmetic of a difference of just that.
const TOLERANCE = 1.01;
// The reference keeps a panel this far from the edge of the window.
const PADDING = 5;
const BROWSERS = 6;

// name, window, and the top of the trigger in the window.
const scenes = [
  { name: 'roomy', width: 900, height: 1000, top: h => 300 - h / 2 },
  { name: 'scrolled', width: 900, height: 1000, top: h => 300 - h / 2, scroll: 60 },
  { name: 'top', width: 900, height: 700, top: () => 6 },
  { name: 'bottom', width: 900, height: 700, top: h => 694 - h },
  { name: 'short', width: 900, height: 300, top: h => 150 - h / 2 },
  { name: 'narrow', width: 330, height: 800, top: h => 240 - h / 2 },
];

// A trigger is named by its example and, where the example has several, its text.
const sample = (example, ...labels) => (labels.length ? labels : [null]).map(label => ({ example, label }));

const combobox = {
  basic: { dom: ['.combobox-field', 'input[role=combobox]'], reference: ['[data-slot=input-group]', 'input[role=combobox]'] },
  popup: { dom: ['.combobox-field', 'button.combobox-toggle'], reference: ['[data-slot=combobox-trigger]'] },
  rtl: { dom: ['.combobox-field', 'input[role=combobox]'], reference: ['[data-slot=combobox-chips]', '[data-slot=combobox-chip-input]'] },
};

// `anchor` is the box the panel is placed against, `press` the part to press
// (both a selector in a DOM pane), `kind` the control's kind in the canvas.
const slotted = slot => () => [`[data-slot=${slot}]`];
const components = {
  popover: {
    triggers: [...sample('basic', 'Open Popover'), ...sample('alignments', 'Start', 'Center', 'End'), ...sample('rtl', 'يسار', 'بداية السطر')],
    elements: slotted('popover-trigger'), kind: 'button', panel: () => '[data-slot=popover-content]',
  },
  'dropdown-menu': {
    triggers: [...sample('basic'), ...sample('demo'), ...sample('rtl')],
    elements: slotted('dropdown-menu-trigger'), kind: 'button', panel: () => '[role=menu]',
  },
  combobox: {
    triggers: [...sample('basic'), ...sample('popup'), ...sample('rtl')],
    elements: (pane, id) => combobox[id][pane], kind: 'combobox',
    panel: pane => pane === 'reference' ? '[data-slot=combobox-content]' : '.combobox-popup',
  },
  select: {
    triggers: [...sample('demo'), ...sample('align-item'), ...sample('rtl')],
    elements: slotted('select-trigger'), kind: 'select', panel: () => '[data-slot=select-content]',
    // An open list locks the page: only a user's wheel shows that.
    wheel: true,
  },
  'hover-card': {
    triggers: [...sample('demo', 'Hover Here'), ...sample('sides', 'Left', 'Top', 'Bottom', 'Right'), ...sample('rtl', 'يسار', 'يمين', 'بداية السطر')],
    elements: slotted('hover-card-trigger'), kind: 'button', hover: true, panel: () => '[data-slot=hover-card-content]',
  },
  'date-picker': {
    triggers: ['demo', 'range', 'time', 'input', 'natural-language', 'rtl'].flatMap(id => sample(id)),
    elements: () => ['button:not([data-slot=select-trigger])'], kind: 'button',
    panel: () => '[data-slot=popover-content], .date-picker-popup',
    // The button stands in a text field: its place in the field counts too.
    field: ['input', 'natural-language'],
  },
  // The viewer's Tooltip with a reference is on the Kbd page.
  kbd: {
    triggers: sample('tooltip', 'Save', 'Print'),
    elements: slotted('tooltip-trigger'), kind: 'button', hover: true, panel: () => '[data-slot=tooltip-content]',
  },
};

// The canvas cannot paint outside itself. In these scenes the reference's panel
// needs a part of the window where the page has no canvas: the example is at the
// start or at the end of its page.
const FIRST = 'above the panel the page has no canvas: first example of its page';
const LAST = 'below the panel the page has no canvas: last or next to last example of its page';
const canvasSkips = new Map([
  ['dropdown-menu/basic', ['bottom'], FIRST],
  ['dropdown-menu/demo', ['bottom'], FIRST],
  ['dropdown-menu/rtl', ['roomy', 'scrolled', 'top', 'short', 'narrow'], LAST],
  ['combobox/basic', ['bottom'], FIRST],
  ['combobox/rtl', ['roomy', 'scrolled', 'top', 'short', 'narrow'], LAST],
  ['select/demo', ['bottom'], FIRST],
  ['select/rtl', ['roomy', 'scrolled', 'top', 'short', 'narrow'], LAST],
  ['date-picker/demo', ['bottom', 'short'], FIRST],
  ['date-picker/natural-language', ['roomy', 'scrolled', 'top', 'narrow'], LAST],
  ['date-picker/rtl', ['roomy', 'scrolled', 'top', 'short', 'narrow'], LAST],
].flatMap(([sample, names, reason]) => names.map(name => [`${sample}/${name}`, reason])));

// Sizes that differ because the content differs, not the placement. They are
// differences like every other one; this says where they come from.
const contentSizes = [
  ['hover-card', 'hover-card demo: 100 high in DOM, 104 in the reference: the 4 px margin above its last line is missing'],
  ['kbd', 'kbd tooltip: 111 and 154 wide, 116.8 and 159.2 in the reference: its 12 px padding at the start is missing'],
  ['combobox', 'combobox basic: the field is 256 wide, 192 in the reference: the example sets a width'],
  ['combobox', 'combobox panels: 256 wide in basic and popup, 191 and 284 in the reference; heights differ in all three'],
];

// The same day in every pane and in every year. Time still passes.
const clock = `(() => {
  const Real = Date;
  const offset = new Real(2026, 11, 21, 12).getTime() - Real.now();
  globalThis.Date = class extends Real {
    constructor(...args) { super(...(args.length ? args : [Real.now() + offset])); }
    static now() { return Real.now() + offset; }
  };
})()`;

// Runs in a DOM page: the trigger's box, the part to press, and whether it says
// that its panel is open.
function domTrigger(example, label, anchorSelector, pressSelector, field) {
  const root = document.querySelector(`[data-example="${example}"]`) ?? document.querySelector(`.sample-id-${example}`);
  // A closed panel may keep its own buttons in the page.
  const shown = element => element.getClientRects().length > 0
    && !element.matches('[data-name=language-selector], [id$=language-selector]')
    && !element.closest('[data-slot=popover-content], [data-slot=calendar], .date-picker-popup');
  const find = selector => [...root?.querySelectorAll(selector) ?? []].filter(shown).filter(element => label === null
    // The reference writes some labels in small letters and capitalizes them in CSS.
    || (element.getAttribute('aria-label') || element.textContent).trim().toLowerCase() === label.toLowerCase());
  const anchors = find(anchorSelector);
  const presses = pressSelector ? [...root?.querySelectorAll(pressSelector) ?? []].filter(shown) : anchors;
  if (anchors.length !== 1 || presses.length !== 1) return { error: `${anchors.length} triggers, ${presses.length} parts to press` };
  const [anchor] = anchors, [press] = presses;
  const box = element => {
    const { x, y, width, height } = element.getBoundingClientRect();
    return { x, y, width, height };
  };
  const at = box(press);
  const x = at.x + at.width / 2, y = at.y + at.height / 2;
  const hit = document.elementFromPoint(x, y);
  const input = field ? [...root.querySelectorAll('input')].filter(shown)[0] : null;
  return {
    box: box(anchor),
    press: { x, y },
    covered: !(press.contains(hit) || anchor.contains(hit)),
    open: [anchor, press, ...anchor.querySelectorAll('*')]
      .some(e => e.getAttribute('aria-expanded') === 'true' || e.hasAttribute('data-popup-open')),
    field: input && box(input),
  };
}

// Runs in the canvas page.
async function canvasTrigger(example, label, kind, field) {
  const m = await import(new URL('./pkg-canvas/shadcn_parity.js', document.baseURI).href);
  const canvas = document.querySelector('canvas').getBoundingClientRect();
  const controls = JSON.parse(m.debug_example_controls()).filter(c => c.example === example);
  const found = controls.filter(c => c.kind === kind && !c.id?.endsWith?.('language-selector')
    && (label === null || c.label.toLowerCase() === label.toLowerCase()));
  if (found.length !== 1) return { error: `${found.length} triggers` };
  const [part] = found;
  const box = c => ({ x: c.x + canvas.x, y: c.y + canvas.y, width: c.width, height: c.height });
  const near = (a, b) => Math.abs(a - b) <= 1;
  const press = { x: canvas.x + part.x + part.width / 2, y: canvas.y + part.y + part.height / 2 };
  let open;
  if (kind === 'select') {
    open = JSON.parse(m.debug_select_lists()).some(l => l.open && near(l.trigger[0], part.x) && near(l.trigger[1], part.y));
  } else if (kind === 'combobox') {
    const state = JSON.parse(m.debug_comboboxes()).find(c => near(c.bounds.x, part.x) && near(c.bounds.y, part.y));
    if (!state) return { error: 'no combobox state at the trigger' };
    // A small action is a chip's remove button; the popup form's is the trigger.
    if (state.actions.some(({ bounds: b }) => b.width < part.width / 2
      && press.x >= canvas.x + b.x && press.x <= canvas.x + b.x + b.width)) {
      return { error: 'the point to press is on a button of the combobox' };
    }
    open = state.open;
  } else {
    open = JSON.parse(m.debug_anchored_overlays()).controls.some(c => c.expanded
      && near(c.x - c.width / 2, part.x) && near(c.y - c.height / 2, part.y));
  }
  const input = field ? controls.find(c => c.kind === 'input') : null;
  return { box: box(part), press, open, field: input && box(input) };
}

// Runs in a DOM page, and in the canvas page for the Date Picker, whose canvas
// panel is made of elements.
function domPanel(selector, calendar) {
  const panels = [...document.querySelectorAll(selector)].filter(e => e.getClientRects().length
    && !e.closest('[hidden],[data-ending-style],[data-closed]') && getComputedStyle(e).visibility !== 'hidden'
    && (!calendar || e.querySelector('[data-slot=calendar]')));
  if (panels.length !== 1) return panels.length ? { error: `${panels.length} panels` } : null;
  const [panel] = panels;
  const moving = !!panel.closest('[data-starting-style]') || document.getAnimations().some(a => a.playState === 'running'
    && a.effect?.target && (a.effect.target.contains(panel) || panel === a.effect.target)
    && a.effect.getComputedTiming().iterations !== Infinity);
  const { x, y, width, height } = panel.getBoundingClientRect();
  return { x, y, width, height, moving };
}

// Runs in the canvas page.
async function canvasPanel(kind, example) {
  const m = await import(new URL('./pkg-canvas/shadcn_parity.js', document.baseURI).href);
  const canvas = document.querySelector('canvas').getBoundingClientRect();
  const at = (x, y, width, height) => ({ x: x + canvas.x, y: y + canvas.y, width, height });
  if (kind === 'select') {
    const open = JSON.parse(m.debug_select_lists()).filter(l => l.open && l.panel);
    if (open.length !== 1) return open.length ? { error: `${open.length} lists` } : null;
    return at(...open[0].panel);
  }
  if (kind === 'combobox') {
    const open = JSON.parse(m.debug_comboboxes()).filter(c => c.open);
    if (open.length !== 1) return open.length ? { error: `${open.length} comboboxes` } : null;
    const { rows } = open[0];
    if (!rows.length) return null;
    // The canvas reports the panel's options, not the panel: 4 px are around
    // them, and the popup form has a 33 px search field above them.
    const first = rows[0].bounds, last = rows.at(-1).bounds;
    const top = first.y - 4 - (example === 'popup' ? 33 : 0);
    return at(first.x - 4, top, first.width + 8, last.y + last.height + 4 - top);
  }
  const { layers } = JSON.parse(m.debug_anchored_overlays());
  if (layers.length !== 1) return layers.length ? { error: `${layers.length} layers` } : null;
  return at(layers[0].x, layers[0].y, layers[0].width, layers[0].height);
}

const near = (a, b, tolerance = 0.5) => Math.abs(a - b) <= tolerance;
const same = (a, b) => !!a && !!b && ['x', 'y', 'width', 'height'].every(k => near(a[k], b[k]));

// Reads until two readings in a row agree and `ready` accepts them; the last
// reading if that does not happen in time.
async function settled(read, ready, timeout) {
  const end = Date.now() + timeout;
  let previous, value;
  for (;;) {
    value = await read();
    if (ready(value) && previous !== undefined && JSON.stringify(value) === JSON.stringify(previous)) return value;
    if (Date.now() > end) return value;
    previous = value;
    await delay(70);
  }
}

async function measure(pane, name) {
  const component = components[name];
  const records = new Map();
  await withPage('data:text/html,<html data-smoke="pass"></html>', async cdp => {
    await cdp.send('Page.enable');
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: clock });
    const read = expression => evaluate(cdp, expression, { awaitPromise: true });
    const mouse = (type, point, more) => cdp.send('Input.dispatchMouseEvent', { type, ...point, ...more });
    const away = () => mouse('mouseMoved', { x: 1, y: 1 });
    const nativePanel = pane !== 'gpu' || name === 'date-picker';
    let loaded;

    for (const scene of scenes) {
      await cdp.send('Emulation.setDeviceMetricsOverride',
        { width: scene.width, height: scene.height, deviceScaleFactor: 1, mobile: false });
      if (loaded !== scene.width) {
        loaded = scene.width;
        const url = `http://127.0.0.1:${port}/${paths[pane]}?component=${name}&theme=light&width=${scene.width}`;
        await cdp.send('Page.navigate', { url });
        const ready = `location.href === ${JSON.stringify(url)} && document.documentElement?.dataset.smoke === 'pass'`;
        assert.ok(await settled(() => read(ready).catch(() => false), Boolean, 30000), `${url} did not load`);
        await read('document.fonts.ready.then(() => true)');
        // Room to bring every trigger to every place of the window.
        await read(`(() => {
          document.documentElement.style.height = 'auto';
          document.body.style.marginTop = '900px';
          document.body.style.marginBottom = '1000px';
        })()`);
        await delay(400);
      }
      for (const [index, { example, label }] of component.triggers.entries()) {
        const where = `${pane} ${name} ${example}${label ? ` ${label}` : ''} ${scene.name}`;
        const field = component.field?.includes(example) ?? false;
        const expression = pane === 'gpu'
          ? `(${canvasTrigger})(${JSON.stringify(example)}, ${JSON.stringify(label)}, '${component.kind}', ${field})`
          : `(${domTrigger})(${[example, label, ...[0, 1].map(i => component.elements(pane, example)[i] ?? null), field]
            .map(v => JSON.stringify(v)).join(', ')})`;
        const trigger = async () => {
          const found = await settled(() => read(expression), v => !v.error, 3000);
          assert.ok(!found.error, `${where}: ${found.error}`);
          return found;
        };
        const panelExpression = nativePanel
          ? `(${domPanel})(${JSON.stringify(component.panel(pane))}, ${name === 'date-picker'})`
          : `(${canvasPanel})('${component.kind}', ${JSON.stringify(example)})`;
        const panel = async (timeout, wanted) => {
          const found = await settled(() => read(panelExpression), v => wanted ? !!v && !v.moving : !v, timeout);
          assert.ok(!found?.error, `${where}: ${found?.error}`);
          return found;
        };
        const close = async () => {
          await away();
          for (const type of ['keyDown', 'keyUp']) {
            await cdp.send('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
          }
          assert.equal(await panel(3000, false), null, `${where}: a panel stays open`);
        };

        await close();
        let found = await trigger();
        const target = scene.top(found.box.height);
        const aside = found.box.x < 0 || found.box.x + found.box.width > scene.width ? found.box.x - 8 : 0;
        await read(`scrollBy({ left: ${aside}, top: ${found.box.y - target}, behavior: 'instant' })`);
        await delay(120);
        found = await trigger();
        assert.ok(near(found.box.y, target, 1.5), `${where}: the page cannot bring the trigger to ${target}: ${found.box.y}`);
        assert.ok(!found.covered, `${where}: the point to press is not on the trigger`);
        assert.ok(found.press.x > 0 && found.press.x < scene.width && found.press.y > 0 && found.press.y < scene.height,
          `${where}: the trigger is outside the window`);

        await mouse('mouseMoved', { x: found.press.x - 1, y: found.press.y });
        await mouse('mouseMoved', found.press);
        if (!component.hover) {
          for (const type of ['mousePressed', 'mouseReleased']) {
            await mouse(type, found.press, { button: 'left', clickCount: 1 });
          }
        }
        let shown = await panel(3000, true);
        let now = await trigger();
        // Opening may scroll the page; the trigger does not change otherwise.
        const jumped = found.box.y - now.box.y;
        if (shown) {
          assert.ok(same({ ...now.box, y: found.box.y }, found.box), `${where}: another box than the one pressed`);
          // The owner says so where it can. A hover leaves no such sign in every
          // pane, nor does the canvas Date Picker's button, and the reference
          // leaves `aria-expanded` false on a trigger with an id of its own.
          // There the pressed trigger and no panel before it are the proof.
          if (!component.hover && !(name === 'date-picker' && pane !== 'dom')) {
            assert.ok(now.open, `${where}: a panel is open, but not this trigger's`);
          }
        }
        let moved = null;
        if (scene.scroll && shown) {
          if (component.wheel) await mouse('mouseWheel', { x: 20, y: scene.height / 2 }, { deltaX: 0, deltaY: scene.scroll });
          else await read(`scrollBy({ top: ${scene.scroll}, behavior: 'instant' })`);
          // The pointer goes along, or a hover would end.
          if (component.hover) await mouse('mouseMoved', { x: found.press.x, y: found.press.y - jumped - scene.scroll });
          await delay(200);
          shown = await panel(1500, true);
          now = await trigger();
          moved = found.box.y - jumped - now.box.y;
        }
        const frame = await read(`({
          width: document.documentElement.clientWidth, height: innerHeight,
          canvas: ${pane === 'gpu'} ? document.querySelector('canvas').getBoundingClientRect().toJSON() : null,
        })`);
        records.set(`${index} ${scene.name}`, { trigger: now.box, field: now.field, panel: shown, moved, jumped, ...frame });
        await close();
      }
    }
  }, { coldStart: true });
  return records;
}

function side(trigger, panel) {
  if (panel.y >= trigger.y + trigger.height - 1) return 'bottom';
  if (panel.y + panel.height <= trigger.y + 1) return 'top';
  if (panel.x >= trigger.x + trigger.width - 1) return 'right';
  if (panel.x + panel.width <= trigger.x + 1) return 'left';
  return 'over the trigger';
}

const inside = (panel, { width, height }) => panel.x >= -TOLERANCE && panel.y >= -TOLERANCE
  && panel.x + panel.width <= width + TOLERANCE && panel.y + panel.height <= height + TOLERANCE;

// Whether the canvas has room for the reference's panel at the canvas trigger.
// An edge of the canvas inside the window needs the collision padding too.
function canvasHasRoom(expected, actual) {
  const { canvas, width, height, trigger } = actual;
  const x = trigger.x + expected.panel.x - expected.trigger.x;
  const y = trigger.y + trigger.height + expected.panel.y - expected.trigger.y - expected.trigger.height;
  const low = (edge, at) => edge <= 0 || Math.max(at, 0) >= edge + PADDING - TOLERANCE;
  const high = (edge, end, size) => edge >= size || Math.min(end, size) <= edge - PADDING + TOLERANCE;
  return low(canvas.x, x) && low(canvas.y, y)
    && high(canvas.x + canvas.width, x + expected.panel.width, width)
    && high(canvas.y + canvas.height, y + expected.panel.height, height);
}

function compare(report, skipped, component, name, reference, pane, records) {
  for (const [index, { example, label }] of component.triggers.entries()) {
    for (const scene of scenes) {
      const expected = reference.get(`${index} ${scene.name}`), actual = records.get(`${index} ${scene.name}`);
      const id = `${name}/${example}${label ? `[${label}]` : ''}/${scene.name}`;
      const differ = (part, want, got) => report.push({ id, component: name, pane, part, expected: want, found: got });
      const value = (part, want, got) => {
        if (!(Math.abs(want - got) <= TOLERANCE)) differ(part, +want.toFixed(1), +got.toFixed(1));
      };
      // The closed trigger is the same in every scene of one width.
      if (scene.name === 'roomy' || scene.name === 'narrow') {
        for (const part of ['width', 'height']) value(`trigger ${part}`, expected.trigger[part], actual.trigger[part]);
        value('trigger left', expected.trigger.x, actual.trigger.x);
        if (expected.field) {
          value('trigger top in its field', expected.trigger.y - expected.field.y, actual.trigger.y - actual.field.y);
        }
      }
      value('page scrolled by opening', expected.jumped, actual.jumped);
      if (pane === 'gpu' && expected.panel && !canvasHasRoom(expected, actual)) {
        skipped.push(id);
        continue;
      }
      if (!expected.panel || !actual.panel) {
        if (!!expected.panel !== !!actual.panel) {
          differ('panel', expected.panel ? 'open' : 'closed', actual.panel ? 'open' : 'closed');
        }
        continue;
      }
      if (scene.scroll) value('trigger moved by the scroll', expected.moved, actual.moved);
      const want = side(expected.trigger, expected.panel), got = side(actual.trigger, actual.panel);
      if (want !== got) differ('side', want, got);
      value('panel left of the trigger\'s', expected.panel.x - expected.trigger.x, actual.panel.x - actual.trigger.x);
      value('panel top below the trigger', expected.panel.y - expected.trigger.y - expected.trigger.height,
        actual.panel.y - actual.trigger.y - actual.trigger.height);
      value('panel width', expected.panel.width, actual.panel.width);
      value('panel height', expected.panel.height, actual.panel.height);
      if (inside(expected.panel, expected) && !inside(actual.panel, actual)) {
        const { x, y, width, height } = actual.panel;
        differ('panel inside the window', 'inside', `${[x, y, width, height].map(n => +n.toFixed(1)).join(' ')}`);
      }
    }
  }
}

const requested = process.argv.slice(2);
const unknown = requested.filter(name => !components[name]);
assert.equal(unknown.length, 0, `Unknown component ${unknown}; known: ${Object.keys(components).join(', ')}`);
const names = requested.length ? requested : Object.keys(components);

try {
  const started = Date.now();
  const results = {};
  // A few browsers at a time. The longest components start first.
  const jobs = ['hover-card', 'popover', 'date-picker', 'dropdown-menu', 'combobox', 'select', 'kbd']
    .filter(name => names.includes(name)).flatMap(name => Object.keys(paths).map(pane => ({ name, pane })));
  const errors = [];
  await Promise.all(Array.from({ length: BROWSERS }, async () => {
    for (let job; (job = jobs.shift());) {
      try {
        (results[job.name] ??= {})[job.pane] = await measure(job.pane, job.name);
      } catch (error) {
        errors.push(error);
        jobs.length = 0;
      }
    }
  }));
  if (errors.length) throw errors[0];

  const differences = [];
  const skipped = [];
  for (const name of names) {
    const { reference, dom, gpu } = results[name];
    // Without these the comparison would say nothing.
    for (const [key, record] of reference) {
      if (!key.endsWith(' scrolled')) assert.ok(record.panel, `reference ${name} ${key}: no panel`);
    }
    compare(differences, skipped, components[name], name, reference, 'dom', dom);
    compare(differences, skipped, components[name], name, reference, 'gpu', gpu);
  }

  const content = contentSizes.filter(([name]) => names.includes(name)).map(([, text]) => `  ${text}`);
  if (content.length) console.log(['Sizes that come from the content:', ...content].join('\n'));
  // A skipped id names a trigger; the list names its example.
  const sampleOf = id => id.replace(/\[.*\]/u, '');
  const listed = [...canvasSkips.keys()].filter(id => names.includes(id.split('/')[0]));
  if (skipped.length) {
    console.log(['Canvas scenes skipped:', ...skipped.map(id => `  ${id}: ${canvasSkips.get(sampleOf(id)) ?? 'not listed'}`)].join('\n'));
  }
  for (const d of differences) console.log(`${d.pane} ${d.id} | ${d.part}: expected ${d.expected}, found ${d.found}`);
  console.log(`${((Date.now() - started) / 1000).toFixed(0)} s`);
  // The list is exact: a scene is neither skipped silently nor left in it.
  assert.deepStrictEqual(skipped.map(sampleOf).sort(), listed.sort(), 'the list of canvas scenes to skip is not up to date');
  const count = pane => differences.filter(d => d.pane === pane).length;
  assert.equal(differences.length, 0, `${differences.length} differences (DOM ${count('dom')}, canvas ${count('gpu')})`);
  console.log(`Verified panel placement in DOM and canvas: ${names.join(', ')}`);
} finally {
  closeServer();
}
