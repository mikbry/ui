// Writes the Rust values and the DOM rules from the measured data. No browser.
//
//   node generate.mjs [--check] [--dir <folder>] [--root <repository>]
//
// --check writes nothing and fails when a file differs.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual, parseArgs } from 'node:util';

const here = fileURLToPath(new URL('.', import.meta.url));
const stylesheet = 'crates/web/styles.css';
const corners = ['top-left', 'top-right', 'bottom-right', 'bottom-left'].map(c => `border-${c}-radius`);
const borders = ['top', 'right', 'bottom', 'left'].map(side => `border-${side}-width`);
const logicalCorners = ['start-start', 'start-end', 'end-start', 'end-end'].map(c => `border-${c}-radius`);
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

// Whatever sets the part apart from a bare element must be generated, or
// marked as something else's, or it would be silently lost.
function covered(where, style, differs, animations) {
  for (const property of differs) {
    const value = style[property];
    const generated = property === 'background-color' || corners.includes(property)
      || (logicalCorners.includes(property) && isDeepStrictEqual(value, style[corners[0]]))
      || (animated.includes(property) && animations.length > 0);
    if (!generated && !marks.some(mark => value?.[mark] !== undefined)) fail(where, `the property ${property}`);
  }
}

// The values of one part in each theme. Everything generated must be the same
// in every other cell of the theme.
function themed(where, part) {
  const base = part.cells[part.base];
  const themes = {};
  for (const [key, cell] of Object.entries(part.cells)) {
    const style = { ...base.style, ...cell.style };
    const theme = /theme=([^,]+)/.exec(key)[1];
    covered(where, style, cell.differs ?? base.differs, cell.animations ?? base.animations);
    const value = {
      fill: style['background-color'],
      radius: corners.map(corner => style[corner]),
      borders: borders.map(border => style[border]),
      animations: cell.animations ?? base.animations,
    };
    if (themes[theme] && !isDeepStrictEqual(themes[theme], value)) fail(where, `a value that differs between cells (${key})`);
    themes[theme] = value;
  }
  const { light, dark } = themes;
  if (!light || !dark) fail(where, 'a part without both a light and a dark theme');
  for (const name of ['radius', 'borders', 'animations']) {
    if (!isDeepStrictEqual(light[name], dark[name])) fail(where, `${name} that follow the theme`);
  }
  if (new Set(light.radius.map(r => JSON.stringify(r))).size > 1) fail(where, 'unequal corners');
  if (light.borders.some(width => width !== '0px')) fail(where, 'a border');
  const radius = light.radius[0];
  if (!Number.isFinite(parseFloat(radius.value ?? radius))) fail(where, `radius ${radius}`);
  if (light.animations.length > 1) fail(where, 'more than one animation');
  return { fills: [light.fill, dark.fill], radius, animation: light.animations[0] };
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

const transparent = color => color === 'rgba(0, 0, 0, 0)';

function rustColor(where, color) {
  if (color.token) {
    const token = `Token::${pascal(color.token)}`;
    return color.alpha === 1 ? `Color::Token(${token})` : `Color::Tint(${token}, ${float(color.alpha)})`;
  }
  return transparent(color) ? 'Color::Transparent' : fail(where, `the colour ${color}`);
}

function cssColor(color, variables) {
  if (!color.token) return 'transparent';
  const token = `var(${color.token}, ${variables[color.token]})`;
  return color.alpha === 1 ? token : `color-mix(in oklab, ${token} ${percent(color.alpha)}, transparent)`;
}

function rust(data, source, parts) {
  const items = parts.map(({ constant, where, fills, radius, animation }) => {
    const [light, dark] = fills.map(color => rustColor(where, color));
    let text = `pub const ${constant}_SURFACE: Surface = Surface {
    fill: Paint::Themed {
        light: ${light},
        dark: ${dark},
    },
    radius: ${float(parseFloat(radius.value ?? radius))},
    stroke: None,
};
`;
    if (!animation) return text;
    const value = read => read.own === undefined ? `Some(${float(Number(read))})` : 'None';
    const frames = animation.keyframes.map(({ offset, easing, properties }) => `        Keyframe {
            offset: ${float(offset)},
            value: ${value(properties[animation.property])},
            easing: [${easing.map(float).join(', ')}],
        },
`).join('');
    const iterations = animation.iterations === 'infinite' ? 'Infinite' : `Count(${float(animation.iterations)})`;
    return `${text}
pub const ${constant}_${animation.property.toUpperCase()}: Animation = Animation {
    duration: Duration::from_millis(${animation.duration}),
    iterations: Iterations::${iterations},
    keyframes: &[
${frames}    ],
};
`;
  });
  const body = items.join('\n');
  const names = (list) => list.filter(name => new RegExp(`\\b${name}\\b`).test(body));
  const use = (path, list) => {
    const used = names(list);
    return used.length === 0 ? '' : `use ${path}::${used.length === 1 ? used[0] : `{${used.join(', ')}}`};\n`;
  };
  return `//! Generated from the measured ${data.component} of ${data.system}; do not edit.
//! Source: ${source}

${use('crate::element', ['Paint', 'Surface'])}${use('crate::motion', ['Animation', 'Iterations', 'Keyframe'])}${use('crate::recipe', ['Color', 'Token'])}${use('std::time', ['Duration'])}
${body}`;
}

function css(data, source, parts) {
  const { light } = data.variables;
  const rules = parts.map(({ suffix, web, fills, radius, animation }) => {
    const scope = `[data-mikui-root] ${web}`;
    const name = `mikui-${data.component}${suffix}`;
    const variable = Object.keys(light).find(key => data.radius === key);
    const corner = radius.factor === undefined ? radius
      : radius.factor === 1 ? `var(${variable}, ${light[variable]})`
        : `calc(var(${variable}, ${light[variable]}) * ${radius.factor})`;
    const [fill, dark] = fills.map(color => cssColor(color, light));
    // An animation wins over the inline opacity of the node's transform, so its
    // frames multiply with it. Set here, the value is not inherited.
    const fades = animation?.property === 'opacity';
    let text = `  :where(${scope}) {
    background-color: ${fill};
    border-radius: ${corner};
${fades ? '    --mikui-node-opacity: 1;\n' : ''}  }
`;
    if (dark !== fill) {
      text += `  :where(.dark ${scope}) {
    background-color: ${dark};
  }
`;
    }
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
    :where(:root:not([data-mikui-reduced-motion]) ${scope}) {
      animation: ${name} ${animation.duration}ms ${bezier(animation.keyframes[0].easing)} ${animation.iterations};
    }
  }
`;
  });
  return `/* From ${source}. Do not edit. */
@layer mikui-defaults {
${rules.join('\n')}}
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
        const short = id.slice(id.indexOf('/') + 1);
        const values = themed(where, part);
        return {
          ...values,
          animation: values.animation && track(where, values.animation),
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
