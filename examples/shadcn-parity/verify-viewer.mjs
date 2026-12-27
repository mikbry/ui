// Exercise the built viewer in real Chrome using the existing fixture server.
// Set VIEWER_OUT to retain screenshots and per-component coverage.
import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { withPage, closeServer, evaluate, port } from './measure-input-text.mjs';

import { documented, pendingExamples } from './viewer.mjs';

const output = process.env.VIEWER_OUT;
const entries = JSON.parse(await readFile(new URL('./viewer-catalogue.json', import.meta.url)));
const sections = Object.fromEntries(await Promise.all(documented.map(async id =>
  [id, JSON.parse(await readFile(new URL(`./viewer-${id}-rows.json`, import.meta.url)))])));
const rows = sections.button;
const ids = entries.map(entry => entry.id);
const base = 'http://127.0.0.1:' + port;
const coverage = {};
const { pages } = JSON.parse(await readFile(new URL('./viewer-examples.json', import.meta.url)));

async function loaded(cdp, id) {
  let panes;
  for (let attempt = 0; attempt < 200; attempt++) {
    panes = await evaluate(cdp, `[...document.querySelectorAll('iframe')].map(frame => {
      const doc = frame.contentDocument;
      const root = doc?.documentElement;
      return [root?.dataset.component, root?.dataset.smoke, doc?.querySelector('#result')?.textContent?.slice(0,200)];
    })`);
    if (panes.length === 3 && panes.every(([key, status]) => key === id && status)) break;
    await delay(50);
  }
  assert.equal(panes.length, 3);
  for (const [key, status, message] of panes) {
    assert.equal(key, id, JSON.stringify(panes));
    assert.ok(['pass', 'gap', 'unsupported'].includes(status), id + ' ' + message);
  }
  assert.equal(await evaluate(cdp, 'document.querySelector("nav [aria-current]").dataset.component'), id);
  const statuses = panes.map(pane => pane[1]);
  assert.ok(!statuses.slice(0, 2).includes('unsupported'));
  return statuses;
}

async function snapshot(cdp, name) {
  if (!output) return;
  await delay(150);
  const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
  await writeFile(join(output, name + '.png'), Buffer.from(data, 'base64'));
}

async function key(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode });
  }
}

async function moveTo(cdp, pane, selector) {
  const point = await evaluate(cdp, `(() => {
    const frame = document.querySelectorAll('iframe')[${pane}];
    const rect = frame.getBoundingClientRect();
    const el = frame.contentDocument.querySelector(${JSON.stringify(selector)});
    if (!el) return;
    const box = el.getBoundingClientRect();
    return { x: rect.x + box.x + box.width / 2, y: rect.y + box.y + box.height / 2 };
  })()`);
  assert.ok(point, selector);
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
  return point;
}

async function click(cdp, pane, selector) {
  const point = await moveTo(cdp, pane, selector);
  // Both at once: a late release is a long press, which chooses in a list.
  await Promise.all(['mousePressed', 'mouseReleased'].map(type =>
    cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 })));
}

async function until(cdp, pane, condition) {
  for (let attempt = 0; attempt < 60; attempt++) {
    if (await evaluate(cdp, `(doc => !!doc?.documentElement && (${condition}))(document.querySelectorAll('iframe')[${pane}].contentDocument)`)) return;
    await delay(50);
  }
  assert.fail('Pane ' + pane + ' did not reach ' + condition);
}

async function verifySource(cdp, id, dom, reference) {
  const buttons = await evaluate(cdp, '[...document.querySelectorAll(".show-source")].map(b => b.dataset.source)');
  // The component's own button first, then one per row.
  const expected = sections[id] ? [id, ...sections[id].map(row => id + '/' + row.id)] : dom === 'pass' ? [id] : [];
  assert.deepEqual(buttons, expected);
  for (const sourceId of buttons) {
    const result = await evaluate(cdp, `(() => {
      const button = document.querySelector('[data-source="${sourceId}"]');
      button.focus({ preventScroll: true });
      button.click();
      const dialog = document.querySelector('#source-dialog[open]');
      const panels = [...dialog.querySelectorAll('section')];
      const first = panels[0].querySelector('code').textContent;
      return [first.length > 0, !!panels[1].querySelector('code'),
        dialog.querySelectorAll('pre button, pre svg, pre a').length];
    })()`);
    assert.deepEqual(result, [true, reference === 'pass', 0], sourceId);
    if (sourceId === 'button/outline') {
      await snapshot(cdp, 'button-source');
      await key(cdp, 'Escape', 27);
      assert.equal(await evaluate(cdp, 'document.activeElement.dataset.source'), sourceId);
    } else {
      await evaluate(cdp, "document.querySelector('#source-dialog button').click()");
    }
    assert.equal(await evaluate(cdp, '!!document.querySelector("dialog[open]")'), false);
  }
}

async function verifyNarrowSource(cdp) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 390, height: 844, deviceScaleFactor: 1, mobile: false,
  });
  const point = await evaluate(cdp, `(() => {
    const rect = document.querySelector('[data-source="button/demo"]').getBoundingClientRect();
    return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
  })()`);
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
  }
  assert.equal(await evaluate(cdp, `(() => {
    const dialog = document.querySelector('#source-dialog[open]');
    const columns = dialog?.querySelector('.source-columns');
    return !!columns && columns.scrollWidth <= columns.clientWidth &&
      columns.lastElementChild.offsetTop > columns.firstElementChild.offsetTop;
  })()`), true);
  await snapshot(cdp, 'button-source-mobile');
  await key(cdp, 'Escape', 27);
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 1440, height: 2048, deviceScaleFactor: 1, mobile: false,
  });
  await delay(200);
}

async function verifyProductionButtons(cdp) {
  const unchanged = await evaluate(cdp, `(() => {
    const doc = document.querySelector('#mikui-frame').contentDocument;
    const sheets = [...doc.styleSheets];
    if (sheets.some(s => s.href?.endsWith('/mikui.css'))) return false;
    const layout = sheets.find(s => s.href?.endsWith('/viewer-layout.css'));
    const controls = [...doc.querySelectorAll('.btn[data-size]')];
    const sample = () => controls.map(button => {
      const css = doc.defaultView.getComputedStyle(button);
      return [css.color, css.backgroundColor, css.border, css.borderRadius, css.font,
        css.paddingInlineStart, css.paddingInlineEnd, css.height, css.opacity, css.boxShadow].join('|');
    });
    const withLayout = sample();
    layout.disabled = true;
    try {
      return controls.length >= 29 && JSON.stringify(sample()) === JSON.stringify(withLayout);
    } finally { layout.disabled = false; }
  })()`);
  assert.equal(unchanged, true, 'Viewer layout CSS must not restyle production buttons');
}

async function verifyButtonStates(cdp) {
  assert.ok(await evaluate(cdp, "matchMedia('(hover: hover)').matches"), 'Button hover needs a mouse-capable browser');
  const selector = '[data-example=outline] button';
  for (const pane of [0, 1]) {
    const read = expression => evaluate(cdp, `(el => ${expression})(document.querySelectorAll('iframe')[${pane}].contentDocument.querySelector('${selector}'))`);
    const color = () => read('getComputedStyle(el).backgroundColor');
    const top = () => read('el.getBoundingClientRect().top');
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 });
    await read("el.scrollIntoView({block:'center', inline:'nearest', behavior:'instant'})");
    await delay(240);
    const idle = await color();
    const y = await top();
    const point = await moveTo(cdp, pane, selector);
    await until(cdp, pane, `doc.querySelector('${selector}').matches(':hover') &&
      doc.defaultView.getComputedStyle(doc.querySelector('${selector}')).backgroundColor !== ${JSON.stringify(idle)}`);
    assert.equal(await read('getComputedStyle(el).cursor'), 'default');
    await cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', ...point, button: 'left', clickCount: 1 });
    await until(cdp, pane, `doc.querySelector('${selector}').getBoundingClientRect().top === ${y + 1}`);
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...point, button: 'left', clickCount: 1 });
    await key(cdp, 'Tab', 9);
    await until(cdp, pane, "doc.activeElement.matches('[data-example=secondary] button:focus-visible')");
    await click(cdp, pane, '[data-example=spinner] button');
    await until(cdp, pane, "!doc.activeElement.matches('[data-example=spinner] button')");
  }
}

async function verifyMenus(cdp, record = true) {
  const trigger = 'button[aria-label="More Options"]';
  for (const pane of [0, 1]) {
    await click(cdp, pane, trigger);
    await until(cdp, pane, `doc.querySelector('${trigger}').getAttribute('aria-expanded') === 'true'`);
    await until(cdp, pane, `doc.body.innerText.includes('Mark as Read') && doc.body.innerText.includes('Trash')`);
    if (record && pane === 0) await snapshot(cdp, 'button-menu');
    await key(cdp, 'Escape', 27);
    await until(cdp, pane, `doc.activeElement.matches('${trigger}') && !doc.body.innerText.includes('Mark as Read')`);
  }
}

async function verifyCombobox(cdp) {
  const input = 'input[role=combobox]';
  for (const pane of [0, 1]) {
    await click(cdp, pane, input);
    await until(cdp, pane, `doc.querySelector('${input}').getAttribute('aria-expanded') === 'true'`);
    await evaluate(cdp, `document.querySelectorAll('iframe')[${pane}].contentDocument.querySelector('${input}').select()`);
    await cdp.send('Input.insertText', { text: 'Svel' });
    await until(cdp, pane, "doc.body.innerText.includes('SvelteKit') && !doc.querySelector('[role=listbox]').innerText.includes('Nuxt.js')");
    await key(cdp, 'ArrowDown', 40);
    await key(cdp, 'Enter', 13);
    await until(cdp, pane, `doc.querySelector('${input}').value === 'SvelteKit' && doc.querySelector('${input}').getAttribute('aria-expanded') === 'false'`);
    await delay(220);
    await key(cdp, 'ArrowDown', 40);
    await until(cdp, pane, `doc.querySelector('${input}').getAttribute('aria-expanded') === 'true'`);
    await key(cdp, 'Escape', 27);
    await until(cdp, pane, `doc.activeElement.matches('${input}') && doc.activeElement.getAttribute('aria-expanded') === 'false'`);
  }
}

// The native Select popup is OS-owned and cannot be driven via CDP
// on macOS. Commit the option through the same input/change listeners.
async function commitNativeOption(cdp, selector, index) {
  await evaluate(cdp, `(() => {
    const doc = document.querySelector('iframe').contentDocument;
    const select = doc.querySelector(${JSON.stringify(selector)});
    select.focus();
    select.selectedIndex = ${index};
    for (const type of ['input', 'change']) {
      select.dispatchEvent(new doc.defaultView.Event(type, { bubbles: true }));
    }
  })()`);
}

async function verifySelect(cdp) {
  const option = '[data-slot=select-content][data-open] [role=option]';
  for (const [pane, demo] of [[0, '.sample-id-demo'], [1, '[data-example=demo]']]) {
    const trigger = `${demo} [data-slot=select-trigger]`;
    await click(cdp, pane, trigger);
    await until(cdp, pane, `doc.querySelectorAll('${option}').length === 6`);
    await delay(200);
    await click(cdp, pane, `${option}:last-child`);
    await until(cdp, pane, `doc.querySelector('${trigger}').textContent.startsWith('Pineapple')`);
    await delay(220);
    await key(cdp, 'ArrowDown', 40);
    await until(cdp, pane, `doc.querySelector('${trigger}').getAttribute('aria-expanded') === 'true'`);
    await key(cdp, 'Escape', 27);
    await until(cdp, pane, `doc.activeElement.matches('${trigger}') && doc.activeElement.getAttribute('aria-expanded') === 'false'`);
  }
}

async function verifyLanguages(cdp) {
  const language = '[aria-label="Language"]';
  for (const pane of [0, 1]) {
    await until(cdp, pane, "doc.querySelector('[dir=rtl]')?.textContent.includes('إرسال')");
  }
  await commitNativeOption(cdp, language, 2);
  await until(cdp, 0, "doc.querySelector('[dir=rtl]')?.textContent.includes('כפתור')");
  await click(cdp, 1, language);
  await until(cdp, 1, "doc.querySelectorAll('[role=option]').length === 3");
  // The list is still being placed when its options appear.
  await delay(200);
  await click(cdp, 1, '[role=option]:last-child');
  await until(cdp, 1, "doc.querySelector('[dir=rtl]')?.textContent.includes('כפתור')");
}

async function verify(cdp) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 1440, height: 2048, deviceScaleFactor: 1, mobile: false,
  });
  assert.deepEqual(await evaluate(cdp, '[...document.querySelectorAll("nav a")].map(a=>a.dataset.component)'), ids);
  await loaded(cdp, 'button');
  await evaluate(cdp, 'document.querySelector("nav a[aria-current]").focus()');
  await key(cdp, 'ArrowDown', 40);
  await key(cdp, 'Enter', 13);
  await loaded(cdp, 'calendar');
  for (const id of ids) {
    await evaluate(cdp, `document.querySelector('nav [data-component="${id}"]').click()`);
    const status = await loaded(cdp, id);
    assert.equal(await evaluate(cdp,
      "document.activeElement.matches('iframe[src*=\"shadcn.html\"]')"), false,
      id + ' reference must not steal focus while mounting');
    const [dom, reference, webgpu] = status;
    const pending = pendingExamples[id] ?? [];
    coverage[id] = { dom, reference, webgpu, documentedExamples: pages[id].length,
      missingExamples: sections[id] ? pending.map(row => id + '-' + row.id) : pages[id] };
    const notices = await evaluate(cdp, '[...document.querySelectorAll("[data-pending-examples]")].map(el => [el.dataset.pendingExamples, el.textContent])');
    if (pending.length) {
      assert.equal(notices.length, 1);
      assert.equal(notices[0][0], id);
      assert.ok(notices[0][1].includes(`${pending.length} pinned examples are pending`));
      for (const row of pending) assert.ok(notices[0][1].includes(row.label));
    } else {
      assert.deepEqual(notices, []);
    }
    await verifySource(cdp, id, dom, reference);
    if (sections[id]) {
      const keys = sections[id].map(row => row.id);
      coverage[id].examples = keys;
      assert.deepEqual(await evaluate(cdp, '[...document.querySelectorAll(".row-headings h4")].map(el => el.dataset.example)'), keys);
      const samples = await evaluate(cdp, `[...document.querySelectorAll('iframe')].slice(0,2).map(f =>
        [...f.contentDocument.querySelectorAll('[data-example]')].map(e => [e.dataset.example, e.offsetHeight]))`);
      for (const list of samples) assert.deepEqual(list, sections[id].map(row => [row.id, row.height]));
      if (id !== 'button') await snapshot(cdp, id);
    }
    console.log(id, ...status);
    if (id === 'button') {
      await verifyProductionButtons(cdp);
      await verifyButtonStates(cdp);
      await verifyMenus(cdp);
    }
    if (id === 'alert' || id === 'badge') {
      const selector = id === 'alert' ? '[role=alert]' : '[data-slot=badge]';
      const [actual, expected] = await evaluate(cdp, `[...document.querySelectorAll('iframe')].slice(0, 2).map(f =>
        [...f.contentDocument.querySelectorAll('${selector}')].map(el => [el.textContent.trim(), el.getAttribute('href')]))`);
      assert.equal(actual.length, id === 'alert' ? 8 : 25);
      assert.deepEqual(actual, expected);
    }
    if (id === 'aspect-ratio') {
      const images = await evaluate(cdp, `[...document.querySelectorAll('iframe')].slice(0, 2).map(f =>
        [...f.contentDocument.querySelectorAll('[data-example] img')].map(img => {
          const {width, height} = img.getBoundingClientRect();
          return [img.alt, img.naturalWidth > 0, Math.round(width / height * 100)];
        }))`);
      assert.equal(images[0].length, 4);
      assert.deepEqual(images[0], images[1]);
    }
    if (id === 'combobox') await verifyCombobox(cdp);
    if (id === 'select') await verifySelect(cdp);
    if (id === 'table') {
      const tables = await evaluate(cdp, `[...document.querySelectorAll('iframe')].slice(0, 2).map(f =>
        [...f.contentDocument.querySelectorAll('tr')].map(tr => [...tr.cells].map(cell => cell.textContent)))`);
      assert.equal(tables[0].length, 5);
      assert.deepEqual(tables[0], tables[1]);
      await snapshot(cdp, 'table');
    }
    if (!sections[id]) {
      assert.equal(await evaluate(cdp, 'document.querySelectorAll(".row-headings h4").length'), 0);
    }
  }
  // Return to the top of the alphabetical list for the comparison captures.
  await evaluate(cdp, 'document.querySelector("nav").scrollTop = 0');
  await evaluate(cdp, 'document.querySelector("nav a[data-component=button]").click()');
  for (const theme of ['light', 'dark']) {
    await evaluate(cdp, `document.querySelector('[data-theme="${theme}"]').click()`);
    const status = await loaded(cdp, 'button');
    assert.deepEqual(status.slice(0, 2), ['pass', 'pass']);
    for (const viewport of ['desktop', 'narrow']) {
      await evaluate(cdp, `document.querySelector('button[data-viewport="${viewport}"]').click()`);
      await delay(200);
      const measured = await evaluate(cdp, `(() => {
        const [dom, ref, gpu] = [...document.querySelectorAll('iframe')].map(f => f.contentDocument);
        return {
          headings: [...document.querySelectorAll('.row-headings h4')].map(h => h.dataset.example),
          sections: [dom, ref].map(doc => [...doc.querySelectorAll('[data-example]')].map(s => [s.dataset.example, s.getBoundingClientRect().top, s.offsetHeight])),
          sizes: [dom, ref].map(doc => [...doc.querySelectorAll('[data-example=size] button')].map(b => b.offsetHeight)),
          loading: [dom, ref].map(doc => doc.querySelectorAll('[data-example=spinner] button:disabled').length),
          unnamed: [dom, ref].map(doc => [...doc.querySelectorAll('button')].filter(b => !b.textContent.trim() && !b.getAttribute('aria-label')).length),
          buttons: [dom, ref].map(doc => doc.querySelectorAll('button').length),
          links: [dom, ref].map(doc => doc.querySelector('a[href]')?.textContent),
          canvas: Number(gpu.querySelector('canvas')?.dataset.contentHeight),
          widths: [...document.querySelectorAll('iframe')].map(frame => frame.clientWidth),
          dark: [dom, ref, gpu].map(doc => !!doc.querySelector('.dark')),
        };
      })()`);
      await snapshot(cdp, 'button-' + theme + '-' + viewport);
      assert.deepEqual(measured.headings, rows.map(row => row.id));
      let y = 0;
      const expected = rows.map(row => {
        const top = y;
        y += row.height;
        return [row.id, top, row.height];
      });
      for (const sections of measured.sections) assert.deepEqual(sections, expected);
      for (const sizes of measured.sizes) assert.deepEqual(sizes, [24, 24, 28, 28, 32, 32, 36, 36]);
      assert.deepEqual(measured.loading, [2, 2]);
      assert.deepEqual(measured.unnamed, [0, 0]);
      assert.deepEqual(measured.dark, Array(3).fill(theme === 'dark'));
      assert.ok(Math.max(...measured.widths) - Math.min(...measured.widths) <= 1);
      if (viewport === 'narrow') assert.deepEqual(measured.widths, [320, 320, 320]);
      assert.ok(measured.buttons.every(count => count >= 29), JSON.stringify(measured));
      assert.deepEqual(measured.links, ['Login', 'Login']);
      if (status[2] === 'pass') assert.equal(measured.canvas, rows.reduce((n, r) => n + r.height, 0));
    }
  }
  await verifyNarrowSource(cdp);
  await verifyLanguages(cdp);
  await evaluate(cdp, `(() => {
    const frame = document.querySelector('#webgpu-frame');
    frame.src += '&simulateUnsupportedWebgpu=1';
  })()`);
  await until(cdp, 2, "doc.URL.includes('simulateUnsupportedWebgpu=1') && doc.documentElement.dataset.smoke === 'unsupported'");
  assert.deepEqual(await loaded(cdp, 'button'), ['pass', 'pass', 'unsupported']);
  await verifyMenus(cdp, false);
}

try {
  if (output) await mkdir(output, { recursive: true });
  await withPage(base + '/index.html', verify);
  if (output) await writeFile(join(output, 'coverage.json'), JSON.stringify(coverage, null, 2) + '\n');
} finally {
  closeServer();
}
