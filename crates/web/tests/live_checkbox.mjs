// Build the live_checkbox Wasm test binary and generate fixture.js with
// wasm-bindgen --target web --out-name fixture. Pass that output directory.
import assert from 'node:assert/strict';
import { withWebGpuFixture } from './webgpu_fixture_runner.mjs';

await withWebGpuFixture(process.argv[2], async ({ run, state, tab, press, setup, session, info }) => {
  await setup(false);
  await run(`
    window.original = document.querySelector('#retained-check');
    window.label = document.querySelector('label[for=retained-check]');
    window.events = [];
    document.addEventListener('change', event => {
      if (event.target === original) events.push(event.isTrusted);
    }, true);
  `);
  const patch = (checked, mixed, disabled) => run(`return fixture.issue_852_patch(${checked}, ${mixed}, ${disabled})`);
  const check = async (checked, mixed, disabled, changes) => {
    const snapshot = await state();
    assert.deepEqual(snapshot.model, [checked, mixed, disabled]);
    assert.deepEqual(snapshot.native, snapshot.model);
    assert.deepEqual(snapshot.changes, changes);
    assert.equal(await run(`return original === document.querySelector('#retained-check')
      && label === document.querySelector('label[for=retained-check]')
      && label.control === original`), true);
    const { nodes } = await session('/goog/cdp/execute', 'POST', { cmd: 'Accessibility.getFullAXTree', params: {} });
    const checkbox = nodes.find(node => node.role?.value === 'checkbox' && node.name?.value === 'Retained checkbox');
    assert.ok(checkbox, 'Chrome exposes the native Checkbox role and label');
    assert.equal(checkbox.properties.find(property => property.name === 'checked').value.value, mixed ? 'mixed' : String(checked));
    assert.equal(checkbox.properties.find(property => property.name === 'disabled')?.value.value ?? false, disabled);
  };
  const clickLabel = async () => {
    const element = await session('/element', 'POST', { using: 'css selector', value: 'label[for=retained-check]' });
    await session(`/element/${element['element-6066-11e4-a52e-4f735466cecf']}/click`, 'POST', {});
  };

  await check(false, false, true, []);
  await clickLabel();
  assert.deepEqual(await run('return events'), []);
  await run('document.querySelector("#after").focus()');
  await tab();
  assert.equal(await run('return document.activeElement.textContent'), 'Next');
  assert.equal(await patch(false, false, false), true);
  await run('document.querySelector("#after").focus()');
  await tab();
  assert.equal((await state()).focus, true);
  assert.equal(await patch(true, false, false), true);
  assert.equal((await state()).focus, true);
  const revision = (await state()).revision;
  assert.equal(await patch(true, false, false), false);
  assert.equal((await state()).revision, revision);
  await press(' ');
  await check(false, false, false, [false]);
  assert.equal((await state()).focus, true);
  assert.equal(await patch(false, true, false), true);
  await check(false, true, false, [false]);
  await clickLabel();
  await check(true, false, false, [false, true]);
  const beforeRejection = await state();
  for (const maskNativeState of [false, true]) {
    await run(`
      const { get } = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'indeterminate');
      Object.defineProperty(original, 'indeterminate', {
        configurable: true, get: ${maskNativeState} ? () => true : get, set() {},
      });
    `);
    await assert.rejects(patch(false, true, false), /Checkbox indeterminate write rejected/);
    await run('delete original.indeterminate');
    assert.deepEqual(await state(), beforeRejection);
  }
  await run(`
    const mixed = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'indeterminate');
    const checked = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'checked');
    Object.defineProperty(original, 'indeterminate', {
      configurable: true, get: mixed.get,
      set(value) {
        mixed.set.call(this, value);
        checked.set.call(this, true);
      },
    });
  `);
  await assert.rejects(patch(false, true, false), /Checkbox checked write rejected/);
  assert.deepEqual(await state(), beforeRejection);
  await run("delete original.indeterminate");
  assert.equal(await patch(false, true, false), true);
  assert.equal((await state()).revision, beforeRejection.revision + 1);
  await check(false, true, false, [false, true]);
  assert.equal(await patch(true, true, true), true);
  await clickLabel();
  await check(true, true, true, [false, true]);
  assert.deepEqual(await run('return events'), [true, true]);
  console.log(`PASS retained Checkbox identity, focus, trusted Space and label click, and mixed/disabled AX state (Chrome ${info.capabilities.browserVersion})`);
}, { mount: 'issue_852_mount', snapshot: 'issue_852_state' });
