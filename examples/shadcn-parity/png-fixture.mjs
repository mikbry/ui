// #276: test-only fixtures for command-level regressions: real RGB/RGBA PNG bytes and a
// capture manifest that passes structural validation, so the CLI's own --verify can be driven.
import { deflateSync } from 'node:zlib';
import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

const table = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
const crc = (buf) => {
  let c = 0xffffffff;
  for (const b of buf) c = table[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
export const chunk = (type, data) => {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, 'latin1');
  const tail = Buffer.alloc(4);
  tail.writeUInt32BE(crc(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, tail]);
};
/** A real non-interlaced 8-bit RGB (`channels: 3`) or RGBA (`4`) PNG; `plte` is an optional raw PLTE payload. */
export function makePng(width, height, { channels = 3, plte = null } = {}) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = channels === 4 ? 6 : 2;
  const row = Buffer.concat([Buffer.from([0]), Buffer.alloc(width * channels, 255)]);
  const raw = Buffer.concat(Array.from({ length: height }, () => row));
  const parts = [chunk('IHDR', ihdr)];
  if (plte) parts.push(chunk('PLTE', plte));
  parts.push(chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0)));
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), ...parts]);
}
const sha = (b) => createHash('sha256').update(b).digest('hex');

export const observation = (family, faceFamily, over = {}) => ({
  ready: true,
  viewport: { width: 1280, height: 420, dpr: 1 },
  group: { x: 24, y: 48, width: 320, height: 36 },
  direction: { group: 'ltr', editor: 'ltr' },
  placement: { startBeforeEnd: true },
  focus: { withinGroup: false, editorFocused: false, active: 'BODY' },
  editorFamily: family,
  fonts: { declared: family, override: faceFamily, faces: [{ family: faceFamily, weight: '400', status: 'loaded' }] },
  ...over,
});

/**
 * Writes one capture pair (PNG files + manifest) into `dir` and returns the manifest path.
 * `shadcn`/`mikui` are `[computed family, loaded face family]`; `png.plte` plants a PLTE chunk;
 * `manifest` overrides top-level fields (e.g. `invocationId`, `reference`, `font`).
 */
export function writeCaptureSet(dir, { shadcn = ['Lato, sans-serif', 'Lato'], mikui = ['Lato, sans-serif', 'Lato'], png = {}, manifest = {} } = {}) {
  const shadcnPng = makePng(1280, 420, png);
  const mikuiPng = makePng(1280, 420);
  writeFileSync(join(dir, 'input-group-shadcn-light-desktop-idle.png'), shadcnPng);
  writeFileSync(join(dir, 'input-group-mikui-light-desktop-idle.png'), mikuiPng);
  const body = {
    schema: 'mikui-parity-captures/1',
    invocationId: '0b2f6c1e-5d3a-4c8e-9a1f-7e6d5c4b3a29',
    component: 'input-group',
    candidate: null,
    pairs: [{
      theme: 'light', viewport: { name: 'desktop', width: 1280, height: 420, scale: 1 }, state: 'idle', direction: 'ltr', groupWidth: null,
      shadcn: 'input-group-shadcn-light-desktop-idle.png', mikui: 'input-group-mikui-light-desktop-idle.png',
      sha256: { shadcn: sha(shadcnPng), mikui: sha(mikuiPng) },
      observed: { shadcn: observation(...shadcn), mikui: observation(...mikui) },
    }],
    ...manifest,
  };
  const path = join(dir, 'input-group-captures.json');
  writeFileSync(path, JSON.stringify(body, null, 2));
  return path;
}
