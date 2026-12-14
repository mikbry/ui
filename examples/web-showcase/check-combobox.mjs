import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

// Run with the grouped showcase built, via examples/dialog-dom/check.mjs --combobox.
export async function checkCombobox({ evaluate, send, origin }) {
  // Install capture before the renderer runs, even before the host is connected.
  await send('Page.addScriptToEvaluateOnNewDocument', { source: `
    window.host = document.createElement('div');
    window.shadow = host.attachShadow({ mode: 'closed' });
    window.mode = 'normal';
    // Isolate deferred dismissal from Chrome's synchronous blur on removal.
    shadow.addEventListener('blur', event => {
      if (mode === 'detach') event.stopPropagation();
    }, true);
    host.addEventListener('pointerdown', event => {
      if (mode === 'reentrant' && !event.isTrusted) {
        window.nested = event.target === host && event.composed && !popup.hidden;
        return;
      }
      if (mode !== 'normal') {
        event.preventDefault();
        if (mode === 'stop') event.stopPropagation();
        else event.stopImmediatePropagation();
      }
      window.hit = field.getRootNode().elementFromPoint(event.clientX, event.clientY);
      window.truncatedInside = box.contains(shadow.elementFromPoint(
        Math.trunc(event.clientX), Math.trunc(event.clientY)));
      window.observed = {
        trusted: event.isTrusted, composed: event.composed, retargeted: event.target === host,
        padding: hit === host,
        prevented: event.defaultPrevented, open: !popup.hidden,
      };
      if (mode === 'reentrant') {
        window.nested = false;
        field.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, composed: true }));
      }
      if (mode === 'cover') {
        // A hit test deferred until after dispatch would now find popup content.
        window.cover = document.createElement('div');
        cover.style.cssText = 'position:absolute;inset:0';
        popup.append(cover);
      }
      if (mode === 'reopen') {
        field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
        window.wasClosed = popup.hidden;
        field.click();
      }
      if (mode === 'detach') box.remove();
    }, true);
  ` });
  const navigation = await send('Page.navigate', { url: origin });
  assert(!navigation.errorText, navigation.errorText);
  const deadline = Date.now() + 15000;
  while (!await evaluate('!!document.querySelector(".combobox")') && Date.now() < deadline) await delay(50);
  await evaluate(`
    window.box = document.querySelector('.combobox');
    window.field = box.querySelector('input');
    window.popup = box.querySelector('.combobox-popup');
    window.option = box.querySelector('[role=option]');
    host.style.cssText = 'position:fixed;top:30px;left:30px;padding:35px;z-index:99999;background:white';
    document.body.append(host);
    shadow.append(box);
    window.toolbar = document.createElement('button');
    toolbar.innerHTML = '<span>Toolbar action</span>';
    toolbar.style.cssText = 'position:absolute;bottom:4px;left:35px';
    shadow.append(toolbar);
    field.focus();
    field.click();
  `);

  // Inspect before mouseup. A click on the input could otherwise reopen a wrongly
  // dismissed list, and a click on an option should still commit normally.
  const press = async (target, mode, open, edge = '') => {
    const point = await evaluate(`(() => {
      window.mode = '${mode}';
      window.observed = null;
      const r = ${target}.getBoundingClientRect();
      if ('${edge}') {
        const bounds = box.getBoundingClientRect();
        return '${edge}' === 'right' ? { x: bounds.right + 0.25, y: bounds.top + 5 }
          : { x: bounds.left + 5, y: bounds.bottom + 0.25 };
      }
      return ${target} === host ? { x: r.x + 5, y: r.y + 5 }
        : { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    })()`);
    const args = { ...point, button: 'left', clickCount: 1 };
    await send('Input.dispatchMouseEvent', { ...args, type: 'mousePressed' });
    await evaluate('new Promise(resolve => setTimeout(resolve, 0))');
    assert.deepEqual(await evaluate('observed'), {
      trusted: true, composed: true, retargeted: true, padding: target === 'host',
      prevented: mode !== 'normal', open: true,
    });
    if (edge) assert(await evaluate('truncatedInside'), `truncation crosses the ${edge} edge`);
    if (target === 'toolbar') assert(await evaluate('toolbar.contains(hit)'), 'hit toolbar sibling');
    assert.deepEqual(await evaluate(`[field.getAttribute('aria-expanded'), popup.hidden,
      field.getRootNode().activeElement === field, box.isConnected]`),
      [String(open), !open, mode !== 'detach', mode !== 'detach'], `${mode} press on ${target} ${edge}`);
    await send('Input.dispatchMouseEvent', { ...args, type: 'mouseReleased' });
  };

  await press('field', 'normal', true);
  await press('option', 'normal', true);
  assert(await evaluate("field.value === 'Leptos' && popup.hidden && shadow.activeElement === field"));
  const listenerCounts = async () => (await send('Runtime.evaluate', {
    expression: '[host, shadow].map(node => getEventListeners(node).pointerdown?.length ?? 0)',
    includeCommandLineAPI: true, returnByValue: true,
  })).result.value;
  const initialCounts = await listenerCounts();
  assert.deepEqual(initialCounts, [1, 0]);
  for (const mode of ['stop', 'immediate']) {
    await evaluate('field.click()');
    // Even coordinates over exposed padding cannot turn synthetic input
    // into a trusted hit when capture suppresses the rest of the route.
    await evaluate(`
      window.mode = '${mode}';
      field.dispatchEvent(new PointerEvent('pointerdown', {
        bubbles: true, cancelable: true, composed: true, clientX: 35, clientY: 35,
      }));
      new Promise(resolve => setTimeout(resolve, 0))
    `);
    assert.deepEqual(await evaluate('observed'), {
      trusted: false, composed: true, retargeted: true, padding: true, prevented: true, open: true,
    });
    assert(await evaluate('!popup.hidden && shadow.activeElement === field'));
    assert.deepEqual(await listenerCounts(), initialCounts, 'stopped synthetic routes released');
    await press('field', mode, true);
    assert.deepEqual(await listenerCounts(), initialCounts, 'stopped trusted routes released');
    await press('option', mode, true);
    // Chrome still delivers the option click on release.
    await evaluate('field.click()');
    await press('toolbar', mode, false);
    await evaluate('field.click()');
    await press('host', mode, false);
  }
  await evaluate('field.click()');
  // The actual point hits padding, but truncating either axis hits the control.
  await evaluate(`
    const { right, bottom } = box.getBoundingClientRect();
    host.style.translate = (0.125 - right % 1) + 'px ' + (0.125 - bottom % 1) + 'px';
  `);
  for (const edge of ['right', 'bottom']) {
    await press('host', 'immediate', false, edge);
    await evaluate('field.click()');
  }
  await evaluate("host.style.translate = ''");
  await press('host', 'reentrant', false);
  assert(await evaluate('nested'), 'synthetic field press reached the host during capture');
  await evaluate('field.click()');
  await press('host', 'cover', false);
  await evaluate('cover.remove(); field.click()');
  await press('host', 'reopen', true);
  assert(await evaluate('wasClosed'), 'the earlier popup closed before reopening');
  await press('host', 'detach', true);

  // The outer capture listener sees the same host for both nested targets.
  await evaluate(`
    const inner = document.createElement('div');
    shadow.append(inner);
    const nestedRoot = inner.attachShadow({ mode: 'closed' });
    nestedRoot.append(box, toolbar);
    field.focus();
    field.click();
  `);
  await press('field', 'immediate', true);
  await press('toolbar', 'immediate', false);
  await evaluate('field.click()');
  await press('host', 'immediate', false);
}
