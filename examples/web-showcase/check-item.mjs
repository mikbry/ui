import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkItem({ evaluate, send, origin }) {
  const resize = width => send('Emulation.setDeviceMetricsOverride', {
    width, height: 800, deviceScaleFactor: 1, mobile: width < 768,
  });
  const key = async (key, modifiers = 0) => {
    const code = key === ' ' ? 'Space' : key;
    const windowsVirtualKeyCode = { Space: 32, Enter: 13, Tab: 9 }[code];
    const args = { key, code, windowsVirtualKeyCode, modifiers };
    const text = key === 'Enter' ? '\r' : key === ' ' ? ' ' : '';
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, text, unmodifiedText: text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  };
  const click = async target => {
    const point = await evaluate(`(async () => {
      const el = ${target};
      el.scrollIntoView({block:'center', behavior:'instant'});
      // Let the scroll reach a rendered frame so input hit testing uses it.
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const {x,y,width,height} = el.getBoundingClientRect();
      return { x:x+width/2, y:y+height/2 };
    })()`);
    assert(await evaluate(`${target}.contains(document.elementFromPoint(${point.x}, ${point.y}))`), target);
    const args = { ...point, button: 'left', clickCount: 1 };
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...args });
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...args });
  };
  await resize(1024);
  await send('Page.navigate', { url: origin });
  const deadline = Date.now() + 10000;
  const entry = '#navigation-menu-example a[href="#item-preview"]';
  while (!await evaluate(`!!document.querySelector('${entry}')`)) {
    assert(Date.now() < deadline, 'Item listed under Components');
    await delay(50);
  }
  await evaluate(`
    window.entry = document.querySelector('${entry}');
    window.host = document.querySelector('#item-preview');
    window.rows = [...host.querySelectorAll('[data-slot=item]')];
    window.buttons = [...host.querySelectorAll('button')];
    window.report = () => host.querySelector('[role=status]').textContent;
    window.trusted = [];
    entry.addEventListener('click', event => { window.trustedEntry = event.isTrusted; });
    host.addEventListener('click', e => {
      if (e.target.closest('button')) trusted.push(e.isTrusted);
    });
    entry.closest('.mikui-navigation-item').querySelector('button').focus();
  `);
  await key('Enter');
  for (let i = 0; i < 4; i++) await key('Tab');
  assert(await evaluate('document.activeElement === entry'));
  await key('Enter');
  assert(await evaluate('window.trustedEntry && document.activeElement === host && location.hash === entry.hash'));
  assert.deepEqual(await evaluate('rows.map(r => [r.dataset.variant,r.dataset.size])'),
    [['outline', 'default'], ['muted', 'sm'], ['default', 'default']]);
  assert(await evaluate(`host.querySelector('[role=list]').children.length === 5 &&
    rows.every(r => r.role === 'listitem' && !r.hasAttribute('tabindex')) &&
    host.querySelectorAll('[data-slot=item-separator][role=none]').length === 2 &&
    buttons[1].disabled && !rows[1].querySelector('button, [tabindex]')`));
  // Typography also renders a three-entry list. Inspect the exact Item list.
  const { root } = await send('DOM.getDocument');
  const { nodeId } = await send('DOM.querySelector', {
    nodeId: root.nodeId, selector: '#item-preview [role=list]',
  });
  const { node } = await send('DOM.describeNode', { nodeId });
  const { nodes } = await send('Accessibility.getFullAXTree');
  const list = nodes.find(n => n.backendDOMNodeId === node.backendNodeId);
  assert.equal(list?.role.value, 'list');
  assert.equal(list.childIds.filter(id => nodes.some(c =>
    c.nodeId === id && c.role.value === 'listitem')).length, 3);
  const ids = new Set([list.nodeId]);
  for (const id of ids) {
    for (const child of nodes.find(n => n.nodeId === id).childIds ?? []) ids.add(child);
  }
  const scoped = nodes.filter(n => ids.has(n.nodeId));
  const controls = scoped.filter(n => n.role.value === 'button');
  assert.deepEqual(controls.map(n => n.name.value), ['Open', 'Share', 'Refresh']);
  assert(controls[1].properties.some(p => p.name === 'disabled' && p.value.value));
  assert(scoped.some(n => n.role.value === 'StaticText' && n.name.value === 'Offline copy'));
  await key('Tab');
  assert(await evaluate('document.activeElement === buttons[0] && buttons[0].matches(":focus-visible")'));
  await key('Enter');
  assert.equal(await evaluate('report()'), 'Open (1)');
  await key('Tab');
  assert(await evaluate('document.activeElement === buttons[2]'));
  await key(' ');
  assert.equal(await evaluate('report()'), 'Refresh (2)');
  // Tab can focus the next preview before smooth scrolling reveals it.
  await evaluate(`
    window.trigger = document.querySelector('#hover-card-preview button');
    buttons[2].scrollIntoView({block:'end', behavior:'instant'});
  `);
  assert(await evaluate('trigger.getBoundingClientRect().top >= innerHeight'));
  // The Field preview sits between Item and Hover Card.
  await key('Tab');
  assert(await evaluate("!!document.activeElement.closest('#field-preview')"));
  await evaluate(`[...document.querySelectorAll('#field-preview :is(input, textarea, select, button):not([disabled])')].at(-1).focus()`);
  await key('Tab');
  assert(await evaluate('document.activeElement === trigger'));
  await delay(900);
  assert(await evaluate(`document.getElementById(trigger.getAttribute('aria-describedby'))
    ?.matches('[data-slot=hover-card-content]')`), 'focused preview opens after scrolling');
  // The second Hover Card profile precedes the Native Select.
  await key('Tab');
  await key('Tab');
  assert(await evaluate('document.activeElement === document.querySelector("#native-select-example [name=fruit]")'));
  // Shift+Tab back through both Hover Card profiles to the last Item button.
  for (let i = 0; i < 3; i++) await key('Tab', 8);
  // The Field preview sits between Item and Hover Card.
  assert(await evaluate("!!document.activeElement.closest('#field-preview')"));
  await evaluate(`document.querySelector('#field-preview :is(input, textarea, select, button):not([disabled])').focus()`);
  await key('Tab', 8);
  await delay(400);
  assert(await evaluate(`document.activeElement === buttons[2] &&
    !trigger.hasAttribute('aria-describedby') && report() === 'Refresh (2)'`));
  await key('Tab', 8);
  assert(await evaluate('document.activeElement === buttons[0]'));
  for (const width of [1024, 360, 280]) {
    await resize(width);
    assert(await evaluate(`rows.every(row => {
      const bounds = row.getBoundingClientRect();
      return bounds.left >= 0 && bounds.right <= innerWidth &&
        [...row.querySelectorAll('[data-slot], button')].every(el => {
          const r = el.getBoundingClientRect();
          return r.width > 0 && r.left >= bounds.left && r.right <= bounds.right &&
            r.top >= bounds.top && r.bottom <= bounds.bottom && el.scrollWidth <= el.clientWidth + 1;
        });
    })`), `Item contents inside rows at ${width}px`);
    const stacked = await evaluate(`buttons[0].getBoundingClientRect().top >=
      rows[0].querySelector('[data-slot=item-content]').getBoundingClientRect().bottom`);
    assert.equal(stacked, width < 768);
  }
  // Give the status a moment to show the click (bounded), then compare.
  const reportAfterClick = async expected => {
    const until = Date.now() + 2000;
    while (await evaluate('report()') !== expected && Date.now() < until) await delay(25);
    return evaluate('report()');
  };
  await click('buttons[1]');
  await click('rows[1]');
  assert.equal(await reportAfterClick('Refresh (2)'), 'Refresh (2)');
  await click('buttons[0]');
  assert.equal(await reportAfterClick('Open (3)'), 'Open (3)');
  assert.deepEqual(await evaluate('trusted'), [true, true, true]);

  // A fresh fragment load must reach Item even as the other previews mount.
  await send('Page.navigate', { url: 'about:blank' });
  await send('Page.navigate', { url: origin + '/#item-preview' });
  const directDeadline = Date.now() + 10000;
  while (!await evaluate(`(() => {
    const host = document.querySelector('#item-preview');
    if (!host?.querySelector('button') || document.activeElement !== host) return false;
    const title = host.querySelector('h2').getBoundingClientRect();
    return title.top >= 0 && title.bottom <= innerHeight;
  })()`)) {
    assert(Date.now() < directDeadline, 'direct Item link focuses the visible preview');
    await delay(50);
  }
  await key('Tab');
  assert(await evaluate("document.activeElement === document.querySelector('#item-preview button')"));
  await key('Enter');
  assert.equal(await evaluate("document.querySelector('#item-status').textContent"), 'Open (1)');
}
