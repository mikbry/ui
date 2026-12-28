import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkField({ evaluate, send, origin }) {
  const key = async (key, windowsVirtualKeyCode) => {
    const args = { key, code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode };
    const text = key === 'Enter' ? '\r' : key === ' ' ? ' ' : '';
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, text, unmodifiedText: text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  };
  const click = async selector => {
    const point = await evaluate(`(async () => {
      const el = document.querySelector('${selector}');
      el.scrollIntoView({block:'center', behavior:'instant'});
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const {x,y,width,height} = el.getBoundingClientRect();
      return {x:x+width/2,y:y+height/2};
    })()`);
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
    }
  };
  const resize = width => send('Emulation.setDeviceMetricsOverride', {
    width, height: 900, deviceScaleFactor: 1, mobile: false,
  });
  await resize(1024);
  for (const direct of [false, true]) {
    const url = direct ? origin + '/?direct#field-preview' : origin + '/';
    await send('Page.navigate', { url });
    const deadline = Date.now() + 20000;
    while (!await evaluate(`location.href === "${url}" && !!document.querySelector("#profile-name")`)) {
      assert(Date.now() < deadline, 'Field mounted');
      await delay(50);
    }
    await evaluate(`window.host = document.querySelector('#field-preview');
      window.entry = document.querySelector('#navigation-menu-example a[href="#field-preview"]');
      window.digest = document.querySelector('#profile-digest');
      window.email = document.querySelector('#profile-email');
      window.events = [];
      digest.addEventListener('change', e => events.push([e.isTrusted, digest.checked]))`);
    if (!direct) {
      await evaluate(`entry.closest('.mikui-navigation-item').querySelector('button').focus()`);
      await key('Enter', 13);
      for (let i = 0; i < 5; i++) await key('Tab', 9);
      assert(await evaluate('document.activeElement === entry'));
      await key('Enter', 13);
      assert(await evaluate('location.hash === entry.hash && document.activeElement === host'));
    }
    assert.equal(await evaluate('host.querySelector("fieldset > legend").textContent'), 'Profile');
    assert.equal(await evaluate('host.querySelectorAll("[role=group][data-slot=field]").length'), 7);
    // The Select's own hidden input only carries its value for the form.
    assert(await evaluate(`[...host.querySelectorAll('input:not([data-slot=select-input]),textarea,[role=combobox]')].every(input =>
      input.labels.length === 1 && input.labels[0].control === input)`));
    assert(await evaluate(`email.getAttribute('aria-invalid') === 'true'
      && email.closest('[data-slot=field]').dataset.invalid === 'true'
      && host.querySelector('#profile-plan').disabled`));
    assert.deepEqual(await evaluate(`email.getAttribute('aria-describedby').split(' ')
      .map(id => document.getElementById(id).dataset.slot)`), ['field-description', 'field-error']);
    assert.deepEqual(await evaluate(`[...host.querySelectorAll('[role=alert] li')].map(e => e.textContent)`),
      ['Include an at sign.', 'Enter a domain.']);
    const { root } = await send('DOM.getDocument');
    const control = async (selector, role, label) => {
      const { nodeId } = await send('DOM.querySelector', { nodeId: root.nodeId, selector: '#field-preview ' + selector });
      const { nodes: [node] } = await send('Accessibility.getPartialAXTree', { nodeId, fetchRelatives: false });
      assert.equal(node.role?.value, role);
      assert.equal(node.name?.value, label);
      return node;
    };
    await control('fieldset', 'group', 'Profile');
    const name = await control('#profile-name', 'textbox', 'Display name');
    assert.equal(name.description.value, 'This name appears on your public profile.');
    const email = await control('#profile-email', 'textbox', 'Email');
    assert.match(email.description.value, /Used for account recovery.*Include an at sign.*Enter a domain/s);
    const digest = await control('#profile-digest', 'checkbox', 'Weekly digest');
    assert.equal(digest.description.value, 'Receive a summary every Monday.');
    const bio = await control('#profile-bio', 'textbox', 'Bio');
    assert.equal(bio.description.value, 'Write a short introduction.');
    const language = await control('#profile-language', 'combobox', 'Language');
    assert.equal(language.description.value, 'Used for notifications.');
    const visibility = await control('#profile-visibility', 'radiogroup', 'Visibility');
    assert.equal(visibility.description.value, 'Choose who can see your bio.');
    await control('#profile-visibility input', 'radio', 'Public');
    await control('#profile-visibility label:last-child input', 'radio', 'Private');
    const plan = await control('#profile-plan', 'textbox', 'Plan');
    assert(plan.properties.some(p => p.name === 'disabled' && p.value.value));
    for (const width of [1024, 360]) {
      await resize(width);
      const geometry = await evaluate(`(() => {
        const input = document.querySelector('#profile-name');
        const box = input.getBoundingClientRect();
        const label = input.labels[0].getBoundingClientRect();
        return {side: box.left >= label.right, below: box.top >= label.bottom,
          fits: [...host.querySelectorAll('input:not([data-slot=select-input]),textarea,[role=combobox],label,p,li,[role=radiogroup]')].every(el => {
            const r = el.getBoundingClientRect();
            return r.left >= 0 && r.right <= innerWidth && r.width > 0;
          })};
      })()`);
      assert.deepEqual(geometry, { side: width > 448, below: width < 448, fits: true });
      await click('label[for=profile-name]');
      assert.equal(await evaluate('document.activeElement.id'), 'profile-name');
      await send('Input.insertText', { text: 'Ada' });
      assert(await evaluate('document.activeElement.value.includes("Ada")'));
      await key('Tab', 9);
      assert(await evaluate('document.activeElement === email'));
      await key('Tab', 9);
      assert.equal(await evaluate('document.activeElement.id'), 'profile-bio');
      await click('label[for=profile-bio]');
      assert.equal(await evaluate('document.activeElement.id'), 'profile-bio');
      await send('Input.insertText', { text: 'Hi' });
      await key('Enter', 13);
      await send('Input.insertText', { text: 'Ada' });
      assert(await evaluate('document.activeElement.value.includes("Hi\\nAda")'));
      await key('Tab', 9);
      assert.equal(await evaluate('document.activeElement.id'), 'profile-language');
      // From another control, so that the label itself has to move the focus.
      await evaluate(`email.focus()`);
      assert(await evaluate('document.activeElement === email'));
      await click('label[for=profile-language]');
      assert.equal(await evaluate('document.activeElement.id'), 'profile-language');
      const select = () => evaluate(`(() => {
        const trigger = host.querySelector('#profile-language');
        return { open: trigger.getAttribute('aria-expanded') === 'true', shown: trigger.textContent.trim(),
          focused: document.activeElement === trigger };
      })()`);
      const submitted = () => evaluate(
        `host.querySelector('#profile-language').parentElement.querySelector('[data-slot=select-input]').value`);
      const before = await select();
      // Its label focuses a Select and leaves the list closed.
      assert.deepEqual(before, { open: false, shown: before.shown, focused: true });
      assert(['English', 'French'].includes(before.shown), before.shown);
      const next = before.shown === 'English' ? 'French' : 'English';
      const letter = next[0].toLowerCase();
      const code = 'Key' + letter.toUpperCase();
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: letter, code, text: letter });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: letter, code });
      assert.deepEqual(await select(), { open: false, shown: next, focused: true });
      // What a form would get is the option shown, whose value is its place.
      assert.equal(await submitted(), String(['English', 'French'].indexOf(next)));
      await key('Tab', 9);
      assert(await evaluate('document.activeElement.matches("#profile-visibility input:checked")'));
      const radio = await evaluate('document.activeElement.labels[0].textContent');
      await key('ArrowRight', 39);
      assert(await evaluate('document.activeElement.matches("#profile-visibility input:checked")'));
      assert.notEqual(await evaluate('document.activeElement.labels[0].textContent'), radio);
      await key('Tab', 9);
      assert(await evaluate('document.activeElement === digest'));
      await key(' ', 32);
      assert(await evaluate('digest.checked'));
      await click('label[for=profile-digest]');
      assert(!await evaluate('digest.checked'));
    }
    assert.deepEqual(await evaluate('events'), [[true, true], [true, false], [true, true], [true, false]]);
  }

  // Exercise the mounted Field outside its group, with a fixed viewport.
  await resize(1024);
  await evaluate(`window.standalone = document.createElement('div');
    window.nameInput = document.querySelector('#profile-name');
    standalone.append(nameInput.closest('[data-slot=field]'));
    document.body.append(standalone);
    window.edits = [];
    nameInput.addEventListener('input', e => edits.push(e.isTrusted))`);
  const checkHost = async style => {
    const geometry = await evaluate(`(() => {
      standalone.style.cssText = '${style}';
      const box = standalone.getBoundingClientRect();
      const label = nameInput.labels[0].getBoundingClientRect();
      const input = nameInput.getBoundingClientRect();
      return {
        container: getComputedStyle(standalone).containerType,
        fits: standalone.scrollWidth <= standalone.clientWidth &&
          [label, input].every(r => r.width > 0 && r.left >= box.left && r.right <= box.right + 0.1),
        aligned: box.width < 448 ? input.top >= label.bottom :
          input.left >= label.right && input.top < label.bottom,
      };
    })()`);
    assert.deepEqual(geometry, { container: 'normal', fits: true, aligned: true }, style);
    await click('label[for=profile-name]');
    assert(await evaluate('document.activeElement === nameInput'), style);
    await send('Input.insertText', { text: 'é' });
    assert(await evaluate('edits.pop() && nameInput.value.includes("é")'), style);
  };
  const intrinsic = ['width:fit-content', 'display:inline-flex', 'display:inline-grid'];
  for (const style of ['width:720px', 'width:447px', 'width:448px', 'width:260px',
    ...intrinsic, 'width:720px']) {
    await checkHost(style);
  }

  // Exercise the default Field CSS without the showcase's flex-1 utility.
  await evaluate(`window.contentBox = nameInput.parentElement;
    contentBox.classList.remove('flex-1');
    contentBox.append(email.closest('[data-slot=field]').querySelector('[data-slot=field-error]'))`);
  for (const selector of ['[data-slot=field-description]', 'li']) {
    for (const word of ['Account recovery information. ', 'unbroken']) {
      await evaluate(`contentBox.querySelector('${selector}').textContent = '${word}'.repeat(40)`);
      for (const style of ['width:449px', 'width:720px', 'width:448px', 'width:447px', ...intrinsic]) {
        await checkHost(style);
      }
      await evaluate(`contentBox.querySelector('${selector}').textContent = 'Short'`);
    }
  }
}
