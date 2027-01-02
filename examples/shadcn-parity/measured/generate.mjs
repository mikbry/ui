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
import { followedLengths, shape } from './shapes.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const stylesheet = 'crates/web/styles.css';
// The root of a tree, and what holds its parts outside it.
const panels = ':is([data-mikui-root], .mikui-dialog, .mikui-drawer, .mikui-sheet, .mikui-toast-viewport, .mikui-hover-card-content)';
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
// A size that layout decides in some cells only is `auto` in those.
const SIZE = /^(min-)?(width|height|inline-size|block-size)$/;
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
  // Shadow layers, or one value for each property of a concept.
  if (Array.isArray(value)) return value.map(one => typeof one === 'object' ? { ...one, color: meaning(one.color) } : one);
  if (value?.token) return { token: value.token, alpha: value.alpha };
  if (value?.follows !== undefined) return { follows: value.follows, factor: value.factor };
  if (value?.mix) return { mix: value.mix, share: value.share, space: value.space };
  if (value?.factor !== undefined) return { factor: value.factor, max: value.max };
  return value;
}

// The measured cells of a part with their value on every axis.
function measured(part) {
  return expand(part).map(([key, cell]) => {
    const { state, ...values } = cellValues(key);
    // Read on the element, and before the states that bring it about.
    if (cell.highlighted !== undefined) values.highlighted = String(cell.highlighted);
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
          for (const state of ['pressed', 'hover', 'focus', 'highlighted']) {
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
      const [logical, side] = [cell.style[property], cell.style[names[i]]]
        .map(value => value?.auto || (SIZE.test(property) && value?.result !== undefined) ? 'auto' : value);
      if (!isDeepStrictEqual(meaning(logical), meaning(side))) {
        fail(where, `the property ${property}, which differs from ${names[i]},`);
      }
    });
    // A logical property can stand for another side in another direction.
    for (const name of new Set(names)) found.add(name);
  }
  return [...found].sort().filter(property => {
    // An inset that is held in some cells only is `auto` in the others.
    if (cells.some(cell => cell.style[property]?.auto) && cells.some(cell => cell.style[property]?.result === undefined)) {
      for (const cell of cells) if (cell.style[property].auto) cell.style = { ...cell.style, [property]: 'auto' };
    }
    const decided = cell => cell.style[property]?.result !== undefined;
    if (SIZE.test(property) && cells.some(decided) && !cells.every(decided)) {
      for (const cell of cells.filter(decided)) cell.style = { ...cell.style, [property]: 'auto' };
    }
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
  if (color === 'inherit') return color;
  if (color.mix) {
    const [base, other] = color.mix.map(name => `var(${name}, ${variables[name]})`);
    return `color-mix(in ${color.space}, ${base}, ${other} ${percent(color.share)})`;
  }
  if (!color.token) return transparent(color) ? 'transparent' : color;
  const token = `var(${color.token}, ${variables[color.token]})`;
  return color.alpha === 1 ? token : `color-mix(in oklab, ${token} ${percent(color.alpha)}, transparent)`;
}

function cssValue(where, property, value, variables, { radius, radii, followed }) {
  if (property === 'box-shadow') {
    return drawn(value).map(({ x, y, blur, spread, inset, color }) =>
      `${x} ${y} ${blur} ${spread} ${cssColor(color, variables)}${inset ? ' inset' : ''}`).join(', ') || 'none';
  }
  if (value?.token || value?.mix) return cssColor(value, variables);
  if (value?.follows !== undefined) {
    const { web, value: own } = followed[value.follows];
    const length = `var(${web}, ${own})`;
    return value.factor === 1 ? length : `calc(${length} * ${value.factor})`;
  }
  if (value?.factor !== undefined) {
    const length = `var(${radius}, ${variables[radius]})`;
    const own = value.factor === 1 ? length : `calc(${length} * ${value.factor})`;
    // A theme's own variable for this step comes first.
    const step = radii?.[value.factor];
    const scaled = step ? `var(${step}, ${own})` : own;
    return value.max ? `min(${scaled}, ${value.max})` : scaled;
  }
  if (value === 'full') return 'calc(infinity * 1px)';
  if (typeof value !== 'string') fail(where, `the property ${property}`);
  // Chrome says this for `flex-start`, and others do not read it.
  if (value === 'flow-start') return 'flex-start';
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

// The values of an axis in `combines` can hold together, as an icon at each
// end does. A property then follows the presence of one of them at most.
function combined(where, combines = [], chosen, cases) {
  return combines.filter(axis => chosen.includes(axis)).reduce((list, axis) => {
    const groups = new Map();
    for (const one of list) {
      const { [axis]: _, ...others } = one.at;
      const id = JSON.stringify([others, one.without]);
      groups.set(id, [...groups.get(id) ?? [], one]);
    }
    return [...groups.values()].flatMap(group => {
      const { [axis]: _, ...others } = group[0].at;
      const [first, second, third] = [...new Set(group.map(one => JSON.stringify(one.value)))]
        .map(value => group.filter(one => JSON.stringify(one.value) === value));
      if (!second) return [{ ...first[0], at: others }];
      const alone = [second, first].find(same => same.length === 1);
      if (third || !alone) fail(where, `a value that follows more than the presence of one ${axis}`);
      const rest = alone === first ? second : first;
      return [alone[0], { ...rest[0], at: others, without: { ...rest[0].without, [axis]: alone[0].at[axis] } }];
    });
  }, cases);
}

// Declarations by condition, without their order deciding anything.
// A line height goes on to the elements inside, which may have a text size of
// their own: as a ratio it follows that size, as lengths do not.
function lineHeight(style) {
  const [line, size] = [style['line-height'], style['font-size']]
    .map(value => /^[\d.]+px$/.test(value) ? parseFloat(value) : NaN);
  return line && size ? `calc(${line} / ${size})` : style['line-height'];
}

function styled(property, style) {
  if (property === 'box-shadow') return drawn(style[property]);
  return property === 'line-height' ? lineHeight(style) : style[property];
}

function declarations(where, data, part, cells, axes) {
  // A fallback is the light value in every rule, as in the hand-written ones.
  const { light } = data.variables;
  const said = properties(where, cells, ['differs', 'target']);
  // A border style without a width draws a medium border wherever no page
  // style gives the element one.
  for (const side of sides) {
    if (said.includes(`border-${side}-style`) && !said.includes(`border-${side}-width`)) said.push(`border-${side}-width`);
  }
  // A part inside another is marked through it.
  const on = { ...data.on, ...part.on };
  // Named in the positive selector, so that the one for "not pressed" still
  // matches an inert element and gives it the look at rest.
  for (const state of part.inert ? ['hover', 'pressed'] : []) {
    if (on[state]) on[state] = { ...on[state], true: `${on[state].true}:not(${part.inert})` };
  }
  const found = new Map(said.map(property =>
    [property, decide(cells, axes, cell => styled(property, cell.style))]));
  for (const [shorthand, longhands] of Object.entries(shorthands)) {
    const all = longhands.map(name => found.get(name));
    if (all.every(one => one && isDeepStrictEqual(one, all[0]))) {
      for (const name of longhands) found.delete(name);
      found.set(shorthand, all[0]);
    }
  }
  // The part that sets a variable declares ours.
  for (const [variable, { part: setter, web }] of Object.entries(data.followed)) {
    if (setter === part.id) found.set(web, decide(cells, axes, cell => cell.lengths[variable]));
  }
  for (const [property, { axes: chosen }] of found) {
    const unmarked = chosen.find(axis => part.unmarked?.includes(axis));
    if (unmarked) fail(where, `the property ${property}, which follows ${unmarked}, not marked on this element,`);
  }
  const pseudo = /::[\w-]+$/.exec(part.web)?.[0] ?? '';
  const rules = new Map(), hovered = new Map();
  const add = (conditions, text, target = rules) => target.set(conditions, [...target.get(conditions) ?? [], text]);
  for (const [property, { axes: chosen, cases }] of [...found].sort(([a], [b]) => a < b ? -1 : 1)) {
    for (const { at, value, without } of combined(where, part.combines, chosen, cases)) {
      // A touch leaves `:hover` on what it pressed: without hover, the rule
      // for a resting pointer has to apply.
      const into = at.hover === 'true' ? hovered : rules;
      const conditions = chosen.filter(axis => axis !== 'hover' || at.hover === 'true')
        .map(axis => without?.[axis] ? `:not(${on[axis][without[axis]]})`
          : axis in at ? condition(where, on, axes, axis, at[axis]) : '').join('');
      // A pseudo element of the reference's part may be an element of its own,
      // which has no content to say: the DOM's needs some to exist.
      const css = property === 'content' && value === 'normal' && pseudo ? '""'
        : cssValue(where, property, value, light, data);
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
  // A transform is one number only as a turn: its angle, and 0 for none.
  const amount = value => property !== 'transform' ? value?.own ?? value
    : value?.own === 'none' ? 0 : /^rotate\((-?[\d.]+)deg\)$/.exec(value)?.[1];
  if (names.size !== 1 || values.some(v => !Number.isFinite(Number(amount(v))))) fail(where, 'an animation that is not of one number');
  if (keyframes.some(({ offset }, i) => values[i].own !== undefined && offset > 0 && offset < 1)) fail(where, 'an own value between the ends');
  const numbers = values.map(value => value.own === undefined ? Number(amount(value)) : null);
  return { property, duration, iterations, keyframes, numbers };
}

// One number of a frame of an opening or a closing: what it animates, and what
// it is when a frame does not move it.
const moving = { opacity: null, scale: 1, translate_x: 0, translate_y: 0 };

function frameNumbers(where, { filter, transform, opacity, ...others }) {
  if (Object.keys(others).length) fail(where, `an animation of ${Object.keys(others).join(', ')}`);
  if (filter !== undefined && filter.own === undefined && filter !== 'blur(0px)') fail(where, `the filter ${filter}`);
  const own = read => read === undefined || read.own !== undefined;
  const numbers = { opacity: own(opacity) ? null : Number(opacity) };
  if (own(transform)) return { ...numbers, scale: null, translate_x: null, translate_y: null };
  const found = /^translate3d\((-?[\d.]+)(?:px)?, (-?[\d.]+)(?:px)?, 0px\) scale3d\(([\d.]+), \3, \3\) rotate\(0deg\)$/.exec(transform);
  if (!found) fail(where, `the transform ${transform}`);
  const [, x, y, scale] = found.map(Number);
  return { ...numbers, scale, translate_x: x, translate_y: y };
}

// The animations of one phase of a cell: none, or one that runs once.
function once(where, list) {
  if (list.length > 1) fail(where, 'more than one animation');
  if (!list.length) return null;
  const { delay, direction, duration, fill, iterations, keyframes } = list[0];
  if (delay !== 0 || direction !== 'normal' || fill !== 'none' || iterations !== 1) {
    fail(where, 'an opening or closing with a delay, direction, fill or repetition');
  }
  if (!Number.isInteger(duration)) fail(where, `a duration of ${duration} ms`);
  return { duration, keyframes };
}

// One number of an animation, or null where no frame moves it.
function single(where, animation, name) {
  if (!animation) return null;
  const frames = animation.keyframes.map(({ offset, easing, properties }) =>
    ({ offset, easing, value: frameNumbers(where, properties)[name] }));
  if (frames.every(({ value }) => value === null || value === moving[name])) return null;
  return { duration: animation.duration, frames };
}

function rustAnimation({ duration, iterations, frames }) {
  const value = number => number === null ? 'None' : `Some(${float(number)})`;
  const written = frames.map(frame => `        Keyframe {
            offset: ${float(frame.offset)},
            value: ${value(frame.value)},
            easing: [${frame.easing.map(float).join(', ')}],
        },
`).join('');
  return `Animation {
    duration: Duration::from_millis(${duration}),
    iterations: Iterations::${iterations},
    keyframes: &[
${written}    ],
}`;
}

// A constant, or a function of the axes that decide it. `arms` have a value and
// the values of those axes.
function item(constant, label, type, chosen, axes, arms, enums) {
  const parameters = chosen.map(axis => parameter(axis, axes.get(axis)));
  for (const one of parameters) if (one.values) enums.set(one.type, one.values);
  if (!chosen.length) return `pub const ${constant}_${label}: ${type} = ${arms[0].value};\n`;
  const signature = parameters.map(one => `${one.name}: ${one.type}`).join(', ');
  const subject = parameters.length > 1 ? `(${parameters.map(one => one.name).join(', ')})` : parameters[0].name;
  const returns = type.startsWith('&') ? type.replace('&', "&'static ") : type;
  const body = arms.map(({ at, value }) => {
    const pattern = chosen.map((axis, i) => parameters[i].say(at[axis]));
    return `        ${pattern.length > 1 ? `(${pattern.join(', ')})` : pattern[0]} => ${indent(value, 2)},\n`;
  }).join('');
  const name = `${constant.toLowerCase()}_${label.toLowerCase()}`;
  let head = `pub const fn ${name}(${signature}) -> ${returns} {`;
  // As rustfmt breaks a line over its width.
  if (head.length > 100) {
    head = `pub const fn ${name}(\n${signature.split(', ').map(one => `    ${one},\n`).join('')}) -> ${returns} {`;
  }
  return `${head}
    match ${subject} {
${body}    }
}
`;
}

// Opening and closing: one item for each number that moves.
function phaseItems(where, constant, cells, axes, phases, enums) {
  return Object.keys(phases).flatMap(phase => Object.keys(moving).flatMap(name => {
    const { axes: chosen, cases } = decide(cells, axes, cell => single(where, once(where, cell[phase]), name));
    if (cases.every(({ value }) => !value)) return [];
    const some = cases.some(({ value }) => !value);
    const arms = cases.map(({ at, value }) => {
      const text = value && rustAnimation({ ...value, iterations: 'Count(1.0)' });
      return { at, value: !some ? text : value ? `Some(${text})` : 'None' };
    });
    return [item(constant, `${phase.toUpperCase()}_${name.toUpperCase()}`, some ? 'Option<Animation>' : 'Animation',
      chosen, axes, arms, enums)];
  }));
}

// The rules and keyframes of opening and closing.
function phaseRules(where, name, data, part, cells, axes) {
  const bezier = easing => `cubic-bezier(${easing.join(', ')})`;
  let keyframes = '', rules = '';
  for (const [phase, selector] of Object.entries(part.motion)) {
    const { axes: chosen, cases } = decide(cells, axes, cell => once(where, cell[phase]));
    const written = new Map();
    for (const { at, value } of cases) {
      if (!value) continue;
      const id = JSON.stringify(value);
      if (!written.has(id)) {
        const animation = `${name}-${phase}${written.size ? `-${written.size + 1}` : ''}`;
        written.set(id, animation);
        const frames = value.keyframes.map(({ offset, easing, properties }) => {
          // Refuses what the other renderers could not be told.
          frameNumbers(where, properties);
          const said = Object.entries(properties).filter(([property, read]) => property !== 'filter' && read.own === undefined)
            .map(([property, read]) => `${property}: ${property === 'opacity'
              ? `calc(var(--mikui-node-opacity, 1) * ${read})` : read};`);
          return said.length ? `    ${percent(offset)} { ${said.join(' ')} animation-timing-function: ${bezier(easing)}; }\n` : '';
        }).join('');
        keyframes += `  @keyframes ${animation} {\n${frames}  }\n\n`;
      }
      const conditions = chosen.map(axis => condition(where, data.on, axes, axis, at[axis])).join('');
      rules += `    :where(:root:not([data-mikui-reduced-motion]) [data-mikui-root] ${part.web}${conditions}${selector}) {
      --mikui-node-opacity: 1;
      animation: ${written.get(id)} ${value.duration}ms ${bezier(value.keyframes[0].easing)} 1;
    }
`;
    }
  }
  return `${keyframes}  @media (prefers-reduced-motion: no-preference) {\n${rules}  }\n`;
}

// A part that only opens and closes here has its look measured elsewhere: what
// shows that no axis of this data changes that look.
function unchanged(where, cells, axes) {
  for (const property of properties(where, cells, ['differs'])) {
    // The phases say these.
    if (animated.includes(property)) continue;
    const { axes: chosen } = decide(cells, axes, cell => styled(property, cell.style));
    const other = chosen.find(axis => axis !== 'theme' && axis !== 'dir');
    if (other) fail(where, `the property ${property}, which follows ${other} beside the animation,`);
  }
}

function rustColor(where, color) {
  if (color.mix) {
    // The renderers mix these two in this space.
    if (color.space !== 'oklch') fail(where, `a mix in ${color.space}`);
    return `Color::Mix(${color.mix.map(name => `Token::${pascal(name)}`).join(', ')}, ${float(color.share)})`;
  }
  if (color.token) {
    const token = `Token::${pascal(color.token)}`;
    return color.alpha === 1 ? `Color::Token(${token})` : `Color::Tint(${token}, ${float(color.alpha)})`;
  }
  if (transparent(color)) return 'Color::Transparent';
  const literal = /^rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?\)$/.exec(color) ?? fail(where, `the colour ${color}`);
  const [red, green, blue, alpha = 1] = literal.slice(1).map(v => v === undefined ? v : Number(v));
  return `Color::Srgba([${red}, ${green}, ${blue}], ${float(alpha)})`;
}

const indent = (text, depth = 1) => text.replaceAll('\n', `\n${'    '.repeat(depth)}`);
const literal = (name, fields) => `${name} {\n${fields.map(([field, value]) => `    ${field}: ${indent(value)},\n`).join('')}}`;
const themed = (where, light, dark) => literal('Paint::Themed', [['light', rustColor(where, light)], ['dark', rustColor(where, dark)]]);

// A slice on one line where it fits, as the Rust formatter writes it.
function list(items) {
  const line = `&[${items.join(', ')}]`;
  return line.length <= 60 ? line : `&[\n${items.map(item => `    ${item},\n`).join('')}]`;
}

function number(where, value) {
  // Its value alone would lose that it moves.
  if (value?.follows !== undefined) fail(where, `a length that follows ${value.follows} here`);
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

const edgesOf = (where, list) => literal('Edges', sides.map((side, i) => [side, number(where, list[i])]));
const edges = from => ({ from, type: 'Edges', say: edgesOf });
const radiusOf = (where, v) => v === 'full' ? 'Radius::Full' : `Radius::Px(${number(where, v)})`;
const word = (where, value, words) => words[value] ?? fail(where, `the value ${JSON.stringify(value)}`);
const length = (from, rest) => ({ from, type: 'f32', say: (w, [v]) => number(w, v), ...rest });
// A size that some combinations leave to layout.
const size = from => length(from, { optional: true });
const color = from => ({ from, type: 'Paint', themes: true, inheritable: true,
  say: (w, [light], [dark]) => themed(w, light, dark) });

// What the renderers can be told about a part, with the properties each takes.
const concepts = {
  WIDTH: size(['width']),
  HEIGHT: size(['height']),
  MIN_WIDTH: size(['min-width']),
  MIN_HEIGHT: size(['min-height']),
  INSET: edges(sides),
  PADDING: edges(shorthands.padding),
  MARGIN: edges(shorthands.margin),
  SCROLL_MARGIN: edges(sides.map(side => `scroll-margin-${side}`)),
  // `normal` is no gap in a flex box.
  GAP: length(['column-gap', 'row-gap'], { equal: true, say: (w, [v]) => v === 'normal' ? float(0) : number(w, v) }),
  FONT_SIZE: length(['font-size']),
  LINE_HEIGHT: length(['line-height'], { inheritable: true }),
  FONT_WEIGHT: length(['font-weight']),
  UNDERLINE: { from: ['text-decoration-line'], type: 'bool',
    say: (w, [v]) => word(w, v, { underline: 'true', none: 'false' }) },
  UNDERLINE_OFFSET: size(['text-underline-offset']),
  OUTLINE_WIDTH: { ...size(['outline-width']), skippable: true },
  OUTLINE_OFFSET: { ...size(['outline-offset']), skippable: true },
  BACKGROUND_CLIP: { from: ['background-clip'], type: '&str', say: (w, [v]) => `"${v}"` },
  Z_INDEX: { from: ['z-index'], type: 'i32', optional: true, skippable: true,
    say: (w, [v]) => /^-?\d+$/.test(v) ? v : fail(w, `the z-index ${v}`) },
  TEXT_COLOR: color(['color']),
  BORDER_WIDTH: { from: shorthands['border-width'], type: 'f32', equal: true, say: (w, [v]) => number(w, v),
    unequal: { type: 'Edges', say: edgesOf } },
  BORDER_COLOR: { from: shorthands['border-color'], type: 'Paint', equal: true, themes: true, say: (w, [light], [dark]) => themed(w, light, dark) },
  RADIUS: { from: corners, type: 'Radius', equal: true, say: (w, [v]) => radiusOf(w, v),
    unequal: { type: 'Corners', say: (w, list) => literal('Corners', corners.map((corner, i) =>
      [corner.slice('border-'.length, -'-radius'.length).replace('-', '_'), radiusOf(w, list[i])])) } },
  FILL: color(['background-color']),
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
  OUTLINE_STYLE: { from: ['outline-style'], type: '&str', skippable: true, say: (w, [v]) => `"${v}"` },
  OUTLINE_COLOR: { ...color(['outline-color']), skippable: true },
  TRANSLATION: { from: ['translate'], type: 'Translation', say: (w, [v]) => translation(w, v) },
  TRANSITION: {
    from: ['transition-property', 'transition-duration', 'transition-timing-function', 'transition-delay'],
    type: 'Transition',
    // The properties named are not always set: "all" is the bare value.
    wants: 'transition-duration',
    say: (w, [names, duration, curve, delay]) => literal('Transition', [
      ['properties', list(names.split(', ').map(name => `"${name}"`))],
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
function items(where, constant, cells, axes, wanted, enums, animation, webOnly, sources, followed) {
  const said = new Set();
  const found = [];
  for (const [name, plain] of Object.entries(concepts)) {
    const { label: shaped, concept, doc = '', forced } = shape(where, name, plain, cells, followed, { literal, float, fail, meaning });
    if (!forced && !(concept.wants ? [concept.wants] : concept.from).some(property => wanted.includes(property))) continue;
    // Listed as the DOM element's alone.
    if (concept.skippable && concept.from.every(property => property in webOnly)) continue;
    // `auto` is left to layout: nothing to say but in the DOM rules.
    if (cells.every(cell => concept.from.every(property => cell.style[property] === 'auto'))) {
      for (const property of concept.from) said.add(property);
      continue;
    }
    const marked = property => marks.some(mark => cells.some(cell => cell.style[property]?.[mark] !== undefined));
    // Insets with a side that layout decides are said side by side.
    const partly = name === 'INSET' && concept.from.some(property => marked(property)
      || cells.some(cell => cell.style[property] === 'auto'));
    for (const property of concept.from) said.add(property);
    // The part's own value, beside an animation of the same name.
    const label = animation?.property.toUpperCase() === name ? `OWN_${shaped}` : shaped;
    const styles = cell => concept.from.map(property => {
      const read = cell.style[property] ?? fail(where, `${name.toLowerCase()} without ${property}`);
      if (partly && (read === 'auto' || read.result !== undefined)) return 'auto';
      return property === 'box-shadow' ? drawn(read) : read;
    });
    const value = cell => concept.pick ? concept.pick(styles(cell), cell) : styles(cell);
    let { type: single, say } = concept;
    const unequal = concept.equal
      && cells.some(cell => new Set(value(cell).map(v => JSON.stringify(meaning(v)))).size > 1);
    if (unequal) ({ type: single, say } = concept.unequal ?? fail(where, `unequal ${name.toLowerCase()}`));
    const { axes: chosen, cases } = decide(cells, axes, value);
    // A colour takes both themes at once.
    const rest = concept.themes ? chosen.filter(axis => axis !== 'theme') : chosen;
    const left = concept.optional && cases.some(({ value }) => value[0] === 'auto');
    const inherits = concept.inheritable && cases.some(({ value }) => value[0] === 'inherit');
    const own = text => inherits ? `Inheritable::Own(${text})` : text;
    const arms = cases.filter(({ at }) => !concept.themes || at.theme !== 'dark').map(({ at, value: light }) => {
      if (left) return { at, value: light[0] === 'auto' ? 'None' : `Some(${say(where, light)})` };
      const dark = cases.find(other => isDeepStrictEqual(other.at, { ...at, ...(chosen.includes('theme') && { theme: 'dark' }) })).value;
      if (inherits && (light[0] === 'inherit') !== (dark[0] === 'inherit')) {
        fail(where, `${name.toLowerCase()} inherited in one theme only`);
      }
      if (inherits && light[0] === 'inherit') return { at, value: 'Inheritable::Inherited' };
      const value = partly ? literal('PartialEdges', sides.map((side, i) =>
        [side, light[i] === 'auto' ? 'None' : `Some(${number(where, light[i])})`])) : own(say(where, light, dark));
      return { at, value };
    });
    const type = partly ? 'PartialEdges' : left ? `Option<${single}>`
      : inherits ? `Inheritable<${single}>` : single;
    found.push(doc + item(constant, label, type, rest, axes, arms, enums));
    // The radius a theme's variable gives, which the number above has resolved.
    if (name === 'RADIUS' && sources?.includes('radius')) {
      const source = decide(cells, axes, cell => cell.style[corners[0]]);
      if (unequal) fail(where, 'the source of unequal corners');
      found.push(item(constant, 'RADIUS_SOURCE', 'Option<ScaledRadius>', source.axes, axes,
        source.cases.map(({ at, value: v }) => ({ at, value: v?.factor === undefined ? 'None' : `Some(${literal('ScaledRadius', [
          ['factor', float(v.factor)], ['max', v.max ? `Some(${number(where, v.max)})` : 'None']])})` })), enums));
    }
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
  const found = parts.flatMap(({ id, constant, where, cells, axes, animation, motion, sources }) => {
    if (motion) {
      unchanged(where, cells, axes);
      return phaseItems(where, constant, cells, axes, motion, enums);
    }
    const wanted = properties(where, cells, ['differs']);
    // Properties of the DOM element alone, each listed with its reason: the
    // rules say them and the values do not.
    const webOnly = data.webOnly ?? {};
    const one = surface(where, cells, axes, wanted, webOnly);
    const list = one ? [`pub const ${constant}_SURFACE: Surface = ${one};\n`]
      : items(where, constant, cells, axes, wanted, enums, animation, webOnly, sources, data.followed);
    for (const { part, label, chosen, cases } of Object.values(data.followed)) {
      if (part !== id) continue;
      const arms = cases.map(({ at, value }) => ({ at, value: number(where, value) }));
      list.push(item(constant, label, 'f32', chosen, axes, arms, enums));
    }
    if (!animation) return list;
    const turns = animation.property === 'transform';
    const frames = animation.keyframes.map(({ offset, easing }, i) => `        Keyframe {
            offset: ${float(offset)},
            value: ${animation.numbers[i] === null ? 'None' : `Some(${float(animation.numbers[i])})`},
            easing: [${easing.map(float).join(', ')}],
        },
`).join('');
    const iterations = animation.iterations === 'infinite' ? 'Infinite' : `Count(${float(animation.iterations)})`;
    const about = turns ? '/// The angle in degrees, clockwise. `None` is the element\'s own: no turn.\n' : '';
    return [...list, `${about}pub const ${constant}_${turns ? 'ANGLE' : animation.property.toUpperCase()}: Animation = Animation {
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
  const uses = `${use('crate::element', ['Corners', 'Edges', 'Inheritable', 'Offset', 'Paint', 'PartialEdges', 'Radius', 'ScaledRadius', 'Shadow', 'Surface', 'Translation'])}${use('crate::motion', ['Animation', 'Iterations', 'Keyframe', 'Transition'])}${use('crate::recipe', ['Color', 'Token'])}${use('std::time', ['Duration'])}`;
  return `//! Generated from the measured ${data.component} of ${data.system}; do not edit.
//! Source: ${source}

${uses && `${uses}\n`}${body}`;
}

function css(data, source, parts) {
  const { light } = data.variables;
  // What a host's own recipe must not bring back, in any layer of its own: the
  // edges a part has none of. Moved out of the layer, so that no copy is left.
  let outside = '';
  const sheets = parts.map(part => {
    const { suffix, web, cells, axes, animation, motion, where } = part;
    if (motion) return phaseRules(where, `mikui-${data.component}${suffix}`, data, part, cells, axes);
    const { rules, hovered, pseudo } = declarations(where, data, part, cells, axes);
    const element = web.slice(0, web.length - pseudo.length);
    const within = part.panels ? panels : '[data-mikui-root]';
    const scope = conditions => `:where(${within} ${element}${conditions})${pseudo}`;
    const name = `mikui-${data.component}${suffix}`;
    // An animation wins over the inline opacity of the node's transform, so its
    // frames multiply with it. Set here, the value is not inherited.
    const fades = animation?.property === 'opacity';
    if (fades) rules.set('', [...rules.get('') ?? [], '--mikui-node-opacity: 1;']);
    if (part.unlayered) {
      for (const [conditions, lines] of rules) {
        const none = lines.filter(line => /^border(-[a-z]+)*-(width|radius): 0px;$/.test(line));
        if (!none.length) continue;
        outside += `${scope(conditions)}:is(${part.unlayered}) {\n${none.map(line => `  ${line}\n`).join('')}}\n`;
        rules.set(conditions, lines.filter(line => !none.includes(line)));
        if (!rules.get(conditions).length) rules.delete(conditions);
      }
    }
    const written = (list, space) => [...list].map(([conditions, lines]) =>
      `${space}${scope(conditions)} {\n${lines.map(line => `${space}  ${line}\n`).join('')}${space}}\n`).join('');
    // Elements that take the declarations of a state, where the part's own
    // selector does not reach them.
    const also = Object.entries(part.also ?? {}).map(([state, selectors]) => {
      const lines = rules.get((part.on?.[state] ?? data.on?.[state])?.true);
      if (!lines) fail(where, `declarations for ${state} to give ${selectors.join(', ')}`);
      return `  :where(${selectors.map(one => `${within} ${one}`).join(',\n    ')}) {\n${lines.map(line => `    ${line}\n`).join('')}  }\n`;
    }).join('');
    const text = written(rules, '  ') + also
      + (hovered.size ? `  @media (hover: hover) {\n${written(hovered, '    ')}  }\n` : '')
      // After the rules of the other states, which it has to win over.
      + (part.ring ? ringRules(where, hovered, scope, part.ring) : '');
    if (!animation) return text;
    // A keyframe left out has the element's own value, and the easing of the
    // shorthand below.
    const bezier = easing => `cubic-bezier(${easing.join(', ')})`;
    const frame = value => fades ? `calc(var(--mikui-node-opacity, 1) * ${value})` : value;
    const frames = animation.keyframes.filter(frame => frame.properties[animation.property].own === undefined)
      .map(({ offset, easing, properties }) =>
        `    ${percent(offset)} { ${animation.property}: ${frame(properties[animation.property])}; animation-timing-function: ${bezier(easing)}; }\n`).join('');
    // The animation may be put on what is inside the part, which then turns
    // about its middle and leaves the part's own transform free.
    const inner = part.animates ? ` ${part.animates}` : '';
    const about = inner && animation.property === 'transform' ? '      transform-origin: center;\n' : '';
    return `${text}
  @keyframes ${name} {
${frames}  }

  @media (prefers-reduced-motion: no-preference) {
    :where(:root:not([data-mikui-reduced-motion]) ${within} ${element}${inner})${pseudo} {
${about}      animation: ${name} ${animation.duration}ms ${bezier(animation.keyframes[0].easing)} ${animation.iterations};
    }
  }
`;
  });
  return `/* From ${source}. Do not edit. */
@layer mikui-defaults {
${sheets.join('\n')}}
${outside}`;
}

// A ring that the reference has on one state, on a selector the spec names too.
function ringRules(where, hovered, scope, ring) {
  const shadows = new Set([...hovered.values()].flat().filter(line => line.startsWith('box-shadow: ')));
  if (shadows.size !== 1) fail(where, `${shadows.size} hover rings, so none to give ${ring.selector}`);
  // Forced colours draw no shadow.
  return `  ${scope(ring.selector)} {
    ${[...shadows][0]}
  }
  @media (forced-colors: active) {
    ${scope(ring.selector)} {
      outline: solid Highlight;
    }
  }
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
    const { module, radius, radii } = json(join(directory, system, 'system.json'));
    for (const name of readdirSync(join(directory, system)).sort()) {
      // Data is what a spec says how to measure.
      if (name.endsWith('.spec.json') || !existsSync(join(directory, system, name.replace(/json$/, 'spec.json')))) continue;
      const bytes = readFileSync(join(directory, system, name));
      const data = { ...JSON.parse(bytes), radius, radii };
      const { ring, rendered, combines, inert, panels: inPanels, parts: specified } = json(join(directory, system, name.replace(/json$/, 'spec.json')));
      // The digest makes a change to any value of the data show in the output.
      const source = `${system}/${name}, sha256 ${createHash('sha256').update(bytes).digest('hex')}`;
      data.followed = followedLengths(data, { measured, axesOf, decide });
      const parts = Object.entries(data.parts).map(([id, part]) => {
        const where = `${system}/${data.component} ${id}`;
        const other = selectors.get(part.web);
        if (other && other !== system) throw new Error(`${where}: ${other} has rules for ${part.web} too`);
        selectors.set(part.web, system);
        const short = id.slice(id.indexOf('/') + 1);
        const cells = measured(part);
        return {
          id,
          cells,
          axes: axesOf(cells),
          animation: animations(where, cells),
          where,
          web: part.web,
          unmarked: part.unmarked,
          on: part.on,
          sources: specified[id].sources,
          motion: part.motion,
          also: specified[id].also,
          animates: specified[id].animates,
          unlayered: specified[id].unlayered,
          ring: ring?.part === id ? ring : undefined,
          combines,
          inert,
          panels: inPanels,
          constant: short.toUpperCase().replaceAll('-', '_'),
          suffix: short === 'root' ? '' : `-${short}`,
        };
      });
      files.set(`crates/style/src/measured/${module}/${data.component.replaceAll('-', '_')}.rs`, rust(data, source, parts));
      // Built either way, so that what cannot be said stops here. Until a
      // renderer draws the component, its rules are not put in the stylesheet.
      const rules = css(data, source, parts);
      if (rendered !== false) styles = region(styles, data.component, rules);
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
