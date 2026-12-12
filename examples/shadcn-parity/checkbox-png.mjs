import assert from 'node:assert/strict';
import { inflateSync } from 'node:zlib';

// Small, deliberately narrow decoder for our browser Canvas.toDataURL
// filmstrips: noninterlaced 8-bit RGBA PNG. No browser/GPU or npm dependency
// is needed to independently recheck the retained screenshot geometry in CI.
export function decodeFilmstrip(bytes) {
  assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
  let width, height;
  const chunks = [];
  for (let offset = 8; offset < bytes.length;) {
    const length = bytes.readUInt32BE(offset);
    const type = bytes.toString('ascii', offset + 4, offset + 8);
    const data = bytes.subarray(offset + 8, offset + 8 + length);
    assert.equal(data.length, length);
    if (type === 'IHDR') {
      width = data.readUInt32BE(0); height = data.readUInt32BE(4);
      assert.deepEqual([...data.subarray(8)], [8, 6, 0, 0, 0]);
    }
    if (type === 'IDAT') chunks.push(data);
    offset += length + 12;
  }
  assert.equal(width, 1260); assert.equal(height, 120);
  const stride = width * 4;
  const filtered = inflateSync(Buffer.concat(chunks));
  assert.equal(filtered.length, (stride + 1) * height);
  const pixels = Buffer.alloc(stride * height);
  const paeth = (a, b, c) => {
    const p = a + b - c, da = Math.abs(p-a), db = Math.abs(p-b), dc = Math.abs(p-c);
    return da <= db && da <= dc ? a : db <= dc ? b : c;
  };
  for (let y = 0; y < height; y++) {
    const filter = filtered[y * (stride + 1)];
    assert(filter <= 4, 'known PNG row filter');
    for (let x = 0; x < stride; x++) {
      const i = y * stride + x;
      const a = x >= 4 ? pixels[i-4] : 0;
      const b = y ? pixels[i-stride] : 0;
      const c = y && x >= 4 ? pixels[i-stride-4] : 0;
      const predictor = [0, a, b, Math.floor((a+b)/2), paeth(a, b, c)][filter];
      pixels[i] = (filtered[y * (stride + 1) + 1 + x] + predictor) & 255;
    }
  }
  return index => {
    const crop = [];
    for (let y = 0; y < 40; y++) for (let x = 0; x < 40; x++) {
      const i = (2 * y * width + index * 140 + 30 + 2 * x) * 4;
      const pixel = pixels.subarray(i, i + 4);
      for (const delta of [4, stride, stride + 4])
        assert.deepEqual(pixels.subarray(i + delta, i + delta + 4), pixel, '2x nearest-neighbor filmstrip');
      crop.push(...pixel);
    }
    return crop;
  };
}
