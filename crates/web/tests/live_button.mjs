// Build the live_button Wasm test binary and generate fixture.js with
// wasm-bindgen --target web --out-name fixture. Pass that output directory.
import assert from 'node:assert/strict';
import { withWebGpuFixture } from './webgpu_fixture_runner.mjs';

await withWebGpuFixture(process.argv[2], async ({ run, state, tab, press, setup, session, info }) => {
  await setup(false);
  await run(`
    window.original = document.querySelector('#after + div button');
    window.next = original.nextElementSibling;
    window.clicks = [];
    original.addEventListener('click', event => clicks.push(event.isTrusted));
  `);
  const patch = (label, disabled) => run(`return fixture.issue_296_patch(${JSON.stringify(label)}, ${disabled})`);
  const check = async (label, disabled, calls) => {
    const snapshot = await state();
    assert.deepEqual(snapshot.model, [label, disabled]);
    assert.deepEqual(snapshot.native, snapshot.model);
    assert.equal(snapshot.calls, calls);
    assert.equal(await run(`return original === document.querySelector('#after + div button')
      && original.nextElementSibling === next && original.type === 'button'`), true);
    assert.deepEqual(await run(`return [original.getAttribute('aria-label'),
      original.getAttribute('aria-disabled')]`), [label || null, disabled ? 'true' : null]);
    return snapshot;
  };
  const button = await session('/element', 'POST', { using: 'css selector', value: '#after + div button' });
  const click = () => session(`/element/${button['element-6066-11e4-a52e-4f735466cecf']}/click`, 'POST', {});
  const tabFromBeforeMount = async () => {
    await run('document.querySelector("#after").focus()');
    await tab();
  };

  await check('Retained', true, 0);
  await click();
  await tabFromBeforeMount();
  assert.equal(await run('return document.activeElement === next'), true);
  assert.equal(await patch('Retained', false), true);
  await tabFromBeforeMount();
  assert.equal((await state()).focus, true);

  const label = 'Lancer ▶';
  assert.equal(await patch(label, false), true);
  const updated = await check(label, false, 0);
  assert.equal(updated.focus, true);
  assert.equal(await patch(label, false), false);
  assert.deepEqual(await state(), updated);
  await press(' ');
  await check(label, false, 1);
  await press('\uE007');
  await check(label, false, 2);
  await click();
  await check(label, false, 3);

  assert.equal(await patch(label, true), true);
  await click();
  await tabFromBeforeMount();
  assert.equal(await run('return document.activeElement === next'), true);
  await check(label, true, 3);
  assert.deepEqual(await run('return clicks'), [true, true, true]);

  assert.equal(await patch('', false), true);
  await tabFromBeforeMount();
  assert.equal((await state()).focus, true);
  await click();
  await check('', false, 4);
  assert.deepEqual(await run('return clicks'), [true, true, true, true]);
  console.log(`PASS retained Button identity, focus, and trusted activation (Chrome ${info.capabilities.browserVersion})`);
}, { mount: 'issue_296_mount', snapshot: 'issue_296_state' });
