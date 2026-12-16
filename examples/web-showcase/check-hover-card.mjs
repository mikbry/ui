import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkHoverCard({ evaluate, send, origin }) {
  const key = async (key, windowsVirtualKeyCode) => {
    for (const type of ['keyDown', 'keyUp']) {
      await send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode, text: key === 'Enter' && type === 'keyDown' ? '\r' : '' });
    }
  };
  const mouse = async (x, y, type = 'mouseMoved') =>
    send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: 1 });
  const point = name => evaluate(`(() => {
    const r = ${name}.getBoundingClientRect();
    return [r.x + r.width / 2, r.y + r.height / 2];
  })()`);
  const visible = () => evaluate('!!panel()');
  for (const width of [1024, 240]) {
    await send('Emulation.setDeviceMetricsOverride', { width, height: 640, deviceScaleFactor: 1, mobile: false });
    await send('Page.navigate', { url: origin });
    const deadline = Date.now() + 10000;
    while (!await evaluate('!!document.querySelector("#hover-card-example button")')) {
      assert(Date.now() < deadline, 'Hover Card mounted');
      await delay(50);
    }
    await evaluate(`
      window.section = document.querySelector('#hover-card-preview');
      window.cards = section.querySelectorAll('button');
      window.panel = () => document.querySelector('[data-slot=hover-card-content]');
      window.link = document.querySelector('#navigation-menu-example a[href="#hover-card-preview"]');
      link.closest('.mikui-navigation-item').querySelector('button').focus();
    `);
    await key('Enter', 13);
    for (let i = 0; i < 4; i++) await key('Tab', 9);
    assert(await evaluate('document.activeElement.hash === "#item-preview"'));
    await key('Tab', 9);
    assert(await evaluate('document.activeElement.hash === "#field-preview"'));
    await key('Tab', 9);
    assert(await evaluate('document.activeElement === link'));
    await key('Enter', 13);
    assert(await evaluate('location.hash === link.hash && document.activeElement === section'));
    await evaluate('section.scrollIntoView({block:"center",behavior:"instant"})');
    await mouse(1,1);
    const second = await point('cards[1]');
    await mouse(...await point('cards[0]'));
    await delay(300);
    assert(!await visible(), 'opening delay');
    await delay(500);
    assert(await evaluate(`(() => {
      const r = panel().getBoundingClientRect(), a = cards[0].getBoundingClientRect();
      return panel().parentElement === document.body && r.left >= 0 && r.right <= innerWidth
        && r.top >= 0 && r.bottom <= innerHeight && Math.abs(r.top - a.bottom - 4) < 1
        && document.activeElement === section && panel().textContent.includes('React Framework');
    })()`), 'bounded anchored preview without focus transfer');
    assert.deepEqual(await point('cards[1]'), second, 'no layout change');
    const inside = await point('panel()');
    await mouse(...inside);
    await mouse(...inside, 'mousePressed');
    await mouse(...inside, 'mouseReleased');
    await delay(400);
    assert(await evaluate('!!panel() && document.activeElement === section'));
    await mouse(1, 1);
    await delay(100);
    assert(await visible(), 'close delay');
    await mouse(...inside);
    await delay(300);
    assert(await visible(), 're-entry cancels close');
    await key('Escape', 27);
    assert(!await visible());
    await mouse(1, 1);
    await key('Tab', 9);
    assert(await evaluate('document.activeElement === cards[0]'));
    await delay(800);
    assert(await visible(), 'keyboard opens');
    await key('Tab', 9);
    assert(await evaluate('document.activeElement === cards[1] && !panel()'), 'switch retires old card');
    await delay(800);
    assert(await evaluate('panel().textContent.includes("Creators")'));
    await key('Escape', 27);
    await delay(800);
    assert(await evaluate('document.activeElement === cards[1] && !panel()'), 'dismiss stays dismissed');
    await mouse(...await point('cards[0]'));
    await delay(800);
    assert(await visible());
    await mouse(1, 1, 'mousePressed');
    await mouse(1, 1, 'mouseReleased');
    assert(!await visible(), 'outside press retires the preview');
    await evaluate(`
      cards[0].focus();
      const clip = cards[0].parentElement;
      clip.style.cssText = "height:24px;overflow:hidden;border:3px solid transparent";
    `);
    await delay(800);
    assert(await evaluate(`Math.abs(panel().getBoundingClientRect().top -
      cards[0].parentElement.getBoundingClientRect().bottom - 1) < 1`),
      'anchor uses the visible client edge inside the border');
    await evaluate('cards[0].parentElement.style.height = "0px"');
    await delay(100);
    assert(!await visible(), 'fully clipped focused trigger closes');
    await evaluate('cards[0].parentElement.removeAttribute("style"); cards[0].blur()');
    await mouse(...await point('cards[0]'));
    await delay(800);
    assert(await visible(), 'fresh entry after clipping');
    await evaluate('cards[0].remove()');
    await delay(100);
    assert(!await visible(), 'portal retired with disconnected anchor');
  }
}
