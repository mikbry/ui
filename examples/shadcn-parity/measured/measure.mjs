// Measures the parts of one component of a design system in Chrome.
//
//   node measure.mjs <system> <component> [--check] [--dir <folder>] [--out <file>]
//
// Reads <folder>/<system>/system.json and <component>.spec.json, writes
// <component>.json next to them, or to --out. --check fails if that file would
// change. A cell is stored as its difference from the first cell of the same
// part and theme: read it with expand().
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual, parseArgs } from 'node:util';
import { partition } from '../checks.mjs';
import { checkFollowed, checkLengths, lengthProbes, multiple, ownLengths, readLengths } from './lengths.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const root = resolve(here, '..');

// Values no page uses: a variable set to one of these shows where it ends up.
const sentinel = i => `oklab(0.5 ${(i + 1) / 100} 0)`;
// The first two give the factor; a small one gives it where a cap holds them.
const radiusProbes = [100, 200, 2];
// Values no page sets: a keyframe that follows one has the element's own value.
const ownProbe = '0.123';
const ownProbes = { filter: 'blur(0.123px)', transform: 'matrix(1, 0, 0, 1, 0.123, 0)' };
// What a variable that layout writes is set to: what follows it is not style.
const layoutProbes = ['123px', '321px'];
// A larger length only says that the corner is fully round.
const FULL = 1e6;
const INSETS = /^(top|right|bottom|left|inset-.+)$/;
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
function readAnimations(targets, probe, probes) {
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
          if (!['offset', 'computedOffset', 'easing', 'composite'].includes(name)) element.style[name] = probes[name] ?? probe;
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

// Why a driven state is not held: what the page shows where the pointer was sent.
export function lost(element, selector, state, expected, point) {
  const { x, y, width, height } = element.getBoundingClientRect();
  const under = point && document.elementFromPoint(point.x, point.y);
  const seen = { scrollX, scrollY, box: { x, y, width, height }, point, under: under?.outerHTML.slice(0, 200) };
  return new Error(`${selector} is${expected ? ' not' : ''} ${state} ${JSON.stringify(seen)}`);
}

// Every longhand, with `overrides` set on the element and all its ancestors.
// `bare` reads an element of the same tag and type in its place. `declare`
// reads what is declared instead, before layout resolves it: a pseudo element
// has no typed style and is read without a box, which ends `:active`, so this
// comes after every other read. `holds` lists what the driven state must still
// match, before the reads and after them.
function readStyles(targets, overrides, bare, holds, declare) {
  const assert = () => {
    for (const [selector, state, expected, point] of holds) {
      if (find(selector).matches(state) !== expected) throw lost(find(selector), selector, state, expected, point);
    }
  };
  assert();
  // A value set here can change what fits, and so how far a box is scrolled.
  const scrolled = [...document.querySelectorAll('*')].filter(node => node.scrollTop)
    .map(node => [node, node.scrollTop]);
  const styles = targets.map(({ selector, pseudo, from }) => {
    const found = find(selector);
    let element = found;
    if (bare) {
      element = document.createElementNS(found.namespaceURI, found.localName);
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
  for (const [node, top] of scrolled) node.scrollTop = top;
  if (!declare) assert();
  return styles;
}

// Which of `probes` each element takes from its parent: the value is set on the
// parent alone. A pseudo element's parent is its element.
function readFollowers(targets, probes) {
  return targets.map(({ selector, pseudo }) => {
    const element = find(selector);
    const holder = pseudo ? element : element.parentElement;
    const before = holder.getAttribute('style');
    const animations = finish();
    const followed = Object.entries(probes).filter(([name, value]) => {
      holder.style.setProperty(name, value);
      finish();
      const follows = getComputedStyle(element, pseudo).getPropertyValue(name) === value;
      before === null ? holder.removeAttribute('style') : holder.setAttribute('style', before);
      return follows;
    }).map(([name]) => name);
    for (const animation of [...animations, ...finish()]) animation.play();
    return followed;
  });
}

// What two colours mixed by these shares compute to.
function readMix(space, colors, shares) {
  const probe = document.body.appendChild(document.createElement('div'));
  probe.style.color = `color-mix(in ${space}, ${colors[0]} ${shares[0]}%, ${colors[1]} ${shares[1]}%)`;
  const mixed = getComputedStyle(probe).color;
  probe.remove();
  return mixed;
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
    // Only what is inherited matters: a fixed height would let one target lie
    // over the next.
    holder.style.setProperty('height', 'auto');
    const element = holder.appendChild(tag === 'svg'
      ? document.createElementNS('http://www.w3.org/2000/svg', tag) : document.createElement(tag));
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
  `(() => { ${find}; ${finish}; ${lost}; return (${fn})(...${JSON.stringify(args)}); })()`;

function colorFrom(value, colors) {
  const match = /^oklab\(([\d.e-]+) ([\d.e-]+) ([\d.e-]+)(?: \/ ([\d.]+))?\)$/.exec(value);
  if (!match) return null;
  const [lightness, a, b, alpha = 1] = match.slice(1).map(v => v === undefined ? v : Number(v));
  const index = Math.round(a * 100) - 1;
  if (Math.abs(lightness - 0.5) > 1e-4 || Math.abs(b) > 1e-4 || Math.abs(a - (index + 1) / 100) > 1e-4) return null;
  return colors[index] ? { token: colors[index], alpha } : null;
}

// Each sentinel has its own second number, which a mix keeps in proportion:
// `oklch(0.5 0.07 0)`. Returns it, or null for any other colour.
function mixed(value) {
  const match = /^(oklab|oklch)\(([\d.e-]+) ([\d.e-]+) ([\d.e-]+)\)$/.exec(value);
  if (!match) return null;
  const [lightness, amount, third] = match.slice(2).map(Number);
  return Math.abs(lightness - 0.5) < 1e-4 && Math.abs(third) < 1e-4 ? { space: match[1], amount } : null;
}

// The sentinel that one variable is moved to, to see how much of it is in a mix.
const MOVED = 90;

// The two variables a colour mixes and the share of the second, the smaller
// one. `moved` is the recoloured value with each variable moved in turn.
export function mixOf(recolored, moved, colors) {
  const whole = mixed(recolored);
  if (!whole) return null;
  const parts = [];
  for (const [i, token] of colors.entries()) {
    const other = mixed(moved[i]);
    if (!other) return null;
    const share = (other.amount - whole.amount) / ((MOVED - i) / 100);
    if (Math.abs(share) > 1e-3) parts.push({ token, share: Number(share.toFixed(4)) });
  }
  if (parts.length !== 2 || Math.abs(parts[0].share + parts[1].share - 1) > 1e-3) return null;
  const [base, other] = parts.sort((a, b) => b.share - a.share);
  return { mix: [base.token, other.token], share: other.share, space: whole.space };
}

const pixels = value => /^-?[\d.]+(e[+-]?\d+)?px$/.test(value) ? parseFloat(value) : NaN;

// A colour that follows a variable is that variable with an alpha.
function tokenColor(value, recolored, colors) {
  if (recolored === value) return round(value);
  const source = colorFrom(recolored, colors);
  return source && { ...source, alpha: Number(source.alpha.toFixed(4)), value: round(value) };
}

// Says where one computed value comes from, or throws.
function explain(property, [value, declared], recolored, resized, laidOut, { colors, radius, base, instance, inherited, follows, mix }, lengths = []) {
  const unexplained = reason => new Error(`unexplained property ${property}: ${value} (${reason}). List it in "excluded" with a reason`);
  const colorMoves = recolored !== value;
  const radiusMoves = resized.some(other => other !== value);
  if (value.includes('://')) throw unexplained('holds an address');
  if (follows?.includes(property)) return 'inherit';
  if (instance.includes(property)) return { instance: round(value) };
  if (inherited.includes(property)) return { inherited: round(value) };
  // An inset left at `auto` is also a style: that side is not held.
  const left = result => ({ result, ...(declared === 'auto' && INSETS.test(property) && { auto: true }) });
  if (laidOut.some(other => other !== value)) return left(round(value));
  // A computed value that still holds a percentage is relative to the part
  // itself and is style. One that layout resolved to a length follows the
  // container or the content.
  const byLayout = /\d(px)/.test(value) && !value.includes('%') && /auto|%|-content/.test(declared);
  const moved = lengths.filter(({ probed }) => probed.some(other => other !== value));
  if (moved.length) {
    if (declared === 'auto' && property.startsWith('min-')) return declared;
    if (byLayout) return left(round(value));
    if (moved.length > 1 || colorMoves || radiusMoves) throw unexplained('follows two sources');
    const [{ name, probed, own }] = moved;
    return multiple(name, round(value), probed, own, unexplained);
  }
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
  if (colorMoves && mix) return { ...mix, value: round(value) };
  if (colorMoves) {
    const source = tokenColor(value, recolored, colors);
    if (!source) throw unexplained(`follows a colour variable inside ${recolored}`);
    return source;
  }
  if (radiusMoves) {
    const [low, high, small] = resized.map(pixels);
    const capped = low === high && small < low;
    const factor = capped ? small / radiusProbes[2] : (high - low) / (radiusProbes[1] - radiusProbes[0]);
    if (capped) {
      if (!(Math.abs(pixels(value) - Math.min(factor * base, low)) < 0.01)) throw unexplained(`is not a factor of ${radius}`);
      return { factor: Number(factor.toFixed(4)), max: round(resized[0]), value: round(value) };
    }
    if (!(Math.abs(low - factor * radiusProbes[0]) < 0.01 && Math.abs(pixels(value) - factor * base) < 0.01))
      throw unexplained(`is not a factor of ${radius}`);
    return { factor: Number(factor.toFixed(4)), value: round(value) };
  }
  if (pixels(value) > FULL) return 'full';
  // No minimum is declared: that some elements resolve it to 0px says nothing.
  if (declared === 'auto' && property.startsWith('min-')) return declared;
  if (byLayout) return left(round(value));
  // Layout snaps a declared length to its own grid.
  if (Math.abs(pixels(declared) - pixels(value)) < 0.02) return round(declared);
  return round(value);
}

// The values of each state: whether the part is focused by the keyboard, under
// the pointer and held down.
export const STATES = {
  rest: { focus: false, hover: false, pressed: false },
  // In an open panel: the pointer was on the part and has left.
  left: { focus: false, hover: false, pressed: false },
  hover: { focus: false, hover: true, pressed: false },
  focus: { focus: true, hover: false, pressed: false },
  'focus-hover': { focus: true, hover: true, pressed: false },
  pressed: { focus: false, hover: true, pressed: true },
  // Held, with the pointer gone from the part: all a press shows without a
  // pointer that hovers.
  'pressed-away': { focus: false, hover: false, pressed: true },
};

// The state a claim of "impossible" says a state looks like.
const LOOKS_LIKE = { focus: 'rest', 'focus-hover': 'hover' };
const isState = (key, state) => new RegExp(`(^|,)state=${state}(,|$)`).test(key);
const asState = (key, from, to) => key.replace(new RegExp(`(^|,)state=${from}(?=,|$)`), `$1state=${to}`);
const claimed = (spec, state) => !!spec.impossible?.focus && state in LOOKS_LIKE;
// Properties a part's inline style writes: a list, or each with its reason.
const names = listed => Array.isArray(listed) ? listed : Object.keys(listed);
// Pages at once, each in a browser of its own.
const BESIDE = 3;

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
      ...(['lengths', 'highlighted', 'enter', 'leave'].reduce((all, name) => name in base
        ? { ...all, [name]: cell[name] ?? base[name] } : all, {})),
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
  // With a highlight, the pointer and the keyboard mark one item between them.
  const states = spec.states.includes('focus') && spec.states.includes('hover') && !spec.highlighted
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

// The file of a system that says about how many seconds one page of a component
// takes `verify.mjs` in CI, estimated from the times of whole jobs; runners
// differ up to two times. A component that is not named gets `PAGE_DEFAULT`.
const PAGE_SECONDS = 'verify-seconds.json';
const PAGE_DEFAULT = 400;
// The places of a component are compared with its first page.
const POSITIONS_SECONDS = 60;

// A component without "verify" is one page, which has no theme and direction.
export const pageName = (system, component, page) =>
  [`${system}/${component}`, ...(page ? [page.theme, page.dir] : [])].join(' ');

// Every page that `verify.mjs` compares, with its time. Without `wanted`, those
// of all components.
export function verifiedPages(folder, wanted = []) {
  const json = path => JSON.parse(readFileSync(path, 'utf8'));
  return readdirSync(folder).sort().filter(name => existsSync(join(folder, name, 'system.json'))).flatMap(name => {
    const system = json(join(folder, name, 'system.json'));
    const times = join(folder, name, PAGE_SECONDS);
    const known = existsSync(times) ? json(times) : {};
    return readdirSync(join(folder, name)).sort().filter(file => file.endsWith('.spec.json')).flatMap(file => {
      const component = file.slice(0, -'.spec.json'.length);
      const spec = json(join(folder, name, file));
      if (spec.rendered === false || (wanted.length && !wanted.includes(component))) return [];
      const seconds = known[component] ?? PAGE_DEFAULT;
      if (!spec.verify) return [{ name: pageName(name, component), seconds }];
      return pages(system, spec).map((page, i) => ({
        name: pageName(name, component, page),
        seconds: seconds + (i === 0 && spec.verify.positions ? POSITIONS_SECONDS : 0),
      }));
    });
  });
}

// The pages in `count` parts of about the same time.
export const pageParts = (entries, count) => partition(entries, count)
  .map(part => ({ seconds: part.seconds, names: new Set(part.entries.map(entry => entry.name)) }));

// Whether `axis` has every value `when` names.
export const matches = (when = {}, axis) => Object.entries(when).every(([name, value]) => axis[name] === value);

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

// A held pointer that moves off a link starts a native drag. A release sent
// before the browser has begun it leaves a drag that takes all later input.
export const blockDrag = (cdp, evaluate) => evaluate(cdp,
  `window.dragBlocked ??= addEventListener('dragstart', event => event.preventDefault(), true) ?? true`);

// Puts each instance into `state` with the pointer or the keyboard and calls
// `read` with what it must match. `instances` have a `pointer` and a `focus`
// selector. Returns the instances the state could not be reached on.
export async function drive(cdp, evaluate, state, instances, read) {
  const { focus, hover, pressed } = STATES[state];
  const holds = ({ pointer, focus: focused }, point) => [
    [pointer, ':hover', hover, point], [focused, ':focus-visible', focus, point], [pointer, ':active', pressed, point],
  ];
  await park(cdp);
  await evaluate(cdp, 'document.activeElement?.blur(); window.scrollTo(0, 0)');
  if (!focus && !hover && !pressed) {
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
      const point = hover ? await pointAt(cdp, evaluate, instances[i].pointer) : undefined;
      await read(instances[i], holds(instances[i], point));
      left.delete(i);
      await park(cdp);
    }
    await evaluate(cdp, 'document.activeElement?.blur()');
    return [...left].map(i => instances[i]);
  }
  if (pressed) await blockDrag(cdp, evaluate);
  for (const instance of instances) {
    let point = await pointAt(cdp, evaluate, instance.pointer);
    const before = pressed && await evaluate(cdp, settings(instance.focus));
    if (pressed) await mouse(cdp, 'mousePressed', point, { button: 'left', buttons: 1, clickCount: 1 });
    if (pressed && !hover) {
      if (!instance.away) throw new Error(`${state} needs "away" for ${instance.pointer}`);
      point = { x: point.x + instance.away[0], y: point.y + instance.away[1] };
      await mouse(cdp, 'mouseMoved', point, { button: 'left', buttons: 1 });
    }
    await read(instance, holds(instance, point));
    if (pressed) {
      // Released elsewhere, so that nothing is clicked; in place for a part
      // that a held pointer drags.
      if (instance.release !== 'in place' && hover) {
        point = { x: 1, y: 1 };
        await mouse(cdp, 'mouseMoved', point, { button: 'left', buttons: 1 });
      }
      await mouse(cdp, 'mouseReleased', point, { button: 'left', clickCount: 1 });
      await evaluate(cdp, 'document.activeElement?.blur()');
      if (before !== await evaluate(cdp, settings(instance.focus))) {
        throw new Error(`${instance.focus} changed when it was pressed`);
      }
    }
    await park(cdp);
  }
  return [];
}

const KEYS = { ArrowDown: 40, Escape: 27, Home: 36 };
async function press(cdp, key) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: KEYS[key] });
  }
}

async function until(cdp, evaluate, expression, failure) {
  for (let attempt = 0; attempt < 200; attempt++) {
    if (await evaluate(cdp, expression)) return;
    await new Promise(done => setTimeout(done, 25));
  }
  throw new Error(failure);
}
const frames = (cdp, evaluate) => evaluate(cdp,
  'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))', { awaitPromise: true });
const count = selector => inPage(selector => document.querySelectorAll(selector).length, selector);
// Nothing that ends is still running.
const still = () => inPage(() => !document.getAnimations().some(a => !(a instanceof CSSTransition)
  && a.playState === 'running' && a.effect.getTiming().iterations !== Infinity));

// Opens a panel with the pointer on `opening.press`. The panel is the one
// element `opening.panel` matches, once it is open.
export async function open(cdp, evaluate, opening) {
  await park(cdp);
  await evaluate(cdp, 'document.activeElement?.blur(); window.scrollTo(0, 0)');
  const point = await pointAt(cdp, evaluate, opening.press);
  // Sent together: a press held for long is another gesture, and a busy
  // machine can take that long between two calls.
  await Promise.all([
    mouse(cdp, 'mousePressed', point, { button: 'left', buttons: 1, clickCount: 1 }),
    mouse(cdp, 'mouseReleased', point, { button: 'left', clickCount: 1 }),
  ]);
  await until(cdp, evaluate, `${count(opening.panel)} === 1`, `${opening.press} opened no panel ${opening.panel}`);
  // The pointer is left on what opened the panel unless the spec says not.
  if (opening.park) await park(cdp);
  await frames(cdp, evaluate);
}

export async function close(cdp, evaluate, opening) {
  await press(cdp, 'Escape');
  await until(cdp, evaluate, `${count(opening.panel)} === 0`, `${opening.panel} did not close`);
  await until(cdp, evaluate, still(), `${opening.panel} did not stop closing`);
  await frames(cdp, evaluate);
  await park(cdp);
  await evaluate(cdp, 'document.activeElement?.blur()');
}

// Puts an open panel into `state`. Nothing is scrolled: that could resize or
// close the panel.
export async function act(cdp, evaluate, state, pointer, highlighted) {
  const { focus, hover } = STATES[state];
  const point = () => evaluate(cdp, inPage(selector => {
    const element = find(selector);
    const box = element.getBoundingClientRect();
    const at = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
    if (!element.contains(document.elementFromPoint(at.x, at.y))) throw new Error(`the pointer cannot reach ${selector}`);
    return at;
  }, pointer));
  if (hover || state === 'left') {
    await mouse(cdp, 'mouseMoved', await point());
    // The panel moves the focus a moment later. Leaving before it has would
    // leave the focus to chance.
    await until(cdp, evaluate, inPage((selector, mark) => find(selector).matches(mark)
      && find(selector).contains(document.activeElement), pointer, highlighted), `the pointer does not highlight ${pointer}`);
    await frames(cdp, evaluate);
  }
  if (state === 'left') {
    await park(cdp);
    await until(cdp, evaluate, inPage((selector, mark) => !find(selector).matches(mark), pointer, highlighted),
      `${pointer} stays highlighted without the pointer`);
  }
  if (focus) {
    const there = inPage((selector, mark) => find(selector).matches(mark), pointer, highlighted);
    await press(cdp, 'Home');
    for (let step = 0; step < 100 && !await evaluate(cdp, there); step++) await press(cdp, 'ArrowDown');
  }
  await frames(cdp, evaluate);
}

// While held, an animation waits at its start, so that a short one can be
// read. Removing the hold does not start a finished one again.
const hold = () => inPage(() => {
  const sheet = document.head.appendChild(document.createElement('style'));
  sheet.setAttribute('data-hold', '');
  sheet.textContent = '*, *::before, *::after { animation-play-state: paused !important; }';
});

// The held animations of each motion target, which are then run to their end. A
// target that names an animation and shows none is an error.
async function phase(cdp, evaluate, targets) {
  await frames(cdp, evaluate);
  const found = [];
  for (const target of targets) {
    const named = await evaluate(cdp, inPage(selector => {
      const element = document.querySelector(selector);
      return element && getComputedStyle(element).animationName !== 'none';
    }, target.selector));
    const [list] = named === null ? [[]] : await evaluate(cdp, inPage(readAnimations, [target], ownProbe, ownProbes));
    if (named && !list.length) throw new Error(`${target.selector} has an animation that was not caught`);
    found.push(list);
  }
  await evaluate(cdp, inPage(() => {
    for (const a of document.getAnimations()) if (!(a instanceof CSSTransition)
      && a.effect.getTiming().iterations !== Infinity) a.finish();
    document.querySelector('style[data-hold]')?.remove();
  }));
  return found;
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
      const animations = await evaluate(cdp, inPage(readAnimations, list, ownProbe, ownProbes));
      const plain = await read(list, {}, false, holds);
      const recolored = await read(list, Object.fromEntries(colors.map((name, i) => [name, sentinel(i)])), false, holds);
      const resized = [];
      for (const probe of radiusProbes) resized.push(await read(list, { [system.radius]: `${probe}px` }, false, holds));
      const laidOut = [];
      for (const probe of spec.layout ? layoutProbes : []) {
        laidOut.push(await read(list, Object.fromEntries(spec.layout.map(name => [name, probe])), false, holds));
      }
      const variables = Object.keys(spec.lengths ?? {});
      const own = variables.length && await evaluate(cdp, inPage(readLengths, list, variables));
      const probed = {};
      for (const name of variables) {
        probed[name] = [];
        for (const probe of lengthProbes) probed[name].push(await read(list, { [name]: `${probe}px` }, false, holds));
      }
      const marks = spec.highlighted && await evaluate(cdp, inPage((list, mark) =>
        list.map(({ selector }) => find(selector).closest(mark) !== null), list, spec.highlighted));
      const follows = spec.inheritable && await evaluate(cdp, inPage(readFollowers, list, spec.inheritable));
      // A colour that no one variable explains may be a mix of two.
      const mixes = list.map(() => ({}));
      for (const [i, target] of list.entries()) {
        const open = Object.keys(plain[i]).filter(property => !(property in spec.excluded)
          && !follows?.[i].includes(property) && recolored[i][property] !== plain[i][property]
          && mixed(recolored[i][property]) && !colorFrom(recolored[i][property], colors));
        if (!open.length) continue;
        const moved = [];
        for (const name of colors) {
          const overrides = Object.fromEntries(colors.map((other, n) => [other, sentinel(other === name ? MOVED : n)]));
          moved.push((await read([target], overrides, false, holds))[0]);
        }
        for (const property of open) {
          const found = mixOf(recolored[i][property], moved.map(style => style[property]), colors);
          if (!found) continue;
          const again = await evaluate(cdp, inPage(readMix, found.space, found.mix.map(name => values[name]),
            [(1 - found.share) * 100, found.share * 100]));
          if (round(again) === round(plain[i][property])) mixes[i][property] = found;
        }
      }
      // The box of a part that turns is not its own: nothing moves while it is read.
      await evaluate(cdp, inPage(() => { window.moving = finish(); }));
      const rects = await boxes(cdp, list);
      await evaluate(cdp, inPage(() => { for (const animation of window.moving) animation.play(); }));
      const declared = await read(list, {}, false, holds, true);
      return list.map((target, i) => ({
        target, plain: plain[i], declared: declared[i], recolored: recolored[i], resized: resized.map(r => r[i]),
        laidOut: laidOut.map(r => r[i]), animations: animations[i], rect: rects[i],
        ...(own && { own: own[i], probed: Object.fromEntries(variables.map(name => [name, probed[name].map(r => r[i])])) }),
        follows: follows?.[i], mixes: mixes[i],
        ...(marks && { highlighted: marks[i] }),
      }));
    };

    // Every instance of every cell, and what each state reads on them.
    // A combination that no state reaches is not on the page.
    const axes = page.axes.filter(axis => page.cells.some(c => c.axis === axis && !c.unreachable));
    const instances = axes.map(axis => ({
      axis,
      pointer: fill(spec.drive?.pointer ?? '', axis),
      focus: fill(spec.drive?.focus ?? '', axis),
      list: instanceTargets(axis),
      release: spec.release,
      away: spec.away?.find(({ when }) => matches(when, axis))?.by,
      opening: spec.open && matches(spec.open.when, axis)
        ? { press: fill(spec.open.press, axis), panel: fill(spec.open.panel, axis), park: spec.open.park } : null,
    }));
    const moving = instance => instance.list.filter(target => spec.parts[target.part].motion);
    // Runs `job` with the instance's panel open, and returns what the panel's
    // motion targets did on the way in and out.
    const opened = async (instance, job) => {
      const targets = moving(instance);
      if (targets.length) await evaluate(cdp, hold());
      await open(cdp, evaluate, instance.opening);
      const enter = await phase(cdp, evaluate, targets);
      await until(cdp, evaluate, still(), `${instance.opening.panel} did not stop opening`);
      await job();
      if (!targets.length) {
        await close(cdp, evaluate, instance.opening);
        return new Map();
      }
      await evaluate(cdp, hold());
      await press(cdp, 'Escape');
      const leave = await phase(cdp, evaluate, targets);
      await close(cdp, evaluate, instance.opening);
      return new Map(targets.map((target, i) => [target.part, { enter: enter[i], leave: leave[i] }]));
    };
    const found = new Map(), bare = new Map(), contexts = new Map(), motion = new Map();
    for (const instance of instances) {
      if (page.cells.every(c => c.axis !== instance.axis || c.unreachable)) continue;
      const job = async () => {
        bare.set(instance.axis, await read(instance.list, {}, true));
      };
      instance.opening ? await opened(instance, job) : await job();
    }
    for (const state of page.states) {
      const reachable = instances.filter(({ axis }) => !page.cells.find(c => c.state === state && c.axis === axis).unreachable);
      const wanted = reachable.filter(instance => !instance.opening);
      const store = async (instance, holds) => found.set(`${state}\n${JSON.stringify(instance.axis)}`, await variants(instance.list, holds));
      for (const instance of reachable.filter(instance => instance.opening)) {
        const { pointer, opening: { panel } } = instance;
        const marked = state === 'left' ? false : STATES[state].hover || STATES[state].focus ? true : null;
        const phases = await opened(instance, async () => {
          await act(cdp, evaluate, state, pointer, spec.highlighted);
          await store(instance, [[panel, '*', true], ...marked === null ? [] : [[pointer, spec.highlighted, marked]]]);
        });
        for (const [part, value] of phases) motion.set(`${part}\n${state}\n${JSON.stringify(instance.axis)}`, value);
      }
      if (state === 'rest') {
        // Nothing may be under the pointer or focused while it is read.
        await park(cdp);
        await evaluate(cdp, 'document.activeElement?.blur()');
        const still = wanted.flatMap(({ pointer, focus }) => !pointer ? [] :
          [[pointer, ':hover', false], [pointer, ':active', false], [focus, ':focus-visible', false]]);
        const all = await variants(wanted.flatMap(instance => instance.list), still);
        for (const instance of wanted) found.set(`rest\n${JSON.stringify(instance.axis)}`, all.splice(0, instance.list.length));
      } else if (wanted.length) {
        const missed = await drive(cdp, evaluate, state, wanted, store);
        if (missed.length) throw new Error(`${state} never reached ${missed[0].focus}. List it in "unreachable"`);
        // What is called unreachable must be.
        const claimed = instances.filter(instance => !instance.opening && !reachable.includes(instance));
        if (claimed.length && STATES[state].focus) {
          // Reached with everything the state asks for: the keyboard alone does
          // not reach a state that also needs a pointer the element lets through.
          await drive(cdp, evaluate, state, claimed, async (instance, holds) => {
            for (const [selector, matched, expected] of holds) {
              if (await evaluate(cdp, inPage((s, m) => find(s).matches(m), selector, matched)) !== expected) return;
            }
            throw new Error(`${state} reaches ${instance.focus}, which "unreachable" lists`);
          });
        }
      }
    }

    // A press is said to have no state of its own because it opens the panel.
    if (spec.impossible?.pressed) {
      const [instance] = instances.filter(instance => instance.opening
        && !page.cells.find(c => c.state === 'rest' && c.axis === instance.axis).unreachable);
      if (!instance) throw new Error('"impossible" needs a specimen to open');
      await park(cdp);
      const point = await pointAt(cdp, evaluate, instance.opening.press);
      await mouse(cdp, 'mousePressed', point, { button: 'left', buttons: 1, clickCount: 1 });
      await until(cdp, evaluate, `${count(instance.opening.panel)} === 1`,
        `${instance.opening.press} opens nothing while it is held: its pressed state can be measured`);
      await mouse(cdp, 'mouseReleased', point, { button: 'left', clickCount: 1 });
      await close(cdp, evaluate, instance.opening);
    }

    // What each DOM target shows with no rule at all, in each state: a value
    // it does not show by itself has to be said.
    const tags = targets.flatMap(({ webPseudo, target, part, name }) => {
      if (!target) return [];
      const { tag, ...attributes } = target;
      return [{ part, name, pseudo: webPseudo, tag, attributes }];
    });
    const unstyled = new Map();
    if (tags.length) {
      // Each context is read where its part first is.
      for (const instance of instances) {
        const missing = instance.list.filter(target => !contexts.has(target.selectorTemplate));
        if (!missing.length || !bare.has(instance.axis)) continue;
        const job = async () => {
          const read = await evaluate(cdp, inPage(readContexts, missing.map(target => target.selector)));
          missing.forEach((target, n) => contexts.set(target.selectorTemplate, read[n]));
        };
        instance.opening ? await opened(instance, job) : await job();
      }
      const context = tag => {
        const target = targets.find(t => t.part === tag.part && t.name === tag.name);
        if (!contexts.has(target.selector)) throw new Error(`no specimen has ${target.selector}`);
        return contexts.get(target.selector);
      };
      await evaluate(cdp, inPage(barePage, tags.map(t => ({ ...t, context: context(t) })), page.dir));
      const each = tags.map((_, n) => ({ n, pointer: `[data-bare="${n}"]`, focus: `[data-bare="${n}"]` }));
      // A bare element held or focused here would show the browser's own ring,
      // which the reference never draws.
      for (const state of page.states.filter(state => !['left', 'pressed-away'].includes(state) && !claimed(spec, state))) {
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
        const { target } = read;
        const style = read.plain;
        if (style.direction !== page.dir) throw new Error(`${target.selector} is not ${page.dir}`);
        if (!roots.has(target.name)) roots.set(target.name, read.rect);
        const explained = {}, differs = new Set(), unsaid = new Set();
        const { instance: written = [], inherited = [] } = spec.parts[target.part];
        const own = names(written);
        const n = tags.findIndex(t => t.part === target.part && t.name === target.name);
        for (const [property, value] of Object.entries(style)) {
          result.seen.add(property);
          if (property in spec.excluded) continue;
          explained[property] = explain(property, [value, read.declared[property] ?? ''], read.recolored[property],
            read.resized.map(r => r[property]), read.laidOut.map(r => r[property]),
            { colors, radius: system.radius, base, instance: own, inherited,
              follows: read.follows, mix: read.mixes[property] },
            Object.entries(read.probed ?? {}).map(([name, probed]) =>
              ({ name, probed: probed.map(r => r[property]), own: read.own[name] })));
          if (value !== bare.get(cell.axis)[i][property]) differs.add(property);
          const unstyledState = ['left', 'pressed-away'].includes(cell.state) ? 'rest'
            : claimed(spec, cell.state) ? LOOKS_LIKE[cell.state] : cell.state;
          if (n >= 0 && unstyled.get(`${unstyledState}\n${n}`)[property] !== value) unsaid.add(property);
        }
        const id = `${target.part}\n${target.name ?? ''}`;
        if (!result.measured.has(id)) result.measured.set(id, new Map());
        // A border without a width and an outline without a style draw nothing:
        // their values are stored, and do not set the part apart.
        const unpainted = property => {
          const border = /^(border-.+)-(color|style)$/.exec(property);
          return !!spec.unpainted && (border ? style[`${border[1]}-width`] === '0px'
            : /^outline-(?!style)/.test(property) && style['outline-style'] === 'none');
        };
        for (const set of [differs, unsaid]) for (const property of [...set]) if (unpainted(property)) set.delete(property);
        // What the surroundings of the reference happen to have too, and a
        // page of ours may not.
        for (const property of Object.keys(spec.parts[target.part].keep ?? {})) {
          if (!(property in explained)) throw new Error(`${target.part} keeps ${property}, which is never read`);
          differs.add(property);
          unsaid.delete(property);
        }
        const phases = motion.get(`${target.part}\n${cell.state}\n${JSON.stringify(cell.axis)}`);
        result.measured.get(id).set(cell.key, {
          style: explained,
          differs: [...differs].sort(),
          // What the DOM target does not show by itself, beyond that.
          ...(n >= 0 && { target: [...unsaid].filter(property => !differs.has(property)).sort() }),
          animations: read.animations.map(animation),
          box: relative(read.rect, roots.get(target.name)),
          ...ownLengths(spec, target, explained, reads),
          ...(read.highlighted !== undefined && { highlighted: read.highlighted }),
          ...(phases && { enter: phases.enter.map(animation), leave: phases.leave.map(animation) }),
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
    ...Object.fromEntries(['animations', 'box', 'lengths', 'highlighted', 'enter', 'leave']
      .filter(name => !isDeepStrictEqual(cell[name], first[name])).map(name => [name, cell[name]])),
  };
}

async function measure(systemName, component, directory = here) {
  const read = name => JSON.parse(readFileSync(join(directory, systemName, name), 'utf8'));
  const system = read('system.json');
  const spec = read(`${component}.spec.json`);
  const unknown = spec.states.filter(state => !(state in STATES));
  if (unknown.length) throw new Error(`unknown state ${unknown.join(', ')}: it cannot be driven`);
  checkLengths(spec);

  const { closeServer, evaluate, port, served, withPage } = await import('../measure-input-text.mjs');
  // A part's pseudo element on the reference, and on its DOM target.
  // `{specimen}` stands for the spec's selector of one specimen.
  const placed = template => fill(template, { specimen: spec.specimen });
  const targets = [
    ...Object.entries(spec.parts).map(([part, { selector, pseudo, from, target, web, when }]) =>
      ({ part, selector, pseudo, from, target, when, webPseudo: /::[\w-]+$/.exec(web)?.[0] })),
    ...Object.entries(spec.overrides ?? {}).map(([name, { part, selector }]) => ({ part, name, selector })),
  ].map(target => ({ ...target, selector: placed(target.selector) }));
  const drivers = spec.drive && Object.fromEntries(Object.entries(spec.drive)
    .map(([name, selector]) => [name, placed(selector)]));
  const opener = spec.open && { ...spec.open, press: placed(spec.open.press), panel: placed(spec.open.panel) };
  // A part can be on some specimens only.
  const instanceTargets = axis => targets.filter(({ when }) => matches(when, axis)).map(target =>
    ({ ...target, selectorTemplate: target.selector, selector: fill(target.selector, axis) }));
  const list = pages(system, spec);
  const results = new Array(list.length);
  let next = 0;
  try {
    await Promise.all(Array.from({ length: Math.min(BESIDE, list.length) }, async () => {
      while (next < list.length) {
        const i = next++;
        const page = list[i];
        results[i] = await measurePage({ evaluate, withPage }, page, system, { ...spec, drive: drivers, open: opener },
          `http://127.0.0.1:${port}/${fill(system.url, { component: spec.page ?? component, ...page.query })}`,
          targets, instanceTargets).catch(error => { next = list.length; throw error; });
      }
    }));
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

  checkFollowed(spec, measured);
  // What is said to look like another state must.
  for (const [id, cells] of measured) {
    for (const [key, cell] of cells) {
      for (const [state, other] of Object.entries(LOOKS_LIKE)) {
        if (claimed(spec, state) && isState(key, state) && !isDeepStrictEqual(cell, cells.get(asState(key, state, other)))) {
          throw new Error(`"impossible" says ${state} shows nothing, and ${id.trim()} differs at ${key}`);
        }
      }
    }
  }

  // A pressed state that shows nothing hover does not is left out.
  const asHover = key => asState(key, 'pressed', 'hover');
  const pressed = spec.states.includes('pressed') && [...measured.values()].every(cells =>
    [...cells].every(([key, cell]) => !isState(key, 'pressed') || isDeepStrictEqual(cell, cells.get(asHover(key)))));
  if (pressed) for (const cells of measured.values()) for (const key of cells.keys()) if (isState(key, 'pressed')) cells.delete(key);

  const parts = {};
  for (const [part, { web, motion, unmarked, instance, on }] of Object.entries(spec.parts)) {
    const cells = measured.get(`${part}\n`);
    if (!cells) throw new Error(`no specimen has ${part}`);
    const base = {};
    for (const key of cells.keys()) base[cellValues(key).theme] ??= key;
    const first = key => cells.get(base[cellValues(key).theme]);
    parts[part] = {
      web,
      ...(motion && { motion }),
      ...(on && { on }),
      ...(unmarked && { unmarked }),
      ...(instance && !Array.isArray(instance) && { instance }),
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
    ...(spec.lengths && { lengths: spec.lengths }),
    ...(spec.highlighted && { highlighted: spec.highlighted }),
    ...(spec.impossible && { impossible: spec.impossible }),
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

// The angle of a computed `transform`, in degrees from 0 to 360.
export function angleOf(transform) {
  if (transform === 'none') return 0;
  const found = /^matrix\(([^)]*)\)$/.exec(transform)?.[1].split(',').map(Number);
  if (!found) return NaN;
  return (Math.atan2(found[1], found[0]) * 180 / Math.PI + 360) % 360;
}

// How far apart two angles are, in degrees: 359.9 and 0 are 0.1 apart.
export function angleApart(a, b) {
  const apart = Math.abs(a - b) % 360;
  return Math.min(apart, 360 - apart);
}

// The point that stays where it is between two screen matrices [a, b, c, d, e, f]
// of one element, or nothing where they do not differ by a turn.
export function fixedPoint([a, b, c, d, e, f], [g, h, i, j, k, l]) {
  const scale = a * d - b * c;
  const [va, vb, vc, vd] = [d / scale, -b / scale, -c / scale, a / scale];
  const [ve, vf] = [-(va * e + vc * f), -(vb * e + vd * f)];
  // The second after the inverse of the first: what moves the first onto it.
  const m = [g * va + i * vb, h * va + j * vb, g * vc + i * vd, h * vc + j * vd,
    g * ve + i * vf + k, h * ve + j * vf + l];
  const determinant = (1 - m[0]) * (1 - m[3]) - m[2] * m[1];
  if (!(Math.abs(determinant) > 1e-3)) return undefined;
  return [((1 - m[3]) * m[4] + m[2] * m[5]) / determinant,
    (m[1] * m[4] + (1 - m[0]) * m[5]) / determinant];
}
