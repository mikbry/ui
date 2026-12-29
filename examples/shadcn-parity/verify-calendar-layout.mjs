// The Calendar's layout against the reference, live: every Calendar example and
// the calendar in every Date Picker panel, DOM and canvas, at both widths.
// Boxes are relative to the calendar's own top left corner. Where the example
// stands in a card, the card's size and the calendar's place in it count too.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_PAINT, canvasPicture } from './canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const paths = { reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html' };
const widths = [420, 1000];
const ids = async page => JSON.parse(await readFile(new URL(`./viewer-${page}-rows.json`, import.meta.url))).map(row => row.id);
const examples = { calendar: await ids('calendar'), 'date-picker': await ids('date-picker') };
const TOLERANCE = 0.5;
// The labels of the presets example's buttons.
const PRESETS = ['Today', 'Tomorrow', 'In 3 days', 'In a week', 'In 2 weeks'];

// The same day in every pane and in every year. Time still passes.
const clock = `(() => {
  const Real = Date;
  const offset = new Real(2026, 11, 21, 12).getTime() - Real.now();
  globalThis.Date = class extends Real {
    constructor(...args) { super(...(args.length ? args : [Real.now() + offset])); }
    static now() { return Real.now() + offset; }
  };
})()`;

// Runs in the page. Reads one calendar of the DOM, ours or the reference's.
function readDom(calendar, reference, presets) {
  const origin = calendar.getBoundingClientRect();
  const box = b => [b.x - origin.x, b.y - origin.y, b.width, b.height];
  const visible = e => e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden';
  const all = (mine, theirs) => [...calendar.querySelectorAll(reference ? theirs : mine)].filter(visible);
  const slot = name => `[data-slot="calendar-${name}"]`;
  const months = all(slot('month'), '.rdp-month');
  const textBox = e => {
    const range = document.createRange();
    range.selectNodeContents(e);
    return box(range.getBoundingClientRect());
  };
  const styled = e => {
    const style = getComputedStyle(e);
    return { font: parseFloat(style.fontSize), line: parseFloat(style.lineHeight) };
  };
  const pickers = all(`${slot('month-picker')}, ${slot('year-picker')}`, '.rdp-dropdown_root');
  const style = getComputedStyle(calendar);
  const written = (node, name) => {
    const range = document.createRange();
    range.selectNodeContents(node);
    const b = range.getBoundingClientRect();
    const element = node.nodeType === Node.TEXT_NODE ? node.parentElement : node;
    return { name, x: b.x - origin.x, width: b.width, middle: b.y - origin.y + b.height / 2, font: styled(element).font };
  };
  // A day with a second line: its number and that line.
  const parts = day => {
    const note = day.querySelector(reference ? 'span' : '[data-slot=calendar-annotation]');
    return note ? [written(day.firstChild, 'number'), written(note, 'annotation')] : [];
  };
  const holder = calendar.closest('[data-slot=card]');
  const card = holder?.getBoundingClientRect();
  const footed = holder?.querySelector('[data-slot=card-footer]');
  const within = selector => [...(holder?.querySelectorAll(selector) ?? [])].filter(visible);
  const rect = e => box(e.getBoundingClientRect());
  const footer = footed ? rect(footed) : null;
  return {
    footer,
    buttons: within('button').filter(b => presets.includes(b.textContent.trim()))
      .map(e => ({ name: e.textContent.trim(), box: rect(e) })),
    labels: within('label').map(e => written(e, e.textContent.trim())),
    groups: within('[data-slot=input-group]').map((e, i) => ({ name: `${i}`, box: rect(e) })),
    icons: within('[data-slot=input-group] svg').map((e, i) => ({ name: `${i}`, box: rect(e) })),
    card: card && { size: [card.width, card.height], calendar: [origin.x - card.x, origin.y - card.y] },
    left: origin.x,
    top: origin.y,
    size: [origin.width, origin.height],
    monthsBottom: Math.max(...months.map(m => m.getBoundingClientRect().bottom)) - origin.y
      + parseFloat(style.paddingBottom) + parseFloat(style.borderBottomWidth),
    previous: all(slot('previous-month'), '.rdp-button_previous').map(e => box(e.getBoundingClientRect())),
    next: all(slot('next-month'), '.rdp-button_next').map(e => box(e.getBoundingClientRect())),
    // The arrows' corners show in their hover fill and their focus ring.
    arrowCorners: all(`${slot('previous-month')}, ${slot('next-month')}`, '.rdp-button_previous, .rdp-button_next')
      .map(e => getComputedStyle(e).borderRadius),
    captions: pickers.length ? [] : all(slot('caption'), '.rdp-caption_label').map(e => {
      const b = textBox(e);
      return { name: e.textContent.trim(), x: b[0], width: b[2], middle: b[1] + b[3] / 2 };
    }),
    pickers: pickers.map(e => {
      const select = e.querySelector('select');
      const rtl = getComputedStyle(e).direction === 'rtl';
      // The reference shows a label over its select; ours is the select itself,
      // whose text starts inside its border and padding.
      const label = e.querySelector('.rdp-caption_label');
      const of = getComputedStyle(select);
      const bounds = select.getBoundingClientRect();
      const inset = side => parseFloat(of[`border${side}Width`]) + parseFloat(of[`padding${side}`]);
      const shown = label && [...label.childNodes].find(n => n.nodeType === Node.TEXT_NODE);
      const range = document.createRange();
      if (shown) range.selectNodeContents(shown);
      const written = shown ? range.getBoundingClientRect() : null;
      const start = written ? (rtl ? written.right : written.left)
        : rtl ? bounds.right - inset('Right') : bounds.left + inset('Left');
      return {
        name: select.selectedOptions[0]?.textContent, box: box(e.getBoundingClientRect()),
        start: start - origin.x, arrow: box(e.querySelector('svg').getBoundingClientRect()),
      };
    }),
    weekdays: all(slot('weekday'), '.rdp-weekday').filter(e => e.textContent.trim())
      .map(e => ({ name: e.textContent.trim(), box: box(e.getBoundingClientRect()), ...styled(e) })),
    numbers: all(slot('week-number'), '.rdp-week_number')
      .map(e => ({ name: e.textContent.trim(), box: box(e.getBoundingClientRect()), font: styled(e).font })),
    days: all(`${slot('day')}[data-day]`, 'td.rdp-day button').map(e => ({
      month: months.findIndex(m => m.contains(e)),
      name: e.textContent.trim(),
      box: box(e.getBoundingClientRect()),
      parts: parts(e),
    })),
  };
}

// Runs in the page. The same record from the canvas, by example.
async function readCanvas(presets) {
  const module = await import(new URL('./pkg-canvas/shadcn_parity.js', document.baseURI).href);
  const controls = JSON.parse(module.debug_calendars());
  const texts = JSON.parse(module.debug_texts());
  const examples = JSON.parse(module.debug_example_boxes());
  const cardBox = node => node?.slot === 'card' ? node.box
    : (node?.children ?? []).reduce((found, child) => found ?? cardBox(child), undefined);
  const inside = (outer, x, y) => x >= outer.x && x <= outer.x + outer.width && y >= outer.y && y <= outer.y + outer.height;
  const painted = (control, name = control.name) => texts.find(text => text.text === name
    && inside(control, text.x + text.width / 2, text.y + text.height / 2));
  const found = JSON.parse(module.debug_example_controls());
  const nodes = node => node ? [node, ...(node.children ?? []).flatMap(nodes)] : [];
  const result = {};
  for (const root of controls.filter(c => c.slot === 'calendar')) {
    const mine = controls.filter(c => c.sample === root.sample);
    const of = (...slots) => mine.filter(c => slots.includes(c.slot));
    const box = c => [c.x - root.x, c.y - root.y, c.width, c.height];
    const months = of('calendar-month');
    const pickers = of('calendar-month-picker', 'calendar-year-picker');
    const type = c => {
      const text = painted(c);
      return { font: text?.size ?? null, line: text?.height ?? null };
    };
    const card = cardBox(examples.find(e => e.id === root.sample)?.example);
    const tree = nodes(examples.find(e => e.id === root.sample)?.example);
    const footed = tree.find(n => n.slot === 'card-footer')?.box;
    const moved = b => [b[0] - root.x, b[1] - root.y, b[2], b[3]];
    const mineControls = found.filter(c => c.example === root.sample);
    const written = (text, name) => {
      const [, left, right] = text?.lines[0] ?? [];
      return { name, x: left - root.x, width: right - left, middle: text?.y + text?.height / 2 - root.y, font: text?.size };
    };
    // Text of the card's footer, not the days.
    const labels = !footed ? [] : texts.filter(t => inside({ x: footed[0], y: footed[1], width: footed[2], height: footed[3] }, t.x + 1, t.y + t.height / 2)
      && /Time$/.test(t.text));
    const listed = (kind, list) => list.map((b, i) => ({ name: `${i}`, box: moved(b) }));
    result[root.sample] = {
      footer: footed ? moved(footed) : null,
      buttons: mineControls.filter(c => c.kind === 'button' && presets.includes(c.label))
        .map(c => ({ name: c.label, box: moved([c.x, c.y, c.width, c.height]) })),
      labels: labels.map(t => written(t, t.text)),
      groups: listed('group', tree.filter(n => /(^| )input-group( |$)/.test(n.class)).map(n => n.box)),
      icons: listed('icon', mineControls.filter(c => c.kind === 'icon').map(c => [c.x, c.y, c.width, c.height])),
      card: card && { size: [card[2], card[3]], calendar: [root.x - card[0], root.y - card[1]] },
      left: root.x + document.querySelector('canvas').getBoundingClientRect().x,
      top: root.y + document.querySelector('canvas').getBoundingClientRect().y,
      size: [root.width, root.height],
      monthsBottom: Math.max(...months.map(m => m.y + m.height)) - root.y,
      previous: of('calendar-previous-month').map(box),
      next: of('calendar-next-month').map(box),
      captions: pickers.length ? [] : of('calendar-caption').map(c => {
        const text = painted(c);
        const left = text?.lines[0]?.[1], right = text?.lines[0]?.[2];
        return { name: c.name, x: left - root.x, width: right - left, middle: text?.y + text?.height / 2 - root.y };
      }),
      // Its debug output has no box for a select's arrow.
      pickers: pickers.map(c => {
        const [, left, right] = painted(c)?.lines[0] ?? [];
        // Right to left, the month stands right of the year.
        const rtl = pickers[0].x > pickers.at(-1).x;
        return { name: c.name, box: box(c), start: (rtl ? right : left) - root.x };
      }),
      weekdays: of('calendar-weekday').filter(c => c.name).map(c => ({ name: c.name, box: box(c), ...type(c) })),
      numbers: of('calendar-week-number').map(c => ({ name: c.name, box: box(c), font: type(c).font })),
      days: of('calendar-day').filter(c => c.date && c.name).map(c => ({
        month: months.findIndex(m => inside(m, c.x + c.width / 2, c.y + c.height / 2)),
        name: c.name.replace('\n', ''),
        box: box(c),
        parts: !c.name.includes('\n') ? [] : c.name.split('\n')
          .map((part, i) => written(painted(c, part), i ? 'annotation' : 'number')),
      })),
    };
  }
  return result;
}

// Runs in the page. The frame of an open Date Picker panel.
function readPanel(calendar) {
  const panel = calendar.closest('[data-slot=popover-content], .date-picker-popup');
  const style = getComputedStyle(panel);
  const bounds = panel.getBoundingClientRect();
  // Tailwind composes its shadow with empty layers, which paint nothing.
  const shadow = style.boxShadow.split(/,(?![^(]*\))/).map(layer => layer.trim())
    .filter(layer => !/(rgba\(0, 0, 0, 0\)|\/ 0\)) 0px 0px 0px 0px$/.test(layer)).sort().join(', ');
  return {
    size: [bounds.width, bounds.height],
    border: style.borderTopWidth,
    radius: style.borderTopLeftRadius,
    shadow,
  };
}

async function until(read, what, attempts = 200) {
  for (let attempt = 0; attempt < attempts; attempt++) {
    const value = await read();
    if (value) return value;
    await delay(25);
  }
  throw new Error(`Timed out: ${what}`);
}

async function load(cdp, pane, page, width, height) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  // A new query string makes each load a new document.
  const url = `http://127.0.0.1:${port}/${paths[pane]}?component=${page}&theme=light&width=${width}${pane === 'gpu' ? '&canvasRenderMode=readable' : ''}`;
  await cdp.send('Page.navigate', { url });
  await until(() => evaluate(cdp, `location.href === ${JSON.stringify(url)}
    && document.documentElement?.dataset.smoke === 'pass'`).catch(() => false), url, 1200); // a canvas may start slowly
  await evaluate(cdp, 'document.fonts.ready.then(() => true)', { awaitPromise: true });
  await delay(400);
}

const scope = (pane, id) => pane === 'reference' ? `[data-example="${id}"]` : `.sample-id-${id}`;

// Previous makes the pickers choose other labels, here a long month name too,
// and brings days of a neighbouring month back.
const turned = ['caption', 'custom-days'];

async function click(cdp, at) {
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...at });
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', { type, ...at, button: 'left', clickCount: 1 });
  }
}

async function calendarPage(cdp, pane, width) {
  await load(cdp, pane, 'calendar', width, 4600);
  const read = () => pane === 'gpu' ? evaluate(cdp, `(${readCanvas})(${JSON.stringify(PRESETS)})`, { awaitPromise: true }) : evaluate(cdp, `Object.fromEntries(${JSON.stringify(examples.calendar)}.flatMap(id => {
    const example = document.querySelector(${JSON.stringify(scope(pane, '__'))}.replace('__', id));
    const calendar = example?.querySelector('[data-slot=calendar]');
    return calendar ? [[id, (${readDom})(calendar, ${pane === 'reference'}, ${JSON.stringify(PRESETS)})]] : [];
  }))`);
  const result = await read();
  // The colours that the card's footer and its top line are painted in.
  for (const entry of Object.values(result)) {
    if (!entry.footer) continue;
    const [x, y, width, height] = entry.footer;
    entry.fill = await pixel(cdp, pane, entry.left + x + 3, entry.top + y + height / 2);
    entry.line = await pixel(cdp, pane, entry.left + x + width / 2, entry.top + y + 0.5);
  }
  for (const id of turned) {
    const { left, top, previous: [[x, y, width, height]] } = result[id];
    await click(cdp, { x: left + x + width / 2, y: top + y + height / 2 });
    // Away from the arrow, so that no hover or tooltip stays.
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 });
    await delay(250);
    const next = (await read())[id];
    assert.notDeepStrictEqual(next.days, result[id].days, `${pane} ${id}: Previous did not turn the month`);
    result[`${id} after Previous`] = next;
  }
  return result;
}

async function pixel(cdp, pane, x, y) {
  const clip = { x: Math.floor(x), y: Math.floor(y), width: 1, height: 1 };
  const data = pane === 'gpu' ? await evaluate(cdp, `(${canvasPicture})(${JSON.stringify(clip)})`, { awaitPromise: true })
    : (await cdp.send('Page.captureScreenshot', {
      format: 'png', captureBeyondViewport: false, clip: { ...clip, scale: 1 },
    })).data;
  return evaluate(cdp, `new Promise(resolve => {
    const image = new Image();
    image.onload = () => {
      const context = new OffscreenCanvas(1, 1).getContext('2d');
      context.drawImage(image, 0, 0);
      resolve([...context.getImageData(0, 0, 1, 1).data].slice(0, 3));
    };
    image.src = 'data:image/png;base64,${data}';
  })`, { awaitPromise: true });
}

const openCalendar = '[...document.querySelectorAll("[data-slot=calendar]")].find(e => e.getClientRects().length)';

async function datePickerPage(cdp, pane, width) {
  // Tall enough for every trigger and the panel below it.
  await load(cdp, pane, 'date-picker', width, 2400);
  const result = {};
  for (const id of examples['date-picker']) {
    // The trigger is the example's last button.
    const at = await until(() => evaluate(cdp, pane === 'gpu'
      ? `import(new URL('./pkg-canvas/shadcn_parity.js', document.baseURI).href).then(module => {
          const canvas = document.querySelector('canvas').getBoundingClientRect();
          const found = JSON.parse(module.debug_example_controls())
            .filter(c => c.example === '${id}' && c.kind === 'button').at(-1);
          return found && { x: canvas.x + found.x + found.width / 2, y: canvas.y + found.y + found.height / 2 };
        })`
      : `(() => {
          const button = [...document.querySelector('${scope(pane, id)}').querySelectorAll('button')]
            .filter(b => b.getClientRects().length).at(-1);
          const b = button?.getBoundingClientRect();
          return b && { x: b.x + b.width / 2, y: b.y + b.height / 2 };
        })()`, { awaitPromise: true }), `${pane} ${width} ${id}: trigger`);
    await click(cdp, at);
    await until(() => evaluate(cdp, `!!(${openCalendar})`), `${pane} ${width} ${id}: panel`);
    // Past the reference's entry animation.
    await delay(250);
    // The canvas page asks for the caption's font only when a panel opens.
    await evaluate(cdp, `${openCalendar}.getBoundingClientRect() && document.fonts.ready.then(() => true)`, { awaitPromise: true });
    result[id] = await evaluate(cdp, `(() => {
      const calendar = ${openCalendar};
      return { ...(${readDom})(calendar, ${pane === 'reference'}, []), panel: (${readPanel})(calendar) };
    })()`);
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    }
    await until(() => evaluate(cdp, `!(${openCalendar})`), `${pane} ${width} ${id}: closed panel`);
  }
  return result;
}

function compare(report, where, expected, actual) {
  const differ = (part, want, got) => report.push({ ...where, part, expected: want, found: got });
  const value = (part, want, got, tolerance = TOLERANCE) => {
    const number = typeof want === 'number';
    if (number ? !(Math.abs(want - got) <= tolerance) : want !== got) {
      differ(part, number ? +want.toFixed(2) : want, number && typeof got === 'number' ? +got.toFixed(2) : got);
    }
  };
  const box = (part, want, got) => {
    if (want.some((side, i) => !(Math.abs(side - got[i]) <= TOLERANCE))) {
      differ(part, want.map(n => +n.toFixed(2)).join(' '), got.map(n => +n.toFixed(2)).join(' '));
    }
  };
  // Where the page puts the calendar. A panel's place is another check's.
  if (!expected.panel) value('calendar left', expected.left, actual.left);
  value('calendar width', expected.size[0], actual.size[0]);
  value('calendar height', expected.size[1], actual.size[1]);
  if (expected.card) {
    if (!actual.card) differ('card', 'present', 'missing');
    else for (const part of ['size', 'calendar']) {
      value(`card ${part} x`, expected.card[part][0], actual.card[part][0]);
      value(`card ${part} y`, expected.card[part][1], actual.card[part][1]);
    }
  }
  if (expected.footer) {
    if (!actual.footer) differ('footer', 'present', 'missing');
    else box('footer', expected.footer, actual.footer);
    for (const part of ['fill', 'line']) {
      // Two levels for the rounding of the colour spaces.
      if (expected[part] && !expected[part].every((level, i) => Math.abs(level - actual[part]?.[i]) <= 2)) {
        differ(`footer ${part}`, expected[part].join(' '), actual[part]?.join(' '));
      }
    }
    for (const part of ['buttons', 'labels', 'groups', 'icons']) {
      value(`${part} count`, expected[part].length, actual[part].length);
      expected[part].forEach((want, i) => {
        const got = actual[part][i];
        if (!got) return;
        const label = `${part} ${want.name}`;
        if (want.box) box(label, want.box, got.box);
        else written(label, want, got);
      });
    }
  }
  // The canvas reports no corners: a test of the core library keeps them.
  if (actual.arrowCorners) value('arrow corners', expected.arrowCorners.join(' '), actual.arrowCorners.join(' '));
  for (const part of ['previous', 'next']) {
    value(`${part} count`, expected[part].length, actual[part].length);
    expected[part].forEach((want, i) => actual[part][i] && box(part, want, actual[part][i]));
  }
  function written(label, entry, found) {
    for (const field of ['x', 'width', 'middle', 'font', 'line']) {
      // A DOM text range is the font's box, which stands half a pixel off the
      // middle of the line that the canvas reports.
      const tolerance = field === 'middle' && where.pane === 'gpu' ? 1 : TOLERANCE;
      if (field in entry) value(`${label} ${field}`, entry[field], found[field], tolerance);
    }
  }
  for (const part of ['captions', 'pickers', 'weekdays', 'numbers', 'days']) {
    // Days go by month and text (a number may stand twice in one month), so a
    // missing day is not mistaken for a moved one. Other parts go by order.
    const keyed = list => new Map(list.map((entry, i) => [part !== 'days' ? i
      : `${entry.month}:${entry.name}:${list.slice(0, i).filter(o => o.month === entry.month && o.name === entry.name).length}`, entry]));
    const want = keyed(expected[part]), got = keyed(actual[part]);
    for (const [key, entry] of want) {
      const label = `${part} ${entry.name}`;
      const found = got.get(key);
      if (!found) {
        differ(label, 'present', 'missing');
        continue;
      }
      value(`${label} text`, entry.name, found.name);
      if (entry.box) box(label, entry.box, found.box);
      if (entry.arrow) {
        value(`${label} text start`, entry.start, found.start);
        if (found.arrow) box(`${label} arrow`, entry.arrow, found.arrow);
        else if (where.pane === 'dom') differ(`${label} arrow`, 'present', 'missing');
      }
      written(label, entry, found);
      for (const [i, line] of (entry.parts ?? []).entries()) {
        const got = found.parts[i];
        if (got) written(`${label} ${line.name}`, line, got);
        else differ(`${label} ${line.name}`, 'present', 'missing');
      }
    }
    for (const [key, entry] of got) {
      if (!want.has(key)) differ(`${part} ${entry.name}`, 'absent', 'present');
    }
  }
  if (expected.panel) {
    box('panel size', expected.panel.size, actual.panel.size);
    for (const field of ['border', 'radius', 'shadow']) value(`panel ${field}`, expected.panel[field], actual.panel[field]);
  }
}

async function pane(name) {
  return withPage('data:text/html,<html data-smoke="pass"></html>', async cdp => {
    await cdp.send('Page.enable');
    for (const source of [clock, ...(name === 'gpu' ? CANVAS_PAINT : [])]) {
      await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source });
    }
    const result = {};
    for (const width of widths) {
      result[width] = {
        calendar: await calendarPage(cdp, name, width),
        'date-picker': await datePickerPage(cdp, name, width),
      };
    }
    return result;
  }, { coldStart: true });
}

try {
  const [reference, dom, gpu] = await Promise.all(Object.keys(paths).map(pane));
  const differences = [];
  for (const width of widths) {
    for (const id of ['booked-dates', 'custom-days', 'week-numbers', 'presets', 'time']) {
      assert.ok(reference[width].calendar[id]?.card, `reference card ${id} at ${width}`);
    }
    const { presets, time, 'custom-days': days } = reference[width].calendar;
    assert.ok(presets.footer && presets.buttons.length === PRESETS.length, `reference presets at ${width}`);
    assert.ok(time.footer && time.labels.length === 2 && time.groups.length === 2 && time.icons.length === 2, `reference time at ${width}`);
    assert.ok(days.days.some(day => day.parts.length === 2), `reference custom-days at ${width}`);
    for (const [page, list] of Object.entries(examples)) {
      for (const id of page === 'calendar' ? [...list, ...turned.map(id => `${id} after Previous`)] : list) {
        const expected = reference[width][page][id];
        assert.ok(expected?.days.length > 27 && expected.weekdays.length >= 7 && expected.previous.length === 1, `reference ${page} ${id} at ${width}`);
        for (const [name, read] of [['dom', dom], ['gpu', gpu]]) {
          const where = { pane: name, width, example: `${page} ${id}` };
          const actual = read[width][page][id];
          if (actual) compare(differences, where, expected, actual);
          else differences.push({ ...where, part: 'calendar', expected: 'present', found: 'missing' });
        }
      }
    }
  }
  for (const d of differences) {
    console.log(`${d.pane} ${d.width} ${d.example} | ${d.part}: expected ${d.expected}, found ${d.found}`);
  }
  const count = name => differences.filter(d => d.pane === name).length;
  assert.equal(differences.length, 0, `${differences.length} differences (DOM ${count('dom')}, canvas ${count('gpu')})`);
  console.log('Verified Calendar layout in DOM and canvas');
} finally {
  closeServer();
}
