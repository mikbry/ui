// Build the mikui-web --features webgpu Wasm unit-test binary, generate
// fixture.js with wasm-bindgen --target web, and pass its directory here.
import assert from 'node:assert/strict';
import { withWebGpuFixture } from './webgpu_fixture_runner.mjs';

await withWebGpuFixture(process.argv[2], async ({ run, state, key, repeatKey, press, tab, reverseTab, setup, info }) => {
  const edit = (operation, project = true) => run(`fixture.menu_keyboard_edit(${JSON.stringify(operation)}, ${project})`);
  const focus = async label => {
    for (let count = 0; count < 10 && (await state()).focus !== label; count++) await tab();
    assert.equal((await state()).focus, label);
  };
  const visible = async (selected, nested = true) => {
    const value = await state();
    assert.equal(value.selected, selected, JSON.stringify(value));
    assert.equal(value.areas.length, nested ? 2 : 1);
    for (const area of value.areas) {
      assert.ok(value.row.top >= area.top - 0.1, JSON.stringify(value));
      assert.ok(value.row.bottom <= area.bottom + 0.1, JSON.stringify(value));
    }
    return value;
  };
  const activation = async (value, code) => {
    const before = (await state()).changes.length;
    const down = await key('keyDown', value);
    assert.equal(down.code, code);
    assert.equal(down.prevented, true);
    assert.equal(down.repeat, false);
    const repeat = await repeatKey(value === ' ' ? ' ' : 'Enter', code, value === ' ' ? 32 : 13);
    assert.equal(repeat.repeat, true);
    assert.equal(repeat.prevented, true);
    assert.equal((await state()).armed, true, code);
    assert.equal((await state()).changes.length, before);
    await press(value === ' ' ? '\uE007' : ' ');
    assert.equal((await state()).armed, true, 'Other physical key cannot steal release');
    await key('keyUp', value);
    assert.equal((await state()).armed, false);
    assert.equal((await state()).changes.length, before + 1);
  };

  await setup(false);
  await tab();
  assert.equal((await state()).focus, 'Button: Before');
  await tab();
  assert.equal((await state()).focus, 'Handlerless', 'Empty, disabled, all-disabled and hidden menus skipped');
  await press('\uE015'); // Down
  assert.equal((await state()).raw, 1);
  await press(' ');
  assert.deepEqual((await state()).changes, []);
  assert.equal((await state()).raw, 1, 'Handlerless release stores selection');
  await tab();
  assert.equal((await state()).focus, 'ScrollArea');
  await tab();
  assert.equal((await state()).focus, 'ScrollArea');
  await tab();
  assert.equal((await state()).focus, 'Main');
  await visible(1);
  for (const operation of ['invalid', 'missing', 'disabled_selection']) {
    await edit(operation);
    await reverseTab();
    await tab();
    await visible(1);
    assert.equal((await state()).raw === 1, false, 'Tab uses effective row without rewriting props');
    await press('\uE013'); // Up wraps to 9, skipping disabled 0/2.
    await visible(9);
    await press('\uE015');
    await visible(1);
  }
  assert.equal((await key('keyDown', '\uE015')).prevented, true);
  await visible(3);
  assert.equal((await repeatKey('ArrowDown', 'ArrowDown', 40)).prevented, true);
  await visible(4);
  await key('keyUp', '\uE015');
  for (const selected of [5, 6, 7, 8, 9, 1]) {
    await press('\uE015');
    await visible(selected);
  }
  await edit('last');
  await tab();
  assert.equal((await state()).focus, 'Button: After', 'Menu contributes one Tab stop');
  await reverseTab();
  await visible(9);
  await activation(' ', 'Space');
  await activation('\uE006', 'Enter');
  await activation('\uE007', 'NumpadEnter');
  assert.deepEqual((await state()).changes, ['9', '9', '9']);

  // Modifiers and composition must not navigate or arm a MenuList.
  for (const modifier of ['\uE009', '\uE00A', '\uE03D']) {
    await key('keyDown', modifier);
    await press('\uE013');
    await press(' ');
    await key('keyUp', modifier);
    assert.equal((await state()).raw, 9);
    assert.equal((await state()).armed, false);
  }
  await run(`canvas.dispatchEvent(new KeyboardEvent('keydown', {key:'ArrowUp', code:'ArrowUp', isComposing:true, bubbles:true, cancelable:true}));
    canvas.dispatchEvent(new KeyboardEvent('keydown', {key:' ', code:'Space', isComposing:true, bubbles:true, cancelable:true}));`);
  assert.equal((await state()).raw, 9);
  assert.equal((await state()).armed, false);

  // Navigation cancels held activation even on wrapping/repeat.
  let changes = (await state()).changes.length;
  await key('keyDown', ' ');
  await press('\uE015');
  await visible(1);
  assert.equal((await state()).armed, false);
  await key('keyUp', ' ');
  assert.equal((await state()).changes.length, changes);
  for (const cancel of ['escape', 'tab', 'blur', 'pointer']) {
    await focus('Main');
    await key('keyDown', ' ');
    if (cancel === 'escape') await press('\uE00C');
    if (cancel === 'tab') await tab();
    if (cancel === 'blur') await run('document.querySelector("#before").focus()');
    if (cancel === 'pointer') await run(`canvas.dispatchEvent(new PointerEvent('pointerdown', {pointerId:1, isPrimary:true, button:0, bubbles:true})); canvas.dispatchEvent(new PointerEvent('pointercancel', {pointerId:1, bubbles:true}));`);
    assert.equal((await state()).armed, false, cancel);
    await key('keyUp', ' ');
    assert.equal((await state()).changes.length, changes, cancel);
  }

  // Observe invalidation, restore before release: the gesture stays cancelled.
  for (const operation of ['selection', 'items', 'disable_item', 'disabled', 'empty', 'all_disabled', 'hide', 'detach', 'kind']) {
    await edit('restore');
    await run('document.querySelector("#before").focus()');
    await focus('Main');
    await key('keyDown', ' ');
    assert.equal((await state()).armed, true, operation);
    await edit(operation);
    assert.equal((await state()).armed, false, operation);
    await edit('restore');
    await key('keyUp', ' ');
    assert.equal((await state()).changes.length, changes, operation);
  }
  // Recheck on release with no projection; disabled selection cannot commit.
  await focus('Main');
  await key('keyDown', ' ');
  await edit('disable_item', false);
  await key('keyUp', ' ');
  assert.equal((await state()).changes.length, changes);
  await edit('restore');
  await focus('Main');
  await key('keyDown', ' ');
  await edit('live_handler', false);
  await key('keyUp', ' ');
  assert.equal((await state()).changes.at(-1), 'live', 'Handlers stay live until release');
  changes++;

  // Content growth before the next projection refreshes scroll limits.
  await edit('grow', false);
  await press('\uE013');
  await visible(22);
  await press(' ');
  assert.equal((await state()).raw, 22);
  await edit('restore');
  await focus('Main');
  await key('keyDown', ' ');
  await edit('confirm');
  assert.equal((await state()).armed, false);
  assert.equal((await state()).modal, true);
  const confirmOffsets = (await state()).areas.map(area => area.offset);
  await press('\uE015');
  assert.equal((await state()).raw, 1, 'ConfirmDialog owns arrow input');
  assert.deepEqual((await state()).areas.map(area => area.offset), confirmOffsets);
  await key('keyUp', ' ');
  await press('\uE00C');
  assert.equal((await state()).changes.length, changes);
  await focus('Main');
  await key('keyDown', ' ');
  await edit('alert');
  assert.equal((await state()).armed, false);
  const alertOffsets = (await state()).areas.map(area => area.offset);
  await press('\uE015');
  assert.equal((await state()).raw, 1, 'AlertDialog blocks background navigation');
  assert.deepEqual((await state()).areas.map(area => area.offset), alertOffsets);
  await key('keyUp', ' ');
  await tab();
  assert.equal((await state()).focus, 'Button: Cancel');
  await press('\uE00C');
  await run('document.querySelector("#before").focus()');
  await focus('Main');
  await key('keyDown', ' ');
  const oldId = (await state()).id;
  await edit('remove');
  await key('keyUp', ' ');
  assert.equal((await state()).armed, false);
  assert.equal((await state()).changes.length, changes);
  await run('document.querySelector("#before").focus()');
  await focus('Main');
  assert.notEqual((await state()).id, oldId, 'Generation replacement cannot inherit a held release');
  await press(' ');
  assert.equal((await state()).changes.length, changes + 1, 'Fresh input recovers');
  console.log('PASS trusted MenuList Tab/Shift+Tab, effective row, nested visibility, wrapping/repeat, release ownership, props, cancellation and modal priority');

  await setup(true);
  await tab(); // ScrollArea
  let firstId;
  for (let row = 0; row < 80; row++) {
    await tab();
    assert.equal((await state()).focus, `Row ${row}`);
    if (row === 0) firstId = (await state()).id;
    await visible(0, false);
    await press(' ');
    assert.equal((await state()).changes.at(-1), `${row}:0`);
  }
  await tab();
  assert.equal(await run('return document.activeElement.id'), 'after');
  await reverseTab();
  assert.equal((await state()).focus, 'Row 79');
  await key('keyDown', ' ');
  await reverseTab();
  await key('keyUp', ' ');
  assert.equal((await state()).changes.length, 80, 'Evicted/reused row cannot receive stale release');
  assert.equal((await state()).focus, 'Row 78');
  await press(' ');
  assert.equal((await state()).changes.at(-1), '78:0');
  for (let row = 77; row >= 0; row--) {
    await reverseTab();
    assert.equal((await state()).focus, `Row ${row}`);
    await visible(0, false);
  }
  assert.notEqual((await state()).id, firstId, 'Row 0 remounted with a new generation');
  await reverseTab();
  assert.equal((await state()).focus, 'ScrollArea');
  await reverseTab();
  assert.equal(await run('return document.activeElement.id'), 'before');
  console.log(`PASS trusted WebGPU MenuList 80-row traversal, eviction/reuse and canvas boundaries (Chrome ${info.capabilities.browserVersion})`);
}, { mount: 'menu_keyboard_mount', snapshot: 'menu_keyboard_state' });
