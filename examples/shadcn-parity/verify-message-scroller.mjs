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
const titles = {
  'opening-position': 'Opening Position',
  'load-history': 'Load History',
  commands: 'Commands',
  visibility: 'Transcript Outline',
  scrollable: 'Scroll Status',
};
const positionLabels = ['start', 'end', 'last-anchor'];
const historyIds = Array.from({length: 10}, (_, index) => `${index % 2 === 0 ? 'user' : 'assistant'}-${index + 1}`);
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
    const describe = element => ({
      ...rect(element), label: element.getAttribute('aria-label') || element.textContent.trim(),
      selected: element.getAttribute('aria-selected') === 'true',
      disabled: element.disabled || element.getAttribute('aria-disabled') === 'true',
    });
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
    const items = [...viewport.querySelectorAll('[data-slot=message-scroller-item]')].filter(shown);
    const anchors = items.filter(item => item.dataset.scrollAnchor === 'true');
    const indicators = [...(trigger?.querySelectorAll('[data-current]') ?? [])];
    const current = items.find(item => item.dataset.current === 'true')
      ?? anchors[indicators.findIndex(item => item.dataset.current === 'true')];
    const menu = find('[role=menu]', document);
    const outline = find('[data-slot=hover-card-content]', document);
    const tabs = [...root.querySelectorAll('[role=tab]')].map(describe);
    const buttons = [...root.querySelectorAll('button')].map(describe);
    return {
      viewport: {...rect(viewport), offset: viewport.scrollTop, maxOffset: viewport.scrollHeight - viewport.clientHeight,
        label: viewport.getAttribute('aria-label')},
      end: end && {...describe(end), active: end.dataset.active},
      trigger: trigger && describe(trigger), current: current?.dataset.messageId,
      items: items.map(item => ({...rect(item), id:item.dataset.messageId})),
      tabs,
      load: buttons.find(part => ['Load History','History Loaded'].includes(part.label)),
      reset: buttons.find(part => part.label === 'Reset loaded messages'),
      announcement: [...document.querySelectorAll(${JSON.stringify(reference ? '[data-sonner-toast]' : '[data-slot=message-scroller-notice][role=status]')})].filter(shown)
        .map(part => part.textContent).join(' '),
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
    const ownsItem = id => ${JSON.stringify(row)} === 'load-history'
      ? ${JSON.stringify(historyIds)}.includes(id)
      : ${JSON.stringify(row)} === 'opening-position' && id?.startsWith('open-');
    const items = controls.filter(part => part.slot === 'message-scroller-item' && (inRow(part) || ownsItem(part.id)));
    const layers = JSON.parse(m.debug_anchored_overlays());
    const choices = layers.controls.filter(part => part.layer != null && part.role === 'menuitem')
      .sort((a,b) => a.y-b.y)
      .map(part => hostRect({...part, label: part.name, x: part.x-part.width/2, y: part.y-part.height/2}));
    const outline = ${JSON.stringify(row)} === 'visibility' && !choices.length
      ? controls.filter(part => part.kind === 'button' && layers.layers.some(layer => fits(layer,part)))
        .sort((a,b) => a.y-b.y).map(hostRect)
      : [];
    const buttons = rowControls.filter(part => part.kind === 'button').map(hostRect);
    return {
      viewport: hostRect(viewport), end: end && hostRect(end), trigger: trigger && hostRect(trigger),
      current: items.find(item => item.current === true || item.current === 'true')?.id,
      items: items.map(hostRect), choices, outline,
      tabs: rowControls.filter(part => part.role === 'tab').map(hostRect),
      load: buttons.find(part => ['Load History','History Loaded'].includes(part.label)),
      reset: buttons.find(part => part.label === 'Reset loaded messages'),
      announcement: rowControls.filter(part => part.slot === 'message-scroller-notice' && part.role === 'status')
        .map(part => part.label || part.text).join(' '),
      status: status && (status.text || status.label || elements.find(el => el.kind === 'text' && fits(status,el))?.text),
      text: elements.map(part => part.text).join(' '),
    };
  })`;
}

async function verify(cdp, host, dir) {
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  if (host === 'reference') await read(`document.documentElement.dir = ${JSON.stringify(dir)}`);
  const state = row => read(host === 'gpu' ? gpuState(row) : domState(row, host === 'reference'));
  async function until(row, match, label, attempts = 60) {
    let current;
    for (let attempt = 0; attempt < attempts; attempt++) {
      current = await state(row);
      if (current && match(current)) return current;
      await delay(50);
    }
    assert.fail(`${host} ${dir} ${row} ${label}: ${JSON.stringify(current)}`);
  }
  const mouse = (type, x, y, extra = {}) => cdp.send('Input.dispatchMouseEvent', {type, x, y, ...extra});
  async function input(rect, action = 'click', deltaY) {
    assert.ok(rect?.width > 0 && rect.height > 0, `${host} missing ${action} target`);
    const x = rect.x + rect.width / 2;
    const y = rect.y + rect.height / 2;
    if (action !== 'press') await mouse('mouseMoved', x, y);
    if (action === 'click' || action === 'press') {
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

  async function verifyOpening(width) {
    const row = 'opening-position';
    const tab = (state, label) => state.tabs.find(part => normalize(part.label) === label);
    const selected = (state, label) => state.tabs.filter(part => active(part.selected)).length === 1
      && active(tab(state, label)?.selected);
    const atLastAnchor = state => {
      const last = state.items.find(item => item.id === 'open-3');
      return state.viewport.offset > 0 && last && last.y + last.height > state.viewport.y
        && last.y <= state.viewport.y + 130
        && last.y + last.height <= state.viewport.y + state.viewport.height + 2;
    };
    const opened = await until(row, s => selected(s, 'last-anchor') && atLastAnchor(s), 'opens at the final user turn');
    const visualOrder = [...opened.tabs].sort((a, b) => a.x - b.x);
    assert.deepEqual(names(visualOrder), dir === 'rtl' ? [...positionLabels].reverse() : positionLabels,
      `${host} ${dir} ${width}px tab order`);
    assert.ok(opened.tabs.every(t => t.width > 0 && t.x >= 0 && t.x + t.width <= width + 1),
      `${host} ${dir} ${width}px position tabs fit`);

    await input(tab(opened, 'start'));
    await until(row, s => selected(s, 'start') && s.viewport.offset < 2, 'pointer chooses the transcript start');
    await key(dir === 'rtl' ? 'ArrowLeft' : 'ArrowRight', dir === 'rtl' ? 37 : 39);
    await key('Enter', 13);
    const ended = await until(row, s => {
      const last = s.items.find(item => item.id === 'open-4');
      return selected(s, 'end') && s.viewport.offset > 20 && last
        && last.y + last.height <= s.viewport.y + s.viewport.height + 2;
    }, 'arrow and Enter choose the transcript end');
    await input(tab(ended, 'last-anchor'));
    await until(row, s => {
      const last = s.items.find(item => item.id === 'open-3');
      return selected(s, 'last-anchor') && last && Math.abs(last.y - s.viewport.y - 84) <= 2;
    }, 'places the final user turn 84px below the viewport start');
  }

  async function verifyHistory(width) {
    const row = 'load-history';
    const hasItem = (state, id) => state.items.find(part => part.id === id && part.width > 0 && part.height > 0);
    const itemIds = state => state.items.map(part => part.id).filter(id => historyIds.includes(id));
    const intersects = (item, viewport) => item.y < viewport.y + viewport.height
      && item.y + item.height > viewport.y;
    const isInitial = state => state.load?.label === 'Load History' && !state.load.disabled && state.reset?.disabled;
    const atLatest = s => {
      const last = hasItem(s, 'assistant-10');
      const ended = host === 'gpu' ? !active(s.end?.active) : s.viewport.offset >= s.viewport.maxOffset - 2;
      return ended && s.viewport.offset > 20 && last && intersects(last, s.viewport)
        && last.y + last.height <= s.viewport.y + s.viewport.height + 2;
    };
    const controls = await until(row, isInitial, 'enables load and disables reset');
    if (width === 320 && controls.viewport.offset < 2) await input(controls.viewport, 'wheel', controls.viewport.height * 8);
    const initial = await until(row, s => isInitial(s) && atLatest(s), 'shows the latest messages');
    assert.ok(!hasItem(initial, 'user-1'), `${host} earlier rows start hidden`);
    assert.ok(normalize(initial.text).includes('End of Conversation'), `${host} recent end has its marker`);
    if (host !== 'gpu') assert.deepEqual(itemIds(initial), historyIds.slice(-5), `${host} initial history slice`);
    await input(initial.reset);
    const afterDisabledReset = await state(row);
    assert.ok(isInitial(afterDisabledReset) && !hasItem(afterDisabledReset, 'user-1'),
      `${host} disabled reset leaves the recent slice unchanged`);
    if (host !== 'gpu') assert.deepEqual(itemIds(afterDisabledReset), itemIds(initial));

    await input(afterDisabledReset.viewport, 'wheel', -Math.min(160, afterDisabledReset.viewport.offset / 2));
    const reading = await until(row, s => s.viewport.offset > 2 && s.viewport.offset < afterDisabledReset.viewport.offset - 10,
      'moves away from the latest messages');
    const anchor = [...reading.items].sort((a, b) => a.y - b.y)
      .find(part => historyIds.includes(part.id) && intersects(part, reading.viewport));
    assert.ok(anchor, `${host} has an identifiable message at the current reading position`);
    if (host === 'dom') {
      assert.ok(await read(`(() => {
        const region = document.querySelector('[data-slot=message-scroller-notice][role=status]');
        return region && getComputedStyle(region).display !== 'none'
          && region.getAttribute('aria-live') === 'polite' && region.textContent === '';
      })()`), 'the empty live region is mounted before loading');
    }
    await input(reading.load);
    const loaded = await until(row, s => {
      const retained = hasItem(s, anchor.id);
      return s.load?.label === 'History Loaded' && s.load.disabled && s.reset?.disabled === false
        && s.viewport.offset > reading.viewport.offset + 20 && retained
        && Math.abs((retained.y - s.viewport.y) - (anchor.y - reading.viewport.y)) < 3;
    }, 'prepends history without moving the message being read');
    if (host !== 'gpu') assert.deepEqual(itemIds(loaded), historyIds, `${host} all history rows restored`);
    const announced = await until(row, s => ['History loaded', 'Scroll up to see earlier messages.']
      .every(text => normalize(s.announcement).includes(text)), 'announces that earlier messages are available');
    if (host === 'dom' && width === 320) {
      const area = await read(`(() => {
        const el = document.querySelector('[data-slot=message-scroller-notice]');
        const {x,y,width,height} = el.getBoundingClientRect();
        const text = el.firstElementChild.lastElementChild;
        const original = text.textContent;
        text.textContent = Array(12).fill(original).join(' ');
        const wrapped = el.getBoundingClientRect();
        text.textContent = original;
        const load = document.querySelector('[data-slot=message-scroller-load]');
        const hint = load.nextElementSibling;
        const copy = hint.textContent;
        const whitespace = hint.style.whiteSpace;
        hint.style.whiteSpace = 'pre';
        hint.textContent = Array(7).fill('More history').join(String.fromCharCode(10));
        const tall = el.getBoundingClientRect();
        const button = load.getBoundingClientRect();
        hint.style.whiteSpace = whitespace;
        hint.textContent = copy;
        return {x,y,width,height,wrapped:wrapped.toJSON(),tall:tall.toJSON(),button:button.toJSON()};
      })()`);
      assert.ok(area.tall.bottom < area.button.top && area.tall.top >= announced.viewport.y
        && area.tall.bottom < area.y + area.height - 60,
        'the notice tracks a seven-line footer without covering its button');
      assert.ok(area.wrapped.height >= 150 && area.wrapped.y >= announced.viewport.y
        && Math.abs(area.wrapped.bottom - area.y - area.height) < 1,
        'wrapped feedback stays inside the viewport above the scroll-to-end button');
      assert.ok(area.y >= announced.viewport.y && area.y + area.height <= announced.viewport.y + announced.viewport.height);
      await input(area,'wheel',-50);
      const above = await until(row, s => s.viewport.offset < announced.viewport.offset - 20 && s.announcement,
        'wheel passes through visible feedback to the transcript');
      await input(above.end);
      await until(row, s => atLatest(s) && s.announcement, 'scroll-to-end remains reachable during feedback');
    }
    const restored = width === 840
      ? await until(row, s => normalize(s.announcement) === '' && s.load?.disabled && s.reset?.disabled === false,
        'dismisses the history notice without further input', 120)
      : announced;
    await input(restored.load);
    const afterDisabledLoad = await state(row);
    assert.ok(afterDisabledLoad.load.disabled && afterDisabledLoad.load.label === 'History Loaded'
      && !afterDisabledLoad.reset.disabled && hasItem(afterDisabledLoad, anchor.id),
      `${host} disabled load leaves the restored history unchanged`);
    if (host !== 'gpu') assert.deepEqual(itemIds(afterDisabledLoad), itemIds(loaded));

    await input(loaded.viewport);
    await key('Home', 36);
    const earlier = await until(row, s => {
      const first = hasItem(s, 'user-1');
      return s.viewport.offset < 2 && first && intersects(first, s.viewport);
    }, 'keyboard can read the earliest loaded turn');
    await input(earlier.viewport, 'wheel', earlier.viewport.height * 8);
    const latest = await until(row, atLatest, 'returns to the latest messages before resetting');
    await input(latest.reset);
    const reset = await until(row, s => isInitial(s) && !hasItem(s, 'user-1') && s.viewport.offset < 2
      && hasItem(s, 'assistant-6'), 'resets the recent slice to its start');
    if (host !== 'gpu') {
      assert.deepEqual(itemIds(reset), historyIds.slice(-5), `${host} reset restores the exact recent slice`);
    }
  }

  assert.equal(await read('document.documentElement.dataset.component'), 'message-scroller');
  await size(840);
  // Keep the command menu outside the transform. The target row is
  // measured in visual coordinates while the native scrollTop is local.
  const scaled = host === 'dom' && dir === 'rtl';
  if (scaled) {
    await read(`Object.assign(document.querySelector('.sample-id-commands [data-slot=message-scroller-viewport]').style,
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
    await input(current.trigger, 'press');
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

  await verifyOpening(840);
  await verifyHistory(840);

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
  await verifyOpening(320);
  await verifyHistory(320);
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
