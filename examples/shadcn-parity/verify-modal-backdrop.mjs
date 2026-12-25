// An open modal dims and blurs the page on the canvas as the reference's
// overlay does in CSS. The colour and the blur radius are read from the
// reference pane; the canvas is read before and after opening, and the open
// pixels are compared with that filter applied to the closed ones.
//
// For Alert Dialog and Dialog the page colour is also checked as it reaches
// the screen: the canvas's own texture, mixed with its element's background as
// a browser mixes them.
//
// Run `./build.sh` first. Pixels come from the WebGPU attachment the canvas
// draws into: compositor screenshots are blank on software adapters.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_BACKDROP} from './canvas-paint.mjs';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';
import {resize} from './modal-parity.mjs';

// The first example of each component; Questionnaire's is its dialog layout.
const cases = [
  {component: 'alert-dialog', example: 'demo', overlay: 'alert-dialog-overlay', screen: true},
  {component: 'dialog', example: 'demo', overlay: 'dialog-overlay', screen: true},
  {component: 'drawer', example: 'demo', overlay: 'drawer-overlay'},
  {component: 'questionnaire', example: 'dialog', overlay: 'dialog-overlay'},
];
const themes = ['light', 'dark'];
const screenCase = component => cases.some(row => row.component === component && row.screen);
const viewport = {width: 1270, height: 1200, deviceScaleFactor: 1, mobile: false};
// The top of the window, which every panel of these examples leaves clear.
const stripHeight = 320;

async function click(cdp, {x, y}) {
  await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x, y});
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1});
  }
}

async function until(read, label, timeout = 15000) {
  const deadline = Date.now() + timeout;
  do {
    const value = await read();
    if (value) return value;
    await delay(50);
  } while (Date.now() < deadline);
  assert.fail(`timed out: ${label}`);
}

// The reference's overlay as computed by the browser, with its colour
// converted to straight sRGB from whatever notation it is written in.
async function referenceScrim({component, example, overlay}, theme) {
  const url = `http://127.0.0.1:${port}/viewer-reference/index.html?component=${component}&theme=${theme}`;
  return withPage(url, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    await cdp.send('Emulation.setDeviceMetricsOverride', viewport);
    const trigger = await until(() => read(`(() => {
      const button = document.querySelector('[data-example="${example}"] button');
      if (!button) return null;
      button.scrollIntoView({block: 'center'});
      const r = button.getBoundingClientRect();
      return {x: r.x + r.width / 2, y: r.y + r.height / 2, label: button.textContent.trim()};
    })()`), `${component} reference trigger`);
    await click(cdp, trigger);
    await until(() => read(`(() => {
      const overlay = document.querySelector('[data-slot=${overlay}]');
      return !!overlay && !overlay.closest('[data-starting-style]') && getComputedStyle(overlay).opacity === '1'
        && overlay.getAnimations().every(animation => animation.playState !== 'running');
    })()`), `${component} reference overlay opened and settled`);
    const computed = await read(`(() => {
      const style = getComputedStyle(document.querySelector('[data-slot=${overlay}]'));
      const paint = under => {
        const context = Object.assign(document.createElement('canvas'), {width: 1, height: 1})
          .getContext('2d', {willReadFrequently: true});
        for (const fill of [under, style.backgroundColor]) {
          context.fillStyle = fill;
          context.fillRect(0, 0, 1, 1);
        }
        return [...context.getImageData(0, 0, 1, 1).data].slice(0, 3);
      };
      const page = [document.body, document.documentElement].map(element => getComputedStyle(element).backgroundColor)
        .find(color => color !== 'rgba(0, 0, 0, 0)');
      const context = Object.assign(document.createElement('canvas'), {width: 1, height: 1})
        .getContext('2d', {willReadFrequently: true});
      context.fillStyle = page;
      context.fillRect(0, 0, 1, 1);
      return {white: paint('#fff'), black: paint('#000'), page: [...context.getImageData(0, 0, 1, 1).data].slice(0, 3),
        filter: style.backdropFilter, opacity: style.opacity};
    })()`);
    assert.equal(computed.opacity, '1', `${component} reference overlay has settled`);
    const alpha = 1 - (computed.white[0] - computed.black[0]) / 255;
    const blur = /^blur\(([\d.]+)px\)$/.exec(computed.filter)?.[1];
    assert.ok(alpha > 0 && blur, `${component} reference overlay: ${JSON.stringify(computed)}`);
    return {color: computed.black.map(c => c / alpha), alpha, blur: Number(blur), page: computed.page,
      label: trigger.label};
  });
}

// Runs in the canvas page, before the attachment is (re)created.
function trackScrimPaint() {
  const create = GPUDevice.prototype.createTexture;
  let target;
  GPUDevice.prototype.createTexture = function (descriptor) {
    if (descriptor.label !== 'mikui-web readable sRGB attachment') return create.call(this, descriptor);
    const texture = create.call(this, {...descriptor, usage: descriptor.usage | GPUTextureUsage.COPY_SRC});
    target = {device: this, texture};
    return texture;
  };
  // The strip of the attachment under the top of the window, as RGBA.
  window.readScrimPaint = async height => {
    if (!target) throw Error('No canvas attachment captured');
    const {device, texture} = target;
    const canvas = document.querySelector('canvas');
    if (texture.width !== canvas.width || texture.height !== canvas.height)
      throw Error('Stale attachment: ' + [texture.width, texture.height, canvas.width, canvas.height]);
    const bounds = canvas.getBoundingClientRect();
    const origin = {x: 0, y: Math.round(-bounds.y)};
    const width = texture.width;
    const bytesPerRow = Math.ceil(width * 4 / 256) * 256;
    const buffer = device.createBuffer({size: bytesPerRow * height, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ});
    const encoder = device.createCommandEncoder();
    encoder.copyTextureToBuffer({texture, origin}, {buffer, bytesPerRow}, [width, height]);
    device.queue.submit([encoder.finish()]);
    await buffer.mapAsync(GPUMapMode.READ);
    const mapped = new Uint8Array(buffer.getMappedRange());
    const swap = texture.format.startsWith('bgra');
    let text = '';
    for (let row = 0; row < height; row++) {
      const line = mapped.slice(row * bytesPerRow, row * bytesPerRow + width * 4);
      if (swap) for (let i = 0; i < line.length; i += 4) [line[i], line[i + 2]] = [line[i + 2], line[i]];
      for (let i = 0; i < line.length; i += 0x8000) text += String.fromCharCode(...line.subarray(i, i + 0x8000));
    }
    buffer.destroy();
    const rgba = Uint8Array.from(text, c => c.charCodeAt(0));
    window.compositeCanvasBackdrop(rgba, texture.format, canvas);
    text = '';
    for (let i = 0; i < rgba.length; i += 0x8000) text += String.fromCharCode(...rgba.subarray(i, i + 0x8000));
    return {width, height, scale: width / bounds.width, top: -bounds.y - origin.y, data: btoa(text)};
  };
}

// Runs in the canvas page, before the canvas is (re)configured. Copies the
// top of the canvas's own texture right after each submit that draws into it:
// the texture is gone once the frame is presented.
function trackCanvasScreen() {
  const {configure, getCurrentTexture} = GPUCanvasContext.prototype;
  const submit = GPUQueue.prototype.submit;
  let device, alphaMode, frame, last;
  GPUCanvasContext.prototype.configure = function (descriptor) {
    ({device, alphaMode = 'opaque'} = descriptor);
    const usage = (descriptor.usage ?? GPUTextureUsage.RENDER_ATTACHMENT) | GPUTextureUsage.COPY_SRC;
    return configure.call(this, {...descriptor, usage});
  };
  GPUCanvasContext.prototype.getCurrentTexture = function () {
    frame = getCurrentTexture.call(this);
    return frame;
  };
  GPUQueue.prototype.submit = function (commands) {
    submit.call(this, commands);
    const texture = frame;
    if (!texture || !(texture.usage & GPUTextureUsage.COPY_SRC)) return;
    frame = null;
    const canvas = document.querySelector('canvas');
    const bounds = canvas.getBoundingClientRect();
    const origin = {x: 0, y: Math.max(0, Math.round(-bounds.y))};
    const size = [texture.width, Math.min(320, texture.height - origin.y)];
    const bytesPerRow = Math.ceil(texture.width * 4 / 256) * 256;
    const buffer = device.createBuffer({size: bytesPerRow * size[1], usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ});
    const encoder = device.createCommandEncoder();
    encoder.copyTextureToBuffer({texture, origin}, {buffer, bytesPerRow}, size);
    submit.call(this, [encoder.finish()]);
    // A frame may arrive while the one before it is being read.
    if (!last?.reading) last?.buffer.destroy();
    last = {buffer, bytesPerRow, format: texture.format, alphaMode};
  };
  // One pixel of the last presented frame: straight colour and alpha, and the
  // element's background.
  window.readCanvasScreen = async (x, y) => {
    if (!last) throw Error('No presented canvas frame captured');
    const shown = last;
    const {buffer, bytesPerRow, format, alphaMode} = shown;
    shown.reading = true;
    await buffer.mapAsync(GPUMapMode.READ);
    const at = y * bytesPerRow + x * 4;
    const bytes = [...new Uint8Array(buffer.getMappedRange()).slice(at, at + 4)];
    buffer.unmap();
    shown.reading = false;
    if (last !== shown) buffer.destroy();
    if (format.startsWith('bgra')) [bytes[0], bytes[2]] = [bytes[2], bytes[0]];
    // An opaque canvas ignores its alpha.
    const alpha = alphaMode === 'premultiplied' ? bytes[3] / 255 : 1;
    const background = getComputedStyle(document.querySelector('canvas')).backgroundColor.match(/[\d.]+/g).map(Number);
    return {color: bytes.slice(0, 3).map(v => alpha ? v / alpha : 0), alpha, background: background.slice(0, 3)};
  };
  window.canvasAlphaMode = () => alphaMode;
}

// An inline background of the element's own, which an open modal replaces and
// closing puts back.
const ownBackground = 'rgb(1, 2, 3)';
const inlineBackground = `['background-color', 'background-image'].map(name => {
  const style = document.querySelector('canvas').style;
  return name + ':' + style.getPropertyValue(name) + '!' + style.getPropertyPriority(name);
}).join(';')`;

// A display whose transfer curve is not sRGB's, where the browser mixes
// translucent layers. A pure 1.8 power curve is one that Macs have used; any
// curve other than sRGB's tells a colour mixed here from one mixed in sRGB.
const toDisplay = level => {
  const v = level / 255;
  return 255 * (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4) ** (1 / 1.8);
};

function compareScreen(name, screen, scrim) {
  const mix = (top, alpha, under) => top.map((v, c) => toDisplay(v) * alpha + toDisplay(under[c]) * (1 - alpha));
  const expected = mix(scrim.color, scrim.alpha, scrim.page);
  const shown = mix(screen.color, screen.alpha, screen.background);
  const detail = `${name}: page on screen ${shown.map(Math.round)}, reference ${expected.map(Math.round)}`;
  assert.ok(distance(shown, expected) <= 1, detail);
  console.log('PASS ' + detail);
}

// The canvas strip closed and open. Direct mode has no readable attachment
// until a modal opens, so it has no closed strip of its own.
async function canvasStrips({component, example}, theme, label, mode, probe) {
  const url = `http://127.0.0.1:${port}/webgpu.html?component=${component}&theme=${theme}&canvasRenderMode=${mode}`;
  return withPage(url, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    await read(CANVAS_BACKDROP);
    await read(`(${trackScrimPaint})()`);
    await read(`(${trackCanvasScreen})()`);
    // A new width allocates a new attachment, which the hook then sees.
    await resize(cdp, 'gpu', viewport);
    const find = `import('./pkg-canvas/shadcn_parity.js').then(m => {
      // A dialog's trigger is not yet a Button element and carries no label.
      const part = JSON.parse(m.debug_example_controls()).find(part => part.example === '${example}'
        && (part.kind === 'alert_dialog_trigger' || part.label === ${JSON.stringify(label)}));
      if (!part) return null;
      const bounds = document.querySelector('canvas').getBoundingClientRect();
      return {x: bounds.x + part.x + part.width / 2, y: bounds.y + part.y + part.height / 2,
        width: part.width, height: part.height};
    })`;
    await delay(500);
    const found = await until(() => read(find), `${component} canvas trigger ${label}`);
    // Bring an example low on the page to the bottom of the window.
    if (found.y > viewport.height) await read(`scrollBy(0, ${found.y + 100 - viewport.height})`);
    await delay(500);
    const trigger = await read(find);
    const closed = mode === 'readable' ? await read(`readScrimPaint(${stripHeight})`) : null;
    if (probe && screenCase(component)) {
      await read(`document.querySelector('canvas').style.setProperty('background-color', '${ownBackground}', 'important')`);
    }
    const before = await read(inlineBackground);
    await click(cdp, trigger);
    // Opened: the whole page changed, and two reads apart in time agree. In
    // direct mode the attachment itself exists only while a modal is open.
    let previous;
    const open = await until(async () => {
      const strip = await read(`readScrimPaint(${stripHeight}).catch(error => ({error: String(error)}))`);
      if (strip.error || (closed && !mostlyDifferent(closed.data, strip.data))) return null;
      if (previous === strip.data) return strip;
      previous = strip.data;
      await delay(150);
      return null;
    }, `${component} ${theme} ${mode} canvas opened and settled`);
    assert.equal(await read("import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_uses_readable_srgb())"),
      mode === 'readable', `${component} ${mode} canvas mode`);
    // `probe` chooses the pixel to read on screen from the closed strip.
    const at = probe?.(closed, trigger);
    const screen = at && await read(`readCanvasScreen(${at.x}, ${at.y})`);
    if (screenCase(component)) {
      assert.equal(await read('canvasAlphaMode()'), 'premultiplied', `${component} ${theme} ${mode} open canvas is not opaque`);
      assert.notEqual(await read(inlineBackground), before, `${component} ${theme} ${mode} open element carries the scrim`);
      for (const type of ['keyDown', 'keyUp']) {
        await cdp.send('Input.dispatchKeyEvent', {type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27});
      }
      await until(async () => await read(inlineBackground) === before && await read('canvasAlphaMode()') === 'opaque',
        `${component} ${theme} ${mode}: after Escape the element's own background and the opaque canvas are back`);
      console.log(`PASS ${component} ${theme} ${mode}: Escape puts the element's background and the opaque canvas back`);
    }
    return {closed, open, trigger, screen};
  });
}

function mostlyDifferent(a, b) {
  const [before, after] = [a, b].map(data => Buffer.from(data, 'base64'));
  let changed = 0;
  for (let i = 0; i < before.length; i += 4) {
    if (before[i] !== after[i] || before[i + 1] !== after[i + 1] || before[i + 2] !== after[i + 2]) changed++;
  }
  return changed > before.length / 4 / 2;
}

const decode = strip => ({...strip, data: Buffer.from(strip.data, 'base64')});
const pixel = ({data, width}, x, y) => [0, 1, 2].map(c => data[(y * width + x) * 4 + c]);
const luma = ([r, g, b]) => 0.2126 * r + 0.7152 * g + 0.0722 * b;
const over = ({color, alpha}, under) => under.map((v, c) => color[c] * alpha + v * (1 - alpha));
const distance = (a, b) => Math.max(...a.map((v, c) => Math.abs(v - b[c])));

// CSS `backdrop-filter: blur(sigma)` at one pixel: a Gaussian on sRGB values.
function blurred(strip, x, y, sigma, rows) {
  const reach = Math.ceil(3 * sigma);
  const sum = [0, 0, 0];
  let total = 0;
  for (let dy = -reach; dy <= reach; dy++) {
    const key = y + dy;
    let row = rows.get(key);
    if (!row) rows.set(key, row = new Map());
    let line = row.get(x);
    if (!line) {
      line = [0, 0, 0];
      let weight = 0;
      for (let dx = -reach; dx <= reach; dx++) {
        const w = Math.exp(-dx * dx / (2 * sigma * sigma));
        pixel(strip, x + dx, key).forEach((v, c) => { line[c] += v * w; });
        weight += w;
      }
      row.set(x, line = line.map(v => v / weight));
    }
    const w = Math.exp(-dy * dy / (2 * sigma * sigma));
    line.forEach((v, c) => { sum[c] += v * w; });
    total += w;
  }
  return sum.map(v => v / total);
}

// Where to look, chosen from the closed page: a pixel of bare page colour and
// its strongest edge, both clear of the trigger (whose own paint changes).
function probes(closed, trigger, sigma) {
  const margin = Math.ceil(3 * sigma) + 8;
  const nearTrigger = (x, y) => Math.abs(x - trigger.x) < trigger.width / 2 + 32 + margin
    && Math.abs(y - trigger.y) < trigger.height / 2 + 32 + margin;
  const counts = new Map();
  for (let y = 0; y < closed.height; y++) {
    for (let x = 0; x < closed.width; x++) {
      const key = pixel(closed, x, y).join();
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
  }
  const page = [...counts].sort((a, b) => b[1] - a[1])[0][0].split(',').map(Number);
  const bare = (x, y) => {
    for (let dy = -margin; dy <= margin; dy++) {
      for (let dx = -margin; dx <= margin; dx++) {
        if (distance(pixel(closed, x + dx, y + dy), page) > 0) return false;
      }
    }
    return true;
  };
  let flat, edge;
  for (let y = margin; y < closed.height - margin; y++) {
    for (let x = margin; x < closed.width - margin; x++) {
      if (nearTrigger(x, y)) continue;
      for (const [dx, dy] of [[1, 0], [0, 1]]) {
        const step = Math.abs(luma(pixel(closed, x + dx, y + dy)) - luma(pixel(closed, x - dx, y - dy)));
        if (!edge || step > edge.step) edge = {x, y, dx, dy, step};
      }
      if (!flat && x % 8 === 0 && y % 8 === 0 && bare(x, y)) flat = {x, y};
    }
  }
  assert.ok(flat && edge?.step >= 30, `the closed page has bare colour and an edge: ${JSON.stringify({page, flat, edge})}`);
  return {page, flat, edge};
}

function compare(name, closed, open, probe, scrim, exact) {
  const sigma = scrim.blur * closed.scale;
  const {page, flat, edge} = probe;
  const expected = over(scrim, page);
  const painted = pixel(open, flat.x, flat.y);
  assert.ok(distance(painted, expected) <= 2,
    `${name}: page under the scrim is ${painted}, reference colour over the page is ${expected.map(Math.round)}`);

  const rows = new Map();
  const predict = (x, y) => over(scrim, blurred(closed, x, y, sigma, rows));
  const {x, y, dx, dy} = edge;
  const contrast = at => Math.abs(luma(at(x + dx, y + dy)) - luma(at(x - dx, y - dy)));
  const measured = contrast((x, y) => pixel(open, x, y));
  const predicted = contrast(predict);
  const detail = `${name}: edge contrast ${edge.step.toFixed(1)} closed, ${measured.toFixed(1)} open, ` +
    `${predicted.toFixed(1)} predicted for blur(${scrim.blur}px)`;
  assert.ok(Math.abs(measured - predicted) <= (exact ? 3 : 0.25 * predicted + 3), detail);
  assert.ok(measured < edge.step / 2, detail);
  if (exact) {
    let worst = 0;
    for (let oy = -6; oy <= 6; oy++) {
      for (let ox = -6; ox <= 6; ox++) {
        worst = Math.max(worst, distance(pixel(open, x + ox, y + oy), predict(x + ox, y + oy)));
      }
    }
    assert.ok(worst <= 3, `${detail}; pixels around it differ by ${worst.toFixed(1)}`);
  }
  console.log('PASS ' + detail);
}

try {
  for (const row of cases) {
    for (const theme of themes) {
      const name = `${row.component} ${theme}`;
      const scrim = await referenceScrim(row, theme);
      // The probe is chosen once, on the readable canvas's closed page.
      let probe, scale;
      const choose = (strip, trigger) => {
        if (strip) {
          const closed = decode(strip);
          scale = closed.scale;
          probe = probes(closed, {...trigger, x: trigger.x * scale, y: trigger.y * scale}, scrim.blur * scale);
        }
        return probe.flat;
      };
      const readable = await canvasStrips(row, theme, scrim.label, 'readable', choose);
      const closed = decode(readable.closed);
      compare(name, closed, decode(readable.open), probe, scrim, true);
      if (row.screen) compareScreen(name, readable.screen, scrim);
      // Direct mode, which the canvas uses when it mounts without asking for
      // readable sRGB, draws through its own attachment while a modal is open.
      // Its closed pixels blend differently by a little, hence the wider edge.
      if (row.screen) {
        const direct = await canvasStrips(row, theme, scrim.label, 'direct', choose);
        compare(`${name} direct`, closed, decode(direct.open), probe, scrim, false);
        compareScreen(`${name} direct`, direct.screen, scrim);
      }
    }
  }
} finally {
  closeServer();
}
