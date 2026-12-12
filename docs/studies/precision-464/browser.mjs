// Real WebGPU shader readbacks plus DOM strips captured by run-browser.mjs.
// No WASM/example build needed. Does not exercise the AppTree or full canvas.
import { cases, surface, card, decode } from './model.mjs';

window.study = (async () => {
  for (const c of cases) {
    const row = document.createElement('div');
    row.className = 'row';
    row.style.background = `color(srgb ${surface} ${surface} ${surface})`;
    for (const [kind, value, alpha] of [['overlay', c.color, c.alpha], ['card', card, .92]]) {
      const el = document.createElement('div');
      el.className = kind;
      el.style.background = `color(srgb ${value} ${value} ${value} / ${alpha})`;
      row.append(el);
    }
    document.body.append(row);
  }
  const adapter = await navigator.gpu?.requestAdapter();
  if (!adapter) throw new Error('No WebGPU adapter; no results may be reported as measured');
  const device = await adapter.requestDevice();
  const errors = [];
  device.addEventListener('uncapturederror', e => errors.push(e.error.message));
  const ui = device.createShaderModule({ code: await (await fetch('/ui.wgsl')).text() });
  const present = device.createShaderModule({ code: await (await fetch('/present.wgsl')).text() });
  const formats = ['float32x3', 'float32x4', 'float32x2', 'float32x2', 'float32x4', 'float32', 'float32x4', 'float32', 'float32'];
  let offset = 0;
  const attributes = formats.map((format, shaderLocation) => {
    const attr = { format, shaderLocation, offset };
    offset += 4 * (Number(format.split('x')[1]) || 1);
    return attr;
  });
  const layout = { arrayStride: offset, attributes };
  const blend = { color: { srcFactor: 'src-alpha', dstFactor: 'one-minus-src-alpha' }, alpha: { srcFactor: 'one', dstFactor: 'one-minus-src-alpha' } };
  const results = [];
  for (const sampleCount of [1, 4]) {
    for (const [format, direct] of [['rgba8unorm', false], ['rgba8unorm-srgb', false], ['rgba16float', false], ['rgba8unorm', true]]) {
      const pipeline = device.createRenderPipeline({
        layout: 'auto', vertex: { module: ui, entryPoint: 'vs_ui_triangles', buffers: [layout] },
        fragment: { module: ui, entryPoint: direct ? 'fs_ui_triangles_encode_srgb' : 'fs_ui_triangles', targets: [{ format, blend }] },
        multisample: { count: sampleCount },
      });
      const presentPipeline = device.createRenderPipeline({ layout: 'auto', vertex: { module: present, entryPoint: 'vs_present' }, fragment: { module: present, entryPoint: 'fs_present', targets: [{ format: 'rgba8unorm' }] } });
      for (const c of cases) {
        device.pushErrorScope('validation');
        const source = device.createTexture({ size: [48, 16], format, usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING });
        const msaa = sampleCount === 4 ? device.createTexture({ size: [48, 16], format, sampleCount, usage: GPUTextureUsage.RENDER_ATTACHMENT }) : null;
        const output = device.createTexture({ size: [48, 16], format: 'rgba8unorm', usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC });
        const values = [];
        const quad = (left, right, value, alpha) => {
          for (const [x, y] of [[left, 0], [right, 0], [left, 16], [right, 0], [right, 16], [left, 16]]) {
            // Same GuiVertex layout as gui_vertices; aa_mode=0, opacity=1.
            values.push(x / 24 - 1, 1 - y / 8, 0, decode(value), decode(value), decode(value), alpha,
              0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1);
          }
        };
        quad(16, 48, c.color, c.alpha);
        quad(32, 48, card, .92);
        const vertices = device.createBuffer({ size: values.length * 4, usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST });
        device.queue.writeBuffer(vertices, 0, new Float32Array(values));
        const flags = device.createBuffer({ size: 16, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
        device.queue.writeBuffer(flags, 0, new Uint32Array([direct ? 0 : 1, 0, 0, 0]));
        const group = device.createBindGroup({ layout: presentPipeline.getBindGroupLayout(0), entries: [
          { binding: 0, resource: source.createView() }, { binding: 1, resource: device.createSampler() }, { binding: 2, resource: { buffer: flags } },
        ] });
        const read = device.createBuffer({ size: 256 * 16, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
        const encoder = device.createCommandEncoder();
        const bg = direct ? surface : decode(surface);
        const pass = encoder.beginRenderPass({ colorAttachments: [{ view: (msaa ?? source).createView(), ...(msaa ? { resolveTarget: source.createView() } : {}), clearValue: [bg, bg, bg, 1], loadOp: 'clear', storeOp: 'store' }] });
        pass.setPipeline(pipeline); pass.setVertexBuffer(0, vertices); pass.draw(12); pass.end();
        const out = encoder.beginRenderPass({ colorAttachments: [{ view: output.createView(), loadOp: 'clear', storeOp: 'store', clearValue: [0, 0, 0, 1] }] });
        out.setPipeline(presentPipeline); out.setBindGroup(0, group); out.draw(3); out.end();
        encoder.copyTextureToBuffer({ texture: output }, { buffer: read, bytesPerRow: 256 }, [48, 16]);
        device.queue.submit([encoder.finish()]);
        await read.mapAsync(GPUMapMode.READ);
        const bytes = new Uint8Array(read.getMappedRange());
        const pixels = [8, 24, 40].map(x => Array.from(bytes.slice(8 * 256 + x * 4, 8 * 256 + x * 4 + 4)));
        read.unmap();
        const error = await device.popErrorScope();
        if (error) throw error;
        results.push({ format, direct, sampleCount, name: c.name, pixels });
        for (const resource of [source, msaa, output, vertices, flags, read]) resource?.destroy();
      }
    }
  }
  if (errors.length) throw new Error(errors.join('\n'));
  return { adapter: { vendor: adapter.info.vendor, architecture: adapter.info.architecture, device: adapter.info.device, description: adapter.info.description }, userAgent: navigator.userAgent, dpr: devicePixelRatio, results };
})();
// CDP awaits this promise and reports a hard failure; no blank-page success.
window.study.catch(() => {});
