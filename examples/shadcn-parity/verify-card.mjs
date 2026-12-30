import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };

async function press(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key, windowsVirtualKeyCode, code: key === ' ' ? 'Space' : key,
      text: key === ' ' && type === 'keyDown' ? ' ' : undefined,
    });
  }
}

async function verifyDom(cdp, host) {
  const values = await evaluate(cdp, `(() => {
    const cards = [...document.querySelectorAll('[data-slot=card]')];
    const fields = [...cards[0].querySelectorAll('input')].map(field => ({
      type: field.type, required: field.required, label: field.labels[0]?.textContent,
    }));
    return {
      count: cards.length, fields,
      cover: cards[4].querySelector('img')?.naturalWidth,
      preview: cards[5].textContent.includes('تسجيل الدخول إلى حسابك'),
      cardsFit: cards.every(card => {
        const { left, right } = card.getBoundingClientRect();
        return left >= 8 && right <= innerWidth - 8;
      }),
    };
  })()`);
  assert.equal(values.count, 6, host);
  assert.deepEqual(values.fields, [
    { type: 'email', required: true, label: 'Email' },
    { type: 'password', required: true, label: 'Password' },
  ], host);
  assert.ok(values.cover > 0 && values.preview && values.cardsFit, host);
  for (const pixels of [20, 24, 32, 16]) {
    await evaluate(cdp, `(() => {
      const field = document.getElementById('email-spacing');
      field.value = 'local@example.com';
      const picker = [...document.querySelectorAll('button')].find(button => button.textContent.trim() === '${pixels}px');
      picker.click();
    })()`);
    await delay(80);
    const spacing = await evaluate(cdp, `(() => {
      const field = document.getElementById('email-spacing');
      const card = field.closest('[data-slot=card]');
      const picker = [...document.querySelectorAll('button')].find(button => button.textContent.trim() === '${pixels}px');
      const bounds = card.getBoundingClientRect();
      return {
        gap: getComputedStyle(card).gap,
        inset: field.getBoundingClientRect().left - bounds.left,
        value: field.value,
        label: picker.getAttribute('aria-pressed') ?? picker.getAttribute('aria-checked'),
      };
    })()`);
    assert.deepEqual(spacing, { gap: `${pixels}px`, inset: pixels, value: 'local@example.com', label: 'true' }, host);
  }
  const scroll = `[...document.querySelectorAll('[data-slot=card]')][3].querySelector('.scroll-area-viewport, .overflow-y-scroll')`;
  const scrolled = await evaluate(cdp, `(() => {
    const box = ${scroll};
    box.scrollTop = box.scrollHeight;
    return box.scrollTop;
  })()`);
  assert.ok(scrolled > 0, host + ' Terms of Service scroll');
}

async function verifyCanvas(cdp) {
  const linkY = () => evaluate(cdp, `(() => {
    const links = document.querySelectorAll('[data-mikui-canvas-link][aria-label="Forgot your password?"]');
    return links[1].getBoundingClientRect().y + scrollY;
  })()`);
  const focus = () => evaluate(cdp, "import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_focused_control())", { awaitPromise: true });
  const before = await linkY();
  assert.ok(before > 860, 'spacing card owns second native link');
  await evaluate(cdp, 'document.querySelector("canvas").focus()');
  for (let count = 0; count < 15 && await focus() !== 'ToggleButton: 16px'; count++) {
    await press(cdp, 'Tab', 9);
  }
  assert.equal(await focus(), 'ToggleButton: 16px');
  await press(cdp, 'End', 35);
  assert.equal(await focus(), 'ToggleButton: 32px');
  await press(cdp, ' ', 32);
  assert.ok(await linkY() > before + 20, 'choosing 32px moves the actual spacing Card content');
  await press(cdp, 'Home', 36);
  await press(cdp, ' ', 32);
  assert.ok(Math.abs((await linkY()) - before) <= 1, 'choosing 16px restores the original spacing');
}

try {
  for (const [host, path] of Object.entries(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${path}?component=card`, async cdp => {
      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width: 320, height: 820, deviceScaleFactor: 1, mobile: false,
      });
      await delay(350);
      assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth'), 320, host);
      if (host === 'gpu') await verifyCanvas(cdp);
      else await verifyDom(cdp, host);
      console.log('Verified Card', host);
    });
  }
} finally {
  closeServer();
}
