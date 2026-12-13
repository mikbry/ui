import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';

export async function checkParityCanvas({url, send, evaluate, output, verifyAdapter}) {
  const rows = [];
  for (const name of ['dark', 'direct', 'light', 'dark-after-toggle']) {
    const page = new URL(url);
    page.searchParams.set('theme', name === 'light' || name === 'dark-after-toggle' ? 'light' : 'dark');
    page.searchParams.set('checkboxEvidence', '1'); // Observe the actual Wasm device and canvas.
    if (name === 'direct') page.searchParams.set('canvasRenderMode', 'direct');
    await send('Page.navigate', {url: page.href});
    for (let retry = 0;; retry++) {
      const state = await evaluate(`location.href === ${JSON.stringify(page.href)} &&
        document.documentElement.dataset.smoke`);
      if (state === 'pass') break;
      if (state === 'unsupported') {
        assert.fail(await evaluate('document.querySelector("#result").textContent'));
      }
      assert.ok(retry < 400, `${name} did not initialize`);
      await new Promise(resolve => setTimeout(resolve, 50));
    }

    const result = await evaluate(`(async () => {
      const app = await import('./pkg-canvas/shadcn_parity.js');
      if (${name === 'dark-after-toggle'}) {
        window.postMessage({type:'theme', value:'dark'}, '*');
      }
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      return {
        readable: app.debug_uses_readable_srgb(),
        slugBytes: app.debug_last_frame_slug_bytes(),
        evidence: window.__checkboxGpu,
      };
    })()`);
    const {adapters, configurations} = result.evidence;
    const config = configurations.findLast(config => config.canvasId === 'mikui-canvas');
    const adapter = adapters[config?.adapterIndex];
    assert.ok(adapter?.deviceRequested, 'the compositor uses the observed adapter');
    const identity = verifyAdapter(adapter.info);
    assert.match(config.format, /^(bgra|rgba)8unorm$/);
    assert.equal(config.alphaMode ?? 'opaque', 'opaque');
    assert.equal(config.colorSpace ?? 'srgb', 'srgb');
    assert.equal(config.toneMapping?.mode ?? 'standard', 'standard');
    assert.equal(result.readable, name !== 'direct', name);
    assert.ok(result.slugBytes > 0, 'the default pane submits Slug draws');

    const clip = {x: 0, y: 0, width: 450, height: 240, scale: 1};
    const shot = await send('Page.captureScreenshot', {format:'png', clip});
    await writeFile(new URL(`${name}.png`, output), Buffer.from(shot.data, 'base64'));
    const probes = await evaluate(`(async () => {
      const screenshot = new Image();
      screenshot.src = 'data:image/png;base64,${shot.data}';
      await screenshot.decode();
      const sample = document.createElement('canvas').getContext('2d');
      sample.canvas.width = ${clip.width};
      sample.canvas.height = ${clip.height};
      sample.drawImage(screenshot, 0, 0);
      const pixel = (x, y) => [...sample.getImageData(x, y, 1, 1).data];
      // The pane's layout test pins the 196px-tall Card. Its 24px page
      // inset puts y=220 just outside the bottom edge, where the shadow
      // has its strongest coverage and the next row still has its margin.
      return {surface:pixel(440, 220), halo:pixel(216, 220), fill:pixel(216, 210)};
    })()`);
    rows.push({name, readable:result.readable, identity, config, probes});
  }

  const [dark, direct, light, toggled] = rows.map(row => row.probes);
  for (const probe of ['surface', 'halo', 'fill']) {
    assert.equal(dark[probe][3], 255, `${probe} is opaque in the SDR screenshot`);
    assert.deepEqual(toggled[probe], dark[probe], `theme toggle restores ${probe}`);
  }
  assert.ok(Math.abs(dark.surface[0] - 10) <= 1, `dark surface round-trips: ${dark.surface}`);
  assert.ok(Math.abs(dark.fill[0] - 23) <= 2, `dark fill round-trips: ${dark.fill}`);
  assert.ok([0, 1, 2].every(i => dark.surface[i] < dark.halo[i] && dark.halo[i] < dark.fill[i]),
    `dark Card surface < halo < fill: ${JSON.stringify(dark)}`);
  assert.deepEqual(direct.halo, direct.surface, 'the explicit direct path loses the dark halo');
  assert.ok(light.halo[0] < light.surface[0] && light.halo[0] < light.fill[0],
    `light Card retains the dark halo: ${JSON.stringify(light)}`);
  return rows;
}
