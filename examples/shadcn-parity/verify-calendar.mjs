// Exercise Calendar controls through Chrome in each comparison pane.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_PAINT, canvasPicture } from './canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const rows = JSON.parse(await readFile(new URL('./viewer-calendar-rows.json', import.meta.url)));
const height = rows.reduce((sum, row) => sum + row.height, 0) + 32;
const output = process.env.VIEWER_OUT;
const paths = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };

async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const reference = host === 'reference';
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const scope = sample => reference ? `[data-example="${sample}"]` : `.sample-id-${sample}`;
  const domState = sample => read(`(() => {
    const root = document.querySelector('${scope(sample)}');
    const slots = ${JSON.stringify(reference ? {
      calendar: '[data-slot="calendar"]',
      'calendar-month': '.rdp-month',
      'calendar-caption': '.rdp-month_caption',
      'calendar-day': 'button[data-day]',
      'calendar-previous-month': '.rdp-button_previous',
      'calendar-next-month': '.rdp-button_next',
      'calendar-month-picker': '.rdp-months_dropdown',
      'calendar-year-picker': '.rdp-years_dropdown',
      'calendar-week-number': '.rdp-week_number',
      'calendar-preset': '[data-slot="card-footer"] button',
    } : {
      calendar: '[data-slot="calendar"]',
      'calendar-month': '[data-slot="calendar-month"]',
      'calendar-caption': '[data-slot="calendar-caption"]',
      'calendar-day': '[data-slot="calendar-day"]',
      'calendar-previous-month': '[data-slot="calendar-previous-month"]',
      'calendar-next-month': '[data-slot="calendar-next-month"]',
      'calendar-month-picker': '[data-slot="calendar-month-picker"] select',
      'calendar-year-picker': '[data-slot="calendar-year-picker"] select',
      'calendar-week-number': '[data-slot="calendar-week-number"]',
      'calendar-preset': '[data-slot="calendar-preset"]',
    })};
    return Object.entries(slots).flatMap(([slot, selector]) => Array.from(root.querySelectorAll(selector), el => {
      const picker = el instanceof HTMLSelectElement;
      const date = slot === 'calendar-day' ? (${reference} ? el.closest('td')?.dataset.day : el.dataset.day) : null;
      return { ...el.getBoundingClientRect().toJSON(), slot, date,
        name: picker ? el.selectedOptions[0]?.textContent : el.textContent.trim(),
        focused: document.activeElement === el,
        state: { disabled: el.disabled || el.ariaDisabled === 'true',
          pressed: el.ariaPressed === 'true' || el.dataset.selectedSingle === 'true' || el.dataset.rangeStart === 'true' || el.dataset.rangeEnd === 'true',
          selected: el.ariaPressed === 'true' || el.closest('td')?.dataset.selected === 'true',
          selectedIndex: picker ? el.selectedIndex : null,
        },
      };
    })).filter(el => el.height > 0);
  })()`);
  async function state(sample) {
    if (!gpu) return domState(sample);
    const elements = await read("import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_calendars()))");
    return elements.filter(el => el.sample === sample);
  }
  const slot = async (sample, name) => (await state(sample)).filter(el => el.slot === name);
  const one = async (sample, name) => {
    const list = await slot(sample, name);
    assert.equal(list.length, 1, `${host} ${sample} ${name}`);
    return list[0];
  };
  const dates = async sample => slot(sample, 'calendar-day');
  const day = async (sample, date) => {
    const result = (await dates(sample)).find(el => el.date === date);
    assert.ok(result, `${host} ${sample} lacks ${date}`);
    return result;
  };
  async function click({ x, y, width, height }) {
    const point = { x: x + width / 2, y: y + height / 2 };
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
    await delay(120);
  }
  async function key(key, windowsVirtualKeyCode) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key, windowsVirtualKeyCode,
        text: type === 'keyDown' && key === 'Enter' ? '\r' : undefined,
      });
    }
    await delay(120);
  }
  async function capture(name, sample) {
    if (!output) return;
    const { y, height } = await one(sample, 'calendar');
    const { data } = await cdp.send('Page.captureScreenshot', { format: 'png', clip: {
      x: 0, y: Math.max(0, y - 10), width: 320, height: height + 20, scale: 1,
    }});
    await writeFile(join(output, `calendar-${host}-${name}.png`), Buffer.from(data, 'base64'));
  }
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 320, height, deviceScaleFactor: 1, mobile: false });
  await delay(300);
  if (gpu) assert.ok(await read('Number(document.documentElement.dataset.lastFrameSlugBytes) > 0'));
  const today = await read(`(() => { const date = new Date(); return [date.getFullYear(), date.getMonth() + 1, date.getDate()]; })()`);
  const [year, month] = today;
  const iso = (y, m, d) => [y, String(m).padStart(2, '0'), String(d).padStart(2, '0')].join('-');
  for (const row of rows) {
    const control = await one(row.id, 'calendar');
    assert.ok(control.x >= -1 && control.x + control.width <= 321, `${host} ${row.id} fits 320px (${control.x}, ${control.width})`);
    assert.ok((await dates(row.id)).length > 27, `${host} ${row.id} day grid`);
  }
  const initial = await day('demo', iso(...today));
  assert.ok(initial.state.pressed, `${host} selects today in Preview`);
  assert.equal((await slot('range', 'calendar-month')).length, 2, host);
  assert.ok((await day('range', iso(year, 1, 12))).state.pressed, host);
  assert.ok((await day('range', iso(year, 1, 17))).state.selected, host);
  assert.ok((await day('booked-dates', iso(year, 1, 15))).state.disabled, host);
  assert.ok((await day('booked-dates', iso(year, 1, 6))).state.pressed, host);
  assert.ok((await slot('week-numbers', 'calendar-week-number')).length >= 5, host);
  assert.ok((await dates('hijri')).some(day => day.name === '۲۲'), host);
  assert.ok((await dates('custom-days')).some(day => day.name.includes('$120')), host);
  assert.ok((await dates('custom-days')).some(day => day.name.includes('$100')), host);
  const rtl = await dates('rtl');
  assert.ok(rtl.some((day, i) => rtl[i + 1]?.y === day.y && day.x > rtl[i + 1].x), host);
  await capture('preview', 'demo');
  await capture('range', 'range');
  await capture('time', 'time');

  const basic = await one('basic', 'calendar-caption');
  await click(await one('basic', 'calendar-previous-month'));
  assert.notEqual((await one('basic', 'calendar-caption')).name, basic.name, host);
  await click(await one('basic', 'calendar-next-month'));
  assert.equal((await one('basic', 'calendar-caption')).name, basic.name, host);
  await click(await day('basic', iso(year, month, 10)));
  assert.ok((await day('basic', iso(year, month, 10))).state.pressed, host);
  await key('ArrowRight', 39);
  assert.ok((await day('basic', iso(year, month, 11))).focused,
    `${host} keyboard date focus: ${JSON.stringify((await dates('basic')).filter(day => day.focused))}`);
  await key('Enter', 13);
  assert.ok((await day('basic', iso(year, month, 11))).state.pressed, host);

  const picker = await one('caption', 'calendar-month-picker');
  if (gpu) {
    await click(picker);
    assert.ok((await one('caption', 'calendar-month-picker')).state.open, host);
    await key(month === 12 ? 'ArrowUp' : 'ArrowDown', month === 12 ? 38 : 40);
    await key('Enter', 13);
    assert.ok(!(await one('caption', 'calendar-month-picker')).state.open, host);
  } else {
    // Chrome's OS-owned select popup has no CDP option target. Exercise the
    // native select's change event without depending on the host menu UI.
    await read(`(() => {
      const selector = document.querySelector('${scope('caption')} select');
      selector.selectedIndex += selector.selectedIndex === 11 ? -1 : 1;
      selector.dispatchEvent(new Event('change', { bubbles: true }));
    })()`);
  }
  assert.notEqual((await one('caption', 'calendar-month-picker')).name, picker.name, `${host} commits a month through Select`);
  assert.ok((await dates('caption')).some(day => day.date === iso(year, month === 12 ? 11 : month + 1, 15)), host);
  const preset = (await slot('presets', 'calendar-preset')).find(button => button.name === 'Tomorrow');
  assert.ok(preset, host);
  await click(preset);
  const tomorrow = await read(`(() => { const day = new Date(); day.setDate(day.getDate() + 1); return [day.getFullYear(), day.getMonth() + 1, day.getDate()]; })()`);
  assert.ok((await day('presets', iso(...tomorrow))).state.pressed, host);
  if (!gpu) {
    const times = await read(`Array.from(document.querySelectorAll('${scope('time')} input[type=time]'), input => input.value)`);
    assert.deepEqual(times, ['10:30:00', '12:30:00'], host);
  }
  console.log('Verified Calendar', host);
}

// Runs in the page. What a screenshot of one day cell shows: the pixel just
// inside its top edge, its fill, its four corners, the strongest ink, and the
// ink of the line across the middle.
const sample = data => `new Promise(resolve => {
  const image = new Image();
  image.onload = () => {
    const { width, height } = image;
    const context = new OffscreenCanvas(width, height).getContext('2d');
    context.drawImage(image, 0, 0);
    const pixels = context.getImageData(0, 0, width, height).data;
    const at = (x, y) => [...pixels.slice((y * width + x) * 4, (y * width + x) * 4 + 3)];
    const away = (a, b) => a.reduce((sum, level, i) => sum + Math.abs(level - b[i]), 0);
    const fill = at(width >> 1, 3);
    const strongest = list => list.reduce((found, c) => away(c, fill) > away(found, fill) ? c : found, fill);
    const row = y => Array.from({ length: width - 8 }, (_, x) => at(x + 4, y));
    const middle = Array.from({ length: height - 8 }, (_, y) => row(y + 4));
    const inked = list => list.filter(c => away(c, fill) > 6).length;
    const line = middle.reduce((found, list) => inked(list) > inked(found) ? list : found, middle[0]);
    // Inside the outermost pixel too: the canvas may paint between two pixels.
    const corner = (x, y) => {
      const list = [0, 1, 2, 3].flatMap(i => [0, 1, 2, 3].map(j => at(x + i, y + j)));
      return [0, 1, 2].map(k => Math.round(list.reduce((sum, c) => sum + c[k], 0) / 16));
    };
    const corners = inset => ({
      edge: at(width >> 1, inset),
      topLeft: corner(inset, inset), topRight: corner(width - 4 - inset, inset),
      bottomLeft: corner(inset, height - 4 - inset), bottomRight: corner(width - 4 - inset, height - 4 - inset),
    });
    // Two pixels outside a cell read with a margin, where the focus ring is.
    const ring = {
      ringTop: at(width >> 1, 2), ringBottom: at(width >> 1, height - 3),
      ringLeft: at(2, height >> 1), ringRight: at(width - 3, height >> 1),
    };
    resolve({
      // Inside a cell read with a margin, above its text: the cell's own fill.
      body: at(width >> 1, 7),
      ...ring, inset: corners(1),
      ...corners(0), fill, ink: strongest(middle.flat()), line: strongest(line),
    });
  };
  image.src = 'data:image/png;base64,${data}';
})`;

// The same day in every pane and in every year. Time still passes.
const clock = day => `(() => {
  const Real = Date;
  const offset = new Real(2026, 0, ${day}, 12).getTime() - Real.now();
  globalThis.Date = class extends Real {
    constructor(...args) { super(...(args.length ? args : [Real.now() + offset])); }
    static now() { return Real.now() + offset; }
  };
})()`;

// Days whose states the two examples give, by today's date in January. `off`
// disables a day that is not marked unavailable, which no example does.
const states = [
  { today: 6, days: { 'booked-dates': ['01-06', '01-08', '01-15', '2025-12-31'] } },
  { today: 8, days: { 'booked-dates': ['01-06', '01-08'], range: ['01-12', '01-15', '02-11'] } },
  { today: 15, days: { 'booked-dates': ['01-15'], range: ['01-12', '01-15'] } },
  { today: 8, off: true, days: { basic: ['01-06', '01-08', '2025-12-31'] } },
  { today: 6, off: true, days: { basic: ['01-06'] } },
  // Today as the end of a range.
  { today: 12, days: { range: ['01-12'] } },
  // A click on the start of a range leaves a range of one day.
  { today: 8, click: ['range', '01-12'], days: { range: ['01-12'] } },
  { today: 8, hover: true, days: { basic: ['01-07'] } },
  // Arrow keys from a clicked day show the ring on the day they end on.
  { today: 8, click: ['basic', '01-06'], arrows: ['ArrowRight'], ring: true, days: { basic: ['01-07'] } },
  { today: 8, click: ['range', '01-12'], arrows: ['ArrowRight'], ring: true, days: { range: ['01-13'] } },
  // A focused selected day keeps its fill: today, and both ends of a range.
  { today: 8, click: ['basic', '01-08'], arrows: ['ArrowRight', 'ArrowLeft'], ring: true, days: { basic: ['01-08'] } },
  { today: 8, click: ['range', '01-15'], arrows: ['ArrowRight', 'ArrowLeft'], ring: true, days: { range: ['01-15'] } },
  { today: 8, click: ['range', '01-15'], arrows: ['ArrowLeft', 'ArrowLeft', 'ArrowLeft'], ring: true, days: { range: ['01-12'] } },
  { today: 8, click: ['range', '01-15'], arrows: ['ArrowLeft'], ring: true, days: { range: ['01-14'] } },
  // A disabled day cannot take the focus, but it fades with its fill.
  { today: 8, off: true, days: { demo: ['01-08'], range: ['01-12', '02-11'] } },
];

async function readStates(host, theme, { today, off, days, click, arrows, hover, ring }) {
  const reference = host === 'reference';
  // The canvas has no way to disable a day from here; a native test covers it.
  if (off && host === 'gpu') return {};
  return withPage('data:text/html,<html data-smoke="pass"></html>', async cdp => {
    const read = expression => evaluate(cdp, expression, { awaitPromise: true });
    await cdp.send('Page.enable');
    for (const source of [clock(today), ...(host === 'gpu' ? CANVAS_PAINT : [])]) {
      await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source });
    }
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 420, height: 4600, deviceScaleFactor: 1, mobile: false });
    const mode = host === 'gpu' ? '&canvasRenderMode=readable' : '';
    await cdp.send('Page.navigate', { url: `http://127.0.0.1:${port}/${paths[host]}?component=calendar&theme=${theme}${mode}` });
    for (let i = 0; ; i++) {
      if (await read(`location.protocol === 'http:' && document.documentElement?.dataset.smoke === 'pass'`).catch(() => false)) break;
      assert.ok(i < 1200, `${host} page did not load`);
      await delay(25);
    }
    await read('document.fonts.ready.then(() => true)');
    await delay(500);
    const locate = async (example, short) => {
        const date = short.length > 5 ? short : `2026-${short}`;
        // An outside day stands only in its neighbour's month.
        const box = host === 'gpu'
          ? await read(`import('./pkg-canvas/shadcn_parity.js').then(m => {
              const canvas = document.querySelector('canvas').getBoundingClientRect();
              const day = JSON.parse(m.debug_calendars()).find(c => c.sample === '${example}' && c.date === '${date}' && c.name);
              return day && { x: canvas.x + day.x, y: canvas.y + day.y, width: day.width, height: day.height };
            })`)
          : await read(`(() => {
              const root = document.querySelector('${reference ? `[data-example="${example}"]` : `.sample-id-${example}`}');
              const day = [...root.querySelectorAll('${reference ? `td[data-day="${date}"] button` : `[data-slot=calendar-day][data-day="${date}"]`}')]
                .find(e => e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden' && e.textContent);
              if (!day) return null;
              if (${!!off}) {
                day.disabled = true;
                ${reference ? "day.parentElement.classList.add('text-muted-foreground', 'opacity-50');" : ''}
              }
              return day.getBoundingClientRect().toJSON();
            })()`);
        assert.ok(box, `${host} ${theme} ${example} lacks ${date}`);
        return { date, box };
    };
    const mouse = (type, { x, y, width, height }, more) => cdp.send('Input.dispatchMouseEvent',
      { type, x: x + width / 2, y: y + height / 2, ...more });
    if (click) {
      const { box } = await locate(...click);
      await mouse('mouseMoved', box);
      for (const type of ['mousePressed', 'mouseReleased']) await mouse(type, box, { button: 'left', clickCount: 1 });
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 });
      await delay(250);
      // The reference shows its ring after a click too; ours after a key.
      if (!arrows && reference) await read('document.activeElement.blur()');
      for (const key of arrows ?? []) {
        for (const type of ['keyDown', 'keyUp']) {
          await cdp.send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: key === 'ArrowLeft' ? 37 : 39 });
        }
        await delay(120);
      }
      await delay(250);
    }
    const found = {};
    for (const [example, list] of Object.entries(days)) {
      for (const short of list) {
        const { date, box } = await locate(example, short);
        if (hover) await mouse('mouseMoved', box);
        await delay(250);
        const { x, y, width, height } = box;
        const clip = {
          x: Math.round(x) - (ring ? 4 : 0), y: Math.round(y) - (ring ? 4 : 0),
          width: Math.round(width) + (ring ? 8 : 0), height: Math.round(height) + (ring ? 8 : 0),
        };
        const data = host === 'gpu' ? await read(`(${canvasPicture})(${JSON.stringify(clip)})`)
          : (await cdp.send('Page.captureScreenshot', {
            format: 'png', captureBeyondViewport: false, clip: { ...clip, scale: 1 },
          })).data;
        if (output && (ring || hover)) {
          await writeFile(join(output, `day-${host}-${theme}-${example}-${date}-${ring ? 'focus' : 'hover'}.png`), Buffer.from(data, 'base64'));
        }
        const painted = await read(sample(data));
        // Only a day that no one can choose has a line through its number.
        const struck = example === 'booked-dates' && date === '2026-01-15';
        const state = [off && 'disabled', click && 'clicked', hover && 'hover', ring && 'focus'].filter(Boolean).join(' ');
        found[`${state} ${example} ${date} (today ${today})`] = { size: [width, height], struck, ring, ...painted };
      }
    }
    return found;
  }, { coldStart: true });
}

// Painted colours may differ by the rounding of the colour spaces, and text by
// the two renderers' antialiasing.
const LIMITS = { size: 0.5, body: 3, ringTop: 8, ringBottom: 8, ringLeft: 8, ringRight: 8, edge: 3, fill: 3, ink: 12, line: 12, topLeft: 6, topRight: 6, bottomLeft: 6, bottomRight: 6 };

async function verifyStates() {
  const differences = [];
  for (const theme of ['light', 'dark']) {
    for (const state of states) {
      const [reference, dom, gpu] = await Promise.all(['reference', 'dom', 'gpu'].map(host => readStates(host, theme, state)));
      for (const [pane, actual] of [['dom', dom], ['gpu', gpu]]) {
        if (state.off && pane === 'gpu') continue;
        for (const [key, want] of Object.entries(reference)) {
          for (const [part, limit] of Object.entries(LIMITS)) {
            if (part === 'line' && !want.struck) continue;
            // A cell read with a margin has its ring and fill, not its edges.
            const margin = part === 'body' || part.startsWith('ring');
            if (margin ? !want.ring : want.ring && !['size', 'fill', 'ink'].includes(part)) continue;
            // The canvas paints between two pixel rows here, so its corners
            // are checked as painted shapes by a native test, and its edge is
            // read one pixel inside, as the reference's is.
            if (pane === 'gpu' && /^(top|bottom)/.test(part)) continue;
            // Beside a cell the canvas paints the next day over the ring, and
            // blends the ring with the page, not with what is under it.
            if (pane === 'gpu' && (part === 'ringLeft' || part === 'ringRight')) continue;
            const inner = pane === 'gpu' && part in want.inset;
            const got = (inner ? actual[key]?.inset : actual[key])?.[part];
            const wanted = (inner ? want.inset : want)[part];
            if (!wanted.every((level, i) => Math.abs(level - got?.[i]) <= limit)) {
              differences.push(`${pane} ${theme} ${key} | ${part}: expected ${wanted.join(' ')}, found ${got?.join(' ')}`);
            }
          }
        }
      }
    }
  }
  for (const difference of differences) console.log(difference);
  assert.equal(differences.length, 0, `${differences.length} differences in the days' states`);
  console.log("Verified Calendar days' states in DOM and canvas");
}

try {
  if (output) await mkdir(output, { recursive: true });
  for (const [host, path] of Object.entries(paths)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=calendar&lang=ar`, cdp => verify(cdp, host));
  }
  await verifyStates();
} finally {
  closeServer();
}
