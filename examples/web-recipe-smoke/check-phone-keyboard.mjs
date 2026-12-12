// Invoked by check-phone-flow.mjs --keyboard; shares its real builds/CDP flow.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';

export async function checkPhoneKeyboard({send, evaluate, tap, shot, checkScreen, state, profile, backend}) {
  const samples = [], transitions = [];
  const sample = label => evaluate(`window.phoneKeyboard.sample(${JSON.stringify(label)})`);
  const key = async (key, code) => {
    const windowsVirtualKeyCode = {Backspace:8, End:35}[key];
    await send('Input.dispatchKeyEvent', {type:'rawKeyDown', key, code, windowsVirtualKeyCode});
    await send('Input.dispatchKeyEvent', {type:'keyUp', key, code, windowsVirtualKeyCode});
    await delay(50);
  };
  const focused = async label => {
    const s = await sample(label);
    assert.equal(s.active, 'pilot', `${label}: focus remains on the real text field`);
    assert.equal(s.field.tag, 'INPUT'); assert.equal(s.field.type, 'text');
    assert.equal(s.field.value, (await state()).name, `${label}: DOM/Rust text agrees`);
    assert.equal(s.field.start, s.field.value.length, `${label}: collapsed insertion offset at end (UTF-16)`);
    assert.equal(s.field.end, s.field.start);
    assert(s.visual && s.visual.width > 0 && s.visual.height > 0, 'visualViewport available');
    assert(s.field.rect.width >= 44 && s.field.rect.height >= 44, 'field target >=44 CSS px');
    assert(s.layout.scrollWidth <= s.layout.width, 'no horizontal overflow');
    return s;
  };
  const reachable = async label => {
    // Deliberate user-scroll equivalent, not a production focus/scroll repair.
    await evaluate(`document.querySelector('#pilot').scrollIntoView({block:'center', behavior:'instant'})`);
    await delay(100);
    const s = await focused(label);
    assert(s.field.inVisualViewport && s.field.centerHit, `${label}: field reachable after explicit scrolling`);
    samples.push(s); return s;
  };
  const metrics = async (next, label) => {
    const before = await evaluate('window.phoneKeyboard.events.length');
    await send('Emulation.setDeviceMetricsOverride', {...next, deviceScaleFactor:next.dpr, mobile:true});
    // Wait for observable layout and asynchronous browser viewport notifications.
    const deadline = Date.now() + 5000;
    let s;
    do {
      s = await sample(label);
      if (s.layout.width === next.width && s.layout.height === next.height && s.layout.dpr === next.dpr
        && Math.abs(s.visual?.height - next.height) < 1) break;
      await delay(50);
    } while (Date.now() < deadline);
    assert.equal(s.layout.width, next.width); assert.equal(s.layout.height, next.height);
    assert.equal(s.layout.dpr, next.dpr); assert(Math.abs(s.visual.height - next.height) < 1);
    assert.equal(s.visual.scale, 1);
    const beforeScroll = await focused(`${label}-before-scroll`);
    await reachable(label);
    transitions.push({label, requested:next, beforeScroll,
      events:await evaluate(`window.phoneKeyboard.events.slice(${before})`)});
  };
  await checkScreen('menu');
  await tap('#start button'); await checkScreen('interaction');
  await tap('#pilot');
  await send('Input.insertText', {text:'Ari é 🚀'}); await delay(100);
  const initial = await reachable('focused-baseline');
  assert.equal((await state()).name, 'Ari é 🚀');
  await shot('focused-baseline');
  await key('Backspace', 'Backspace');
  assert.equal((await state()).name, 'Ari é ', 'desktop editing deletes the last emoji');
  await send('Input.insertText', {text:'🚀'}); await delay(50);
  await focused('edited');

  // Sensitivity control: a blurred field must fail the same focus assertion.
  await evaluate("document.querySelector('#pilot').blur()");
  await assert.rejects(() => focused('negative-blur'), /focus remains/);
  await tap('#pilot'); await key('End', 'End');
  await reachable('refocused');

  await metrics({...profile, height:320}, 'constrained-portrait');
  await evaluate('window.scrollTo({top:document.documentElement.scrollHeight, behavior:"instant"})');
  await delay(100);
  const scrolledAway = await focused('constrained-scrolled-away');
  assert(scrolledAway.layout.scrollY > 0 && !scrolledAway.field.inVisualViewport,
    'scroll stress actually moves the focused field out of view');
  samples.push(scrolledAway);
  await reachable('constrained-after-scroll');
  await shot('constrained-portrait');
  await metrics(profile, 'restored-portrait');
  const changed = {width:profile.width === 320 ? 390 : 320,
    height:profile.height === 568 ? 700 : 568, dpr:profile.dpr === 2 ? 3 : 2};
  await metrics(changed, 'changed-portrait-and-dpr');
  if (backend === 'webgpu') {
    // Expose the real canvas to let its ResizeObserver/render loop settle.
    await evaluate("document.querySelector('#flight-canvas').scrollIntoView({block:'center', behavior:'instant'})");
    const deadline = Date.now() + 5000;
    let canvas;
    do {
      canvas = await evaluate(`(() => {const c=document.querySelector('#flight-canvas'), r=c.getBoundingClientRect();
        return {width:c.width, cssWidth:r.width, hit:JSON.parse(c.dataset.hit)};})()`);
      if (canvas.width === Math.round(canvas.cssWidth * changed.dpr)) break;
      await delay(50);
    } while (Date.now() < deadline);
    assert.equal(canvas.width, Math.round(canvas.cssWidth * changed.dpr), 'live canvas DPR backing width');
    assert(canvas.hit.width >= 44 && canvas.hit.height >= 44, 'real slider target after DPR change');
    transitions.at(-1).canvas = canvas;
    await reachable('after-canvas-scroll');
  }
  await metrics(profile, 'restored-original');
  await shot('restored-original');
  const events = await evaluate('window.phoneKeyboard.events');
  for (const t of transitions) {
    assert(t.events.some(e => e.label === 'visualViewport.resize' && e.trusted), `${t.label}: real visualViewport resize event`);
  }
  assert(events.some(e => e.label === 'document.focusin' && e.active === 'pilot' && e.trusted));
  assert(events.some(e => e.label === 'document.focusout' && e.trusted));
  assert(events.some(e => e.label === 'document.input' && e.trusted && e.inputType === 'deleteContentBackward'));
  assert(events.some(e => e.label === 'window.scroll' && e.trusted), 'document scrolling observed');
  assert.equal((await state()).name, initial.field.value, 'text survives every live metrics change');
  await tap('#finish button'); await checkScreen('result');
  assert.equal(await evaluate("document.querySelector('#summary').textContent"), 'Flight saved for Ari é 🚀 at power 50.');
  await shot('result');
  await tap('#again button'); await checkScreen('menu');
  await tap('#start button'); await checkScreen('interaction');
  await tap('#pilot'); await key('End', 'End'); await reachable('reentered');
  return {samples, transitions, events, result:await state(), negativeControl:'blurred field rejected',
    visualViewportScrollObserved:events.some(e => e.label === 'visualViewport.scroll' && e.trusted),
    limits:'Desktop Chrome focus/editing/viewport evidence. Both modes use a DOM text field; no physical keyboard tray, IME, rendered caret visibility, Safari/Android or hardware acceptance.'};
}
