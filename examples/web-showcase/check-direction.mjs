import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

// Run the built grouped showcase with examples/dialog-dom/check.mjs --direction.
export async function checkDirection(browser) {
  await checkOrder(browser, '#app', browser.origin, 1024);
  await checkOrder(browser, '#direction-example', browser.origin + '/?component=direction', 360);
}

async function checkOrder({ evaluate, send }, root, url, width) {
  await send('Emulation.setDeviceMetricsOverride', {
    width, height: 900, deviceScaleFactor: 1, mobile: false,
  });
  await send('Page.navigate', { url });
  const ready = `[...document.querySelectorAll('${root} [dir=rtl]')].find(el => el.textContent.includes('طلب 2048'))`;
  const deadline = Date.now() + 15000;
  while (!await evaluate(`!!(${ready})`) && Date.now() < deadline) await delay(50);
  assert(await evaluate(`!!(${ready})`), `Direction mounts in ${root}`);
  const metrics = await evaluate(`(() => {
    const rtl = ${ready};
    const ltr = rtl.previousElementSibling;
    const invoice = rtl.querySelector('[dir=ltr]');
    const left = el => el.getBoundingClientRect().left;
    const increasing = el => left(el.firstElementChild) < left(el.lastElementChild);
    window.orders = [...rtl.parentElement.querySelectorAll('button')];
    window.receipts = [];
    const log = console.log;
    console.log = (...args) => {
      if (String(args[0]).startsWith('Order 2048 /')) receipts.push(args[0]);
      log(...args);
    };
    rtl.scrollIntoView({block:'center', behavior:'instant'});
    orders[1].focus();
    return [getComputedStyle(ltr).direction, increasing(ltr.lastElementChild),
      getComputedStyle(invoice).direction, increasing(invoice),
      getComputedStyle(rtl.lastElementChild).direction, increasing(rtl.lastElementChild),
      rtl.firstElementChild.textContent, document.documentElement.dir];
  })()`);
  assert.deepEqual(metrics, ['ltr', true, 'ltr', true, 'rtl', false, 'RTL · طلب 2048', '']);
  async function key(key, windowsVirtualKeyCode, modifiers = 0) {
    const args = { key, code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode, modifiers };
    const text = key === 'Enter' ? '\r' : key === ' ' ? ' ' : '';
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, text, unmodifiedText: text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  }
  await key('Tab', 9);
  assert(await evaluate('document.activeElement === orders[2]'));
  await key('Enter', 13);
  await key('Tab', 9);
  assert(await evaluate('document.activeElement === orders[3]'));
  await key(' ', 32);
  await key('Tab', 9, 8);
  assert(await evaluate('document.activeElement === orders[2]'));
  assert.deepEqual(await evaluate('receipts'), ['Order 2048 / rtl / Edit order', 'Order 2048 / rtl / Confirm']);
}
