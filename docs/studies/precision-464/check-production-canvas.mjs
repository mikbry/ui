import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';

const decode = v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
const encode = v => v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055;
const byte = v => Math.round(v * 255);
const close = (actual, expected, tolerance = 1) =>
  assert.ok(Math.abs(actual - expected) <= tolerance, `expected ${expected}, got ${actual}`);

export async function checkProductionCanvas({url, send, evaluate, output, verifyAdapter}) {
  const rows = [];
  for (const name of ['direct', 'readable', 'no-shadow', 'translucent', 'layer', 'light', 'slug', 'recovered', 'linear8']) {
    // Reuse the earlier study's forced linear8 storage as the comparison
    // case. The production pages never replace textures or render commands.
    const linear8 = name === 'linear8';
    const page = new URL(linear8 ? '/' : url, url);
    page.search = linear8 ? '?mode=linear8&samples=1&theme=dark' : `?case=${name}`;
    const ready = linear8 ? 'window.study' : 'window.production';
    await send('Page.navigate', {url: page.href});
    for (let retry = 0;; retry++) {
      if (await evaluate(`location.search === '${page.search}' && !!${ready}`)) break;
      assert.ok(retry < 400, `${name} did not initialize`);
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    const result = await evaluate(linear8
      ? 'window.study.then(({width, height, adapter}) => ({width, height, identity:adapter}))'
      : ready);
    const adapter = verifyAdapter(result.identity);
    const {width, height} = result;
    assert.equal(width, name === 'recovered' ? 200 : 192);
    assert.equal(height, name === 'recovered' ? 136 : 128);
    if (!linear8) {
      assert.deepEqual(result.errors, [], `${name} WebGPU errors`);
      assert.equal(result.readable, !['direct', 'translucent', 'layer'].includes(name));
    }
    const shot = await send('Page.captureScreenshot', {format:'png', clip:{x:0,y:0,width,height,scale:1}});
    await writeFile(new URL(`${name}.png`, output), Buffer.from(shot.data, 'base64'));
    const probes = await evaluate(`(async () => {
      const screenshot = new Image();
      screenshot.src = 'data:image/png;base64,${shot.data}';
      await screenshot.decode();
      const sample = document.createElement('canvas').getContext('2d');
      sample.canvas.width = ${width};
      sample.canvas.height = ${height};
      sample.drawImage(screenshot, 0, 0);
      const pixel = (x, y) => [...sample.getImageData(x, y, 1, 1).data];
      const text = sample.getImageData(136, 24, 52, 24).data;
      const surface = pixel(8, 8);
      return {
        surface, halo: pixel(72, 88), fill: pixel(72, 72),
        black10: pixel(24, 112), white50: pixel(56, 112), gray50: pixel(88, 112),
        layer: pixel(152, 88),
        textPixels: text.filter((v, i) => i % 4 === 0 && Math.abs(v - surface[0]) > 50).length,
      };
    })()`);
    if (!linear8) assert.ok(probes.textPixels > 10, `${name} must paint text`);
    assert.equal(probes.surface[3], 255, `${name} uses the opaque canvas compositor`);
    close(probes.gray50[0], byte(0.5)); // A missing or double OETF fails this control.
    rows.push({name, ...result, adapter, probes});
  }

  const row = name => rows.find(candidate => candidate.name === name);
  // Bitmap text can still use Slug component chrome in the same scene.
  assert.ok(row('slug').slugBytes > row('readable').slugBytes,
    'Slug text adds uploads beyond component chrome');
  const probes = name => row(name).probes;
  const dark = probes('readable');
  close(dark.surface[0], byte(0.0394));
  close(dark.fill[0], byte(0.0905), 2);
  assert.ok(dark.surface[0] < dark.halo[0] && dark.halo[0] < dark.fill[0], 'surface < halo < fill');
  close(dark.white50[0], byte(encode(0.5 + 0.5 * decode(0.0394))));
  assert.ok(dark.black10[0] < dark.surface[0], 'near-black darkening survives storage');
  assert.deepEqual(probes('no-shadow').halo, dark.surface, 'the halo comes from Card elevation');
  const linear8 = probes('linear8');
  assert.deepEqual(linear8.halo, linear8.surface, 'linear8 quantizes away the halo');
  assert.ok(linear8.surface[0] < linear8.fill[0]);
  assert.ok(dark.surface[0] < linear8.surface[0], 'readable sRGB also retains the original surface tone');
  for (const name of ['direct', 'translucent', 'layer']) {
    const fallback = probes(name);
    assert.deepEqual(fallback.halo, fallback.surface, `${name} retains the legacy halo`);
    close(fallback.white50[0], byte(0.5 + 0.5 * 0.0394));
  }
  assert.deepEqual(probes('layer').layer, probes('layer').surface, 'zero-opacity red is invisible');
  const light = probes('light');
  assert.ok(light.halo[0] < light.surface[0] && light.halo[0] < light.fill[0], 'light shadow stays dark');
  for (const name of ['slug', 'recovered']) {
    for (const key of ['surface', 'halo', 'fill', 'black10', 'white50', 'gray50']) {
      assert.deepEqual(probes(name)[key], dark[key], `${name} reproduces ${key}`);
    }
  }
  return rows;
}
