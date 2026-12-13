import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkDrawer({ evaluate, send, key, focus, active }) {
  await evaluate(`(() => {
    const fixture = document.createElement('section');
    fixture.id = 'drawer-fixture';
    fixture.innerHTML = ['bottom', 'top', 'left', 'right'].map(side =>
      '<button id="trigger-' + side + '">Open ' + side + '</button>' +
      '<div id="content-' + side + '">' +
      '<label>Notes <input id="input-' + side + '"></label>' +
      '<button id="last-' + side + '">Ordinary action</button>' +
      (side === 'bottom' ? '<button id="cover-drawer">Open dialog</button>' : '') + '</div>'
    ).join('');
    const behind = document.createElement('button');
    behind.textContent = 'Background action';
    behind.id = 'behind-drawer';
    behind.style.cssText = 'position:fixed;left:0;top:0;z-index:5';
    behind.onclick = () => window.drawerBackgroundClicks++;
    fixture.append(behind);
    document.body.append(fixture);
    window.drawerBackgroundClicks = 0;
    window.drawerClicks = 0;
    window.drawerPointerInputs = [];
    document.querySelector('#last-bottom').onclick = () => drawerClicks++;
    for (const type of ['pointerdown', 'pointerup', 'gotpointercapture', 'lostpointercapture']) {
      fixture.ownerDocument.addEventListener(type, event => {
        if (event.target instanceof Element && event.target.closest('.mikui-drawer')) {
          drawerPointerInputs.push([type, event.isTrusted]);
        }
      }, true);
    }
    window.drawerListenerStart = registrations.length;
    recipe.mount_drawers();
  })()`);
  const query = selector => `document.querySelector(${JSON.stringify(selector)})`;
  const panel = side => `.mikui-drawer[data-side="${side}"]`;
  const close = side => `${panel(side)} [data-drawer-close]`;
  const handle = side => `${panel(side)} [data-drawer-handle]`;
  const modal = side => evaluate(`${query(panel(side))}.matches(':modal')`);
  const stack = () => evaluate('recipe.drawer_stack_len()');
  const box = selector => evaluate(`${query(selector)}.getBoundingClientRect().toJSON()`);
  const center = async selector => {
    const { x, y, width, height } = await box(selector);
    return { x: x + width / 2, y: y + height / 2 };
  };
  const mouse = (type, point) => send('Input.dispatchMouseEvent', {
    type, ...point, button: 'left',
    buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1,
  });
  const click = async selector => {
    const point = await center(selector);
    await mouse('mousePressed', point);
    await mouse('mouseReleased', point);
  };
  const open = async side => {
    await focus(`#trigger-${side}`);
    await key(' ', 'Space');
    assert(await modal(side), `${side} opened by native Space activation`);
  };
  const drag = async (side, dx, dy, during = async () => {}) => {
    const start = await center(handle(side));
    const end = { x: start.x + dx, y: start.y + dy };
    await mouse('mousePressed', start);
    await mouse('mouseMoved', end);
    await during();
    await mouse('mouseReleased', end);
  };

  await open('bottom');
  assert(await active(close('bottom')), 'initial focus');
  const { nodes } = await send('Accessibility.getFullAXTree');
  const ax = nodes.find(node => node.role?.value === 'dialog' && node.name?.value === 'bottom drawer');
  assert.equal(ax?.description?.value, 'Drawer test content');
  await key('Tab', 'Tab', 8);
  assert(await active('#cover-drawer'), 'reverse wrap stays in Drawer');
  await key('Tab');
  assert(await active(close('bottom')), 'forward wrap stays in Drawer');
  await key('Tab');
  assert(await active('#input-bottom'));
  await focus('#last-bottom');
  await key('Enter');
  assert.equal(await evaluate('drawerClicks'), 1);
  assert(await modal('bottom'), 'ordinary activation leaves Drawer open');
  await click('#cover-drawer');
  assert.equal(await stack(), 2);
  assert(await active('[data-covering-dialog] button'));
  await key('Escape');
  assert.equal(await stack(), 1);
  assert(await active('#cover-drawer'), 'Dialog restores focus to Drawer');
  await focus(close('bottom'));
  await key('Enter');
  assert.equal(await stack(), 0);
  assert(await active('#trigger-bottom'), 'Close restores actual opener');

  await open('bottom');
  await click('#cover-drawer');
  assert(await evaluate('recipe.close_drawer(0)'));
  assert(await active('[data-covering-dialog] button'), 'covered removal preserves top focus');
  await key('Escape');
  assert.equal(await stack(), 0);
  assert(!(await active('#cover-drawer')), 'removed parent cannot receive restoration');
  await open('bottom');
  await evaluate(`${query('#trigger-bottom')}.disabled = true`);
  await key('Escape');
  assert.equal(await stack(), 0);
  assert(!(await active('#trigger-bottom')), 'disabled opener cannot receive restoration');
  await evaluate(`${query('#trigger-bottom')}.disabled = false`);

  const viewport = await evaluate('({width:document.documentElement.clientWidth,height:document.documentElement.clientHeight})');
  for (const [index, side, expected] of [
    [0, 'bottom', [0, viewport.height - 200, viewport.width, 200]],
    [1, 'top', [0, 0, viewport.width, 200]],
    [2, 'left', [0, 0, viewport.width, viewport.height]],
    [3, 'right', [viewport.width - 200, 0, 200, viewport.height]],
  ]) {
    assert(await evaluate(`recipe.open_drawer(${index})`));
    const { x, y, width, height } = await box(panel(side));
    assert.deepEqual([x, y, width, height], expected, `${side} bounded geometry`);
    await key('Escape');
  }

  await open('bottom');
  await drag('bottom', 60, 10);
  assert(await modal('bottom'), 'cross-axis gesture stays open');
  await drag('bottom', 0, -60);
  assert(await modal('bottom'), 'inward release stays open');
  await drag('bottom', 0, 15, () => delay(100));
  assert(await modal('bottom'), 'slow, short outward release stays open');
  const input = await center('#input-bottom');
  await mouse('mousePressed', input);
  await mouse('mouseMoved', { ...input, y: input.y + 100 });
  await mouse('mouseReleased', { ...input, y: input.y + 100 });
  assert(await modal('bottom'), 'content gesture never arms Drawer drag');
  const touch = await center(handle('bottom'));
  await send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [touch] });
  await send('Input.dispatchTouchEvent', {
    type: 'touchMove', touchPoints: [{ ...touch, y: touch.y + 90 }],
  });
  await send('Input.dispatchTouchEvent', { type: 'touchCancel', touchPoints: [] });
  assert(await modal('bottom'), 'cancelled touch gesture stays open');
  assert.equal((await box(panel('bottom'))).y, viewport.height - 200);
  await drag('bottom', 0, 90, async () => {
    assert((await box(panel('bottom'))).y > viewport.height - 200, 'captured move projects translation');
    await evaluate('recipe.transient_drawer_coverage()');
  });
  assert(await modal('bottom'), 'transient coverage cancels captured release');
  assert.equal((await box(panel('bottom'))).y, viewport.height - 200, 'cancellation clears translation');
  await drag('bottom', 0, 90, async () => {
    await evaluate('recipe.close_drawer(0); recipe.open_drawer(0)');
  });
  assert(await modal('bottom'), 'late release cannot dismiss a reopened Drawer');
  await drag('bottom', 0, 90, async () => {
    await send('Emulation.setDeviceMetricsOverride', {
      width: viewport.width, height: viewport.height + 30, deviceScaleFactor: 1, mobile: false,
    });
  });
  assert(await modal('bottom'), 'resize cancels captured release');
  assert.equal((await box(panel('bottom'))).y, viewport.height + 30 - 200, 'resize anchors Drawer to current viewport');
  await send('Emulation.setDeviceMetricsOverride', {
    width: viewport.width, height: viewport.height, deviceScaleFactor: 1, mobile: false,
  });
  await send('Runtime.evaluate', {
    expression: 'new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))',
    awaitPromise: true,
  });
  assert.equal((await box(panel('bottom'))).y, viewport.height - 200);
  await key('Escape');
  await open('bottom');
  await drag('bottom', 0, 90);
  assert.equal(await stack(), 0, 'outward release dismisses');
  assert(await evaluate('recipe.drawer_closed_by_drag()'));
  assert(await active('#trigger-bottom'), 'drag dismissal restores focus');
  await open('right');
  await drag('right', 90, 0);
  assert.equal(await stack(), 0, 'horizontal outward release dismisses');
  assert(await active('#trigger-right'));

  await open('bottom');
  const outside = await center('#behind-drawer');
  await mouse('mousePressed', outside);
  await mouse('mouseReleased', outside);
  assert.equal(await stack(), 0, 'backdrop press dismisses');
  assert.equal(await evaluate('drawerBackgroundClicks'), 0, 'backdrop release cannot activate background');
  assert(await active('#trigger-bottom'));
  await open('bottom');
  await evaluate(`window.retainedDrawer = ${query(panel('bottom'))}; recipe.unmount_drawers()`);
  assert(await evaluate('!retainedDrawer.isConnected && !retainedDrawer.open'));
  assert(await active('#trigger-bottom'), 'unmount restores focus');
  assert(await evaluate(`!${query('#trigger-bottom')}.hasAttribute('aria-expanded')`));
  assert.equal(await evaluate('observers.size'), 0);
  assert.equal(await evaluate(`registrations.slice(drawerListenerStart)
    .filter(r => r.active).length`), 0);
  assert(await evaluate(`drawerPointerInputs.some(([type, trusted]) => type === 'gotpointercapture' && trusted)`));
}
