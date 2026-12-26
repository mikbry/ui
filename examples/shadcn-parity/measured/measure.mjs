// Measures the parts of one component of a design system in Chrome.
//
//   node measure.mjs <system> <component> [--check] [--dir <folder>] [--out <file>]
//
// Reads <folder>/<system>/system.json and <component>.spec.json, writes
// <component>.json next to them, or to --out. --check fails if that file would
// change. A cell is stored as its difference from the first cell of the same
// part and theme: read it with expand().
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual, parseArgs } from 'node:util';

const here = fileURLToPath(new URL('.', import.meta.url));
const root = resolve(here, '..');

// Values no page uses: a variable set to one of these shows where it ends up.
const sentinel = i => `oklab(0.5 ${(i + 1) / 100} 0)`;
const radiusProbes = [100, 200];
// A value no page sets: a keyframe that follows it has the element's own value.
const ownProbe = '0.123';
// A larger length only says that the corner is fully round.
const FULL = 1e6;
// The control points the CSS specification gives its easing keywords.
const EASINGS = {
  linear: [0, 0, 1, 1], ease: [0.25, 0.1, 0.25, 1], 'ease-in': [0.42, 0, 1, 1],
  'ease-out': [0, 0, 0.58, 1], 'ease-in-out': [0.42, 0, 0.58, 1],
};

export const round = text => text.replace(/-?\d+(\.\d+)?(e[+-]?\d+)?(px)?/g, (number, fraction, exponent, px) => {
  if (!fraction && !exponent) return number;
  const value = Number(Number(parseFloat(number).toFixed(px ? 2 : 4)));
  return `${value}${px ?? ''}`;
});

const sorted = value => Array.isArray(value) ? value.map(sorted)
  : value && typeof value === 'object'
    ? Object.fromEntries(Object.keys(value).sort().map(key => [key, sorted(value[key])]))
    : value;

const sha256 = data => createHash('sha256').update(data).digest('hex');

function pinDigests(paths) {
  const files = paths.flatMap(path => statSync(join(root, path)).isDirectory()
    ? readdirSync(join(root, path), { recursive: true }).map(name => `${path}/${name}`)
      .filter(name => statSync(join(root, name)).isFile())
    : [path]);
  return Object.fromEntries(files.sort().map(file => [file, sha256(readFileSync(join(root, file)))]));
}

// One value per line, except that a cell stored as its difference is one line:
// the file stays short and a changed cell is a changed line.
function serialized(data) {
  const lines = [];
  for (const { base, cells, overrides } of Object.values(data.parts)) {
    const first = new Set(Object.values(base));
    for (const stored of [cells, ...Object.values(overrides)]) {
      for (const [key, cell] of Object.entries(stored)) {
        if (stored !== cells || !first.has(key)) stored[key] = `\0${lines.push(JSON.stringify(cell)) - 1}`;
      }
    }
  }
  return JSON.stringify(data, null, 2).replace(/"\\u0000(\d+)"/g, (_, i) => lines[i]) + '\n';
}

export function easing(text) {
  const curve = EASINGS[text] ?? /^cubic-bezier\((.+)\)$/.exec(text)?.[1].split(',').map(Number);
  if (!curve) throw new Error(`easing ${text} is not a cubic-bezier`);
  return curve;
}

function animation({ keyframes, probed, timing }) {
  if (timing.easing !== 'linear') throw new Error(`effect easing ${timing.easing} is not supported`);
  return {
    delay: timing.delay,
    direction: timing.direction,
    duration: timing.duration,
    fill: timing.fill,
    iterations: timing.iterations,
    keyframes: keyframes.map(({ computedOffset, offset, easing: curve, composite, ...properties }, i) => ({
      easing: easing(curve),
      offset: computedOffset,
      properties: Object.fromEntries(Object.entries(properties).map(([name, value]) => {
        const read = round(String(value));
        return [name, probed[i][name] === value ? read : { own: read }];
      })),
    })),
  };
}

// The layers of a computed box-shadow. A layer with no length and a fully
// transparent colour draws nothing and is left out: it only holds a place in
// the list the reference composes.
export function layers(text) {
  if (text === 'none') return [];
  return text.split(/,(?![^()]*\))/).map(layer => {
    const match = /^\s*((?:[a-z-]+\([^()]*\))|#\w+|[a-z]+)\s+(\S+) (\S+) (\S+) (\S+)( inset)?\s*$/.exec(layer);
    if (!match) throw new Error(`unreadable shadow ${layer}`);
    const [, color, x, y, blur, spread, inset] = match;
    return { color, x, y, blur, spread, inset: !!inset };
  }).filter(({ color, x, y, blur, spread }) =>
    !([x, y, blur, spread].every(length => parseFloat(length) === 0) && /^rgba\(.*, 0\)$|\/ 0\)$|^transparent$/.test(color)));
}

// The functions below run in the page.
function find(selector) {
  const found = document.querySelectorAll(selector);
  if (found.length !== 1) throw new Error(`${selector} matches ${found.length} elements`);
  return found[0];
}

// Each keyframe is read twice, the second time with `probe` as the element's
// own value of what it animates.
function readAnimations(targets, probe) {
  return targets.map(({ selector, pseudo }) => {
    const element = find(selector);
    return document.getAnimations()
      .filter(a => a.effect.target === element && (a.effect.pseudoElement ?? null) === (pseudo ?? null)
        && !(a instanceof CSSTransition))
      .map(a => {
        if (a.effect.pseudoElement) throw new Error(`${selector}: animation on a pseudo element`);
        const timing = a.effect.getTiming();
        if (timing.iterations === Infinity) timing.iterations = 'infinite';
        const keyframes = a.effect.getKeyframes();
        const before = element.getAttribute('style');
        for (const name of keyframes.flatMap(Object.keys)) {
          if (!['offset', 'computedOffset', 'easing', 'composite'].includes(name)) element.style[name] = probe;
        }
        const probed = a.effect.getKeyframes();
        before === null ? element.removeAttribute('style') : element.setAttribute('style', before);
        return { timing, keyframes, probed };
      });
  });
}

// Every transition ends at once: what is read is where a state ends up.
// Animations are cancelled, so that a read has the element's own values, and
// are returned to be started again.
function finish() {
  return document.getAnimations().filter(a => {
    if (a instanceof CSSTransition) {
      a.finish();
      return false;
    }
    a.cancel();
    return true;
  });
}

// Every longhand, with `overrides` set on the element and all its ancestors.
// `bare` reads an element of the same tag and type in its place. `declare`
// reads what is declared instead, before layout resolves it: a pseudo element
// has no typed style and is read without a box, which ends `:active`, so this
// comes after every other read. `holds` lists what the driven state must still
// match, before the reads and after them.
function readStyles(targets, overrides, bare, holds, declare) {
  const assert = () => {
    for (const [selector, state, expected] of holds) {
      if (find(selector).matches(state) !== expected) throw new Error(`${selector} is${expected ? ' not' : ''} ${state}`);
    }
  };
  assert();
  const styles = targets.map(({ selector, pseudo, from }) => {
    const found = find(selector);
    let element = found;
    if (bare) {
      element = document.createElement(found.localName);
      if (found.getAttribute('type')) element.setAttribute('type', found.getAttribute('type'));
      found.replaceWith(element);
    }
    const chain = [];
    for (let node = element; node; node = node.parentElement) chain.unshift(node);
    const other = from && !bare ? element.querySelector(`:scope ${from.selector}`) : null;
    if (from && !bare && !other) throw new Error(`${selector} has no ${from.selector}`);
    if (other) chain.push(other);
    const before = chain.map(node => node.getAttribute('style'));
    for (const node of chain) for (const [name, value] of Object.entries(overrides)) node.style.setProperty(name, value);
    const animations = finish();
    const read = (element, pseudo) => {
      const computed = getComputedStyle(element, pseudo);
      return Object.fromEntries([...computed].filter(p => !p.startsWith('--'))
        .map(p => [p, computed.getPropertyValue(p)]));
    };
    let values;
    if (!declare) {
      values = read(element, pseudo);
      if (other) {
        const theirs = read(other);
        for (const property of from.properties) values[property] = theirs[property];
      }
    } else if (pseudo) {
      element.setAttribute('data-declared', '');
      const sheet = document.head.appendChild(document.createElement('style'));
      sheet.textContent = `[data-declared]${pseudo} { display: none !important; }`;
      values = read(element, pseudo);
      sheet.remove();
      element.removeAttribute('data-declared');
    } else {
      values = {};
      const typed = element.computedStyleMap(), theirs = other?.computedStyleMap();
      for (const property of getComputedStyle(element)) {
        try {
          values[property] = String((theirs && from.properties.includes(property) ? theirs : typed).get(property) ?? '');
        } catch {}
      }
    }
    chain.forEach((node, i) => before[i] === null ? node.removeAttribute('style') : node.setAttribute('style', before[i]));
    if (bare) element.replaceWith(found);
    // Putting an element back starts its animations anew.
    for (const animation of [...animations, ...finish()]) animation.play();
    return values;
  });
  if (!declare) assert();
  return styles;
}

// Every longhand of the parent of each element, as a style: what a child of it
// inherits.
function readContexts(selectors) {
  return selectors.map(selector => {
    const style = getComputedStyle(find(selector).parentElement);
    return [...style].filter(p => !p.startsWith('--')).map(p => `${p}: ${style.getPropertyValue(p)}`).join(';');
  });
}

// Replaces the page with DOM targets that no style sheet of the page reaches,
// each inheriting what the reference's part inherits.
function barePage(targets, dir) {
  for (const sheet of document.styleSheets) sheet.disabled = true;
  document.documentElement.dir = dir;
  document.body.replaceChildren();
  targets.forEach(({ tag, attributes, context }, i) => {
    const holder = document.body.appendChild(document.createElement('div'));
    holder.style.cssText = context;
    holder.style.setProperty('padding', '20px');
    const element = holder.appendChild(document.createElement(tag));
    for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
    element.setAttribute('data-bare', i);
    // Something to point at: an empty inline element has no box.
    element.append('x');
    element.tabIndex = 0;
  });
  document.head.appendChild(document.createElement('style')).textContent = '[data-bare]::before, [data-bare]::after { content: "" }';
}

function readVariables(colors, radius) {
  const probe = document.body.appendChild(document.createElement('div'));
  const values = {};
  for (const name of colors) {
    if (!getComputedStyle(probe).getPropertyValue(name)) continue;
    probe.style.color = `var(${name})`;
    values[name] = getComputedStyle(probe).color;
  }
  probe.style.width = `var(${radius})`;
  values[radius] = getComputedStyle(probe).width;
  probe.remove();
  return values;
}

const inPage = (fn, ...args) =>
  `(() => { ${find}; ${finish}; return (${fn})(...${JSON.stringify(args)}); })()`;

function colorFrom(value, colors) {
  const match = /^oklab\(([\d.e-]+) ([\d.e-]+) ([\d.e-]+)(?: \/ ([\d.]+))?\)$/.exec(value);
  if (!match) return null;
  const [lightness, a, b, alpha = 1] = match.slice(1).map(v => v === undefined ? v : Number(v));
  const index = Math.round(a * 100) - 1;
  if (Math.abs(lightness - 0.5) > 1e-4 || Math.abs(b) > 1e-4 || Math.abs(a - (index + 1) / 100) > 1e-4) return null;
  return colors[index] ? { token: colors[index], alpha } : null;
}

const pixels = value => /^-?[\d.]+(e[+-]?\d+)?px$/.test(value) ? parseFloat(value) : NaN;

// A colour that follows a variable is that variable with an alpha.
function tokenColor(value, recolored, colors) {
  if (recolored === value) return round(value);
  const source = colorFrom(recolored, colors);
  return source && { ...source, alpha: Number(source.alpha.toFixed(4)), value: round(value) };
}

// Says where one computed value comes from, or throws.
function explain(property, [value, declared], recolored, resized, { colors, radius, base, instance, inherited }) {
  const unexplained = reason => new Error(`unexplained property ${property}: ${value} (${reason}). List it in "excluded" with a reason`);
  const colorMoves = recolored !== value;
  const radiusMoves = resized.some(other => other !== value);
  if (value.includes('://')) throw unexplained('holds an address');
  if (instance.includes(property)) return { instance: round(value) };
  if (inherited.includes(property)) return { inherited: round(value) };
  if (colorMoves && radiusMoves) throw unexplained('follows a colour and the radius');
  if (property === 'box-shadow') {
    if (radiusMoves) throw unexplained('follows the radius');
    const moved = layers(recolored);
    const found = layers(value);
    if (!found.length) return 'none';
    if (moved.length !== found.length) throw unexplained('has other layers with other colours');
    return found.map(({ color, ...layer }, i) => {
      const source = tokenColor(color, moved[i].color, colors);
      if (!source) throw unexplained(`follows a colour variable inside ${moved[i].color}`);
      return { ...Object.fromEntries(Object.entries(layer).map(([k, v]) => [k, typeof v === 'string' ? round(v) : v])), color: source };
    });
  }
  if (colorMoves) {
    const source = tokenColor(value, recolored, colors);
    if (!source) throw unexplained(`follows a colour variable inside ${recolored}`);
    return source;
  }
  if (radiusMoves) {
    const [low, high] = resized.map(pixels);
    const factor = (high - low) / (radiusProbes[1] - radiusProbes[0]);
    if (!(Math.abs(low - factor * radiusProbes[0]) < 0.01 && Math.abs(pixels(value) - factor * base) < 0.01))
      throw unexplained(`is not a factor of ${radius}`);
    return { factor: Number(factor.toFixed(4)), value: round(value) };
  }
  if (pixels(value) > FULL) return 'full';
  // No minimum is declared: that some elements resolve it to 0px says nothing.
  if (declared === 'auto' && property.startsWith('min-')) return declared;
  // A computed value that still holds a percentage is relative to the part
  // itself and is style. One that layout resolved to a length follows the
  // container or the content.
  if (/\d(px)/.test(value) && !value.includes('%') && /auto|%/.test(declared)) return { result: round(value) };
  // Layout snaps a declared length to its own grid.
  if (Math.abs(pixels(declared) - pixels(value)) < 0.02) return round(declared);
  return round(value);
}

// The values of each state: whether the part is focused by the keyboard, under
// the pointer and held down.
export const STATES = {
  rest: { focus: false, hover: false, pressed: false },
  hover: { focus: false, hover: true, pressed: false },
  focus: { focus: true, hover: false, pressed: false },
  'focus-hover': { focus: true, hover: true, pressed: false },
  pressed: { focus: false, hover: true, pressed: true },
};

export const cellValues = key => Object.fromEntries(key.split(',').map(pair => pair.split('=')));

// A list of property names, stored as what it adds to and drops from another.
const changed = (names = [], first = []) => ({
  add: names.filter(name => !first.includes(name)),
  drop: first.filter(name => !names.includes(name)),
});
const applied = (first = [], { add = [], drop = [] } = {}) =>
  [...first.filter(name => !drop.includes(name)), ...add].sort();

// The stored cells of a part, each with everything the first cell of its theme
// does not differ in. `cells` may be an override's.
export function expand(part, cells = part.cells) {
  return Object.entries(cells).map(([key, cell]) => {
    const first = part.base[cellValues(key).theme];
    const base = part.cells[first];
    const list = name => cells === part.cells && key === first ? base[name] ?? [] : applied(base[name], cell[name]);
    return [key, {
      style: { ...base.style, ...cell.style },
      differs: list('differs'),
      target: list('target'),
      animations: cell.animations ?? base.animations,
      box: cell.box ?? base.box,
    }];
  });
}

// The pages to load, and the cells of one part on each of them.
export function pages(system, spec) {
  let axes = [{}];
  for (const [axis, values] of Object.entries(spec.axes)) {
    axes = axes.flatMap(cell => values.map(value => ({ ...cell, [axis]: value })));
  }
  // Focus and hover together are their own state.
  const states = spec.states.includes('focus') && spec.states.includes('hover')
    ? [...spec.states, 'focus-hover'] : spec.states;
  const unreachable = (state, axis) => (spec.unreachable ?? []).some(entry =>
    Object.entries(entry).every(([name, value]) => ({ state, ...axis })[name] === value));
  return Object.entries(system.themes).flatMap(([theme, themeQuery]) =>
    Object.entries(system.directions).map(([dir, dirQuery]) => ({
      theme,
      dir,
      query: { ...themeQuery, ...dirQuery },
      axes,
      states,
      cells: states.flatMap(state => axes.map(axis => ({
        axis,
        state,
        unreachable: unreachable(state, axis),
        key: Object.entries({ theme, dir, state, ...axis }).map(pair => pair.join('=')).join(','),
      }))),
    })));
}

export const fill = (template, values) => template.replace(/\{(\w+)\}/g, (all, name) => values[name] ?? all);

// Real input. The pointer rests in the corner, which holds nothing.
const mouse = (cdp, type, { x, y }, extra = {}) => cdp.send('Input.dispatchMouseEvent', { type, x, y, ...extra });
const park = cdp => mouse(cdp, 'mouseMoved', { x: 1, y: 1 });
async function tab(cdp) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
  }
}
async function pointAt(cdp, evaluate, selector) {
  const point = await evaluate(cdp, inPage(selector => {
    const element = find(selector);
    element.scrollIntoView({ block: 'center', inline: 'center' });
    const box = element.getBoundingClientRect();
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  }, selector));
  await mouse(cdp, 'mouseMoved', point);
  return point;
}

// What a click would change on the control: a native checkbox changes its
// `checked` property and no attribute.
const settings = selector => inPage(s => {
  const element = document.querySelector(s);
  return JSON.stringify([element.checked ?? null, element.outerHTML]);
}, selector);

// Puts each instance into `state` with the pointer or the keyboard and calls
// `read` with what it must match. `instances` have a `pointer` and a `focus`
// selector. Returns the instances the state could not be reached on.
export async function drive(cdp, evaluate, state, instances, read) {
  const { focus, hover, pressed } = STATES[state];
  const holds = ({ pointer, focus: focused }) => [
    [pointer, ':hover', hover], [focused, ':focus-visible', focus], [pointer, ':active', pressed],
  ];
  await park(cdp);
  await evaluate(cdp, 'document.activeElement?.blur(); window.scrollTo(0, 0)');
  if (!focus && !hover) {
    for (const instance of instances) await read(instance, holds(instance));
    return [];
  }
  if (focus) {
    const left = new Set(instances.keys());
    const walk = inPage(selectors => selectors.findIndex(selector => find(selector) === document.activeElement),
      instances.map(instance => instance.focus));
    const limit = await evaluate(cdp, 'document.querySelectorAll("*").length');
    let first;
    for (let step = 0; step < limit && left.size; step++) {
      await tab(cdp);
      const i = await evaluate(cdp, walk);
      if (i < 0) continue;
      if (i === first) break;
      first ??= i;
      if (hover) await pointAt(cdp, evaluate, instances[i].pointer);
      await read(instances[i], holds(instances[i]));
      left.delete(i);
      await park(cdp);
    }
    await evaluate(cdp, 'document.activeElement?.blur()');
    return [...left].map(i => instances[i]);
  }
  for (const instance of instances) {
    const point = await pointAt(cdp, evaluate, instance.pointer);
    const before = pressed && await evaluate(cdp, settings(instance.focus));
    if (pressed) await mouse(cdp, 'mousePressed', point, { button: 'left', buttons: 1, clickCount: 1 });
    await read(instance, holds(instance));
    if (pressed) {
      // Released elsewhere, so that nothing is clicked.
      await mouse(cdp, 'mouseMoved', { x: 1, y: 1 }, { button: 'left', buttons: 1 });
      await mouse(cdp, 'mouseReleased', { x: 1, y: 1 }, { button: 'left', clickCount: 1 });
      await evaluate(cdp, 'document.activeElement?.blur()');
      if (before !== await evaluate(cdp, settings(instance.focus))) {
        throw new Error(`${instance.focus} changed when it was pressed`);
      }
    }
    await park(cdp);
  }
  return [];
}

// The border box of each target, as laid out and transformed.
export async function boxes(cdp, targets) {
  const found = [];
  for (const { selector, pseudo } of targets) {
    const { result } = await cdp.send('Runtime.evaluate', { expression: `document.querySelector(${JSON.stringify(selector)})` });
    let { node } = await cdp.send('DOM.describeNode', { objectId: result.objectId });
    if (pseudo) node = node.pseudoElements?.find(child => `::${child.pseudoType}` === pseudo);
    if (!node) throw new Error(`${selector} has no ${pseudo}`);
    const { model: { border } } = await cdp.send('DOM.getBoxModel', { backendNodeId: node.backendNodeId });
    const xs = border.filter((_, i) => i % 2 === 0), ys = border.filter((_, i) => i % 2 === 1);
    found.push({ x: Math.min(...xs), y: Math.min(...ys), width: Math.max(...xs) - Math.min(...xs), height: Math.max(...ys) - Math.min(...ys) });
    await cdp.send('Runtime.releaseObject', { objectId: result.objectId });
  }
  return found;
}
const relative = (box, origin) => Object.fromEntries(Object.entries({
  x: box.x - origin.x, y: box.y - origin.y, width: box.width, height: box.height,
}).map(([name, value]) => [name, Number(value.toFixed(2)) + 0]));

// Loads one theme and direction and reads every cell on it.
async function measurePage(tools, page, system, spec, address, targets, instanceTargets) {
  const { evaluate, withPage } = tools;
  const result = { measured: new Map(), seen: new Set() };
  await withPage(address, async cdp => {
    result.browser = Number(/\/(\d+)\./.exec((await cdp.send('Browser.getVersion')).product)[1]);
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await cdp.send('Emulation.setEmulatedMedia', { features: [
      { name: 'prefers-reduced-motion', value: 'no-preference' },
      { name: 'prefers-color-scheme', value: 'light' },
    ] });
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await cdp.send('DOM.enable');
    await park(cdp);
    await evaluate(cdp, 'document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))', { awaitPromise: true });
    if (page.states.some(state => STATES[state].hover) && !await evaluate(cdp, 'matchMedia("(hover: hover)").matches')) {
      throw new Error('this browser has no pointer that hovers');
    }
    const values = await evaluate(cdp, inPage(readVariables, system.colors, system.radius));
    const colors = system.colors.filter(name => name in values);
    const base = pixels(values[system.radius]);
    if (Number.isNaN(base)) throw new Error(`${system.radius} is not a length`);
    result.variables = Object.fromEntries(Object.entries(values).map(([name, value]) => [name, round(value)]));

    const read = async (list, overrides = {}, bare = false, holds = [], declare = false) =>
      evaluate(cdp, inPage(readStyles, list, overrides, bare, holds, declare));
    const variants = async (list, holds) => {
      // First: every read of a style cancels the animations.
      const animations = await evaluate(cdp, inPage(readAnimations, list, ownProbe));
      const plain = await read(list, {}, false, holds);
      const recolored = await read(list, Object.fromEntries(colors.map((name, i) => [name, sentinel(i)])), false, holds);
      const resized = [];
      for (const probe of radiusProbes) resized.push(await read(list, { [system.radius]: `${probe}px` }, false, holds));
      const rects = await boxes(cdp, list);
      const declared = await read(list, {}, false, holds, true);
      return list.map((target, i) => ({
        plain: plain[i], declared: declared[i], recolored: recolored[i], resized: resized.map(r => r[i]),
        animations: animations[i], rect: rects[i],
      }));
    };

    // Every instance of every cell, and what each state reads on them.
    const instances = page.axes.map(axis => ({
      axis,
      pointer: fill(spec.drive?.pointer ?? '', axis),
      focus: fill(spec.drive?.focus ?? '', axis),
      list: instanceTargets(axis),
    }));
    const found = new Map(), bare = new Map();
    for (const instance of instances) bare.set(instance.axis, await read(instance.list, {}, true));
    for (const state of page.states) {
      const wanted = instances.filter(({ axis }) => !page.cells.find(c => c.state === state && c.axis === axis).unreachable);
      const store = async (instance, holds) => found.set(`${state}\n${JSON.stringify(instance.axis)}`, await variants(instance.list, holds));
      if (state === 'rest') {
        // Nothing may be under the pointer or focused while it is read.
        await park(cdp);
        await evaluate(cdp, 'document.activeElement?.blur()');
        const still = wanted.flatMap(({ pointer, focus }) => !pointer ? [] :
          [[pointer, ':hover', false], [pointer, ':active', false], [focus, ':focus-visible', false]]);
        const all = await variants(wanted.flatMap(instance => instance.list), still);
        for (const instance of wanted) found.set(`rest\n${JSON.stringify(instance.axis)}`, all.splice(0, instance.list.length));
      } else {
        const missed = await drive(cdp, evaluate, state, wanted, store);
        if (missed.length) throw new Error(`${state} never reached ${missed[0].focus}. List it in "unreachable"`);
        // What is called unreachable must be.
        const claimed = instances.filter(instance => !wanted.includes(instance));
        if (claimed.length && STATES[state].focus) {
          await drive(cdp, evaluate, state, claimed, instance => {
            throw new Error(`${state} reaches ${instance.focus}, which "unreachable" lists`);
          });
        }
      }
    }

    // What each DOM target shows with no rule at all, in each state: a value
    // it does not show by itself has to be said.
    const tags = targets.flatMap(({ selector, webPseudo, target }, i) => {
      if (!target) return [];
      const { tag, ...attributes } = target;
      return [{ i, pseudo: webPseudo, selector: fill(selector, page.axes[0]), tag, attributes }];
    });
    const unstyled = new Map();
    if (tags.length) {
      const contexts = await evaluate(cdp, inPage(readContexts, tags.map(t => t.selector)));
      await evaluate(cdp, inPage(barePage, tags.map((t, n) => ({ ...t, context: contexts[n] })), page.dir));
      const each = tags.map((_, n) => ({ n, pointer: `[data-bare="${n}"]`, focus: `[data-bare="${n}"]` }));
      for (const state of page.states) {
        const read = async (instance, holds) => unstyled.set(`${state}\n${instance.n}`,
          (await evaluate(cdp, inPage(readStyles, [{ selector: instance.pointer, pseudo: tags[instance.n].pseudo }], {}, false, holds, false)))[0]);
        if ((await drive(cdp, evaluate, state, each, read)).length) throw new Error(`${state} never reached a bare element`);
      }
    }

    // In the order of the cells, whatever order they were read in.
    for (const cell of page.cells) {
      if (cell.unreachable) continue;
      const instance = instances.find(i => i.axis === cell.axis);
      const reads = found.get(`${cell.state}\n${JSON.stringify(cell.axis)}`);
      const roots = new Map();
      reads.forEach((read, i) => {
        const target = targets[i];
        const style = read.plain;
        if (style.direction !== page.dir) throw new Error(`${instance.list[i].selector} is not ${page.dir}`);
        if (!roots.has(target.name)) roots.set(target.name, read.rect);
        const explained = {}, differs = new Set(), unsaid = new Set();
        const { instance: own = [], inherited = [] } = spec.parts[target.part];
        const n = tags.findIndex(t => t.i === i);
        for (const [property, value] of Object.entries(style)) {
          result.seen.add(property);
          if (property in spec.excluded) continue;
          explained[property] = explain(property, [value, read.declared[property] ?? ''], read.recolored[property], read.resized.map(r => r[property]),
            { colors, radius: system.radius, base, instance: own, inherited });
          if (value !== bare.get(cell.axis)[i][property]) differs.add(property);
          if (n >= 0 && unstyled.get(`${cell.state}\n${n}`)[property] !== value) unsaid.add(property);
        }
        const id = `${target.part}\n${target.name ?? ''}`;
        if (!result.measured.has(id)) result.measured.set(id, new Map());
        result.measured.get(id).set(cell.key, {
          style: explained,
          differs: [...differs].sort(),
          // What the DOM target does not show by itself, beyond that.
          ...(n >= 0 && { target: [...unsaid].filter(property => !differs.has(property)).sort() }),
          animations: read.animations.map(animation),
          box: relative(read.rect, roots.get(target.name)),
        });
      });
    }
  });
  return result;
}

// The difference of a cell from the base cell of its theme.
function difference(cell, first) {
  const style = Object.fromEntries(Object.entries(cell.style).filter(([p, v]) => !isDeepStrictEqual(v, first.style[p])));
  return {
    ...(Object.keys(style).length && { style }),
    ...Object.fromEntries(['differs', 'target'].filter(name => !isDeepStrictEqual(cell[name], first[name]))
      .map(name => [name, changed(cell[name], first[name])])),
    ...Object.fromEntries(['animations', 'box']
      .filter(name => !isDeepStrictEqual(cell[name], first[name])).map(name => [name, cell[name]])),
  };
}

async function measure(systemName, component, directory = here) {
  const read = name => JSON.parse(readFileSync(join(directory, systemName, name), 'utf8'));
  const system = read('system.json');
  const spec = read(`${component}.spec.json`);
  const unknown = spec.states.filter(state => !(state in STATES));
  if (unknown.length) throw new Error(`unknown state ${unknown.join(', ')}: it cannot be driven`);

  const { closeServer, evaluate, port, served, withPage } = await import('../measure-input-text.mjs');
  // A part's pseudo element on the reference, and on its DOM target.
  const targets = [
    ...Object.entries(spec.parts).map(([part, { selector, pseudo, from, target, web }]) =>
      ({ part, selector, pseudo, from, target, webPseudo: /::[\w-]+$/.exec(web)?.[0] })),
    ...Object.entries(spec.overrides ?? {}).map(([name, { part, selector }]) => ({ part, name, selector })),
  ].map(target => ({ ...target, selector: fill(target.selector, { specimen: spec.specimen }) }));
  const drivers = spec.drive && Object.fromEntries(Object.entries(spec.drive)
    .map(([name, selector]) => [name, fill(selector, { specimen: spec.specimen })]));
  const instanceTargets = axis => targets.map(({ selector, pseudo, from }) => ({ selector: fill(selector, axis), pseudo, from }));
  const list = pages(system, spec);
  let results;
  try {
    results = await Promise.all(list.map(page => measurePage({ evaluate, withPage }, page, system,
      { ...spec, drive: drivers }, `http://127.0.0.1:${port}/${fill(system.url, { component: spec.page ?? component, ...page.query })}`,
      targets, instanceTargets)));
  } finally {
    closeServer();
  }
  const variables = {}, measured = new Map(), seen = new Set();
  results.forEach((result, i) => {
    variables[list[i].theme] = result.variables;
    for (const [id, cells] of result.measured) measured.set(id, new Map([...measured.get(id) ?? [], ...cells]));
    for (const property of result.seen) seen.add(property);
  });
  const unused = Object.keys(spec.excluded).filter(property => !seen.has(property));
  if (unused.length) throw new Error(`excluded but never read: ${unused.join(', ')}`);
  const apart = new Set([...measured.values()].flatMap(cells => [...cells.values()].flatMap(cell => cell.differs)));
  const idle = Object.keys(spec.webOnly ?? {}).filter(property => !apart.has(property));
  if (idle.length) throw new Error(`in "webOnly" but never apart from a bare element: ${idle.join(', ')}`);

  // A pressed state that shows nothing hover does not is left out.
  const asHover = key => key.replace('state=pressed', 'state=hover');
  const pressed = spec.states.includes('pressed') && [...measured.values()].every(cells =>
    [...cells].every(([key, cell]) => !key.includes('state=pressed') || isDeepStrictEqual(cell, cells.get(asHover(key)))));
  if (pressed) for (const cells of measured.values()) for (const key of cells.keys()) if (key.includes('state=pressed')) cells.delete(key);

  const parts = {};
  for (const [part, { web }] of Object.entries(spec.parts)) {
    const cells = measured.get(`${part}\n`);
    const base = {};
    for (const key of cells.keys()) base[cellValues(key).theme] ??= key;
    const first = key => cells.get(base[cellValues(key).theme]);
    parts[part] = {
      web,
      base,
      cells: Object.fromEntries([...cells].map(([key, cell]) =>
        [key, Object.values(base).includes(key) ? cell : difference(cell, first(key))])),
      overrides: Object.fromEntries(Object.entries(spec.overrides ?? {}).filter(([, o]) => o.part === part).map(([name]) =>
        [name, Object.fromEntries([...measured.get(`${part}\n${name}`)].map(([key, cell]) => [key, difference(cell, first(key))]))])),
    };
  }
  const bytes = Object.entries(served).map(([path, digests]) => [path, [...digests].sort()]).sort();
  return serialized(sorted({
    system: systemName,
    component,
    browser: results[0].browser,
    pin: pinDigests(system.pin),
    served: sha256(JSON.stringify(bytes)),
    excluded: spec.excluded,
    ...(spec.webOnly && { webOnly: spec.webOnly }),
    ...(spec.on && { on: spec.on }),
    ...(pressed && { pressed: 'the same as hover' }),
    variables,
    parts,
  }));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { values, positionals: [system, component] } = parseArgs({
    allowPositionals: true,
    options: { check: { type: 'boolean' }, dir: { type: 'string', default: here }, out: { type: 'string' } },
  });
  if (!component) throw new Error('usage: node measure.mjs <system> <component> [--check] [--out <file>]');
  const file = values.out ?? join(values.dir, system, `${component}.json`);
  const data = await measure(system, component, values.dir);
  if (!values.check) writeFileSync(file, data);
  else if (readFileSync(file, 'utf8') !== data) {
    console.error(`${file} differs from a new measurement`);
    process.exitCode = 1;
  }
}
