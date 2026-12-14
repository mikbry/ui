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
    for (const type of ['pointerdown', 'pointermove', 'pointerup', 'pointercancel', 'gotpointercapture', 'lostpointercapture']) {
      window.addEventListener(type, event => {
        if (event.target instanceof Element && event.target.closest('.mikui-drawer')) {
          drawerPointerInputs.push({
            type, trusted: event.isTrusted, kind: event.pointerType, id: event.pointerId,
            button: event.button, buttons: event.buttons,
          });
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
  const mouse = (type, point, button = 'left', buttons = type === 'mouseReleased' ? 0 : 1) => send('Input.dispatchMouseEvent', {
    type, ...point, button, buttons, clickCount: 1,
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

  const covering = '[data-covering-dialog]';
  const coveringClose = `${covering} [data-dialog-close]`;
  // The target's focus handler runs within native showModal, before open returns.
  await evaluate(`
    window.nestedOpen = false;
    ${query(close('bottom'))}.autofocus = true;
    ${query(close('bottom'))}.addEventListener('focus', function openNested() {
      this.removeEventListener('focus', openNested);
      nestedOpen = recipe.open_covering_dialog();
    });
  `);
  await open('bottom');
  assert(await evaluate('nestedOpen'), 'native focus opens Dialog from its Drawer opener');
  assert.equal(await stack(), 2);
  assert(await evaluate(`${query(covering)}.matches(':modal')`));
  await focus('#cover-drawer');
  assert(await active(coveringClose), 'native top layer keeps focus in nested Dialog');
  await key('Tab');
  assert(await active(coveringClose), 'shared Tab routing uses the native top modal');
  await key('Escape');
  assert.equal(await stack(), 1);
  assert(!(await evaluate(`${query(covering)}.open`)));
  assert(await active('#cover-drawer'), 'nested dismissal restores the exact Drawer opener');

  // showModal throws when the host already opened this element nonmodally.
  assert.equal(await evaluate(`(() => {
    const dialog = ${query(covering)};
    dialog.show();
    document.querySelector('#cover-drawer').focus();
    try { recipe.open_covering_dialog(); }
    catch (error) { return error.name; }
  })()`), 'InvalidStateError');
  assert.equal(await stack(), 1, 'failed open leaves the underlying stack intact');
  assert(await evaluate(`${query(covering)}.open && !${query(covering)}.matches(':modal')`));
  assert(await active('#cover-drawer'), 'failed open preserves eligible focus');
  await evaluate(`${query(covering)}.close();
    ${query(covering)}.addEventListener('beforetoggle', function veto(event) {
      this.removeEventListener('beforetoggle', veto);
      event.preventDefault();
    });`);
  assert.equal(await evaluate('recipe.open_covering_dialog()'), false, 'native open veto rolls back');
  assert.equal(await stack(), 1);
  await evaluate(`
    nestedOpen = false;
    ${query(coveringClose)}.autofocus = true;
    ${query(coveringClose)}.addEventListener('focus', function openNested() {
      this.removeEventListener('focus', openNested);
      nestedOpen = recipe.open_drawer(3);
    });
  `);
  assert(await evaluate('recipe.open_covering_dialog()'), 'same Dialog can open after failure');
  assert(await evaluate('nestedOpen'), 'native Dialog focus can open a Drawer programmatically');
  assert.equal(await stack(), 3);
  assert(await modal('right'));
  await focus(coveringClose);
  assert(await active(close('right')), 'native focus stays in the nested Drawer');
  await key('Tab');
  assert(await active('#input-right'), 'shared Tab routing uses the nested Drawer');
  await evaluate(`
    window.addEventListener('keydown', function observeNestedEscape(event) {
      window.removeEventListener('keydown', observeNestedEscape, true);
      window.nestedEscape = [event.isTrusted, event.target === document.body];
    }, true);
    document.activeElement.blur();
  `);
  assert(await active('body'), 'blurring the nested Drawer leaves focus on the body');
  await key('Escape');
  assert.deepEqual(await evaluate('nestedEscape'), [true, true]);
  assert.equal(await stack(), 2, 'body-targeted Escape dismisses only the top managed modal');
  assert(!await modal('right'));
  assert(await active(coveringClose), 'nested Drawer restores Dialog focus');
  await key('Escape');
  assert(await active('#cover-drawer'));
  await key('Escape');
  assert.equal(await stack(), 0);
  assert(await active('#trigger-bottom'));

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
  await evaluate('drawerPointerInputs.length = 0');
  await send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [touch] });
  await send('Input.dispatchTouchEvent', {
    type: 'touchMove', touchPoints: [{ ...touch, y: touch.y + 90 }],
  });
  assert(await evaluate(`drawerPointerInputs.some(event => event.type === 'gotpointercapture'
    && event.trusted && event.kind === 'touch' && ${query(handle('bottom'))}.hasPointerCapture(event.id))`),
  'trusted touch owns capture on the grip');
  assert((await box(panel('bottom'))).y > viewport.height - 200, 'captured touch translates Drawer');
  await send('Input.dispatchTouchEvent', { type: 'touchCancel', touchPoints: [] });
  assert(await evaluate(`drawerPointerInputs.some(event => event.type === 'pointercancel'
    && event.trusted && event.kind === 'touch')`), 'Chrome delivered trusted touch cancellation');
  assert(await modal('bottom'), 'cancelled touch gesture stays open');
  assert.equal((await box(panel('bottom'))).y, viewport.height - 200);

  const chordStart = await center(handle('bottom'));
  const chordEnd = { ...chordStart, y: chordStart.y + 90 };
  await evaluate('drawerPointerInputs.length = 0');
  await mouse('mousePressed', chordStart);
  await mouse('mouseMoved', chordEnd, 'left', 1);
  const mousePointer = await evaluate(`drawerPointerInputs.find(event => event.type === 'gotpointercapture'
    && event.trusted && event.kind === 'mouse')?.id`);
  assert(Number.isInteger(mousePointer));
  assert(await evaluate(`${query(handle('bottom'))}.hasPointerCapture(${mousePointer})`));
  assert((await box(panel('bottom'))).y > viewport.height - 200, 'mouse drag is armed and translated');
  await mouse('mousePressed', chordEnd, 'right', 3);
  assert((await box(panel('bottom'))).y > viewport.height - 200, 'chord preserves drag while primary is held');
  await mouse('mouseReleased', chordEnd, 'left', 2);
  assert(await evaluate(`drawerPointerInputs.some(event => event.type === 'pointermove'
    && event.trusted && event.kind === 'mouse' && event.buttons === 2)`),
  'Chrome reports primary loss in the chord as a trusted move');
  assert.equal((await box(panel('bottom'))).y, viewport.height - 200, 'primary loss clears translation immediately');
  assert(!(await evaluate(`${query(handle('bottom'))}.hasPointerCapture(${mousePointer})`)));
  await mouse('mouseReleased', chordEnd, 'right', 0);
  assert(await evaluate(`drawerPointerInputs.some(event => event.type === 'pointerup'
    && event.trusted && event.kind === 'mouse' && event.button === 2 && event.buttons === 0)`),
  'Chrome delivered the final nonprimary pointerup');
  assert.equal(await stack(), 1, 'final nonprimary release leaves Drawer open');
  assert(await modal('bottom'));

  // A host can consume the chord move before it reaches the Drawer.
  await mouse('mousePressed', chordStart);
  await mouse('mouseMoved', chordEnd, 'left', 1);
  await mouse('mousePressed', chordEnd, 'right', 3);
  await evaluate(`window.addEventListener('pointermove', function consumeChordMove(event) {
    if (event.isTrusted && event.buttons === 2) {
      window.removeEventListener('pointermove', consumeChordMove, true);
      event.stopPropagation();
    }
  }, true)`);
  await mouse('mouseReleased', chordEnd, 'left', 2);
  assert((await box(panel('bottom'))).y > viewport.height - 200, 'consumed move leaves a translated drag');
  await mouse('mouseReleased', chordEnd, 'right', 0);
  assert.equal(await stack(), 1, 'nonprimary pointerup alone cancels instead of settling');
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
  await evaluate(`window.drawerBar = recipe.mount_menubar(document.querySelector('#content-bottom'));
    window.drawerMenu = drawerBar.querySelector('[role=menu]')`);
  const drawerTrigger = '#content-bottom .mikui-menubar-trigger';
  await focus(drawerTrigger);
  await key(' ', 'Space');
  assert(await evaluate('!drawerMenu.hidden'));
  await mouse('mousePressed', outside);
  assert(await evaluate('drawerMenu.hidden'), 'backdrop press dismisses only the Menubar');
  assert(await active(drawerTrigger));
  await mouse('mouseReleased', outside);
  assert(await modal('bottom'), 'the same gesture leaves the Drawer open');
  await evaluate('recipe.unmount_menubar(drawerBar)');
  await mouse('mousePressed', outside);
  await mouse('mouseReleased', outside);
  assert.equal(await stack(), 0, 'backdrop press dismisses');
  assert.equal(await evaluate('drawerBackgroundClicks'), 0, 'backdrop release cannot activate background');
  assert(await active('#trigger-bottom'));

  for (const [side, index, transition, reason] of [
    ['bottom', 0, 'close()', 'programmatic'],
    ['right', 3, 'remove()', 'unmount'],
  ]) {
    const closed = await evaluate('recipe.drawer_close_count()');
    await evaluate(`
      ${query(close(side))}.autofocus = true;
      ${query(close(side))}.addEventListener('focus', function closeOnFocus() {
        this.removeEventListener('focus', closeOnFocus);
        ${query(panel(side))}.${transition};
      });
      recipe.open_drawer(${index});
    `);
    assert.equal(await stack(), 0, `${reason} retires the opening modal`);
    await send('Runtime.evaluate', {
      expression: 'new Promise(resolve => setTimeout(resolve, 0))',
      awaitPromise: true,
    });
    assert.equal(await evaluate('recipe.drawer_close_count()'), closed + 1);
    assert.equal(await evaluate('recipe.drawer_close_kind()'), reason);
  }

  await open('bottom');
  await evaluate(`window.retainedDrawer = ${query(panel('bottom'))}; recipe.unmount_drawers()`);
  assert(await evaluate('!retainedDrawer.isConnected && !retainedDrawer.open'));
  assert(await active('#trigger-bottom'), 'unmount restores focus');
  assert(await evaluate(`!${query('#trigger-bottom')}.hasAttribute('aria-expanded')`));
  assert.equal(await evaluate('observers.size'), 0);
  assert.equal(await evaluate(`registrations.slice(drawerListenerStart)
    .filter(r => r.active).length`), 0);
  assert(await evaluate(`drawerPointerInputs.some(event => event.type === 'gotpointercapture' && event.trusted)`));
}
