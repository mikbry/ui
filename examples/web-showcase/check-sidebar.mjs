import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

// Run with the grouped showcase built, via examples/dialog-dom/check.mjs --sidebar.
export async function checkSidebar({ evaluate, send, origin }) {
  const resize = width => send('Emulation.setDeviceMetricsOverride', {
    width, height: 820, deviceScaleFactor: 1, mobile: width < 768,
  });
  const until = async (test, message) => {
    const end = Date.now() + 5000;
    while (Date.now() < end) {
      if (await test()) return;
      await delay(25);
    }
    assert.fail(message);
  };
  const scope = side => `#sidebar-${side}-scope`;
  const trigger = side => `#sidebar-${side}-trigger`;
  const close = side => `${scope(side)} [data-dialog-close]`;
  const nav = side => `${scope(side)} nav`;
  const leftLink = '#sidebar-left-content a:first-child';
  const rightLink = '#sidebar-right-content a:first-child';
  const editor = '#sidebar-filter';
  const q = selector => `document.querySelector(${JSON.stringify(selector)})`;
  const expanded = side => evaluate(`${q(trigger(side))}.getAttribute('aria-expanded') === 'true'`);
  const modal = side => evaluate(`!!${q(`${scope(side)} dialog:modal`)}`);
  const active = selector => evaluate(`document.activeElement === ${q(selector)}`);
  const focus = selector => evaluate(`${q(selector)}.focus()`);
  const rect = selector => evaluate(`${q(selector)}.getBoundingClientRect().toJSON()`);
  const clickAt = async (x, y) => {
    const args = { x, y, button: 'left', clickCount: 1 };
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...args });
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...args });
  };
  const click = async selector => {
    const { x, y, width, height } = await rect(selector);
    await clickAt(x + width / 2, y + height / 2);
  };
  const keys = {
    b: ['KeyB', 66], Tab: ['Tab', 9], Escape: ['Escape', 27], Enter: ['Enter', 13],
    ' ': ['Space', 32],
  };
  const key = async (key, modifiers = 0, autoRepeat = false) => {
    const [code, windowsVirtualKeyCode] = keys[key];
    const args = { key, code, windowsVirtualKeyCode, modifiers };
    const text = key === 'Enter' ? '\r' : key === ' ' ? ' ' : '';
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, text, unmodifiedText: text, autoRepeat });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  };
  const shortcut = async (consumed, modifiers = 2, autoRepeat = false) => {
    await key('b', modifiers, autoRepeat);
    assert.deepEqual(await evaluate('[sidebarKey.isTrusted, sidebarKey.defaultPrevented]'), [true, consumed]);
  };

  await resize(1024);
  const navigation = await send('Page.navigate', { url: origin });
  assert(!navigation.errorText, navigation.errorText);
  await until(() => evaluate('!!document.querySelector("#sidebar-showcase[data-ready]")'), 'grouped showcase mounts Sidebar');
  await evaluate(`
    window.addEventListener('keydown', e => { window.sidebarKey = e; }, true);
    window.workspaceNav = ${q(nav('left'))};
    window.workspaceFilter = ${q(editor)};
    window.workspaceHits = 0;
    ${q(leftLink)}.addEventListener('click', () => ++workspaceHits);
  `);
  assert(await expanded('left'));
  assert(!await expanded('right'));
  assert(await evaluate(`
    const left = ${q(trigger('left'))}, right = ${q(trigger('right'))};
    left instanceof HTMLButtonElement && right instanceof HTMLButtonElement &&
      document.getElementById(left.getAttribute('aria-controls')) === workspaceNav &&
      left.getAttribute('aria-controls') !== right.getAttribute('aria-controls') &&
      workspaceNav.matches('nav[aria-label="Workspace navigation"]')
  `));
  const leftMain = `${scope('left')} .sidebar-example-main`;
  const rightMain = `${scope('right')} .sidebar-example-main`;
  const reserved = await rect(leftMain);
  assert(reserved.left > (await rect(nav('left'))).left, 'left desktop layout');
  await focus(leftLink);
  await shortcut(true);
  assert(await active(trigger('left')), 'desktop collapse returns focus');
  assert(!await expanded('left'));
  assert((await rect(leftMain)).width > reserved.width, 'collapse releases desktop space');
  assert(await evaluate(`workspaceNav.isConnected && workspaceNav.parentElement.hidden && workspaceNav.parentElement.inert`));
  await focus(editor);
  assert(await active(trigger('left')), 'collapsed content cannot take focus');
  await key('Enter');
  assert(await expanded('left'), 'native Enter toggles');
  await focus(trigger('right'));
  await shortcut(true, 4);
  assert(await expanded('right'));
  assert((await rect(rightMain)).right <= (await rect(nav('right'))).left, 'right desktop layout');
  await evaluate(`${q(scope('right'))}.dir = 'rtl'`);
  assert((await rect(rightMain)).right <= (await rect(nav('right'))).left, 'right is physical in an RTL scope');
  await evaluate(`${q(scope('right'))}.removeAttribute('dir')`);
  await shortcut(false, 2, true);
  await shortcut(false, 2 | 8);
  assert(await expanded('right'), 'repeat and extra modifiers leave state intact');
  await key(' ');
  assert(!await expanded('right'), 'native Space toggles');
  await evaluate(`${q(trigger('right'))}.disabled = true; ${q(rightMain)}.tabIndex = -1`);
  await focus(rightMain);
  await shortcut(false);
  assert(!await expanded('right'), 'disabled trigger leaves the shortcut available');
  await evaluate(`${q(trigger('right'))}.disabled = false`);
  await focus(editor);
  await send('Input.insertText', { text: 'Design notes' });
  await shortcut(false);
  assert(await expanded('left'));
  await evaluate(`
    const editable = document.createElement('div');
    editable.contentEditable = 'plaintext-only';
    editable.innerHTML = '<span id="sidebar-editable-child" tabindex="0">Notes</span>';
    ${q(leftMain)}.append(editable);
    document.querySelector('#sidebar-editable-child').focus();
  `);
  await shortcut(false);
  await evaluate(`
    const outside = document.querySelector('#sidebar-showcase-title');
    outside.tabIndex = -1; outside.focus();
  `);
  await shortcut(false);

  await focus(trigger('left'));
  await evaluate(`
    window.shortcutModal = document.createElement('dialog');
    const control = document.createElement('button');
    control.textContent = 'Handle Sidebar shortcut';
    shortcutModal.append(control);
    ${q(leftMain)}.append(shortcutModal);
    shortcutModal.showModal();
    window.foreignShortcutHits = [];
    control.addEventListener('keydown', event => {
      foreignShortcutHits.push(event.isTrusted);
      shortcutModal.close();
      if (foreignShortcutHits.length === 1) shortcutModal.showModal();
    });
  `);
  await shortcut(false, 4);
  assert(await evaluate('shortcutModal.matches(":modal")'), 'the native handler can reopen its modal');
  assert(await expanded('left'), 'reopening does not toggle the Sidebar');
  await shortcut(false);
  assert.deepEqual(await evaluate('foreignShortcutHits'), [true, true]);
  assert(!await evaluate('shortcutModal.open'));
  assert(await expanded('left'), 'the key that closes a native modal cannot also toggle the Sidebar');
  assert(await active(trigger('left')));
  await evaluate('shortcutModal.remove()');
  await shortcut(true);
  assert(!await expanded('left'), 'the next shortcut is available to the Sidebar');
  await shortcut(true);
  assert(await expanded('left'));

  await focus(editor);
  await resize(767);
  await until(() => evaluate(`${q(trigger('left'))}.getAttribute('aria-haspopup') === 'dialog'`), 'mobile breakpoint');
  assert(!await expanded('left'));
  assert(!await modal('left'));
  assert(await active(trigger('left')), 'desktop focus returns when content becomes hidden');
  assert(await evaluate(`workspaceNav === ${q(nav('left'))} && workspaceFilter === ${q(editor)} && workspaceFilter.value === 'Design notes'`));
  await click(trigger('left'));
  assert(await modal('left'));
  assert(await expanded('left'));
  assert(await active(close('left')));
  const leftPanel = await rect(`${scope('left')} dialog`);
  assert.equal(leftPanel.left, 0);
  assert.equal(leftPanel.height, 820);
  assert(await evaluate(`
    const themedPanel = ${q(`${scope('left')} dialog`)};
    const originalBackground = getComputedStyle(themedPanel).backgroundColor;
    ${q(scope('left'))}.style.setProperty('--sidebar', 'rgb(1 2 3)');
    const newBackground = getComputedStyle(themedPanel).backgroundColor;
    ${q(scope('left'))}.style.removeProperty('--sidebar');
    newBackground === 'rgb(1, 2, 3)' && originalBackground !== newBackground
  `), 'the mobile modal inherits the local Sidebar theme');
  const ax = await send('Accessibility.getFullAXTree');
  assert(ax.nodes.some(node => !node.ignored && node.role?.value === 'dialog' && node.name?.value === 'Workspace navigation'));
  assert(ax.nodes.some(node => !node.ignored && node.role?.value === 'navigation' && node.name?.value === 'Workspace navigation'));
  await key('Tab', 8);
  assert(await active(editor), 'reverse Tab wraps within the mobile dialog');
  await key('Tab');
  assert(await active(close('left')), 'forward Tab wraps within the mobile dialog');
  await key('Tab');
  assert(await active(leftLink));
  await focus(trigger('right'));
  assert(await active(leftLink), 'background focus is blocked');
  await shortcut(true);
  assert(!await modal('left'));
  assert(await active(trigger('left')));
  assert(!await expanded('right'), 'only the active instance responds');
  await key('Enter');
  await key('Escape');
  assert(!await modal('left'));
  assert(await active(trigger('left')));

  await click(trigger('right'));
  assert(await modal('right'));
  const rightPanel = await rect(`${scope('right')} dialog`);
  assert.equal(rightPanel.right, 767);
  const leftTriggerRect = await rect(trigger('left'));
  await clickAt(leftTriggerRect.x + 10, leftTriggerRect.y + 10);
  assert(!await modal('right'));
  assert(!await modal('left'), 'backdrop gesture does not click through');
  assert(await active(trigger('right')));

  await click(trigger('left'));
  await focus(editor);
  await shortcut(false);
  await resize(768);
  await until(() => evaluate(`!${q(trigger('left'))}.hasAttribute('aria-haspopup')`), 'desktop breakpoint');
  assert(!await modal('left'));
  assert(await expanded('left'), 'desktop retained its expansion');
  assert(await active(editor), 'visible moved content keeps its focus');
  assert(await evaluate(`workspaceNav === ${q(nav('left'))} && workspaceFilter === ${q(editor)} && workspaceFilter.value === 'Design notes'`));
  await click(leftLink);
  assert.equal(await evaluate('workspaceHits'), 1, 'content listener survives reparenting');
  await focus(leftLink);
  await resize(390);
  await until(() => modal('left'), 'mobile remembers its open state on return');
  assert(await active(leftLink), 'focus follows the moved link into the modal');
  await click(close('left'));
  assert(!await modal('left'));
  assert(await active(trigger('left')));
  assert(!await expanded('left'));

  await click(trigger('left'));
  assert(await modal('left'));
  await evaluate(`
    window.unrelated = document.createElement('dialog');
    unrelated.innerHTML = '<button id="unrelated-control">Other modal</button>' +
      '<button id="unrelated-next">Next control</button>';
    ${q(leftMain)}.append(unrelated);
    unrelated.showModal();
  `);
  assert(await active('#unrelated-control'));
  await shortcut(false);
  await key('Tab');
  assert(await active('#unrelated-next'), 'trusted Tab stays with the native topmost modal');
  assert.deepEqual(await evaluate('[sidebarKey.isTrusted, sidebarKey.defaultPrevented]'), [true, false]);
  await key('Tab', 8);
  assert(await active('#unrelated-control'), 'trusted Shift+Tab stays with the native topmost modal');
  await key('Escape');
  await until(() => evaluate('!unrelated.open'), 'trusted Escape dismisses the unrelated native modal');
  assert.deepEqual(await evaluate('[sidebarKey.isTrusted, sidebarKey.defaultPrevented]'), [true, false]);
  assert(await modal('left') && await expanded('left'), 'the covered Sidebar remains open');
  assert(await active(close('left')), 'native focus returns to the Sidebar');
  await evaluate(`
    unrelated.showModal();
    ${q('#unrelated-control')}.addEventListener('keydown', () => unrelated.close(), { once: true });
  `);
  await shortcut(false);
  assert(!await evaluate('unrelated.open'));
  assert(await modal('left') && await expanded('left'), 'the same shortcut leaves the mobile Sidebar open');
  await evaluate('unrelated.remove()');
  await key('Tab');
  assert(await active(leftLink), 'Sidebar Tab resumes when the native modal closes');
  await evaluate(`${q(trigger('left'))}.setAttribute('aria-disabled', 'true')`);
  await key('Escape');
  assert(!await modal('left'));
  assert(!await active(trigger('left')), 'a now-disabled opener is skipped');
  await evaluate(`${q(trigger('left'))}.removeAttribute('aria-disabled')`);
  await click(trigger('left'));
  assert(await modal('left'));
  await evaluate(`
    window.oldSidebarTrigger = ${q(trigger('left'))};
    oldSidebarTrigger.replaceWith(oldSidebarTrigger.cloneNode(true));
  `);
  await key('Escape');
  assert(!await modal('left'));
  assert(!await active(trigger('left')), 'a replacement with the same id receives no focus');
  await evaluate(`${q(trigger('left'))}.replaceWith(oldSidebarTrigger)`);
  await click(trigger('left'));
  assert(await modal('left'));
  await evaluate("import('./pkg/web_showcase.js').then(module => { window.sidebarExports = module; })");
  await evaluate(`
    window.oldSidebarDialog = ${q(`${scope('left')} dialog`)};
    sidebarExports.unmount_sidebar(0);
  `);
  assert(await active(trigger('left')), 'dropping an open Sidebar restores its live trigger');
  assert(await evaluate(`
    !workspaceNav.isConnected && !oldSidebarDialog.isConnected && !oldSidebarDialog.open &&
      !${q(scope('left'))}.hasAttribute('data-mikui-sidebar-scope') &&
      !${q(trigger('left'))}.hasAttribute('aria-controls') &&
      !${q(trigger('left'))}.hasAttribute('aria-expanded') &&
      !${q(trigger('left'))}.hasAttribute('aria-haspopup')
  `));
  await shortcut(false);
  await click(trigger('left'));
  await resize(1024);
  assert(await evaluate(`!oldSidebarDialog.open && !workspaceNav.isConnected`), 'old listeners cannot revive the sidebar');

  await resize(390);
  await send('Page.navigate', { url: `${origin}?mobile` });
  await until(() => evaluate('location.search === "?mobile" && !!document.querySelector("#sidebar-showcase[data-ready]")'), 'grouped showcase mounts at a mobile viewport');
  assert(!await expanded('left'), 'initial mobile state starts closed');
  await focus(trigger('left'));
  await key('Enter');
  assert(await modal('left'));
  await key('Escape');
  assert(await active(trigger('left')));

  await evaluate(`
    window.reentrantDismissals = 0;
    const closeOnFocus = ${q(close('left'))};
    closeOnFocus.addEventListener('focus', () => {
      ++reentrantDismissals;
      closeOnFocus.click();
    }, { once: true });
  `);
  await key('Enter');
  assert.equal(await evaluate('reentrantDismissals'), 1, 'trusted Enter synchronously focuses Close');
  assert(!await modal('left') && !await expanded('left'), 'a synchronous Close settles the mobile projection');
  assert(await active(trigger('left')), 'synchronous Close restores the trigger');
  await resize(1024);
  await until(() => evaluate(`!${q(trigger('left'))}.hasAttribute('aria-haspopup')`), 'desktop after reentrant dismissal');
  assert(await expanded('left'), 'reentrant mobile dismissal preserves desktop expansion');
  await resize(390);
  await until(() => evaluate(`${q(trigger('left'))}.getAttribute('aria-haspopup') === 'dialog'`), 'mobile after reentrant dismissal');
  assert(!await modal('left') && !await expanded('left'), 'breakpoint round trip cannot reopen the dismissed Sidebar');

  await evaluate(`
    import('./pkg/web_showcase.js').then(module => {
      window.reentrantDialog = ${q(`${scope('left')} dialog`)};
      window.reentrantNav = ${q(nav('left'))};
      window.reentrantUnmounts = 0;
      ${q(close('left'))}.addEventListener('focus', () => {
        ++reentrantUnmounts;
        module.unmount_sidebar(0);
      }, { once: true });
    })
  `);
  await focus(trigger('left'));
  await key('Enter');
  assert.equal(await evaluate('reentrantUnmounts'), 1, 'trusted Enter reaches the unmount handler during initial focus');
  const unmounted = () => evaluate(`
    !reentrantDialog.isConnected && !reentrantDialog.open && !reentrantNav.isConnected &&
      !${q(scope('left'))}.hasAttribute('data-mikui-sidebar-scope') &&
      !${q(trigger('left'))}.hasAttribute('aria-controls') &&
      !${q(trigger('left'))}.hasAttribute('aria-expanded') &&
      !${q(trigger('left'))}.hasAttribute('aria-haspopup')
  `);
  assert(await unmounted(), 'unmount during focus removes the modal and restores host attributes');
  assert(await active(trigger('left')), 'unmount during focus restores the live trigger');
  await key('Enter');
  await resize(1024);
  await until(() => evaluate(`!${q(trigger('right'))}.hasAttribute('aria-haspopup')`), 'surviving Sidebar processes the resize');
  assert(await unmounted(), 'stale effects and listeners cannot revive the unmounted Sidebar');
  await focus(trigger('right'));
  await key('Enter');
  assert(await expanded('right'), 'the other Sidebar remains interactive after reentrant teardown');

  await evaluate(`
    import('./pkg/web_showcase.js').then(module => {
      window.reparentUnmounts = 0;
      window.projectNav = ${q(nav('right'))};
      customElements.define('sidebar-unmount-probe', class extends HTMLElement {
        connectedCallback() {
          if (this.closest('dialog')) {
            ++reparentUnmounts;
            module.unmount_sidebar(1);
          }
        }
      });
      projectNav.append(document.createElement('sidebar-unmount-probe'));
    })
  `);
  await resize(390);
  await until(() => evaluate('reparentUnmounts === 1'), 'moving custom content can synchronously unmount Sidebar');
  assert(await evaluate(`
    !projectNav.isConnected && !${q(`${scope('right')} dialog`)} &&
      !${q(trigger('right'))}.hasAttribute('aria-expanded')
  `), 'the breakpoint transition stops after reentrant teardown');

}
