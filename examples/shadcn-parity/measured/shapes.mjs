// What a part is told in another form than one value for a whole box or a
// fixed length: corners and borders that are not all equal, and lengths that
// follow a variable (lengths.mjs). The helpers of the generator come in `kit`.
import { isDeepStrictEqual } from 'node:util';

const sides = ['top', 'right', 'bottom', 'left'];
const corners = ['top_left', 'top_right', 'bottom_right', 'bottom_left'];
// The concepts that can say a multiple of a variable.
const scaled = ['PADDING', 'GAP'];

const widthOf = (cell, side) => cell.style[`border-${side}-width`];

// The concept to say `name` of a part with, its label, the doc comment of its
// item, and whether it is said although no property of it is wanted.
export function shape(where, name, concept, cells, lengths, kit) {
  const { literal, float, fail, meaning } = kit;
  const differ = values => values.some(value => !isDeepStrictEqual(meaning(value), meaning(values[0])));
  const unequal = () => cells.some(cell => differ(sides.map(side => widthOf(cell, side))));
  if (name === 'RADIUS' && cells.some(cell => differ(concept.from.map(property => cell.style[property])))) {
    const say = (w, values) => literal('Radii', corners.map((corner, i) => [corner, concept.say(w, [values[i]])]));
    return { label: 'RADII', concept: { from: concept.from, type: 'Radii', say } };
  }
  if (name === 'BORDER_WIDTH' && unequal()) {
    return { label: 'BORDER_WIDTHS', concept: kit.edges(concept.from) };
  }
  if (name === 'BORDER_COLOR' && cells.every(cell => widthOf(cell, 'top') !== undefined) && unequal()) {
    // The colour of the sides that have a width. A cell without any takes it
    // from the sides that have one in other cells.
    const drawn = cell => sides.map(side => (widthOf(cell, side) ?? '0px') !== '0px');
    const anywhere = sides.map((_, i) => cells.some(cell => drawn(cell)[i]));
    const pick = (values, cell) => {
      const own = drawn(cell);
      const from = own.includes(true) ? own : anywhere;
      const chosen = values.filter((_, i) => from[i]);
      return differ(chosen) ? fail(where, 'unequal border_color') : values.map(() => chosen[0]);
    };
    // A reference that colours every border gives a bare element the same.
    return { label: name, concept: { ...concept, pick }, forced: true };
  }
  const followed = new Set(cells.flatMap(cell => concept.from.map(property => cell.style[property]?.follows))
    .filter(variable => variable !== undefined));
  if (!followed.size || !scaled.includes(name)) return { label: name, concept };
  const [variable, ...more] = followed;
  if (more.length) fail(where, `${name.toLowerCase()} that follows ${[variable, ...more].join(' and ')}`);
  const factor = value => {
    if (value?.follows !== undefined) return value.factor;
    return value === '0px' ? 0 : fail(where, `${name.toLowerCase()} with ${JSON.stringify(value)} beside a factor of ${variable}`);
  };
  const say = concept.type === 'Edges'
    ? (w, values) => literal('Edges', sides.map((side, i) => [side, float(values[i])]))
    : (w, [value]) => float(value);
  return {
    label: `${name}_SCALE`,
    concept: { ...concept, say, pick: values => values.map(factor) },
    doc: `/// Multiples of [\`${lengths[variable].item}\`].\n`,
  };
}

// What the data says about each variable, with the part that sets it: the
// value of our variable by the axes that decide it, and the value a follower
// falls back to, which is that of the first cell.
export function followedLengths(data, { measured, axesOf, decide }) {
  return Object.fromEntries(Object.entries(data.lengths ?? {}).map(([variable, { part, web }]) => {
    const cells = measured(data.parts[part]);
    const { axes, cases } = decide(cells, axesOf(cells), cell => cell.lengths[variable]);
    const short = part.slice(part.indexOf('/') + 1);
    const upper = text => text.toUpperCase().replaceAll('-', '_');
    const label = `${upper(variable.slice(2))}_LENGTH`;
    const constant = `${upper(short)}_${label}`;
    const item = axes.length ? constant.toLowerCase() : constant;
    return [variable, { part, web, label, item, chosen: axes, cases, value: cells[0].lengths[variable] }];
  }));
}
