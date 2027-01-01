// The Button's stored cells on the WebGPU page of its specimens. Which shapes a
// Button paints depends on its state, variant and paint path, so they are found
// by what they are: the surface is what covers the box, a ring is what reaches
// past it and the rest is its mark. What is compared is what they show together.
import { apart, bytes, canvasPage, over, shadows, wanted } from './measured/verify-canvas.mjs';

const BOX = 0.05;
const PAINTED = 1;
// The library gives an enabled Button a touch target of at least this on each
// axis, centred on it.
const TOUCH = 44;
const SIDES = ['x', 'y', 'width', 'height'];

// "outer" is the quad the size of the box, "inner" the fill inset in it: a
// transparent border leaves only the latter.
// `past` is how much wider than the box a ring is, at least: less than 1 for one
// that is read while it grows.
export function roles({ box: [, , width], shapes }, past = 1) {
  const rings = shapes.filter(shape => shape.rect[2] > width + past);
  const surfaces = shapes.filter(shape => !rings.includes(shape) && shape.rect[2] >= width - 2.5)
    .sort((a, b) => b.rect[2] - a.rect[2]);
  const alone = surfaces.length === 1 && !surfaces[0].border && surfaces[0].rect[2] < width - 1;
  const [outer, inner] = alone ? [undefined, surfaces[0]] : surfaces;
  return { outer, inner, surfaces, rings, marks: shapes.filter(shape => !rings.includes(shape) && !surfaces.includes(shape)) };
}

// A group's segment is drawn past its box where it has no border, and clipped.
export const cut = shape => {
  if (!shape?.clip) return shape;
  const [x, y, w, h] = shape.rect, [cx, cy, cw, ch] = shape.clip;
  const [left, top] = [Math.max(x, cx), Math.max(y, cy)];
  const rect = [left, top, Math.min(x + w, cx + cw) - left, Math.min(y + h, cy + ch) - top];
  // The border's sides that are cut off, as left, top, right and bottom.
  const gone = [rect[0] - x, rect[1] - y, x + w - rect[0] - rect[2], y + h - rect[1] - rect[3]].map(past => past > BOX);
  return { ...shape, rect, gone };
};

// How far down the data moves a Button in a state.
const moved = style => style.translate === undefined || style.translate === 'none'
  ? 0 : parseFloat(wanted(style.translate).split(' ')[1] ?? 0);

// What takes the pointer: a touch target, which reaches no further on a side
// where the Button's group has a neighbour. Several rects may make it up.
function touch(near, node, { axis, mirrored, measured }) {
  const [nx, ny] = node.box;
  const low = i => Math.min(...node.hits.map(hit => hit[i]));
  const high = i => Math.max(...node.hits.map(hit => hit[i] + hit[i + 2]));
  const least = axis.disabled === 'true' ? 0 : TOUCH;
  const [across, down] = [measured.width, measured.height].map(side => Math.max(least - side, 0) / 2);
  const before = ['middle', 'last'].includes(axis.position), after = ['first', 'middle'].includes(axis.position);
  const vertical = axis.orientation === 'vertical';
  const [start, end] = mirrored && !vertical ? [after, before] : [before, after];
  const grow = [!vertical && start ? 0 : across, vertical && start ? 0 : down, !vertical && end ? 0 : across, vertical && end ? 0 : down];
  near('hit', [low(0), low(1), high(0) - low(0), high(1) - low(1)],
    [nx - grow[0], ny - grow[1], measured.width + grow[0] + grow[2], measured.height + grow[1] + grow[3]]);
}

// What one control's check has of its own.
const BUTTON = {
  painted: 'debug_painted_buttons',
  hits: touch,
  // Where the fill is opaque, the ring lies under the border too.
  under: (background, borderWidth) => background[3] === 1 ? borderWidth : 0,
  // The rings that are no shadow, which it checks itself; the others.
  outline: (check, rings) => rings,
  // How far the node's size may be from the measured one.
  size: BOX,
  // The border as it shows, where something else is painted over it.
  border: (style, border) => border,
  // An icon size has no label. The families without a size have no mark.
  content: (content, axis) => Object.fromEntries(Object.entries(content)
    .filter(([name]) => name !== 'label' || !axis.size?.startsWith('icon'))),
  icon: () => 'icon',
};

function compare(differ, spec, cells, node, { backdrop, mode, colors, axis, mirrored }, familyBorder, rules) {
  const root = Object.keys(cells)[0];
  const { style, box: measured } = cells[root];
  const length = value => parseFloat(wanted(value));
  const color = value => colors.get(wanted(value));
  const opacity = Number(style.opacity);
  const near = (what, found, expected) => found.forEach((value, i) => {
    if (!(Math.abs(value - expected[i]) <= BOX)) {
      differ(root, `${what} ${SIDES[i]}`, Number(expected[i].toFixed(2)), Number(value.toFixed(2)));
    }
  });
  const [nx, ny, nw, nh] = node.box;
  [['width', nw, measured.width], ['height', nh, measured.height]].forEach(([side, found, expected]) => {
    if (!(Math.abs(found - expected) <= rules.size)) differ(root, `node box ${side}`, expected, found);
  });
  rules.hits(near, node, { axis, mirrored, measured, differ: (...args) => differ(root, ...args) });

  const found = roles({ ...node, shapes: node.shapes.map(cut) });
  const { outer, inner, surfaces, rings } = found;
  if (surfaces.length < 1 || surfaces.length > 2) return differ(root, 'surfaces', '1 or 2', surfaces.length);
  const rect = [nx, ny + moved(style), measured.width, measured.height];
  if (outer) near('box', outer.rect, rect);
  // A family's cells hold the colours, and the sizes' cells the radius and the
  // border's width: what a cell does not hold is not compared.
  const corners = ['top-left', 'top-right', 'bottom-right', 'bottom-left'].map(corner => style[`border-${corner}-radius`]);
  const radius = corners.some(corner => corner === undefined) ? undefined : corners.map(corner => Math.min(
    wanted(corner) === 'full' ? Infinity : length(corner), Math.min(measured.width, measured.height) / 2));
  // Each corner by `by` past the box's, and none below zero.
  const radii = (what, shape, by) => {
    if (radius === undefined) return;
    const half = Math.min(shape.rect[2], shape.rect[3]) / 2;
    const expected = radius.map(value => Math.min(value && Math.max(value + by, 0), half));
    const found = shape.radii?.map(value => Math.min(value, half));
    if (!found?.every((value, i) => Math.abs(value - expected[i]) <= 0.01)) differ(root, what, expected, found);
  };
  if (outer) radii('radius', outer, 0);
  // Left, top, right and bottom.
  const widths = ['left', 'top', 'right', 'bottom'].map(side => length(style[`border-${side}-width`] ?? familyBorder));
  const borderWidth = Math.max(...widths);
  if (outer) {
    widths.forEach((width, i) => {
      const painted = outer.border && !outer.gone?.[i] ? outer.border.width : 0;
      // A border of no colour is not painted at all.
      if (outer.border && Math.abs(painted - width) > 1e-3) differ(root, `border ${['left', 'top', 'right', 'bottom'][i]}`, width, painted);
    });
  }
  if (inner) {
    // The fill stops inside the border, or a little under it between pixels.
    const [x, y, w, h] = inner.rect;
    const insets = [x - rect[0], y - rect[1], rect[0] + rect[2] - x - w, rect[1] + rect[3] - y - h];
    insets.forEach((inset, i) => {
      if (!(inset >= 0.8 * widths[i] - BOX && inset <= widths[i] + BOX)) {
        differ(root, `fill inset ${['left', 'top', 'right', 'bottom'][i]}`, Number(widths[i].toFixed(2)), Number(inset.toFixed(2)));
      }
    });
    radii('inner radius', inner, -borderWidth);
  }

  // A layer fades what is in it; without one, each shape carries the opacity.
  const layers = (outer ?? inner).layers;
  if (layers.length) {
    if (opacity === 1) differ(root, 'layers', 0, layers.length);
    else if (Math.abs(layers[0].opacity - opacity) > 1e-3) differ(root, 'group opacity', opacity, layers[0].opacity);
  }
  const group = seen => layers.length || opacity === 1 ? seen : over([...seen, opacity], backdrop);
  const ink = (value, shape) => value ? [...value.slice(0, 3), value[3] * shape.opacity] : [0, 0, 0, 0];
  const show = (what, seen, want, detail) => {
    if (apart(seen, want) > PAINTED) differ(root, what, `${bytes(want)} on screen`, `${bytes(seen)} from ${detail}`);
  };
  const said = value => value ? value.map(v => v.toFixed(3)).join(' ') : 'nothing';

  // The cells of the sizes hold no colour: their pixels and content say it.
  if (style['background-color'] === undefined) return;
  const background = color(style['background-color']);
  const border = borderWidth === 0 ? [0, 0, 0, 0] : rules.border(style, color(style['border-top-color']), color);
  const filled = inner ?? outer;
  const inside = over(ink(filled.fill, filled), backdrop, mode.linear);
  show('fill', inside, group(over(background, backdrop)), said(filled.fill));
  const wantedRings = shadows(style['box-shadow'] ?? 'none');
  const under = wantedRings.length ? rules.under(background, borderWidth) : 0;
  // With "padding-box" no background lies under the border.
  const clipped = style['background-clip'] === 'padding-box' ? backdrop : over(background, backdrop);
  const below = under ? over(color(wantedRings[0].color), backdrop) : clipped;
  const stroke = outer?.border?.color;
  show('border', over(outer ? ink(stroke, outer) : [0, 0, 0, 0], inner ? backdrop : inside, mode.linear),
    group(over(border, below)), `${said(stroke)}${inner ? '' : ' over the fill'}`);

  const halos = rules.outline({ style, rect, near, radii, differ: (...args) => differ(root, ...args) }, rings);
  if (halos.length !== wantedRings.length) return differ(root, 'rings', wantedRings.length, halos.length);
  const [ring] = wantedRings;
  if (!ring) return;
  const [shape] = halos;
  const spread = parseFloat(ring.spread);
  near('ring', shape.rect, [rect[0] - spread, rect[1] - spread, rect[2] + 2 * spread, rect[3] + 2 * spread]);
  radii('ring radius', shape, spread);
  if (shape.fill && shape.fill[3] !== 0) differ(root, 'ring fill', 'none', shape.fill);
  if (Math.abs((shape.border?.width ?? 0) - spread - under) > 1e-3) differ(root, 'ring width', spread + under, shape.border?.width);
  show('ring colour', over(ink(shape.border?.color, shape), backdrop, mode.linear),
    group(over(color(ring.color), backdrop)), said(shape.border?.color));
}

// The one border width of the sizes' cells, which a family's cells do not hold.
function oneWidth(cells) {
  const widths = new Set([...cells.values()].flatMap(({ style }) => ['top', 'right', 'bottom', 'left']
    .map(side => parseFloat(wanted(style[`border-${side}-width`])))));
  if (widths.size !== 1) throw new Error(`the sizes hold these border widths, not one: ${[...widths]}`);
  return [...widths][0];
}

const hooks = (family, border, rules, mirrored) => ({
  query: `&specimens=${family}`,
  // Ninety-six specimens, the most a family has, at 64 px each.
  height: 6400,
  compare: (...args) => compare(...args, border, rules),
  report: async run => {
    const found = await run(`return JSON.parse(api.${rules.painted}());`);
    if (!found) throw new Error(`${rules.painted}: what the canvas painted is not the specimens shown`);
    return found.map(node => {
      const { surfaces, rings, marks } = roles(node);
      // A surface first: the pointer goes to its middle.
      const sorted = { ...node, shapes: [...surfaces, ...rings, ...marks] };
      return { ...sorted, control: sorted };
    });
  },
  content: rules.content,
  // The mark as one more text: where its path is drawn, and in what colour.
  texts: (texts, node, want) => [...texts.map(text => {
    // A size read back from f32.
    const size = want?.label?.size;
    return text.size === Math.fround(size) ? { ...text, size } : text;
  }), ...roles(node).marks.map(mark => {
    const [x, y, width, height] = mark.rect;
    const name = rules.icon(mark, node, mirrored);
    const theirs = want?.[name] ?? {};
    return {
      text: name, x, width, y: y + (height - theirs.height) / 2, height: theirs.height,
      size: theirs.size, weight: theirs.weight, color: mark.fill,
      opacity: mark.layers.reduce((all, layer) => all * layer.opacity, mark.opacity),
    };
  })],
  // The reference's places are counted from the box as it is drawn.
  frame: (node, cells) => {
    const [x, y, width, height] = node.box;
    return { ...node, box: [x, y + moved(Object.values(cells)[0].style), width, height] };
  },
});

// "canvasContent" is this check's own: "content" would ask the DOM check too.
export const cellsCheck = rules => ({ spec, sizes, page, ...options }) => canvasPage({
  ...options,
  page,
  spec: { ...spec, verify: { ...spec.verify, content: spec.verify.canvasContent } },
  hooks: hooks(spec.verify.family, sizes && oneWidth(sizes), rules, page.dir !== 'ltr'),
});

export const canvasCheck = cellsCheck(BUTTON);
