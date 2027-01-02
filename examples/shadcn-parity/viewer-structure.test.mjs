// The rules of the structure and text comparison, without a browser. The
// fixtures are reads of examples as `compare-viewer.mjs --reads` writes them,
// from a build that had the faults.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';
import { joinRuns } from './compare-parts.mjs';
import { decodePixels } from './matrix-metrics.mjs';
import { readPage } from './structure-read.mjs';
import { panelOf } from './panel-read.mjs';
import { glyphOf, inkOf } from './viewer-ink.mjs';
import { compareMotion, comparePanels, TIMES } from './viewer-motion.mjs';
import { beyond, compareStructure, describeFinding, exampleRead, pairTexts, structureSection } from './viewer-structure.mjs';
import { compareRowHover, hoverRows } from './viewer-tables.mjs';

const folder = new URL('structure-fixtures/', import.meta.url);
const fixture = name => JSON.parse(readFileSync(new URL(`${name}.json`, folder), 'utf8'));

/** The findings of a fixture, which must be of this example and state. */
function faults(example, state, pane) {
  const [component, id] = example.split('/');
  const [reference, own] = ['reference', pane].map(name => fixture(`${component}-${id}-light-${state}-${name}`));
  for (const read of [reference, own]) assert.deepEqual([read.component, read.example, read.state], [component, id, state]);
  return compareStructure(reference, own).findings;
}
const has = (findings, part, property, expected, actual, level = 'wrong') => assert.ok(
  findings.some(f => f.part.startsWith(part) && f.property === property && f.expected === expected && f.actual === actual && f.level === level),
  `no ${level} ${part} ${property} ${expected} -> ${actual} in\n${findings.map(describeFinding).join('\n')}`,
);

test('a chosen value that is not red as the reference has it', () => {
  for (const pane of ['dom', 'webgpu']) has(faults('select/invalid', 'chosen', pane), 'text "Apple"', 'colour', 'rgb(231 0 11)', 'rgb(10 10 10)');
});

test('text and placeholder of an input that are smaller', () => {
  has(faults('input/demo', 'rest', 'dom'), 'placeholder "sk-..."', 'font size', 16, 14);
});

test('an input that is narrower and stands elsewhere', () => {
  const findings = faults('input/rtl', 'rest', 'dom');
  has(findings, 'input "sk-..."', 'x', 160, 203.9);
  has(findings, 'input "sk-..."', 'width', 320, 232.3);
  has(findings, '3 parts', 'width', 320, 232.3);
  has(findings, 'placeholder "sk-..."', 'x', 437, 395.2);
});

test('weekdays in a column where the reference has a row', () => {
  const findings = faults('date-picker/demo', 'open', 'webgpu');
  has(findings, 'texts "Su", "Mo", "Tu"', 'arrangement', 'in a row', 'in a column');
  assert.match(findings.map(describeFinding).join('\n'), /texts "Su", "Mo", "Tu", … are in a column, in the reference in a row/);
});

test('a month button that the two sides name differently has moved, and is not missing', () => {
  const findings = faults('date-picker/demo', 'open', 'webgpu');
  assert.deepEqual(findings.filter(f => f.property === 'presence' && /Month/i.test(f.part)), []);
  has(findings, 'button "Go to the Next Month"', 'y', 68, 117);
});

test('a day and its button, named differently on the two sides, move together', () => {
  const [reference, pane] = ['reference', 'webgpu'].map(name => fixture(`date-picker-demo-light-open-${name}`));
  const day = (read, label) => {
    const button = read.controls.find(c => c.label === label);
    return { ...read, texts: [], controls: [button] };
  };
  const names = ['Sunday, December 6th, 2026', '2026-12-06'];
  const alone = compareStructure(day(reference, names[0]), day(pane, names[1])).findings;
  assert.ok(alone.every(f => f.property === 'presence'), 'far apart and named differently without a text');
  // With its text, the button is that of the day, so both moved by the same amount.
  const findings = compareStructure(reference, pane).findings;
  assert.ok(findings.some(f => f.property === 'place' && f.part.includes('"6", "7", "8"')));
  assert.ok(!findings.some(f => f.part.startsWith('button "Sunday, December 6th') && f.property !== 'place'));
});

test('a calendar that is taller, and so stands higher above its control', () => {
  for (const [example, state] of [['natural-language', 'open'], ['rtl', 'open-own']]) {
    const findings = faults(`date-picker/${example}`, state, 'webgpu');
    has(findings, 'panel', 'height', 258.3, example === 'rtl' ? 354 : 386);
    assert.deepEqual(findings.filter(f => f.part === 'panel' && ['side', 'gap', 'alignment', 'offset'].includes(f.property)), []);
    assert.ok(findings.some(f => f.property === 'arrangement' && f.actual === 'in a column'), 'a fault inside the panel is not named');
    // Neither what lies under the panel nor its own box is a second finding.
    assert.deepEqual(findings.filter(f => f.actual === 'in one row' || f.part.startsWith('dialog ')), []);
  }
});

test('a calendar that opens above its control, where the reference has it below', () => {
  has(faults('date-picker/time', 'open', 'webgpu'), 'panel', 'side', 'below', 'above');
});

test('a calendar that does not overhang its control as far', () => {
  for (const pane of ['dom', 'webgpu']) has(faults('date-picker/input', 'open', pane), 'panel', 'offset', 8.2, 0);
});

test('separators that are narrower beside a bar that takes room from the content', () => {
  const found = faults('scroll-area/demo', 'scrollbars', 'dom');
  has(found, '6 parts ("separator"', 'width', 158, 149);
  has(found, 'vertical scrollbar', 'room taken', 0, 11);
});

test('a scrollbar that is thinner than the reference\'s, with a thumb that is wider', () => {
  const found = faults('scroll-area/demo', 'scrollbars', 'webgpu');
  has(found, 'vertical scrollbar', 'thickness', 10, 8);
  has(found, 'vertical scrollbar', 'length', 286, 280);
  has(found, 'vertical scrollbar', 'thumb thickness', 7, 8);
});

test('a scroll box without its border, moved up and higher by the bar below its content', () => {
  const found = faults('scroll-area/horizontal-demo', 'scrollbars', 'dom');
  has(found, 'scroll-area "Photo by', 'border width', 1, 0);
  has(found, 'scroll-area "Photo by', 'height', 458, 467);
  has(found, '4 texts and controls', 'place', 'as in the reference', 'moved -1.8 right, -5.5 down');
  has(found, 'horizontal scrollbar', 'room taken', 0, 11);
});

test('a horizontal scrollbar that is not there', () => {
  has(faults('scroll-area/horizontal-demo', 'scrollbars', 'webgpu'), 'horizontal scrollbar', 'presence', 'present', 'missing');
});

test('a scrollbar on the right where the reference has it on the left', () => {
  has(faults('scroll-area/rtl', 'scrollbars', 'webgpu'), 'vertical scrollbar', 'side', 'left', 'right');
});

test('a read against itself has no finding', () => {
  // Those over time and the walks with the Tab key are read by their own rules.
  const names = readdirSync(folder).filter(name => name.endsWith('.json') && !/-(motion|keyboard)-/.test(name));
  assert.ok(names.length >= 8);
  for (const name of names) {
    const read = fixture(name.replace(/\.json$/, ''));
    assert.deepEqual(compareStructure(read, read).findings, [], name);
  }
});

// ---- the ink of texts ----

/** A read of an ink fixture and its picture, the crop of the row that the read states. */
function inked(example, pane, scale) {
  const name = `${example.replace('/', '-')}-light-ink-${pane}`;
  const read = fixture(name);
  const image = decodePixels(readFileSync(new URL(`${name}-${scale}x.png`, folder)));
  return { read, picture: { image, origin: { x: -read.crop.x, y: -read.crop.y } } };
}
/** The ink of two such, as `compare-viewer.mjs` asks for it. */
function inkOfPair(a, b, scale) {
  const found = compareStructure(a.read, b.read, { scale, images: [a.picture, b.picture], only: true });
  // The edges are compared beside it, in their own tests.
  const findings = found.findings.filter(f => !f.property.startsWith('edge '));
  const notCompared = found.notCompared.filter(({ reason }) => !reason.startsWith('edge: '));
  return { findings, words: findings.map(describeFinding), notCompared };
}

test('texts that are stated as the reference has them and drawn lighter are named, once for each scale', () => {
  for (const [example, scale, words] of [
    ['select/invalid', 1, ['2 texts ("Fruit", "Please select a fruit.") at 1x are lighter: 80 % of the reference\'s ink']],
    ['select/invalid', 2, ['2 texts ("Fruit", "Please select a fruit.") at 2x are lighter: 91 % of the reference\'s ink']],
    ['switch/invalid', 1, ['text "Accept terms and conditions" at 1x is lighter: 83 % of the reference\'s ink']],
    ['switch/invalid', 2, ['text "Accept terms and conditions" at 2x is lighter: 92 % of the reference\'s ink']],
  ]) {
    const [reference, webgpu] = ['reference', 'webgpu'].map(pane => inked(example, pane, scale));
    const found = inkOfPair(reference, webgpu, scale);
    assert.deepEqual(found.words, words);
    assert.deepEqual(found.findings.map(f => [f.property, f.level]), [['ink', 'wrong']]);
    if (example === 'select/invalid') assert.deepEqual(found.findings[0].members, ['Fruit', 'Please select a fruit.'].map(name => `text "${name}" at ${scale}x`));
    assert.deepEqual(found.notCompared, []);
    for (const own of [reference, webgpu]) assert.deepEqual(inkOfPair(own, own, scale).findings, []);
  }
});

test('without pictures nothing is said of ink', () => {
  const [a, b] = ['reference', 'webgpu'].map(pane => inked('select/invalid', pane, 1).read);
  assert.ok(!compareStructure(a, b).findings.some(f => f.property === 'ink'));
});

test('a text of another weight is named for that and not for its ink too', () => {
  const [reference, webgpu] = ['reference', 'webgpu'].map(pane => inked('switch/invalid', pane, 1));
  const texts = webgpu.read.texts.map(t => ({ ...t, weight: 400 }));
  const bold = { ...webgpu, read: { ...webgpu.read, texts } };
  assert.ok(compareStructure(reference.read, bold.read).findings.some(f => f.property === 'font weight'));
  assert.deepEqual(inkOfPair(reference, bold, 1).findings, []);
});

test('ink is not compared over an unknown surface, under something else or of a clipped text', () => {
  const [reference, webgpu] = ['reference', 'webgpu'].map(pane => inked('switch/invalid', pane, 1));
  const changed = (side, more) => ({ ...side, read: { ...side.read, texts: side.read.texts.map(t => ({ ...t, ...more })) } });
  const reasons = (a, b) => {
    const found = inkOfPair(a, b, 1);
    assert.deepEqual(found.findings, []);
    return found.notCompared;
  };
  assert.deepEqual(reasons(changed(reference, { ground: null }), webgpu), [{ reason: 'ink: the surface behind the text is not known', count: 2 }]);
  assert.deepEqual(reasons(changed(reference, { ground: [0, 0, 0] }), webgpu), [{ reason: 'ink: another colour is behind the text than the page states', count: 2 }]);
  assert.deepEqual(reasons(reference, changed(webgpu, { capped: true })), [{ reason: 'ink: the text is clipped', count: 2 }]);
  // A line through every text, as of something that lies over it.
  const { image } = webgpu.picture;
  const data = Buffer.from(image.data);
  for (const t of webgpu.read.texts) {
    const y = Math.round(t.y + t.height / 2) - webgpu.read.crop.y;
    for (let x = 0; x < image.width; x++) data.set([0, 0, 255], (y * image.width + x) * image.channels);
  }
  const covered = { ...webgpu, picture: { ...webgpu.picture, image: { ...image, data } } };
  assert.deepEqual(reasons(reference, covered), [{ reason: 'ink: something else is drawn in the box of the text', count: 2 }]);
});

test('letters that Linux smooths by colour are measured, and something else over them is still told', () => {
  // Crops of captures of the CI machine, and its two texts.
  const [reference, webgpu] = ['reference', 'webgpu'].map(pane => decodePixels(readFileSync(new URL(`alert-action-linux-ink-${pane}-1x.png`, folder))));
  const texts = [
    { x: 7, y: 6, width: 168, height: 17, color: [10, 10, 10, 1] },
    { x: 7, y: 28, width: 307, height: 17, color: [115, 115, 115, 1] },
  ];
  const painted = pixelAt => ({ ...reference, data: Buffer.from(reference.data.map((v, i) => pixelAt(v, Math.floor(i / reference.channels) % reference.width, Math.floor(i / reference.channels / reference.width), i % reference.channels))) });
  const lighter = painted(v => 255 - (255 - v) * 0.6);
  const crossed = painted((v, x, y, channel) => ([14, 36].includes(y) ? [0, 0, 255][channel] : v));
  const coloured = { ...reference, data: reference.data.filter((_, i) => i % reference.channels < 3) };
  assert.ok(Array.from({ length: coloured.data.length / 3 }, (_, i) => coloured.data.subarray(i * 3, i * 3 + 3))
    .filter(pixel => Math.max(...pixel) - Math.min(...pixel) > 60).length > 100, 'the fixture has no coloured edges');
  for (const text of texts) {
    const ink = image => inkOf(image, 1, { x: 0, y: 0 }, text, [255, 255, 255]);
    const own = ink(reference).ink;
    assert.ok(own > 100, ink(reference).reason);
    assert.ok(Math.abs(ink(webgpu).ink / own - 1) < 0.2, `${ink(webgpu).reason ?? ink(webgpu).ink} of ${own}`);
    assert.ok(Math.abs(ink(lighter).ink / own - 0.6) < 0.02, `${ink(lighter).ink} of ${own}`);
    assert.deepEqual(ink(crossed), { reason: 'something else is drawn in the box of the text' });
  }
});

test('what is not paired for its ink at all is listed too', () => {
  const [reference, webgpu] = ['reference', 'webgpu'].map(pane => inked('switch/invalid', pane, 1));
  const [first, second] = reference.read.texts;
  const [own, other] = webgpu.read.texts;
  const read = (side, texts) => ({ ...side, read: { ...side.read, texts } });
  // A line that the reference clips and the canvas states whole, and a colour with alpha on the canvas.
  const found = inkOfPair(read(reference, [{ ...first, text: 'Accept terms', clipped: first.text }, second]), read(webgpu, [own, { ...other, color: [...other.color.slice(0, 3), 0.5] }]), 1);
  assert.deepEqual(found.findings, []);
  assert.deepEqual(found.notCompared.map(n => n.reason).sort(), ['ink: the canvas states a line whole that is clipped in part', 'ink: the surface behind a translucent colour is not known']);
});

// The two controls that the limit stands between: one text in the reference's font at
// weight 400, the same moved by half a pixel, and at weight 500, as a browser drew them.
test('a text moved by half a pixel has the same ink, and weight 500 has more than 400', () => {
  const { rows, controls, texts } = fixture('ink-control');
  const side = (name, scale) => ({
    read: { rows, controls, texts: texts.filter(t => t.name === name) },
    picture: { image: decodePixels(readFileSync(new URL(`ink-control-${name}-${scale}x.png`, folder))), origin: { x: 0, y: 0 } },
  });
  for (const scale of [1, 2]) {
    const [plain, moved, medium] = ['400', '400-moved', '500'].map(name => side(name, scale));
    assert.ok(!plain.picture.image.data.equals(moved.picture.image.data), 'the move changed no pixel');
    assert.deepEqual(inkOfPair(plain, moved, scale), { findings: [], words: [], notCompared: [] });
    assert.match(inkOfPair(plain, medium, scale).words.join(), /is heavier: 1(09|10) %/);
    assert.match(inkOfPair(medium, plain, scale).words.join(), /is lighter: 9[12] %/);
  }
});

// A Badge on a page that has the colour of its text, as "Default" in light.
function badgeSide(top, textHeight, glyph = [255, 255, 255]) {
  const width = 80, height = 40;
  const data = Buffer.alloc(width * height * 3, 255);
  const fill = (x0, y0, x1, y1, colour) => {
    for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) data.set(colour, (y * width + x) * 3);
  };
  fill(4, 8, 76, 28, [23, 23, 23]);
  for (let x = 16; x < 64; x += 6) fill(x, 14, x + 3, 22, glyph);
  const text = { text: 'Badge', x: 14, y: top, width: 52, height: textHeight, size: 12, weight: 500, color: [255, 255, 255, 1], ground: [23, 23, 23] };
  const badge = { kind: 'badge', slot: 'badge', label: 'Badge', x: 4, y: 8, width: 72, height: 20, border: { width: 0, color: null } };
  return {
    read: { rows: [{ id: 'badge', x: 0, y: 0, width, height }], texts: [text], controls: [badge] },
    picture: { image: { width, height, channels: 3, data }, origin: { x: 0, y: 0 } },
  };
}

test('ink is measured on the surface of the text, in the same rows of both panes', () => {
  // Line boxes of 16 and 15 px: about the reference's, the window takes a row of the page.
  const reference = badgeSide(10.5, 16), pane = badgeSide(10.5, 15);
  assert.deepEqual(inkOfPair(reference, pane, 1), { findings: [], words: [], notCompared: [] });
});

test('a text on such a surface that is lighter is still found', () => {
  const found = inkOfPair(badgeSide(10.5, 16), badgeSide(10.5, 15, [185, 185, 185]), 1);
  assert.deepEqual(found.words, ['text "Badge" at 1x is lighter: 70 % of the reference\'s ink']);
});

// ---- the edges of parts ----

const edgesOfPair = (a, b, scale) => {
  const found = compareStructure(a.read, b.read, { scale, images: [a.picture, b.picture], only: true });
  return {
    words: found.findings.filter(f => f.property.startsWith('edge ')).map(describeFinding),
    notCompared: found.notCompared.filter(({ reason }) => reason.startsWith('edge: ')),
  };
};

test('a red border that is drawn thinner and uneven is named, at both scales', () => {
  for (const [example, part, scale, thickness, roughness] of [
    ['select/invalid', 'select "Select a fruit▼"', 1, [0.98, 0.35], [0.03, 0.18]],
    ['select/invalid', 'select "Select a fruit▼"', 2, [1.98, 1.43], [0.02, 0.15]],
    ['switch/invalid', 'switch 1', 1, [0.98, 0.5], [0.09, 0.15]],
    ['switch/invalid', 'switch 1', 2, [1.95, 1.42], [0.09, 0.14]],
  ]) {
    const [reference, webgpu] = ['reference', 'webgpu'].map(pane => inked(example, pane, scale));
    const said = (property, [had, has]) => `${part} at ${scale}x: edge ${property} is ${has} device px, in the reference ${had} device px`;
    assert.deepEqual(edgesOfPair(reference, webgpu, scale), { words: [said('thickness', thickness), said('roughness', roughness)], notCompared: [] });
    assert.deepEqual(edgesOfPair(reference, reference, scale), { words: [], notCompared: [] });
  }
});

// A control of 64 x 32 with a radius of 8, a red border of 1, a ring of 3 outside it and another
// surface inside, drawn here: `move` and `width` in CSS pixels, `steps` for corners of whole ones.
const RED = [231, 0, 11], RING = [250, 204, 206], INSIDE = [229, 229, 229], PAGE = [255, 255, 255];
const rounded = (x, y, left, top, width, height, radius) => x >= left && y >= top && x <= left + width && y <= top + height
  && Math.hypot(Math.max(left + radius - x, 0, x - left - width + radius), Math.max(top + radius - y, 0, y - top - height + radius)) <= radius;
function drawnControl(scale, { move = 0, width = 1, radius = 8, steps = false, pill = false } = {}) {
  const stated = pill ? 16 : 8;
  if (pill) radius = 16;
  const [wide, high] = [80 * scale, 48 * scale];
  const at = (px, py) => {
    const [x, y] = [px / scale - move, py / scale - move];
    if (!rounded(x, y, 8, 8, 64, 32, radius)) return rounded(x, y, 5, 5, 70, 38, radius + 3) ? RING : PAGE;
    return rounded(x, y, 8 + width, 8 + width, 64 - 2 * width, 32 - 2 * width, radius - width) ? INSIDE : RED;
  };
  const inCorner = (x, y) => (x < 8 + stated || x > 72 - stated) && (y < 8 + stated || y > 40 - stated);
  const data = Buffer.alloc(wide * high * 3);
  for (let j = 0; j < high; j++) {
    for (let i = 0; i < wide; i++) {
      const stepped = steps && inCorner((i + 0.5) / scale, (j + 0.5) / scale);
      const colour = [0, 0, 0];
      for (let n = 0; n < 64; n++) {
        const pixel = stepped ? at((Math.floor(i / scale) + 0.5) * scale, (Math.floor(j / scale) + 0.5) * scale)
          : at(i + ((n % 8) + 0.5) / 8, j + (Math.floor(n / 8) + 0.5) / 8);
        for (let c = 0; c < 3; c++) colour[c] += pixel[c] / 64;
      }
      data.set(colour.map(Math.round), (j * wide + i) * 3);
    }
  }
  const part = { kind: 'select', slot: '', label: 'a', x: 8, y: 8, width: 64, height: 32, border: { width: 1, color: [...RED, 1] }, radius: [stated, stated, stated, stated], ground: PAGE };
  return {
    read: { rows: [{ id: 'control', x: 0, y: 0, width: 80, height: 48 }], texts: [], controls: [part] },
    picture: { image: { width: wide, height: high, channels: 3, data }, origin: { x: 0, y: 0 } },
  };
}
// The same, as the canvas states it: without a border.
const stated = side => ({ ...side, read: { ...side.read, canvas: true, controls: side.read.controls.map(({ radius, ...c }) => ({ ...c, border: null })) } });

test('a border moved by half a pixel passes; half as wide, gone or with corners of steps it does not', () => {
  for (const scale of [1, 2]) {
    const plain = drawnControl(scale);
    const words = how => edgesOfPair(plain, stated(drawnControl(scale, how)), scale).words.join('\n');
    for (const move of [0, 0.25, 0.5, 0.75]) assert.equal(words({ move }), '', `moved ${move} at ${scale}x`);
    assert.match(words({ width: 0.5 }), /edge thickness is 0\.[45]\d? device px|edge thickness is (1|0\.99) device px/);
    // The ring is left: it is no border.
    assert.match(words({ width: 0 }), /edge thickness is 0 device px/);
    const steps = words({ steps: true });
    assert.match(steps, /edge roughness is 0\.[1-9]\d* device px/);
    assert.doesNotMatch(steps, /edge thickness/);
    for (const radius of [9, 10]) assert.equal(words({ radius }), '', `radius ${radius} at ${scale}x`);
  }
});

test('a pill is measured around its ends, where it has no straight side', () => {
  for (const scale of [1, 2]) {
    const plain = drawnControl(scale, { pill: true });
    const words = how => edgesOfPair(plain, stated(drawnControl(scale, { pill: true, ...how })), scale).words.join('\n');
    for (const move of [0, 0.25, 0.5, 0.75]) assert.equal(words({ move }), '', `moved ${move} at ${scale}x`);
    assert.match(words({ width: 0.5 }), /edge thickness is 0\.[45]\d? device px|edge thickness is (1|0\.99) device px/);
    const steps = words({ steps: true });
    assert.match(steps, /edge roughness is 0\.[1-9]\d* device px/);
    assert.doesNotMatch(steps, /edge thickness/);
  }
});

test('a translucent border is compared where it lies on the surface beside it, and not where that is another', () => {
  // A line of 0.15 white, one pixel wide, with 21 on both sides of it.
  const drawn = line => {
    const data = Buffer.alloc(64 * 64 * 3, 21);
    for (let i = 8; i < 56; i++) for (const [x, y] of [[i, 8], [i, 55], [8, i], [55, i]]) data.fill(line, (y * 64 + x) * 3, (y * 64 + x) * 3 + 3);
    const part = { kind: 'button', slot: '', label: 'a', x: 8, y: 8, width: 48, height: 48, border: { width: 1, color: [255, 255, 255, 0.15] }, radius: [0, 0, 0, 0], ground: [21, 21, 21] };
    return {
      read: { rows: [{ id: 'control', x: 0, y: 0, width: 64, height: 64 }], texts: [], controls: [part] },
      picture: { image: { width: 64, height: 64, channels: 3, data }, origin: { x: 0, y: 0 } },
    };
  };
  const [own, page, twice] = [56, 47, 80].map(drawn);
  assert.deepEqual(edgesOfPair(own, stated(own), 1), { words: [], notCompared: [] });
  assert.match(edgesOfPair(own, stated(twice), 1).words.join(), /edge thickness is 1\.\d+ device px/);
  // Drawn over the page's 10 instead: what is seen is no share of a line on 21.
  assert.deepEqual(edgesOfPair(page, stated(twice), 1), { words: [], notCompared: [{ reason: 'edge: no side of the reference shows its line whole', count: 1 }] });
});

test('beside a soft shadow an edge is not compared', () => {
  const [plain, thin] = [drawnControl(2), drawnControl(2, { width: 0.5 })];
  const shadowed = { ...thin, read: { ...thin.read, controls: thin.read.controls.map(c => ({ ...c, shadow: true })) } };
  assert.deepEqual(edgesOfPair(plain, shadowed, 2), { words: [], notCompared: [{ reason: 'edge: a soft shadow lies beside the line', count: 1 }] });
});

test('on a DOM pane an edge is compared only with an equal stated width, and a dashed line or a shadow not at all', () => {
  const [plain, thin] = [drawnControl(2), drawnControl(2, { width: 0.5 })];
  const changed = border => ({ ...thin, read: { ...thin.read, controls: thin.read.controls.map(c => ({ ...c, border })) } });
  const { border } = thin.read.controls[0];
  assert.ok(edgesOfPair(plain, thin, 2).words.length);
  assert.deepEqual(edgesOfPair(plain, changed({ ...border, width: 2 }), 2), { words: [], notCompared: [] });
  assert.deepEqual(edgesOfPair(plain, changed('ring'), 2).notCompared, [{ reason: 'edge: the edge is a shadow, not a border', count: 1 }]);
  assert.deepEqual(edgesOfPair(plain, changed({ ...border, style: 'dashed' }), 2).notCompared, [{ reason: 'edge: the line is dashed or dotted', count: 1 }]);
  // A part of the page over the canvas is not in its capture.
  assert.deepEqual(edgesOfPair(plain, { ...thin, read: { ...thin.read, canvas: true } }, 2).notCompared, [{ reason: 'edge: the part is drawn by the page over the canvas', count: 1 }]);
});

// ---- the rules on small reads ----

const black = [0, 0, 0, 1];
const text = (content, x, y = 40, more = {}) => ({ text: content, x, y, width: content.length * 8, height: 20, size: 14, weight: 400, color: black, ...more });
const control = (kind, x, more = {}) => ({ kind, slot: kind, label: '', x, y: 40, width: 100, height: 32, border: { width: 0, color: null }, ...more });
const read = (texts, controls = [], more = {}) => ({ rows: [{ id: 'demo', x: 0, y: 0, width: 640, height: 200 }], background: [255, 255, 255], texts, controls, ...more });
const compare = (a, b) => compareStructure(read(...a), read(...b));
const words = (a, b) => compare(a, b).findings.map(describeFinding);

test('fragments on one line are the text they join to, in either pane', () => {
  const whole = [text('Jan 20, 2026 - Feb 09, 2026', 100, 40, { width: 180 })];
  const cut = [text('Jan 20, 2026', 100, 40, { width: 80 }), text(' - ', 180, 40, { width: 20 }), text('Feb 09, 2026', 200, 40, { width: 80 })];
  assert.deepEqual(words([whole], [cut]), []);
  assert.deepEqual(words([cut], [whole]), []);
});

test('a text box of another height with the same centre is in place', () => {
  assert.deepEqual(words([[text('Name', 10, 41.5, { height: 17 })]], [[text('Name', 10, 40)]]), []);
});

test('wrapped text is compared by line, and another wrapping is one finding', () => {
  const lines = [text('one two', 10, 40, { block: 'a' }), text('three', 10, 60, { block: 'a' })];
  assert.deepEqual(words([lines], [lines.map(t => ({ ...t, block: 'b' }))]), []);
  assert.deepEqual(words([lines], [[text('one two three', 10, 40, { block: 'b' })]]), ['text "one two": lines is 1, in the reference 2']);
  // A paragraph of several fragments, as with a bold word in it.
  const rich = [text('one', 10, 40, { block: 'a' }), text('two', 42, 40, { block: 'a', weight: 500 }), text('three', 10, 60, { block: 'a' })];
  assert.deepEqual(words([rich], [[text('one two three', 10, 40, { block: 'b' })]]), ['text "one two": lines is 1, in the reference 2']);
  // As many lines, broken at another word.
  const other = [text('one', 10, 40, { block: 'b' }), text('two three', 10, 60, { block: 'b' })];
  assert.deepEqual(words([lines], [other]), ['text "one two": lines is one / two three, in the reference one two / three']);
});

test('texts that moved together are one finding', () => {
  const at = dy => ['a', 'b', 'c', 'd'].map((name, i) => text(name, 10 + i * 40, 40 + dy));
  assert.deepEqual(words([at(0)], [at(12)]), ['4 texts and controls ("a", "b", "c", …) moved 0 right, 12 down']);
});

test('another order, and a column that became a row', () => {
  assert.deepEqual(words([[text('a', 10), text('b', 50)]], [[text('b', 10), text('a', 50)]]).slice(0, 1), ['texts "a", "b": order is b a, in the reference a b']);
  const column = [text('a', 10, 40), text('b', 10, 70)];
  assert.ok(words([column], [[text('a', 10, 40), text('b', 30, 40)]]).includes('texts "a", "b" are in one row, in the reference in 2 rows'));
});

test('stacked texts that lose their common edge', () => {
  const start = [text('a', 10, 40), text('longer', 10, 70), text('mid', 10, 100)];
  const centred = [text('a', 30, 40), text('longer', 10, 70), text('mid', 22, 100)];
  assert.ok(words([start], [centred]).includes('texts "a", "longer", "mid": alignment is centre, in the reference left'));
});

test('a place or size up to 1 px is the same, up to 3 px small, more is wrong', () => {
  const level = dx => compare([[text('a', 10)]], [[text('a', 10 + dx)]]).findings.map(f => f.level);
  assert.deepEqual([1, 2, 3, 3.5].map(level), [[], ['small'], ['small'], ['wrong']]);
  const sized = width => compare([[], [control('button', 10)]], [[], [control('button', 10, { width })]]).findings.map(f => `${f.property} ${f.level}`);
  assert.deepEqual([101, 103, 104].map(sized), [[], ['width small'], ['width wrong']]);
});

test('a colour up to 3 of 255 is the same, up to 16 small, more is wrong', () => {
  const level = color => compare([[text('a', 10)]], [[text('a', 10, 40, { color })]]).findings.map(f => f.level);
  assert.deepEqual([3, 4, 16, 17].map(v => level([v, 0, 0, 1])), [[], ['small'], ['small'], ['wrong']]);
  // Half black on white, and the grey that it gives, are alike.
  const half = ground => text('a', 10, 40, { color: [0, 0, 0, 0.5], ground });
  assert.deepEqual(compare([[half([255, 255, 255])]], [[text('a', 10, 40, { color: [128, 128, 128, 1] })]]).findings, []);
});

test('a colour with alpha is laid on the surface behind its item, and without one is not compared', () => {
  const half = ground => text('a', 10, 40, { color: [0, 0, 0, 0.5], ...(ground && { ground }) });
  const solid = v => text('a', 10, 40, { color: [v, v, v, 1] });
  assert.deepEqual(compare([[half([100, 100, 100])]], [[solid(50)]]).findings, []);
  assert.equal(compare([[half([100, 100, 100])]], [[solid(128)]]).findings[0].property, 'colour');
  const got = compare([[half()]], [[solid(128)]]);
  assert.deepEqual(got.findings, []);
  assert.deepEqual(got.notCompared, [{ reason: 'the surface behind a translucent colour is not known', count: 1 }]);
});

test('any other size or weight is wrong', () => {
  assert.deepEqual(words([[text('a', 10)]], [[text('a', 10, 40, { size: 14.5, weight: 500 })]]),
    ['text "a": font size is 14.5, in the reference 14', 'text "a": font weight is 500, in the reference 400']);
});

test('missing and extra parts are wrong', () => {
  assert.deepEqual(words([[text('a', 10)], [control('switch', 10)]], [[text('b', 10)]]),
    ['text "a" is missing', 'text "b" is there, and not in the reference', 'switch 1 is missing']);
});

test('a repeated text in a part that moved far is paired in reading order', () => {
  const days = [text('1', 100, 140), text('December', 100, 40)];
  const moved = [text('1', 100, 440), text('1', 100, 540), text('December', 100, 340)];
  assert.deepEqual(words([days], [moved]).filter(w => w.includes('moved') || w.includes(': y')),
    ['text "1": y is 450, in the reference 150', 'text "December": y is 350, in the reference 50']);
});

test('controls with other names, far apart, are a missing and an extra one', () => {
  const button = (x, label) => control('button', x, { label });
  assert.deepEqual(words([[], [button(10, 'Back')]], [[], [button(400, 'Next')]]),
    ['button "Back" is missing', 'button "Next" is there, and not in the reference']);
  assert.deepEqual(compare([[], [button(10, 'Back')]], [[], [button(12, 'Previous')]]).findings.map(f => f.property), ['x']);
});

test('wrappers of other slots are not one part', () => {
  const wrapper = (slot, height) => control('group', 10, { slot, height });
  const got = compare([[], [wrapper('field', 40)]], [[], [wrapper('select-group', 180)]]);
  assert.deepEqual(got.findings, []);
  assert.deepEqual(got.notCompared, [{ reason: 'a "group" wrapper has no partner', count: 2 }]);
});

test('containers that changed alike are one finding', () => {
  const parts = width => ['field', 'label', 'hint'].map((kind, i) => control(kind, 10, { y: 40 + i * 40, width }));
  assert.deepEqual(words([[], parts(320)], [[], parts(232)]), ['3 parts ("field", "label", "hint"): width is 232, in the reference 320']);
});

test('what one side cannot state is not compared, with the reason', () => {
  const bordered = control('button', 10, { border: { width: 1, color: black } });
  const got = compare([[], [bordered]], [[], [control('button', 10, { border: null })]]);
  assert.deepEqual(got.findings, []);
  assert.deepEqual(got.notCompared, [{ reason: 'the pane cannot state the border of a control', count: 1 }]);
  // A part that the pane has no name for is not a missing part.
  const named = compare([[], [control('field-label', 10), control('menuitem', 200)]], [[], [], { canvas: true }]);
  assert.deepEqual(named.findings, []);
  assert.deepEqual(named.notCompared.map(n => n.reason), ['the pane names no "field-label" part', 'the pane names no "menuitem" part']);
});

test('a named part that the DOM pane lacks is missing, and a wrapper is not', () => {
  const separator = control('separator', 10);
  assert.deepEqual(words([[], [separator]], [[], []]), ['separator 1 is missing']);
  assert.deepEqual(words([[], []], [[], [separator]]), ['separator 1 is there, and not in the reference']);
  const got = compare([[], [control('field-label', 10, { bare: true })]], [[], []]);
  assert.deepEqual(got.findings, []);
  assert.deepEqual(got.notCompared, [{ reason: 'a "field-label" wrapper has no partner', count: 1 }]);
  // A part that only a role names: the panes name parts by slot.
  const cell = compare([[], [control('gridcell', 10, { slot: '' })]], [[], []]);
  assert.deepEqual(cell.findings, []);
  assert.deepEqual(cell.notCompared, [{ reason: 'a "gridcell" part with a role and no slot has no partner', count: 1 }]);
  // A button is no wrapper, however bare.
  assert.deepEqual(words([[], [control('button', 10, { bare: true })]], [[], []]), ['button 1 is missing']);
});

test('a part that the two DOM panes name differently is one part', () => {
  const named = (kind, slot, more) => control(kind, 10, { slot, ...more });
  assert.deepEqual(words([[], [named('group', 'calendar')]], [[], [named('calendar', 'calendar')]]), []);
  assert.deepEqual(words([[], [named('status', '', { bare: true })]], [[], [named('caption', 'caption', { bare: true })]]), []);
});

test('a slot names a part before a role does', () => {
  const popup = (kind, slot, x = 10) => control(kind, x, { slot });
  // The reference has the popup and the list in it; the pane gives the popup the role of the list.
  assert.deepEqual(words([[], [popup('select-content', 'select-content'), popup('listbox', '', 14)]], [[], [popup('listbox', 'select-content')]]), []);
});

test('a part that is drawn without a name is compared, and is not missing', () => {
  const line = (y, more) => ({ x: 10, y, width: 200, height: 1, border: { width: 0, color: null }, ...more });
  const separator = control('separator', 10, line(40));
  const got = (parts, unnamed, canvas) => compare([[], parts], [[], [], { unnamed, ...(canvas && { canvas }) }]).findings.map(describeFinding);
  assert.deepEqual(got([separator], [line(40)]), []);
  assert.deepEqual(got([separator], [line(48)]), ['separator 1: y is 48, in the reference 40']);
  assert.deepEqual(got([separator], [line(40, { width: 170 })]), ['separator 1: width is 170, in the reference 200']);
  // Also the other way round, with the name that the pane gives.
  const icon = control('native-select-icon', 10, { width: 16, height: 16 });
  const svg = x => ({ x, y: 40, width: 16, height: 16, border: { width: 0, color: null } });
  assert.deepEqual(compare([[], [], { unnamed: [svg(18)] }], [[], [icon]]).findings.map(describeFinding), ['native-select-icon 1: x is 10, in the reference 18']);
  // Too far away, or of another size.
  for (const other of [line(90), line(40, { width: 100 }), line(40, { height: 20 })]) assert.deepEqual(got([separator], [other]), ['separator 1 is missing']);
  // A line that is not there at all.
  assert.deepEqual(got([separator], []), ['separator 1 is missing']);
  assert.deepEqual(got([separator], [line(70)]), ['separator 1 is missing']);
  // Each element is one part, the nearest.
  assert.deepEqual(got([separator, control('separator', 10, line(56))], [line(55)]), ['separator 1 is missing']);
  // What acts has its name, and the canvas pane states no such list.
  assert.deepEqual(got([control('button', 10)], [{ x: 10, y: 40, width: 100, height: 32 }]), ['button 1 is missing']);
  const two = [separator, control('separator', 10, line(56))];
  assert.deepEqual(compare([[], two], [[], [separator], { canvas: true, unnamed: [line(56)] }]).findings.map(describeFinding), ['separator 2 is missing']);
});

test('wrappers of one kind, one inside the other, are paired by their boxes', () => {
  const group = (y, height, label) => control('field-group', 10, { y, height, label, bare: true });
  const got = compare([[], [group(40, 160, 'NameEmailSubmit')]], [[], [group(168, 32, 'Submit'), group(40, 160, 'Name Email Submit ')]]);
  assert.deepEqual(got.findings, []);
});

test('a text of another width, beyond what two renderers measure differently', () => {
  const wide = (width, more) => text('a b c', 10, 40, { width, ...more });
  const got = width => compare([[wide(100)]], [[wide(width)]]).findings.map(f => `${f.property} ${f.level}`);
  assert.deepEqual([101.5, 102, 104].map(got), [[], ['width small'], ['width wrong']]);
  // What another size, weight or a cut field explains has no second finding.
  assert.deepEqual(compare([[wide(100)]], [[wide(120, { size: 16 })]]).findings.map(f => f.property), ['font size']);
  assert.deepEqual(compare([[wide(100)]], [[wide(80, { capped: true })]]).findings, []);
});

test('a space lost or added inside a text is wrong, and a space at a cut is not', () => {
  assert.deepEqual(words([[text('Click Me', 10, 40, { width: 60 })]], [[text('ClickMe', 10, 40, { width: 60 })]]),
    ['text "Click Me": text is ClickMe, in the reference Click Me']);
  const whole = [text('Click Me', 10, 40, { width: 60 })];
  const cut = [text('Click', 10, 40, { width: 30 }), text('Me', 40, 40, { width: 30 })];
  assert.deepEqual(words([whole], [cut]), []);
  assert.deepEqual(words([cut], [whole]), []);
  const joined = [text('ClickMe', 10, 40, { width: 60 })];
  assert.deepEqual(words([cut], [joined]), []);
  // Lines of a wrapped block, broken at the same words.
  const lines = first => [text(first, 10, 40, { block: 'a', width: 80 }), text('three', 10, 60, { block: 'a', width: 40 })];
  assert.deepEqual(words([lines('one two')], [lines('onetwo')]), ['text "one two": text is onetwo, in the reference one two']);
  // Also when the lines break elsewhere.
  assert.deepEqual(words([lines('one two')], [[text('onetwo three', 10, 40, { block: 'b', width: 96 })]]),
    ['text "one two": lines is 1, in the reference 2', 'text "one two": text is onetwo three, in the reference one two three']);
});

test('each edge of a border is compared, and four equal differences are one', () => {
  const none = { width: 0, color: null }, line = { width: 1, color: black };
  const boxed = border => [[], [control('button', 10, { border })]];
  assert.deepEqual(words(boxed(line), boxed({ edges: [line, line, none, line] })), ['button 1: border bottom width is 0, in the reference 1']);
  assert.deepEqual(words(boxed(none), boxed(line)), ['button 1: border width is 1, in the reference 0']);
  const red = { width: 1, color: [255, 0, 0, 1] };
  assert.deepEqual(words(boxed(line), boxed({ edges: [line, red, line, line] })),
    ['button 1: border right colour is rgb(255 0 0), in the reference rgb(0 0 0)']);
});

test('a line that the canvas states whole, and the reference clips, is not compared', () => {
  const clipped = text('one two', 10, 40, { width: 56, clipped: 'one two three' });
  const got = compare([[clipped]], [[text('one two three', 10, 40, { width: 104 })], [], { canvas: true }]);
  assert.deepEqual(got.findings, []);
  assert.deepEqual(got.notCompared, [{ reason: 'the canvas states a line whole that is clipped in part', count: 1 }]);
  // Nothing of it visible but its edge.
  const edge = compare([[text('', 10, 40, { width: 4, clipped: 'three' })]], [[text('three', 10, 40)], [], { canvas: true }]);
  assert.deepEqual(edge.findings, []);
  // A short text elsewhere on the line is not the clipped one.
  const far = compare([[clipped]], [[text('one two three', 10, 40, { width: 104 }), text('two', 400)], [], { canvas: true }]);
  assert.deepEqual(far.findings.map(describeFinding), ['text "two" is there, and not in the reference']);
  const other = compare([[clipped]], [[text('two', 400)], [], { canvas: true }]);
  assert.equal(other.findings.length, 2);
  // Two DOM panes state what is visible.
  assert.deepEqual(words([[clipped]], [[text('one two three', 10, 40, { width: 104 })]]), ['text "one two" is missing', 'text "one two three" is there, and not in the reference']);
});

test('parts that moved together have the worst severity and the largest move', () => {
  const at = moves => moves.map((dy, i) => text('abc'[i], 10 + i * 40, 40 + dy));
  const [finding] = compare([at([0, 0, 0])], [at([3, 3.5, 4])]).findings;
  assert.deepEqual([finding.level, finding.actual], ['wrong', 'moved 0 right, 4 down']);
  assert.deepEqual([finding.members, finding.wrong], [['text "a"', 'text "b"', 'text "c"'], ['text "b"', 'text "c"']]);
  // Named apart only where they differ.
  assert.equal(compare([at([0, 0, 0])], [at([4, 4, 4])]).findings[0].wrong, undefined);
});

test('a finding about several parts names each of them, as one about it alone does', () => {
  const column = (names, more) => names.map((name, i) => text(name, 10, 40 + i * 30, more));
  const of = (property, a, b) => compare(a, b).findings.filter(f => f.property === property);
  const named = [...'abcde'].map(name => `text "${name}"`);
  const sized = (n, more) => of('font size', [column([...'abcde'].slice(0, n))], [column([...'abcde'].slice(0, n), more)]);
  const [size] = sized(5, { size: 99 });
  assert.match(size.part, /^5 texts \("a", "b", "c", …\)$/);
  assert.deepEqual(size.members, named);
  // Below the number from which they are one finding, the same names.
  assert.deepEqual(sized(3, { size: 99 }).map(f => [f.part, f.members]), named.slice(0, 3).map(name => [name, undefined]));
  const at = dy => ['a', 'b', 'c', 'd'].map((name, i) => text(name, 10 + i * 40, 40 + dy));
  assert.deepEqual(of('place', [at(0)], [at(12)])[0].members, named.slice(0, 4));
  const boxes = more => [0, 1, 2, 3].map(i => control('separator', 10, { y: 10 + i * 40, height: 4, ...more }));
  assert.deepEqual(of('width', [[], boxes()], [[], boxes({ width: 110 })])[0].members, [1, 2, 3, 4].map(n => `separator ${n}`));
  const six = ['a', 'b', 'c', 'd', 'e', 'f'];
  assert.deepEqual(of('presence', [column(six)], [[]])[0].members, six.map(name => `text "${name}"`));
  const row = [text('a', 10, 40), text('b', 110, 40)];
  assert.deepEqual(of('arrangement', [row], [[row[0], text('b', 10, 80)]])[0].members, named.slice(0, 2));
});

test('the DOM reader states the rows that it finds with the texts', async () => {
  const opened = { id: 'demo', x: 0, y: 0, width: 640, height: 300 };
  const document = {
    querySelector: () => ({ getBoundingClientRect: () => opened }), querySelectorAll: () => [], body: {},
    createRange: () => ({}), createTreeWalker: () => ({ nextNode: () => null }),
  };
  const world = vm.createContext({ document, NodeFilter: {}, OffscreenCanvas: class { getContext() { return { clearRect() {}, fillRect() {}, getImageData: () => ({ data: [255, 255, 255, 255] }) }; } },
    getComputedStyle: () => ({ backgroundColor: 'rgb(255, 255, 255)' }) });
  const got = await readPage({ page: { evaluate: async code => vm.runInContext(code, world) } }, [{ ...opened, height: 100 }]);
  assert.equal(got.rows[0].height, 300);
});

test('an example has its row below the title, and after opening what appeared', () => {
  const rows = [{ id: 'one', x: 0, y: 0, width: 640, height: 100 }, { id: 'two', x: 0, y: 100, width: 640, height: 100 }];
  const before = { rows, texts: [text('Title', 0, 0), text('Trigger', 10, 40), text('Other', 10, 140)], controls: [] };
  const names = page => page.texts.map(t => `${t.text} ${t.y}`);
  assert.deepEqual(names(exampleRead(before, 'two')), ['Other 40']);
  // The popup of "one" lies over "two"; a row that moved down is not new.
  const open = { rows: [rows[0], { ...rows[1], y: 130 }], texts: [...before.texts.slice(0, 2), text('Other', 10, 170), text('Option', 10, 150)], controls: [] };
  assert.deepEqual(names(exampleRead(open, 'one', before)), ['Trigger 40', 'Option 150']);
  assert.equal(exampleRead(before, 'three'), null);
  // What is drawn without a name is of its row too, and was there before opening.
  const drawn = (x, y) => ({ x, y, width: 16, height: 16 });
  const was = { ...before, unnamed: [drawn(10, 40), drawn(10, 140)] };
  assert.deepEqual(exampleRead(was, 'two').unnamed, [drawn(10, 40)]);
  assert.deepEqual(exampleRead({ ...open, unnamed: [drawn(10, 40), drawn(10, 170), drawn(60, 150)] }, 'one', was).unnamed, [drawn(10, 40), drawn(60, 150)]);
});

test('the table counts per component and says the worst in words, and parts join', () => {
  const entry = { component: 'input', example: 'demo', theme: 'light', renderer: 'dom', state: 'rest', ...compare([[text('a', 10)]], [[]]) };
  const table = structureSection([entry, { ...entry, renderer: 'webgpu', findings: undefined, notCompared: undefined, reason: 'pane failed to load' }]);
  assert.match(table, /\| input \| 1\/2 \| 1 \| 0 \| demo: text "a" is missing \(dom light\) \|/);
  assert.match(table, /- pane failed to load: 1/);
  assert.equal(structureSection([]), '');
  const part = (component, structure) => ({ registered: { [component]: ['demo'] }, partial: [], rows: [], states: [], unstable: [], brokenImages: [], structure });
  // A part without the list still joins.
  const joined = joinRuns([part('input', [entry]), part('alert', undefined)], { components: ['input', 'alert'] });
  assert.deepEqual(joined.structure, [entry]);
});

// ---- panels ----

const box = (x, y, width, height) => ({ x, y, width, height });
/** A read of one open example: a control, its panel and a word in the panel, moved with it. */
const opened = (panel, { control = box(100, 200, 80, 32), window = box(0, 0, 640, 600) } = {}) => ({
  rows: [{ id: 'demo', ...box(0, 0, 640, 300) }], controls: [], opened: control, window, panel,
  texts: [{ ...text('Word', panel.x + 10, panel.y + 10), inPanel: true }],
});
const ofPanels = (a, b) => compareStructure(a, b).findings.map(f => [f.part, f.property, f.expected, f.actual, f.level]);
const below = box(100, 236, 200, 100);

test('a displaced panel is one finding, and its content is compared within it', () => {
  assert.deepEqual(ofPanels(opened(below), opened(box(112, 236, 200, 100))), [['panel', 'offset', 0, 12, 'wrong']]);
  assert.deepEqual(ofPanels(opened(below), opened(box(100, 256, 200, 100))), [['panel', 'gap', 4, 24, 'wrong']]);
  assert.deepEqual(ofPanels(opened(below), opened(box(100, 96, 200, 100))), [['panel', 'side', 'below', 'above', 'wrong']]);
  assert.deepEqual(ofPanels(opened(below), opened(box(-20, 236, 200, 100))), [
    ['panel', 'window', 'inside', 'over its left', 'wrong'], ['panel', 'alignment', 'start', 'end', 'wrong']]);
});

test('a panel is aligned by the edge it shares with its control', () => {
  assert.deepEqual(ofPanels(opened(below), opened(box(-20, 236, 200, 100), { window: box(-40, 0, 640, 600) })),
    [['panel', 'alignment', 'start', 'end', 'wrong']]);
  // As wide as its control, where every edge is shared.
  const narrow = box(100, 236, 80, 100);
  assert.deepEqual(ofPanels(opened(narrow), opened(box(112, 236, 80, 100))), [['panel', 'offset', 0, 12, 'wrong']]);
  // Wider, and still on the same edge: only the width differs.
  assert.deepEqual(ofPanels(opened(narrow), opened(box(90, 236, 90, 100))), [['panel', 'width', 80, 90, 'wrong']]);
});

test('a panel that the window places does not follow its control, and one in a window of another size is not placed', () => {
  for (const placed of [box(170, 200, 300, 200), box(440, 0, 200, 600)]) {
    assert.deepEqual(ofPanels(opened(placed), opened(placed, { control: box(120, 200, 80, 32) })), []);
  }
  // Any other panel does, also where it stays and its control does not.
  assert.deepEqual(ofPanels(opened(below), opened(below, { control: box(112, 200, 80, 32) })), [['panel', 'offset', 0, -12, 'wrong']]);
  const other = compareStructure(opened(below), opened(box(100, 96, 200, 100), { window: box(0, 0, 640, 700) }));
  assert.deepEqual(other, { findings: [], notCompared: [{ reason: 'the two panes had windows of another size', count: 1 }] });
});

test('a menu of a menubar is the panel, as wide as the reference\'s and placed like it', () => {
  const panel = faults('menubar/icons', 'open', 'dom').filter(f => f.part === 'panel');
  assert.deepEqual(panel, []);
  assert.equal(fixture('menubar-icons-light-open-dom').panel.width, 144);
});

test('a drawer stands at an edge of the window: its height is named once, and no gap to its control', () => {
  const panel = faults('drawer/demo', 'open', 'dom').filter(f => f.part === 'panel');
  assert.deepEqual(panel.map(f => [f.property, f.expected, f.actual]), [['height', 625, 614]]);
});

test('an edge of the window places a panel that reaches from side to side, and the distance to it is compared', () => {
  const moved = { control: box(100, 232, 80, 32) };
  const drawer = box(8, 392, 624, 200);
  assert.deepEqual(ofPanels(opened(drawer), opened(drawer, moved)), []);
  // Also where it has left the edge by more than one that stands there keeps.
  for (const [y, gap] of [[386, 14], [372, 28]]) {
    assert.deepEqual(ofPanels(opened(drawer), opened(box(8, y, 624, 200), moved)), [['panel', 'gap to the window\'s bottom', 8, gap, 'wrong']]);
  }
  assert.deepEqual(ofPanels(opened(box(8, 392, 624, 500)), opened(box(8, 92, 624, 500))), [
    ['panel', 'gap to the window\'s bottom', -292, 8, 'wrong']]);
  // A popover near an edge, also a wide one with other room left and right, follows its control.
  for (const near of [box(432, 236, 200, 356), box(8, 236, 600, 356)]) {
    assert.deepEqual(ofPanels(opened(near), opened(near, moved)).map(f => f[1]).filter(name => name.startsWith('gap to')), []);
    assert.ok(ofPanels(opened(near), opened(near, moved)).length, 'placed by the window');
  }
});

test('a panel in the middle of the window in one pane only is named by its place there', () => {
  const centred = box(170, 250, 300, 100);
  assert.deepEqual(ofPanels(opened(box(-214, 250, 300, 100)), opened(centred)), [['panel', 'window place', 'over its left', 'in its centre', 'wrong']]);
  assert.deepEqual(ofPanels(opened(centred), opened(box(170, 100, 300, 100))), [['panel', 'window place', 'in its centre', 'off its centre by 0, -150', 'wrong']]);
  // In the middle only by being beside its control, a panel is its control's.
  const under = opened(box(220, 250, 200, 100), { control: box(220, 214, 80, 32) });
  assert.deepEqual(ofPanels(under, opened(box(220, 250, 200, 100), { control: box(232, 214, 80, 32) })), [['panel', 'offset', 0, -12, 'wrong']]);
});

test('a panel that opened at the pointer is compared with the pointer, whatever the box of its control', () => {
  const at = (panel, control) => ({ ...opened(panel, { control }), atPointer: true });
  const wide = at(box(324, 254, 144, 92), box(160, 160, 320, 180));
  assert.deepEqual(ofPanels(wide, at(box(324, 254, 144, 92), box(168, 165, 304, 170))), []);
  assert.deepEqual(ofPanels(wide, at(box(336, 254, 144, 92), box(160, 160, 320, 180))), [['panel', 'x from the pointer', 4, 16, 'wrong']]);
  assert.deepEqual(ofPanels(wide, at(box(324, 154, 144, 92), box(160, 160, 320, 180))), [['panel', 'y side of the pointer', 'below', 'above', 'wrong']]);
});

/** Runs the reader in a page that has these elements only, each with a box, a style and a parent. */
function pageOfElements(elements, api = {}) {
  const none = { position: 'static', overflow: 'visible', overflowX: 'visible', overflowY: 'visible', transform: 'none', opacity: '1', backgroundColor: 'rgb(0, 0, 0)',
    backgroundImage: 'none', boxShadow: 'none', outlineStyle: 'none', content: 'none', ...Object.fromEntries(['Top', 'Right', 'Bottom', 'Left'].map(side => [`border${side}Style`, 'none'])) };
  const body = {};
  const nodes = [], before = new Set();
  for (const { tag = 'div', in: parent, was, at: [x, y, width, height], ...style } of elements) {
    const r = { x, y, width, height, left: x, top: y, right: x + width, bottom: y + height };
    nodes.push({ localName: tag, parentElement: parent === undefined ? body : nodes[parent], style: { ...none, ...style }, dataset: {},
      getAttribute: () => null, checkVisibility: () => true, closest: () => null, getBoundingClientRect: () => r });
    if (was) before.add(nodes.at(-1));
  }
  const matching = selector => (selector === 'body *' ? nodes : selector.startsWith('button,input,') ? nodes.filter(n => ['button', 'input'].includes(n.localName)) : []);
  const document = { body, documentElement: {}, querySelector: () => ({ getBoundingClientRect: () => ({ x: 0, y: 0 }) }), querySelectorAll: matching,
    createRange: () => ({}), createTreeWalker: () => ({ nextNode: () => null }) };
  const world = vm.createContext({ document, api, window: { __before: before }, innerWidth: 640, innerHeight: 600, NodeFilter: {}, SVGElement: class {},
    OffscreenCanvas: class { getContext() { return { clearRect() {}, fillRect() {}, getImageData: () => ({ data: [255, 255, 255, 255] }) }; } },
    getComputedStyle: el => el.style ?? none });
  const evaluate = async code => vm.runInContext(code.replace("import('./pkg-canvas/shadcn_parity.js')", 'Promise.resolve(api)'), world);
  return { width: 640, height: 600, page: { evaluate }, settle: async () => {} };
}

test('a fixed popup is not clipped by the bar that it is in', async () => {
  const pane = pageOfElements([{ was: true, at: [176, 56, 288, 32], overflowX: 'hidden', overflowY: 'hidden' }, { in: 0, at: [176, 92, 144, 101], position: 'fixed' }]);
  const got = await readPage(pane, [], { x: 180, y: 60, width: 34, height: 24 });
  assert.deepEqual({ ...got.panel }, box(176, 92, 144, 101));
});

test('a control in a field is placed by the field, and one in a bar or at the pointer is not', async () => {
  const bordered = { borderTopStyle: 'solid', borderTopWidth: '1px', borderTopColor: 'rgb(0, 0, 0)' };
  const opening = async (tag, outer, control, more) => {
    const pane = pageOfElements([{ at: outer, ...bordered }, { tag, in: 0, at: control }]);
    const [x, y, width, height] = control;
    return { ...(await readPage(pane, [], { x, y, width, height, ...more })).opened };
  };
  const field = [192, 24, 256, 32];
  assert.deepEqual(await opening('input', field, [201, 25, 214, 30]), box(...field));
  assert.deepEqual(await opening('button', field, [201, 28, 242, 24]), box(...field));
  assert.deepEqual(await opening('button', field, [418, 28, 24, 24]), box(418, 28, 24, 24));
  assert.deepEqual(await opening('input', field, [201, 25, 214, 30], { atPointer: true }), box(201, 25, 214, 30));
});

test('the panel of the canvas is that of the open dialog where no overlay is', async () => {
  const api = Object.fromEntries(Object.entries({
    debug_texts: [], debug_example_controls: [], debug_example_rows: [], debug_anchored_overlays: {}, debug_select_lists: null,
    debug_dialogs: [{ open: false, panel: box(0, 0, 9, 9) }, { open: true, panel: box(128, 228, 384, 324) }], debug_alert_dialogs: [],
  }).map(([name, value]) => [name, () => JSON.stringify(value)]));
  const got = await readPage({ ...pageOfElements([], api), canvas: true }, [], box(270, 24, 100, 32));
  assert.deepEqual({ ...got.panel }, box(128, 228, 384, 324));
});

// A read of one box that scrolls down, with its bar.
const scrolling = (more = {}, barKind = 'classic') => {
  const box = { x: 0, y: 40, width: 100, height: 200 };
  return { ...read([]), barKind, bars: [{ axis: 'y', bar: true, box, track: { ...box, x: 90, width: 10 }, thumb: { height: 50 }, room: 0, ...more }] };
};

test('the room that a bar takes is not compared between browsers that draw them differently', () => {
  const got = compareStructure(scrolling(), scrolling({ room: 11 }, 'overlay'));
  assert.deepEqual(got.findings, []);
  assert.ok(got.notCompared.some(({ reason }) => reason.endsWith('the room is not compared')));
  assert.deepEqual(compareStructure(scrolling(), scrolling({ room: 11 })).findings.map(f => f.property), ['room taken']);
});

test('with scrollbars, only what the read at rest did not state is listed', () => {
  const finding = { part: 'a', property: 'x', expected: 1, actual: 9, level: 'wrong' };
  const rest = { findings: [finding], notCompared: [{ reason: 'r', count: 2 }] };
  const other = { ...finding, property: 'y' };
  // The same difference between other values is no other finding.
  assert.deepEqual(beyond({ findings: [{ ...finding, expected: 5, actual: 13 }], notCompared: [] }, rest).findings, []);
  assert.deepEqual(beyond({ findings: [finding, other], notCompared: [{ reason: 'r', count: 3 }, { reason: 's', count: 1 }] }, rest),
    { findings: [other], notCompared: [{ reason: 'r', count: 1 }, { reason: 's', count: 1 }] });
  assert.deepEqual(beyond({ reason: 'not loaded' }, rest), { reason: 'not loaded' });
});

test('a bar is paired only with one of a box that overlaps its own', () => {
  const at = (x, y, height = 200) => scrolling({ box: { x, y, width: 100, height }, track: { x: x + 90, y, width: 10, height } });
  assert.deepEqual(compareStructure(at(0, 40), at(400, 40)).findings.map(describeFinding),
    ['vertical scrollbar 1 is missing', 'vertical scrollbar 2 is there, and not in the reference']);
  // Higher and taller, as beside a bar that takes room, it is the same box.
  assert.deepEqual(compareStructure(at(0, 40), at(0, 34.5, 209)).findings.filter(f => f.property === 'presence'), []);
});

test('a clipped line is left out only for a text that has all of its visible words', () => {
  const clipped = text('one two', 10, 40, { width: 56, clipped: 'one two three' });
  assert.deepEqual(words([[clipped]], [[text('one', 10)], [], { canvas: true }]),
    ['text "one two" is missing', 'text "one" is there, and not in the reference']);
  // Also where the canvas draws the line in pieces, down to single letters: together they have them.
  const line = { ...clipped, full: [0, 104] };
  const pieces = (...list) => [list.map(([word, x]) => text(word, x)), [], { canvas: true }];
  assert.deepEqual(words([[line]], pieces(['o', 10], ['ne', 18], ['two', 42], ['three', 74])), []);
  assert.ok(words([[line]], pieces(['one', 10], ['three', 74])).includes('text "one two" is missing'));
  // Letters of the word before it that reach into the line are not of it.
  assert.deepEqual(words([[line]], pieces(['e', 6], ['one', 14], ['two', 46])), ['text "e" is there, and not in the reference']);
  // Where the clip cuts a word, its letter at the edge may be seen on one side only.
  const cut = (shown, x, clipped) => compare([[text(shown, x, 40, { clipped, full: [10 - x, 144] })]],
    [[text(shown.slice(x > 10 ? 1 : 0, x > 10 ? undefined : -1), x)], [], { canvas: true }]).findings;
  assert.deepEqual(cut('desk-reference.', 10, 'desk-reference.jpg'), []);
  assert.deepEqual(cut('reference.jpg', 50, 'desk-reference.jpg'), []);
  assert.equal(cut('desk reference', 10, 'desk reference jpg').length, 2);
});

test('letters at even distances take the room of their step, whatever width each states', () => {
  const letters = (x, step) => [...'ab:'].map((letter, i) => text(letter, x + i * step, 40, { width: [7, 11, 3][i] }));
  const width = step => compare([[text('ab:', 10, 40, { width: 24 })]], [letters(10, step), [], { canvas: true }]).findings.filter(f => f.property === 'width').map(f => f.actual);
  assert.deepEqual(width(8), []);
  assert.deepEqual(width(12), [36]);
});

test('a line painted letter by letter is one text, however long, with spaces of whole steps', () => {
  const line = 'Compiled successfully in 4.2s';
  const painted = (shown, step = 8) => [[...shown].flatMap((letter, i) => (letter === ' ' ? [] : [text(letter, 10 + i * step, 40, { width: 'il'.includes(letter) ? 3 : 7 })])), [], { canvas: true }];
  const whole = shown => [[text(shown, 10, 40, { width: 8 * shown.length })]];
  assert.deepEqual(words(whole(line), painted(line)), []);
  // The room of the last letter is a step, not the 3 px it states.
  assert.deepEqual(words(whole('pnpm install'), painted('pnpm install')), []);
  assert.deepEqual(compare(whole('pnpm install'), painted('pnpm install', 9)).findings.filter(f => f.property === 'width').map(f => f.actual), [108]);
  // One letter that is not there is still named.
  assert.ok(words(whole(line), painted(line.replace('4', ' '))).some(finding => finding.includes('missing')));
});

test('a painted part and a bare one of the same box are not one part', () => {
  const painted = control('separator', 10), bare = control('box', 10, { bare: true });
  assert.deepEqual(words([[], [painted]], [[], [bare]]), ['separator 1 is missing']);
  assert.deepEqual(words([[], [bare]], [[], [painted]]), ['separator 1 is there, and not in the reference']);
  // One that holds what is drawn, as a handle around its bar, is not empty.
  assert.deepEqual(words([[], [painted]], [[], [{ ...bare, holds: true }]]), []);
});

test('a text of a panel and the same text of the page behind it are not paired crosswise', () => {
  const [behind, within] = [text('Word', 110, 40), text('Word', 110, 250, { inPanel: true })];
  const of = texts => ({ ...opened(below), texts });
  assert.deepEqual(ofPanels(of([behind, within]), of([{ ...behind, y: 400 }, within])), [['text "Word"', 'y', 50, 410, 'wrong']]);
  // One side that takes it for the page's costs no missing and no extra text.
  assert.deepEqual(ofPanels(of([within]), of([{ ...within, inPanel: undefined }])), []);
});

test('a panel that opened at the pointer in the middle of the window is compared with the pointer', () => {
  const at = (panel, control) => ({ ...opened(panel, { control }), atPointer: true });
  const centred = box(170, 250, 300, 100);
  assert.deepEqual(ofPanels(at(centred, box(100, 200, 80, 32)), at(centred, box(112, 200, 80, 32))), [['panel', 'x from the pointer', 30, 18, 'wrong']]);
  // That it leaves the window is stated too.
  assert.deepEqual(ofPanels(at(centred, box(100, 200, 80, 32)), at(box(-20, 250, 300, 100), box(100, 200, 80, 32))).map(f => f.slice(0, 2)),
    [['panel', 'window'], ['panel', 'x side of the pointer']]);
});

// ---- a change in time ----

const overTime = pane => fixture(`switch-demo-light-motion-${pane}`);
const inTime = (reference, pane) => compareMotion(reference, pane).findings.map(describeFinding);

test('a switch that jumps where the reference takes 150 ms is named', () => {
  assert.deepEqual(inTime(overTime('reference'), overTime('webgpu')), [
    'switch 1, colour jumps to the end at once; the reference takes 150 ms',
    'switch-thumb 1, place jumps to the end at once; the reference takes 150 ms',
  ]);
  assert.deepEqual(compareMotion(overTime('reference'), overTime('reference')), { findings: [], notCompared: [] });
});

test('what moves without a partner is listed as not compared', () => {
  const pane = overTime('webgpu');
  const without = read => ({ ...read, unnamed: [] });
  const got = compareMotion(overTime('reference'), { before: without(pane.before), frames: pane.frames.map(without), end: without(pane.end) });
  assert.deepEqual(got.findings.map(f => f.part), ['switch 1, colour']);
  assert.deepEqual(got.notCompared, [{ reason: 'a part that changes over time has no partner', count: 1 }]);
});

test('the control that was clicked is compared with the one clicked in the pane, also where its neighbour is nearer', () => {
  const box = (y, checked) => ({ kind: 'checkbox', label: '', x: 0, y, width: 16, height: 16, border: null, ground: checked ? [0, 0, 0, 1] : [0, 0, 0, 0] });
  // Three boxes, the second checked from the start; the click checks the first.
  const side = (ys, clicked) => {
    const read = first => ({ rows: [], texts: [], unnamed: [], background: [255, 255, 255], controls: ys.map((y, i) => box(y, i === 1 || (i === 0 && first))) });
    return { before: read(false), frames: TIMES.map(() => read(true)), end: read(true), clicked };
  };
  const slow = side([40, 80, 120], { x: 8, y: 48 });
  slow.frames = TIMES.map(time => {
    const read = structuredClone(slow.end);
    read.controls[0].ground[3] = EASE(Math.min(1, time / 150));
    return read;
  });
  const higher = [0, 40, 80];
  assert.deepEqual(inTime(slow, side(higher, { x: 8, y: 8 })), ['checkbox 1, colour jumps to the end at once; the reference takes 150 ms']);
  // Without the clicked ones, the nearest would be taken: the box that was checked before.
  assert.deepEqual(inTime(slow, side(higher)), ['checkbox 1, colour does not change; the reference takes 150 ms']);
});

/** The share of the way at `x`, from 0 to 1, of `cubic-bezier(x1, y1, x2, y2)`. */
const bezier = (x1, y1, x2, y2) => x => {
  const point = (t, a, b) => 3 * (1 - t) ** 2 * t * a + 3 * (1 - t) * t * t * b + t ** 3;
  let low = 0, high = 1;
  for (let i = 0; i < 40; i++) {
    const t = (low + high) / 2;
    if (point(t, x1, x2) < x) low = t; else high = t;
  }
  return point(low, y1, y2);
};
const EASE = bezier(0.4, 0, 0.2, 1);

/** The reads of the reference's switch with only its thumb on the way, `share` of 14 px at each time. */
function thumbOnly(share) {
  const { end } = overTime('reference');
  const at = part => ({ ...end, controls: end.controls.map(c => (c.slot === 'switch-thumb' ? { ...c, x: c.x - 14 * (1 - part) } : c)) });
  return { before: at(0), frames: TIMES.map(time => at(share(time))), end: at(1) };
}
const transition = (curve, ms, late = 0) => thumbOnly(time => curve(Math.min(1, Math.max(0, (time - late) / ms))));
const jumps = thumbOnly(() => 1);
const WHOLE = transition(EASE, 150);
const thumb = words => [`switch-thumb 1, place ${words}`];

test('the same transition passes, also read one frame late', () => {
  for (const late of [0, 16]) assert.deepEqual(inTime(WHOLE, transition(EASE, 150, late)), [], `${late} ms late`);
});

test('no movement, 100 ms, 200 ms and another curve against 150 ms each fail', () => {
  assert.deepEqual(inTime(WHOLE, jumps), thumb('jumps to the end at once; the reference takes 150 ms'));
  const never = thumbOnly(() => 0);
  assert.deepEqual(inTime(WHOLE, { ...never, end: never.before }), thumb('does not change; the reference takes 150 ms'));
  for (const ms of [100, 200]) assert.deepEqual(inTime(WHOLE, transition(EASE, ms)), thumb(`takes ${ms} ms; the reference takes 150 ms`));
  assert.match(inTime(WHOLE, transition(x => x, 150)).join(), /^switch-thumb 1, place is \d+ % of the way after \d+ ms; the reference is \d+ %/);
});

test('a part that moves only in the pane is named, and one that moves in neither is not', () => {
  assert.deepEqual(inTime(jumps, WHOLE), thumb('takes 150 ms; the reference jumps to the end at once'));
  assert.deepEqual(inTime(jumps, jumps), []);
});

// ---- a panel over time ----

const panelRead = (component, pane) => fixture(`${component}-demo-light-motion-panel-${pane}`);
const ofPanel = (reference, pane) => comparePanels(reference, pane).findings.map(describeFinding);

test('a dialog and its backdrop that are there at once are named', () => {
  const [reference, webgpu] = ['reference', 'webgpu'].map(pane => panelRead('dialog', pane));
  assert.deepEqual(ofPanel(reference, webgpu), [
    'panel, opacity jumps to the end at once; the reference takes 100 ms',
    'backdrop, opacity jumps to the end at once; the reference takes 100 ms',
  ]);
  assert.deepEqual(comparePanels(reference, reference), { findings: [], notCompared: [] });
  // The select of the demo opens over its trigger, where the reference has no motion either.
  assert.deepEqual(comparePanels(panelRead('select', 'reference'), panelRead('select', 'webgpu')), { findings: [], notCompared: [] });
});

// `ease`, the curve of the reference's panels.
const PANEL_EASE = bezier(0.25, 0.1, 0.25, 1);
/** A panel that fades in over `ms`, seen `late`, with nothing else on the way. */
function fading(ms, late = 0, curve = PANEL_EASE) {
  const at = opacity => ({ panel: { x: 100, y: 100, width: 200, height: 80, opacity } });
  return { before: {}, frames: TIMES.map(time => at(curve(Math.min(1, Math.max(0, (time - late) / ms))))), end: at(1) };
}
const fade = words => [`panel, opacity ${words}; the reference takes 100 ms`];

test('the same fade passes, also one frame late; no fade, half and twice the time fail', () => {
  for (const late of [0, 16]) assert.deepEqual(ofPanel(fading(100), fading(100, late)), [], `${late} ms late`);
  assert.deepEqual(ofPanel(fading(100), fading(100, 0, () => 1)), fade('jumps to the end at once'));
  for (const ms of [50, 200]) assert.deepEqual(ofPanel(fading(100), fading(ms)), fade(`takes ${ms} ms`));
});

test('the panel is the largest of what appeared outside the control, and the backdrop what covers the window', () => {
  const part = (x, y, width, height, around = -1) => ({ x, y, width, height, around, opacity: 1, alpha: 1 });
  const parts = [part(0, 0, 640, 400), part(100, 100, 200, 100), part(110, 110, 180, 40, 1), part(10, 10, 20, 20), null];
  assert.deepEqual(panelOf(parts, { x: 8, y: 8, width: 40, height: 32 }, { width: 640, height: 400 }), { panel: 1, backdrop: 0 });
});

// ---- one control under another role, and words that CSS writes ----

const atRest = (name, pane) => fixture(`${name}-light-rest-${pane}`);
const role = (kind, expected) => `nobody sees it: the role is ${kind}, in the reference ${expected}`;
const presence = findings => findings.filter(f => f.property === 'presence').map(describeFinding);
const unseen = result => result.notCompared.filter(({ reason }) => reason.startsWith('nobody sees it: '));

test('a link for a button, and a radio for its row, are one control and not a missing and an extra one', () => {
  for (const pane of ['dom', 'webgpu']) {
    const links = compareStructure(atRest('pagination-demo', 'reference'), atRest('pagination-demo', pane));
    assert.deepEqual(presence(links.findings), [], pane);
    assert.deepEqual(unseen(links), [{ reason: role('link', 'button'), count: 5 }], pane);
    // The radios are named by their title, the rows by all they say.
    const radios = compareStructure(atRest('questionnaire-demo', 'reference'), atRest('questionnaire-demo', pane));
    assert.deepEqual(presence(radios.findings).filter(words => /^(radio|questionnaire-choice) /.test(words)), [], pane);
    assert.deepEqual(unseen(radios), [{ reason: role('radio', 'questionnaire-choice'), count: 3 }], pane);
  }
});

test('the line numbers that the reference writes with CSS are its texts', () => {
  for (const pane of ['dom', 'webgpu']) {
    const { findings } = compareStructure(atRest('code-block-line-numbers', 'reference'), atRest('code-block-line-numbers', pane));
    assert.deepEqual(presence(findings), [], pane);
  }
  const reference = atRest('code-block-line-numbers', 'reference');
  const elsewhere = { ...reference, texts: [...reference.texts, { ...reference.texts.find(t => t.text === '1'), x: 400 }] };
  assert.deepEqual(presence(compareStructure(reference, elsewhere).findings), ['text "1" is there, and not in the reference']);
});

test('a read with another role or CSS words has no finding against itself', () => {
  for (const name of ['pagination-demo', 'questionnaire-demo', 'code-block-line-numbers']) {
    const reference = atRest(name, 'reference');
    assert.deepEqual(compareStructure(reference, reference).findings, [], name);
  }
});

const changed = (pane, label, change) => {
  const read = atRest('pagination-demo', pane);
  return { ...read, controls: read.controls.flatMap(c => (c.kind === 'link' && c.label === label ? change(c) : [c])) };
};

test('a link for a button is still compared in size', () => {
  const { findings } = compareStructure(atRest('pagination-demo', 'reference'), changed('dom', '2', c => [{ ...c, width: c.width + 12 }]));
  has(findings, 'button "2"', 'width', 32, 44);
});

test('a button that is missing is named, also where its label is still drawn', () => {
  for (const pane of ['dom', 'webgpu']) {
    const { findings } = compareStructure(atRest('pagination-demo', 'reference'), changed(pane, '3', () => []));
    assert.ok(presence(findings).includes('button "3" is missing'), `${pane}: ${presence(findings)}`);
  }
});

test('two that could be the one control are paired with neither', () => {
  const twice = changed('dom', '3', c => [c, { ...c, kind: 'tab' }]);
  const names = presence(compareStructure(atRest('pagination-demo', 'reference'), twice).findings);
  for (const words of ['button "3" is missing', 'link "3" is there, and not in the reference']) assert.ok(names.includes(words), `${words}: ${names}`);
});

test('the same words at another place are two controls', () => {
  const found = compare([[], [control('button', 0, { label: 'Save' })]], [[], [control('link', 300, { label: 'Save' })]]);
  assert.deepEqual(presence(found.findings), ['button "Save" is missing', 'link "Save" is there, and not in the reference']);
});

const row = (x, more) => control('choice', x, { label: 'Tests', width: 300, height: 44, ...more });
const radio = (x, more) => control('radio', x, { label: 'Tests', slot: 'choice', width: 16, height: 16, ...more });

test('a radio inside the reference\'s row is paired, and their sizes are not compared', () => {
  const found = compare([[], [row(0)]], [[], [radio(10)]]);
  assert.deepEqual(found.findings, []);
  assert.deepEqual(found.notCompared.map(({ reason }) => reason).filter(reason => /role|row/.test(reason)),
    [role('radio', 'choice'), 'the reference names a row and the pane the control inside it: place, size, border and surface are not compared']);
});

test('a radio that the canvas lacks is named, where it names the other ones', () => {
  const at = (item, y) => ({ ...item, y, label: `Choice ${y}` });
  const rows = [at(row(0), 40), at(row(0), 100)];
  const found = compare([[], rows], [[], [at(radio(10), 40)], { canvas: true }]);
  assert.deepEqual(presence(found.findings), ['choice "Choice 100" is missing']);
});

test('a wrapper is not missing where the canvas names another one under its control', () => {
  const group = (x, width) => control('group', x, { width, height: 32 });
  const drawn = [[text('Framework', 20)], [control('select', 0, { label: 'Framework', width: 200, height: 32 })], { canvas: true }];
  const found = compare([[text('Framework', 20)], [group(0, 200), group(168, 24)]], drawn);
  assert.ok(found.notCompared.some(({ reason }) => reason === role('select', 'group')));
  assert.deepEqual(presence(found.findings), []);
  assert.deepEqual(found.notCompared.filter(({ reason }) => /wrapper/.test(reason)), [{ reason: 'a "group" wrapper has no partner', count: 1 }]);
});

test('the differences that nobody sees have a heading of their own', () => {
  const table = structureSection([{
    component: 'pagination', example: 'demo', renderer: 'dom', theme: 'light', state: 'rest', findings: [],
    notCompared: [{ reason: role('link', 'button'), count: 5 }, { reason: 'the pane states no panel', count: 1 }],
  }]);
  assert.match(table, /Differences that nobody sees:\n\n- nobody sees it: the role is link, in the reference button: 5\n\nNot compared:\n\n- the pane states no panel: 1\n/);
});

// ---- the rows of a table ----

const LINE_GREY = 229, FOOT = 250;
/**
 * A read and its picture of two body rows and a footer row of 36 px, from `top` on:
 * `grounds` and `lines` are the grey of each row and of the line at its lower edge,
 * null for none. With `rows`, the read states them, as the reference does.
 */
function table({ top = 0, grounds = [255, 255, FOOT], lines = [LINE_GREY, LINE_GREY, null], rows = false } = {}) {
  const image = { width: 200, height: 160, channels: 3, data: Buffer.alloc(200 * 160 * 3, 255) };
  const fill = (y, height, grey) => image.data.fill(grey, y * 600, (y + height) * 600);
  grounds.forEach((grey, i) => fill(top + i * 36, 36, grey));
  lines.forEach((grey, i) => grey !== null && fill(top + i * 36 + 35, 1, grey));
  const texts = [['INV001', '$250'], ['INV002', '$150'], ['Total', '$400']].flatMap((words, i) => words.map((text, n) => ({
    text, x: 20 + n * 120, y: top + i * 36 + 8, width: 40, height: 20, size: 14, weight: 400, color: [10, 10, 10, 1], block: `${i} ${n}`,
  })));
  const tableRows = [0, 1, 2].map(i => ({ x: 0, y: top + i * 36, width: 200, height: 36, section: i < 2 ? 'tbody' : 'tfoot' }));
  const read = { background: [255, 255, 255], rows: [{ id: 'demo', x: 0, y: 0, width: 200, height: 160 }], texts, controls: [], ...(rows && { tableRows }) };
  return { read, picture: { image, origin: { x: 0, y: 0 } } };
}

const ofRows = findings => findings.filter(f => f.part.startsWith('row '));
const compared = (pane, reference = table({ rows: true })) => {
  const got = compareStructure(reference.read, pane.read, { scale: 1, images: [reference.picture, pane.picture] });
  return { words: ofRows(got.findings).map(describeFinding), notCompared: got.notCompared.map(n => n.reason).filter(reason => reason.includes('table row')) };
};

test('rows with the same grounds and lines have no finding, and a step of grounds is no line', () => {
  assert.deepEqual(compared(table()), { words: [], notCompared: [] });
  assert.deepEqual(compared(table({ lines: [LINE_GREY, null, null] }), table({ rows: true, lines: [LINE_GREY, null, null] })), { words: [], notCompared: [] });
});

test('a footer row without its ground is named, also where it is 5 of 255 from the page', () => {
  assert.deepEqual(compared(table({ grounds: [255, 255, 255] })).words, ['row "Total$400": ground is rgb(255 255 255), in the reference rgb(250 250 250)']);
});

test('a line where the reference has none, a missing one and another colour of one are named', () => {
  assert.deepEqual(compared(table({ lines: [LINE_GREY, LINE_GREY, LINE_GREY] })).words, ['row "Total$400": line below is a line, in the reference none']);
  assert.deepEqual(compared(table({ lines: [null, LINE_GREY, null] })).words, ['row "INV001$250": line below is none, in the reference a line']);
  assert.deepEqual(compared(table({ lines: [180, LINE_GREY, null] })).words, ['row "INV001$250": line below is rgb(180 180 180), in the reference rgb(229 229 229)']);
  const doubled = table();
  doubled.picture.image.data.fill(LINE_GREY, 34 * 600, 35 * 600);
  assert.deepEqual(compared(doubled).words, ['row "INV001$250": line below is 2 px wide, in the reference 1 px wide']);
});

test('a line further under the last row, as that of the next example, is not the row\'s', () => {
  const reference = table({ rows: true });
  reference.picture.image.data.fill(LINE_GREY, 111 * 600, 112 * 600);
  assert.deepEqual(compared(table({ lines: [LINE_GREY, LINE_GREY, LINE_GREY] }), reference).words, ['row "Total$400": line below is a line, in the reference none']);
});

test('a table that stands elsewhere hides no wrong ground or line, and invents none', () => {
  assert.deepEqual(compared(table({ top: 24 })), { words: [], notCompared: [] });
  assert.deepEqual(compared(table({ top: 24, grounds: [255, 255, 255], lines: [LINE_GREY, null, null] })).words,
    ['row "INV002$150": line below is none, in the reference a line', 'row "Total$400": ground is rgb(255 255 255), in the reference rgb(250 250 250)']);
});

test('a line of a box around the table is not taken for the last row\'s, and that is said', () => {
  const reference = table({ rows: true, lines: [LINE_GREY, LINE_GREY, LINE_GREY] });
  reference.read.tableRows.at(-1).line = false;
  assert.deepEqual(compared(table({ lines: [LINE_GREY, LINE_GREY, LINE_GREY] }), reference), { words: [],
    notCompared: ['the line below the last table row is that of a box around the table: whether the row has one too cannot be told'] });
});

test('a row whose texts have no partner is listed as not compared', () => {
  const pane = table();
  pane.read.texts = pane.read.texts.slice(0, 4);
  assert.deepEqual(compared(pane), { words: [], notCompared: ['no text of a table row has a partner'] });
});

/** The pointer on the first body row: `hover` are the grounds of both sides then. */
function hovered(reference, pane, grounds = [[255, 255, FOOT], [255, 255, FOOT]]) {
  const sides = [table({ rows: true }), table()];
  const [expected, actual] = [reference, pane].map((list, i) => table({ grounds: list ?? grounds[i] }).picture);
  const reads = sides.map(side => side.read);
  const [target] = hoverRows(reads[0]);
  const pairs = pairTexts(reads[0].texts, reads[1].texts, false, () => {}).pairs;
  return compareRowHover(reads, pairs, target, { scale: 1, rest: sides.map(side => side.picture), hover: [expected, actual] });
}

test('the first body row and the footer row are the ones to hover', () => {
  const { read } = table({ rows: true });
  assert.deepEqual(hoverRows(read).map(({ n, texts }) => [n, texts[0].text]), [[0, 'INV001'], [1, 'Total']]);
  const taken = { ...read, controls: [{ kind: 'button', x: 16, y: 8, width: 48, height: 20 }] };
  assert.equal(hoverRows(taken)[0].texts[0].text, '$250');
});

test('a hovered row that does not react, reacts otherwise or reacts elsewhere is named', () => {
  const words = (...given) => hovered(...given).findings.map(describeFinding);
  assert.deepEqual(words([244, 255, FOOT], [244, 255, FOOT]), []);
  assert.deepEqual(words([244, 255, FOOT], [255, 255, FOOT]), ['row "INV001$250" does not react; the reference changes its ground']);
  assert.deepEqual(words([244, 255, FOOT], [220, 255, FOOT]), ['row "INV001$250": hover ground is rgb(220 220 220), in the reference rgb(244 244 244)']);
  assert.deepEqual(words([244, 255, FOOT], [244, 244, FOOT]), ['row "INV002$150" changes its ground; the reference does not']);
});

test('a hovered row that changes too little to be seen is listed as not compared', () => {
  const got = hovered([253, 255, FOOT], [255, 255, FOOT]);
  assert.deepEqual(got.findings, []);
  assert.deepEqual(got.notCompared, [{ reason: 'the ground of a hovered row changes too little to be seen, on both sides', count: 1 }]);
});

// ---- the glyphs of Spinners ----

// Crops of the captures at rest: a row of cells for each pane, Lucide's "loader",
// the standard arc at four sizes, in two Badges and in an Empty.
// Each column's `[x, width, y in its row]`. The canvas names no Spinner in a Badge.
const COLUMNS = {
  'loader': [4, 16, 4], 'arc-12': [44, 12, 4], 'arc-16': [84, 16, 4], 'arc-24': [124, 24, 4], 'arc-32': [164, 32, 4],
  'in-badge': [204.1, 12, 4], 'in-badge-outline': [244.4, 12, 4], 'in-empty': [284, 16, 4.3],
};
const glyphs = Object.fromEntries(['reference', 'dom', 'webgpu'].map((pane, row) => [pane, Object.fromEntries(Object.entries(COLUMNS)
  .filter(([name]) => pane !== 'webgpu' || !name.startsWith('in-badge'))
  .map(([name, [x, size, y]]) => [name, { x, y: y + 40 * row, width: size, height: size }]))]));
const sheet = (theme, scale) => ({ image: decodePixels(readFileSync(new URL(`spinner-glyphs-${theme}-${scale}x.png`, folder))), origin: { x: 0, y: 0 } });
/**
 * What the comparison says of the Spinner in one column of the reference and, at the
 * same place of its row, the one that `pane` has in the column `shown`.
 */
function glyphsOf(theme, scale, pane, column, shown = column) {
  const row = { id: 'one', x: 0, y: 0, width: 320, height: 120 };
  const read = (boxes, canvas) => ({
    rows: [row], texts: [], background: [255, 255, 255],
    controls: canvas ? boxes.map(box => ({ ...box, kind: 'status', slot: '', label: '', border: null })) : [],
    ...(canvas ? { canvas: true } : { spinners: boxes }),
  });
  const wanted = glyphs.reference[column], other = glyphs[pane][shown];
  const { image } = sheet(theme, scale);
  const pictures = [{ image, origin: { x: 0, y: 0 } }, { image, origin: { x: other.x - wanted.x, y: other.y - wanted.y } }];
  const box = { x: wanted.x, y: wanted.y, width: other.width, height: other.height };
  const found = compareStructure(read([wanted]), read([box], pane === 'webgpu'), { scale, images: pictures, only: true });
  return { words: found.findings.map(describeFinding), levels: found.findings.map(f => f.level), notCompared: found.notCompared };
}
const everyCapture = ['light', 'dark'].flatMap(theme => [1, 2].flatMap(scale => ['dom', 'webgpu'].map(pane => [theme, scale, pane])));

test('one glyph drawn by the canvas and by the browser is the same at every size, also at a fraction of a pixel', () => {
  for (const [theme, scale, pane] of everyCapture) {
    assert.ok(Object.values(glyphs[pane]).some(box => box.x % 1 || box.y % 1), `${pane} has no box at a fraction of a pixel`);
    for (const column of Object.keys(glyphs[pane])) {
      const found = glyphsOf(theme, scale, pane, column);
      assert.deepEqual([found.words, found.notCompared], [[], []], `${theme} ${scale}x ${pane} ${column}`);
    }
  }
});

test('the arc in the place of another glyph is wrong, whichever side has it', () => {
  for (const [theme, scale, pane] of everyCapture) {
    for (const arc of Object.keys(glyphs[pane]).filter(column => column !== 'loader')) {
      for (const [column, shown] of [['loader', arc], [arc, 'loader']]) {
        const found = glyphsOf(theme, scale, pane, column, shown);
        const name = `${theme} ${scale}x ${pane} ${column} ${shown}`;
        assert.deepEqual([found.levels, found.notCompared], [['wrong'], []], name);
        assert.match(found.words[0], new RegExp(`^Spinner at ${scale}x: ink in other places is \\d\\d %, in the reference 0 %$`), name);
      }
    }
  }
});

test('a Spinner that paints nothing where the reference has ink is wrong', () => {
  const box = { x: 4, y: 4, width: 16, height: 16 };
  const row = { rows: [{ id: 'one', x: 0, y: 0, width: 40, height: 40 }], texts: [], background: [255, 255, 255] };
  const dom = { ...row, controls: [], spinners: [box] };
  const canvas = { ...row, controls: [{ ...box, kind: 'status', slot: '', label: '', border: null }], canvas: true };
  for (const theme of ['light', 'dark']) {
    for (const scale of [1, 2]) {
      // The same box 20 px further right holds only the ground.
      const glyph = sheet(theme, scale), blank = { ...glyph, origin: { x: 20, y: 0 } };
      for (const pane of [dom, canvas]) {
        const found = compareStructure(dom, pane, { scale, images: [glyph, blank], only: true });
        assert.deepEqual(found.findings.map(f => [describeFinding(f), f.level]), [[`Spinner at ${scale}x: glyph is not to be seen, in the reference painted`, 'wrong']], `${theme} ${scale}x`);
        assert.deepEqual(found.notCompared, []);
      }
      // A reference without ink tells nothing of the pane.
      const none = compareStructure(dom, dom, { scale, images: [blank, glyph], only: true });
      assert.deepEqual([none.findings, none.notCompared.map(n => n.reason)], [[], ['Spinner: too little contrast with its ground']]);
    }
  }
});

test('a Spinner that cannot be compared says why, and a read without them says nothing', () => {
  const box = { x: 4, y: 4, width: 16, height: 16 };
  const read = more => ({ rows: [{ id: 'one', x: 0, y: 0, width: 280, height: 120 }], texts: [], controls: [], background: [255, 255, 255], ...more });
  const picture = sheet('light', 1);
  const reasons = (reference, pane) => compareStructure(read(reference), read(pane), { scale: 1, images: [picture, picture], only: true }).notCompared.map(n => n.reason);
  assert.deepEqual(reasons({ spinners: [box] }, { canvas: true }), ['Spinner: the pane names none at the place of one in the reference']);
  assert.deepEqual(reasons({ spinners: [box] }, { spinners: [box, { ...box, x: 84 }] }), ['Spinner: the reference has none at the place of one in the pane']);
  assert.deepEqual(reasons({}, { spinners: [box] }), []);
  assert.equal(glyphOf(picture.image, 1, picture.origin, { ...box, x: 24 }, 4).reason, 'too little contrast with its ground');
  assert.equal(glyphOf(picture.image, 1, picture.origin, { ...box, x: 0 }, 4).reason, 'the box reaches the edge of the picture');
});

test('what a page lists as its Spinners is read from the row of its example', () => {
  const rows = [{ id: 'one', x: 10, y: 20, width: 100, height: 80 }];
  const page = { rows, texts: [], controls: [], spinners: [{ x: 30, y: 60, width: 16, height: 16 }, { x: 30, y: 200, width: 16, height: 16 }] };
  assert.deepEqual(exampleRead(page, 'one').spinners, [{ x: 20, y: 40, width: 16, height: 16 }]);
});
