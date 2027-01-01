// The canvas survives the loss of the graphics device (#1409): no panic at any
// moment, the same picture and state afterwards, a limited number of attempts
// and a plain message when there is no device to be had.
//
// One page loses its device for real, by crashing the graphics process. The
// others have it injected: the script records every adapter request, device and
// `destroy()`, and after `lose` a mapped buffer throws as Chrome's does, before
// `device.lost` resolves. Pixels come from the attachment the canvas draws into.
//
// The browser may also drop the graphics connection by itself, as the software
// adapter of CI does after some injected losses. The canvas must recover from
// that loss too, so the script waits for the device after it.
//
// Run `./build.sh` first.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_BACKDROP, trackMessagePaint } from './canvas-paint.mjs';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';
import { raceTimeout } from './start-browser.mjs';

const LIMIT = Number(process.env.WEBGPU_SMOKE_REAL_WAIT_MS ?? 30000);
// The waits before the five attempts, and how long one may take.
const WAITS = [0, 500, 1000, 2000, 4000];
const ANSWER_MS = 10000;
// Room above a wait for a slow machine.
const LATE_MS = 3000;
const EVENT = 'mikui-graphics-lost';
const MESSAGE = 'The graphics device was lost and could not be started again. Reload the page to continue.';
const PROXY = '[data-mikui-canvas-text-input]';
// Chrome's words for work that was cut off with the connection to the graphics process.
const DROPPED = 'A valid external Instance reference no longer exists.';
const VIEW = { width: 1280, height: 800 };

/**
 * Runs in every document before its own scripts. `modes` answers the adapter
 * requests in turn, then `mode`: ok, null, refuse, hang, gate or lost.
 */
function injectLoss(config) {
  if (typeof GPUDevice === 'undefined') return;
  const clock = performance.now.bind(performance);
  const state = {
    requests: [], devices: [], events: [], held: [], modes: [...(config.modes ?? [])], mode: 'ok',
    offset: 0, frozen: null, calls: 0, buffers: 0, trip: config.trip ?? null, tripped: 0,
    loseAtDevice: config.loseAtDevice ?? 0, dropAtDevice: config.dropAtDevice ?? 0, preventDefault: false,
  };
  performance.now = () => (state.frozen ?? clock()) + state.offset;
  const destroy = GPUDevice.prototype.destroy;
  const records = new Map();
  const lose = record => {
    if (record.lostAt !== null) return;
    record.lostAt = clock();
    // Not the recorded `destroy`: that one stands for the canvas's own.
    destroy.call(record.device);
  };
  state.lose = (index = state.devices.length - 1) => lose(state.devices[index]);
  state.release = () => state.held.splice(0).forEach(open => open());
  const count = (device, buffer) => {
    // A new buffer is counted as a call first and as a buffer after it: once in each.
    if (buffer) state.buffers++;
    else state.calls++;
    const trip = state.trip;
    if (trip && (buffer ? state.buffers : state.calls) === trip.at && buffer === (trip.of === 'buffers')) {
      const record = records.get(device);
      if (record) { state.trip = null; state.tripped++; lose(record); }
    }
  };
  const wrap = (prototype, name, before) => {
    const original = prototype[name];
    prototype[name] = function (...args) {
      before.call(this, ...args);
      return original.apply(this, args);
    };
  };
  wrap(GPUDevice.prototype, 'createBuffer', function (descriptor) {
    count(this, false);
    count(this, true);
    if (descriptor.mappedAtCreation && records.get(this)?.lostAt != null) {
      throw new RangeError('createBuffer failed, size is too large for the implementation when mappedAtCreation is true');
    }
  });
  for (const name of ['createTexture', 'createBindGroup', 'createCommandEncoder']) {
    wrap(GPUDevice.prototype, name, function () { count(this, false); });
  }
  const queues = new Map();
  for (const name of ['writeBuffer', 'writeTexture', 'submit']) {
    wrap(GPUQueue.prototype, name, function () {
      const record = queues.get(this);
      if (!record) return;
      count(record.device, false);
      if (name === 'submit' && record.lostAt === null) record.submits++;
    });
  }
  wrap(GPUDevice.prototype, 'destroy', function () {
    const record = records.get(this);
    if (record) record.destroyed = true;
  });
  // `dropAtDevice`: the browser drops the connection under a wait for this device.
  const workDone = GPUQueue.prototype.onSubmittedWorkDone;
  GPUQueue.prototype.onSubmittedWorkDone = async function () {
    const record = queues.get(this);
    if (record && state.devices[state.dropAtDevice - 1] === record) {
      state.dropAtDevice = 0;
      record.lostAt = clock();
      record.byBrowser = true;
      destroy.call(record.device);
      throw new DOMException(config.dropped, 'OperationError');
    }
    return workDone.call(this);
  };

  const requestAdapter = GPU.prototype.requestAdapter;
  GPU.prototype.requestAdapter = async function (...args) {
    const mode = state.modes.shift() ?? state.mode;
    const request = { at: clock(), mode, failedAt: null, refused: false };
    state.requests.push(request);
    if (mode === 'null') {
      request.failedAt = clock();
      return null;
    }
    if (mode === 'hang' || mode === 'gate') await new Promise(open => state.held.push(open));
    // The browser's own refusals are failures too.
    const failed = error => { request.failedAt = clock(); request.refused = true; throw error; };
    const adapter = await requestAdapter.apply(this, args).catch(failed);
    if (!adapter) {
      request.failedAt = clock();
      request.refused = true;
      return adapter;
    }
    const requestDevice = adapter.requestDevice.bind(adapter);
    adapter.requestDevice = async descriptor => {
      if (mode === 'refuse') {
        return failed(new DOMException('The device was refused', 'OperationError'));
      }
      const device = await requestDevice(descriptor).catch(failed);
      const record = { device, lostAt: null, toldAt: null, destroyed: false, byBrowser: false, submits: 0 };
      // Asked before the canvas asks, so this is no later than when it hears.
      device.lost.then(() => {
        record.toldAt = clock();
        // Neither injected nor destroyed by the canvas.
        if (record.lostAt === null && !record.destroyed) {
          record.lostAt = record.toldAt;
          record.byBrowser = true;
        }
      });
      state.devices.push(record);
      records.set(device, record);
      queues.set(device.queue, record);
      if (mode === 'lost' || state.devices.length === state.loseAtDevice) {
        lose(record);
        // The canvas learns of it when `lost` resolves.
        device.lost.then(() => { request.failedAt = record.toldAt; });
      }
      return device;
    };
    return adapter;
  };

  document.addEventListener(EVENT_NAME, event => {
    state.events.push({
      at: clock(), detail: event.detail, cancelable: event.cancelable, bubbles: event.bubbles,
      onCanvas: event.target instanceof HTMLCanvasElement,
    });
    if (state.preventDefault) event.preventDefault();
  });

  state.report = () => ({
    now: clock(), calls: state.calls, buffers: state.buffers, tripped: state.tripped,
    requests: state.requests, events: state.events,
    devices: state.devices.map(({ lostAt, toldAt, destroyed, byBrowser, submits }) => ({ lostAt, toldAt, destroyed, byBrowser, submits })),
    messages: [...document.querySelectorAll('[data-mikui-canvas-message]')].map(element => element.textContent),
  });
  window.gpuTest = state;
}

/** The hash of the whole drawn canvas, and how many colours it has. */
async function shoot() {
  await window.messagePaintDone();
  const { x, y, width, height } = document.querySelector('canvas').getBoundingClientRect();
  const image = await window.readMessagePaint(x, y, width, height);
  const digest = await crypto.subtle.digest('SHA-256', image.data);
  const colours = new Set(new Uint32Array(image.data.buffer));
  return {
    hash: Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, '0')).join(''),
    size: `${image.width}x${image.height}`, colours: colours.size,
  };
}

const failures = [];

/** One browser page that the cases share, each on a fresh navigation. */
function driver(cdp) {
  let errors = [], injected;
  cdp.on('Runtime.exceptionThrown', ({ exceptionDetails }) => {
    errors.push(exceptionDetails.exception?.description ?? exceptionDetails.text);
  });
  cdp.on('Runtime.consoleAPICalled', ({ type, args }) => {
    if (type === 'error' || type === 'assert') errors.push(args.map(arg => arg.description ?? arg.value).join(' '));
  });
  const thrown = () => errors.map(error => String(error).split('\n').slice(0, 4).join(' | ')).slice(0, 3).join('\n  ');
  const quiet = () => assert.ok(!errors.length, `the page threw:\n  ${thrown()}`);
  // A page whose module panicked may never answer.
  const run = expression => raceTimeout(evaluate(cdp, expression, { awaitPromise: true }), LIMIT,
    `no answer from the page for ${expression.slice(0, 80)}${errors.length ? `\n  ${thrown()}` : ''}`);
  const api = body => run(`(async () => { const api = ${CANVAS_API}; ${body} })()`);

  /** Waits for `read` to give something true, and ends at once if the page threw. */
  async function until(read, label, timeout = LIMIT) {
    const deadline = Date.now() + timeout;
    for (;;) {
      quiet();
      const value = await read();
      quiet();
      if (value) return value;
      if (Date.now() > deadline) {
        const seen = await run('window.gpuTest && JSON.stringify(gpuTest.report())').catch(() => null);
        assert.fail(`timed out: ${label}${seen ? `\n  ${seen.slice(0, 900)}` : ''}`);
      }
      await delay(20);
    }
  }

  /** What `read` gives, or null if the browser dropped the connection under it. */
  async function unlessDropped(read) {
    try {
      return await read();
    } catch (error) {
      if (!error.message.includes(DROPPED)) throw error;
      self.dropped = true;
      return null;
    }
  }

  const self = {
    cdp, run, api, until, quiet, dropped: false,
    report: () => run('gpuTest.report()'),
    async start() {
      await cdp.send('Runtime.enable');
      await cdp.send('Page.enable');
      await self.viewport(VIEW.width, VIEW.height);
    },
    viewport: (width, height) => cdp.send('Emulation.setDeviceMetricsOverride',
      { width, height, deviceScaleFactor: 1, mobile: false }),
    /** A fresh page of the canvas pane, drawn unless `smoke` says otherwise. */
    async open(query = '', config = {}, smoke = 'pass') {
      if (injected) await cdp.send('Page.removeScriptToEvaluateOnNewDocument', { identifier: injected });
      const source = `(${injectLoss.toString().replace('EVENT_NAME', `'${EVENT}'`)})(${JSON.stringify({ dropped: DROPPED, ...config })});` +
        `if (typeof GPUDevice !== 'undefined') { (${trackMessagePaint})(); ${CANVAS_BACKDROP}; }`;
      ({ identifier: injected } = await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source }));
      await cdp.send('Page.navigate', { url: 'about:blank' });
      errors = [];
      await self.viewport(VIEW.width, VIEW.height);
      await cdp.send('Page.navigate', {
        url: `http://127.0.0.1:${port}/webgpu.html?canvasRenderMode=readable${query}`,
      });
      const found = await until(() => run('document.documentElement?.dataset.smoke'), 'the page loads');
      assert.equal(found, smoke, await run("document.querySelector('#result')?.textContent"));
      if (smoke !== 'pass') return;
      // The first frame makes the canvas taller; its pixels follow at the next resize.
      await until(() => run(`(c => Math.abs(c.height - c.getBoundingClientRect().height) < 1)(document.querySelector('canvas'))`),
        'the canvas has the size of its box');
    },
    /** Lets the next loss start a fresh count: the device is over 30 s old. */
    age: () => run('void (gpuTest.offset += 31000)'),
    async lose() {
      await self.age();
      await run('void gpuTest.lose()');
    },
    /** Waits for a device after the first `before` to have drawn, past any that the browser drops. */
    async recovered(before, label = 'a new device draws') {
      await until(async () => {
        const { devices, requests } = await self.report();
        const last = devices.at(-1);
        if (devices.length <= before || last.lostAt !== null || last.submits === 0 || requests.length < 2) return false;
        return unlessDropped(async () => {
          await run('window.messagePaintDone()');
          return true;
        });
      }, label);
    },
    devices: async () => (await self.report()).devices.length,
    /** The picture, once two reads agree. */
    async picture(label) {
      let previous;
      const found = await until(async () => {
        // A device that the browser dropped has no picture; the next one has.
        if ((await self.report()).devices.at(-1).lostAt !== null) return null;
        const shot = await unlessDropped(() => run(`(${shoot})()`));
        if (!shot) return null;
        if (shot.hash === previous) return shot;
        previous = shot.hash;
        return null;
      }, `the picture settles: ${label}`);
      assert.ok(found.colours > 8, `${label}: the picture is nearly blank (${found.colours} colours)`);
      return found;
    },
    async same(before, label) {
      const after = await self.picture(label);
      assert.deepEqual([after.size, after.hash], [before.size, before.hash], `${label}: the picture differs`);
    },
    async theme(value) {
      const before = await run('gpuTest.devices.reduce((sum, device) => sum + device.submits, 0)');
      await run(`void window.postMessage({type: 'theme', value: '${value}'}, '*')`);
      return before;
    },
    async drawn(before) {
      await until(async () => await run('gpuTest.devices.reduce((sum, device) => sum + device.submits, 0)') > before,
        'a frame is drawn');
    },
    async click({ x, y }) {
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
      for (const type of ['mousePressed', 'mouseReleased']) {
        await cdp.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
      }
    },
    async key(name, code, modifiers = 0) {
      for (const type of ['keyDown', 'keyUp']) {
        await cdp.send('Input.dispatchKeyEvent', { type, key: name, code: name, windowsVirtualKeyCode: code, modifiers });
      }
    },
  };
  return self;
}

/** Runs one named case. A failure leaves the other cases to run. */
async function check(page, name, run) {
  const started = Date.now();
  page.dropped = false;
  try {
    await run();
    page.quiet();
    if (page.dropped) console.log('  the graphics connection was dropped under this case, and the canvas recovered');
    console.log(`PASS ${name} (${((Date.now() - started) / 1000).toFixed(1)} s)`);
  } catch (error) {
    failures.push(`${name}: ${error.message}`);
    console.log(`FAIL ${name}: ${error.message}`);
  }
}

// ---- losses that are recovered from -----------------------------------------

async function loading(page) {
  await page.open();
  // Counted before the picture: reading it makes a buffer too.
  const { buffers } = await page.report();
  const clean = await page.picture('a clean load');
  assert.ok(buffers > 2, `${buffers} buffers in the first load`);
  const moments = [
    ['right after the device was given', { loseAtDevice: 1 }],
    ['and the next device dropped by the browser', { loseAtDevice: 1, dropAtDevice: 2 }],
    ...[1, Math.ceil(buffers / 2), buffers].map(at => [`at buffer ${at} of ${buffers}`, { trip: { of: 'buffers', at } }]),
  ];
  for (const [moment, config] of moments) {
    await check(page, `lost while loading, ${moment}`, async () => {
      await page.open('', config);
      // The last buffer can be made after the page says it has loaded.
      await page.recovered(1);
      const report = await page.report();
      if (config.trip) assert.equal(report.tripped, 1, 'the loss happened');
      if (config.dropAtDevice) assert.ok(report.devices[1].byBrowser && report.devices.length > 2, 'the drop happened');
      assert.ok(report.devices[0].destroyed, 'the lost device is destroyed');
      await page.same(clean, moment);
    });
  }
  await check(page, 'device refused while loading', async () => {
    await page.open('', { modes: ['refuse'] });
    await page.same(clean, 'after a refused device');
    assert.equal((await page.report()).requests.length, 2);
  });
  await check(page, 'no adapter at the first load fails at once', async () => {
    await page.open('', { modes: ['null'] }, 'unsupported');
    // The absence of a further attempt.
    await delay(1500);
    assert.equal((await page.report()).requests.length, 1);
  });
}

async function midFrame(page) {
  await check(page, 'lost in the middle of a frame', async () => {
    await page.open();
    const pictures = { light: await page.picture('light') };
    let before = await page.report();
    await page.drawn(await page.theme('dark'));
    pictures.dark = await page.picture('dark');
    before = await page.report();
    await page.drawn(await page.theme('light'));
    await page.run('window.messagePaintDone()');
    const after = await page.report();
    const frame = { calls: after.calls - before.calls, buffers: after.buffers - before.buffers };
    assert.ok(frame.calls > 3 && frame.buffers > 1, JSON.stringify(frame));
    let theme = 'light';
    for (const of of ['buffers', 'calls']) {
      for (const n of [1, Math.ceil(frame[of] / 2), frame[of]]) {
        const label = `at ${of} ${n} of ${frame[of]}`;
        const devices = await page.devices();
        const { tripped } = await page.report();
        theme = theme === 'light' ? 'dark' : 'light';
        await page.age();
        await page.run(`void (gpuTest.trip = {of: '${of}', at: gpuTest.${of} + ${n}})`);
        await page.theme(theme);
        await page.until(async () => (await page.report()).tripped > tripped, `the loss happens ${label}`);
        await page.recovered(devices, `recovery after a loss ${label}`);
        await page.same(pictures[theme], label);
      }
    }
  });

  await check(page, 'lost during a resize', async () => {
    await page.open();
    await page.viewport(1000, 700);
    await page.until(async () => await page.run("document.querySelector('canvas').width") === 1000, 'the narrow canvas');
    const narrow = await page.picture('narrow');
    await page.open();
    const devices = await page.devices();
    await page.age();
    await page.run("void (gpuTest.trip = {of: 'buffers', at: gpuTest.buffers + 1})");
    await page.viewport(1000, 700);
    await page.recovered(devices, 'recovery after a loss in a resize');
    assert.equal((await page.report()).tripped, 1, 'the loss happened');
    await page.same(narrow, 'after a loss in a resize');
  });

  await check(page, 'resized while the device is lost', async () => {
    await page.open();
    await page.viewport(1000, 700);
    await page.until(async () => await page.run("document.querySelector('canvas').width") === 1000, 'the narrow canvas');
    const narrow = await page.picture('narrow');
    await page.open();
    const devices = await page.devices();
    await page.run("void (gpuTest.modes = ['gate'])");
    await page.lose();
    await page.until(async () => await page.run('gpuTest.held.length') === 1, 'a new adapter is asked for');
    await page.viewport(1000, 700);
    await page.until(async () => await page.run("document.querySelector('canvas').width") === 1000, 'the narrow canvas');
    await page.run('gpuTest.release()');
    await page.recovered(devices);
    await page.same(narrow, 'resized while lost');
  });
}

/** Loses the device with an overlay on screen and expects the same picture. */
async function lostWithOverlay(page, label) {
  // The caret's phase and the focus ring's fade follow the clock: let the fade
  // end, then hold the clock and move the caret, which shows it.
  await delay(600);
  await page.age();
  await page.run('void (gpuTest.frozen = gpuTest.report().now)');
  await page.key('ArrowLeft', 37);
  const before = await page.picture(`${label} before`);
  const devices = await page.devices();
  // Without `age`: it would move the held clock, and so the caret's phase.
  await page.run('void gpuTest.lose()');
  await page.recovered(devices);
  await page.same(before, label);
  await page.run('void (gpuTest.frozen = null)');
}

async function overlays(page) {
  const dialog = () => page.api('return JSON.parse(api.debug_dialogs())[0];');
  const openDialog = async () => {
    await page.open('&component=dialog');
    const point = await page.api(`const r = JSON.parse(api.debug_dialogs())[0].trigger;
      const c = document.querySelector('canvas').getBoundingClientRect();
      return {x: c.x + r.x + r.width / 2, y: c.y + r.y + r.height / 2};`);
    await page.click(point);
    await page.until(async () => (await dialog()).fields[0]?.focused, 'the dialog opens with its field focused');
  };
  await check(page, 'lost with a dialog and its scrim open', async () => {
    await openDialog();
    await lostWithOverlay(page, 'dialog');
    assert.equal((await dialog()).open, true, 'the dialog is still open');
    await page.key('Escape', 27);
    await page.until(async () => !(await dialog()).open, 'Escape closes the dialog');
  });
  await check(page, 'lost in a frame with a dialog open', async () => {
    await openDialog();
    const devices = await page.devices();
    await page.age();
    await page.run("void (gpuTest.trip = {of: 'buffers', at: gpuTest.buffers + 1})");
    await page.theme('dark');
    await page.recovered(devices);
    assert.equal((await page.report()).tripped, 1, 'the loss happened');
    assert.equal((await dialog()).open, true, 'the dialog is still open');
    await page.key('Escape', 27);
    await page.until(async () => !(await dialog()).open, 'Escape closes the dialog');
  });
  await check(page, 'lost with a select list open', async () => {
    await page.open('&component=select');
    const select = () => page.api(`return JSON.parse(api.debug_example_controls()).find(part => part.kind === 'select' && part.example === 'demo');`);
    const found = await select();
    const canvas = await page.run("(({x, y}) => ({x, y}))(document.querySelector('canvas').getBoundingClientRect())");
    await page.click({ x: canvas.x + found.x + found.width / 2, y: canvas.y + found.y + found.height / 2 });
    await page.until(async () => (await select()).open, 'the list opens');
    await lostWithOverlay(page, 'select list');
    assert.equal((await select()).open, true, 'the list is still open');
    await page.key('Escape', 27);
    await page.until(async () => !(await select()).open, 'Escape closes the list');
  });
}

async function samePicture(page) {
  // A shadowed card with a cover image, and a scroll area with photographs.
  for (const component of ['card', 'scroll-area', 'avatar']) {
    await check(page, `same picture: ${component}`, async () => {
      await page.open(`&component=${component}`);
      const before = await page.picture(component);
      const devices = await page.devices();
      await page.lose();
      await page.recovered(devices);
      await page.same(before, component);
    });
  }
}

async function state(page) {
  const focused = () => page.run(`(el => el?.matches('${PROXY}')
    ? {value: el.value, start: el.selectionStart, end: el.selectionEnd} : null)(document.activeElement)`);
  const offset = () => page.api('return api.debug_scroll_offset_sum();');
  const control = () => page.api('return api.debug_focused_control();');
  /** Focuses the Email field and scrolls the list, with the caret held still. */
  const prepare = async () => {
    await page.open();
    await page.cdp.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 100, y: 550, deltaX: 0, deltaY: 120 });
    await page.until(async () => await offset() > 0, 'the list scrolls');
    await page.click({ x: 100, y: 317 });
    await page.until(focused, 'a field is focused');
    // The focus ring finishes fading.
    await delay(600);
    await page.age();
    await page.run('void (gpuTest.frozen = gpuTest.report().now)');
  };
  const edit = async () => {
    await page.cdp.send('Input.insertText', { text: 'kept text' });
    for (let i = 0; i < 4; i++) await page.key('ArrowLeft', 37, 8);
    await page.theme('dark');
    await page.until(async () => await page.run("document.body.classList.contains('dark')"), 'the dark theme');
  };
  const read = async () => ({ ...await focused(), scroll: await offset(), control: await control(),
    pageScroll: await page.run('scrollY') });
  await check(page, 'state is kept, and edits made while lost show', async () => {
    await prepare();
    await edit();
    const expected = await read();
    assert.ok(expected.value.includes('kept text') && expected.end - expected.start === 4 && expected.scroll > 0,
      JSON.stringify(expected));
    const picture = await page.picture('the edits without a loss');
    await prepare();
    const devices = await page.devices();
    await page.run("void (gpuTest.modes = ['gate'])");
    await page.run('void gpuTest.lose()');
    await page.until(async () => await page.run('gpuTest.held.length') === 1, 'a new adapter is asked for');
    await edit();
    await page.run('gpuTest.release()');
    await page.recovered(devices);
    assert.deepEqual(await read(), expected, 'focus, text, selection and scroll');
    await page.same(picture, 'edits made while lost');
  });
}

// ---- no device to be had ----------------------------------------------------

/** The message as a viewer sees it. */
function message(page) {
  return page.run(`(() => {
    const element = document.querySelector('[data-mikui-canvas-message]');
    if (!element) return null;
    const r = element.getBoundingClientRect();
    const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
    return {tag: element.tagName, role: element.getAttribute('role'), text: element.textContent,
      inside: r.width > 0 && r.height > 0 && r.top >= 0 && r.left >= 0 && r.bottom <= innerHeight + 0.5 && r.right <= innerWidth + 0.5,
      onTop: element.contains(hit)};
  })()`);
}

/** Five attempts, each `WAITS` after the failure before it. */
function assertWaits(report, lostAt) {
  assert.equal(report.requests.length, 6, 'the first request and five attempts');
  let failed = lostAt;
  report.requests.slice(1).forEach((request, index) => {
    const waited = request.at - failed;
    // A millisecond for the rounding of timers.
    assert.ok(waited >= WAITS[index] - 1 && waited <= WAITS[index] + LATE_MS,
      `attempt ${index + 1} came ${waited.toFixed(0)} ms after the failure before it, not ${WAITS[index]}`);
    failed = request.mode === 'hang' ? request.at + ANSWER_MS : request.failedAt;
  });
}

async function gaveUp(page) {
  await page.until(async () => (await page.report()).events.length > 0, 'the canvas gives up', ANSWER_MS + LIMIT);
  const report = await page.report();
  const [event] = report.events;
  assert.ok(typeof event.detail === 'string' && event.detail.length > 0, `reason: ${JSON.stringify(event)}`);
  assert.deepEqual([event.bubbles, event.cancelable, event.onCanvas], [true, true, true], 'the event');
  return report;
}

async function stayedQuiet(page, ms) {
  const before = await page.report();
  // The absence of anything further.
  await delay(ms);
  const after = await page.report();
  assert.deepEqual([after.requests.length, after.devices.length, after.events.length, after.messages.length],
    [before.requests.length, before.devices.length, before.events.length, before.messages.length], 'nothing more happens');
}

async function noDevice(page) {
  await check(page, 'no device: five spaced attempts, one event, a message', async () => {
    await page.open();
    // A canvas taller than the window, scrolled down.
    await page.viewport(1280, 400);
    await page.run('scrollTo(0, 300)');
    await page.until(async () => await page.run('scrollY') > 100, 'the page is scrolled');
    await page.run("void (gpuTest.modes = ['null', 'refuse', 'null', 'hang', 'null'], gpuTest.mode = 'null')");
    await page.lose();
    await page.until(async () => (await page.report()).requests.length === 5, 'the fourth attempt');
    await page.until(async () => {
      const { now, requests } = await page.report();
      return now > requests[4].at + ANSWER_MS + 500;
    }, 'the fourth attempt is given up', ANSWER_MS + LIMIT);
    // Its late answer is dropped.
    await page.run('gpuTest.release()');
    const report = await gaveUp(page);
    assertWaits(report, report.devices[0].toldAt);
    assert.deepEqual(await message(page), { tag: 'P', role: 'alert', text: MESSAGE, inside: true, onTop: true });
    await stayedQuiet(page, 5000);
    const after = await page.report();
    assert.equal(after.devices.length, 1, 'the late adapter is not asked for a device');
    assert.equal(after.events.length, 1, 'the event is sent once');
  });

  await check(page, 'no device: preventDefault keeps the message away', async () => {
    await page.open();
    await page.run("void (gpuTest.preventDefault = true, gpuTest.mode = 'null')");
    await page.lose();
    const report = await gaveUp(page);
    assertWaits(report, report.devices[0].toldAt);
    await delay(500);
    assert.equal(await message(page), null);
    assert.equal((await page.report()).events.length, 1);
  });

  await check(page, 'devices that arrive lost: attempts end after five', async () => {
    await page.open();
    // A canvas with a level of its own must not cover the message.
    await page.run("void (document.querySelector('canvas').style.cssText += ';position:relative;z-index:3;background:red')");
    // One is refused, as the browser does when its connection has just gone.
    await page.run("void (gpuTest.modes = ['lost', 'refuse'], gpuTest.mode = 'lost')");
    await page.lose();
    const report = await gaveUp(page);
    assertWaits(report, report.devices[0].toldAt);
    const refused = report.requests.filter(request => request.refused).length;
    assert.ok(refused >= 1 && report.devices.length > 1, `${refused} refused, ${report.devices.length} devices`);
    assert.equal(report.devices.length + refused, 6, 'every attempt asked for a device');
    assert.deepEqual(report.devices.slice(0, -1).filter(device => !device.destroyed), [],
      'every replaced device is destroyed');
    assert.deepEqual(await message(page), { tag: 'P', role: 'alert', text: MESSAGE, inside: true, onTop: true });
    await stayedQuiet(page, 5000);
  });
}

// ---- a removed canvas, repeated losses, a real loss -------------------------

async function realCrash(page) {
  await check(page, 'real crash of the graphics process', async () => {
    await page.open();
    const before = await page.picture('before the crash');
    await page.age();
    await page.cdp.send('Browser.crashGpuProcess');
    // Frames all the way through the crash, so that one of them meets it.
    await page.run(`(async () => {
      for (let i = 0; i < 100; i++) {
        window.postMessage({type: 'theme', value: i % 2 ? 'light' : 'dark'}, '*');
        await new Promise(next => setTimeout(next, 5));
      }
    })()`);
    await page.until(async () => {
      const { devices, events } = await page.report();
      return events.length || (devices.length > 1 && devices.at(-1).submits > 0);
    }, 'a new device or the end of the attempts', ANSWER_MS + LIMIT);
    const report = await page.report();
    assert.ok(report.requests.length > 1, 'a new adapter was asked for');
    const recovered = report.events.length === 0;
    if (recovered) {
      assert.equal(await message(page), null);
      await page.same(before, 'after the crash');
    } else {
      await gaveUp(page);
      assert.equal(report.requests.length, 6, 'the first request and five attempts');
      assert.ok(report.devices.every(device => device.lostAt !== null), 'the canvas gives up only without a working device');
      assert.equal(report.requests.filter(request => request.refused).length + report.devices.length, 6,
        'every attempt was refused by the browser or got a device that was lost');
      assert.equal((await message(page))?.text, MESSAGE);
    }
    console.log(`  after the crash ${recovered ? 'a device came back: recovered' : 'the browser gave no device: gave up'}`);
  });
}

async function removed(page) {
  const remove = () => page.run(`void (window.removed = document.querySelector('canvas'),
    window.removedFrom = [removed.parentNode, removed.nextSibling], removed.remove())`);
  const putBack = () => page.run('void removedFrom[0].insertBefore(removed, removedFrom[1])');
  const nothing = async (requests, label) => {
    // The absence of attempts, of a message and of the event.
    await delay(3000);
    const report = await page.report();
    assert.deepEqual([report.requests.length, report.events.length, report.messages.length], [requests, 0, 0], label);
  };
  const narrow = async () => {
    await page.viewport(1000, 700);
    await page.until(async () => await page.run("document.querySelector('canvas').width") === 1000, 'the narrow canvas');
  };
  // Put back and resized. A canvas taken out and put back can end up taller, so
  // the reference goes the same way without a loss.
  let reference;
  const returns = async () => {
    await page.run("void (gpuTest.mode = 'ok')");
    const devices = await page.devices();
    await putBack();
    await narrow();
    await page.recovered(devices, 'the canvas put back draws again');
    await page.same(reference, 'put back');
  };
  await check(page, 'canvas removed before the loss', async () => {
    await page.open();
    await remove();
    await delay(200);
    await putBack();
    await narrow();
    reference = await page.picture('put back without a loss');
    await page.open();
    await remove();
    await page.lose();
    await nothing(1, 'removed before the loss');
    await returns();
  });
  await check(page, 'canvas removed during a wait', async () => {
    await page.open();
    await page.run("void (gpuTest.mode = 'null')");
    await page.lose();
    await page.until(async () => (await page.report()).requests.length === 2, 'the first attempt');
    await remove();
    await nothing(2, 'removed during a wait');
    await returns();
  });
  await check(page, 'canvas removed while an adapter is awaited', async () => {
    await page.open();
    await page.run("void (gpuTest.modes = ['gate'])");
    await page.lose();
    await page.until(async () => await page.run('gpuTest.held.length') === 1, 'the first attempt');
    await remove();
    await page.run('gpuTest.release()');
    await nothing(2, 'removed while waiting for the adapter');
    assert.equal(await page.devices(), 1, 'no device is asked for');
  });
}

async function repeated(page) {
  await check(page, 'twenty losses leave memory and elements as they were', async () => {
    await page.open();
    const size = () => page.api(`return {memory: (await api.default()).memory.buffer.byteLength,
      elements: document.querySelectorAll('*').length};`);
    const picture = await page.picture('before the losses');
    const lose = async () => {
      const devices = await page.devices();
      await page.lose();
      await page.recovered(devices);
    };
    const times = async count => {
      for (let i = 0; i < count; i++) await lose();
      return size();
    };
    const warm = await times(5);
    let before = warm, after = await times(15), losses = 20;
    // The allocator takes one more step at some point, with no leak: then the
    // next fifteen losses must leave the size alone. A leak grows in both.
    if (after.memory !== before.memory) {
      before = after;
      after = await times(15);
      losses += 15;
    }
    assert.equal(after.memory, before.memory, 'wasm memory keeps growing');
    assert.equal(after.elements, warm.elements, 'elements in the page');
    const { devices } = await page.report();
    assert.equal(devices.filter(device => !device.byBrowser).length, losses + 1);
    assert.deepEqual(devices.slice(0, -1).filter(device => !device.destroyed), [], 'replaced devices are destroyed');
    await page.same(picture, 'after the losses');
  });
}

/** Cases of one browser, one after the other. */
async function browser(groups) {
  await withPage('data:text/html,<html data-smoke="pass">', async cdp => {
    const page = driver(cdp);
    await page.start();
    for (const group of groups) {
      // A failure outside a named case, as in the measures a group starts with.
      try {
        await group(page);
      } catch (error) {
        failures.push(`${group.name}: ${error.message}`);
        console.log(`FAIL ${group.name}: ${error.message}`);
      }
    }
  });
}

try {
  const results = await Promise.allSettled([
    browser([loading, midFrame, overlays, samePicture, state]),
    browser([noDevice]),
    // The crash last: a software adapter may not come back after it.
    browser([removed, repeated, realCrash]),
  ]);
  for (const result of results) if (result.status === 'rejected') failures.push(result.reason.message);
} finally {
  closeServer();
}
assert.equal(failures.length, 0, `${failures.length} failed\n${failures.join('\n')}`);
console.log('Verified the loss of the graphics device');
