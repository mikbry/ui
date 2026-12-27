// Composed text, clusters and tool writes in the browser, with the browser's
// own composition and keys (DevTools `Input`): every case of the shared text
// input cases in the DOM and canvas panes, a combobox filtered while composing,
// and what the canvas says to assistive technology.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const PANES = { dom: { file: 'mikui.html', pkg: 'pkg' }, canvas: { file: 'webgpu.html', pkg: 'pkg-canvas' } };
const KEYS = { Backspace: 8, Delete: 46, ArrowLeft: 37, ArrowRight: 39 };
const PROXY = '[data-mikui-canvas-text-input]';
const cases = JSON.parse(readFileSync(new URL('../../crates/core/src/text_input_cases.json', import.meta.url), 'utf8'));

// The DOM pane keeps the browser's own editing, which differs here. The canvas
// has no such list: it deletes whole clusters.
const BLINK_MARK = 'Chrome deletes only the combining mark on Backspace, not the letter under it';
const DOM_DIFFERENCES = {
  'a combining mark deleted by one Backspace': { texts: ['ae'], reports: ['ae'], reason: BLINK_MARK },
  'a combining mark passed by the arrows': {
    texts: ['ae\u0301', 'ae\u0301', 'ae'], reports: ['ae'], reason: BLINK_MARK,
  },
};
for (const name of Object.keys(DOM_DIFFERENCES)) {
  assert.ok(cases.some(item => item.name === name), `no case named ${name}`);
}

const failures = [];
async function check(label, run) {
  try {
    await run();
  } catch (error) {
    failures.push(`${label}: ${error.message}`);
  }
}

/** Waits until `read` gives `expected`, then asserts it. */
async function settles(read, expected, message) {
  const deadline = Date.now() + 5000;
  let found = await read();
  while (!isDeepStrictEqual(found, expected) && Date.now() < deadline) {
    await delay(20);
    found = await read();
  }
  assert.deepEqual(found, expected, message);
}

function driver(cdp, pane) {
  const canvas = pane === 'canvas';
  const run = expression => evaluate(cdp, expression, { awaitPromise: true });
  const wasm = body => run(`import('./${PANES[pane].pkg}/shadcn_parity.js').then(m => { ${body} })`);
  const element = id => `document.getElementById(${JSON.stringify(id)})`;
  const editor = id => wasm(`
    const c = document.querySelector('canvas').getBoundingClientRect();
    const found = JSON.parse(m.debug_text_inputs()).find(e => e.id === ${JSON.stringify(id)});
    return found && {...found, x: c.x + found.x, y: c.y + found.y};`);
  const self = {
    /** The reports that each field must still have when the pane is done. */
    owed: new Map(),
    run,
    editor,
    rect: id => canvas ? editor(id) : run(`(({x, y, width, height}) => ({x, y, width, height}))(${element(id)}.getBoundingClientRect())`),
    text: async id => canvas ? (await editor(id)).text : run(`${element(id)}.value`),
    reports: async id => JSON.parse(await wasm('return m.debug_text_reports();'))
      .filter(([from]) => from === id).map(([, text]) => text),
    /** The element with DOM focus: its name, text and selection. */
    focused: () => run(`(el => ({
      name: el.id || el.getAttribute('aria-label'), value: el.value ?? null,
      start: el.selectionStart ?? null, end: el.selectionEnd ?? null,
    }))(document.activeElement)`),
    async press(x, y) {
      for (const type of ['mousePressed', 'mouseReleased']) {
        await cdp.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
      }
    },
    /** A press past the end of the text, which puts the caret there. */
    async enter(id) {
      const rect = await self.rect(id);
      await self.press(rect.x + rect.width - 4, rect.y + Math.min(rect.height / 2, 16));
    },
    async key(name, modifiers = 0) {
      for (const type of ['keyDown', 'keyUp']) {
        await cdp.send('Input.dispatchKeyEvent', { type, key: name, code: name, windowsVirtualKeyCode: KEYS[name], modifiers });
      }
    },
    compose: (text, caret = text.length) =>
      cdp.send('Input.imeSetComposition', { text, selectionStart: caret, selectionEnd: caret }),
    cancel: () => self.compose(''),
    commit: text => cdp.send('Input.insertText', { text }),
  };
  return self;
}

async function sharedCases(page, pane) {
  for (const [index, item] of cases.entries()) {
    const expected = pane === 'dom' ? { ...item, ...DOM_DIFFERENCES[item.name] } : item;
    for (const [field, id] of [['single-line', `case-${index}-line`], ['multi-line', `case-${index}-area`]]) {
      page.owed.set(id, expected.reports);
      let at = 'start';
      await check(`${pane} ${field} "${item.name}"`, async () => {
        try {
          await page.enter(id);
          const end = item.start.length;
          await settles(page.focused, { name: id, value: item.start, start: end, end }, 'focus, with the caret at the end');
          for (const [number, step] of item.steps.entries()) {
            at = `step ${number + 1} ${JSON.stringify(step)}`;
            if (step.compose !== undefined) {
              // The cases count UTF-8, DevTools UTF-16.
              await page.compose(step.compose, Buffer.from(step.compose).subarray(0, step.cursor).toString().length);
            } else if (step.commit !== undefined) {
              await page.commit(step.commit);
            } else if (step.cancel) {
              await page.cancel();
            } else {
              await page.key(step.key);
            }
            const text = expected.texts[number];
            await settles(() => page.text(id), text, 'the text of the field');
            if (pane === 'canvas') {
              // The browser fills the proxy while composing, so both are read.
              await settles(async () => (await page.focused()).value, text, 'the text of the proxy');
              await settles(async () => (await page.editor(id)).composing, step.compose !== undefined, 'composing');
            }
          }
          at = 'end';
          await settles(() => page.reports(id), expected.reports, 'the reports');
        } catch (error) {
          throw new Error(`${at}: ${error.message}`);
        }
      });
    }
  }
}

async function combobox(page, pane) {
  const canvas = pane === 'canvas';
  const state = () => page.run(`import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_comboboxes())[0])`);
  const rows = canvas
    ? async () => { const found = await state(); return found.open ? found.rows.map(row => row.title) : []; }
    : () => page.run(`[...document.querySelectorAll('[role=option]')].filter(el => el.getClientRects().length).map(el => el.textContent.trim())`);
  const value = async () => (await page.focused()).value;
  const all = ['日本語', '日本酒', '中文', 'Svelte'];
  const japanese = ['日本語', '日本酒'];
  let at = 'open';
  await check(`${pane} combobox`, async () => {
    try {
      const rect = canvas
        ? await page.run(`import('./pkg-canvas/shadcn_parity.js').then(m => {
            const c = document.querySelector('canvas').getBoundingClientRect();
            const b = JSON.parse(m.debug_comboboxes())[0].bounds;
            return {x: c.x + b.x, y: c.y + b.y, width: b.width, height: b.height};
          })`)
        : await page.run(`(({x, y, width, height}) => ({x, y, width, height}))(document.querySelector('input[role=combobox]').getBoundingClientRect())`);
      await page.press(rect.x + rect.width / 2, rect.y + rect.height / 2);
      await settles(rows, all, 'the open list');
      // The DOM pane filters by the composing text. The canvas filters once a
      // composition ends (it paints the composing text itself until then).
      const composing = (live, before) => canvas ? before : live;
      const steps = [
        ['compose に', () => page.compose('に'), 'に', composing([], all), ''],
        ['convert to 日本', () => page.compose('日本'), '日本', composing(japanese, all), ''],
        ['commit 日本', () => page.commit('日本'), '日本', japanese, '日本'],
        ['compose 語', () => page.compose('語'), '日本語', composing(['日本語'], japanese), '日本'],
        ['cancel', () => page.cancel(), '日本', japanese, '日本'],
        ['commit 語', () => page.commit('語'), '日本語', ['日本語'], '日本語'],
      ];
      for (const [name, act, text, list, query] of steps) {
        at = name;
        await act();
        await settles(value, text, 'the text of the editor');
        await settles(rows, list, 'the filtered list');
        if (canvas) await settles(async () => (await state()).query, query, 'the query');
      }
    } catch (error) {
      throw new Error(`${at}: ${error.message}`);
    }
  });
}

/** What the canvas pane says to a tool, and what it takes from one. */
async function accessibility(cdp, page) {
  const tree = async () => (await cdp.send('Accessibility.getFullAXTree')).nodes;
  const property = (node, name) => node.properties?.find(item => item.name === name)?.value.value;
  const textboxes = async () => (await tree()).filter(node => !node.ignored && node.role?.value === 'textbox');
  const proxy = id => `document.querySelector(${JSON.stringify(`${PROXY}[aria-label="${id}"]`)})`;
  /** A tool's write: the value, then a plain `input`. */
  const write = (id, text) => page.run(`(el => {
    el.value = ${JSON.stringify(text)};
    el.dispatchEvent(new InputEvent('input', {bubbles: true}));
  })(${proxy(id)})`);

  await check('canvas accessibility tree', async () => {
    const id = 'case-0-area';
    await page.enter(id);
    await settles(async () => (await page.focused()).name, id, 'focus');
    const found = await textboxes();
    const proxies = await page.run(`document.querySelectorAll(${JSON.stringify(PROXY)}).length`);
    assert.equal(found.length, proxies, 'one textbox for each proxy, and none for the canvas');
    const focused = found.filter(node => property(node, 'focused'));
    assert.equal(focused.length, 1, 'one focused textbox');
    assert.equal(focused[0].name.value, id, 'its name');
    assert.equal(focused[0].value?.value, '日本語', 'its value');
    // The tree of DevTools has no text selection: it is read on the element
    // that the focused node stands for.
    const { object } = await cdp.send('DOM.resolveNode', { backendNodeId: focused[0].backendDOMNodeId });
    const selection = async () => (await cdp.send('Runtime.callFunctionOn', {
      objectId: object.objectId, returnByValue: true,
      functionDeclaration: 'function () { return [this.selectionStart, this.selectionEnd]; }',
    })).result.value;
    await page.key('ArrowLeft');
    await settles(selection, [2, 2], 'the caret after an arrow');
    await page.key('ArrowLeft', 8);
    await settles(selection, [1, 2], 'the selection after Shift and an arrow');
  });

  await check('canvas caret while composing', async () => {
    const id = 'case-1-area';
    await page.enter(id);
    await settles(async () => (await page.focused()).name, id, 'focus');
    const field = await page.editor(id);
    const box = () => page.run(`(({x, y, width, height}) => ({x, y, width, height}))(document.activeElement.getBoundingClientRect())`);
    const at = async (text, caret) => {
      await page.compose(text, caret);
      await settles(async () => Math.round((await box()).width), 1, `the width while composing ${text}`);
      const found = await box();
      assert.ok(found.x > field.x && found.x < field.x + field.width && found.y >= field.y - 1
        && found.y + found.height <= field.y + field.height + 1, `inside the field: ${JSON.stringify([found, field])}`);
      return found.x;
    };
    const short = await at('ab');
    const long = await at('abcdefgh');
    assert.ok(long > short, `it follows the caret: ${short} then ${long}`);
    const back = await at('abcdefgh', 1);
    assert.ok(back < long, `it follows a caret moved back: ${long} then ${back}`);
    await page.cancel();
    await settles(async () => Math.round((await box()).width), Math.round(field.width), 'it covers the field again');
  });

  await check('canvas tool write', async () => {
    const id = 'case-2-line';
    page.owed.set(id, [...page.owed.get(id), 'written']);
    await write(id, 'written');
    await settles(() => page.text(id), 'written', 'the text of the field');
    await settles(() => page.reports(id), page.owed.get(id), 'one report');
    await page.enter(id);
    await settles(async () => (await textboxes()).find(node => node.name?.value === id)?.value?.value,
      'written', 'the value in the accessibility tree');
  });

  // The browser fires its own `selectionchange` later. The deletion shows what
  // the tree took, so the field is focused only after that.
  const select = async (id, from, to) => {
    await page.enter('password');
    await settles(async () => (await page.focused()).name, 'password', 'focus elsewhere');
    await page.run(`${proxy(id)}.setSelectionRange(${from}, ${to})`);
    await delay(200);
    assert.equal((await page.focused()).name, 'password', 'focus stays');
    await page.run(`${proxy(id)}.focus()`);
    await settles(async () => (await page.focused()).name, id, 'focus');
  };
  const removes = async (id, from, to, left) => {
    page.owed.set(id, [...(page.owed.get(id) ?? []), left]);
    await select(id, from, to);
    await page.key('Backspace');
    await settles(() => page.text(id), left, 'the text of the field');
    await settles(() => page.reports(id), page.owed.get(id), 'one report');
  };

  await check('canvas tool selection without focus', async () => {
    await write('case-3-line', 'hello');
    page.owed.set('case-3-line', [...page.owed.get('case-3-line'), 'hello']);
    await removes('case-3-line', 1, 3, 'hlo');
  });

  await check('canvas tool selection inside a character', async () => {
    const family = '\u{1f468}\u200d\u{1f469}\u200d\u{1f467}';
    await write('case-4-line', `a${family}b`);
    page.owed.set('case-4-line', [...page.owed.get('case-4-line'), `a${family}b`]);
    await removes('case-4-line', 0, 3, 'b');
  });

  await check('canvas tool selection over other line breaks', () =>
    // `c` and the break after it; the element counts that break once.
    removes('line-breaks', 3, 5, 'a\r\nbd'));

  await check('canvas tool write of the composing text', async () => {
    const id = 'case-2-line';
    await page.enter(id);
    await settles(async () => (await page.focused()).name, id, 'focus');
    const text = `${await page.text(id)}に`;
    await page.compose('に');
    await settles(async () => (await page.focused()).value, text, 'the text of the proxy');
    page.owed.set(id, [...page.owed.get(id), text]);
    await write(id, text);
    await page.cancel();
    await settles(() => page.text(id), text, 'the held text shows after a cancel');
    await settles(() => page.reports(id), page.owed.get(id), 'one report');
  });

  // A press moves focus away; a program leaves it on the field.
  const ends = {
    'a press': { ids: ['case-5-line', 'case-5-area'], async end() {
      // Not the password, where a second press would select a word.
      await page.enter('readonly');
      await settles(async () => (await page.focused()).name, 'readonly', 'focus elsewhere');
    } },
    'a program': { ids: ['case-6-line', 'case-6-area'], async end(id) {
      await page.run(`import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_confirm_composition('${id}'))`);
    } },
  };
  for (const [by, { ids, end }] of Object.entries(ends)) {
    await check(`canvas caret after ${by} ends a composition`, async () => {
      for (const id of ids) {
        await page.enter(id);
        await settles(async () => (await page.focused()).name, id, 'focus');
        const before = await page.text(id);
        const start = (await page.focused()).start;
        const text = `${before.slice(0, start)}abc${before.slice(start)}`;
        // As a browser that moves the caret when it ends a composition: this
        // listener runs after the app's own, and leaves the text as it is.
        await page.run(`(el => el.addEventListener('compositionend',
          () => el.setSelectionRange(el.value.length, el.value.length), {once: true}))(${proxy(id)})`);
        await page.compose('abc', 1);
        await settles(() => page.text(id), text, 'the composing text');
        page.owed.set(id, [...page.owed.get(id), text]);
        await end(id);
        await settles(async () => (await page.editor(id)).composing, false, 'the composition ends');
        // The browser's `selectionchange` comes late.
        await delay(200);
        const caret = start + 1;
        assert.deepEqual(await page.run(`(el => [el.selectionStart, el.selectionEnd])(${proxy(id)})`),
          [caret, caret], `the selection of ${id}`);
        assert.equal((await page.editor(id)).caret, Buffer.byteLength(before.slice(0, start)) + 1,
          `the caret of ${id}`);
      }
    });
  }

  await check('canvas password', async () => {
    await page.enter('password');
    await settles(async () => (await page.focused()).name, 'password', 'focus');
    page.owed.set('password', ['s3cret-Q7xZk9', 'w0rd-J4v']);
    await page.commit('Zk9');
    await settles(() => page.reports('password'), ['s3cret-Q7xZk9'], 'typed text is reported');
    await write('password', 'w0rd-J4v');
    await settles(() => page.reports('password'), ['s3cret-Q7xZk9', 'w0rd-J4v'], 'a written text is reported');
    const attributes = await page.run(`[...document.querySelectorAll('*')]
      .flatMap(el => [...el.attributes].map(a => a.value)).join('\\n')`);
    const spoken = JSON.stringify(await tree());
    for (const secret of ['s3cret', 'w0rd-J4v', 'Zk9']) {
      assert.ok(!attributes.includes(secret), 'a password is in an attribute');
      assert.ok(!spoken.includes(secret), 'a password is in the accessibility tree');
    }
  });

  for (const [id, state] of [['disabled', 'disabled'], ['readonly', 'readonly'], ['disabled-area', 'disabled'], ['readonly-area', 'readonly']]) {
    await check(`canvas ${id} refuses a tool`, async () => {
      const node = (await textboxes()).find(item => item.name?.value === id);
      assert.ok(node, 'it is a textbox');
      // Chrome says `disabled` or `readonly` only of what it is true for.
      assert.ok(property(node, state), `the tree says ${state}`);
      page.owed.set(id, []);
      await write(id, 'taken');
      await settles(() => page.run(`${proxy(id)}.value`), 'locked', 'the proxy is put back');
      assert.equal(await page.text(id), 'locked', 'the text of the field');
      assert.deepEqual(await page.reports(id), [], 'no report');
    });
  }
}

/** A tool's write on the DOM pane's own element, and what the tree then says. */
async function domWrite(cdp, page) {
  await check('dom tool write', async () => {
    const id = 'case-2-line';
    await page.enter(id);
    await settles(async () => (await page.focused()).name, id, 'focus');
    page.owed.set(id, [...page.owed.get(id), 'written']);
    await page.run(`(el => {
      el.value = 'written';
      el.dispatchEvent(new InputEvent('input', {bubbles: true}));
    })(document.getElementById('${id}'))`);
    await settles(() => page.reports(id), page.owed.get(id), 'one report');
    const nodes = (await cdp.send('Accessibility.getFullAXTree')).nodes;
    const spoken = nodes.find(node => node.role?.value === 'textbox' && node.name?.value === id);
    assert.equal(spoken?.value?.value, 'written', 'the value in the accessibility tree');
  });
}

async function verify(pane) {
  const url = `http://127.0.0.1:${port}/${PANES[pane].file}?component=text-input`;
  await withPage(url, async cdp => {
    // Tall enough that no field needs scrolling to.
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 1100, deviceScaleFactor: 1, mobile: false });
    const page = driver(cdp, pane);
    // The page is laid out anew for that size.
    await settles(() => page.run('innerHeight'), 1100, 'the viewport');
    await page.run('new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))');
    await sharedCases(page, pane);
    await combobox(page, pane);
    await (pane === 'canvas' ? accessibility : domWrite)(cdp, page);
    // A second or late report would have passed the waits above.
    for (const [id, reports] of page.owed) {
      await check(`${pane} ${id} at the end`, async () => assert.deepEqual(await page.reports(id), reports, 'the reports'));
    }
    console.log(`Ran the text input cases in the ${pane} pane`);
  });
}

try {
  await Promise.all(Object.keys(PANES).map(verify));
} finally {
  closeServer();
}
assert.equal(failures.length, 0, `${failures.length} failed\n${failures.join('\n')}`);
for (const [name, { reason }] of Object.entries(DOM_DIFFERENCES)) console.log(`DOM differs, "${name}": ${reason}`);
console.log(`Verified ${cases.length} text input cases, single-line and multi-line, in both panes`);
