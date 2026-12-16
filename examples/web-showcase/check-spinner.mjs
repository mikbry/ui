// Run through the showcase Chrome harness with --spinner.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkSpinner({ send, evaluate, origin }) {
  const motion = value => send('Emulation.setEmulatedMedia', {
    features: [{ name: 'prefers-reduced-motion', value }],
  });
  await motion('no-preference');
  await send('Page.navigate', { url: origin });
  const selector = 'svg.mikui-spinner[role=status]';
  const deadline = Date.now() + 10000;
  while (!await evaluate(`document.querySelector('${selector}') !== null`)) {
    assert(Date.now() < deadline, 'Spinner preview did not mount');
    await delay(50);
  }
  const clip = await evaluate(`(() => {
    window.icons = [...document.querySelectorAll('${selector}')];
    icons[0].scrollIntoView({block:'center', behavior:'instant'});
    window.fruit = document.querySelector('#native-select-example [name=fruit]');
    fruit.focus({preventScroll:true});
    icons[0].focus();
    const { x, y, width, height } = icons[0].getBoundingClientRect();
    return { x: x + scrollX, y: y + scrollY, width, height, scale: 1 };
  })()`);
  assert.deepEqual([clip.width, clip.height], [16, 16]);
  assert(await evaluate('icons.length === 2 && document.activeElement === fruit'));
  const { nodes } = await send('Accessibility.getFullAXTree');
  for (const name of ['Loading', 'Saving changes']) {
    const status = nodes.find(n => n.role.value === 'status' && n.name?.value === name);
    assert(status, name);
    assert(!status.properties.some(p => p.name === 'focusable' && p.value.value));
  }

  const count = () => evaluate('icons.flatMap(icon => icon.getAnimations({subtree:true})).length');
  const progressMotion = () => evaluate(
    'Array.from(document.querySelectorAll("progress"), bar => bar.getAnimations().length)'
  );
  const capture = async () => (await send('Page.captureScreenshot', { clip })).data;
  assert.equal(await count(), 2);
  const first = await capture();
  await delay(200);
  assert.notEqual(await capture(), first, 'rendered arc must move');
  await motion('reduce');
  assert.equal(await count(), 0);
  assert.deepEqual(await progressMotion(), [0, 0, 0]);
  const still = await capture();
  await delay(100);
  assert.equal(await capture(), still, 'reduced-motion status must stay still');
  await motion('no-preference');
  assert.equal(await count(), 2);
  await evaluate('icons[0].classList.add("hidden"); icons[1].remove()');
  assert.equal(await count(), 0);
  // Removing Spinner must leave the indeterminate Progress animation running.
  assert.deepEqual(await progressMotion(), [0, 1, 0]);
  assert(await evaluate('document.activeElement === fruit'), 'Spinner teardown preserves Native Select focus');
  assert.notEqual(await capture(), still, 'reduced-motion status must remain visible');
  console.log('Spinner passed in Chrome with named statuses, motion, reduced motion and teardown');
}
