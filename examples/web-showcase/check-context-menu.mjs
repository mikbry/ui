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
  const focused = target => evaluate(`document.activeElement === ${target}`);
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
}
