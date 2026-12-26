// Measures the parts of one component of a design system in Chrome.
//
//   node measure.mjs <system> <component> [--check] [--dir <folder>] [--out <file>]
//
// Reads <folder>/<system>/system.json and <component>.spec.json, writes
// <component>.json next to them, or to --out. --check fails if that file would
// change.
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

// The functions below run in the page.
function find(selector) {
  const found = document.querySelectorAll(selector);
  if (found.length !== 1) throw new Error(`${selector} matches ${found.length} elements`);
  return found[0];
}

// Each keyframe is read twice, the second time with `probe` as the element's
// own value of what it animates.
function readAnimations(selectors, probe) {
  return selectors.map(selector => {
    const element = find(selector);
    return document.getAnimations()
      .filter(a => a.effect.target === element && !(a instanceof CSSTransition))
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

// Every longhand, with `overrides` set on the element and all its ancestors.
// `bare` reads an element of the same tag, with no attribute, in its place.
function readStyles(selectors, overrides, bare) {
  return selectors.map(selector => {
    const found = find(selector);
    const element = bare ? document.createElement(found.localName) : found;
    if (bare) found.replaceWith(element);
    const chain = [];
    for (let node = element; node; node = node.parentElement) chain.unshift(node);
    const before = chain.map(node => node.getAttribute('style'));
    for (const node of chain) for (const [name, value] of Object.entries(overrides)) node.style.setProperty(name, value);
    for (const a of document.getAnimations()) a instanceof CSSTransition ? a.finish() : a.cancel();
    const computed = getComputedStyle(element);
    const typed = element.computedStyleMap();
    const style = {};
    for (const property of computed) {
      if (property.startsWith('--')) continue;
      let declared = '';
      try { declared = String(typed.get(property) ?? ''); } catch {}
      style[property] = [computed.getPropertyValue(property), declared];
    }
    chain.forEach((node, i) => before[i] === null ? node.removeAttribute('style') : node.setAttribute('style', before[i]));
    if (bare) element.replaceWith(found);
    for (const a of document.getAnimations()) if (a instanceof CSSTransition) a.finish();
    return style;
  });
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
  `(() => { ${find}; return (${fn})(...${JSON.stringify(args)}); })()`;

function colorFrom(value, colors) {
  const match = /^oklab\(([\d.e-]+) ([\d.e-]+) ([\d.e-]+)(?: \/ ([\d.]+))?\)$/.exec(value);
  if (!match) return null;
  const [lightness, a, b, alpha = 1] = match.slice(1).map(v => v === undefined ? v : Number(v));
  const index = Math.round(a * 100) - 1;
  if (Math.abs(lightness - 0.5) > 1e-4 || Math.abs(b) > 1e-4 || Math.abs(a - (index + 1) / 100) > 1e-4) return null;
  return colors[index] ? { token: colors[index], alpha } : null;
}

const pixels = value => /^-?[\d.]+(e[+-]?\d+)?px$/.test(value) ? parseFloat(value) : NaN;

// Says where one computed value comes from, or throws.
function explain(property, [value, declared], recolored, resized, { colors, radius, base, instance, inherited }) {
  const unexplained = reason => new Error(`unexplained property ${property}: ${value} (${reason}). List it in "excluded" with a reason`);
  const colorMoves = recolored !== value;
  const radiusMoves = resized.some(other => other !== value);
  if (value.includes('://')) throw unexplained('holds an address');
  if (instance.includes(property)) return { instance: round(value) };
  if (inherited.includes(property)) return { inherited: round(value) };
  if (colorMoves && radiusMoves) throw unexplained('follows a colour and the radius');
  if (colorMoves) {
    const source = colorFrom(recolored, colors);
    if (!source) throw unexplained(`follows a colour variable inside ${recolored}`);
    return { ...source, alpha: Number(source.alpha.toFixed(4)), value: round(value) };
  }
  if (radiusMoves) {
    const [low, high] = resized.map(pixels);
    const factor = (high - low) / (radiusProbes[1] - radiusProbes[0]);
    if (!(Math.abs(low - factor * radiusProbes[0]) < 0.01 && Math.abs(pixels(value) - factor * base) < 0.01))
      throw unexplained(`is not a factor of ${radius}`);
    return { factor: Number(factor.toFixed(4)), value: round(value) };
  }
  if (pixels(value) > FULL) return 'full';
  if (/\d(px)/.test(value) && /auto|%/.test(declared)) return { result: round(value) };
  return round(value);
}

// The pages to load, and the cells of one part on each of them.
export function pages(system, spec) {
  let axes = [{}];
  for (const [axis, values] of Object.entries(spec.axes)) {
    axes = axes.flatMap(cell => values.map(value => ({ ...cell, [axis]: value })));
  }
  return Object.entries(system.themes).flatMap(([theme, themeQuery]) =>
    Object.entries(system.directions).map(([dir, dirQuery]) => ({
      theme,
      dir,
      query: { ...themeQuery, ...dirQuery },
      cells: spec.states.flatMap(state => axes.map(axis => ({
        axis,
        key: Object.entries({ theme, dir, state, ...axis }).map(pair => pair.join('=')).join(','),
      }))),
    })));
}

export const fill = (template, values) => template.replace(/\{(\w+)\}/g, (all, name) => values[name] ?? all);

async function measure(systemName, component, directory = here) {
  const read = name => JSON.parse(readFileSync(join(directory, systemName, name), 'utf8'));
  const system = read('system.json');
  const spec = read(`${component}.spec.json`);
  const unknown = spec.states.filter(state => state !== 'rest');
  if (unknown.length) throw new Error(`unknown state ${unknown.join(', ')}: only rest can be driven`);

  const { closeServer, evaluate, port, served, withPage } = await import('../measure-input-text.mjs');
  const targets = [
    ...Object.entries(spec.parts).map(([part, { selector }]) => ({ part, selector })),
    ...Object.entries(spec.overrides).map(([name, { part, selector }]) => ({ part, name, selector })),
  ];
  const variables = {}, measured = new Map(), seen = new Set();
  let browser;
  try {
    for (const page of pages(system, spec)) {
      const url = `http://127.0.0.1:${port}/${fill(system.url, { component, ...page.query })}`;
      await withPage(url, async cdp => {
        browser = Number(/\/(\d+)\./.exec((await cdp.send('Browser.getVersion')).product)[1]);
        await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
        await cdp.send('Emulation.setEmulatedMedia', { features: [
          { name: 'prefers-reduced-motion', value: 'no-preference' },
          { name: 'prefers-color-scheme', value: 'light' },
        ] });
        await evaluate(cdp, 'document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))', { awaitPromise: true });
        const values = await evaluate(cdp, inPage(readVariables, system.colors, system.radius));
        const colors = system.colors.filter(name => name in values);
        const base = pixels(values[system.radius]);
        if (Number.isNaN(base)) throw new Error(`${system.radius} is not a length`);
        variables[page.theme] = Object.fromEntries(Object.entries(values).map(([name, value]) => [name, round(value)]));

        const selectors = page.cells.flatMap(cell => targets.map(target => fill(target.selector, cell.axis)));
        const animations = await evaluate(cdp, inPage(readAnimations, selectors, ownProbe));
        const styles = (overrides, bare) => evaluate(cdp, inPage(readStyles, selectors, overrides, bare));
        const plain = await styles({});
        const bare = await styles({}, true);
        const recolored = await styles(Object.fromEntries(colors.map((name, i) => [name, sentinel(i)])));
        const resized = [];
        for (const probe of radiusProbes) resized.push(await styles({ [system.radius]: `${probe}px` }));

        plain.forEach((style, i) => {
          const target = targets[i % targets.length];
          const cell = page.cells[Math.floor(i / targets.length)];
          if (style.direction[0] !== page.dir) throw new Error(`${selectors[i]} is not ${page.dir}`);
          const explained = {}, differs = [];
          const { instance = [], inherited = [] } = spec.parts[target.part];
          for (const [property, read] of Object.entries(style)) {
            seen.add(property);
            if (property in spec.excluded) continue;
            explained[property] = explain(property, read, recolored[i][property][0], resized.map(r => r[i][property][0]),
              { colors, radius: system.radius, base, instance, inherited });
            if (read[0] !== bare[i][property]?.[0]) differs.push(property);
          }
          const id = `${target.part}\n${target.name ?? ''}`;
          if (!measured.has(id)) measured.set(id, new Map());
          measured.get(id).set(cell.key, { style: explained, differs: differs.sort(), animations: animations[i].map(animation) });
        });
      });
    }
  } finally {
    closeServer();
  }
  const unused = Object.keys(spec.excluded).filter(property => !seen.has(property));
  if (unused.length) throw new Error(`excluded but never read: ${unused.join(', ')}`);

  const parts = {};
  for (const [part, { web }] of Object.entries(spec.parts)) {
    const cells = measured.get(`${part}\n`);
    const [base, first] = cells.entries().next().value;
    // Every other cell, overrides included, holds its differences from the first one.
    const difference = ({ style, differs, animations }) => {
      const changed = Object.fromEntries(Object.entries(style).filter(([p, v]) => !isDeepStrictEqual(v, first.style[p])));
      return {
        ...(Object.keys(changed).length && { style: changed }),
        ...(!isDeepStrictEqual(differs, first.differs) && { differs }),
        ...(!isDeepStrictEqual(animations, first.animations) && { animations }),
      };
    };
    parts[part] = {
      web,
      base,
      cells: Object.fromEntries([...cells].map(([key, cell]) => [key, key === base ? cell : difference(cell)])),
      overrides: Object.fromEntries(Object.entries(spec.overrides).filter(([, o]) => o.part === part).map(([name]) =>
        [name, Object.fromEntries([...measured.get(`${part}\n${name}`)].map(([key, cell]) => [key, difference(cell)]))])),
    };
  }
  const bytes = Object.entries(served).map(([path, digests]) => [path, [...digests].sort()]).sort();
  return JSON.stringify(sorted({
    system: systemName,
    component,
    browser,
    pin: pinDigests(system.pin),
    served: sha256(JSON.stringify(bytes)),
    excluded: spec.excluded,
    variables,
    parts,
  }), null, 2) + '\n';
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
