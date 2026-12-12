// Generate fixture.js from the toggle_keyboard Wasm test binary; pass its directory.
import assert from 'node:assert/strict';
import { withWebGpuFixture } from './webgpu_fixture_runner.mjs';

await withWebGpuFixture(process.argv[2], async ({ run, state, key, repeatKey, press, tab, reverseTab, setup, info }) => {
  await setup(false);
  await tab(); // Enter canvas on Before.
  assert.equal((await state()).focus, 'Button: Before');
  await tab(); // Disabled and hidden Toggles are skipped.
  assert.equal((await state()).focus, 'Toggle: unchecked');
  await key('keyDown', ' ');
  await repeatKey(' ', 'Space', 32); // A held physical key produces repeat.
  assert.equal((await state()).armed, true);
  assert.equal((await state()).focus, 'Toggle: unchecked');
  await press('\uE007'); // Enter cannot steal Space's release.
  assert.equal((await state()).armed, true);
  await key('keyUp', ' ');
  assert.equal((await state()).focus, 'Toggle: checked');
  await press('\uE007');
  assert.equal((await state()).focus, 'Toggle: unchecked');

  await tab();
  await key('keyDown', ' ');
  assert.deepEqual((await state()).changes, []);
  await key('keyUp', ' ');
  assert.deepEqual((await state()).changes, ['true']);
  await key('keyDown', ' ');
  await press('\uE00C'); // Escape cancels the gesture.
  await key('keyUp', ' ');
  assert.deepEqual((await state()).changes, ['true']);

  // Responsive projection observes a hidden target, then showing it again
  // cannot recover the old held gesture.
  await run('document.querySelector("#before").focus()');
  await tab();
  await tab();
  await key('keyDown', ' ');
  await run('canvas.style.width = "400px"');
  await run('return new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(null))))');
  assert.equal((await state()).armed, false);
  await run('canvas.style.width = "800px"');
  await key('keyUp', ' ');
  assert.deepEqual((await state()).changes, ['true']);
  await run('document.querySelector("#before").focus()');
  await tab();
  await tab();
  assert.equal((await state()).focus, 'Toggle: unchecked');
  console.log('PASS trusted Toggle release, repeat, key ownership, handlerless mutation, Escape and responsive projection');

  await setup(true);
  await tab(); // ScrollArea
  for (let index = 0; index < 80; index++) {
    await tab();
    assert.equal((await state()).focus, 'Toggle: unchecked');
    await press(' ');
    assert.equal((await state()).changes.at(-1), `${index}:true`);
  }
  await tab();
  assert.equal(await run('return document.activeElement.id'), 'after');
  await reverseTab(); // Back into the last materialized Toggle.
  assert.equal((await state()).focus, 'Toggle: checked');
  await reverseTab();
  await press(' ');
  assert.equal((await state()).changes.at(-1).split(':')[0], '78');
  console.log(`PASS trusted WebGPU windowed Toggle Tab/Shift+Tab and canvas boundary traversal (Chrome ${info.capabilities.browserVersion})`);
});
