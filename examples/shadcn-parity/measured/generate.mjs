// Writes the Rust values and the DOM rules from the measured data. No browser.
//
//   node generate.mjs [--check] [--dir <folder>] [--root <repository>]
//
// --check writes nothing and fails when a file differs.
//
// Every property is decided by the smallest set of axes that gives it one value
// in every measured cell. In the DOM rules each combination of those axes has
// its own condition, so no rule depends on the order of the rules. Only the
// ones for hover follow the others, for devices with a pointer that hovers.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual, parseArgs } from 'node:util';
import { STATES, cellValues, easing, expand } from './measure.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const stylesheet = 'crates/web/styles.css';
const sides = ['top', 'right', 'bottom', 'left'];
const corners = ['top-left', 'top-right', 'bottom-right', 'bottom-left'].map(c => `border-${c}-radius`);
const transitions = ['transition-behavior', 'transition-delay', 'transition-duration', 'transition-property',
  'transition-timing-function'];
// Longhands that are written as their shorthand when all four agree.
const shorthands = {
  'border-color': sides.map(side => `border-${side}-color`),
  'border-radius': corners,
  'border-width': sides.map(side => `border-${side}-width`),
  margin: sides.map(side => `margin-${side}`),
  padding: sides.map(side => `padding-${side}`),
};
// What the generated animation says.
const animated = ['delay', 'direction', 'duration', 'fill-mode', 'iteration-count', 'name', 'timing-function']
  .map(name => `animation-${name}`);
// Marks of the data for a value that is not the part's own style.
const marks = ['inherited', 'instance', 'result'];
const pascal = name => name.replace(/^--/, '').split('-').map(w => w[0].toUpperCase() + w.slice(1)).join('');
const float = number => Number.isInteger(number) ? number.toFixed(1) : String(number);
const percent = number => `${Number((number * 100).toFixed(4))}%`;

function fail(where, what) {
  throw new Error(`${where}: ${what} cannot be generated`);
}

// The physical property a logical one stands for, in a direction.
function physical(property, dir) {
  const [left, right] = dir === 'ltr' ? ['left', 'right'] : ['right', 'left'];
  const sideOf = { 'block-start': 'top', 'block-end': 'bottom', 'inline-start': left, 'inline-end': right };
  const size = /^(min-|max-)?(inline|block)-size$/.exec(property);
  if (size) return `${size[1] ?? ''}${size[2] === 'inline' ? 'width' : 'height'}`;
  const corner = /^border-(start|end)-(start|end)-radius$/.exec(property);
  if (corner) {
    return `border-${corner[1] === 'start' ? 'top' : 'bottom'}-${corner[2] === 'start' ? left : right}-radius`;
  }
  const edge = /^(.*?)-?((?:block|inline)-(?:start|end))(-.*)?$/.exec(property);
  if (!edge) return property;
  const [, group, logical, rest = ''] = edge;
  return group === 'inset' ? sideOf[logical] : `${group}-${sideOf[logical]}${rest}`;
}

// What makes two read values the same: where they come from, not how they
// resolve in a theme.
function meaning(value) {
  if (Array.isArray(value)) return value.map(layer => ({ ...layer, color: meaning(layer.color) }));
  if (value?.token) return { token: value.token, alpha: value.alpha };
  if (value?.factor !== undefined) return { factor: value.factor };
  return value;
}

// The measured cells of a part with their value on every axis.
function measured(part) {
  return expand(part).map(([key, cell]) => {
    const { state, ...values } = cellValues(key);
    const flags = Object.fromEntries(Object.entries(STATES[state]).map(([name, on]) => [name, String(on)]));
    return { key, at: { ...values, ...flags }, ...cell };
  });
}

// The values each axis takes. An axis with one value decides nothing.
function axesOf(cells) {
  const axes = new Map();
  for (const { at } of cells) {
    for (const [axis, value] of Object.entries(at)) axes.set(axis, (axes.get(axis) ?? new Set()).add(value));
  }
  // Off before on; other values in the order the spec lists them.
  return new Map([...axes].filter(([, values]) => values.size > 1).map(([axis, values]) =>
    [axis, values.has('false') ? [...values].sort() : [...values]]));
}

function* subsets(list, size, from = 0) {
  if (!size) yield [];
  else for (let i = from; i <= list.length - size; i++) {
    for (const rest of subsets(list, size - 1, i + 1)) yield [list[i], ...rest];
  }
}

// The smallest set of axes that gives `value` one result in every cell; of two
// as small, the one with the earlier axes. Returns it with every combination
// of its values.
function decide(cells, axes, value) {
  const names = [...axes.keys()];
  const read = cells.map(cell => [cell.at, JSON.stringify(meaning(value(cell))), value(cell)]);
  for (let size = 0; size <= names.length; size++) {
    for (const chosen of subsets(names, size)) {
      const found = new Map();
      const single = read.every(([at, same, full]) => {
        const id = chosen.map(axis => at[axis]).join();
        if (!found.has(id)) found.set(id, [same, full]);
        return found.get(id)[0] === same;
      });
      if (!single) continue;
      let all = [{}];
      for (const axis of chosen) all = all.flatMap(at => axes.get(axis).map(v => ({ ...at, [axis]: v })));
      return {
        axes: chosen,
        cases: all.map(at => {
          // A combination nothing reaches, such as a disabled part with the
          // focus, has the value it has with that state off.
          let near = at;
          const id = values => chosen.map(axis => values[axis]).join();
          for (const state of ['pressed', 'focus', 'hover']) {
            if (found.has(id(near))) break;
            if (state in near) near = { ...near, [state]: 'false' };
          }
          if (!found.has(id(near))) throw new Error(`no cell for ${JSON.stringify(at)}`);
          return { at, value: found.get(id(near))[1] };
        }),
      };
    }
  }
  throw new Error('two cells with the same axes differ');
}

// The properties of a part that must be generated, each with its value in a
// cell. Whatever sets the part apart from a bare element is here, or is marked
// as something else's, or stops the generator. `lists` name the elements it
// is told apart from: "differs" the reference's own, "target" the DOM's.
function properties(where, cells, lists) {
  const differs = new Set(cells.flatMap(cell => lists.flatMap(list => cell[list] ?? [])));
  const found = new Set();
  for (const property of differs) {
    if (animated.includes(property) && cells.every(cell => cell.animations.length)) continue;
    const names = cells.map(cell => physical(property, cell.at.dir));
    cells.forEach((cell, i) => {
      if (!isDeepStrictEqual(meaning(cell.style[property]), meaning(cell.style[names[i]]))) {
        fail(where, `the property ${property}, which differs from ${names[i]},`);
      }
    });
    // A logical property can stand for another side in another direction.
    for (const name of new Set(names)) found.add(name);
  }
  return [...found].sort().filter(property => {
    const marked = cells.filter(cell => marks.some(mark => cell.style[property]?.[mark] !== undefined));
    if (marked.length && marked.length < cells.length) fail(where, `the property ${property}, a ${Object.keys(marked[0].style[property])[0]} in some cells only,`);
    return !marked.length;
  });
}

// An outer or inner shadow with no offset, blur or spread lies under the box
// or covers none of it: it draws nothing.
const drawn = layers => layers === 'none' ? [] : layers.filter(({ x, y, blur, spread }) =>
  [x, y, blur, spread].some(length => parseFloat(length) !== 0));

const transparent = color => color === 'rgba(0, 0, 0, 0)';

function cssColor(color, variables) {
  if (!color.token) return transparent(color) ? 'transparent' : color;
  const token = `var(${color.token}, ${variables[color.token]})`;
  return color.alpha === 1 ? token : `color-mix(in oklab, ${token} ${percent(color.alpha)}, transparent)`;
}

function cssValue(where, property, value, variables, radius) {
  if (property === 'box-shadow') {
    return drawn(value).map(({ x, y, blur, spread, inset, color }) =>
      `${x} ${y} ${blur} ${spread} ${cssColor(color, variables)}${inset ? ' inset' : ''}`).join(', ') || 'none';
  }
  if (value?.token) return cssColor(value, variables);
  if (value?.factor !== undefined) {
    const length = `var(${radius}, ${variables[radius]})`;
    return value.factor === 1 ? length : `calc(${length} * ${value.factor})`;
  }
  if (value === 'full') return 'calc(infinity * 1px)';
  if (typeof value !== 'string') fail(where, `the property ${property}`);
  return transparent(value) ? 'transparent' : value;
}

// The condition on the element for one value of one axis.
function condition(where, on, axes, axis, value) {
  if (axis === 'theme') return value === 'dark' ? ':is(.dark *)' : ':not(.dark *)';
  if (axis === 'dir') return `:dir(${value})`;
  const listed = on?.[axis] ?? fail(where, `a value that follows ${axis}, which has no selector,`);
  if (listed[value]) return listed[value];
  const others = axes.get(axis).filter(other => other !== value).map(other => listed[other]);
  if (others.some(other => !other)) fail(where, `a selector for ${axis}=${value}`);
  return `:not(${others.join(', ')})`;
}

// Declarations by condition, without their order deciding anything.
function declarations(where, data, part, cells, axes) {
  // A fallback is the light value in every rule, as in the hand-written ones.
  const { light } = data.variables;
  const said = properties(where, cells, ['differs', 'target']);
  // A border style without a width draws a medium border wherever no page
  // style gives the element one.
  for (const side of sides) {
    if (said.includes(`border-${side}-style`) && !said.includes(`border-${side}-width`)) said.push(`border-${side}-width`);
  }
  const found = new Map(said.map(property =>
    [property, decide(cells, axes, cell => property === 'box-shadow' ? drawn(cell.style[property]) : cell.style[property])]));
  for (const [shorthand, longhands] of Object.entries(shorthands)) {
    const all = longhands.map(name => found.get(name));
    if (all.every(one => one && isDeepStrictEqual(one, all[0]))) {
      for (const name of longhands) found.delete(name);
      found.set(shorthand, all[0]);
    }
  }
  const pseudo = /::[\w-]+$/.exec(part.web)?.[0] ?? '';
  const rules = new Map(), hovered = new Map();
  const add = (conditions, text, target = rules) => target.set(conditions, [...target.get(conditions) ?? [], text]);
  for (const [property, { axes: chosen, cases }] of [...found].sort(([a], [b]) => a < b ? -1 : 1)) {
    for (const { at, value } of cases) {
      // A touch leaves `:hover` on what it pressed: without hover, the rule
      // for a resting pointer has to apply.
      const into = at.hover === 'true' ? hovered : rules;
      const conditions = chosen.filter(axis => axis !== 'hover' || at.hover === 'true')
        .map(axis => condition(where, data.on, axes, axis, at[axis])).join('');
      // A pseudo element of the reference's part may be an element of its own,
      // which has no content to say: the DOM's needs some to exist.
      const css = property === 'content' && value === 'normal' && pseudo ? '""'
        : cssValue(where, property, value, light, data.radius);
      add(conditions, `${property}: ${css};`, into);
      // An inline opacity of the node replaces this one: its `calc` multiplies
      // with the property, so both count.
      if (property === 'opacity' && !pseudo) add(conditions, `--mikui-disabled-opacity: ${css};`, into);
    }
  }
  if (pseudo && !found.has('content')) add('', 'content: "";');
  return { rules, hovered, pseudo };
}

function track(where, animation) {
  const { delay, direction, duration, fill, iterations, keyframes } = animation;
  if (delay !== 0 || direction !== 'normal' || fill !== 'none') fail(where, 'an animation with a delay, direction or fill');
  if (!Number.isInteger(duration)) fail(where, `a duration of ${duration} ms`);
  const names = new Set(keyframes.flatMap(frame => Object.keys(frame.properties)));
  const [property] = names;
  const values = keyframes.map(frame => frame.properties[property]);
  if (names.size !== 1 || values.some(v => !Number.isFinite(Number(v?.own ?? v)))) fail(where, 'an animation that is not of one number');
  if (keyframes.some(({ offset }, i) => values[i].own !== undefined && offset > 0 && offset < 1)) fail(where, 'an own value between the ends');
  return { property, duration, iterations, keyframes };
}

function rustColor(where, color) {
  if (color.token) {
    const token = `Token::${pascal(color.token)}`;
    return color.alpha === 1 ? `Color::Token(${token})` : `Color::Tint(${token}, ${float(color.alpha)})`;
  }
  return transparent(color) ? 'Color::Transparent' : fail(where, `the colour ${color}`);
}

const indent = (text, depth = 1) => text.replaceAll('\n', `\n${'    '.repeat(depth)}`);
const literal = (name, fields) => `${name} {\n${fields.map(([field, value]) => `    ${field}: ${indent(value)},\n`).join('')}}`;
const themed = (where, light, dark) => literal('Paint::Themed', [['light', rustColor(where, light)], ['dark', rustColor(where, dark)]]);

function number(where, value) {
  const found = /^(-?[\d.]+)(px)?$/.exec(value?.value ?? value);
  if (!found) fail(where, `the value ${JSON.stringify(value)}`);
  return float(Number(found[1]));
}

function translation(where, value) {
  const offset = text => {
    const found = /^(?:calc\((-?[\d.]+)% ([+-]) ([\d.]+)px\)|(-?[\d.]+)%|(-?[\d.]+)px|0)$/.exec(text);
    if (!found) fail(where, `the translation ${text}`);
    const [, share, sign, length, only, px] = found;
    return literal('Offset', [
      ['fraction', float(Number(share ?? only ?? 0) / 100)],
      ['px', float(Number(px ?? 0) + (length === undefined ? 0 : Number(`${sign}${length}`)))],
    ]);
  };
  const [x, y = '0'] = value === 'none' ? ['0'] : value.split(/ (?![^(]*\))/);
  return literal('Translation', [['x', offset(x)], ['y', offset(y)]]);
}

function seconds(where, text) {
  const found = /^([\d.]+)s$/.exec(text);
  if (!found) fail(where, `the time ${text}`);
  return `Duration::from_millis(${Math.round(Number(found[1]) * 1000)})`;
}

// What the renderers can be told about a part, with the properties each takes.
const concepts = {
  WIDTH: { from: ['width'], type: 'f32', say: (w, [v]) => number(w, v) },
  HEIGHT: { from: ['height'], type: 'f32', say: (w, [v]) => number(w, v) },
  INSET: { from: sides, type: 'Edges', say: (w, list) => literal('Edges', sides.map((side, i) => [side, number(w, list[i])])) },
  PADDING: { from: shorthands.padding, type: 'Edges', say: (w, list) => literal('Edges', sides.map((side, i) => [side, number(w, list[i])])) },
  BORDER_WIDTH: { from: shorthands['border-width'], type: 'f32', equal: true, say: (w, [v]) => number(w, v) },
  BORDER_COLOR: { from: shorthands['border-color'], type: 'Paint', equal: true, themes: true, say: (w, [light], [dark]) => themed(w, light, dark) },
  RADIUS: { from: corners, type: 'Radius', equal: true, say: (w, [v]) => v === 'full' ? 'Radius::Full' : `Radius::Px(${number(w, v)})` },
  FILL: { from: ['background-color'], type: 'Paint', themes: true, say: (w, [light], [dark]) => themed(w, light, dark) },
  SHADOWS: {
    from: ['box-shadow'], type: "&[Shadow]", themes: true,
    say: (w, [light], [dark]) => {
      const [ours, theirs] = [light, dark].map(drawn);
      const geometry = layers => layers.map(({ color, ...rest }) => rest);
      if (!isDeepStrictEqual(geometry(ours), geometry(theirs))) fail(w, 'shadows that change shape with the theme');
      const items = ours.map(({ x, y, blur, spread, inset, color }, i) => literal('Shadow', [
        ['x', number(w, x)], ['y', number(w, y)], ['blur', number(w, blur)], ['spread', number(w, spread)],
        ['inset', String(inset)], ['color', themed(w, color, theirs[i].color)],
      ]));
      return items.length < 2 ? `&[${items.join('')}]` : `&[\n${items.map(item => `    ${indent(item)},\n`).join('')}]`;
    },
  },
  OPACITY: { from: ['opacity'], type: 'f32', say: (w, [v]) => number(w, v) },
  TRANSLATION: { from: ['translate'], type: 'Translation', say: (w, [v]) => translation(w, v) },
  TRANSITION: {
    from: ['transition-property', 'transition-duration', 'transition-timing-function', 'transition-delay'],
    type: 'Transition',
    // The properties named are not always set: "all" is the bare value.
    wants: 'transition-duration',
    say: (w, [names, duration, curve, delay]) => literal('Transition', [
      ['properties', `&[${names.split(', ').map(name => `"${name}"`).join(', ')}]`],
      ['duration', seconds(w, duration)],
      ['delay', seconds(w, delay)],
      ['easing', `[${easing(curve).map(float).join(', ')}]`],
    ]),
  },
};

// The name and the type of the parameter for an axis.
function parameter(axis, values) {
  const boolean = values.every(value => value === 'true' || value === 'false');
  if (axis === 'theme') return { name: 'dark', type: 'bool', say: value => String(value === 'dark') };
  if (axis === 'dir') return { name: 'right_to_left', type: 'bool', say: value => String(value !== 'ltr') };
  return boolean ? { name: axis, type: 'bool', say: value => value }
    : { name: axis, type: pascal(axis), say: value => `${pascal(axis)}::${pascal(value)}`, values };
}

// The items of one part: a constant, or a function of the axes that decide it.
function items(where, constant, cells, axes, wanted, enums, animation, webOnly) {
  const said = new Set();
  const found = [];
  for (const [name, concept] of Object.entries(concepts)) {
    if (!(concept.wants ? [concept.wants] : concept.from).some(property => wanted.includes(property))) continue;
    for (const property of concept.from) said.add(property);
    // The part's own value, beside an animation of the same name.
    const label = animation?.property.toUpperCase() === name ? `OWN_${name}` : name;
    const value = cell => concept.from.map(property => {
      const read = cell.style[property] ?? fail(where, `${name.toLowerCase()} without ${property}`);
      return property === 'box-shadow' ? drawn(read) : read;
    });
    if (concept.equal) {
      for (const cell of cells) {
        if (new Set(value(cell).map(v => JSON.stringify(meaning(v)))).size > 1) fail(where, `unequal ${name.toLowerCase()}`);
      }
    }
    const { axes: chosen, cases } = decide(cells, axes, value);
    // A colour takes both themes at once.
    const rest = concept.themes ? chosen.filter(axis => axis !== 'theme') : chosen;
    const parameters = rest.map(axis => parameter(axis, axes.get(axis)));
    for (const one of parameters) if (one.values) enums.set(one.type, one.values);
    const arms = cases.filter(({ at }) => !concept.themes || at.theme !== 'dark').map(({ at, value: light }) => {
      const dark = cases.find(other => isDeepStrictEqual(other.at, { ...at, ...(chosen.includes('theme') && { theme: 'dark' }) })).value;
      const pattern = rest.map((axis, i) => parameters[i].say(at[axis]));
      return { pattern: pattern.length > 1 ? `(${pattern.join(', ')})` : pattern[0], value: concept.say(where, light, dark) };
    });
    const type = concept.type;
    if (!rest.length) {
      found.push(`pub const ${constant}_${label}: ${type} = ${arms[0].value};\n`);
      continue;
    }
    const signature = parameters.map(one => `${one.name}: ${one.type}`).join(', ');
    const subject = parameters.length > 1 ? `(${parameters.map(one => one.name).join(', ')})` : parameters[0].name;
    const returns = type.startsWith('&') ? type.replace('&', "&'static ") : type;
    const body = arms.map(({ pattern, value }) => `        ${pattern} => ${indent(value, 2)},\n`).join('');
    found.push(`pub const fn ${constant.toLowerCase()}_${label.toLowerCase()}(${signature}) -> ${returns} {
    match ${subject} {
${body}    }
}
`);
  }
  for (const property of wanted) {
    if (!said.has(property) && !(property in webOnly)) fail(where, `the property ${property}`);
  }
  return found;
}

// A part that is one surface in every state is said as one.
function surface(where, cells, axes, wanted, webOnly) {
  const fill = 'background-color';
  if (!wanted.includes(fill) || !wanted.every(p => p === fill || corners.includes(p) || p in webOnly)) return null;
  const paint = decide(cells, axes, cell => cell.style[fill]);
  if (paint.axes.some(axis => axis !== 'theme')) return null;
  if (!axes.has('theme')) fail(where, 'a part without both a light and a dark theme');
  const radius = decide(cells, axes, cell => corners.map(corner => cell.style[corner]));
  if (radius.axes.length || new Set(radius.cases[0].value.map(r => JSON.stringify(r))).size > 1) return null;
  const [light, dark] = ['light', 'dark'].map(theme => paint.cases.find(c => c.at.theme === theme)?.value ?? paint.cases[0].value);
  const length = radius.cases[0].value[0];
  if (length === 'full') return null;
  return `Surface {
    fill: ${indent(themed(where, light, dark))},
    radius: ${number(where, length)},
    stroke: None,
}`;
}

function animations(where, cells) {
  const [first] = cells;
  if (cells.some(cell => !isDeepStrictEqual(cell.animations, first.animations))) fail(where, 'animations that differ between cells');
  if (first.animations.length > 1) fail(where, 'more than one animation');
  return first.animations[0] && track(where, first.animations[0]);
}

function rust(data, source, parts) {
  const enums = new Map();
  const found = parts.flatMap(({ constant, where, cells, axes, animation }) => {
    const wanted = properties(where, cells, ['differs']);
    // Properties of the DOM element alone, each listed with its reason: the
    // rules say them and the values do not.
    const webOnly = data.webOnly ?? {};
    const one = surface(where, cells, axes, wanted, webOnly);
    const list = one ? [`pub const ${constant}_SURFACE: Surface = ${one};\n`]
      : items(where, constant, cells, axes, wanted, enums, animation, webOnly);
    if (!animation) return list;
    const value = read => read.own === undefined ? `Some(${float(Number(read))})` : 'None';
    const frames = animation.keyframes.map(({ offset, easing, properties }) => `        Keyframe {
            offset: ${float(offset)},
            value: ${value(properties[animation.property])},
            easing: [${easing.map(float).join(', ')}],
        },
`).join('');
    const iterations = animation.iterations === 'infinite' ? 'Infinite' : `Count(${float(animation.iterations)})`;
    return [...list, `pub const ${constant}_${animation.property.toUpperCase()}: Animation = Animation {
    duration: Duration::from_millis(${animation.duration}),
    iterations: Iterations::${iterations},
    keyframes: &[
${frames}    ],
};
`];
  });
  const types = [...enums].map(([name, values]) => `#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ${name} {
${values.map(value => `    ${pascal(value)},\n`).join('')}}
`);
  const body = [...types, ...found].join('\n');
  const names = list => list.filter(name => new RegExp(`\\b${name}\\b`).test(body));
  const use = (path, list) => {
    const used = names(list);
    return used.length === 0 ? '' : `use ${path}::${used.length === 1 ? used[0] : `{${used.join(', ')}}`};\n`;
  };
  return `//! Generated from the measured ${data.component} of ${data.system}; do not edit.
//! Source: ${source}

${use('crate::element', ['Edges', 'Offset', 'Paint', 'Radius', 'Shadow', 'Surface', 'Translation'])}${use('crate::motion', ['Animation', 'Iterations', 'Keyframe', 'Transition'])}${use('crate::recipe', ['Color', 'Token'])}${use('std::time', ['Duration'])}
${body}`;
}

function css(data, source, parts) {
  const { light } = data.variables;
  const sheets = parts.map(part => {
    const { suffix, web, cells, axes, animation, where } = part;
    const { rules, hovered, pseudo } = declarations(where, data, part, cells, axes);
    const element = web.slice(0, web.length - pseudo.length);
    const scope = conditions => `:where([data-mikui-root] ${element}${conditions})${pseudo}`;
    const name = `mikui-${data.component}${suffix}`;
    // An animation wins over the inline opacity of the node's transform, so its
    // frames multiply with it. Set here, the value is not inherited.
    const fades = animation?.property === 'opacity';
    if (fades) rules.set('', [...rules.get('') ?? [], '--mikui-node-opacity: 1;']);
    const written = (list, space) => [...list].map(([conditions, lines]) =>
      `${space}${scope(conditions)} {\n${lines.map(line => `${space}  ${line}\n`).join('')}${space}}\n`).join('');
    const text = written(rules, '  ')
      + (hovered.size ? `  @media (hover: hover) {\n${written(hovered, '    ')}  }\n` : '');
    if (!animation) return text;
    // A keyframe left out has the element's own value, and the easing of the
    // shorthand below.
    const bezier = easing => `cubic-bezier(${easing.join(', ')})`;
    const frame = value => fades ? `calc(var(--mikui-node-opacity, 1) * ${value})` : value;
    const frames = animation.keyframes.filter(frame => frame.properties[animation.property].own === undefined)
      .map(({ offset, easing, properties }) =>
        `    ${percent(offset)} { ${animation.property}: ${frame(properties[animation.property])}; animation-timing-function: ${bezier(easing)}; }\n`).join('');
    return `${text}
  @keyframes ${name} {
${frames}  }

  @media (prefers-reduced-motion: no-preference) {
    :where(:root:not([data-mikui-reduced-motion]) [data-mikui-root] ${element})${pseudo} {
      animation: ${name} ${animation.duration}ms ${bezier(animation.keyframes[0].easing)} ${animation.iterations};
    }
  }
`;
  });
  return `/* From ${source}. Do not edit. */
@layer mikui-defaults {
${sheets.join('\n')}}
`;
}

function region(text, component, content) {
  const [start, end] = ['start', 'end'].map(edge => `/* generated: ${component}, ${edge} */`);
  const [before, rest, ...more] = text.split(start);
  const [, after, ...others] = rest?.split(end) ?? [];
  if (after === undefined || more.length || others.length) {
    throw new Error(`${stylesheet} needs exactly one region from "${start}" to "${end}"`);
  }
  return `${before}${start}\n${content}${end}${after}`;
}

const json = path => JSON.parse(readFileSync(path, 'utf8'));

// Every generated file with its content, by path from the repository root.
export function generate(directory = here, root = resolve(here, '../../..')) {
  const files = new Map();
  let styles = readFileSync(join(root, stylesheet), 'utf8');
  const selectors = new Map();
  for (const system of readdirSync(directory).sort()) {
    if (!existsSync(join(directory, system, 'system.json'))) continue;
    const { module, radius } = json(join(directory, system, 'system.json'));
    for (const name of readdirSync(join(directory, system)).sort()) {
      if (name === 'system.json' || !name.endsWith('.json') || name.endsWith('.spec.json')) continue;
      const bytes = readFileSync(join(directory, system, name));
      const data = { ...JSON.parse(bytes), radius };
      // The digest makes a change to any value of the data show in the output.
      const source = `${system}/${name}, sha256 ${createHash('sha256').update(bytes).digest('hex')}`;
      const parts = Object.entries(data.parts).map(([id, part]) => {
        const where = `${system}/${data.component} ${id}`;
        const other = selectors.get(part.web);
        if (other && other !== system) throw new Error(`${where}: ${other} has rules for ${part.web} too`);
        selectors.set(part.web, system);
        const short = id.slice(id.indexOf('/') + 1);
        const cells = measured(part);
        return {
          cells,
          axes: axesOf(cells),
          animation: animations(where, cells),
          where,
          web: part.web,
          constant: short.toUpperCase().replaceAll('-', '_'),
          suffix: short === 'root' ? '' : `-${short}`,
        };
      });
      files.set(`crates/style/src/measured/${module}/${data.component.replaceAll('-', '_')}.rs`, rust(data, source, parts));
      styles = region(styles, data.component, css(data, source, parts));
    }
  }
  files.set(stylesheet, styles);
  return files;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { values } = parseArgs({ options: {
    check: { type: 'boolean' },
    dir: { type: 'string', default: here },
    root: { type: 'string', default: resolve(here, '../../..') },
  } });
  for (const [path, content] of generate(values.dir, values.root)) {
    const file = join(values.root, path);
    if (values.check) {
      if (!existsSync(file) || readFileSync(file, 'utf8') !== content) {
        console.error(`${path} differs from the measured data. Run generate.mjs`);
        process.exitCode = 1;
      }
    } else {
      mkdirSync(dirname(file), { recursive: true });
      writeFileSync(file, content);
    }
  }
}
