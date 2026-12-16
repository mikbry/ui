import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkAvatar({ evaluate, send, origin }) {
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
    await send('Page.navigate', { url: origin });
    const deadline = Date.now() + 10000;
    while (!await evaluate('!!document.querySelector("#avatar-example img")')) {
      assert(Date.now() < deadline, 'Avatar preview did not mount');
      await delay(50);
    }
    await evaluate(`
      window.entry = document.querySelector('#navigation-menu-example a[href="#avatar-preview"]');
      window.avatars = [...document.querySelectorAll('#avatar-example .avatar')];
      entry.closest('.mikui-navigation-item').querySelector('button').focus();
    `);
    await key('Enter', 13);
    for (let i = 0; i < 10; i++) await key('Tab', 9);
    assert(await evaluate('document.activeElement === entry'));
    await key('Enter', 13);
    assert(await evaluate('location.hash === entry.hash && document.activeElement.id === "avatar-preview"'));
    const result = await evaluate(`(async () => {
      const [photo, fallback] = avatars;
      const image = photo.querySelector('img');
      await image.decode();
      for (const node of [...avatars, ...avatars.map(a => a.firstElementChild)]) node.focus();
      return {
        children: avatars.map(a => a.childElementCount),
        text: avatars.map(a => a.textContent),
        fallback: fallback.firstElementChild.matches('.avatar-fallback'),
        image: [image.alt, image.naturalWidth, image.naturalHeight],
        focus: document.activeElement.id,
        standalone: [...document.querySelectorAll('#app img.image:not([data-mikui-conversation])')]
          .map(img => img.getAttribute('alt')),
        attachments: [...document.querySelectorAll('#app img[data-slot="attachment-media"]')]
          .map(img => img.getAttribute('alt')),
      };
    })()`);
    assert.deepEqual(result, {
      children: [1, 1], text: ['', 'JD'], fallback: true, image: ['CN', 64, 64],
      focus: 'avatar-preview', standalone: [null, null, null], attachments: [''],
    });
    const { nodes } = await send('Accessibility.getFullAXTree');
    for (const [role, name] of [['image', 'CN'], ['StaticText', 'JD']]) {
      const matches = nodes.filter(n => n.role.value === role && n.name?.value === name);
      assert.equal(matches.length, 1, name);
      assert(!matches[0].properties.some(p => p.name === 'focusable' && p.value.value));
    }
    await evaluate("avatars[0].scrollIntoView({block:'center', behavior:'instant'})");
    // A hidden-child control distinguishes real paint from a blank wrapper.
    for (const index of [0, 1]) {
      const clip = await evaluate(`(() => {
        const {x,y,width,height} = avatars[${index}].getBoundingClientRect();
        return { x: x + scrollX, y: y + scrollY, width, height, scale: 1 };
      })()`);
      assert(clip.x >= 0 && clip.x + clip.width <= width && clip.width > 0 && clip.height > 0);
      const capture = async () => (await send('Page.captureScreenshot', { clip })).data;
      const painted = await capture();
      await evaluate(`avatars[${index}].firstElementChild.style.visibility = 'hidden'`);
      assert.notEqual(await capture(), painted, 'Avatar child must be visible');
      await evaluate(`avatars[${index}].firstElementChild.style.visibility = ''`);
    }
    await key('Tab', 9);
    assert(await evaluate('!document.activeElement.closest("#avatar-preview")'));
  }
}
