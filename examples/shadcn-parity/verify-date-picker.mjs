import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_PAINT, canvasPicture } from './canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const calendar = '[...document.querySelectorAll("[data-slot=calendar]")].find(e => e.getClientRects().length)';
const focus = "import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_focused_control())";
const row = id => `document.querySelector('[data-example="${id}"], .sample-id-${id}')`;

async function press(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      key, type, windowsVirtualKeyCode, code: key, text: key === 'Enter' && type === 'keyDown' ? '\r' : undefined,
    });
  }
}

async function until(cdp, expression) {
  for (let attempt = 0; attempt < 30; attempt++) {
    if (await evaluate(cdp, expression, { awaitPromise: true })) return;
    await delay(50);
  }
  assert.ok(await evaluate(cdp, expression, { awaitPromise: true }), expression);
}

async function open(cdp, id) {
  await evaluate(cdp, `(() => {
    const trigger = ${row(id)}.querySelector('button');
    trigger.focus();
    trigger.click();
  })()`);
  await until(cdp, `!!${calendar}`);
}

// The popup must be closed within the usual limit. The reference then removes it
// after an exit animation, which advances only with the page's frames: these can
// stop for over a second with software drawing, so they are counted, not timed.
async function closed(cdp) {
  await until(cdp, `(() => {
    const calendar = ${calendar};
    return !calendar || !!calendar.closest('[data-closed]');
  })()`);
  assert.ok(await evaluate(cdp, `(async () => {
    for (let frame = 0; frame < 30 && ${calendar}; frame++) await new Promise(requestAnimationFrame);
    return !${calendar};
  })()`, { awaitPromise: true }), 'the closed popup is removed within 30 frames');
}

async function verify(cdp, host) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 320, height: 820, deviceScaleFactor: 1, mobile: false,
  });
  assert.equal(await evaluate(cdp, 'document.documentElement.dataset.component'), 'date-picker');
  if (host === 'gpu') {
    await evaluate(cdp, 'document.querySelector("canvas").focus()');
    assert.equal(await evaluate(cdp, focus, { awaitPromise: true }), 'Button: Pick a date');
    await press(cdp, 'Enter', 13);
    await until(cdp, `${calendar}?.contains(document.activeElement)`);
    await press(cdp, 'ArrowRight', 39);
    await press(cdp, 'Enter', 13);
    await until(cdp, `!!${calendar}?.querySelector('button[data-day][aria-pressed=true]')`);
    await press(cdp, 'Escape', 27);
    await until(cdp, `!${calendar}`);
    await until(cdp, `${focus}.then(label => label?.startsWith('Button: ') && label !== 'Button: Pick a date')`);
    return;
  }

  for (const id of ['demo', 'basic', 'range', 'dob', 'input', 'time', 'natural-language', 'rtl']) {
    assert.ok(await evaluate(cdp, `!!${row(id)}`), id);
  }
  assert.equal(await evaluate(cdp, `${row('time')}.querySelector('input[type=time]').value`), '10:30:00');
  await open(cdp, 'range');
  assert.equal(await evaluate(cdp, `${calendar}.querySelectorAll('.calendar-month, .rdp-month').length`), 2);
  assert.ok(await evaluate(cdp, `(() => {
    const box = ${calendar}.getBoundingClientRect();
    return box.x >= 0 && box.right <= innerWidth;
  })()`), 'range popup fits the narrow viewport');
  await press(cdp, 'Escape', 27);
  await closed(cdp);

  await open(cdp, 'dob');
  const nativeDropdowns = `${calendar}.querySelectorAll('select').length`;
  assert.equal(await evaluate(cdp, nativeDropdowns), 2);
  await press(cdp, 'Escape', 27);
  await closed(cdp);

  await evaluate(cdp, `(() => {
    const input = document.getElementById('date-optional');
    input.focus();
    input.select();
  })()`);
  await cdp.send('Input.insertText', { text: 'Tomorrow' });
  await until(cdp, `(() => {
    const tomorrow = new Date();
    tomorrow.setDate(tomorrow.getDate() + 1);
    const formatted = tomorrow.toLocaleDateString('en-US', { year: 'numeric', month: 'long', day: '2-digit' });
    return ${row('natural-language')}.textContent.includes(formatted);
  })()`);
  await press(cdp, 'ArrowDown', 40);
  await until(cdp, `!!${calendar}`);
  await evaluate(cdp, `${calendar}.querySelector('[data-day] button:not([disabled]), button[data-day]:not([disabled])').click()`);
  await closed(cdp);
  assert.notEqual(await evaluate(cdp, 'document.getElementById("date-optional").value'), 'Tomorrow');
}

async function verifyEmbeddedPopup(cdp) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 1180, height: 550, deviceScaleFactor: 1, mobile: false,
  });
  const frame = 'document.getElementById("mikui-frame")';
  await until(cdp, `${frame}.contentDocument?.documentElement.dataset.smoke === 'pass'`);
  await evaluate(cdp, `(() => {
    const trigger = ${frame}.contentDocument.querySelector('.date-picker-range');
    trigger.scrollIntoView({ block: 'center' });
    trigger.click();
  })()`);
  await until(cdp, `(() => {
    const frame = ${frame};
    const popup = frame.contentDocument.querySelector('.date-picker-popup:not([hidden])');
    if (!popup) return false;
    const frameRect = frame.getBoundingClientRect();
    const visible = frame.closest('.comparison-scroll').getBoundingClientRect();
    const box = popup.getBoundingClientRect();
    return frameRect.y + box.y >= visible.top - 0.5 &&
      frameRect.y + box.bottom <= visible.bottom + 0.5 &&
      popup.scrollHeight > popup.clientHeight;
  })()`);
}

// The same day in every pane and in every year.
const clock = `(() => {
  const Real = Date;
  const offset = new Real(2026, 11, 21, 12).getTime() - Real.now();
  globalThis.Date = class extends Real {
    constructor(...args) { super(...(args.length ? args : [Real.now() + offset])); }
    static now() { return Real.now() + offset; }
  };
})()`;

// Runs in the page. The boxes whose painting is compared, in page coordinates:
// the triggers, the button of each input group, and the note below a group.
async function areas(pane) {
  const found = {};
  const weights = [];
  const rect = e => {
    const { x, y, width, height } = e.getBoundingClientRect();
    return { x, y, width, height };
  };
  let button, group, weight;
  if (pane === 'gpu') {
    const m = await import(new URL('./pkg-canvas/shadcn_parity.js', document.baseURI).href);
    const canvas = rect(document.querySelector('canvas'));
    const moved = b => ({ x: b.x + canvas.x, y: b.y + canvas.y, width: b.width, height: b.height });
    const controls = JSON.parse(m.debug_example_controls());
    const nodes = node => node ? [node, ...(node.children ?? []).flatMap(nodes)] : [];
    const examples = JSON.parse(m.debug_example_boxes());
    button = id => moved(controls.find(c => c.example === id && c.kind === 'button' && !c.id?.endsWith?.('language-selector')));
    const texts = JSON.parse(m.debug_texts());
    weight = id => {
      const box = button(id);
      return texts.find(t => {
        const x = t.x + canvas.x + 1, y = t.y + canvas.y + t.height / 2;
        return x >= box.x && x <= box.x + box.width && y >= box.y && y <= box.y + box.height;
      })?.weight;
    };
    group = id => {
      const [x, y, width, height] = nodes(examples.find(e => e.id === id).example)
        .find(n => /(^| )input-group( |$)/.test(n.class)).box;
      return moved({ x, y, width, height });
    };
  } else {
    const row = id => document.querySelector(`[data-example="${id}"], .sample-id-${id}`);
    const trigger = id => [...row(id).querySelectorAll('button')]
      .find(e => e.getClientRects().length && !e.matches('[id$=language-selector], [data-name=language-selector]'));
    button = id => rect(trigger(id));
    weight = id => Number(getComputedStyle(trigger(id)).fontWeight);
    group = id => rect(row(id).querySelector('[data-slot=input-group], .input-group'));
  }
  for (const id of ['demo', 'basic', 'range', 'dob', 'rtl']) {
    const box = button(id);
    weights.push([id, weight(id)]);
    // Inside the border and the round corners.
    found[`${id} trigger`] = { box, clip: { x: box.x + 4, y: box.y + 4, width: box.width - 8, height: box.height - 8 } };
  }
  for (const id of ['input', 'natural-language']) {
    const own = button(id), around = group(id);
    found[`${id} button`] = {
      box: around, size: [own.width, own.height],
      clip: { x: own.x + 1, y: own.y + 1, width: own.width - 2, height: own.height - 2 },
    };
  }
  const around = group('natural-language');
  found['natural-language note'] = {
    box: around,
    clip: { x: around.x - 8, y: around.y + around.height + 2, width: around.width + 16, height: 56 },
  };
  return { boxes: found, weights };
}

// Runs in the page. The painted lines of a picture: each run of rows with ink,
// with its first and last inked column.
async function ink(data) {
  const image = new Image();
  image.src = `data:image/png;base64,${data}`;
  await image.decode();
  const canvas = new OffscreenCanvas(image.width, image.height);
  const context = canvas.getContext('2d', { willReadFrequently: true });
  context.drawImage(image, 0, 0);
  const pixels = context.getImageData(0, 0, image.width, image.height).data;
  const lines = [];
  let line;
  for (let y = 0; y < image.height; y++) {
    let left = Infinity, right = -Infinity;
    for (let x = 0; x < image.width; x++) {
      const at = (y * image.width + x) * 4;
      if ([0, 1, 2].reduce((sum, i) => sum + Math.abs(pixels[at + i] - pixels[i]), 0) > 60) {
        left = Math.min(left, x);
        right = Math.max(right, x + 1);
      }
    }
    if (right < 0) line = null;
    else if (!line) lines.push(line = { left, top: y, right, bottom: y + 1 });
    else Object.assign(line, { left: Math.min(line.left, left), right: Math.max(line.right, right), bottom: y + 1 });
  }
  return lines;
}

// Runs in the page. The weights written in the note and over an open calendar.
function noteWeights() {
  const row = document.querySelector('[data-example="natural-language"], .sample-id-natural-language');
  const walker = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
  const found = [];
  for (let node; (node = walker.nextNode());) {
    const text = node.textContent.trim();
    if (/Your post|2026/.test(text) && !node.parentElement.closest('[data-slot=calendar], .date-picker-popup, [data-slot=popover-content]')) {
      found.push([text.includes('2026') ? 'date' : 'words', getComputedStyle(node.parentElement).fontWeight]);
    }
  }
  return found;
}

async function look(cdp, pane) {
  await cdp.send('Page.enable');
  const gpu = pane === 'gpu';
  for (const source of [clock, ...(gpu ? CANVAS_PAINT : [])]) {
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source });
  }
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1000, height: 1800, deviceScaleFactor: 1, mobile: false });
  const url = `http://127.0.0.1:${port}/${hosts[pane]}?component=date-picker&theme=light&width=1000${gpu ? '&canvasRenderMode=readable' : ''}`;
  await cdp.send('Page.navigate', { url });
  // A canvas may start slowly.
  for (let attempt = 0; ; attempt++) {
    const loaded = `location.href === ${JSON.stringify(url)} && document.documentElement?.dataset.smoke === 'pass'`;
    if (await evaluate(cdp, loaded).catch(() => false)) break;
    assert.ok(attempt < 1200, `${pane} page did not load`);
    await delay(25);
  }
  await evaluate(cdp, 'document.fonts.ready.then(() => true)', { awaitPromise: true });
  await delay(600);
  const { boxes, weights } = await evaluate(cdp, `(${areas})('${pane}')`, { awaitPromise: true });
  const record = { 'trigger weights': weights };
  const painted = async ({ box, clip, size }) => {
    const whole = { x: Math.round(clip.x), y: Math.round(clip.y), width: Math.round(clip.width), height: Math.round(clip.height) };
    const data = gpu ? await evaluate(cdp, `(${canvasPicture})(${JSON.stringify(whole)})`, { awaitPromise: true })
      : (await cdp.send('Page.captureScreenshot', { clip: { ...whole, scale: 1 }, captureBeyondViewport: true })).data;
    const lines = await evaluate(cdp, `(${ink})('${data}')`, { awaitPromise: true });
    return {
      size,
      lines: lines.map(l => [l.left + whole.x - box.x, l.top + whole.y - box.y, l.right - l.left, l.bottom - l.top]),
    };
  };
  for (const [name, area] of Object.entries(boxes)) record[name] = await painted(area);
  // The canvas note is painted, not written.
  if (pane !== 'gpu') record.weights = await evaluate(cdp, `(${noteWeights})()`);
  const click = async point => {
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
  };
  const middle = b => ({ x: b.x + b.width / 2, y: b.y + b.height / 2 });
  for (const id of ['input', 'natural-language']) {
    await click(middle(boxes[`${id} button`].clip));
    await until(cdp, `!!${calendar}`);
    record[`${id} weekdays`] = await evaluate(cdp, `[...new Set([...${calendar}
      .querySelectorAll('[data-slot=calendar-weekday], .rdp-weekday')].map(e => getComputedStyle(e).fontWeight))]`);
    if (id === 'input') {
      await press(cdp, 'Escape', 27);
    } else {
      // A chosen day writes the note anew.
      await click(await evaluate(cdp, `(() => {
        const day = [...${calendar}.querySelectorAll('button')]
          .find(e => e.textContent.trim() === '9' && e.closest('[data-day]'));
        day.scrollIntoView({ block: 'nearest' });
        const { x, y, width, height } = day.getBoundingClientRect();
        return { x: x + width / 2, y: y + height / 2 };
      })()`));
    }
    await until(cdp, `!${calendar}`);
  }
  // The days of a panel under a trigger that stands between two pixels, with
  // their fractions: a place off the pixel grid paints them a pixel lower.
  await click(middle(boxes['basic trigger'].clip));
  await until(cdp, `!!${calendar}`);
  await delay(400);
  const trigger = boxes['basic trigger'].box;
  const day = await evaluate(cdp, `(() => {
    const { x, y } = ${calendar}.querySelector('[data-day]').getBoundingClientRect();
    return { x: x + scrollX, y: y + scrollY };
  })()`);
  record['basic panel days'] = { offset: [day.x - trigger.x, day.y - trigger.y] };
  await press(cdp, 'Escape', 27);
  await until(cdp, `!${calendar}`);
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 });
  await delay(200);
  record['natural-language note after a choice'] = await painted(boxes['natural-language note']);
  if (pane !== 'gpu') record['weights after a choice'] = await evaluate(cdp, `(${noteWeights})()`);
  return record;
}

async function verifyLook() {
  const records = {};
  for (const pane of Object.keys(hosts)) {
    await withPage('data:text/html,<html data-smoke="pass"></html>', async cdp => {
      records[pane] = await look(cdp, pane);
    }, { coldStart: true });
  }
  const differences = [];
  const { reference } = records;
  for (const pane of ['dom', 'gpu']) {
    for (const [name, expected] of Object.entries(records.reference)) {
      const actual = records[pane][name];
      if (actual === undefined) continue;
      const near = expected.lines
        ? expected.lines.length === actual.lines.length
          && expected.lines.every((line, i) => line.every((v, j) => Math.abs(v - actual.lines[i][j]) <= 1.01))
          && JSON.stringify(expected.size) === JSON.stringify(actual.size)
        : expected.offset
          ? expected.offset.every((v, i) => Math.abs(v - actual.offset[i]) <= 0.1)
          : JSON.stringify(expected) === JSON.stringify(actual);
      const shown = r => JSON.stringify(r, (_, v) => typeof v === 'number' ? +v.toFixed(2) : v);
      if (!near) differences.push(`${pane} ${name}: expected ${shown(expected)}, found ${shown(actual)}`);
    }
  }
  assert.ok(reference['natural-language note'].lines.length > 1, 'the note of the reference wraps');
  assert.equal(differences.length, 0, `${differences.length} differences\n${differences.join('\n')}`);
}

try {
  await verifyLook();
  console.log('Verified Date Picker triggers, note and weekdays');
  for (const [host, path] of Object.entries(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=date-picker`, cdp => verify(cdp, host));
    console.log('Verified Date Picker', host);
  }
  await withPage(`http://127.0.0.1:${port}/index.html?component=date-picker`, verifyEmbeddedPopup);
  console.log('Verified Date Picker in the comparison viewer');
} finally {
  closeServer();
}
