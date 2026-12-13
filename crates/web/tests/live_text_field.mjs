// Build the live_text_field Wasm test binary and generate fixture.js with
// wasm-bindgen --target web --out-name fixture. Pass that output directory.
import assert from 'node:assert/strict';
import { withWebGpuFixture } from './webgpu_fixture_runner.mjs';

await withWebGpuFixture(process.argv[2], async ({ run, state, tab, press, setup, session, info }) => {
  await setup(false);
  await run(`
    window.original = document.querySelector('#after + div input');
    window.next = original.nextElementSibling;
    window.inputEvents = [];
    original.addEventListener('input', event => inputEvents.push(event.isTrusted));
  `);
  const patch = (value, placeholder, disabled) =>
    run(`return fixture.issue_296_text_field_patch(
      ${JSON.stringify(value)}, ${JSON.stringify(placeholder)}, ${disabled})`);
  const check = async (value, placeholder, disabled, calls) => {
    const snapshot = await state();
    assert.deepEqual(snapshot.model, [value, placeholder, disabled]);
    assert.deepEqual(snapshot.native, snapshot.model);
    assert.equal(snapshot.calls, calls);
    assert.equal(snapshot.modelFocused, snapshot.fieldFocused);
    assert.equal(await run(`return original === document.querySelector('#after + div input')
      && original.nextElementSibling === next`), true);
    return snapshot;
  };
  const tabIntoMount = async () => {
    await run('document.querySelector("#after").focus()');
    await tab();
  };

  await check('a🦀bc', '', true, 0);
  await tabIntoMount();
  assert.equal((await state()).nextFocused, true);
  assert.equal(await patch('a🦀bc', 'Ready', false), true);
  await tabIntoMount();
  assert.equal((await state()).fieldFocused, true);
  await run("original.setSelectionRange(1, 4, 'backward')");
  assert.equal(await patch('a🦊xy', 'Updated', false), true);
  const updated = await check('a🦊xy', 'Updated', false, 0);
  assert.equal(updated.fieldFocused, true);
  assert.deepEqual(updated.selection, [1, 4, 'backward']);
  assert.deepEqual(updated.edit, [1, 6]);
  assert.equal(await patch('a🦊xy', 'Updated', false), false);
  assert.deepEqual(await state(), updated);
  await press('q');
  const edited = await check('aqy', 'Updated', false, 0);
  assert.deepEqual(edited.edit, [2, null]);
  assert.deepEqual(await run('return inputEvents'), [true]);

  assert.equal(await patch('aqy', 'Paused', true), true);
  assert.equal((await check('aqy', 'Paused', true, 0)).fieldFocused, false);
  await tabIntoMount();
  assert.equal((await state()).nextFocused, true);
  await press(' ');
  await check('aqy', 'Paused', true, 1);

  assert.equal(await patch('aqy', 'Ready', false), true);
  await tabIntoMount();
  await run('original.setSelectionRange(2, 2)');
  await press('z');
  await check('aqzy', 'Ready', false, 1);
  assert.deepEqual(await run('return inputEvents'), [true, true]);
  assert.equal(await patch('a🦀bc', 'Ready', false), true);
  await run(`
    original.setSelectionRange(5, 5);
    original.addEventListener('input', event => {
      if (event.isTrusted) original.setSelectionRange(2, 4, 'backward');
    }, { capture: true, once: true });
    original.addEventListener('input', () => {
      window.selectionDuringInput = JSON.parse(fixture.issue_296_text_field_state());
    }, { once: true });
  `);
  await press('z');
  const duringInput = await run('return selectionDuringInput');
  assert.deepEqual(duringInput.edit, [5, 6]);
  assert.deepEqual(duringInput.selection, [3, 4, 'backward']);
  const normalized = await check('a🦀bcz', 'Ready', false, 1);
  assert.deepEqual(normalized, duringInput);
  assert.equal(await patch('a🦀bcz', 'Ready', false), false);
  assert.deepEqual(await state(), normalized);
  assert.deepEqual(await run('return inputEvents'), [true, true, true]);

  await run(`
    window.direct = document.createElement('div');
    direct.tabIndex = 0;
    direct.textContent = 'Direct focus';
    window.delegated = document.createElement('div');
    delegated.tabIndex = 0;
    window.closedRoot = delegated.attachShadow({ mode: 'closed', delegatesFocus: true });
    closedRoot.append(document.createElement('input'), document.createElement('input'));
    document.querySelector('#before').after(direct, delegated);
    window.focusState = host => [
      document.activeElement === host, host.shadowRoot === null,
      host.matches(':focus'), host.matches(':focus-within'), host.tabIndex,
    ];
    const { get } = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
    Object.defineProperty(original, 'value', {
      configurable: true, get,
      set() {
        this.focus();
        throw new Error('injected value override');
      },
    });
    document.querySelector('#before').focus();
  `);
  await tab();
  const directFocus = await run('return focusState(direct)');
  assert.deepEqual(directFocus, [true, true, true, true, 0]);
  assert.equal(await patch('direct update', 'Ready', false), true);
  assert.deepEqual(await run('return focusState(direct)'), directFocus);
  await check('direct update', 'Ready', false, 1);

  await tab();
  assert.equal(await run('return closedRoot.activeElement === closedRoot.firstElementChild'), true);
  await tab();
  assert.equal(await run('return closedRoot.activeElement === closedRoot.lastElementChild'), true);
  assert.deepEqual(await run('return focusState(delegated)'), directFocus);
  assert.equal(await patch('delegated update', 'Ready', false), true);
  assert.equal(await run('return closedRoot.activeElement === closedRoot.lastElementChild'), true);
  await press('q');
  assert.deepEqual(await run('return [...closedRoot.children].map(input => input.value)'), ['', 'q']);
  await check('delegated update', 'Ready', false, 1);
  assert.deepEqual(await run('return inputEvents'), [true, true, true]);
  await run(`
    original.focus();
    original.setSelectionRange(1, 4, 'backward');
    original.dispatchEvent(new Event('selectionchange'));
  `);
  const beforeRejection = await state();
  const attributes = () => run(`return ['placeholder', 'aria-disabled', 'tabindex', 'disabled']
    .map(name => original.getAttribute(name))`);
  const beforeAttributes = await attributes();
  await run(`
    window.rollbackEvents = [];
    original.addEventListener('blur', event => {
      rollbackEvents.push(['blur', event.isTrusted, original.disabled]);
      original.removeAttribute('disabled');
    }, { once: true });
    original.addEventListener('focus', event => {
      rollbackEvents.push(['focus', event.isTrusted, original.disabled]);
      original.placeholder = 'Changed during rollback focus';
      original.setAttribute('aria-disabled', 'true');
      original.tabIndex = -1;
      const { set } = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
      set.call(original, 'Changed during rollback focus');
      original.setSelectionRange(0, 2, 'forward');
      original.disabled = true;
      original.blur();
    }, { once: true });
  `);
  await assert.rejects(patch('a🦊xy', 'Rejected', true), /TextField disabled write rejected/);
  assert.deepEqual(await run('return rollbackEvents'), [['blur', true, true], ['focus', true, false]]);
  assert.deepEqual(await attributes(), beforeAttributes);
  assert.deepEqual(await state(), beforeRejection);

  await run(`
    window.rangeFailure = () => { throw new Error('injected selection override'); };
    original.setSelectionRange = rangeFailure;
    original.setAttribute = () => {};
  `);
  assert.equal(await patch('a🦊xy', 'Retried', false), true);
  assert.equal(await run('return original.setSelectionRange === rangeFailure'), true);
  const retried = await check('a🦊xy', 'Retried', false, 1);
  assert.equal(retried.fieldFocused, true);
  assert.equal(retried.revision, beforeRejection.revision + 1);
  assert.deepEqual(retried.selection, [1, 4, 'backward']);
  await run('delete original.setSelectionRange; delete original.setAttribute');

  await run(`
    window.staleValue = () => 'stale';
    Object.defineProperty(original, 'value', { get: staleValue });
  `);
  assert.equal(await patch('a🦀bc', 'Retried', false), true);
  await check('a🦀bc', 'Retried', false, 1);
  const selectionWasTrusted = await session('/execute/async', 'POST', {
    script: `
      const done = arguments[arguments.length - 1];
      original.addEventListener('selectionchange', event => done(event.isTrusted), { once: true });
      original.setSelectionRange(1, 3, 'backward');
    `, args: [],
  });
  assert.equal(selectionWasTrusted, true);
  const selected = await check('a🦀bc', 'Retried', false, 1);
  assert.deepEqual(selected.selection, [1, 3, 'backward']);
  assert.deepEqual(selected.edit, [1, 5]);
  await press('q');
  const typed = await check('aqbc', 'Retried', false, 1);
  assert.deepEqual(typed.edit, [2, null]);
  assert.deepEqual(await run('return inputEvents'), [true, true, true, true]);
  assert.equal(await run(`return original.value === 'stale'
    && Object.getOwnPropertyDescriptor(original, 'value').get === staleValue`), true);
  console.log(`PASS retained TextField identity, selection, trusted editing, and external focus (Chrome ${info.capabilities.browserVersion})`);
}, { mount: 'issue_296_text_field_mount', snapshot: 'issue_296_text_field_state' });
