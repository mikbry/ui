import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkDataTable({ evaluate, send, origin }) {
  const key = async (key, modifiers = 0) => {
    const code = key === ' ' ? 'Space' : key;
    const windowsVirtualKeyCode = { Space: 32, Enter: 13, Tab: 9, Backspace: 8, ArrowDown: 40 }[code];
    const args = { key, code, windowsVirtualKeyCode, modifiers };
    const text = key === 'Enter' ? '\r' : key === ' ' ? ' ' : '';
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, text, unmodifiedText: text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  };
  const filter = async text => {
    await evaluate('filter.focus(); filter.select()');
    if (text) await send('Input.insertText', { text });
    else await key('Backspace');
    assert(await evaluate('document.activeElement === filter'));
  };
  const rows = () => evaluate('[...table().tBodies[0].rows].map(r => r.dataset.rowId)');
  const selected = () => evaluate('[...table().querySelectorAll("tbody input:checked")].map(e => e.id)');
  const sort = () => evaluate('table().querySelector("th[aria-sort]").ariaSort');
  await send('Emulation.setDeviceMetricsOverride', {
    width: 1024, height: 900, deviceScaleFactor: 1, mobile: false,
  });
  const navigation = await send('Page.navigate', { url: origin });
  assert(!navigation.errorText);
  const deadline = Date.now() + 10000;
  const entry = `document.querySelector('#navigation-menu-example a[href="#data-table-preview"]')`;
  while (!await evaluate(`!!${entry}`)) {
    assert(Date.now() < deadline, 'Data Table listed under Components');
    await delay(50);
  }
  await evaluate(`window.entry = ${entry};
    window.trigger = entry.closest('.mikui-navigation-item').querySelector('button');
    window.trusted = false;
    entry.addEventListener('click', event => { window.trusted = event.isTrusted; });
    trigger.focus()`);
  assert.equal(await evaluate('trigger.textContent.trim()'), 'Components');
  await key('Enter');
  await key('Tab');
  await key('Tab');
  assert(await evaluate('document.activeElement === entry'));
  await key('Enter');
  assert(await evaluate('trusted && location.hash === entry.hash && document.activeElement.id === "data-table-preview"'));
  await key('Tab');
  await evaluate(`window.host = document.querySelector('#data-table-example');
    window.table = () => host.querySelector('table');
    window.filter = host.querySelector('#payment-filter');
    window.all = () => host.querySelector('#payment-page')`);
  assert(await evaluate('document.activeElement === filter'));
  assert.equal(await evaluate('table().querySelectorAll("thead th[scope=col]").length'), 4);
  assert.deepEqual(await rows(), ['m5gr84i9', '3u1reuv4', 'derv1ws0']);
  assert.equal(await sort(), 'none');
  await key('Tab');
  assert(await evaluate('document.activeElement === all()'));
  await key('Tab');
  await key('Tab');
  await key(' ');
  assert.deepEqual(await selected(), ['payment-m5gr84i9']);
  assert(await evaluate('all().indeterminate && document.activeElement.checked'));
  const { nodes } = await send('Accessibility.getFullAXTree');
  const payments = nodes.find(n => n.role.value === 'table' && n.name.value === 'Payments');
  assert(payments, 'named Payments table');
  const descendants = new Set([payments.nodeId]);
  for (const id of descendants) {
    for (const child of nodes.find(n => n.nodeId === id).childIds ?? []) descendants.add(child);
  }
  for (const role of ['table', 'rowgroup', 'row', 'columnheader', 'cell']) {
    assert(nodes.some(node => descendants.has(node.nodeId) && node.role.value === role), role);
  }
  for (const [label, value] of [['Select all on this page', 'mixed'], ['Select ken99@example.com', 'true']]) {
    const box = nodes.find(n => n.role.value === 'checkbox' && n.name.value === label);
    assert.equal(box.properties.find(p => p.name === 'checked').value.value, value);
  }
  await key('Tab', 8);
  await key('Enter');
  assert.equal(await sort(), 'ascending');
  assert.deepEqual(await rows(), ['3u1reuv4', 'bhqecj4p', 'm5gr84i9']);
  assert(await evaluate('document.activeElement.id === "payment-sort" && table().querySelector("[data-state=selected]").dataset.rowId === "m5gr84i9"'));
  await key('Tab');
  await key('Tab');
  assert.equal(await evaluate('document.activeElement.id'), 'payment-m5gr84i9', 'disabled row skipped');
  await key('Tab');
  await key('Enter');
  assert.deepEqual(await rows(), ['derv1ws0', '5kma53ae']);
  assert.equal(await evaluate('document.activeElement.textContent.trim()'), '< Previous');
  await key('Tab');
  assert.equal(await evaluate('document.activeElement.textContent.trim()'), '1');
  await key('Tab', 8);
  await key('Tab', 8);
  assert.equal(await evaluate('document.activeElement.id'), 'payment-5kma53ae');
  await key('Tab');
  await key('Enter');
  assert.equal(await evaluate('document.activeElement.textContent.trim()'), '2');
  await key('Tab');
  assert.equal(await evaluate('document.activeElement.textContent.trim()'), 'Next >');
  await key('Enter');
  assert.deepEqual(await rows(), ['derv1ws0', '5kma53ae']);
  await evaluate('all().focus()');
  await key(' ');
  assert(await evaluate('all().checked'));
  assert.equal(await evaluate('host.querySelector("[role=status]").textContent'), '3 of 5 rows selected');
  await filter('KEN');
  assert.deepEqual(await selected(), ['payment-m5gr84i9']);
  await key('Tab');
  await key(' ');
  await filter('carmella');
  assert(await evaluate('all().disabled && table().querySelector("tbody input").disabled'));
  await filter('nothing');
  assert(await evaluate('table().textContent.includes("No results.") && all().disabled && !host.querySelector(".btn-outline:enabled")'));
  await filter('');
  await evaluate('document.querySelector("#payment-sort").focus()');
  await key(' ');
  assert.equal(await sort(), 'descending');
  assert.deepEqual(await selected(), ['payment-5kma53ae', 'payment-derv1ws0']);

  // Confirm that hit testing activates the mixed header once at a narrow width.
  await send('Emulation.setDeviceMetricsOverride', {
    width: 390, height: 800, deviceScaleFactor: 1, mobile: false,
  });
  // Keep a draft open in the grouped Combobox while the table takes focus.
  await evaluate(`window.framework = document.querySelector('[role=combobox][aria-label="Project framework"]');
    framework.focus()`);
  await send('Input.insertText', { text: 'Lep' });
  await key('Enter');
  assert(await evaluate("document.activeElement === framework && framework.value === 'Leptos'"));
  await send('Input.insertText', { text: 'Ye' });
  assert(await evaluate("framework.getAttribute('aria-expanded') === 'true'"));
  await key('Tab', 8);
  assert(await evaluate(`document.activeElement !== framework && framework.value === 'Leptos' &&
    framework.getAttribute('aria-expanded') === 'false'`), 'Shift-Tab dismisses the draft');
  await key('Tab');
  assert(await evaluate('document.activeElement === framework'));
  await key('ArrowDown');
  const point = await evaluate(`(async () => {
    const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
    await document.fonts.ready;
    await frame();
    all().scrollIntoView({ block: 'center', behavior: 'instant' });
    let last;
    for (let i = 0; i < 60; i++) {
      await frame();
      const rect = all().getBoundingClientRect();
      const x = rect.x + rect.width / 2, y = rect.y + rect.height / 2;
      if (x === last?.x && y === last.y && document.elementFromPoint(x, y) === all()) return { x, y };
      last = { x, y };
    }
    throw Error('Page checkbox did not settle');
  })()`);
  assert(await evaluate(`document.activeElement === framework && framework.value === 'Ye' &&
    framework.getAttribute('aria-expanded') === 'true' &&
    document.getElementById(framework.getAttribute('aria-activedescendant')).textContent === 'Yew'`));
  for (const type of ['mousePressed', 'mouseReleased']) {
    await send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
  }
  assert(await evaluate('document.activeElement === all() && all().checked && !all().indeterminate'));
  assert(await evaluate(`framework.getAttribute('aria-expanded') === 'false' &&
    !framework.hasAttribute('aria-activedescendant') && framework.value === 'Leptos'`),
    'page selection dismisses the Combobox without committing its draft');
  assert.deepEqual(await selected(), ['payment-5kma53ae', 'payment-derv1ws0', 'payment-m5gr84i9']);
}
