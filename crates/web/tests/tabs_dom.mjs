// The reports of decided Tabs under the browser's own mouse, touch and keys.
// Build the tabs_dom test binary, generate fixture.js with
// wasm-bindgen --target web --out-name fixture, and pass the output directory.
import assert from 'node:assert/strict';
import { withWebGpuFixture } from './webgpu_fixture_runner.mjs';

const [directory] = process.argv.slice(2);

await withWebGpuFixture(directory, async ({ run, press, key, repeatKey, setup, session }) => {
  const failures = [];
  const state = async () => JSON.parse(await run('return fixture.tabs_dom_state()'));
  const check = async (step, focused, heard) => {
    const got = await state();
    const same = JSON.stringify(got) === JSON.stringify([focused, heard]);
    if (!same) failures.push(step);
    console.log(`${same ? 'ok  ' : 'FAIL'} ${step}: ${JSON.stringify(got)}`);
  };
  const click = async (at, pointerType = 'mouse') => {
    const [x, y] = (await run(`return Array.from(fixture.tabs_dom_center(${at}))`)).map(Math.round);
    await session('/actions', 'POST', { actions: [{ type: 'pointer', id: pointerType,
      parameters: { pointerType }, actions: [{ type: 'pointerMove', duration: 0, x, y },
        { type: 'pointerDown', button: 0 }, { type: 'pointerUp', button: 0 }] }] });
    await new Promise(resolve => setTimeout(resolve, 100));
  };
  const mount = async activateOnFocus => {
    await setup(activateOnFocus);
    await new Promise(resolve => setTimeout(resolve, 200));
  };
  const enter = ['\uE007', 'Enter', 'Enter', 13];
  const space = [' ', ' ', 'Space', 32];

  await mount(false);
  await click(1);
  await check('click', 'b', [1]);
  await click(2, 'touch');
  await check('tap', 'c', [2]);
  for (const [value, name, code, virtual] of [enter, space]) {
    await press(value);
    await check(`${code}`, 'c', [2]);
    await key('keyDown', value);
    for (let i = 0; i < 3; i++) await repeatKey(name, code, virtual);
    await key('keyUp', value);
    await check(`held ${code}`, 'c', [2]);
  }
  await press('\uE012');
  await check('arrow', 'b', []);
  await press('\uE004');
  await check('Tab into the panel', null, []);

  await mount(true);
  await press('\uE004');
  await press('\uE004');
  await state();
  await press('\uE014');
  await check('arrow that activates', 'b', [1]);
  await press('\uE007');
  await check('Enter after it', 'b', [1]);
  // A press focuses and then clicks: core reports a decided tab for each.
  await click(2);
  const got = await state();
  console.log(`     press on an unfocused tab that activates on focus: ${JSON.stringify(got)}`);

  assert.deepEqual(failures, []);
}, { mount: 'tabs_dom_mount' });
