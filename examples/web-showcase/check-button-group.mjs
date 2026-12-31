// Run through check-resizable.mjs --button-group against the built showcase.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkButtonGroup({ send, evaluate, origin }) {
  await send('Page.navigate', { url: origin });
  const deadline = Date.now() + 6000;
  while (!await evaluate('document.querySelectorAll("[data-slot=button-group]").length === 3')) {
    assert(Date.now() < deadline, 'Button Group mounted');
    await delay(25);
  }
  const groups = await evaluate(`
    window.groups = [...document.querySelectorAll('[data-slot=button-group]')];
    window.buttons = groups.flatMap(group => [...group.querySelectorAll('button')]);
    window.trusted = [];
    window.actions = [];
    const log = console.log.bind(console);
    console.log = (...args) => { actions.push(args[0]); log(...args); };
    for (const group of groups) {
      for (const type of ['keydown', 'pointerdown', 'click']) {
        group.addEventListener(type, event => trusted.push([type, event.isTrusted]), true);
      }
    }
    groups.map(group => [group.role, group.ariaLabel, group.dataset.orientation, group.tabIndex])
  `);
  assert.deepEqual(groups, [
    ['group', 'History', 'horizontal', -1], ['group', 'Zoom', 'vertical', -1],
    ['group', 'Delivery', 'horizontal', -1],
  ]);
  const { nodes } = await send('Accessibility.getFullAXTree');
  const history = nodes.find(n => n.role.value === 'group' && n.name.value === 'History');
  assert(history, 'named History group');
  const redo = nodes.find(n => n.parentId === history.nodeId && n.role.value === 'button' && n.name.value === 'Redo');
  assert(redo?.properties.some(p => p.name === 'disabled' && p.value.value), 'Redo exposed as disabled');
  for (const width of [1200, 360]) {
    await send('Emulation.setDeviceMetricsOverride', {
      width, height: 800, deviceScaleFactor: 1, mobile: false,
    });
    await checkActions(send, evaluate);
    console.log(`Button Group passed trusted Chrome keyboard, pointer, disabled and geometry checks at ${width}px`);
  }
}

async function checkActions(send, evaluate) {
  assert(await evaluate(`
    trusted.length = actions.length = 0;
    groups[1].scrollIntoView({block:'center', behavior:'instant'});
    window.box = el => el.getBoundingClientRect();
    window.css = el => getComputedStyle(el);
    window.divider = groups[2].querySelector('[data-slot=button-group-separator]');
    buttons[1].disabled && buttons.every(b => b.type === 'button' && box(b).height === 36 &&
      box(b).left >= 0 && box(b).right <= innerWidth) &&
    box(buttons[0]).right === box(buttons[1]).left && box(buttons[1]).right === box(buttons[2]).left &&
    parseFloat(css(buttons[0]).borderTopLeftRadius) > 0 && css(buttons[0]).borderTopRightRadius === '0px' &&
    css(buttons[1]).borderLeftWidth === '0px' && css(buttons[1]).borderRadius === '0px' &&
    box(buttons[3]).bottom === box(buttons[4]).top && box(buttons[3]).width === box(buttons[4]).width &&
    css(buttons[3]).borderBottomRightRadius === '0px' && css(buttons[4]).borderTopWidth === '0px' &&
    divider.role === 'none' && box(divider).width === 1 && box(divider).height === box(buttons[5]).height
  `), 'joined edges and full-height decorative divider');
  async function click(i) {
    const point = await evaluate(`(() => {
      const b = box(buttons[${i}]);
      return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
    })()`);
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', { ...point, type, button: 'left', clickCount: 1 });
    }
  }
  async function key(code, windowsVirtualKeyCode, modifiers = 0) {
    const args = { code, key: code === 'Space' ? ' ' : code, windowsVirtualKeyCode, modifiers };
    await send('Input.dispatchKeyEvent', { ...args, type: 'keyDown', text: code === 'Enter' ? '\r' : '' });
    await send('Input.dispatchKeyEvent', { ...args, type: 'keyUp' });
  }
  await click(1);
  assert(await evaluate(`document.activeElement !== buttons[1] && trusted.some(([type]) => type === 'pointerdown') &&
    !trusted.some(([type]) => type === 'click')`),
    'disabled Redo receives neither focus nor click');
  await click(0);
  for (const i of [2, 3, 4, 5, 6]) {
    await key('Tab', 9);
    assert(await evaluate(`buttons[${i}].matches(':focus-visible') && Number(css(buttons[${i}]).zIndex) > 0 &&
      buttons.every((b, n) => n === ${i} || css(b).zIndex === 'auto')`), `focus ${i}`);
    if (i === 2) await key('Enter', 13);
    if (i === 3) await key('Space', 32);
  }
  await key('Tab', 9, 8);
  assert(await evaluate('document.activeElement === buttons[5]'), 'Shift-Tab skips the separator');
  await click(5);
  await click(6);
  assert.deepEqual(await evaluate('actions.filter(a => a.startsWith("Button Group: "))'),
    ['Undo', 'Reset', 'Zoom in', 'Send', 'Schedule'].map(name => 'Button Group: ' + name));
  assert(await evaluate("trusted.every(([, ok]) => ok) && ['keydown','pointerdown','click'].every(t => trusted.some(([k]) => k === t))"));
}
