import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkToggles({ evaluate, send, origin }) {
  const codes = { Tab: 9, Enter: 13, ' ': 32, ArrowLeft: 37, ArrowRight: 39, Home: 36, End: 35 };
  const key = async (key, modifiers = 0) => {
    const args = { key, code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode: codes[key], modifiers };
    const text = key === 'Enter' ? '\r' : key === ' ' ? ' ' : '';
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, text, unmodifiedText: text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  };
  const click = async index => {
    const point = await evaluate(`(() => {
      const button = buttons[${index}];
      button.scrollIntoView({ block: 'center', behavior: 'instant' });
      const { x, y, width, height } = button.getBoundingClientRect();
      return { x: x + width / 2, y: y + height / 2 };
    })()`);
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
  };
  const active = () => evaluate('buttons.indexOf(document.activeElement)');
  const states = () => evaluate('buttons.map(b => b.dataset.state === "on")');
  for (const width of [1024, 360]) {
    await send('Emulation.setDeviceMetricsOverride', { width, height: 800, deviceScaleFactor: 1, mobile: false });
    await send('Page.navigate', { url: origin + '/?width=' + width + '#toggle-preview' });
    const deadline = Date.now() + 10000;
    while (!await evaluate('!!document.querySelector("#toggle-group-example button")')) {
      assert(Date.now() < deadline, 'Toggle Group mounted');
      await delay(50);
    }
    await evaluate(`window.buttons = [...document.querySelectorAll('.mikui-toggle')];
      window.clicks = [];
      buttons.forEach(b => b.addEventListener('click', e => clicks.push(e.isTrusted)));
      window.entry = document.querySelector('#navigation-menu-example a[href="#toggle-preview"]');
      entry.closest('.mikui-navigation-item').querySelector('button').focus()`);
    await key('Enter');
    for (let i = 0; i < 11; i++) await key('Tab');
    assert(await evaluate('document.activeElement === entry'));
    await key('Enter');
    assert(await evaluate('document.activeElement.id === "toggle-preview"'));
    await key('Tab');
    assert.equal(await active(), 0);
    assert.deepEqual(await evaluate('buttons.map(b => b.tabIndex)'), [0,-1,0,-1,-1,0,-1,-1]);
    assert(await evaluate(`buttons.every((b,i) => {
      const radio = i >= 2 && i <= 4;
      const rect = b.getBoundingClientRect();
      return b.tagName === 'BUTTON' && b.type === 'button' && b.getAttribute('aria-label')
        && (b.getAttribute('role') === 'radio') === radio && b.hasAttribute('aria-pressed') !== radio
        && b.hasAttribute('aria-checked') === radio && rect.left >= 0 && rect.right <= innerWidth;
    })`));
    const off = await evaluate('getComputedStyle(buttons[0]).backgroundColor');
    await key(' ');
    assert.notEqual(await evaluate('getComputedStyle(buttons[0]).backgroundColor'), off);
    assert(await evaluate('buttons[0].ariaPressed === "true"'));
    await click(1);
    assert(await evaluate('buttons[1].disabled && buttons[1].ariaPressed === "true"'));
    await click(0);
    await key('Tab');
    assert.equal(await active(), 2);
    await key('ArrowRight');
    assert.equal(await active(), 4);
    assert.deepEqual(await states(), [false,true,true,false,false,true,false,false]);
    await key('Enter');
    assert(await evaluate('buttons[4].ariaChecked === "true" && buttons[2].ariaChecked === "false"'));
    await key(' ');
    await key('ArrowRight');
    assert.equal(await active(), 2);
    await key('Tab');
    assert.equal(await active(), 5);
    await key('End');
    assert.equal(await active(), 7);
    await key(' ');
    await key('Home');
    assert.equal(await active(), 5);
    await click(6);
    await click(3);
    assert.deepEqual(await states(), [false,true,false,false,false,true,true,true]);
    assert.deepEqual(await evaluate('clicks'), Array(6).fill(true));
    assert.deepEqual(await evaluate('buttons.map(b => b.tabIndex)'), [0,-1,0,-1,-1,-1,0,-1]);
    const { nodes } = await send('Accessibility.getFullAXTree');
    for (const [role, name] of [['group','Formatting'], ['group','Alignment'], ['radio','Align right'], ['button','Underline']]) {
      assert(nodes.some(node => node.role?.value === role && node.name?.value === name), name);
    }
    await evaluate('entry.closest(".mikui-navigation-item").querySelector("button").focus()');
    await key('Enter');
    for (let i = 0; i < 12; i++) await key('Tab');
    await key('Enter');
    assert(await evaluate('location.hash === "#toggle-group-preview" && document.activeElement.id === "toggle-group-preview"'));
    await key('Tab');
    assert.equal(await active(), 2);
    await key('Tab');
    assert.equal(await active(), 6);
    await key('Tab', 8);
    assert.equal(await active(), 2);
    console.log('Toggle and Toggle Group trusted keys, pointer and accessibility passed at', width);
  }
}
