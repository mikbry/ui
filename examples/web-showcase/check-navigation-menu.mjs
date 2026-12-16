import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkNavigationMenu({ evaluate, send, origin }) {
  const resize = width => send('Emulation.setDeviceMetricsOverride', {
    width, height: 900, deviceScaleFactor: 1, mobile: width < 768,
  });
  const until = async (test, message) => {
    const end = Date.now() + 5000;
    while (Date.now() < end) {
      if (await test()) return;
      await delay(25);
    }
    assert.fail(message);
  };
  const nav = '#navigation-menu-example nav';
  const rtl = '#navigation-menu-rtl nav';
  const learn = `${nav} .mikui-navigation-item:nth-child(1) button`;
  const components = `${nav} .mikui-navigation-item:nth-child(2) button`;
  const direct = `${nav} .mikui-navigation-item:nth-child(3) a`;
  const overview = `${nav} a[href="#navigation-menu-showcase"]`;
  const resizable = `${nav} a[href="#resizable-preview"]`;
  const q = selector => `document.querySelector(${JSON.stringify(selector)})`;
  const expanded = selector => evaluate(`${q(selector)}.getAttribute('aria-expanded') === 'true'`);
  const focus = selector => evaluate(`${q(selector)}.focus()`);
  const active = selector => evaluate(`document.activeElement === ${q(selector)}`);
  const center = selector => evaluate(`(() => {
    const {x,y,width,height} = ${q(selector)}.getBoundingClientRect();
    return { x: x + width / 2, y: y + height / 2 };
  })()`);
  const move = point => send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
  const click = async point => {
    const args = { ...point, button: 'left', clickCount: 1 };
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...args });
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...args });
  };
  const codes = { Tab: 9, Enter: 13, Escape: 27, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Home: 36, End: 35, ' ': 32 };
  const key = async (key, modifiers = 0) => {
    const args = { key, code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode: codes[key], modifiers };
    const text = key === 'Enter' ? '\r' : key === ' ' ? ' ' : '';
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, text, unmodifiedText: text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  };
  const orientation = value => evaluate(`${q(nav)}.dataset.orientation === '${value}'`);

  await resize(1024);
  const navigation = await send('Page.navigate', { url: origin });
  assert(!navigation.errorText, navigation.errorText);
  await until(() => evaluate(`!!${q(nav)}`), 'grouped showcase mounts Navigation Menu');
  assert(await orientation('horizontal'));
  assert(await evaluate(`(() => {
    const menu = ${q(nav)}, button = ${q(learn)}, panel = document.getElementById(button.getAttribute('aria-controls'));
    return menu.matches('nav[aria-label="Showcase navigation"]') &&
      !menu.querySelector('[role=menu], [role=menubar]') &&
      panel.hidden && panel.getAttribute('aria-labelledby') === button.id &&
      ${q(overview)}.getAttribute('aria-current') === 'page' &&
      new Set([...document.querySelectorAll('.mikui-navigation-control[id]')].map(e => e.id)).size === 4;
  })()`));

  await focus(learn);
  await focus(overview);
  assert(await active(learn), 'hidden panel cannot take focus');
  await key('ArrowDown');
  assert(await active(overview));
  assert(await expanded(learn));
  await key('End');
  assert(await active(resizable));
  await key('Escape');
  assert(await active(learn));
  assert(!await expanded(learn));
  await key('ArrowRight');
  assert(await active(components));
  await key(' ');
  assert(await expanded(components));
  await key('Tab');
  assert(await active(`${nav} a[href="#sidebar-showcase"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#data-table-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#kbd-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#item-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#field-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#hover-card-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#native-select-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#project-name"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#typography-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#avatar-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#slider-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#toggle-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#toggle-group-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#chart-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#context-menu-preview"]`));
  await key('Tab');
  assert(await active(direct));
  assert(!await expanded(components));
  await key('Tab', 8);
  assert(await active(components), 'closed panel does not enter reverse Tab order');

  const rtlLearn = `${rtl} .mikui-navigation-item:first-child button`;
  await focus(rtlLearn);
  await key('ArrowLeft');
  assert(await active(`${rtl} .mikui-navigation-item:nth-child(2) button`));
  await focus(learn);
  await key('Enter');
  await key('Tab');
  await key('Enter');
  assert(await evaluate("location.hash === '#navigation-menu-showcase'"));
  assert(!await expanded(learn));

  // Wait for the anchor's smooth scroll before sampling pointer coordinates.
  await until(() => evaluate(`${q('#navigation-menu-showcase')}.getBoundingClientRect().top === 0`),
    'navigation anchor scroll settles');
  const outside = { x: 2, y: 2 };
  await move(await center(learn));
  assert(await expanded(learn));
  await move(await center(components));
  assert(await expanded(components));
  assert(!await expanded(learn));
  await move(await center(`${nav} a[href="#sidebar-showcase"]`));
  assert(await expanded(components), 'pointer can enter the panel');
  await move(outside);
  assert(!await expanded(components));
  await click(await center(learn));
  assert(await expanded(learn));
  await move(outside);
  assert(await expanded(learn), 'clicked disclosure stays open');
  await click(outside);
  assert(!await expanded(learn));

  await focus(learn);
  await key('ArrowDown');
  await evaluate(`window.originalLink = ${q(overview)}`);
  await resize(390);
  await until(() => orientation('vertical'), 'compact navigation layout');
  assert(await active(overview));
  assert(await evaluate(`originalLink === ${q(overview)} && originalLink.getBoundingClientRect().right <= innerWidth`));
  await key('ArrowLeft');
  assert(await active(learn));
  await move(await center(components));
  assert(!await expanded(components), 'compact layout ignores mouse hover');
  await click(await center(learn));
  assert(await expanded(learn));
  const point = await center(components);
  await move(point);
  await evaluate(`window.menuPress = [];
    for (const type of ['pointerdown', 'pointerup', 'click']) {
      ${q(components)}.addEventListener(type, event => {
        if (event.isTrusted) menuPress.push(event.type);
      }, { once: true });
    }`);
  const press = { ...point, button: 'left', clickCount: 1 };
  await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...press });
  assert(await active(components), 'pointer press focuses the next trigger');
  assert(await expanded(learn), 'focus during a press keeps the inline panel in place');
  assert.deepEqual(await center(components), point, 'pressed trigger stays under the pointer');
  await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...press });
  assert.deepEqual(await evaluate('menuPress'), ['pointerdown', 'pointerup', 'click']);
  assert(!await expanded(learn));
  assert(await expanded(components));
  await key('Tab');
  assert(await active(`${nav} a[href="#sidebar-showcase"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#data-table-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#kbd-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#item-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#field-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#hover-card-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#native-select-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#project-name"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#typography-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#avatar-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#slider-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#toggle-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#toggle-group-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#chart-preview"]`));
  await key('Tab');
  assert(await active(`${nav} a[href="#context-menu-preview"]`));
  await key('Tab');
  assert(await active(direct));
  assert(!await expanded(components), 'ordinary compact focus changes still dismiss');
  const touch = await center(components);
  await send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [touch] });
  await send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  assert(await expanded(components));
  await focus(components);
  await key('ArrowRight');
  assert(await active(`${nav} a[href="#sidebar-showcase"]`));

  await evaluate(`(async () => {
    window.oldMenu = ${q(nav)};
    window.oldTrigger = ${q(components)};
    (await import('/pkg/web_showcase.js')).unmount_navigation_menus();
    document.body.append(oldMenu);
    oldTrigger.click();
  })()`);
  assert(await evaluate("oldTrigger.getAttribute('aria-expanded') === 'true'"), 'detached owner removes the old trigger listener');
  await resize(1024);
  assert(await evaluate("oldMenu.dataset.orientation === 'vertical'"), 'detached owner removes the media listener');
}
