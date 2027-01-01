// The Badge's stored cells on the WebGPU page of its specimens, as the Button's
// are checked (button-cells.mjs), with these differences:
// - its width is its label's, to the data's two decimals: one rounded up to a
//   whole pixel is a difference;
// - only a link takes the pointer, on its box alone: no larger touch target;
// - its shadow ring does not lie under its border;
// - a focused link also has the browser's outline, two strokes, whose greys are
//   compared by their pixels with the reference's page;
// - that outline also paints the border, in its colour;
// - it may have a mark at each end.
import { cellsCheck } from './button-cells.mjs';
import { expand, matches } from './measured/measure.mjs';
import { wanted } from './measured/verify-canvas.mjs';

/** The border of a focused link as it shows: the browser's outline is painted over it. */
export function underOutline(tint, border) {
  const alpha = tint[3] + border[3] * (1 - tint[3]);
  return [...border.slice(0, 3).map((v, i) => alpha ? (tint[i] * tint[3] + v * border[3] * (1 - tint[3])) / alpha : v), alpha];
}

const length = value => parseFloat(wanted(value));
const outlined = style => style['outline-style'] !== undefined && style['outline-style'] !== 'none';

const rules = content => ({
  painted: 'debug_painted_badges',
  size: 0.01,
  hits: (near, node, { axis, measured, differ }) => {
    const expected = axis.linked === 'true' ? 1 : 0;
    if (node.hits.length !== expected) return differ('hit rects', expected, node.hits.length);
    if (expected) near('hit', node.hits[0], [node.box[0], node.box[1], measured.width, measured.height]);
  },
  under: () => 0,
  outline: ({ style, rect: [x, y, w, h], near, radii, differ }, rings) => {
    if (!outlined(style)) return rings;
    const [offset, width] = [length(style['outline-offset']), length(style['outline-width'])];
    const strokes = rings.filter(ring => Math.abs((ring.border?.width ?? 0) - width) <= 0.001)
      .sort((a, b) => a.rect[2] - b.rect[2]);
    if (strokes.length !== 2) differ('outline strokes', 2, strokes.length);
    else {
      // The outer edges: the offset from the box, and one width further.
      strokes.forEach((stroke, i) => {
        const out = offset + i * width;
        near(`outline ${i}`, stroke.rect, [x - out, y - out, w + 2 * out, h + 2 * out]);
        radii(`outline ${i} radius`, stroke, out);
        if (stroke.fill && stroke.fill[3] !== 0) differ(`outline ${i} fill`, 'none', stroke.fill);
      });
    }
    return rings.filter(ring => !strokes.includes(ring));
  },
  border: (style, border, color) => {
    if (!outlined(style)) return border;
    return underOutline(color(style['outline-color']), border);
  },
  content: (_, axis) => Object.fromEntries(Object.entries(content).filter(([, item]) => matches(item.when, axis))),
  icon: (mark, node, mirrored) => {
    const before = mark.rect[0] + mark.rect[2] / 2 < node.box[0] + node.box[2] / 2;
    return before !== mirrored ? 'icon-start' : 'icon-end';
  },
});

// A point above the middle of the box on each stroke of the outline, and one on
// the ring past them, where the data holds an outline.
function points(data, named) {
  const style = Object.values(data.parts).flatMap(part => [...expand(part)].map(([, cell]) => cell.style))
    .find(outlined);
  if (!style) return named;
  const [offset, width] = [length(style['outline-offset']), length(style['outline-width'])];
  const above = by => [0.5, 0, 0, -by];
  return {
    ...named,
    'the outline\'s inner stroke': above(offset - width / 2),
    'the outline\'s outer stroke': above(offset + width / 2),
    'the ring': above(offset + width + 0.5),
  };
}

export const canvasCheck = options => {
  const { spec, data } = options;
  const verify = { ...spec.verify, points: points(data, spec.verify.points) };
  return cellsCheck(rules(spec.verify.canvasContent))({ ...options, spec: { ...spec, verify } });
};
