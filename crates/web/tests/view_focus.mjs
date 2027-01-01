// The focus of a group of views with the browser's own mouse, touch and keys.
// Build the view_focus_dom or view_focus_canvas test binary, generate
// fixture.js with wasm-bindgen --target web --out-name fixture, and pass the
// output directory and `dom` or `canvas`.
import assert from 'node:assert/strict';
import { withWebGpuFixture } from './webgpu_fixture_runner.mjs';

const [directory, host] = process.argv.slice(2);
assert.ok(['dom', 'canvas'].includes(host), 'Pass dom or canvas');

await withWebGpuFixture(directory, async ({ run, press, tab, reverseTab, setup, session }) => {
  const failures = [];
  const state = async () => JSON.parse(await run('return fixture.view_focus_state()'));
  const check = async (step, member, ring, heard = []) => {
    const got = await state();
    try {
      assert.deepEqual(got, [member, ring, heard]);
      console.log(`ok   ${step}: ${JSON.stringify(got)}`);
    } catch {
      failures.push(step);
      console.log(`FAIL ${step}: got ${JSON.stringify(got)}, not ${JSON.stringify([member, ring, heard])}`);
    }
  };
  const center = async member => (await run(`return Array.from(fixture.view_focus_center(${member}))`)).map(Math.round);
  const away = { type: 'pointerMove', duration: 50, x: 600, y: 400 };
  const pointer = async (pointerType, actions) => {
    await session('/actions', 'POST', { actions: [{ type: 'pointer', id: pointerType,
      parameters: { pointerType }, actions }] });
    await new Promise(resolve => setTimeout(resolve, 100));
  };
  const to = async member => {
    const [x, y] = await center(member);
    return { type: 'pointerMove', duration: 0, x, y };
  };
  const click = async (member, button = 0) => pointer('mouse',
    [await to(member), { type: 'pointerDown', button }, { type: 'pointerUp', button }]);
  const dragOff = async member => pointer('mouse',
    [await to(member), { type: 'pointerDown', button: 0 }, away, { type: 'pointerUp', button: 0 }]);
  const tap = async member => pointer('touch',
    [await to(member), { type: 'pointerDown', button: 0 }, { type: 'pointerUp', button: 0 }]);
  const swipeOff = async member => pointer('touch',
    [await to(member), { type: 'pointerDown', button: 0 }, away, { type: 'pointerUp', button: 0 }]);
  const mount = async marked => {
    await setup(marked);
    await new Promise(resolve => setTimeout(resolve, 200));
  };

  await mount(true);
  await dragOff(2);
  await check('press and release elsewhere', '2', false, ['focus 2']);
  await click(3);
  await check('click', '3', false, ['focus 3', 'activate 3']);
  await press('\uE014');
  await check('arrow that moves nothing', '3', true);
  for (const [step, key, heard] of [['Enter', '\uE007', ['activate 2']], ['Space', ' ', ['activate 2']]]) {
    await click(step === 'Enter' ? 3 : 0);
    await click(2);
    await state();
    await check(`click before ${step}`, '2', false);
    await press(key);
    await check(`${step} after a click`, '2', true, heard);
  }
  await click(0);
  await state();
  // Shift held, then an arrow.
  const shiftKey = async key => session('/actions', 'POST', { actions: [{ type: 'key', id: 'keyboard', actions: [
    { type: 'keyDown', value: '\uE008' }, { type: 'keyDown', value: key },
    { type: 'keyUp', value: key }, { type: 'keyUp', value: '\uE008' }] }] });
  await shiftKey('\uE012');
  await check('Shift and an arrow that moves nothing', '0', true);
  await click(2);
  await state();
  await click(1);
  await check('press on the disabled member', null, false);
  await click(2);
  await state();
  await click(3, 2);
  await check('right press', '3', false, ['focus 3']);
  // The context menu of the browser stays open until dismissed.
  await press('\uE00C');
  await click(1, 2);
  await check('right press on the disabled member', null, false);
  await press('\uE00C');

  await mount(true);
  await tap(2);
  await check('tap', '2', false, ['focus 2', 'activate 2']);
  await swipeOff(3);
  await check('touch that moves away', '2', false);
  await swipeOff(1);
  await check('touch that moves away from the disabled member', '2', false);
  await tap(1);
  await check('tap on the disabled member', null, false);

  // From the control before, through the group, and back.
  await mount(true);
  await click(0);
  await state();
  await press('\uE014');
  await check('arrow onto the disabled member', '1', true);
  await press('\uE007');
  await check('Enter on it', '1', true);
  await tab();
  await check('Tab away', null, false);
  await reverseTab();
  await check('Shift+Tab back to it', '1', true);

  if (host === 'dom') {
    await mount(true);
    // On the member's own box, beside its text.
    await run(`document.querySelector('[data-member="2"]').style.padding = '12px'`);
    const [x, y] = await center(2);
    await pointer('mouse', [{ type: 'pointerMove', duration: 0, x: x - 4, y }, { type: 'pointerDown', button: 0 },
      { type: 'pointerUp', button: 0 }]);
    assert.equal(await run(`return document.elementFromPoint(${x - 4}, ${y}).dataset.member`), '2');
    await check('click beside the text', '2', false, ['focus 2', 'activate 2']);
    await press(' ');
    await check('Space after it', '2', true, ['activate 2']);

    // A tab stop apart from the present member.
    await mount(true);
    await run(`for (const at of document.querySelectorAll('[data-member]'))
      at.tabIndex = at.dataset.member === '3' ? 0 : -1;
      [...document.querySelectorAll('button')].find(at => at.textContent === 'Before' && at.id !== 'before').focus()`);
    await tab();
    await check('Tab onto another stop', '3', true, ['focus 3']);
  }

  await mount(false);
  await click(2);
  await check('ordinary group: click', '2', host === 'canvas', ['activate 2']);
  await dragOff(3);
  const ordinary = await state();
  console.log(`     ordinary group: press and release elsewhere: ${JSON.stringify(ordinary)}`);

  assert.deepEqual(failures, []);
}, { mount: 'view_focus_mount' });
