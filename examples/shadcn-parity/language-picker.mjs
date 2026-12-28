// The language picker of the RTL examples, the Select of the reference in all
// three panes. A language is changed with real input on it.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_API} from './canvas-paint.mjs';
import {evaluate, waitForPaneReload} from './measure-input-text.mjs';

export const LANGUAGE_NAMES = {en: 'English', ar: 'Arabic (العربية)', he: 'Hebrew (עברית)'};

// Runs in the page: the trigger, and the open list with its items.
async function state(api) {
  const box = element => element.getBoundingClientRect().toJSON();
  if (!location.pathname.endsWith('webgpu.html')) {
    const trigger = document.querySelector('[data-name=language-selector], [id$=language-selector]');
    if (!trigger) return null;
    const open = trigger.getAttribute('aria-expanded') === 'true';
    const panel = open && document.querySelector('[data-slot=select-content][data-open]');
    return {...box(trigger), scroll: scrollY, open, direction: getComputedStyle(trigger).direction,
      focused: trigger === document.activeElement,
      shown: trigger.querySelector('[data-slot=select-value]')?.textContent.trim(),
      panel: panel ? box(panel) : null,
      items: panel ? [...panel.querySelectorAll('[role=option]')]
        .map(item => ({label: item.textContent.trim(), ...box(item)})) : []};
  }
  const m = await import(api);
  const part = JSON.parse(m.debug_example_controls())
    .find(part => part.kind === 'select' && part.id?.endsWith('language-selector'));
  if (!part) return null;
  const list = JSON.parse(m.debug_select_lists())
    .find(list => Math.abs(list.trigger[0] - part.x) < 1 && Math.abs(list.trigger[1] - part.y) < 1);
  if (!list) return null;
  const frame = document.querySelector('canvas').getBoundingClientRect();
  const rect = ([x, y, width, height]) => ({x: x + frame.x, y: y + frame.y, width, height});
  const centre = m.debug_focused_control_center();
  return {...rect(list.trigger), scroll: scrollY, open: list.open, direction: part.direction,
    focused: document.activeElement?.tagName === 'CANVAS' &&
      Math.abs(centre[0] - part.x - part.width / 2) <= 1 && Math.abs(centre[1] - part.y - part.height / 2) <= 1,
    shown: list.shown,
    panel: list.open ? rect(list.panel) : null,
    items: list.open ? list.items.map(item => ({label: item.label, ...rect(item.rect)})) : []};
}

const CANVAS_MODULE = CANVAS_API.match(/'(.*)'/)[1];
export const languagePicker = cdp =>
  evaluate(cdp, `(${state})(${JSON.stringify(CANVAS_MODULE)})`, {awaitPromise: true});

// Both are sent at once: a busy page would make a long press of it.
async function press(cdp, {x, y, width, height}) {
  const at = {x: x + width / 2, y: y + height / 2};
  const mouse = (type, buttons) => cdp.send('Input.dispatchMouseEvent',
    {type, ...at, buttons, ...(type !== 'mouseMoved' && {button: 'left', clickCount: 1})});
  await mouse('mouseMoved', 0);
  await Promise.all([mouse('mousePressed', 1), mouse('mouseReleased', 0)]);
}

async function until(cdp, matches, message) {
  let last;
  for (let attempt = 0; attempt < 150; attempt++) {
    const found = await languagePicker(cdp);
    // Twice the same: a list that is still being placed is not pressed.
    if (found && matches(found) && JSON.stringify(found) === JSON.stringify(last)) return found;
    last = found;
    await delay(70);
  }
  assert.fail(`language picker, ${message}: ${JSON.stringify(last)}`);
}

/**
 * Picks `language` and waits until the pane shows it. `opened` is given the
 * open list before its item is pressed.
 */
export async function changeLanguage(cdp, language, opened) {
  const name = LANGUAGE_NAMES[language];
  let closed = await until(cdp, found => found.width > 0 && !found.open, 'is not there');
  const inView = await evaluate(cdp, `${closed.y} >= 0 && ${closed.y + closed.height} <= innerHeight`);
  if (!inView) {
    await evaluate(cdp, `scrollBy(0, ${closed.y} - innerHeight / 2)`);
    closed = await until(cdp, found => !found.open, 'does not come into view');
  }
  const reference = await evaluate(cdp, "location.pathname.includes('viewer-reference')");
  const origin = await evaluate(cdp, 'performance.timeOrigin');
  await press(cdp, closed);
  const open = await until(cdp, found => found.items.some(item => item.label === name), `does not offer ${name}`);
  await opened?.(open);
  await press(cdp, open.items.find(item => item.label === name));
  // Away from the examples, so that nothing is left hovered.
  await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: 0, y: 0});
  if (!reference) await waitForPaneReload(cdp, origin, language);
  const after = await until(cdp, found => !found.open && found.shown === name, `does not show ${name}`);
  assert.equal(after.direction, 'ltr', 'the picker stays left to right');
  for (const [at, was, now] of [['left', closed.x, after.x], ['top', closed.y + closed.scroll, after.y + after.scroll],
    ['width', closed.width, after.width], ['height', closed.height, after.height]]) {
    assert.ok(Math.abs(was - now) <= 0.5, `the picker keeps its ${at}: ${was}, then ${now}`);
  }
}
