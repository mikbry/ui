// Which control of an Alert Dialog has the focus, and whether it shows a ring,
// agree between the reference and the WebGPU canvas: opened by mouse and by
// keyboard, after Tab, and after Escape, for all eight triggers.
//
// The reference's ring is `:focus-visible` of `document.activeElement`. The
// canvas's focus is its own state, and its ring is read from the pixels next to
// the control, against the same pixels without the focus.
//
// Run `./build.sh` first.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_BACKDROP, CANVAS_STILL, trackMessagePaint} from './canvas-paint.mjs';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';
import {resize} from './modal-parity.mjs';

const viewport = {width: 1000, height: 1800, deviceScaleFactor: 1, mobile: false};

async function until(read, label, timeout = 10000) {
  const deadline = Date.now() + timeout;
  do {
    const value = await read();
    if (value) return value;
    await delay(30);
  } while (Date.now() < deadline);
  assert.fail(`timed out: ${typeof label === 'function' ? label() : label}`);
}

function input(cdp) {
  return {
    async click(rect) {
      const point = {x: rect.x + rect.width / 2, y: rect.y + rect.height / 2};
      await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
      for (const type of ['mousePressed', 'mouseReleased']) {
        await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
      }
    },
    async key(key, windowsVirtualKeyCode) {
      for (const type of ['keyDown', 'keyUp']) {
        await cdp.send('Input.dispatchKeyEvent', {type, key, code: key, windowsVirtualKeyCode,
          text: type === 'keyDown' && key === 'Enter' ? '\r' : undefined});
      }
    },
  };
}

// The steps for every trigger; `observe` reports where the focus is.
async function walk(count, {trigger, opened, closed, observe}, {click, key}) {
  const seen = [];
  for (let index = 0; index < count; index++) {
    const note = async step => seen.push({index, step, ...await observe(index)});
    await click(await trigger(index));
    await opened(index);
    await note('opened by mouse');
    await key('Tab', 9);
    await note('mouse, Tab');
    await key('Escape', 27);
    await closed(index);
    await note('mouse, Escape');
    await key('Enter', 13);
    await opened(index);
    await note('opened by keyboard');
    await key('Tab', 9);
    await note('keyboard, Tab');
    await key('Escape', 27);
    await closed(index);
    await note('keyboard, Escape');
    // A trigger that already shows its ring, opened by mouse.
    await click(await trigger(index));
    await opened(index);
    await note('ringed trigger clicked');
    await key('Escape', 27);
    await closed(index);
    await note('ringed trigger clicked, Escape');
  }
  return seen;
}

function reference() {
  const url = `http://127.0.0.1:${port}/viewer-reference/index.html?component=alert-dialog`;
  return withPage(url, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    await cdp.send('Emulation.setDeviceMetricsOverride', viewport);
    const triggers = "[...document.querySelectorAll('button[aria-haspopup=dialog]')]";
    const count = await until(() => read(`${triggers}.length`), 'reference triggers');
    const settled = `(() => {
      const panel = document.querySelector('[data-slot=alert-dialog-content]');
      return !!panel && panel.contains(document.activeElement) && !panel.matches('[data-starting-style]')
        && panel.getAnimations().every(animation => animation.playState !== 'running');
    })()`;
    return walk(count, {
      trigger: index => read(`(() => {
        const button = ${triggers}[${index}];
        button.scrollIntoView({block: 'center'});
        return button.getBoundingClientRect().toJSON();
      })()`),
      opened: index => until(() => read(settled), `reference ${index} opened`),
      closed: index => until(() => read(`!document.querySelector('[data-slot=alert-dialog-content]')
        && document.activeElement === ${triggers}[${index}]`), `reference ${index} closed`),
      observe: () => read(`(() => {
        const element = document.activeElement;
        const slot = element.getAttribute('data-slot') ?? '';
        const focus = element.getAttribute('aria-haspopup') === 'dialog' ? 'trigger'
          : element.tagName === 'A' ? 'link'
          : slot.startsWith('alert-dialog-') ? slot.slice('alert-dialog-'.length) : element.tagName;
        return {focus, ring: element.matches(':focus-visible')};
      })()`),
    }, input(cdp));
  });
}

function canvas() {
  const url = `http://127.0.0.1:${port}/webgpu.html?component=alert-dialog&canvasRenderMode=readable`;
  return withPage(url, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    await read(CANVAS_BACKDROP);
    await read(`(${trackMessagePaint})()`);
    // A new width allocates a new attachment, which the hook then sees.
    await resize(cdp, 'gpu', viewport);
    const state = () => read("import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_alert_dialogs()))");
    // The canvas-local rectangles of the debug state, in the window.
    const inWindow = async rect => {
      const origin = await read("document.querySelector('canvas').getBoundingClientRect().toJSON()");
      return {...rect, x: rect.x + origin.x, y: rect.y + origin.y};
    };
    const dialogs = await until(async () => {
      const all = await state().catch(() => []);
      return all.length === 8 && all;
    }, 'canvas triggers');
    // The pixels 1 to 3 px outside each side of a control, where its ring is.
    const around = async control => {
      const {x, y, width, height} = await inWindow(control);
      const strips = [[x - 3, y, 2, height], [x + width + 1, y, 2, height],
        [x, y - 3, width, 2], [x, y + height + 1, width, 2]];
      // A Button's hover and ring move; two reads could agree before they start.
      await read(CANVAS_STILL);
      // A slow adapter draws late; the 10 s below are for the reads alone.
      await read('messagePaintDone()');
      let previous, failure;
      return until(async () => {
        const pixels = await read(`Promise.all(${JSON.stringify(strips)}.map(strip =>
          readMessagePaint(...strip).then(image => [...image.data]))).then(all => JSON.stringify(all))`)
          .catch(error => { failure = error.message; return null; });
        // Two equal reads apart in time: a ring that fades in has arrived.
        if (pixels && pixels === previous) return pixels;
        previous = pixels;
        await delay(60);
        return null;
      }, () => `steady pixels${failure ? `, last failed read: ${failure}` : ''}`);
    };
    // Each control's surroundings while something else has the focus.
    const bare = new Map();
    const record = async index => {
      const dialog = (await state())[index];
      const names = dialog.open ? ['cancel', 'action', 'link'] : ['trigger'];
      const pixels = new Map();
      for (const name of names) {
        if (!dialog[name]) continue;
        pixels.set(name, await around(dialog[name]));
        if (dialog.focus !== name) bare.set(`${index} ${name}`, pixels.get(name));
      }
      return {focus: dialog.focus, pixels: pixels.get(dialog.focus)};
    };
    assert.ok(dialogs.every(dialog => dialog.trigger.y + dialog.trigger.height < viewport.height),
      'every trigger is in the window');
    const seen = await walk(dialogs.length, {
      trigger: async index => {
        await record(index);
        return inWindow((await state())[index].trigger);
      },
      opened: index => until(async () => (await state())[index].open, `canvas ${index} opened`),
      closed: index => until(async () => !(await state())[index].open, `canvas ${index} closed`),
      observe: record,
    }, input(cdp));
    return seen.map(({pixels, ...observation}) => {
      const without = bare.get(`${observation.index} ${observation.focus}`);
      assert.ok(pixels && without, `canvas ${JSON.stringify([observation.index, observation.step, observation.focus])}`
        + ' has pixels with and without the focus');
      return {...observation, ring: pixels !== without};
    });
  });
}

try {
  const [expected, actual] = await Promise.all([reference(), canvas()]);
  assert.equal(expected.length, 8 * 8);
  const line = ({index, step, focus, ring}) => `trigger ${index}, ${step}: ${focus}, ${ring ? 'ring' : 'no ring'}`;
  const differences = expected.flatMap((want, i) =>
    line(want) === line(actual[i]) ? [] : [`${line(actual[i])} (reference: ${want.focus}, ${want.ring ? 'ring' : 'no ring'})`]);
  assert.deepEqual(differences, [], differences.join('\n'));
  // The steps that are the point of the check, whatever the reference says.
  assert.ok(actual.some(o => o.step === 'opened by mouse' && o.focus === 'cancel' && !o.ring));
  assert.ok(actual.some(o => o.step === 'opened by keyboard' && o.focus === 'cancel' && o.ring));
  console.log(`PASS Alert Dialog focus and ring, ${actual.length} states`);
} finally {
  closeServer();
}
