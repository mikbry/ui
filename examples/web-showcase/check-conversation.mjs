// Run through the normal showcase Chrome harness with --conversation.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkConversation({ send, evaluate, origin, target }) {
  await send('Page.navigate', { url: origin });
  const deadline = Date.now() + 8000;
  while (!await evaluate('!!document.querySelector("[data-slot=message-group]")')) {
    assert(Date.now() < deadline, 'Conversation did not mount');
    await delay(50);
  }
  await evaluate(`
    window.thread = document.querySelector('[data-slot=message-group]');
    window.parts = slot => [...thread.querySelectorAll('[data-slot="' + slot + '"]')];
    window.openFile = parts('attachment-trigger')[0];
    window.saveFile = parts('attachment-action')[0];
    window.eventsSeen = [];
    const log = console.log;
    console.log = (...args) => { eventsSeen.push(args[0]); log(...args); };
    thread.scrollIntoView({ block: 'center', behavior: 'instant' });
  `);
  assert.deepEqual(await evaluate("parts('bubble').map(el => el.dataset.variant)"),
    ['secondary', 'muted', 'default', 'tinted', 'ghost', 'outline', 'destructive']);
  assert.deepEqual(await evaluate("parts('attachment').map(el => el.dataset.state)"),
    ['done', 'processing', 'idle', 'uploading', 'error']);
  assert.deepEqual(await evaluate("parts('marker').map(el => el.dataset.variant)"),
    ['separator', 'border', 'default']);
  assert.deepEqual(await evaluate(`[parts('marker-icon')[0].ariaHidden,
    parts('attachment-action')[1].disabled, parts('attachment-media')[1].dataset.variant,
    parts('bubble-reactions')[1].dataset.side, getComputedStyle(parts('attachment')[2]).borderStyle]`),
  ['true', true, 'image', 'top', 'dashed']);
  const { nodes } = await send('Accessibility.getFullAXTree');
  const buttons = nodes.filter(n => n.role.value === 'button').map(n => n.name.value);
  const open = buttons.indexOf('Open Route.pdf');
  assert(open >= 0);
  assert.deepEqual(buttons.slice(open, open + 3), ['Open Route.pdf', 'Save', 'Retry']);

  for (const width of [1200, 360]) {
    await send('Emulation.setDeviceMetricsOverride', { width, height: 900, deviceScaleFactor: 1, mobile: false });
    await evaluate(`thread.scrollIntoView({ block: 'center', behavior: 'instant' });
      new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))`);
    const geometry = await evaluate(`(() => {
      const box = el => el.getBoundingClientRect();
      const last = parts('message')[1];
      const body = parts('message-content')[1];
      const primary = parts('bubble')[2];
      return [thread.scrollWidth <= thread.clientWidth + 1,
        box(parts('message-avatar')[1]).left >= box(body).right,
        Math.abs(box(primary).right - box(body).right) < 1,
        parts('bubble').every(b => b.dataset.variant === 'ghost' ||
          box(b).width <= .8 * box(b.parentElement).width + 1),
        parts('bubble-content').every(el => el.scrollWidth <= el.clientWidth + 1),
        box(parts('attachment-title')[0]).width > 20,
        box(last).width > 100];
    })()`);
    assert(geometry.every(Boolean), JSON.stringify({ width, geometry }));
    const { data } = await send('Page.captureScreenshot', { format: 'png' });
    await writeFile(`${target}/conversation-${width}.png`, Buffer.from(data, 'base64'));
    await evaluate("openFile.scrollIntoView({block:'center', inline:'nearest', behavior:'instant'})");
    for (const element of ["parts('attachment-title')[0]", 'saveFile']) {
      const point = await evaluate(`(() => {
        const {x, y, width, height} = ${element}.getBoundingClientRect();
        return { x: x + width/2, y: y + height/2 };
      })()`);
      for (const type of ['mousePressed', 'mouseReleased']) {
        await send('Input.dispatchMouseEvent', { ...point, type, button: 'left', clickCount: 1 });
      }
    }
    await evaluate('openFile.focus()');
    for (const [key, code] of [['Tab', 9], ['Enter', 13]]) {
      for (const type of ['keyDown', 'keyUp']) {
        const text = key === 'Enter' && type === 'keyDown' ? '\r' : '';
        await send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: code, text, unmodifiedText: text });
      }
    }
    assert(await evaluate('document.activeElement === saveFile'));
    assert.deepEqual(await evaluate('eventsSeen.splice(0)'), ['Opened Route.pdf', 'Saved Route.pdf', 'Saved Route.pdf']);
  }
  console.log('Conversation passed at 1200 and 360 CSS pixels');
}
