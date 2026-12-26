// Toggle every Switch with real pointer and keyboard input in all three panes.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {availableParallelism} from 'node:os';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';
import {PANES, compare, presses, snapshot} from './switch-page.mjs';

const origin = 'http://127.0.0.1:' + port;
const rows = JSON.parse(readFileSync(new URL('./viewer-switch-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 32;
const initial = {demo: [false], description: [false], 'choice-card': [false, true], disabled: [false],
  invalid: [false], sizes: [false, false], rtl: [false]};
// The reference's snapshot of each example, by width and theme.
const expected = new Map();

async function verify(cdp, pane, width, theme) {
  const context = `${pane} ${width}px ${theme}`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  async function key(name) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {type, key: name, code: 'Space', windowsVirtualKeyCode: 32,
        ...(type === 'keyDown' ? {text: ' '} : {})});
    }
    await delay(120);
  }
  async function click(point) {
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
    }
    await delay(150);
  }
  const state = id => snapshot(cdp, pane, id, pane === 'reference' ? undefined : expected.get(`${width} ${theme} ${id}`));
  const checked = async id => (await state(id)).switches.map(s => s.checked);
  const centre = r => ({x: r.x + r.width / 2, y: r.y + r.height / 2});

  // The viewport holds every row, so that page and window coordinates agree.
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  await delay(500);
  if (pane !== 'gpu') {
    assert.equal(await read("!!document.querySelector('html.dark, body.dark')"), theme === 'dark', context);
  }
  assert.equal(await read('document.documentElement.scrollWidth <= document.documentElement.clientWidth'), true, context);
  for (const [id, states] of Object.entries(initial)) {
    const found = await state(id);
    assert.deepEqual(found.switches.map(s => s.checked), states, `${context} ${id}`);
    for (const s of found.switches) {
      assert.equal(s.disabled, id === 'disabled', `${context} ${id} disabled`);
      assert.equal(s.invalid, id === 'invalid', `${context} ${id} invalid`);
      assert.ok(s.x >= 0 && s.x + s.width <= width + 1, `${context} ${id} fits`);
    }
    if (pane === 'reference') expected.set(`${width} ${theme} ${id}`, found);
    else compare(found, expected.get(`${width} ${theme} ${id}`), `${context} ${id}`, {rtl: id === 'rtl'});
  }
  for (const id of Object.keys(initial)) {
    await presses(() => state(id), click, expected.get(`${width} ${theme} ${id}`), `${context} ${id}`);
  }
  // The reference thumb stays inside its track and travels to the other edge,
  // rightwards in left-to-right rows and leftwards in right-to-left rows.
  if (pane === 'reference') {
    for (const [id, direction] of [['demo', 1], ['rtl', -1]]) {
      const thumb = () => read(`(() => {const t = document.querySelector('[data-example=${id}] [data-slot=switch]');
        t.scrollIntoView({block: 'center'});
        const a = t.getBoundingClientRect(), b = t.querySelector('[data-slot=switch-thumb]').getBoundingClientRect();
        return {checked: t.getAttribute('aria-checked') === 'true', left: b.left - a.left, right: a.right - b.right,
          x: b.x - a.x, direction: getComputedStyle(t).direction}})()`);
      const seen = {};
      for (let step = 0; step < 2; step++) {
        const now = await thumb();
        assert.equal(now.direction, direction > 0 ? 'ltr' : 'rtl', `${context} ${id} direction`);
        assert.ok(now.left >= 0 && now.right >= 0, `${context} ${id} thumb inside ${JSON.stringify(now)}`);
        seen[now.checked] = now.x;
        await click(centre((await state(id)).switches[0]));
        await delay(300);
      }
      assert.ok((seen.true - seen.false) * direction > 10, `${context} ${id} travel ${JSON.stringify(seen)}`);
    }
  }
  // Space toggles the focused switch back.
  await click(centre((await state('demo')).switches[0]));
  const focused = await checked('demo');
  await key(' ');
  assert.deepEqual(await checked('demo'), [!focused[0]], `${context} Space`);
}

try {
  // The reference first: the other two panes are compared with it. The four
  // pairs of width and theme share nothing: side by side where the machine
  // has two processors for each.
  const pairs = [320, 840].flatMap(width => ['light', 'dark'].map(theme => [width, theme]));
  const lanes = Math.max(1, Math.min(pairs.length, Math.floor(availableParallelism() / 2)));
  const results = await Promise.allSettled(Array.from({length: lanes}, async () => {
    for (let pair; (pair = pairs.shift());) {
      const [width, theme] = pair;
      for (const [pane, path] of Object.entries(PANES)) {
        await withPage(`${origin}/${path}?component=switch&theme=${theme}`, cdp => verify(cdp, pane, width, theme));
      }
    }
  }));
  for (const {reason} of results) if (reason) throw reason;
  // The Switch of the Select page. The Select below it has a height of its
  // own, which moves the centred example: only places within it are compared.
  for (const width of [320, 840]) {
    let theirs;
    for (const [pane, path] of Object.entries(PANES)) {
      await withPage(`${origin}/${path}?component=select`, async cdp => {
        await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 2000, deviceScaleFactor: 1, mobile: false});
        await delay(500);
        const read = () => snapshot(cdp, pane, 'align-item', theirs);
        const found = await read();
        const context = `${pane} ${width}px select align-item`;
        if (pane === 'reference') theirs = found;
        const dy = theirs.switches[0].y - found.switches[0].y;
        const moved = list => list.map(item => ({...item, y: item.y + dy}));
        compare({...found, switches: moved(found.switches), texts: moved(found.texts)}, theirs, context);
        const here = {switches: theirs.switches.map(s => ({...s, y: s.y - dy})),
          texts: theirs.texts.map(t => ({...t, y: t.y - dy})), cards: []};
        await presses(read, async point => {
          for (const type of ['mousePressed', 'mouseReleased']) {
            await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
          }
          await delay(150);
        }, here, context);
      });
    }
  }
  // A label press toggles, and a language change keeps the RTL state.
  await withPage(`${origin}/mikui.html?component=switch`, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    const input = id => `document.querySelector('.sample-id-${id} input[role=switch]')`;
    await read(`${input('demo')}.labels[0].click()`);
    assert.equal(await read(`${input('demo')}.checked`), true);
    await read(`${input('rtl')}.click()`);
    const previous = await read('performance.timeOrigin');
    await read(`(() => {const s = document.querySelector('#language-selector select');
      s.value = 'he'; s.dispatchEvent(new Event('change', {bubbles: true}));})()`);
    await waitForPaneReload(cdp, previous, 'he');
    assert.equal(await read(`${input('rtl')}.checked`), true);
  });
  console.log('Verified Switch');
} finally {
  closeServer();
}
