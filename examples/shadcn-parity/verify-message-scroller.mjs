// Exercise the live transcripts through trusted input in all three panes.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = new Map();
let height = 0;
for (const {id, height: rowHeight} of JSON.parse(readFileSync(new URL('./viewer-message-scroller-rows.json', import.meta.url)))) {
  rows.set(id, {top: height, end: height + rowHeight});
  height += rowHeight;
}
const trimLabel = label => label.length > 42 ? `${label.slice(0, 39)}...` : label;
const commandLabels = [
  "We're seeing activation dip after workspace creation. Can you help me find the likely step?",
  'What should I compare before we change the onboarding flow?',
  'Can you turn that into an experiment?',
  "What's the risk if we delay the invite prompt?",
].map(trimLabel);
const outlineLabels = [
  'Review the incident handoff and tell me what to read first.',
  'What was the customer impact?',
  'What actions are open?',
  'Give me the follow-up checklist.',
].map(trimLabel);
const titles = {commands: 'Commands', visibility: 'Transcript Outline', scrollable: 'Scroll Status'};
const statuses = {
  top: 'You are at the top. You can only scroll down.',
  middle: 'You can scroll both ways.',
  bottom: 'You are at the bottom. You can only scroll up.',
};
const normalize = text => (text ?? '').replaceAll('…', '...').replace(/\s+/g, ' ').trim();
const active = value => value === true || value === 'true';
const names = items => items.map(item => normalize(item.label));

function domState(row, reference) {
  return `(() => {
    const root = document.querySelector(${JSON.stringify(`[data-example="${row}"],.sample-id-${row}`)});
    if (!root) return null;
    const rect = element => element?.getBoundingClientRect().toJSON();
    const describe = element => ({...rect(element), label: element.getAttribute('aria-label') || element.textContent.trim()});
    const shown = element => {
      const {width,height} = rect(element);
      return width > 0 && height > 0 && !element.closest('[hidden],[data-starting-style],[data-ending-style]')
        && getComputedStyle(element).visibility !== 'hidden';
    };
    const find = (selector, scope = root) => [...scope.querySelectorAll(selector)].find(shown);
    const viewport = find('[data-slot=message-scroller-viewport]');
    if (!viewport) return null;
    const end = root.querySelector('[data-slot=message-scroller-button]');
    const trigger = find('[data-slot=dropdown-menu-trigger],button[aria-label="Open transcript outline"]');
    const items = [...viewport.querySelectorAll('[data-slot=message-scroller-item]')];
    const anchors = items.filter(item => item.dataset.scrollAnchor === 'true');
    const indicators = [...(trigger?.querySelectorAll('[data-current]') ?? [])];
    const current = items.find(item => item.dataset.current === 'true')
      ?? anchors[indicators.findIndex(item => item.dataset.current === 'true')];
    const menu = find('[role=menu]', document);
    const outline = find('[data-slot=hover-card-content]', document);
    return {
      viewport: {...rect(viewport), offset: viewport.scrollTop, label: viewport.getAttribute('aria-label')},
      end: end && {...describe(end), active: end.dataset.active},
      trigger: trigger && describe(trigger), current: current?.dataset.messageId,
      items: items.map(item => ({...rect(item), id:item.dataset.messageId})),
      choices: menu ? [...menu.querySelectorAll('[role=menuitem]')].filter(shown).map(describe) : [],
      outline: outline ? [...outline.querySelectorAll('button')].filter(shown).map(describe) : [],
      status: root.querySelector(${JSON.stringify(reference ? '[data-slot=card-footer]' : '[data-slot=message-scroller-status]')})?.textContent,
      text: root.textContent,
    };
  })()`;
}

function gpuState(row) {
  const {top, end} = rows.get(row);
  return `import('./pkg-canvas/shadcn_parity.js').then(m => {
    const origin = document.querySelector('canvas').getBoundingClientRect();
    const hostRect = r => ({...r, x: r.x + origin.x, y: r.y + origin.y});
    const fits = (outer,r) => r.x+r.width/2 >= outer.x && r.x+r.width/2 <= outer.x+outer.width
      && r.y+r.height/2 >= outer.y && r.y+r.height/2 <= outer.y+outer.height;
    const inRow = part => part.y >= ${top} && part.y < ${end};
    const controls = JSON.parse(m.debug_example_controls());
    const rowControls = controls.filter(inRow);
    const elements = JSON.parse(m.debug_example_elements()).filter(inRow);
    const viewport = rowControls.find(part => part.slot === 'message-scroller-viewport');
    if (!viewport) return null;
    const end = rowControls.find(part => part.slot === 'message-scroller-button');
    const status = rowControls.find(part => part.slot === 'message-scroller-status');
    const trigger = rowControls.find(part => ['Jump to...', 'Open transcript outline'].includes(part.label));
    const items = rowControls.filter(part => part.slot === 'message-scroller-item');
    const layers = JSON.parse(m.debug_anchored_overlays());
    const choices = layers.controls.filter(part => part.layer != null && part.role === 'menuitem')
      .sort((a,b) => a.y-b.y)
      .map(part => hostRect({...part, label: part.name, x: part.x-part.width/2, y: part.y-part.height/2}));
    const outline = ${JSON.stringify(row)} === 'visibility' && !choices.length
      ? controls.filter(part => part.kind === 'button' && layers.layers.some(layer => fits(layer,part)))
        .sort((a,b) => a.y-b.y).map(hostRect)
      : [];
    return {
      viewport: hostRect(viewport), end: end && hostRect(end), trigger: trigger && hostRect(trigger),
      current: items.find(item => item.current === true || item.current === 'true')?.id,
      items: items.map(hostRect), choices, outline,
      status: status && (status.text || status.label || elements.find(el => el.kind === 'text' && fits(status,el))?.text),
      text: elements.map(part => part.text).join(' '),
    };
  })`;
}

async function verify(cdp, host, dir) {
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  if (host === 'reference') await read(`document.documentElement.dir = ${JSON.stringify(dir)}`);
  const state = row => read(host === 'gpu' ? gpuState(row) : domState(row, host === 'reference'));
  async function until(row, match, label) {
    let current;
    for (let attempt = 0; attempt < 60; attempt++) {
      current = await state(row);
      if (current && match(current)) return current;
      await delay(50);
    }
    assert.fail(`${host} ${row} ${label}: ${JSON.stringify(current)}`);
  }
  const mouse = (type, x, y, extra = {}) => cdp.send('Input.dispatchMouseEvent', {type, x, y, ...extra});
  async function input(rect, action = 'click', deltaY) {
    assert.ok(rect?.width > 0 && rect.height > 0, `${host} missing ${action} target`);
    const x = rect.x + rect.width / 2;
    const y = rect.y + rect.height / 2;
    await mouse('mouseMoved', x, y);
    if (action === 'click') {
      for (const type of ['mousePressed', 'mouseReleased']) {
        await mouse(type, x, y, {button: 'left', clickCount: 1});
      }
    } else if (action === 'wheel') {
      await mouse('mouseWheel', x, y, {deltaX: 0, deltaY});
    }
  }
  async function key(key, windowsVirtualKeyCode) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key, windowsVirtualKeyCode,
        text: type === 'keyDown' && key === 'Enter' ? '\r' : undefined,
      });
    }
  }
  async function size(width) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: height + 32, deviceScaleFactor: 1, mobile: false});
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
    for (const [row, title] of Object.entries(titles)) {
      const {viewport} = await until(row, s => s.viewport.height > 0 && normalize(s.text).includes(title), 'shows the pinned heading');
      assert.ok(viewport.x >= -1 && viewport.x + viewport.width <= width + 1,
        `${host} ${row} viewport fits ${width}px`);
      assert.ok(viewport.height < rows.get(row).end - rows.get(row).top, `${host} ${row} viewport is contained in the row`);
    }
  }

  assert.equal(await read('document.documentElement.dataset.component'), 'message-scroller');
  await size(840);
  // Keep the command menu outside the transform. The target row is
  // measured in visual coordinates while the native scrollTop is local.
  const scaled = host === 'dom' && dir === 'rtl';
  if (scaled) {
    await read(`Object.assign(document.querySelector('[data-slot=message-scroller-viewport]').style,
      {flex:'0 0 100.25px', transformOrigin:'top center', transform:'scale(0.5)'}); true`);
  }
  const commands = await until('commands', s => s.viewport.offset > 0 && !active(s.end?.active), 'opens at the end');
  await input(commands.trigger);
  const menu = await until('commands', s => s.choices.length === commandLabels.length, 'opens command menu');
  assert.deepEqual(names(menu.choices), commandLabels, `${host} command menu order`);
  await key('Home', 36);
  await key('ArrowDown', 40);
  await key('Enter', 13);
  const jumped = await until('commands', s => {
    const target = s.items.find(item => item.id === 'command-compare');
    return s.choices.length === 0 && active(s.end?.active) && s.viewport.offset > 0
      && s.viewport.offset < commands.viewport.offset - 20 && target
      && target.y >= s.viewport.y - 2 && target.y <= s.viewport.y + 90;
  }, 'jumps to the selected comparison turn');
  assert.equal(normalize(jumped.end.label), 'Scroll to end', `${host} return button name`);
  if (scaled) {
    const target = jumped.items.find(row => row.id === 'command-compare');
    assert.ok(Math.abs(target.y - jumped.viewport.y - 10) <= 2, 'scaled jump respects local content padding');
  }
  await input(jumped.end);
  await until('commands', s => !active(s.end?.active) && s.viewport.offset > jumped.viewport.offset + 20,
    'returns to the latest messages');

  const visibility = await until('visibility', s => s.trigger && s.viewport.offset > 0
    && s.current === 'vis-checklist', 'outline starts at the latest anchor');
  assert.equal(normalize(visibility.trigger.label), 'Open transcript outline');
  await input(visibility.trigger, 'hover');
  const outline = await until('visibility', s => s.outline.length === outlineLabels.length, 'opens transcript outline on hover');
  assert.deepEqual(names(outline.outline), outlineLabels, `${host} outline order`);
  await mouse('mouseMoved', 2, 2);
  await until('visibility', s => s.outline.length === 0, 'closes the outline after pointer exit');
  await input(visibility.trigger, 'hover');
  const reopened = await until('visibility', s => s.outline.length === outlineLabels.length, 'reopens transcript outline');
  await input(reopened.outline[1]);
  await until('visibility', s => s.viewport.offset < visibility.viewport.offset - 20
    && s.current === 'vis-impact', 'marks the selected anchor current');
  await mouse('mouseMoved', 2, 2);
  await key('Escape', 27);
  await until('visibility', s => s.outline.length === 0, 'dismisses a focused outline with Escape');

  if (host !== 'reference') {
    // Press before the pointer dwell elapses. Activation should focus the
    // first turn, so Tab reaches the second turn and leaves the popup open.
    const current = await state('visibility');
    await input(current.end);
    await until('visibility', s => s.current === 'vis-checklist', 'returns to last turn');
    await input(current.trigger);
    await until('visibility', s => s.outline.length === outlineLabels.length, 'press opens outline');
    await key('Tab', 9);
    await key('Enter', 13);
    await until('visibility', s => s.current === 'vis-impact', 'Tab and Enter select the second turn');
    await key('Escape', 27);
    await delay(810);
    await until('visibility', s => !s.outline.length, 'Escape suppresses a stationary pointer');
    await mouse('mouseMoved', 2, 2);
  }

  const status = level => until('scrollable', s => normalize(s.status) === statuses[level], `reports ${level}`);
  const top = await status('top');
  assert.ok(top.viewport.offset < 2 && active(top.end?.active), `${host} status and end button agree at top`);
  await input(top.viewport, 'wheel', 240);
  const middle = await status('middle');
  assert.ok(middle.viewport.offset > top.viewport.offset + 20, `${host} wheel moves the transcript`);
  await input(middle.end);
  const bottom = await status('bottom');
  assert.ok(bottom.viewport.offset > middle.viewport.offset && !active(bottom.end?.active), `${host} bottom status and return button agree`);
  await input(bottom.viewport);
  await key('Home', 36);
  await status('top');

  await size(320);
  if (host !== 'reference') {
    const {trigger} = await state('visibility');
    assert.ok(trigger.x >= 0 && trigger.x + trigger.width <= 320, host + ' narrow outline is reachable');
    await input(trigger, 'hover');
    await until('visibility', s => s.outline.length === outlineLabels.length, 'opens narrow outline');
    await mouse('mouseMoved', 2, 2);
    await until('visibility', s => !s.outline.length, 'closes narrow outline');
    await cdp.send('Emulation.setTouchEmulationEnabled', {enabled:true, maxTouchPoints:1});
    const tap = async ({x,y,width,height}) => {
      await cdp.send('Input.dispatchTouchEvent', {type:'touchStart', touchPoints:[{x:x+width/2,y:y+height/2,id:1}]});
      await cdp.send('Input.dispatchTouchEvent', {type:'touchEnd', touchPoints:[]});
    };
    await tap(trigger);
    const opened = await until('visibility', s => s.outline.length === outlineLabels.length, 'opens outline with touch');
    await delay(410);
    await tap(opened.outline[0]);
    await until('visibility', s => s.current === 'vis-brief', 'touch selects the first turn');
    await tap({x:1,y:1,width:2,height:2});
    await until('visibility', s => !s.outline.length, 'touch outside closes outline');
    await cdp.send('Emulation.setTouchEmulationEnabled', {enabled:false});
  }
  const narrow = await status('top');
  await input(narrow.viewport, 'wheel', 160);
  const midway = await status('middle');
  if (host !== 'reference') {
    // At 320 px the bottom caption wraps to two lines. Wait for reflow
    // and verify that the final message is still fully readable.
    await input(midway.end);
    await status('bottom');
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
    const settled = await status('bottom');
    const last = settled.items.find(item => item.id === 'scrollable-12');
    assert.ok(last && last.y + last.height <= settled.viewport.y + settled.viewport.height + 1,
      host + ' narrow footer keeps the final row visible');
    assert.ok(!active(settled.end?.active), host + ' narrow end stays inactive');
  }
}

try {
  const requested = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (requested.length && !requested.includes(host)) continue;
    if (process.env.VIEWER_HOST && host !== process.env.VIEWER_HOST) continue;
    for (const dir of ['ltr', 'rtl']) {
      const params = new URLSearchParams({component: 'message-scroller', dir, theme: dir === 'rtl' ? 'dark' : 'light'});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, dir));
    }
    console.log('Verified Message Scroller', host);
  }
} finally {
  closeServer();
}
