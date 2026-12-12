// Test-only WebGPU interception. The WASM calls the real canvas::mount host.
// Every changed descriptor is recorded. No production config/API is added.
import init, { mount } from '/pkg/precision_canvas.js';
const query = new URLSearchParams(location.search);
const mode = query.get('mode') ?? 'direct';
const samples = Number(query.get('samples') ?? 1);
const dark = query.get('theme') !== 'light';
const experimental = mode !== 'direct';
const transparent = query.get('alpha') === 'transparent';
const opaquePresent = query.get('negative') === 'opaque-present';
const storage = mode === 'linear8' ? 'rgba8unorm' : 'rgba8unorm-srgb';
const srgbView = mode === 'srgb-view' || mode === 'double-encode';
const encode = mode === 'missing-encode' || mode === 'srgb-view' ? 0 : 1;
const trace = [], errors = [], timings = [];
const record = (op, data) => trace.push({ op, ...data });
let device, queue, context, surfaceFormat, destination, source, msaa, latest;
let presentPipeline, presentGroup, flags, adapterInfo, sourceSize;
let witnessPipeline, witnessVertices;
const limits = value => Object.fromEntries(Object.getOwnPropertyNames(Object.getPrototypeOf(value)).filter(k => typeof value[k] === 'number').map(k => [k, value[k]]));
const sourceViews = new WeakSet();
const original = (object, method) => object[method].bind(object);
const decode = c => c <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4;
const requestAdapter = original(navigator.gpu, 'requestAdapter');
navigator.gpu.requestAdapter = async options => {
  const adapter = await requestAdapter(options);
  if (!adapter) throw Error('No adapter: browser evidence is required');
  adapterInfo = { ...Object.fromEntries(['vendor','architecture','device','description','isFallbackAdapter'].map(k => [k, adapter.info[k]])), features: [...adapter.features].sort(), limits: limits(adapter.limits), requestOptions: options };
  window.adapterEvidence = adapterInfo;
  const requestDevice = original(adapter, 'requestDevice');
  adapter.requestDevice = async descriptor => {
    device = await requestDevice(descriptor); queue = device.queue;
    adapterInfo.deviceCapabilities = { features: [...device.features].sort(), limits: limits(device.limits), requested: descriptor };
    device.addEventListener('uncapturederror', e => errors.push(e.error.message));
    device.lost.then(info => errors.push(`device lost: ${info.reason}: ${info.message}`));
    installDevice();
    return device;
  };
  return adapter;
};
const createTexture = (...args) => raw.createTexture(...args);
const raw = {};
function installDevice() {
  for (const name of ['createTexture','createRenderPipeline','createCommandEncoder','createBindGroup','createShaderModule','createBuffer']) raw[name] = original(device, name);
  device.createTexture = d => {
    record('createTexture', { label: d.label, format: d.format, size: d.size, sampleCount: d.sampleCount ?? 1, usage: d.usage, viewFormats: d.viewFormats ?? [] });
    return raw.createTexture(d);
  };
  device.createRenderPipeline = d => {
    const authored = { format: d.fragment?.targets?.[0]?.format, entry: d.fragment?.entryPoint, samples: d.multisample?.count ?? 1 };
    if (experimental && authored.format === surfaceFormat) {
      d = { ...d, fragment: { ...d.fragment, entryPoint: d.fragment.entryPoint.replace('_encode_srgb', ''), targets: d.fragment.targets.map(t => ({ ...t, format: storage })) }, multisample: { ...d.multisample, count: samples } };
    }
    record('createRenderPipeline', { label: d.label, authored, actual: { format: d.fragment?.targets?.[0]?.format, entry: d.fragment?.entryPoint, samples: d.multisample?.count ?? 1 } });
    return raw.createRenderPipeline(d);
  };
  device.createCommandEncoder = d => wrapEncoder(raw.createCommandEncoder(d), d);
  const submit = original(queue, 'submit');
  queue.submit = buffers => {
    const started = performance.now();
    const encoder = raw.createCommandEncoder({ label: '#464 capture/present' });
    const witness = encoder.beginRenderPass({ label:'#464 geometric coverage witness',colorAttachments:[{view:experimental ? (msaa ?? source).createView() : destination.createView(),...(msaa ? {resolveTarget:source.createView()} : {}),loadOp:'load',storeOp:'store'}] });
    witness.setPipeline(witnessPipeline); witness.setVertexBuffer(0,witnessVertices); witness.draw(3); witness.end();
    record('witness', { samples:experimental?samples:1, resolve:!!msaa, format:experimental?storage:surfaceFormat, entry:experimental?'fs_ui_triangles':'fs_ui_triangles_encode_srgb', encoder:'#464 capture/present' });
    if (experimental) {
      const pass = encoder.beginRenderPass({ label: transparent ? '#464 transparent present' : '#464 opaque present', colorAttachments: [{ view: destination.createView({ format: srgbView ? `${surfaceFormat}-srgb` : surfaceFormat }), loadOp: 'clear', storeOp: 'store', clearValue: [0,0,0,1] }] });
      pass.setPipeline(presentPipeline); pass.setBindGroup(0, presentGroup); pass.draw(3); pass.end();
      record('present', { sourceTexture: storage, sampledView: storage, destinationTexture: surfaceFormat, destinationView: srgbView ? `${surfaceFormat}-srgb` : surfaceFormat, encode_srgb: encode, transparent: transparent && !opaquePresent ? 1 : 0, encoder: '#464 capture/present' });
    }
    // Both raw storage and the real canvas texture are copied before expiry.
    const width = destination.width, height = destination.height;
    const bytesPerRow = Math.ceil(width * 4 / 256) * 256;
    const reads = [experimental ? source : destination, destination].map(texture => {
      const buffer = raw.createBuffer({ size: bytesPerRow * height, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
      encoder.copyTextureToBuffer({ texture }, { buffer, bytesPerRow }, [width, height]);
      return buffer;
    });
    if (latest) latest.reads.forEach(b => b.destroy());
    latest = { reads, width, height, bytesPerRow };
    const prepared = performance.now();
    submit([...buffers, encoder.finish()]);
    const submitted = performance.now();
    const timing = { capturePresentEncodeCpuMs: prepared - started, submitCpuMs: submitted - prepared };
    timings.push(timing);
    timing.completion = queue.onSubmittedWorkDone().then(() => { timing.submitToDoneMs = performance.now() - submitted; });
    record('submit', { commandBuffers: buffers.length + 1, productionBuffers: buffers.length, captureCopies: 2 });
  };
}
function wrapEncoder(encoder, descriptor) {
  record('createCommandEncoder', { label: descriptor?.label });
  const begin = original(encoder, 'beginRenderPass');
  encoder.beginRenderPass = d => {
    d = { ...d, colorAttachments: [...d.colorAttachments].map(a => {
      if (!a) return a;
      if (experimental && sourceViews.has(a.view)) {
        a = { ...a, view: msaa?.createView() ?? a.view, ...(msaa ? { resolveTarget: source.createView() } : {}) };
        if (a.loadOp === 'clear') {
          const c = a.clearValue;
          // Bound this experiment to opaque source storage, like #744. The
          // shipped dark surface clear has alpha .9 even on an opaque canvas;
          // direct mode preserves and measures that fact without modification.
          record('experimentalClear', { authored:c, alpha:transparent?0:1, rgbConversion:transparent?'transparent zero':'sRGB to linear' });
          a.clearValue = transparent ? [0,0,0,0] : Array.isArray(c) ? [decode(c[0]),decode(c[1]),decode(c[2]),1] : { r:decode(c.r),g:decode(c.g),b:decode(c.b),a:1 };
        }
      }
      record('colorAttachment', { encoder: descriptor?.label, pass: d.label, loadOp: a.loadOp, storeOp: a.storeOp, clearValue: a.clearValue, resolve: !!a.resolveTarget, actualFormat: experimental ? storage : surfaceFormat, samples: experimental ? samples : 1 });
      return a;
    }) };
    return begin(d);
  };
  return encoder;
}
const getContext = HTMLCanvasElement.prototype.getContext;
HTMLCanvasElement.prototype.getContext = function(kind, ...args) {
  const result = getContext.call(this, kind, ...args);
  if (kind !== 'webgpu') return result;
  context = result;
  const configure = original(context, 'configure');
  context.configure = d => {
    surfaceFormat = d.format;
    const actual = { ...d, ...(transparent ? {alphaMode:'premultiplied'} : {}), usage: (d.usage ?? GPUTextureUsage.RENDER_ATTACHMENT) | GPUTextureUsage.COPY_SRC, viewFormats: srgbView ? [`${d.format}-srgb`] : (d.viewFormats ?? []) };
    record('configure', { authored: { format: d.format, usage: d.usage, alphaMode: d.alphaMode, viewFormats: d.viewFormats ?? [], colorSpace: d.colorSpace ?? 'srgb' }, actual: { format: actual.format, usage: actual.usage, alphaMode: actual.alphaMode, viewFormats: actual.viewFormats, colorSpace: actual.colorSpace ?? 'srgb' } });
    configure(actual);
  };
  const current = original(context, 'getCurrentTexture');
  context.getCurrentTexture = () => {
    destination = current();
    record('getCurrentTexture', { format: destination.format, width: destination.width, height: destination.height, sampleCount: destination.sampleCount });
    const destinationView = original(destination, 'createView');
    destination.createView = d => {
      record('createView', { texture:'canvas', textureFormat:destination.format, viewFormat:d?.format ?? destination.format });
      return destinationView(d);
    };
    if (!experimental) return destination;
    const size = [destination.width, destination.height];
    if (String(sourceSize) !== String(size)) {
      source?.destroy(); msaa?.destroy();
      sourceSize = size;
      source = device.createTexture({ label:'#464 resolved source', size, format:storage, usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_SRC });
      msaa = samples === 4 ? device.createTexture({ label:'#464 persistent MSAA', size, sampleCount:samples, format:storage, usage:GPUTextureUsage.RENDER_ATTACHMENT }) : null;
      const view = source.createView();
      presentGroup = device.createBindGroup({ layout: presentPipeline.getBindGroupLayout(0), entries: [{ binding:0,resource:view },{ binding:1,resource:device.createSampler() },{ binding:2,resource:{buffer:flags} }] });
      record('sourceViews', { attachment:storage, resolve: samples === 4 ? storage : null, sampled:storage, size });
    }
    const createView = original(source, 'createView');
    source.createView = d => {
      record('createView', { texture:'resolved source', textureFormat:storage, authoredFormat:d?.format, viewFormat:storage });
      const view = createView({...d,format:storage}); sourceViews.add(view); return view;
    };
    return source;
  };
  return context;
};

window.study = (async () => {
  await init();
  // Present resources must exist before mount's synchronous first draw. The
  // host's device promise is the only asynchronous seam being extended here.
  const adapterRequest = navigator.gpu.requestAdapter;
  navigator.gpu.requestAdapter = async (...args) => {
    const adapter = await adapterRequest(...args);
    const deviceRequest = adapter.requestDevice;
    adapter.requestDevice = async (...args) => {
      const result = await deviceRequest(...args);
      const format = navigator.gpu.getPreferredCanvasFormat();
      const ui = raw.createShaderModule({code:await (await fetch('/ui.wgsl')).text()});
      let offset=0;
      const attributes=['float32x3','float32x4','float32x2','float32x2','float32x4','float32','float32x4','float32','float32'].map((format,shaderLocation)=>{const a={format,shaderLocation,offset};offset+=4*(Number(format.split('x')[1])||1);return a;});
      witnessPipeline=raw.createRenderPipeline({layout:'auto',vertex:{module:ui,entryPoint:'vs_ui_triangles',buffers:[{arrayStride:88,attributes}]},fragment:{module:ui,entryPoint:experimental?'fs_ui_triangles':'fs_ui_triangles_encode_srgb',targets:[{format:experimental?storage:format,blend:{color:{srcFactor:'src-alpha',dstFactor:'one-minus-src-alpha'},alpha:{srcFactor:'one',dstFactor:'one-minus-src-alpha'}}}]},multisample:{count:experimental?samples:1}});
      const values=[];
      const ink=transparent?decode(.25):dark?1:0;
      for(const [x,y] of [[144,16],[183.4,16],[144,55.4]]) values.push(x/96-1,1-y/64,0,ink,ink,ink,.5,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1);
      witnessVertices=raw.createBuffer({size:values.length*4,usage:GPUBufferUsage.VERTEX|GPUBufferUsage.COPY_DST});
      queue.writeBuffer(witnessVertices,0,new Float32Array(values));
      if (experimental) {
        const module = raw.createShaderModule({ code:await (await fetch('/present.wgsl')).text() });
        presentPipeline = raw.createRenderPipeline({ layout:'auto', vertex:{module,entryPoint:'vs_present'},fragment:{module,entryPoint:'fs_present',targets:[{format:srgbView ? `${format}-srgb` : format}]} });
        flags = raw.createBuffer({size:16,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST});
        queue.writeBuffer(flags,0,new Uint32Array([encode,transparent && !opaquePresent ? 1 : 0,0,0]));
      }
      return result;
    };
    return adapter;
  };
  await mount(document.querySelector('canvas'), dark);
  await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  await queue.onSubmittedWorkDone();
  await Promise.all(timings.map(t => t.completion));
  const { reads, width, height, bytesPerRow } = latest;
  const images = [];
  for (const [index, buffer] of reads.entries()) {
    await buffer.mapAsync(GPUMapMode.READ);
    const mapped = new Uint8Array(buffer.getMappedRange());
    const bytes = [];
    for (let y=0;y<height;y++) bytes.push(...mapped.slice(y*bytesPerRow,y*bytesPerRow+width*4));
    // Normalize BGRA copies only; never apply a CPU color conversion.
    if ((index === 1 || !experimental) && surfaceFormat.startsWith('bgra')) for(let i=0;i<bytes.length;i+=4) [bytes[i],bytes[i+2]]=[bytes[i+2],bytes[i]];
    images.push(bytes); buffer.unmap(); buffer.destroy();
  }
  if(errors.length) throw Error(errors.join('\n'));
  return { mode, samples, dark, transparent, opaquePresent, width, height, adapter:adapterInfo, userAgent:navigator.userAgent, dpr:devicePixelRatio, timestampQueryEnabled:device.features.has('timestamp-query'), trace, timings:timings.map(({completion,...t})=>t), raw:images[0], display:images[1] };
})();
window.study.catch(() => {});
