// Exercise Calendar controls through Chrome in each comparison pane.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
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

try {
  if (output) await mkdir(output, { recursive: true });
  for (const [host, path] of Object.entries(paths)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=calendar&lang=ar`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
