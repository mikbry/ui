import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

// Run with examples/dialog-dom/check.mjs --context-menu after building web-showcase.
export async function checkContextMenu({ evaluate, send, origin }) {
  const size = height => send('Emulation.setDeviceMetricsOverride', {
    width: 800, height, deviceScaleFactor: 1, mobile: false,
  });
  await size(600);
  const navigation = await send('Page.navigate', { url: origin });
  assert(!navigation.errorText, navigation.errorText);
  const deadline = Date.now() + 10000;
  while (!await evaluate('!!document.querySelector(".context-menu-trigger")') && Date.now() < deadline) await delay(30);
  assert(await evaluate('!!document.querySelector(".context-menu-trigger")'), 'grouped showcase mounts Context Menu');
  await evaluate(`
    window.trigger = document.querySelector('.context-menu-trigger');
    window.menu = trigger.nextElementSibling;
    window.rows = [...menu.children];
    window.viewMenu = [...document.querySelectorAll('.mikui-menubar-trigger')].find(t => t.textContent === 'View');
    window.commands = [];
    window.trusted = [];
    for (const type of ['contextmenu','keydown']) trigger.addEventListener(type, e => trusted.push(e.isTrusted));
    const log = console.log;
    console.log = (...args) => { if (/^Context command /.test(args[0])) commands.push(args[0]); log(...args); };
    window.center = () => trigger.scrollIntoView({block:'center',behavior:'instant'});
    center();
  `);
  const key = async (key, windowsVirtualKeyCode, modifiers = 0, autoRepeat = false) => {
    const args = { key, code: key, windowsVirtualKeyCode, modifiers };
    await send('Input.dispatchKeyEvent', { type:'keyDown', ...args, autoRepeat });
    await send('Input.dispatchKeyEvent', { type:'keyUp', ...args });
  };
  const center = target => evaluate(`(() => {
      const r = (${target}).getBoundingClientRect();
      return {x:Math.floor(r.x+r.width/2),y:Math.floor(r.y+r.height/2)};
  })()`);
  const click = async (target, button = 'left') => {
    const {x,y} = await center(target);
    const args = {x, y, button, clickCount:1};
    await send('Input.dispatchMouseEvent', {type:'mouseMoved', x, y});
    await send('Input.dispatchMouseEvent', {type:'mousePressed', ...args});
    await send('Input.dispatchMouseEvent', {type:'mouseReleased', ...args});
    return {x,y};
  };
  const focused = target => evaluate(`(${target}).getRootNode().activeElement === ${target}`);
  const open = () => evaluate('trigger.ariaExpanded === "true" && !!menu.getClientRects().length');
  assert(await evaluate(`trigger.closest('#context-menu-preview') &&
    document.querySelector('a[href="#context-menu-preview"]') &&
    document.getElementById(trigger.getAttribute('aria-controls')) === menu &&
    menu.getAttribute('aria-labelledby') === trigger.id`));
  await click('trigger');
  assert(!await open());
  const point = await click('trigger','right');
  assert(await open());
  const rect = await evaluate('menu.getBoundingClientRect().toJSON()');
  assert(Math.abs(rect.x - point.x - 2) <= 1 && Math.abs(rect.y - point.y) <= 1, JSON.stringify({rect,point}));
  assert(await focused('menu'));
  assert(await evaluate(`rows[0].disabled && rows[0].ariaDisabled === 'true' &&
    rows.every(row => row.getAttribute('role') === 'menuitem' && row.tabIndex === -1)`));
  await key('ArrowDown',40);
  assert(await focused('rows[1]'));
  await key('ArrowDown',40);
  assert(await focused('rows[3]'));
  await key('Enter',13,0,true);
  assert(await open());
  await key('Enter',13);
  assert(await focused('trigger') && !await open());
  assert.deepEqual(await evaluate('commands'), ['Context command 3']);
  await key('F10',121);
  assert(!await open());
  await key('F10',121,8);
  assert(await focused('rows[1]'));
  const anchor = await evaluate('trigger.getBoundingClientRect().toJSON()');
  const box = await evaluate('menu.getBoundingClientRect().toJSON()');
  assert(Math.abs(box.x - anchor.x - 2) < 1 && Math.abs(box.y - anchor.bottom) < 1);
  await key('Escape',27);
  assert(await focused('trigger') && !await open());
  await key('ContextMenu',93);
  assert(await focused('rows[1]'));
  await click('rows[2]');
  assert(await open());
  // Releasing over another row cannot transfer a primary press.
  const press = {button:'left', clickCount:1};
  await send('Input.dispatchMouseEvent', {type:'mousePressed', ...press, ...await center('rows[1]')});
  await send('Input.dispatchMouseEvent', {type:'mouseMoved', buttons:1, ...await center('rows[3]')});
  await send('Input.dispatchMouseEvent', {type:'mouseReleased', ...press, ...await center('rows[3]')});
  assert(await open());
  assert.deepEqual(await evaluate('commands'), ['Context command 3']);
  await click('rows[1]');
  assert.deepEqual(await evaluate('commands'), ['Context command 3','Context command 1']);
  assert(await focused('trigger'));
  await key('Enter',13);
  assert(await open());
  await evaluate(`window.outside = document.createElement('button');
    outside.style='position:fixed;left:2px;top:2px;z-index:60';
    outside.textContent='Outside';document.body.appendChild(outside)`);
  await click('outside');
  assert(!await open() && await focused('outside'));
  await click('viewMenu');
  assert(await evaluate('viewMenu.ariaExpanded === "true"'));
  await click('trigger','right');
  assert(await open() && await evaluate('viewMenu.ariaExpanded === "false"'));
  await click('viewMenu');
  assert(!await open() && await evaluate('viewMenu.ariaExpanded === "true"'));
  await key('Escape',27);
  await evaluate("trigger.style.cssText = 'position:fixed;right:4px;bottom:4px'");
  const corner = await click('trigger','right');
  const flipped = await evaluate('menu.getBoundingClientRect().toJSON()');
  assert(Math.abs(flipped.right - corner.x + 2) <= 1 && flipped.bottom <= 600);
  await key('Escape',27);
  await evaluate('trigger.style.cssText = ""');
  await size(110);
  await evaluate('center()');
  await click('trigger','right');
  await key('ArrowUp',38);
  assert(await focused('rows[3]'));
  const last = await evaluate('rows[3].getBoundingClientRect().toJSON()');
  assert(last.bottom <= 111 && last.y >= 0, JSON.stringify(last));
  await key('Escape',27);
  assert(await evaluate('trusted.length >= 5 && trusted.every(Boolean)'));
  console.log({point,rect,anchor,box,corner,flipped,last});

  await size(600);
  await evaluate(`window.wrapper = trigger.parentElement;
    wrapper.style.cssText = 'position:fixed;left:64px;top:80px;width:160px;height:40px;' +
      'overflow:hidden;transform:translate(24px, 16px) scale(.8);transform-origin:top left'`);
  const transformed = await click('trigger', 'right');
  const bounds = () => evaluate('menu.getBoundingClientRect().toJSON()');
  const pointerBox = await bounds();
  assert(Math.abs(pointerBox.x - transformed.x - 2) <= 1 && Math.abs(pointerBox.y - transformed.y) <= 1,
    JSON.stringify({ transformed, pointerBox }));
  await click('rows[3]');
  assert(await focused('trigger'));
  assert.deepEqual(await evaluate('commands.splice(0)'), ['Context command 3','Context command 1','Context command 3']);
  await key('F10', 121, 8);
  const button = await evaluate('trigger.getBoundingClientRect().toJSON()');
  const keyboardBox = await bounds();
  assert(Math.abs(keyboardBox.x - button.left - 2) <= 1 && Math.abs(keyboardBox.y - button.bottom) <= 1);
  await evaluate('outside.focus()');
  assert(!await open() && await focused('outside'), 'programmatic departure dismisses without taking focus');
  await evaluate("wrapper.style.left = '700px'; wrapper.style.top = '540px'");
  const edge = await click('trigger', 'right');
  const clamped = await bounds();
  assert(Math.abs(clamped.right - edge.x + 2) <= 1 && clamped.bottom <= 600 && clamped.top >= 0);
  await key('Escape', 27);
  await key('F10', 121, 8);
  const keyboardEdge = await bounds();
  const edgeTrigger = await evaluate('trigger.getBoundingClientRect().toJSON()');
  assert(Math.abs(keyboardEdge.right - edgeTrigger.left + 2) <= 1 && keyboardEdge.bottom <= 600);
  await evaluate('trigger.focus()');
  assert(await open() && await focused('trigger'));
  await evaluate('outside.focus()');
  assert(!await open() && await focused('outside'));
  console.log({ transformed, pointerBox, keyboardBox, clamped });

  // Move an already rendered menu. The owning root is only known at invocation.
  await evaluate(`window.host = document.createElement('div');
    document.body.append(host);
    window.shadow = host.attachShadow({mode:'closed'});
    wrapper.style.cssText = 'position:fixed;left:60px;top:90px';
    shadow.append(wrapper);
    window.peer = document.createElement('button');
    peer.textContent = 'Peer';
    peer.style.cssText = 'position:fixed;left:430px;top:90px';
    shadow.append(peer)`);
  await click('trigger', 'right');
  assert(await focused('menu'));
  await key('ArrowDown', 40);
  assert(await focused('rows[1]'));
  await key('ArrowUp', 38);
  assert(await focused('rows[3]'));
  await key('Escape', 27);
  assert(!await open() && await focused('trigger'));
  await key('ContextMenu', 93);
  await click('rows[1]');
  assert(!await open() && await focused('trigger'));
  await key('F10', 121, 8);
  await key('ArrowDown', 40);
  await key('Enter', 13);
  assert(!await open() && await focused('trigger'));
  assert.deepEqual(await evaluate('commands'), ['Context command 1', 'Context command 3']);
  await key('Enter', 13);
  await evaluate('peer.focus()');
  assert(!await open() && await focused('peer'));
  await click('trigger', 'right');
  await click('peer');
  assert(!await open() && await focused('peer'));
  await click('trigger', 'right');
  await evaluate('outside.focus()');
  assert(!await open() && await focused('outside'));
  assert.deepEqual(await evaluate('commands'), ['Context command 1', 'Context command 3']);

  // Keep the secondary press from dismissing via an incidental focusout.
  // Only a hit on the bare host skips shadow capture entirely.
  await evaluate(`
    host.style.cssText = 'position:fixed;left:540px;top:200px;width:120px;height:120px;z-index:60';
    window.hostPress = [];
    shadow.addEventListener('pointerdown', () => hostPress.push('shadow'), true);
  `);
  const closed = () => evaluate('trigger.ariaExpanded === "false" && menu.hidden && !menu.matches(":popover-open")');
  const listenerCounts = async () => (await send('Runtime.evaluate', {
    expression: `[document, host, shadow, wrapper, menu, window, window.outerHost, window.outerRoot]
      .filter(Boolean).map(node => Object.values(getEventListeners(node)).flat().length)`,
    includeCommandLineAPI: true, returnByValue: true,
  })).result.value;
  const initialCounts = await listenerCounts();
  assert.equal(initialCounts.length, 6);
  for (const stop of [false, true]) {
    await click('trigger', 'right');
    assert(await focused('menu'));
    await evaluate(`hostPress.length = 0;
      host.addEventListener('contextmenu', e => e.stopImmediatePropagation(), { capture:true, once:true });
      host.addEventListener('pointerdown', e => {
        hostPress.push([e.target === host, shadow.elementFromPoint(e.clientX, e.clientY) === host, e.isTrusted, e.button]);
        e.preventDefault();
        if (${stop}) e.stopImmediatePropagation();
      }, { capture:true, once:true })`);
    const args = { ...await center('host'), button:'right', clickCount:1 };
    await send('Input.dispatchMouseEvent', { type:'mousePressed', ...args });
    await evaluate('new Promise(resolve => setTimeout(resolve, 0))');
    assert.deepEqual(await evaluate('hostPress'), [[true, true, true, 2]]);
    assert(await closed(), 'secondary press on the host dismisses');
    await send('Input.dispatchMouseEvent', { type:'mouseReleased', ...args });
  }

  await click('trigger');
  await key('F10', 121, 8);
  assert(await focused('rows[1]'));
  await evaluate('trigger.focus()');
  assert(await open() && await focused('trigger'));
  assert.notDeepEqual(await listenerCounts(), initialCounts);
  await evaluate('menu.remove(); trigger.after(menu)');
  assert(await closed() && await focused('trigger'), 'removal clears the open state without stealing focus');
  assert.deepEqual(await listenerCounts(), initialCounts, 'removal retires open listeners');
  await key('F10', 121, 8);
  assert(await open() && await focused('rows[1]') && await evaluate('menu.matches(":popover-open")'));
  await key('ArrowDown', 40);
  assert(await focused('rows[3]'), 'one handler advances once after reinsertion');
  await key('Escape', 27);

  // The host can also explicitly dismiss while focus stays on the trigger.
  await key('F10', 121, 8);
  assert(await focused('rows[1]'));
  await evaluate(`trigger.focus(); menu.hidePopover();
    new Promise(resolve => menu.addEventListener('toggle', () => resolve(), { once:true }))`);
  assert(await closed() && await focused('trigger'));
  assert.deepEqual(await listenerCounts(), initialCounts);

  await evaluate(`
    window.previous = peer.cloneNode(true);
    previous.textContent = 'Previous';
    previous.style.left = '320px';
    wrapper.before(previous);
    window.tabs = [];
    shadow.addEventListener('keydown', e => {
      if (e.key === 'Tab') tabs.push([e.isTrusted, e.shiftKey, e.defaultPrevented]);
    });
  `);
  for (const [modifiers, destination] of [[0, 'peer'], [8, 'previous']]) {
    await click('trigger');
    await key('F10', 121, 8);
    assert(await focused('rows[1]'));
    await key('Tab', 9, modifiers);
    assert(await closed() && await focused(destination), `Tab should leave the menu for ${destination}`);
  }
  assert.deepEqual(await evaluate('tabs'), [[true, false, false], [true, true, false]]);

  // Isolate silent top-layer removal from focusout and the opening toggle.
  await evaluate(`
    window.plain = document.createElement('div');
    window.outerHost = document.createElement('div');
    window.outerRoot = outerHost.attachShadow({mode:'closed'});
    document.body.append(plain);
    plain.append(outerHost);
    outerRoot.append(host);
    for (const root of [shadow, plain]) {
      root.addEventListener('focusout', e => e.stopPropagation(), true);
    }
    window.opens = 0;
    menu.addEventListener('beforetoggle', e => { if (e.newState === 'open') opens++; });
    menu.addEventListener('toggle', e => { if (e.newState === 'open') shown.resolve(); });
  `);
  const idle = await listenerCounts();
  for (const target of ['wrapper', 'host', 'outerHost', 'plain']) {
    if (target === 'plain') await evaluate('plain.append(wrapper)');
    await evaluate('window.shown = Promise.withResolvers(); trigger.focus()');
    await key('F10', 121, 8);
    await evaluate('shown.promise');
    const active = await listenerCounts();
    assert.notDeepEqual(active, idle);
    await evaluate(`(() => {
      const sibling = document.createElement('div');
      ${target}.after(sibling);
      sibling.remove();
    })()`);
    assert(await open() && await focused('rows[1]'), 'unrelated sibling mutations preserve the menu');
    await evaluate(`(() => {
      const node = ${target}, parent = node.parentNode, next = node.nextSibling;
      node.remove();
      parent.insertBefore(node, next);
    })()`);
    const state = await evaluate('({expanded:trigger.ariaExpanded, hidden:menu.hidden, top:menu.matches(":popover-open")})');
    const after = await listenerCounts();
    console.log({target, state, idle, active, after});
    assert.deepEqual(state, {expanded:'false', hidden:true, top:false}, `${target} cleanup before input`);
    assert.deepEqual(after, idle);
    await evaluate('trigger.focus(); opens = 0');
    await key('F10', 121, 8);
    assert(await open() && await focused('rows[1]') && await evaluate('menu.matches(":popover-open")'));
    assert.deepEqual(await listenerCounts(), active);
    await key('ArrowDown', 40);
    const handoff = await evaluate(`({opens, highlighted:rows.flatMap((row, i) =>
      row.classList.contains('command-item-highlighted') ? [i] : [])})`);
    console.log({target, handoff});
    assert.deepEqual(handoff, {opens:1, highlighted:[3]});
    assert(await focused('rows[3]'));
    await key('Escape', 27);
    assert(await closed() && await focused('trigger'));
    assert.deepEqual(await listenerCounts(), idle);
  }
  assert(await evaluate('trusted.every(Boolean)'));
  assert.deepEqual(await evaluate('commands'), ['Context command 1', 'Context command 3']);
}
