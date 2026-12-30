import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkSlider({ evaluate, send, origin }) {
  const key = async (key, windowsVirtualKeyCode) => {
    for (const type of ['keyDown', 'keyUp']) {
      await send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode, text: key === 'Enter' ? '\r' : '' });
    }
  };
  await send('Emulation.setDeviceMetricsOverride', {
    width: 360, height: 240, deviceScaleFactor: 1, mobile: false,
  });
  await send('Page.navigate', { url: origin });
  const deadline = Date.now() + 10000;
  while (!await evaluate('!!document.querySelector("#slider-example input")')) {
    assert(Date.now() < deadline, 'Slider mounted');
    await delay(50);
  }
  await evaluate(`window.entry = document.querySelector('#navigation-menu-example a[href="#slider-preview"]');
    entry.closest('.mikui-navigation-item').querySelector('button').focus()`);
  await key('Enter', 13);
  for (let i = 0; i < 11 && !await evaluate('document.activeElement === entry'); i++) await key('Tab', 9);
  assert(await evaluate('document.activeElement === entry'));
  await key('Enter', 13);
  assert(await evaluate('location.hash === entry.hash && document.activeElement.id === "slider-preview"'));
  await key('Tab', 9);
  assert.deepEqual(await evaluate(`window.ranges = [...document.querySelectorAll('#slider-example input[type=range]')];
    window.inputs = [];
    ranges.forEach((range, i) => range.addEventListener('input', event => {
      inputs.push([i, event.isTrusted, range.valueAsNumber]);
    }));
    ranges.map(r => [r.min, r.max, r.value, r.disabled, r === document.activeElement])`), [
    ['0', '100', '60', false, true], ['0', '100', '30', true, false],
  ]);
  for (const [name, code, value] of [
    ['ArrowRight', 39, 61], ['ArrowDown', 40, 60], ['PageUp', 33, 70],
    ['PageDown', 34, 60], ['End', 35, 100], ['Home', 36, 0],
  ]) {
    await key(name, code);
    assert.equal(await evaluate('ranges[0].valueAsNumber'), value, name);
  }
  // Each input is the one slider of its thumb; the pointer works the control around it.
  assert.deepEqual(await evaluate(`ranges.map(r => [r.parentElement.matches('.slider-thumb'),
    r.parentElement.hasAttribute('role') || r.parentElement.hasAttribute('tabindex'),
    r.closest('.slider-control').querySelectorAll('input').length])`), [[true, false, 1], [true, false, 1]]);
  const [active, disabled] = await evaluate(`ranges[0].scrollIntoView({block:'center',behavior:'instant'});
    ranges.map(r => r.closest('.slider-control').getBoundingClientRect().toJSON())`);
  for (const rect of [active, disabled]) {
    assert(rect.left >= 0 && rect.right <= 360 && rect.top >= 0 && rect.bottom <= 240, JSON.stringify(rect));
    const y = rect.top + rect.height / 2;
    for (const [type, x] of [['mousePressed', rect.left + 5], ['mouseMoved', rect.right - 1],
      ['mouseReleased', rect.right - 1]]) {
      await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1,
        buttons: type === 'mouseReleased' ? 0 : 1 });
      if (type === 'mouseMoved') {
        assert.deepEqual(await evaluate('ranges.map(r => r.valueAsNumber)'), [100, 30], 'live drag');
      }
    }
  }
  // The slider takes the keys and the pointer itself, as the reference does:
  // the browser changes no input, and so reports no input event.
  assert.deepEqual(await evaluate('inputs'), []);
  assert.deepEqual(await evaluate('ranges.map(r => r.valueAsNumber)'), [100, 30]);
  assert.deepEqual(await evaluate(`ranges.map(r => {
    r.value = '42';
    r.dispatchEvent(new Event('input', { bubbles: true }));
    return r.valueAsNumber;
  })`), [42, 30], 'a disabled slider takes nothing');
  await evaluate('ranges[0].focus()');
  await key('ArrowRight', 39);
  assert.equal(await evaluate('ranges[0].valueAsNumber'), 43, 'the value given to the input was taken');
  await key('Tab', 9);
  assert(await evaluate('!ranges.includes(document.activeElement)'), 'disabled slider skipped');
}
