// The Card's comparison of what the canvas reports: a report made from the
// measured cells agrees, and each value changed by a small step is found.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { after, test } from 'node:test';
import { compareCard, crossed, slot } from '../card-cells.mjs';
import { closeServer } from '../measure-input-text.mjs';
import { expand } from './measure.mjs';
import { shadows, wanted } from './verify-canvas.mjs';

after(closeServer);

const json = name => JSON.parse(readFileSync(new URL(`shadcn-nova/${name}`, import.meta.url), 'utf8'));
const spec = json('card.spec.json');
const data = json('card.json');
const key = 'theme=light,dir=rtl,state=rest,size=default,footer=true,cover=true,action=true,description=true';
const axis = { size: 'default', footer: 'true', cover: 'true', action: 'true', description: 'true' };
const cells = Object.fromEntries(Object.keys(spec.parts).map(id => [id, new Map(expand(data.parts[id])).get(key)]));
const { 'card/root': root, 'card/footer': footer, 'card/cover': cover } = cells;

// Stand-ins for the browser's conversion: an opaque colour for each value.
const [ring] = shadows(root.style['box-shadow']);
const used = [root.style['background-color'], ring.color, footer.style['background-color'],
  footer.style['border-top-color'], root.style['border-top-color']].map(wanted);
const colors = new Map(used.map((value, i) => [value, [0.15 * i + 0.1, 0.5, 0.2, 1]]));
const color = value => colors.get(wanted(value));

const radii = ({ style }) => ['top-left', 'top-right', 'bottom-right', 'bottom-left']
  .map(corner => parseFloat(wanted(style[`border-${corner}-radius`])));
const at = ({ box }) => [100 + box.x, 200 + box.y, box.width, box.height];

function right() {
  const box = at(root);
  const [x, y, width, height] = box;
  const spread = parseFloat(ring.spread);
  const clips = [{ rect: box, radii: radii(root) }];
  const shape = (kind, rect, more) => ({ kind, rect, fill: null, border: null, radii: [0, 0, 0, 0],
    shadow: null, opacity: 1, layers: 0, clips, ...more });
  const foot = at(footer);
  return {
    box,
    size: axis.size,
    parts: Object.fromEntries(Object.keys(cells).filter(id => id !== 'card/root').map(id => [slot(id), at(cells[id])])),
    shapes: [
      shape('path', box, { fill: color(root.style['background-color']), radii: radii(root), clips: [] }),
      shape('path', [x - spread, y - spread, width + 2 * spread, height + 2 * spread], {
        border: { color: color(ring.color), width: spread }, radii: radii(root).map(r => r + spread), clips: [],
      }),
      shape('image', at(cover), { radii: radii(cover) }),
      shape('quad', foot, { fill: color(footer.style['background-color']), radii: radii(footer) }),
      shape('quad', [foot[0], foot[1], foot[2], parseFloat(wanted(footer.style['border-top-width']))],
        { fill: color(footer.style['border-top-color']) }),
    ],
  };
}

function differences(card) {
  const found = [];
  compareCard((part, property) => found.push(`${part} ${property}`), spec, cells, card,
    { axis, backdrop: [1, 1, 1], linear: false, colors, mirrored: true });
  return found;
}

test('a Card painted with the measured values has no difference', () => {
  assert.deepEqual(differences(right()), []);
});

const [ROOT, RING, IMAGE, FOOTER, LINE] = [0, 1, 2, 3, 4];
const steps = {
  'card/root radius top-left': card => { card.shapes[ROOT].radii[0] -= 0.5; },
  'card/footer radius bottom-left': card => {
    card.shapes[FOOTER].radii[3] -= 0.5;
    card.shapes[FOOTER].clips = [];
  },
  'card/cover radius bottom-left': card => { card.shapes[IMAGE].radii[3] += 0.5; },
  'card/cover radius top-right': card => {
    card.shapes[IMAGE].clips = [{ rect: card.box, radii: [15, 15, 15, 15] }];
  },
  'card/root ring width': card => { card.shapes[RING].border.width += 0.25; },
  'card/root ring colour': card => {
    card.shapes[RING].border.color = card.shapes[RING].border.color.map((v, i) => i ? v : v + 3 / 255);
  },
  'card/root ring radius top-left': card => { card.shapes[RING].radii[0] -= 0.5; },
  'card/root ring': card => { card.shapes.splice(RING, 1); },
  'card/footer line height': card => { card.shapes[LINE].rect[3] += 0.25; },
  'card/footer line y': card => { card.shapes[LINE].rect[1] += 0.1; },
  'card/footer line colour': card => {
    card.shapes[LINE].fill = card.shapes[LINE].fill.map((v, i) => i ? v : v + 3 / 255);
  },
  'card/footer line count': card => { card.shapes.push(structuredClone(card.shapes[LINE])); },
  'card/header box x': card => { card.parts['card-header'][0] += 0.1; },
  'card/title box start': card => { card.parts['card-title'][2] += 0.1; },
  'card/root box height': card => { card.box[3] += 0.1; },
  'card/cover image width': card => { card.shapes[IMAGE].rect[2] -= 0.1; },
  'card/action part': card => { delete card.parts['card-action']; },
  'card/root border inside': card => {
    card.shapes[ROOT].border = { color: color(root.style['border-top-color']), width: 1 };
  },
  'card/root shadow': card => {
    card.shapes.push({ ...card.shapes[ROOT], kind: 'shadow', shadow: { blur: 1, spread: 0 } });
  },
};

for (const [expected, change] of Object.entries(steps)) {
  test(`a small step is found: ${expected}`, () => {
    const card = right();
    change(card);
    assert.ok(differences(card).includes(expected), `${expected} not in ${differences(card).join(', ')}`);
  });
}

test('only a pixel an edge crosses is left out', () => {
  const boxes = { root: [48, 48.25, 320, 99.25], footer: [0, 102.5] };
  assert.equal(crossed('the ring above', boxes, 1), true);
  assert.equal(crossed('the ring left', boxes, 1), false);
  assert.equal(crossed('the fill', boxes, 1), false);
  assert.equal(crossed('the footer\'s line', boxes, 1), true);
  assert.equal(crossed('the footer\'s line', boxes, 2), false);
});
