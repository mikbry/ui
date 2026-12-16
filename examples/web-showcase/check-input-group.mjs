import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkInputGroup({ evaluate, send, origin }) {
  await send('Page.navigate', { url: origin });
  const end = Date.now() + 10000;
  while (!await evaluate('!!document.querySelector("#project-name")') && Date.now() < end) await delay(25);
  assert(await evaluate(`(() => {
    const groups = document.querySelectorAll('[data-slot="input-group"][role="group"]');
    if (groups.length !== 4) return false;
    window.parts = [...groups].flatMap(g => [...g.querySelectorAll('p,input,textarea,button')]);
    window.actions = [];
    window.trustedEvents = [];
    for (const type of ['mousedown', 'click', 'keydown', 'compositionstart', 'input']) {
      document.addEventListener(type, event => {
        if (parts.includes(event.target) && event.isTrusted) trustedEvents.push(type);
      }, true);
    }
    const log = console.log;
    console.log = (...args) => {
      if (/^(Input|Button) Group:/.test(args[0])) actions.push(args[0]);
      log(...args);
    };
    return groups[0].querySelector('input') === document.getElementById('project-name')
      && parts[9].disabled && parts[10].disabled;
  })()`), 'the grouped showcase mounts enabled and disabled examples');
  assert.deepEqual(await evaluate('parts.filter(p => p.dataset.align).map(p => p.dataset.align)'),
    ['inline-start', 'inline-end', 'block-start', 'block-end', 'inline-start']);
  const click = async index => {
    const point = await evaluate(`(async () => {
      const el = parts[${index}];
      el.scrollIntoView({block:'center', behavior:'instant'});
      await new Promise(requestAnimationFrame);
      const {x,y,width,height} = el.getBoundingClientRect();
      return {x:x+width/2, y:y+height/2};
    })()`);
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', {type, ...point, button:'left', clickCount:1});
    }
  };
  const key = async (key, modifiers = 0) => {
    const args = {key, code:key, modifiers, windowsVirtualKeyCode: key === 'Tab' ? 9 : 13};
    await send('Input.dispatchKeyEvent', {type:'keyDown', ...args, text:key === 'Enter' ? '\r' : ''});
    await send('Input.dispatchKeyEvent', {type:'keyUp', ...args});
  };
  const active = () => evaluate('parts.indexOf(document.activeElement)');
  for (const width of [1024, 390]) {
    await send('Emulation.setDeviceMetricsOverride', {width, height:800, deviceScaleFactor:1, mobile:false});
    assert(await evaluate(`(() => {
      const [prefix, field, suffix, check, top, area, bottom, send] = parts.map(p => p.getBoundingClientRect());
      return prefix.right <= field.left && field.width > 0 && field.right <= suffix.left
        && suffix.right <= check.left && check.right <= innerWidth
        && top.bottom <= area.top && area.bottom <= bottom.top && bottom.right <= send.left
        && Math.abs(bottom.top + bottom.height/2 - send.top - send.height/2) < 1;
    })()`), 'inline and stacked placement at ' + width);
  }
  const prefix = 0, field = 1, suffix = 2, check = 3;
  const top = 4, area = 5, bottom = 6, sendButton = 7, locked = 8, edit = 10;
  const entry = `document.querySelector('#navigation-menu-example a[href="#project-name"]')`;
  await evaluate(`${entry}.closest('.mikui-navigation-item').querySelector('button').focus()`);
  await key('Enter');
  for (let i = 0; i < 5; i++) await key('Tab');
  assert(await evaluate('document.activeElement.hash === "#field-preview"'));
  await key('Tab');
  assert(await evaluate('document.activeElement.hash === "#hover-card-preview"'));
  await key('Tab');
  assert(await evaluate('document.activeElement.hash === "#native-select-preview"'));
  await key('Tab');
  assert(await evaluate(`document.activeElement === ${entry}`));
  await key('Enter');
  assert.equal(await active(), field);
  assert.equal(await evaluate('location.hash'), '#project-name');
  // The preceding Combobox must release its popup and focus on Tab.
  const framework = 'input[role="combobox"][aria-label="Project framework"]';
  await evaluate(`document.querySelector('${framework}').focus()`);
  await send('Input.insertText', {text:'Yew'});
  const expanded = () => evaluate(`document.querySelector('${framework}').getAttribute('aria-expanded')`);
  assert.equal(await expanded(), 'true');
  await key('Tab');
  assert.equal(await expanded(), 'false');
  assert.equal(await active(), field);
  await key('Tab', 8);
  assert(await evaluate(`document.activeElement.matches('${framework}')`));
  await click(prefix);
  assert.equal(await active(), field);
  await send('Input.insertText', {text:'café'});
  await evaluate('parts[1].setSelectionRange(1,3)');
  await click(suffix);
  assert.deepEqual(await evaluate('[parts[1].selectionStart, parts[1].selectionEnd]'), [1,3]);
  await send('Input.imeSetComposition', {text:'に', selectionStart:1, selectionEnd:1});
  await click(prefix);
  await send('Input.insertText', {text:'日'});
  assert.equal(await evaluate('parts[1].value'), 'c日é');
  await key('Tab');
  assert.equal(await active(), check);
  await key('Enter');
  await key('Tab');
  assert.equal(await active(), area);
  await key('Tab', 8);
  assert.equal(await active(), check);
  await click(top);
  assert.equal(await active(), area);
  await send('Input.insertText', {text:'hello'});
  await key('Enter');
  await send('Input.insertText', {text:'world'});
  await click(bottom);
  assert.equal(await active(), area);
  assert.equal(await evaluate('parts[5].value'), 'hello\nworld');
  await click(sendButton);
  assert.equal(await active(), sendButton);
  await key('Tab');
  // The disabled group is skipped; the next stop is the short textarea.
  assert.equal(await active(), await evaluate('parts.length - 2'));
  await click(locked);
  await click(edit);
  assert.equal(await active(), -1);
  // Both previews have a Send button. Each must fire its own action once.
  await evaluate(`document.querySelector('[data-slot="button-group"][aria-label="Delivery"] button').focus()`);
  await key('Enter');
  assert.deepEqual(await evaluate('actions'), ['Input Group: Check', 'Input Group: Send', 'Button Group: Send']);
  assert.deepEqual(await evaluate('[...new Set(trustedEvents)].sort()'),
    ['click', 'compositionstart', 'input', 'keydown', 'mousedown']);
  const {nodes} = await send('Accessibility.getFullAXTree');
  for (const [role, name] of [
    ['textbox', 'Project name'], ['textbox', 'Message'], ['textbox', 'Archived project'],
    ['button', 'Check'], ['button', 'Send'], ['button', 'Edit'],
  ]) {
    assert(nodes.some(n => n.role?.value === role && n.name?.value === name), role + ' named ' + name);
  }
  // The host can still associate a label by ID after mount. Neither
  // the placeholder nor the two add-ons should override that name.
  await evaluate(`(() => {
    const label = document.createElement('label');
    label.htmlFor = 'project-name';
    label.textContent = 'Public project';
    parts[1].closest('.input-group').before(label);
  })()`);
  const labelled = await send('Accessibility.getFullAXTree');
  assert(labelled.nodes.some(n => n.role?.value === 'textbox' && n.name?.value === 'Public project'));

  // A footer wider than a narrow group wraps; its action stays inside the group.
  await send('Emulation.setDeviceMetricsOverride', {width:200, height:800, deviceScaleFactor:1, mobile:false});
  const narrow = await evaluate(`(() => {
    const box = el => { const r = el.getBoundingClientRect(); return {left: r.left, right: r.right, top: r.top, bottom: r.bottom}; };
    const group = parts[7].closest('[data-slot="input-group"]');
    const row = parts[7].parentElement;
    return {action: box(parts[7]), label: box(parts[6]), row: box(row), group: box(group), rowClass: row.className, rowStyle: row.getAttribute('style'),
      rules: [...document.styleSheets].flatMap(sh => { try { return [...sh.cssRules]; } catch { return []; } })
        .flatMap(r => r.cssRules ? [...r.cssRules] : [r])
        .filter(r => r.selectorText && /input-group-end|input-group-start/.test(r.selectorText))
        .map(r => r.selectorText + ' => ' + r.style.cssText.slice(0, 120)), rowWrap: getComputedStyle(row).flexWrap, rowDisplay: getComputedStyle(row).display, vw: innerWidth};
  })()`);
  assert(narrow.action.left >= narrow.group.left - 0.5 && narrow.action.right <= narrow.group.right + 0.5,
    'footer action stays inside the group at 200px: ' + JSON.stringify(narrow));
  // A short explicit textarea height survives the grouped recipe's floor.
  const short = await evaluate(`(() => {
    const area = parts[parts.length - 2];
    const cs = getComputedStyle(area);
    const line = parseFloat(cs.lineHeight);
    const text = area.clientHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom);
    return {tag: area.tagName, explicit: area.hasAttribute('data-explicit-height'), height: area.getBoundingClientRect().height, line, text};
  })()`);
  assert.equal(short.tag, 'TEXTAREA');
  assert(short.explicit && Math.abs(short.height - 32) < 1, 'h-8 grouped textarea stays 32px: ' + JSON.stringify(short));
  assert(short.text >= short.line - 0.5, 'the short editor shows a whole line: ' + JSON.stringify(short));
  // The default three rows are all visible at both line heights.
  for (const [width, line] of [[1024, 20], [390, 24]]) {
    await send('Emulation.setDeviceMetricsOverride', {width, height:800, deviceScaleFactor:1, mobile:false});
    const rowsFit = await evaluate(`(() => {
      const cs = getComputedStyle(parts[5]);
      return parts[5].clientHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom);
    })()`);
    assert(rowsFit >= 3 * line - 0.5, 'three rows visible at ' + width + ': ' + rowsFit);
  }
  await send('Emulation.setDeviceMetricsOverride', {width:1024, height:800, deviceScaleFactor:1, mobile:false});
  // An action longer than the whole group is held inside it, in LTR and RTL.
  await send('Emulation.setDeviceMetricsOverride', {width:200, height:800, deviceScaleFactor:1, mobile:false});
  const original = await evaluate('parts[7].textContent');
  for (const dir of ['ltr', 'rtl']) {
    const fit = await evaluate(`(() => {
      parts[7].textContent = 'An action label that is much longer than the group is wide';
      const group = parts[7].closest('[data-slot="input-group"]');
      group.dir = ${JSON.stringify(dir)};
      const a = parts[7].getBoundingClientRect(), g = group.getBoundingClientRect();
      return {left: a.left - g.left, right: g.right - a.right};
    })()`);
    assert(fit.left >= -0.5 && fit.right >= -0.5, dir + ' long action stays inside the group: ' + JSON.stringify(fit));
  }
  await evaluate(`(() => { parts[7].textContent = ${JSON.stringify(original)}; parts[7].closest('[data-slot="input-group"]').dir = 'ltr'; })()`);
  await send('Emulation.setDeviceMetricsOverride', {width:1024, height:800, deviceScaleFactor:1, mobile:false});
  // An invalid dark group keeps a visible keyboard ring when no host token
  // for --destructive exists (an invalid custom property drops the shadow).
  await evaluate(`(() => {
    document.body.classList.add('dark');
    for (const el of [document.documentElement, document.body]) el.style.setProperty('--destructive', 'initial');
    parts[1].setAttribute('aria-invalid', 'true');
    document.activeElement?.blur();
  })()`);
  // Reach the invalid field with real keyboard events only.
  let reached = false;
  for (let i = 0; i < 60 && !reached; i++) {
    await key('Tab');
    reached = await evaluate('document.activeElement === parts[1]');
  }
  assert(reached, 'Tab reaches the invalid dark field');
  await delay(400); // the group animates box-shadow for 150ms
  const ring = await evaluate(`(() => {
    const group = parts[1].closest('[data-slot="input-group"]');
    return {focusVisible: parts[1].matches(':focus-visible'), shadow: getComputedStyle(group).boxShadow};
  })()`);
  assert(ring.focusVisible, 'the editor shows keyboard focus');
  assert(/ 3px/.test(ring.shadow) && !/rgba\(0, 0, 0, 0\) 0px 0px 0px 3px/.test(ring.shadow),
    'invalid dark ring survives with a visible colour: ' + ring.shadow);

  // A fresh load must also reach the field when the fragment precedes Wasm.
  await send('Page.navigate', {url:'about:blank'});
  await send('Page.navigate', {url:origin + '/#project-name'});
  const deadline = Date.now() + 10000;
  while (!await evaluate(`(() => {
    const field = document.activeElement;
    if (field?.id !== 'project-name') return false;
    const rect = field.getBoundingClientRect();
    return rect.top >= 0 && rect.bottom <= innerHeight;
  })()`)) {
    assert(Date.now() < deadline, 'direct Input Group link focuses the visible editor');
    await delay(50);
  }
}
