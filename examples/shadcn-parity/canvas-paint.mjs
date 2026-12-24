// Runs in the isolated browser test page. The canvas can be blank after
// presentation on software adapters. Read the actual sRGB color attachment
// that feeds the present pass instead. Resizing replaces that texture.
export function trackMessagePaint() {
  const create = GPUDevice.prototype.createTexture;
  let target;
  GPUDevice.prototype.createTexture = function(descriptor) {
    if (descriptor.label !== 'mikui-web readable sRGB attachment') return create.call(this, descriptor);
    const texture = create.call(this, {...descriptor, usage: descriptor.usage | GPUTextureUsage.COPY_SRC});
    target = {device: this, texture};
    return texture;
  };

  /** Resolves once everything submitted so far is drawn. */
  window.messagePaintDone = () => target?.device.queue.onSubmittedWorkDone();

  window.readMessagePaint = async (x, y, width, height) => {
    const api = await import('./pkg-canvas/shadcn_parity.js');
    const canvas = document.querySelector('canvas');
    if (!api.debug_uses_readable_srgb()) throw Error('Canvas is not rendering in readable sRGB mode');
    if (!target) throw Error('No sRGB attachment captured for canvas ' + [canvas.width, canvas.height]);
    const {device, texture} = target;
    if (texture.format !== 'rgba8unorm-srgb' || texture.width !== canvas.width || texture.height !== canvas.height)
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
        new Promise((_, reject) => {
          timer = setTimeout(() => reject(Error('Timed out reading the canvas texture')), 15000);
        }),
      ]);
      const mapped = new Uint8Array(buffer.getMappedRange());
      const image = new ImageData(w, h);
      for (let row = 0; row < h; row++) {
        const offset = row * bytesPerRow;
        image.data.set(mapped.subarray(offset, offset + w * 4), row * w * 4);
      }
      return image;
    } finally {
      clearTimeout(timer);
      buffer.destroy();
    }
  };
}
