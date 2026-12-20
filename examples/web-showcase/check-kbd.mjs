import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkKbd({ evaluate, send, origin }) {
  const key = async (key, windowsVirtualKeyCode) => {
    const args = { key, code: key, windowsVirtualKeyCode };
    const text = key === 'Enter' ? '\r' : '';
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, text, unmodifiedText: text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  };
  for (const width of [1024, 360]) {
    await send('Emulation.setDeviceMetricsOverride', {
      width, height: 800, deviceScaleFactor: 1, mobile: false,
    });
    const navigation = await send('Page.navigate', { url: origin });
    assert(!navigation.errorText);
    const deadline = Date.now() + 10000;
    while (!await evaluate('!!document.querySelector("#kbd-example kbd")')) {
      assert(Date.now() < deadline, 'Kbd mounted');
      await delay(50);
    }
    await evaluate(`window.entry = document.querySelector('#navigation-menu-example a[href="#kbd-preview"]');
      window.trigger = entry.closest('.mikui-navigation-item').querySelector('button');
      window.trusted = false;
      entry.addEventListener('click', event => { window.trusted = event.isTrusted; });
      trigger.focus()`);
    assert.equal(await evaluate('trigger.textContent.trim()'), 'Components (deliberately broken)');
    await key('Enter', 13);
    for (let i = 0; i < 3; i++) await key('Tab', 9);
    assert(await evaluate('document.activeElement === entry'), 'Kbd link at ' + width);
    await key('Enter', 13);
    assert(await evaluate('trusted && location.hash === entry.hash && document.activeElement.id === "kbd-preview"'));
    const result = await evaluate(`(() => {
      const host = document.querySelector('#kbd-example');
      const groups = [...host.querySelectorAll('kbd[data-slot=kbd-group]')];
      const caps = [...host.querySelectorAll('kbd[data-slot=kbd]')];
      for (const el of [...groups, ...caps]) el.focus();
      return {
        focus: document.activeElement.id,
        labels: caps.map(el => el.textContent),
        groups: groups.map(group => [...group.children].map(el => el.tagName)),
        separator: groups[1].querySelector('span').textContent,
        inert: [...groups, ...caps].every(el => el.tabIndex === -1 && !el.hasAttribute('tabindex')
          && !el.hasAttribute('role') && getComputedStyle(el).pointerEvents === 'none'),
        geometry: caps.map(el => {
          const r = el.getBoundingClientRect(), style = getComputedStyle(el);
          return r.width >= 20 && r.height === 20 && r.left >= 0 && r.right <= innerWidth
            && style.fontWeight === '500' && style.userSelect === 'none'
            && style.backgroundColor !== 'rgba(0, 0, 0, 0)' && style.color !== style.backgroundColor;
        }),
        gaps: groups.map(group => getComputedStyle(group).gap),
      };
    })()`);
    assert.deepEqual(result, {
      focus: 'kbd-preview',
      labels: ['Enter', '⌘', '⇧', '⌥', '⌃', 'Ctrl', 'B'],
      groups: [['KBD', 'KBD', 'KBD', 'KBD'], ['KBD', 'SPAN', 'KBD']],
      separator: '+', inert: true, geometry: Array(7).fill(true), gaps: ['4px', '4px'],
    });
    await key('Tab', 9);
    assert(await evaluate('!document.activeElement.closest("#kbd-preview")'));
  }
}
