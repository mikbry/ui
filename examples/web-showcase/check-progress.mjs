// Run with the grouped Chrome harness via check-resizable.mjs --progress.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkProgress({ send, evaluate, origin, target }) {
  const motion = value => send('Emulation.setEmulatedMedia', {
    features: [{ name: 'prefers-reduced-motion', value }],
  });
  await motion('reduce');
  await send('Page.navigate', { url: origin });
  const deadline = Date.now() + 8000;
  while (!await evaluate('document.querySelector("progress") !== null')) {
    assert(Date.now() < deadline, 'Progress did not mount');
    await delay(50);
  }
  await evaluate(`
    window.bars = Array.from(document.querySelectorAll('progress'));
    bars[1].scrollIntoView({ block: 'center', behavior: 'instant' });
    window.trustedClicks = 0;
    for (const bar of bars) bar.onclick = e => { if (e.isTrusted) trustedClicks++; };
  `);
  assert.deepEqual(await evaluate(`bars.map(p => [
    p.getAttribute('aria-label'), p.max, p.getAttribute('value'), p.position,
    p.matches(':indeterminate'), p.hasAttribute('tabindex'), getComputedStyle(p).opacity,
    p.getAnimations().length
  ])`), [
    ['Upload', 5, '3', 0.6, false, false, '1', 0],
    ['Processing', 5, null, -1, true, false, '1', 0],
    ['Download', 5, '2', 0.4, false, false, '0.5', 0],
  ]);
  const { nodes } = await send('Accessibility.getFullAXTree');
  const statuses = nodes.filter(n => n.role.value === 'progressbar');
  assert.deepEqual(statuses.map(n => [n.name.value, n.value?.value,
    n.properties.some(p => p.name === 'disabled' && p.value.value)]), [
    ['Upload', 3, false], ['Processing', undefined, false], ['Download', 2, true],
  ]);

  // Read actual compositor pixels. Sampling the native pseudo-element CSS
  // alone cannot establish whether the user agent painted over the track.
  await evaluate('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))');
  const { data } = await send('Page.captureScreenshot', { format: 'png' });
  await writeFile(`${target}/progress.png`, Buffer.from(data, 'base64'));
  const samples = await evaluate(`(async () => {
    const image = new Image();
    image.src = 'data:image/png;base64,${data}';
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = image.width;
    canvas.height = image.height;
    const ctx = canvas.getContext('2d');
    ctx.drawImage(image, 0, 0);
    return bars.map(p => {
      const { x, y, width, height } = p.getBoundingClientRect();
      return [0.1, 0.35, 0.45, 0.55, 0.65, 0.9].map(f =>
        ctx.getImageData(x + width * f, y + height / 2, 1, 1).data[0]);
    });
  })()`);
  const contrast = Math.abs(samples[0][0] - samples[0][5]);
  assert(contrast > 40, JSON.stringify(samples));
  assert.deepEqual(samples.map(row => row.map(c => Math.abs(c - row[5]) > 20)), [
    [true, true, true, true, false, false],
    [false, true, true, true, true, false],
    [true, true, false, false, false, false],
  ]);
  for (const point of await evaluate(`bars.map(p => {
    const {x, y, width, height} = p.getBoundingClientRect();
    return {x: x + width / 2, y: y + height / 2};
  })`)) {
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', { ...point, type, button: 'left', clickCount: 1 });
    }
    assert(!await evaluate('bars.includes(document.activeElement)'));
  }
  assert.equal(await evaluate('trustedClicks'), 3);
  assert.deepEqual(await evaluate('bars.map(p => p.position)'), [0.6, -1, 0.4]);
  await evaluate(`
    window.before = document.createElement('button');
    window.after = document.createElement('button');
    bars[0].before(before);
    bars.at(-1).after(after);
    before.focus();
  `);
  for (const modifiers of [0, 8]) {
    for (const type of ['keyDown', 'keyUp']) {
      await send('Input.dispatchKeyEvent', {
        type, key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9, modifiers,
      });
    }
    assert(await evaluate(`document.activeElement === ${modifiers ? 'before' : 'after'}`));
  }
  await motion('no-preference');
  assert.deepEqual(await evaluate('bars.map(p => p.getAnimations().length)'), [0, 1, 0]);
  await motion('reduce');
  assert.deepEqual(await evaluate('bars.map(p => p.getAnimations().length)'), [0, 0, 0]);
  console.log('Progress passed AX, native values, paint, input and motion checks', samples);
}
