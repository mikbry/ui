// The text of every text entry equals the reference's: size, weight, line,
// colour of value, placeholder and caret, and direction, also right to left.
// The canvas is read from what its painters were given: a software WebGPU
// adapter returns blank captures.
//
// Usage: node verify-field-text.mjs [component...] [--pane dom|gpu] [--record]
// --record writes what the reference gave; the canvas and native tests read it.
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const COMPONENTS = ['input', 'card', 'field', 'input-group', 'combobox', 'input-otp'];
const PANES = { reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html' };
const THEMES = ['light', 'dark'];
// Each side of the breakpoint, 768px.
const WIDTHS = [840, 600];
const BROWSERS = 3;
const TYPES = ['text', 'email', 'url', 'tel', 'number', 'password', 'search'];
const RECORD = new URL('./measured/shadcn-nova/input-text.json', import.meta.url);
// The reference's chips example has no `dir` around it, so it computes ltr;
// ours is right to left on purpose.
const OWN_RTL = (component, entry) => component === 'combobox' && entry.example === 'rtl' && entry.chips;
// The reference's textarea there takes half the text colour for its placeholder.
// No public API sets a placeholder colour, so ours stays grey.
const OWN_PLACEHOLDER = (component, entry) => component === 'input-group' && entry.example === 'custom';

const args = process.argv.slice(2);
const record = args.includes('--record');
const at = args.indexOf('--pane');
const onlyPane = at < 0 ? null : args.splice(at, 2)[1];
const chosen = args.filter(arg => arg !== '--record');
for (const name of chosen) assert.ok(COMPONENTS.includes(name), 'unknown component ' + name);
assert.ok(at < 0 || ['dom', 'gpu'].includes(onlyPane), '--pane takes dom or gpu');
assert.ok(!record || !chosen.length, '--record reads every component');
const components = chosen.length ? chosen : COMPONENTS;
const panes = onlyPane ? [onlyPane] : ['dom', 'gpu'];

// In the page. `toRgba` puts any CSS colour in one form.
const toRgba = color => {
  const context = Object.assign(document.createElement('canvas'), { width: 1, height: 1 })
    .getContext('2d', { willReadFrequently: true });
  context.fillStyle = color;
  context.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = context.getImageData(0, 0, 1, 1).data;
  return [r, g, b, a / 255];
};

// In a DOM page: every text entry, at rest or with each one focused in turn.
const readEntries = async (toRgba, focused) => {
  const rows = new Map();
  for (const row of document.querySelectorAll('[data-example], [class*="sample-id-"]')) {
    const id = row.dataset.example ?? [...row.classList].find(name => name.startsWith('sample-id-')).slice(10);
    if (!rows.has(id)) rows.set(id, row);
  }
  const SLOT = '[data-slot=input-otp-slot], .input-otp-slot';
  // A colour part way between two states is neither's.
  const still = document.head.appendChild(document.createElement('style'));
  still.textContent = '*, *::before, *::after, ::placeholder { transition: none !important; }';
  const found = [];
  for (const [example, row] of rows) {
    const entries = [...row.querySelectorAll('input, textarea, ' + SLOT)].filter(el => {
      if (['checkbox', 'radio', 'range', 'hidden', 'button', 'submit'].includes(el.type)) return false;
      // The one input behind the slots of a one-time code.
      if (el.localName === 'input' && el.dataset.slot === 'input-otp') return false;
      return el.getClientRects().length && el.getBoundingClientRect().width > 2
        && !el.closest('[data-name=language-selector]');
    });
    for (const el of entries) {
      const slot = el.matches(SLOT);
      let editor = el;
      // The nearest box of a slot that also holds the input.
      if (slot) {
        let box = el;
        while (!box.querySelector('input')) box = box.parentElement;
        editor = box.querySelector('input');
      }
      if (focused) {
        if (editor.disabled) { found.push(null); continue; }
        // The slots of one code share their editor; styles follow at once.
        if (document.activeElement !== editor) editor.focus({ preventScroll: true });
      }
      const style = getComputedStyle(el);
      let fade = 1;
      for (let node = el; node; node = node.parentElement) fade *= +getComputedStyle(node).opacity;
      const placeholder = !slot && el.placeholder ? getComputedStyle(el, '::placeholder') : null;
      found.push({
        example,
        type: slot ? 'slot' : el.localName === 'textarea' ? 'textarea' : el.type,
        chips: el.dataset.slot === 'combobox-chip-input' || !!el.closest('.combobox-chips, [data-slot=combobox-chips]'),
        empty: !slot && !el.value,
        disabled: !!editor.disabled,
        invalid: el.getAttribute('aria-invalid') === 'true' || editor.getAttribute('aria-invalid') === 'true',
        focused: document.activeElement === editor,
        size: parseFloat(style.fontSize),
        weight: +style.fontWeight,
        line: style.lineHeight === 'normal' ? 'normal' : parseFloat(style.lineHeight),
        color: toRgba(style.color),
        caret: slot ? null : toRgba(style.caretColor === 'auto' ? style.color : style.caretColor),
        direction: style.direction,
        ...(slot && { x: el.getBoundingClientRect().x }),
        fade,
        placeholder: placeholder && {
          size: parseFloat(placeholder.fontSize),
          weight: +placeholder.fontWeight,
          color: toRgba(placeholder.color),
          opacity: +placeholder.opacity,
        },
      });
    }
  }
  document.activeElement?.blur();
  still.remove();
  return found;
};

// In the reference page: one input of each type, with the basic input's class,
// in a right-to-left box.
const readTypes = types => {
  const own = document.querySelector('[data-example=basic] input, .sample-id-basic input');
  const host = document.body.appendChild(Object.assign(document.createElement('div'), { dir: 'rtl' }));
  const found = Object.fromEntries(types.map(type => {
    const input = host.appendChild(Object.assign(document.createElement('input'), { type, className: own.className }));
    return [type, getComputedStyle(input).direction];
  }));
  host.remove();
  return found;
};

const call = (fn, ...rest) => `(${fn})(${[String(toRgba), ...rest.map(value => JSON.stringify(value))].join(', ')})`;
const settle = cdp => evaluate(cdp,
  'document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => setTimeout(done, 250))))',
  { awaitPromise: true });
const resize = async (cdp, width, height) => {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  await settle(cdp);
};
const heightOf = async component => JSON.parse(await readFile(new URL(`./viewer-${component}-rows.json`, import.meta.url)))
  .reduce((sum, row) => sum + row.height, 200);

async function readDom(cdp, job) {
  const { pane, component, theme } = job;
  const out = {};
  const height = await heightOf(component);
  for (const width of WIDTHS) {
    await resize(cdp, width, height);
    const rest = await evaluate(cdp, call(readEntries, false), { awaitPromise: true });
    const focus = await evaluate(cdp, call(readEntries, true), { awaitPromise: true });
    out[width] = { rest, focus };
  }
  if (pane === 'dom') {
    await evaluate(cdp, "document.body.style.fontSize = '20px'");
    await settle(cdp);
    out.larger = await evaluate(cdp, call(readEntries, false), { awaitPromise: true });
  }
  if (component === 'input' && theme === 'light' && !job.language) {
    // Our page's input has its own class.
    out.types = await evaluate(cdp, `(${readTypes})(${JSON.stringify(TYPES)})`);
  }
  return out;
}

// The canvas's controls that hold text, in layout order, as `readEntries` has them.
async function canvasEntries(cdp) {
  const controls = await evaluate(cdp,
    "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_example_controls()))",
    { awaitPromise: true });
  // The one editor behind the slots of a one-time code, and the one under a
  // closed popup, are not seen.
  const unseen = new Set(controls.filter(c => c.kind === 'input-otp-slot' || (c.popup && !c.open)).map(c => c.example));
  return controls.filter(c => c.kind === 'input-otp-slot' || c.kind === 'textarea'
    || (c.kind === 'input' && !unseen.has(c.example)));
}

// The direction of each type on the canvas, from the side of the caret in the
// empty right-to-left input, which takes each kind in turn.
async function canvasTypes(cdp, click) {
  const id = 'input-rtl-api-key';
  const field = async () => (await canvasEntries(cdp)).find(entry => entry.id === id);
  const setKind = kind => evaluate(cdp,
    `import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_set_field_kind(${JSON.stringify(id)}, ${JSON.stringify(kind)}))`,
    { awaitPromise: true });
  const before = await field();
  await click(before);
  const found = {};
  for (const type of TYPES) {
    await setKind(type);
    const { textRect: [x, , width], caretX } = await field();
    found[type] = caretX == null ? 'no caret' : caretX - x > x + width - caretX ? 'rtl' : 'ltr';
  }
  await setKind(before.type);
  return found;
}

async function readGpu(cdp, job, reference) {
  await evaluate(cdp, "import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_with_field_text())", { awaitPromise: true });
  const out = {};
  const height = await heightOf(job.component);
  const mouse = async (x, y) => {
    for (const type of ['mousePressed', 'mouseReleased'])
      await cdp.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
  };
  const key = async (name, code) => {
    for (const type of ['keyDown', 'keyUp'])
      await cdp.send('Input.dispatchKeyEvent', { type, key: name, code: name, windowsVirtualKeyCode: code });
  };
  const frame = () => evaluate(cdp, 'new Promise(done => requestAnimationFrame(() => setTimeout(done, 0)))', { awaitPromise: true });
  let origin;
  // At the end of the box, clear of the chips at its start.
  const clickOn = async entry => {
    const x = origin.x + entry.x + (entry.direction === 'rtl' ? 12 : entry.width - 12);
    await mouse(x, origin.y + entry.y + entry.height / 2);
    await frame();
  };
  for (const width of WIDTHS) {
    await resize(cdp, width, height);
    const rest = await canvasEntries(cdp);
    const focus = [], rtl = [];
    origin = await evaluate(cdp, "(({ x, y }) => ({ x, y }))(document.querySelector('canvas').getBoundingClientRect())");
    for (const [index, entry] of rest.entries()) {
      // A second language compares the right-to-left example only. A click on a
      // file input opens the browser's own chooser. A slot takes no focus of its
      // own, and its text does not change with it.
      if (entry.disabled || entry.type === 'file' || (job.language && entry.example !== 'rtl')) { focus.push(null); continue; }
      if (entry.kind === 'input-otp-slot') { focus.push(entry); continue; }
      await clickOn(entry);
      const now = (await canvasEntries(cdp))[index];
      focus.push(now);
      const theirs = reference[width].rest[index];
      const wanted = theirs && theirs.example === entry.example && (OWN_RTL(job.component, theirs) ? 'rtl' : theirs.direction);
      if (entry.example === 'rtl' && wanted === 'rtl' && theirs.empty && now?.textRect && now.caretX != null) {
        await cdp.send('Input.insertText', { text: 'ab' });
        await frame();
        const typed = (await canvasEntries(cdp))[index];
        const texts = await evaluate(cdp,
          "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_texts()))", { awaitPromise: true });
        const [left, top, across, tall] = typed.textRect;
        // The last painted is what shows: a covered field paints the same text under it.
        const drawn = texts.findLast(t => (t.text === 'ab' || t.text === '••') && t.y >= top - 2 && t.y <= top + tall && t.x >= left - across && t.x <= left + across);
        rtl.push({ index, empty: now, typed, line: drawn?.lines[0] });
        await key('Backspace', 8);
        await key('Backspace', 8);
      }
      // Closes what the click opened, which may cover the next editor.
      if (job.component === 'combobox') {
        await key('Escape', 27);
        await mouse(2, 2);
        await frame();
      }
    }
    out[width] = { rest, focus, rtl };
  }
  if (job.component === 'input' && job.theme === 'light' && !job.language) out.types = await canvasTypes(cdp, clickOn);
  return out;
}

const jobs = [];
for (const component of components) {
  const rtl = (JSON.parse(await readFile(new URL(`./viewer-${component}-rows.json`, import.meta.url))))
    .some(row => row.id === 'rtl');
  for (const theme of THEMES) for (const language of rtl ? [null, 'he'] : [null])
    jobs.push({ component, theme, language });
}
const failures = [];
const seen = Object.fromEntries(panes.map(pane => [pane, new Set()]));
const recorded = {};
let types;

async function read(job, pane, reference) {
  const query = `component=${job.component}&theme=${job.theme}` + (job.language ? `&lang=${job.language}` : '');
  let result;
  await withPage(`http://127.0.0.1:${port}/${PANES[pane]}?${query}`, async cdp => {
    // A steady caret.
    await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    await resize(cdp, WIDTHS[0], await heightOf(job.component));
    result = pane === 'gpu' ? await readGpu(cdp, job, reference) : await readDom(cdp, { ...job, pane });
  });
  return result;
}

const rgba = ([r, g, b, a]) => `rgba(${r}, ${g}, ${b}, ${+a.toFixed(3)})`;
// Allows one step of a canvas's rounding, not the two between muted grey and the browser's.
const sameColor = (a, b) => a.every((value, i) => Math.abs(value - b[i]) <= (i < 3 ? 1 : 1.01 / 255));
const faded = ([r, g, b, a], by) => [r, g, b, a * by];
const bytes = ([r, g, b, a]) => [r * 255, g * 255, b * 255, a].map((v, i) => (i < 3 ? Math.round(v) : v));

// What both panes give, as `[property, reference, ours]`.
function differences(component, pane, theirs, ours) {
  const out = [];
  const check = (name, want, got) => {
    const same = Array.isArray(want) && Array.isArray(got) ? sameColor(want, got)
      : typeof want === 'number' && typeof got === 'number' ? Math.abs(want - got) <= 0.05 : want === got;
    if (!same) out.push([name, Array.isArray(want) ? rgba(want) : want, Array.isArray(got) ? rgba(got) : got]);
  };
  // A file input shows the browser's own text.
  const file = theirs.type === 'file';
  const placeholderColor = (want, got) => {
    if (!OWN_PLACEHOLDER(component, theirs)) check('placeholder color', want, got);
    else if (sameColor(want, got)) out.push(['placeholder color', 'the admitted difference', 'none: remove the exception']);
  };
  if (pane === 'dom') {
    for (const name of ['size', 'weight', 'line', 'disabled', 'invalid']) check(name, theirs[name], ours[name]);
    check('color', faded(theirs.color, theirs.fade), faded(ours.color, ours.fade));
    if (!OWN_RTL(component, theirs)) check('direction', theirs.direction, ours.direction);
    if (theirs.caret && ours.caret && !file) check('caret', faded(theirs.caret, theirs.fade), faded(ours.caret, ours.fade));
    if (theirs.placeholder && ours.placeholder && !file) {
      for (const name of ['size', 'weight', 'opacity'])
        check('placeholder ' + name, theirs.placeholder[name], ours.placeholder[name]);
      const seen = ({ placeholder, fade }) => faded(placeholder.color, placeholder.opacity * fade);
      placeholderColor(seen(theirs), seen(ours));
    } else if (!file) check('placeholder', !!theirs.placeholder, !!ours.placeholder);
    return out;
  }
  const { text } = ours;
  if (!text) return file ? out : [['text', 'painted', 'none']];
  const fade = ours.fade ?? 1;
  for (const name of ['size', 'weight', 'line']) check(name, theirs[name], text[name]);
  check('color', faded(theirs.color, theirs.fade), faded(bytes(text.color), fade));
  if (file) return out;
  if (theirs.caret && !theirs.disabled) check('caret', faded(theirs.caret, theirs.fade), faded(bytes(text.caret), fade));
  // A canvas paints a placeholder only where there is no value.
  if (theirs.placeholder && theirs.empty) {
    const want = theirs.placeholder, got = text.placeholder;
    if (!got) check('placeholder', 'painted', 'none');
    else {
      check('placeholder size', want.size, got.size);
      check('placeholder weight', want.weight, got.weight);
      placeholderColor(faded(want.color, want.opacity * theirs.fade), faded(bytes(got.color), fade));
    }
  }
  return out;
}

// The places of a code's slots, from the left.
const slotOrder = (list, indices) => indices.map((i, place) => [list[i].x, place])
  .sort((a, b) => a[0] - b[0]).map(([, place]) => place).join(' ');

// The canvas's caret and typed text in an empty right-to-left editor.
function rightToLeft({ empty, typed, line }) {
  const out = [];
  const end = ([x, , width]) => x + width;
  const px = value => `${+value.toFixed(1)}px`;
  // A textarea's caret is 1.5px wide: the float needs a little room.
  const gap = end(empty.textRect) - empty.caretX;
  if (!(Math.abs(gap) <= 1.51))
    out.push(['caret of the empty field', `at ${px(end(empty.textRect))}`, `at ${px(empty.caretX)}`]);
  if (!line) return [...out, ['typed "ab"', 'painted', 'not found']];
  const [, left, right] = line, edge = end(typed.textRect), after = edge - typed.caretX;
  if (!(after >= -1.51 && after <= right - left + 1.51))
    out.push(['caret after "ab"', `within ${px(right - left)} left of ${px(edge)}`, `at ${px(typed.caretX ?? NaN)}`]);
  if (!(Math.abs(right - edge) <= 1.51)) out.push(['end of "ab"', px(edge), px(right)]);
  return out;
}

async function run(job) {
  const reference = await read(job, 'reference');
  const { component, theme, language } = job;
  if (reference.types) types = reference.types;
  // A second language is read for its right-to-left example only.
  const wanted = entry => !language || entry.example === 'rtl';
  const labels = list => {
    const count = {}, total = {};
    for (const entry of list) total[entry.example] = (total[entry.example] ?? 0) + 1;
    return list.map(({ example }) => example + (total[example] > 1 ? '#' + (count[example] = (count[example] ?? 0) + 1) : ''));
  };
  if (!language) for (const width of WIDTHS)
    ((recorded[component] ??= {})[width] ??= {})[theme] = reference[width].rest;
  for (const pane of panes) {
    let result;
    try {
      result = await read(job, pane, reference);
    } catch (error) {
      failures.push(`${component}/${theme}${language ? '/' + language : ''} ${pane}: ${error.message.split('\n')[0]}`);
      continue;
    }
    if (result.types) for (const type of TYPES) if (result.types[type] !== reference.types[type])
      failures.push(`input/type-${type}/${theme}/${pane} direction: ${reference.types[type]}, ${result.types[type]}`);
    for (const width of WIDTHS) {
      const where = (example, state) => `${component}/${example}/${theme}/${width}${language ? '/' + language : ''}/${state}/${pane}`;
      const want = reference[width].rest, got = result[width].rest;
      const examples = [...new Set([...want, ...got].filter(wanted).map(entry => entry.example))];
      const names = labels(want);
      for (const example of examples) {
        const indices = list => list.flatMap((entry, i) => entry.example === example ? [i] : []);
        const theirs = indices(want), ours = indices(got);
        if (theirs.length !== ours.length) {
          failures.push(`${where(example, 'rest')} entries: ${theirs.length}, ${ours.length}`);
          continue;
        }
        const slots = theirs.flatMap((i, n) => want[i].type === 'slot' ? [n] : []);
        const [a, b] = [slotOrder(want, slots.map(n => theirs[n])), slotOrder(got, slots.map(n => ours[n]))];
        if (a !== b) failures.push(`${where(example, 'rest')} slot order: ${a}, ${b}`);
        theirs.forEach((i, n) => {
          for (const state of ['rest', 'focus']) {
            const a = reference[width][state][i], b = result[width][state][ours[n]];
            // A disabled entry takes no focus.
            if (!a || !b) continue;
            const full = [state, a.disabled && 'disabled', a.invalid && 'invalid'].filter(Boolean).join('+');
            for (const part of full.split('+')) seen[pane].add(part);
            if (state === 'focus' && a.type !== 'slot') {
              const ours_ = pane === 'gpu' ? b.caretX != null : b.focused;
              if (!a.focused) failures.push(`${where(names[i], full)} focus of the reference: focused, not focused`);
              if (!ours_) failures.push(`${where(names[i], full)} focus: focused, not focused`);
              // The side the caret of an empty editor stands on.
              if (pane === 'gpu' && a.empty && b.caretX != null) {
                const [x, , width] = b.textRect;
                const side = b.caretX - x > x + width - b.caretX ? 'rtl' : 'ltr';
                const wanted = OWN_RTL(component, a) ? 'rtl' : a.direction;
                if (side !== wanted) failures.push(`${where(names[i], full)} direction: ${wanted}, ${side}`);
              }
            }
            for (const [name, m, o] of differences(component, pane, a, b))
              failures.push(`${where(names[i], full)} ${name}: ${m}, ${o}`);
          }
        });
      }
      const ourNames = labels(got);
      for (const found of result[width].rtl ?? []) {
        for (const [name, m, o] of rightToLeft(found))
          failures.push(`${where(ourNames[found.index], 'focus')} ${name}: ${m}, ${o}`);
      }
    }
    if (result.larger) {
      const before = result[WIDTHS[1]].rest;
      // Read at the last width, with larger text on the page.
      const where = (name, property) => `${component}/${name}/${theme}/${WIDTHS[1]}${language ? '/' + language : ''}/rest/${pane} ${property} on a page with 20px text`;
      labels(before).forEach((name, i) => {
        const a = before[i], b = result.larger[i];
        if (!wanted(a)) return;
        for (const property of ['size', 'line']) if (a[property] !== b?.[property])
          failures.push(`${where(name, property)}: ${a[property]}, ${b?.[property]}`);
        if (a.placeholder && a.placeholder.size !== b?.placeholder?.size)
          failures.push(`${where(name, 'placeholder size')}: ${a.placeholder.size}, ${b?.placeholder?.size}`);
      });
    }
  }
}

// The name of the theme's colour that `color` is, or the colour itself.
async function tokensOf(theme) {
  let tokens;
  await withPage(`http://127.0.0.1:${port}/${PANES.reference}?component=input&theme=${theme}`, async cdp => {
    tokens = await evaluate(cdp, `(${(toRgba) => ['foreground', 'muted-foreground', 'card-foreground', 'destructive', 'primary']
      .map(name => [name, toRgba(getComputedStyle(document.documentElement).getPropertyValue('--' + name).trim())])})(${toRgba})`);
  });
  return color => tokens.find(([, value]) => sameColor(value, color))?.[0]
    ?? tokens.filter(([, value]) => sameColor(value.slice(0, 3).concat(1), color.slice(0, 3).concat(1)))
      .map(([name]) => `${name}/${+color[3].toFixed(2)}`)[0]
    ?? rgba(color);
}

// What the reference gave, with the colours of both themes by name.
async function recording() {
  const names = Object.fromEntries(await Promise.all(THEMES.map(async theme => [theme, await tokensOf(theme)])));
  const both = (width, component, i, color) => Object.fromEntries(THEMES.map(theme =>
    [theme, names[theme](color(recorded[component][width][theme][i]))]));
  const sorted = value => Array.isArray(value) ? value.map(sorted)
    : value && typeof value === 'object' ? Object.fromEntries(Object.keys(value).sort().map(key => [key, sorted(value[key])]))
      : value;
  return sorted({
    components: Object.fromEntries(components.map(component => [component,
      Object.fromEntries(WIDTHS.map(width => {
        const examples = {};
        recorded[component]?.[width]?.light.forEach((entry, i) => {
          (examples[entry.example] ??= []).push({
            type: entry.type,
            ...(entry.disabled && { disabled: true }),
            ...(entry.invalid && { invalid: true }),
            size: entry.size,
            line: entry.line,
            weight: entry.weight,
            direction: entry.direction,
            color: both(width, component, i, e => e.color),
            ...(entry.caret && { caret: both(width, component, i, e => e.caret) }),
            ...(entry.placeholder && { placeholder: {
              size: entry.placeholder.size,
              weight: entry.placeholder.weight,
              opacity: entry.placeholder.opacity,
              color: both(width, component, i, e => e.placeholder.color),
            } }),
          });
        });
        return [width, examples];
      }))])),
    ...(types && { types }),
  });
}

try {
  const queue = [...jobs];
  await Promise.all(Array.from({ length: BROWSERS }, async () => {
    for (let job; (job = queue.shift());) {
      try {
        await run(job);
      } catch (error) {
        failures.push(`${job.component}/${job.theme}${job.language ? '/' + job.language : ''}: ${error.message.split('\n')[0]}`);
      }
    }
  }));
  const live = await recording();
  if (record) {
    await writeFile(RECORD, JSON.stringify(live, null, 1) + '\n');
    console.log('recorded ' + RECORD.pathname.split('/shadcn-parity/')[1]);
  } else {
    const kept = JSON.parse(await readFile(RECORD));
    for (const component of components) for (const width of WIDTHS) {
      const [a, b] = [kept.components[component]?.[width] ?? {}, live.components[component][width]];
      for (const example of new Set([...Object.keys(a), ...Object.keys(b)]))
        if (JSON.stringify(a[example]) !== JSON.stringify(b[example]))
          failures.push(`${component}/${example}/${width} record: recorded ${JSON.stringify(a[example])}, live ${JSON.stringify(b[example])}`);
    }
    if (types && JSON.stringify(kept.types) !== JSON.stringify(live.types))
      failures.push(`types record: recorded ${JSON.stringify(kept.types)}, live ${JSON.stringify(live.types)}`);
  }
  if (!chosen.length) for (const pane of panes)
    for (const state of ['rest', 'focus', 'disabled', 'invalid'])
      if (!seen[pane].has(state)) failures.push(`${pane}: no ${state} entry was compared`);
} finally {
  closeServer();
}
for (const failure of failures.sort()) console.log(failure);
console.log(`${failures.length} difference(s)`);
process.exitCode = failures.length ? 1 : 0;
