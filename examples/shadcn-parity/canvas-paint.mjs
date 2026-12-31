// While a modal is open the canvas lowers its alpha and its element carries
// the scrim's colour, so that the browser mixes the two. Readers of a canvas
// attachment have to do the same: lay the premultiplied RGBA bytes `data`,
// stored in `format`, over the element's computed background colour. Runs in
// the test page; install it with `eval` of CANVAS_BACKDROP.
export function compositeCanvasBackdrop(data, format, canvas) {
  const under = getComputedStyle(canvas).backgroundColor.match(/[\d.]+/g).map(Number);
  if (under.length === 4 && under[3] !== 1) return data;
  const decode = v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  const encode = v => v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055;
  for (let i = 0; i < data.length; i += 4) {
    const alpha = data[i + 3] / 255;
    if (alpha === 1) continue;
    for (let c = 0; c < 3; c++) {
      let value = data[i + c] / 255;
      // An sRGB attachment stores the premultiplied value in linear light.
      if (format.endsWith('-srgb')) value = alpha && encode(Math.min(1, decode(value) / alpha)) * alpha;
      data[i + c] = Math.round(value * 255 + under[c] * (1 - alpha));
    }
    data[i + 3] = 255;
  }
  return data;
}

// The canvas pane's module, as a page expression.
export const CANVAS_API = "await import('./pkg-canvas/shadcn_parity.js')";

// Runs in the page: waits until `running` says no, one `frame` at a time. A busy
// machine can leave the page without a frame for longer than `ms`, which says
// nothing about the canvas: only enough frames as well show that it never stops.
export async function untilStill(running, frame, { ms = 10000, frames = 60, now = () => performance.now() } = {}) {
  const start = now();
  let last = start, longest = 0;
  for (let count = 1; ; count++) {
    await frame();
    const time = now();
    longest = Math.max(longest, time - last);
    last = time;
    if (!running()) return;
    if (time - start > ms && count >= frames) {
      throw new Error(`the canvas never stops moving: ${count} frames in ${Math.round(time - start)} ms, the longest ${Math.round(longest)} ms`);
    }
  }
}

// Evaluated in the canvas page: resolves once every transition has ended, by the
// canvas's own clock, and what it ended on is drawn.
export const CANVAS_STILL = `(async () => {
  const api = ${CANVAS_API};
  const frame = () => new Promise(done => requestAnimationFrame(done));
  await frame();
  await (${untilStill})(() => api.debug_motion_running?.(), frame);
  await frame();
})()`;

export const CANVAS_BACKDROP = `window.compositeCanvasBackdrop = ${compositeCanvasBackdrop}`;

// Runs in the isolated browser test page. The canvas can be blank after
// presentation on software adapters. Read the actual sRGB color attachment
// that feeds the present pass instead. Resizing replaces that texture.
export function trackMessagePaint() {
  const create = GPUDevice.prototype.createTexture;
  let target;
  // A canvas drawn directly has no such attachment, and its own texture is
  // gone once it is shown: keep a copy of every frame.
  let shown, frame;
  const configure = GPUCanvasContext.prototype.configure;
  GPUCanvasContext.prototype.configure = function(options) {
    const usage = (options.usage ?? GPUTextureUsage.RENDER_ATTACHMENT) | GPUTextureUsage.COPY_SRC;
    shown = {device: options.device, format: options.format};
    return configure.call(this, {...options, usage});
  };
  const current = GPUCanvasContext.prototype.getCurrentTexture;
  GPUCanvasContext.prototype.getCurrentTexture = function() {
    frame = current.call(this);
    // The page shows the frame when this task ends.
    queueMicrotask(() => { frame = null; });
    return frame;
  };
  const submit = GPUQueue.prototype.submit;
  GPUQueue.prototype.submit = function(commands) {
    submit.call(this, commands);
    // Installed on a running page, this knows the canvas from its next resize on.
    if (target || !frame || this !== shown?.device.queue) return;
    const {device, format} = shown, {width, height} = frame;
    if (shown.texture?.width !== width || shown.texture.height !== height) {
      shown.texture?.destroy();
      shown.texture = create.call(device, {size: [width, height], format, usage: GPUTextureUsage.COPY_SRC | GPUTextureUsage.COPY_DST});
    }
    const encoder = device.createCommandEncoder();
    encoder.copyTextureToTexture({texture: frame}, {texture: shown.texture}, [width, height]);
    submit.call(this, [encoder.finish()]);
  };
  GPUDevice.prototype.createTexture = function(descriptor) {
    if (descriptor.label !== 'mikui-web readable sRGB attachment') return create.call(this, descriptor);
    const texture = create.call(this, {...descriptor, usage: descriptor.usage | GPUTextureUsage.COPY_SRC});
    target = {device: this, texture};
    return texture;
  };

  /** Resolves once everything submitted so far is drawn. */
  window.messagePaintDone = () => (target ?? shown)?.device.queue.onSubmittedWorkDone();

  window.readMessagePaint = async (x, y, width, height) => {
    const api = await import('./pkg-canvas/shadcn_parity.js');
    const canvas = document.querySelector('canvas');
    const readable = api.debug_uses_readable_srgb();
    const {device, texture} = (readable ? target : shown) ?? {};
    if (!texture) throw Error('No drawn texture captured for canvas ' + [canvas.width, canvas.height]);
    const formats = readable ? ['rgba8unorm-srgb'] : ['rgba8unorm', 'bgra8unorm'];
    if (!formats.includes(texture.format) || texture.width !== canvas.width || texture.height !== canvas.height)
      throw Error('Unexpected attachment format or size: ' + [texture.format, texture.width, texture.height]);
    const bounds = canvas.getBoundingClientRect();
    const sx = texture.width / bounds.width, sy = texture.height / bounds.height;
    const origin = {x: Math.floor((x - bounds.x) * sx), y: Math.floor((y - bounds.y) * sy)};
    const w = Math.ceil((x + width - bounds.x) * sx) - origin.x;
    const h = Math.ceil((y + height - bounds.y) * sy) - origin.y;
    if (w <= 0 || h <= 0 || origin.x < 0 || origin.y < 0 || origin.x + w > texture.width || origin.y + h > texture.height)
      throw Error('Invalid attachment crop: ' + JSON.stringify({origin, w, h, bounds}));
    // Texture copies align rows to 256 bytes. Exclude padding from the pixel counts.
    const bytesPerRow = Math.ceil(w * 4 / 256) * 256;
    const buffer = device.createBuffer({size: bytesPerRow * h, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ});
    let timer;
    try {
      const encoder = device.createCommandEncoder();
      encoder.copyTextureToBuffer({texture, origin}, {buffer, bytesPerRow}, [w, h]);
      device.queue.submit([encoder.finish()]);
      await Promise.race([
        buffer.mapAsync(GPUMapMode.READ),
        // The copy waits for every frame submitted before it, and an animated
        // page submits many: 60 s, as `checks.mjs` allows the software adapter.
        new Promise((_, reject) => {
          timer = setTimeout(() => reject(Error('Timed out reading the canvas texture')), 60000);
        }),
      ]);
      const mapped = new Uint8Array(buffer.getMappedRange());
      const image = new ImageData(w, h);
      for (let row = 0; row < h; row++) {
        const offset = row * bytesPerRow;
        image.data.set(mapped.subarray(offset, offset + w * 4), row * w * 4);
      }
      if (texture.format === 'bgra8unorm') {
        for (let i = 0; i < image.data.length; i += 4) {
          [image.data[i], image.data[i + 2]] = [image.data[i + 2], image.data[i]];
        }
      }
      window.compositeCanvasBackdrop(image.data, texture.format, canvas);
      return image;
    } finally {
      clearTimeout(timer);
      buffer.destroy();
    }
  };
}

// Whether two paintings, `{ size, lines: [[left, top, width, height], …] }`, have
// the same lines, each edge within a pixel. Not each width and height: smoothed
// glyphs can have a faint row more both above and below than sharper ones, which
// is 2 px of height in the same place.
export function sameLines(expected, actual) {
  const edges = ([left, top, width, height]) => [left, top, left + width, top + height];
  return expected.lines.length === actual.lines.length
    && expected.lines.every((line, i) => {
      const found = edges(actual.lines[i]);
      return edges(line).every((edge, j) => Math.abs(edge - found[j]) <= 1.01);
    })
    && JSON.stringify(expected.size) === JSON.stringify(actual.size);
}

// Whether two painted colours are the same, up to the rounding of a blend: one
// step of 255 between two pages, which one rasterizer draws, and two between a
// page and a canvas. White at 10% over 10,10,10 is 34.5: with software drawing
// CI's page has 33,34,34 and its canvas 35,35,35.
export function sameColour(expected, found, pane) {
  const steps = pane === 'canvas' ? 2 : 1;
  return Array.isArray(expected) && Array.isArray(found) && expected.length === found.length
    && expected.every((level, i) => Math.abs(level - found[i]) <= steps);
}

// What a page needs before it loads, for `canvasPicture`. The page's address
// needs `canvasRenderMode=readable`.
export const CANVAS_PAINT = [CANVAS_BACKDROP, `if (globalThis.GPUDevice) (${trackMessagePaint})()`];

// Runs in the page. A part of the canvas as a PNG in base64, as a screenshot
// gives it, once two reads in a row agree. A screenshot of the canvas itself is
// blank with a software adapter.
export async function canvasPicture({ x, y, width, height }) {
  const start = performance.now();
  let last;
  for (;;) {
    await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    const image = await window.readMessagePaint(x, y, width, height);
    if (last && image.data.every((level, i) => level === last.data[i])) {
      const canvas = new OffscreenCanvas(image.width, image.height);
      canvas.getContext('2d').putImageData(image, 0, 0);
      const bytes = new Uint8Array(await (await canvas.convertToBlob()).arrayBuffer());
      return btoa(Array.from(bytes, byte => String.fromCharCode(byte)).join(''));
    }
    if (performance.now() - start > 60000) throw Error('The canvas keeps changing');
    last = image;
    await new Promise(done => setTimeout(done, 80));
  }
}
