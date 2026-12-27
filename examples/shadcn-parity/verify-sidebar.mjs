// Drive the Sidebar with real pointer and keyboard input, wide and narrow.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const codes = {Enter: 13, Escape: 27, Home: 36, ArrowDown: 40, b: 66};
const shownHelpers = `
  const shown = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden';
  const named = (root, text) => [...root.querySelectorAll('button, a')].filter(shown).find(e => e.textContent.trim().startsWith(text));`;
const hosts = {
  'mikui.html': {
    trigger: "document.querySelector('.sidebar-trigger')",
    nav: "document.querySelector('.mikui-sidebar-nav')",
    wide: "!document.querySelector('.mikui-sidebar-slot').hidden",
  },
  'viewer-reference/index.html': {
    trigger: "document.querySelector('[data-slot=sidebar-trigger]')",
    nav: "(document.querySelector('[data-mobile=true]') ?? document.querySelector('[data-slot=sidebar-container]'))",
    wide: "document.querySelector('[data-slot=sidebar][data-state]').dataset.state === 'expanded'",
  },
};

async function verify(cdp, path, width, theme) {
  const context = `${path} ${width}px ${theme}`;
  const {trigger, nav, wide} = hosts[path];
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  async function until(expression, message) {
    for (let attempt = 0; attempt < 60; attempt++) {
      const result = await read(expression);
      if (result) return result;
      await delay(50);
    }
    assert.fail(`${context} ${message}`);
  }
  async function key(key, modifiers = 0) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {type, key, code: key === 'b' ? 'KeyB' : key, modifiers,
        windowsVirtualKeyCode: codes[key], ...(type === 'keyDown' && key === 'Enter' ? {text: '\r'} : {})});
    }
    await delay(150);
  }
  async function click(element) {
    const point = await until(`(() => {${shownHelpers} const e = ${element}; if (!shown(e)) return null;
      e.scrollIntoView({block: 'nearest'}); const b = e.getBoundingClientRect();
      return {x: b.x + b.width / 2, y: b.y + b.height / 2}})()`, `missing ${element}`);
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
    }
    await delay(300);
  }
  const visible = text => read(`(() => {${shownHelpers} const root = ${nav}; return !!root && !!named(root, '${text}')})()`);
  const menus = "[...document.querySelectorAll('[role=menu]')].filter(e => e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden').map(e => e.textContent).join('|')";
  async function destinations() {
    const tags = await read(`(() => {${shownHelpers} const root = ${nav};
      return ['History', 'Design Engineering', 'Playground', 'More', 'Acme Inc'].map(text => {
        const e = named(root, text); return [e.tagName, e.getAttribute('href')]})})()`);
    assert.deepEqual(tags, [['A', '#'], ['A', '#'], ['BUTTON', null], ['BUTTON', null], ['BUTTON', null]],
      `${context} destinations are links`);
    await read(`(() => {${shownHelpers} const a = named(${nav}, 'History'); window.followed = 0;
      a.addEventListener('click', () => window.followed++); a.focus();})()`);
    await key('Enter');
    assert.equal(await read('window.followed'), 1, `${context} Enter follows a link`);
  }
  // Neutral Sidebar tokens from the pinned theme.
  async function colors() {
    if (path === 'mikui.html') return;
    const found = await read(`(() => {const root = ${nav};
      const panel = root.matches('[data-mobile=true]') ? root : root.querySelector('[data-slot=sidebar-inner]');
      return [panel, root.querySelector('.bg-sidebar-primary')].map(e => getComputedStyle(e).backgroundColor)})()`);
    assert.deepEqual(found, theme === 'dark'
      ? ['oklch(0.205 0 0)', 'oklch(0.488 0.243 264.376)']
      : ['oklch(0.985 0 0)', 'oklch(0.205 0 0)'], `${context} sidebar colors`);
  }
  async function sectionsAndMenu() {
    await destinations();
    await colors();
    assert.equal(await visible('History'), true, `${context} Playground starts open`);
    assert.equal(await visible('Genesis'), false, `${context} Models starts closed`);
    await click(`named(${nav}, 'Models')`);
    assert.equal(await visible('Genesis'), true, `${context} Models opens`);
    await read(`(() => {${shownHelpers} named(${nav}, 'Models').focus()})()`);
    await key('Enter');
    assert.equal(await visible('Genesis'), false, `${context} Enter closes Models`);
    await click(`named(${nav}, 'Acme Inc')`);
    const open = await until(menus, 'team menu opens');
    assert.match(open, /Acme Corp\./, context);
    await key('Escape');
    await until(`!(${menus})`, 'team menu closes');
    // Pointer selection renames the trigger, as in the reference.
    await click(`named(${nav}, 'Acme Inc')`);
    await click(`[...document.querySelectorAll('[role^=menuitem]')]
      .find(e => e.getClientRects().length && e.textContent.trim().startsWith('Acme Corp.'))`);
    await until(`!(${menus})`, 'pointer selection closes the menu');
    await until(`(() => {${shownHelpers} return !!named(${nav}, 'Acme Corp.')})()`, 'pointer selection relabels');
    assert.equal(await visible('Acme Inc'), false, `${context} old team label`);
    // Keyboard selection: open on the trigger, move to the third team, Enter.
    await read(`(() => {${shownHelpers} named(${nav}, 'Acme Corp.').focus()})()`);
    await key('Enter');
    await until(menus, 'keyboard opens the team menu');
    // A resting pointer can highlight an item, so start from the first one.
    for (const name of ['Home', 'ArrowDown', 'ArrowDown', 'Enter']) await key(name);
    await until(`!(${menus})`, 'keyboard selection closes the menu');
    await until(`(() => {${shownHelpers} return !!named(${nav}, 'Evil Corp.')})()`, 'keyboard selection relabels');
  }

  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 760, deviceScaleFactor: 1, mobile: false});
  await read('void (window.beforeReload = true)');
  await cdp.send('Page.reload');
  // As long as the first load may take. A read fails while the page changes.
  const ready = `!window.beforeReload && document.documentElement?.dataset.smoke === 'pass'`;
  for (const end = Date.now() + 30000; !await read(ready).catch(() => false); await delay(50)) {
    assert(Date.now() < end, `${context} page is ready again`);
  }
  await delay(900);
  assert.equal(await read("!!document.querySelector('html.dark, body.dark')"), theme === 'dark', context);
  if (width >= 768) {
    assert.equal(await read(wide), true, `${context} starts expanded`);
    await sectionsAndMenu();
    await click(trigger);
    assert.equal(await read(wide), false, `${context} trigger collapses`);
    await click(trigger);
    assert.equal(await read(wide), true, `${context} trigger expands`);
    await read(`${trigger}.focus()`);
    for (const expected of [false, true]) {
      await key('b', 2);
      assert.equal(await read(wide), expected, `${context} shortcut`);
    }
  } else {
    assert.equal(await visible('Acme Inc'), false, `${context} starts closed`);
    await click(trigger);
    await until(`(() => {${shownHelpers} const root = ${nav}; return !!root && !!named(root, 'Acme Inc')})()`, 'mobile opens');
    await sectionsAndMenu();
    await key('Escape');
    await delay(400);
    assert.equal(await visible('Evil Corp.'), false, `${context} Escape closes`);
    assert.equal(await read(`document.activeElement === ${trigger}`), true, `${context} focus returns`);
  }
  assert.equal(await read('document.documentElement.scrollWidth <= document.documentElement.clientWidth'), true, context);
}

try {
  for (const path of Object.keys(hosts)) {
    for (const width of [320, 840]) {
      for (const theme of ['light', 'dark']) {
        await withPage(`${origin}/${path}?component=sidebar&theme=${theme}`, async cdp => {
          await delay(300);
          await verify(cdp, path, width, theme);
        });
      }
    }
  }
  await withPage(`${origin}/index.html?component=sidebar`, async cdp => {
    let pane;
    for (let attempt = 0; attempt < 100 && !pane?.[1]; attempt++) {
      await delay(100);
      pane = await evaluate(cdp, `(() => {
        const doc = document.querySelectorAll('iframe')[2]?.contentDocument;
        return [doc?.documentElement?.dataset.smoke, doc?.querySelector('[data-gap=sidebar]')?.textContent ?? ''];
      })()`);
    }
    assert.equal(pane[0], 'gap');
    assert.match(pane[1], /no Sidebar mount/);
  });
  console.log('Verified Sidebar');
} finally {
  closeServer();
}
