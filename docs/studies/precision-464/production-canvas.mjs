import init, { mount_production } from '/pkg/precision_canvas.js';

// Observe the actual device selected by the production mount and report GPU
// errors. Forward all descriptors unchanged and leave rendering to Rust.
const errors = [];
let identity;
if (navigator.gpu) {
  const requestAdapter = navigator.gpu.requestAdapter.bind(navigator.gpu);
  navigator.gpu.requestAdapter = async options => {
    const adapter = await requestAdapter(options);
    if (!adapter) return null;
    const {vendor, architecture, device, description, isFallbackAdapter} = adapter.info;
    identity = {vendor, architecture, device, description, isFallbackAdapter};
    const requestDevice = adapter.requestDevice.bind(adapter);
    adapter.requestDevice = async descriptor => {
      const device = await requestDevice(descriptor);
      device.addEventListener('uncapturederror', event => errors.push(event.error.message));
      device.lost.then(info => errors.push(info.message));
      return device;
    };
    return adapter;
  };
}

const canvas = document.querySelector('#gpu');
const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
const painted = async () => { await frame(); await frame(); };
window.production = (async () => {
  await init();
  const test = new URLSearchParams(location.search).get('case');
  const app = await mount_production(canvas, test !== 'direct', test !== 'no-shadow', test === 'layer', test === 'slug');
  if (test === 'light') app.set_theme(false, true);
  if (test === 'translucent' || test === 'recovered') {
    app.set_theme(true, false);
    await painted();
    if (app.uses_readable_srgb()) throw Error('A translucent surface must use direct mode');
  }
  if (test === 'recovered') {
    canvas.style.width = '200px';
    canvas.style.height = '136px';
    await painted();
    app.set_theme(true, true);
  }
  await painted();
  return {identity, errors, readable: app.uses_readable_srgb(), slugBytes: app.slug_bytes(), width: canvas.width, height: canvas.height};
})();
