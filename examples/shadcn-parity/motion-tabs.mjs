// The `tabs` part of verify-motion.mjs: a trigger of `tabs-placed` on its way
// from one look to the next, by what the painter was given.
import { setTimeout as delay } from 'node:timers/promises';
import { evaluate } from './measure-input-text.mjs';
import { over, parse, settle, shadows } from './measured/verify-canvas.mjs';

// The painter's shadow: its falloff per unit of blur radius, and the part of a
// colour's alpha that it shows (as in tabs-cells.mjs).
const EXTENT = 0.7;
const SHADOW_ALPHA = 0.6;
const CLEAR = [0, 0, 0, 0];
// A turned back change is turned here.
const TURN = 60;

// What a trigger does, on either page. A `turn` acts while the step before it
// is half way.
const FOCUS = [
  { name: 'hover on', act: on => on.hover(1) },
  { name: 'hover off', act: on => on.leave() },
  { name: 'focus on', act: on => on.focus() },
  { name: 'focus off', act: on => on.blur() },
];
const SELECT = [
  { name: 'select', act: on => on.click(1) },
  { name: 'select back', act: on => on.click(0) },
  { name: 'select again', act: on => on.click(1) },
  { name: 'turned back', act: on => on.click(0), turn: true },
];

// Runs in the reference page: what the list and the two triggers show.
const READ = `(() => {
  const box = element => getComputedStyle(element);
  return { list: box(document.querySelector('[data-slot=tabs-list]')).backgroundColor,
    triggers: [0, 1].map(i => {
      const element = document.querySelector('[data-tab="' + i + '"]');
      const s = box(element), line = getComputedStyle(element, '::after');
      return { fill: s.backgroundColor, border: s.borderTopColor, shadow: s.boxShadow, text: s.color,
        style: s.outlineStyle, width: parseFloat(s.outlineWidth), outline: s.outlineColor,
        line: line.backgroundColor, opacity: Number(line.opacity) };
    }) };
})()`;

async function readReference(cdp, shared, ms) {
  await shared.hold(cdp, ms);
  const read = await evaluate(cdp, READ);
  const found = read.triggers.map(trigger => ({ ...trigger, shadow: shadows(trigger.shadow) }));
  const names = [read.list, ...found.flatMap(t => [t.fill, t.border, t.text, t.outline, t.line, ...t.shadow.map(l => l.color)])];
  const values = await evaluate(cdp, `(${parse})(${JSON.stringify(names)})`);
  const color = name => values[names.indexOf(name)];
  return { list: color(read.list), triggers: found.map(t => ({
    fill: color(t.fill), border: color(t.border), text: color(t.text),
    outline: t.style === 'none' ? null : { color: color(t.outline), width: t.width },
    line: color(t.line), opacity: t.opacity,
    shadow: t.shadow.map(l => ({ color: color(l.color), x: parseFloat(l.x), y: parseFloat(l.y),
      blur: parseFloat(l.blur), spread: parseFloat(l.spread) })),
  })) };
}

const near = (a, b, by = 0.001) => a.every((v, i) => Math.abs(v - b[i]) <= by);
const grown = ([x, y, w, h], by) => [x - by, y - by, w + 2 * by, h + 2 * by];

// `theirs` and what the painter was given for the two triggers, composed over
// what each lies on.
function compare(at, theirs, tabs, page, linear, shared) {
  const { same } = shared;
  const css = (color, under) => over(color, under).map(v => v * 255);
  const shown = (color, under) => over(color, under, linear).map(v => v * 255);
  const color = (what, want, wantUnder, got, gotUnder) =>
    same(what, css(want, wantUnder), shown(got, gotUnder), shared.COLOR);
  const around = over(theirs.list, page);
  theirs.triggers.forEach((want, i) => {
    const where = `${at} trigger ${i}`;
    const trigger = tabs.triggers[i];
    const [x, y, width, height] = trigger.box;
    // The underline hangs below its trigger, the panel starts further down.
    const own = tabs.shapes.filter(({ rect: [sx, sy, sw, sh] }) => {
      const across = sx + sw / 2, down = sy + sh / 2;
      return across > x && across < x + width && down > y && down < y + height + 8
        && !near([sx, sy, sw, sh], tabs.list.box);
    });
    const take = test => {
      const found = own.findIndex(test);
      return found < 0 ? null : own.splice(found, 1)[0];
    };
    const line = take(shape => shape.rect[3] < 5);
    const box = take(shape => near(shape.rect, trigger.box) && Math.abs((shape.border?.width ?? 0) - 1) < 0.001);
    const fill = box?.fill ?? CLEAR;
    const inside = over(want.fill, around), painted = over(fill, around, linear);
    color(`${where} fill`, want.fill, around, fill, around);
    color(`${where} border colour`, want.border, inside, box?.border.color ?? CLEAR, painted);

    const text = trigger.texts[0];
    color(`${where} text colour`, want.text, inside, text ? [...text.color.slice(0, 3), text.shown] : CLEAR, painted);

    const [r, g, b, a] = want.line;
    color(`${where} underline`, [r, g, b, a * want.opacity], around, line?.fill ?? CLEAR, around);

    // The strokes outside the box: the ring under the outline.
    const ring = want.shadow.find(l => l.blur === 0 && l.spread > 0 && l.color[3] > 0);
    const strokes = own.filter(shape => shape.rect[2] > trigger.box[2]);
    same(`${where} strokes outside the box`, Number(!!ring) + Number(!!want.outline), strokes.length, 0);
    const stroke = (name, expected, found, size) => {
      same(`${where} ${name} width`, size, found?.border.width ?? 0, shared.LENGTH);
      if (!found) return;
      same(`${where} ${name} box`, grown(trigger.box, size), found.rect, shared.LENGTH);
      color(`${where} ${name} colour`, expected, around, found.border.color, around);
    };
    if (ring) stroke('ring', ring.color, strokes[0], ring.spread);
    if (want.outline) stroke('outline', want.outline.color, strokes.at(-1), want.outline.width);
    same(`${where} shapes left over`, 0, own.length - strokes.length, 0);

    // A shadow cut to the outside of its box is listed once for each strip.
    const cast = [...new Map(tabs.shadows.filter(s => near(s.rect, trigger.box))
      .map(s => [JSON.stringify([s.blur, s.spread, s.offset, s.color]), s])).values()];
    // Chrome's alpha is in 8 bits: near the end of a motion it reads 0 while the
    // layer still has a size. Such a layer is compared if it is painted.
    const drops = want.shadow.filter(l => l.blur > 0 && (l.color[3] > 0 || cast.length > 0));
    same(`${where} blurred shadows`, drops.length, cast.length, 0);
    drops.forEach((layer, n) => {
      // The painter takes them from the last to the first.
      const found = cast.at(-1 - n);
      if (!found) return;
      const ramp = layer.blur / 2 * Math.sqrt(2 * Math.PI);
      same(`${where} shadow ${n} geometry`, [ramp / EXTENT, layer.spread - ramp / 2, layer.x, layer.y],
        [found.blur, found.spread, ...found.offset], shared.LENGTH);
      const [sr, sg, sb, sa] = found.color;
      color(`${where} shadow ${n} colour`, layer.color, around, [sr, sg, sb, sa * SHADOW_ALPHA], around);
    });
  });
}

const query = (theme, variant) => `component=tabs-placed&theme=${theme}&lang=en&selected=0&variant=${variant}`;

// The reference's values for each step, and its page colour.
async function reference(theme, variant, steps, shared, scale) {
  const found = { steps: [] };
  await shared.page(`${shared.origin}/viewer-reference/index.html?${query(theme, variant)}`, 800, async cdp => {
    [found.page] = await evaluate(cdp, `(${parse})([getComputedStyle(document.body).backgroundColor])`);
    shared.same(`${query(theme, variant)}: the scale`, scale, await evaluate(cdp, 'devicePixelRatio'), 0);
    await shared.crawl(cdp);
    const centre = i => evaluate(cdp, `(() => { const b = document.querySelector('[data-tab="${i}"]').getBoundingClientRect();
      return { x: b.x + b.width / 2, y: b.y + b.height / 2 }; })()`);
    const focused = () => evaluate(cdp, `document.activeElement.getAttribute('data-tab') === '0'`);
    const on = {
      hover: async i => shared.move(cdp, await centre(i)),
      leave: () => shared.move(cdp, { x: 1, y: 1 }),
      click: async i => shared.click(cdp, await centre(i)),
      // By the Tab key, which passes the button before the Tabs.
      focus: async () => {
        for (let n = 0; n < 4 && !await focused(); n++) await shared.press(cdp, 'Tab', 9);
        if (!await focused()) throw new Error('the reference: no focus on the tab');
      },
      blur: () => shared.press(cdp, 'Tab', 9),
    };
    for (const [n, step] of steps.entries()) {
      const turned = steps[n + 1]?.turn;
      await step.act(on);
      const read = [];
      for (const ms of turned ? [0, TURN / 2] : shared.times) read.push(await readReference(cdp, shared, ms));
      if (turned) await shared.hold(cdp, TURN);
      else await shared.finish(cdp);
      found.steps.push(read);
    }
  }, { scale });
  return found;
}

// The canvas's clock, place and report, and the same actions.
async function onCanvas(cdp, api, shared) {
  const report = () => api('return JSON.parse(api.debug_painted_tabs())[0];');
  const [ox, oy] = await evaluate(cdp, `(() => { const b = document.querySelector('canvas').getBoundingClientRect(); return [b.x, b.y]; })()`);
  const centre = async i => {
    const [x, y, width, height] = (await report()).triggers[i].box;
    return { x: ox + x + width / 2, y: oy + y + height / 2 };
  };
  const focused = async () => (await report()).triggers[0].focused;
  const on = {
    hover: async i => shared.move(cdp, await centre(i)),
    leave: () => shared.move(cdp, { x: 1, y: 1 }),
    click: async i => shared.click(cdp, await centre(i)),
    focus: async () => {
      await evaluate(cdp, `document.querySelector('canvas').focus()`);
      for (let n = 0; n < 4 && !await focused(); n++) await shared.press(cdp, 'Tab', 9);
      if (!await focused()) throw new Error('the canvas: no focus on the tab');
    },
    blur: () => shared.press(cdp, 'Tab', 9),
  };
  return { report, on };
}

async function motion(theme, variant, steps, shared, scale = 1) {
  const theirs = await reference(theme, variant, steps, shared, scale);
  const name = `tabs ${theme} ${variant}${scale > 1 ? ` at ${scale}x` : ''}`;
  // Each step must be seen on its way, or this compares nothing that moves.
  steps.forEach((step, n) => {
    if (steps[n + 1]?.turn) return;
    const [start, , middle, , end] = theirs.steps[n].map(read => JSON.stringify(read));
    shared.same(`${name} ${step.name}: the reference moves`, 1, Number(middle !== start && middle !== end), 0);
  });
  await shared.canvasPage(query(theme, variant), 800, async (cdp, { api, time, running, linear }) => {
    let base = 1000;
    await time(base);
    const { report, on } = await onCanvas(cdp, api, shared);
    shared.same(`${name}: the scale of the canvas`, scale, await evaluate(cdp, 'devicePixelRatio'), 0);
    for (const [n, step] of steps.entries()) {
      const turned = steps[n + 1]?.turn;
      await step.act(on);
      for (const [i, ms] of (turned ? [0, TURN / 2] : shared.times).entries()) {
        await time(base + ms);
        compare(`${name} ${step.name} at ${ms} ms`, theirs.steps[n][i], await report(), theirs.page, linear, shared);
      }
      if (turned) {
        base += TURN;
        await time(base);
      } else {
        base += 1000;
        await time(base);
        shared.same(`${name} ${step.name}: still moving after the end`, 0, await running() === false ? 0 : 1, 0);
      }
    }
  }, scale);
  return theirs;
}

// Reduced motion shows the end at once, also when asked for on the way. `ends`
// are the reference's last values after a selection and after its way back.
async function still(theme, variant, theirs, shared) {
  const [selected, back] = [theirs.steps[0], theirs.steps[1]].map(step => step.at(-1));
  const name = `tabs ${theme} ${variant} reduced motion`;
  await shared.canvasPage(query(theme, variant), 800, async (cdp, { api, time, running, linear }) => {
    await time(1000);
    const { report, on } = await onCanvas(cdp, api, shared);
    const ended = async (at, want) => {
      compare(at, want, await report(), theirs.page, linear, shared);
      shared.same(`${at}: nothing moves`, 0, await running() === false ? 0 : 1, 0);
    };
    const reduce = async value => {
      await shared.media(cdp, value);
      await delay(100);
      await evaluate(cdp, settle, { awaitPromise: true });
    };
    await reduce(true);
    await on.click(1);
    await ended(`${name}: a selection`, selected);
    await reduce(false);
    await time(2000);
    await on.click(0);
    await time(2075);
    shared.same(`${name}: on the way before it`, 1, Number(await running()), 0);
    await reduce(true);
    await ended(`${name}: asked for on the way`, back);
  });
}

export async function tabsMotion(shared) {
  for (const theme of ['light', 'dark']) {
    for (const variant of ['default', 'line']) {
      // A page of its own: a canvas that was pressed shows no keyboard ring.
      await motion(theme, variant, FOCUS, shared);
      const selected = await motion(theme, variant, SELECT, shared);
      await still(theme, variant, selected, shared);
    }
  }
  // Chrome cuts an outline on its way to whole device pixels.
  await motion('light', 'default', FOCUS, shared, 2);
}
