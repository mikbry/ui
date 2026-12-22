import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const names = ['Open workspace.png', 'Open desk-reference.jpg', 'Open office-reference.jpg'];
const preview = 'Preview research-summary.pdf';

const focusLabel = "import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_focused_control())";
const dialogState = `(() => {
  const panel = Array.from(document.querySelectorAll('dialog[open], [role=dialog]'))
    .find(el => el.getClientRects().length);
  return panel?.textContent ?? null;
})()`;

async function press(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key, code: key, windowsVirtualKeyCode,
      text: key === 'Enter' && type === 'keyDown' ? '\r' : undefined,
    });
  }
}

async function click(cdp, { x, y }) {
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
  }
}

async function waitFor(cdp, expression, expected, message) {
  for (let attempt = 0; attempt < 20; attempt++) {
    if (await evaluate(cdp, expression, { awaitPromise: true }) === expected) return;
    await delay(50);
  }
  assert.equal(await evaluate(cdp, expression, { awaitPromise: true }), expected, message);
}

async function verify(cdp, host) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 320, height: 820, deviceScaleFactor: 1, mobile: false,
  });
  const canvas = host === 'gpu';
  const selector = canvas ? '[data-mikui-canvas-link]' : 'a[data-slot=attachment-trigger]';
  const readLinks = () => evaluate(cdp, `Array.from(document.querySelectorAll('${selector}'), a => ({
    name: a.getAttribute('aria-label') ?? a.textContent,
    target: a.target,
    href: a.href,
    rect: a.getBoundingClientRect().toJSON(),
  }))`);
  await delay(400);

  assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth'), 320, host);
  const links = await readLinks();
  assert.ok(links.length >= 2 && links.length <= 3, host);
  assert.deepEqual(links.map(link => link.name), names.slice(0, links.length), host);
  assert.ok(links.every(link => link.target === '_blank' && link.href.startsWith('https://images.unsplash.com/')), host);
  assert.ok(links.every(link => Math.abs(link.rect.y - links[0].rect.y) <= 1), host + ' overflow stays on one line');
  if (canvas) assert.ok(links.every(link => link.rect.right <= 320), host + ' native anchor clipping');
  else {
    assert.equal(await evaluate(cdp, '[...document.images].every(img => img.complete && img.naturalWidth > 0)'), true, host);
    assert.ok(await evaluate(cdp, `[...document.querySelectorAll('[data-slot=attachment-group]')].every(g => g.scrollWidth > g.clientWidth)`), host);
  }

  const firstRect = links[0].rect;
  const { x, y } = firstRect;
  const moved = ({ rect }) => rect.x < x - 16 || rect.width < firstRect.width - 16;
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: x + 24, y: y + 24, deltaX: 120, deltaY: 0 });
  for (let attempt = 0; attempt < 20; attempt++) {
    if (moved((await readLinks())[0])) break;
    await delay(50);
  }
  const scrolled = await readLinks();
  assert.ok(moved(scrolled[0]), host + ' horizontal wheel');
  assert.ok(scrolled.some(link => link.name === names[2] && link.rect.width > 100), host + ' reveal third card');

  const previewSelector = `[aria-label="${preview}"]`;
  if (canvas) {
    for (let tabindex = 0; tabindex < 24; tabindex++) {
      if ((await evaluate(cdp, focusLabel, { awaitPromise: true })).includes(preview)) break;
      await press(cdp, 'Tab', 9);
    }
    assert.ok((await evaluate(cdp, focusLabel, { awaitPromise: true })).includes(preview), host + ' tab to trigger');
    await evaluate(cdp, `import('./pkg-canvas/shadcn_parity.js').then(m => {
      const [, y] = m.debug_focused_control_center();
      scrollTo(0, y - innerHeight / 2);
    })`, { awaitPromise: true });
  } else {
    await evaluate(cdp, `document.querySelector('${previewSelector}').focus()`);
  }
  await press(cdp, 'Enter', 13);
  await waitFor(cdp, `${dialogState}?.includes("research-summary.pdf")`, true, host + ' opens preview');
  await press(cdp, 'Escape', 27);
  await waitFor(cdp, dialogState, null, host + ' dismisses preview');

  if (canvas) {
    await waitFor(cdp, `${focusLabel}.then(label => label.includes("${preview}"))`, true, host + ' restores trigger focus');
    const { x, y } = await evaluate(cdp, `import('./pkg-canvas/shadcn_parity.js').then(m => {
      const [x, y] = m.debug_focused_control_center();
      const bounds = document.querySelector('canvas').getBoundingClientRect();
      return { x: x + bounds.x, y: y + bounds.y };
    })`, { awaitPromise: true });
    await click(cdp, { x, y });
  } else {
    assert.equal(await evaluate(cdp, `document.activeElement?.getAttribute('aria-label')`), preview, host);
    const rect = await evaluate(cdp, `document.querySelector('${previewSelector}').getBoundingClientRect().toJSON()`);
    await click(cdp, { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 });
  }
  await waitFor(cdp, `${dialogState}?.includes("research-summary.pdf")`, true, host + ' pointer preview');
  await press(cdp, 'Escape', 27);
  console.log('Verified Attachment', host);
}

try {
  for (const [host, path] of Object.entries(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=attachment`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
