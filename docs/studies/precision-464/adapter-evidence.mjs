// Fail closed: a Mac user agent or a requested Metal flag is not GPU evidence.
export function classifyAdapter(adapter, gpu) {
  const identity = [adapter.vendor, adapter.architecture, adapter.device, adapter.description].join(' ');
  const renderer = String(gpu?.auxAttributes?.glRenderer ?? '');
  const software = /swiftshader|llvmpipe|lavapipe|software/i.test(`${identity} ${renderer}`);
  const appleDevice = gpu?.devices?.some(d => d.vendorId === 0x106b || /apple/i.test(`${d.vendorString} ${d.deviceString}`));
  const appleMetal = adapter.isFallbackAdapter === false && /apple/i.test(adapter.vendor) &&
    appleDevice && /^metal-\d+$/i.test(adapter.architecture) && /metal/i.test(renderer) && !software;
  return {
    classification: software || adapter.isFallbackAdapter === true ? 'software' : appleMetal ? 'apple-metal-hardware' : 'unverified',
    renderer,
    accepted: !!appleMetal,
  };
}

export function requireAppleMetal(adapter, gpu) {
  const evidence = classifyAdapter(adapter, gpu);
  if (!evidence.accepted) throw Error(`Apple Metal hardware required: ${JSON.stringify({ ...evidence, adapter, gpu })}`);
  return evidence;
}
