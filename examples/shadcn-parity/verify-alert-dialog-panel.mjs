// The modal panel in dark has the reference's colours on the canvas and in the
// DOM, the DOM's media icon has the reference's size, and the canvas centres a
// modal in its own window, whatever clips the frame around it.
//
// Run `./build.sh` first.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_BACKDROP, trackMessagePaint} from './canvas-paint.mjs';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';
import {resize} from './modal-parity.mjs';

const viewport = {width: 1000, height: 900, deviceScaleFactor: 1, mobile: false};
const pages = {reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html'};

async function until(read, label, timeout = 60000) {
  const deadline = Date.now() + timeout;
  do {
    const value = await read();
    if (value) return value;
    await delay(40);
  } while (Date.now() < deadline);
  assert.fail(`timed out: ${label}`);
}

async function click(cdp, {x, y, width = 0, height = 0}) {
  const point = {x: x + width / 2, y: y + height / 2};
  await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
  }
}

// A CSS colour in any notation as sRGB bytes.
const RGB = `color => {
  const context = Object.assign(document.createElement('canvas'), {width: 1, height: 1})
    .getContext('2d', {willReadFrequently: true});
  context.fillStyle = color;
  context.fillRect(0, 0, 1, 1);
  return [...context.getImageData(0, 0, 1, 1).data].slice(0, 3);
}`;

function open(host, component, run) {
  const query = `component=${component}&theme=dark&canvasRenderMode=readable`;
  return withPage(`http://127.0.0.1:${port}/${pages[host]}?${query}`, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    if (host === 'gpu') {
      await read(CANVAS_BACKDROP);
      await read(`(${trackMessagePaint})()`);
    }
    if (host === 'gpu') await resize(cdp, viewport);
    else await cdp.send('Emulation.setDeviceMetricsOverride', viewport);
    return run(cdp, read);
  });
}

// The panel of the dialog opened by the trigger number `index`.
function panel(host, component, index) {
  return open(host, component, async (cdp, read) => {
    if (host === 'gpu') {
      const debug = component === 'dialog' ? 'debug_dialogs' : 'debug_alert_dialogs';
      const state = () => read(`import('./pkg-canvas/shadcn_parity.js').then(m => {
        const origin = document.querySelector('canvas').getBoundingClientRect();
        const at = rect => rect && {...rect, x: rect.x + origin.x, y: rect.y + origin.y};
        return JSON.parse(m.${debug}()).map(d => ({trigger: at(d.trigger), panel: at(d.panel), open: d.open}));
      })`);
      const trigger = await until(async () => (await state().catch(() => []))[index]?.trigger, 'canvas trigger');
      await click(cdp, trigger);
      const rect = await until(async () => {
        const dialog = (await state())[index];
        return dialog.open && dialog.panel;
      }, 'canvas panel');
      // Inside the panel's padding.
      let previous;
      const color = await until(async () => {
        const pixel = await read(`readMessagePaint(${rect.x + 8}, ${rect.y + rect.height / 2}, 1, 1)
          .then(image => [...image.data].slice(0, 3))`).catch(() => null);
        if (pixel && String(pixel) === previous) return pixel;
        previous = String(pixel);
        await delay(80);
        return null;
      }, 'steady panel pixel');
      return {color};
    }
    const trigger = await until(() => read(`(() => {
      const button = [...document.querySelectorAll('button[aria-haspopup=dialog]')]
        .filter(button => button.getClientRects().length)[${index}];
      if (!button) return null;
      button.scrollIntoView({block: 'center'});
      return button.getBoundingClientRect().toJSON();
    })()`), `${host} trigger`);
    await click(cdp, trigger);
    const slot = `${component === 'dialog' ? 'dialog' : 'alert-dialog'}-content`;
    return until(() => read(`(() => {
      const panel = [...document.querySelectorAll('[data-slot=${slot}]')].find(el => el.getClientRects().length);
      if (!panel || panel.getAnimations().some(a => a.playState === 'running')) return null;
      const style = getComputedStyle(panel);
      const icon = panel.querySelector('[data-slot=alert-dialog-media] svg')?.getBoundingClientRect();
      return {color: (${RGB})(style.backgroundColor), text: (${RGB})(style.color),
        icon: icon ? [icon.width, icon.height] : null};
    })()`), `${host} panel`);
  });
}

const near = (a, b) => a.every((v, i) => Math.abs(v - b[i]) <= 1);

// In a frame cut off at the bottom of the window, as in the viewer.
function centred() {
  return open('dom', 'alert-dialog', async (cdp, read) => {
    await read(`(() => {
      document.body.innerHTML = '<div style="position:fixed;left:0;top:0;width:1000px;height:600px;overflow:hidden">'
        + '<iframe src="webgpu.html?component=alert-dialog" style="border:0;width:1000px;height:800px"></iframe></div>';
    })()`);
    const inFrame = expression => read(`document.querySelector('iframe').contentWindow.eval(${JSON.stringify(expression)})`);
    const dialogs = () => inFrame(`import('./pkg-canvas/shadcn_parity.js').then(m => {
      const origin = document.querySelector('canvas').getBoundingClientRect();
      return JSON.parse(m.debug_alert_dialogs()).map(d => ({open: d.open,
        trigger: {...d.trigger, x: d.trigger.x + origin.x, y: d.trigger.y + origin.y},
        panel: d.panel && {...d.panel, y: d.panel.y + origin.y}}));
    })`);
    const trigger = await until(async () => (await dialogs().catch(() => []))[0]?.trigger, 'framed trigger');
    await click(cdp, trigger);
    return until(async () => {
      const dialog = (await dialogs())[0];
      return dialog.open && dialog.panel?.height > 0 && dialog.panel;
    }, 'framed panel');
  });
}

try {
  for (const [component, index] of [['alert-dialog', 0], ['dialog', 0]]) {
    const reference = await panel('reference', component, index);
    const gpu = await panel('gpu', component, index);
    assert.ok(near(gpu.color, reference.color), `canvas ${component} panel ${gpu.color}, reference ${reference.color}`);
    console.log(`PASS canvas ${component} dark panel ${gpu.color}, reference ${reference.color}`);
  }
  // The fourth Alert Dialog trigger has media.
  const reference = await panel('reference', 'alert-dialog', 3);
  const dom = await panel('dom', 'alert-dialog', 3);
  assert.ok(near(dom.color, reference.color), `DOM panel ${dom.color}, reference ${reference.color}`);
  assert.ok(near(dom.text, reference.text), `DOM panel text ${dom.text}, reference ${reference.text}`);
  assert.deepEqual(reference.icon, [24, 24]);
  assert.deepEqual(dom.icon, reference.icon);
  console.log(`PASS DOM dark panel ${dom.color}, text ${dom.text}, media icon ${dom.icon}`);
  const framed = await centred();
  const middle = framed.y + framed.height / 2;
  assert.ok(Math.abs(middle - 400) <= 1, `panel centred at ${middle} in a window of 800 cut to 600`);
  console.log(`PASS canvas modal centred in its own window: ${middle}`);
} finally {
  closeServer();
}
