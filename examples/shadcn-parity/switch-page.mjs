// Where a viewer example puts its switches, texts and cards, read the same way
// from the reference, the DOM pane and the WebGPU pane. The three share their
// rows, so the boxes are compared in page coordinates.
import assert from 'node:assert/strict';
import {evaluate} from './measure-input-text.mjs';

export const PANES = {reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html'};

// Runs in a DOM pane. With `wanted`, finds those texts; without, lists the
// reference's captions and descriptions, which is what `wanted` comes from.
function readDom(id, wanted) {
  const root = document.querySelector(`.sample-id-${id}, [data-example="${id}"]`);
  const box = e => { const r = e.getBoundingClientRect(); return {x: r.x, y: r.y, width: r.width, height: r.height}; };
  const opacity = e => { let all = 1; for (; e; e = e.parentElement) all *= getComputedStyle(e).opacity; return all; };
  // A colour as the browser converts it: 8-bit channels and alpha.
  const rgba = color => {
    const context = new OffscreenCanvas(1, 1).getContext('2d', {willReadFrequently: true});
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
    return [...context.getImageData(0, 0, 1, 1).data];
  };
  const backdrop = e => {
    for (; e; e = e.parentElement) {
      const color = rgba(getComputedStyle(e).backgroundColor);
      if (color[3] === 255) return color;
    }
    return rgba('Canvas');
  };
  const byId = name => name && document.getElementById(name)?.textContent.trim();
  const texts = wanted
    ? wanted.map(text => [...root.querySelectorAll('*')].find(e => !e.children.length && e.textContent.trim() === text))
    : [...root.querySelectorAll('[data-slot=label], [data-slot=field-label], [data-slot=field-description]')]
      .filter(e => !e.querySelector('[data-slot=field]'));
  return {
    switches: [...root.querySelectorAll('[role=switch]')].map(e => ({
      ...box(e),
      checked: e.matches('input') ? e.checked : e.getAttribute('aria-checked') === 'true',
      disabled: e.matches(':disabled') || e.hasAttribute('data-disabled'),
      invalid: e.getAttribute('aria-invalid') === 'true',
      name: e.getAttribute('aria-label') ?? byId(e.getAttribute('aria-labelledby')) ?? e.labels?.[0]?.textContent.trim() ?? '',
    })),
    texts: texts.map(e => e && {...box(e), text: e.textContent.trim(), opacity: opacity(e),
      color: rgba(getComputedStyle(e).color), backdrop: backdrop(e)}),
    cards: [...root.querySelectorAll('label.field-option, [data-slot=field-label]:has(> [data-slot=field])')].map(box),
    order: [...root.querySelectorAll('*')].flatMap(e => e.getAttribute('role') === 'switch' ? ['switch']
      : !e.children.length && (wanted ?? texts.map(t => t.textContent.trim())).includes(e.textContent.trim())
        ? [e.textContent.trim()] : []),
  };
}

async function readGpu(cdp, id, wanted) {
  const found = await evaluate(cdp, `import('./pkg-canvas/shadcn_parity.js').then(m => {
    const origin = document.querySelector('canvas').getBoundingClientRect();
    return {origin: {x: origin.x, y: origin.y},
      controls: JSON.parse(m.debug_example_controls()).filter(c => c.kind === 'toggle' && c.example === '${id}'),
      texts: JSON.parse(m.debug_texts()), cards: JSON.parse(m.debug_painted_views('field-option'))};
  })`, {awaitPromise: true});
  const {x, y} = found.origin;
  const switches = found.controls.map(c => ({x: c.x + x, y: c.y + y, width: c.width, height: c.height,
    checked: c.checked, disabled: !!c.disabled, invalid: c.invalid === true, name: c.name ?? ''}));
  // The other examples repeat some texts: take the one nearest the first switch.
  const near = switches[0]?.y ?? 0;
  return {
    switches,
    texts: wanted.map(text => found.texts.filter(t => t.text === text)
      .map(t => ({text, x: t.x + x, y: t.y + y, width: t.width, height: t.height, opacity: t.opacity, painted: t.color}))
      .sort((a, b) => Math.abs(a.y - near) - Math.abs(b.y - near))[0]),
    cards: found.cards.map(({box: [left, top, width, height]}) => ({x: left + x, y: top + y, width, height}))
      .filter(card => switches.some(s => s.y >= card.y && s.y < card.y + card.height)),
  };
}

/** One example of one pane. `reference` is the reference's snapshot of it. */
export async function snapshot(cdp, pane, id, reference) {
  const wanted = reference?.texts.map(t => t.text);
  if (pane === 'gpu') return readGpu(cdp, id, wanted);
  return evaluate(cdp, `(${readDom})(${JSON.stringify(id)}, ${JSON.stringify(wanted ?? null)})`);
}

// The canvas may paint a faded group into its colours instead of its opacity:
// the fade is what the painted colour shows between the backdrop and the
// reference's colour, on the channel where those are furthest apart.
function fade(found, want) {
  if (!found.painted) return found.opacity;
  const page = want.backdrop.map(v => v / 255), ink = want.color.map(v => v / 255);
  const i = [0, 1, 2].reduce((best, c) => Math.abs(ink[c] - page[c]) > Math.abs(ink[best] - page[best]) ? c : best);
  const alpha = found.opacity * found.painted[3];
  const shown = found.painted[i] * alpha + page[i] * (1 - alpha);
  return (shown - page[i]) / ((ink[i] - page[i]) * ink[3]);
}

/**
 * Ours against the reference: the switches with their places, sizes, states and
 * names, the texts beside them, and the cards. A text may be as wide as its
 * column, so only the side it starts at is compared.
 */
export function compare(ours, reference, context, {rtl = false} = {}) {
  const near = (found, want, what) => assert.ok(Math.abs(found - want) <= 0.6,
    `${context} ${what}: ${found}, reference ${want}`);
  assert.equal(ours.switches.length, reference.switches.length, `${context} switches`);
  reference.switches.forEach((want, i) => {
    const found = ours.switches[i];
    for (const side of ['x', 'y', 'width', 'height']) near(found[side], want[side], `switch ${i} ${side}`);
    for (const state of ['checked', 'disabled', 'invalid']) {
      assert.equal(found[state], want[state], `${context} switch ${i} ${state}`);
    }
    // The reference names a card's switch by all of the card's text, ours by
    // its title, the first text in the card.
    const card = reference.cards.find(c => want.y >= c.y && want.y < c.y + c.height);
    const title = reference.texts.find(t => card ? t.y >= card.y && t.y < card.y + card.height
      : Math.abs(t.y + t.height / 2 - (want.y + want.height / 2)) < 12);
    assert.ok(want.name, `${context} switch ${i} has a name in the reference`);
    assert.equal(found.name, title?.text, `${context} switch ${i} name`);
  });
  reference.texts.forEach((want, i) => {
    const found = ours.texts[i];
    assert.ok(found, `${context} text missing: ${want.text}`);
    near(rtl ? found.x + found.width : found.x, rtl ? want.x + want.width : want.x, `${want.text} start`);
    near(found.y, want.y, `${want.text} y`);
    near(found.height, want.height, `${want.text} height`);
    const faded = fade(found, want);
    assert.ok(Math.abs(faded - want.opacity) <= 0.005,
      `${context} ${want.text} opacity: ${faded}, reference ${want.opacity}`);
  });
  assert.equal(ours.cards.length, reference.cards.length, `${context} cards`);
  reference.cards.forEach((want, i) => {
    for (const side of ['x', 'y', 'width', 'height']) near(ours.cards[i][side], want[side], `card ${i} ${side}`);
  });
  if (ours.order) assert.deepEqual(ours.order, reference.order, `${context} order`);
}

const middle = r => ({x: r.x + r.width / 2, y: r.y + r.height / 2});

/**
 * Presses every switch, the text that names it and, in a card, the card: each
 * press changes that switch once, or nothing when it is disabled. The points
 * come from the reference, which the boxes were compared with.
 */
export async function presses(read, click, reference, context) {
  const states = async () => (await read()).switches.map(s => s.checked);
  for (const [i, target] of reference.switches.entries()) {
    const row = reference.texts.filter(t => t.y < target.y + target.height + 12 && t.y + t.height > target.y - 12);
    const spots = {switch: middle(target), label: row[0] && middle(row[0])};
    const card = reference.cards.find(c => target.y >= c.y && target.y < c.y + c.height);
    if (card) spots.card = {x: card.x + card.width / 2, y: card.y + card.height - 6};
    assert.ok(spots.label, `${context} switch ${i} has a text`);
    for (const [what, point] of Object.entries(spots)) {
      const before = await states();
      await click(point);
      const after = [...before];
      if (!target.disabled) after[i] = !after[i];
      assert.deepEqual(await states(), after, `${context} switch ${i} press on its ${what}`);
    }
  }
}
