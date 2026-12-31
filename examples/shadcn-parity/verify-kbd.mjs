import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', gpu: 'webgpu.html', reference: 'viewer-reference/index.html'};
const rows = JSON.parse(readFileSync(new URL('./viewer-kbd-rows.json', import.meta.url)));
let height = 0;
const bounds = rows.map(({id, height: size}) => {
  const top = height;
  height += size;
  return {id, top, bottom: height};
});
const normalize = text => (text ?? '').replace(/\s+/g, ' ').trim();
const center = rect => ({x: rect.x + rect.width / 2, y: rect.y + rect.height / 2});
const covers = (outer, inner) => {
  const {x, y} = center(inner);
  return x >= outer.x && x <= outer.x + outer.width && y >= outer.y && y <= outer.y + outer.height;
};
const scope = id => `:is(.sample-id-${id},[data-example="${id}"])`;

async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const state = gpu ? () => read(`import('./pkg-canvas/shadcn_parity.js').then(m => {
    const origin = document.querySelector('canvas').getBoundingClientRect();
    const convert = r => ({...r, x: r.x + origin.x, y: r.y + origin.y});
    const scene = name => JSON.parse(m[name]());
    const text = scene('debug_example_elements');
    const controls = scene('debug_example_controls');
    const inRow = (r, row) => r.y + r.height / 2 >= row.top && r.y + r.height / 2 < row.bottom;
    const rows = Object.fromEntries(${JSON.stringify(bounds)}.map(row => [row.id, {
      controls: controls.filter(r => inRow(r, row)).map(convert),
      text: text.filter(r => inRow(r, row)).map(convert),
      value: text.find(r => r.kind === 'input' && inRow(r, row))?.text,
    }]));
    const {layers, openLayers} = scene('debug_anchored_overlays');
    const contains = (outer, inner) => {
      const x = inner.x + inner.width / 2;
      const y = inner.y + inner.height / 2;
      return x >= outer.x && x <= outer.x + outer.width && y >= outer.y && y <= outer.y + outer.height;
    };
    const panels = layers.map(layer => {
      const content = text.filter(r => r.kind === 'text' && contains(layer, r));
      const caps = controls.filter(r => r.kind === 'kbd' && contains(layer, r));
      return {...convert(layer), text: content.map(r => r.text).join(' '),
        caps: caps.map(rect => content.find(r => contains(rect, r))?.text)};
    });
    return {rows, panels, openLayers, focus: m.debug_focused_control()};
  })`) : () => read(`(() => {
    const visible = el => {
      const {width, height} = el.getBoundingClientRect();
      return width > 0 && height > 0 && !el.closest('[hidden],[data-ending-style],[data-closed]')
        && getComputedStyle(el).visibility !== 'hidden';
    };
    const describe = (el, kind) => ({...el.getBoundingClientRect().toJSON(), kind,
      label: el.getAttribute('aria-label') || el.textContent.trim(), placeholder: el.placeholder});
    const rows = Object.fromEntries(${JSON.stringify(rows.map(({id}) => [id, scope(id)]))}.map(([id, selector]) => {
      const root = document.querySelector(selector);
      if (!root) return [id, {controls: [], text: []}];
      const controls = [...root.querySelectorAll('button,input,[data-slot=kbd],svg')].filter(visible)
        .map(el => describe(el, el.dataset.slot === 'kbd' ? 'kbd' : el.localName === 'svg' ? 'icon' : el.localName));
      const text = [];
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        if (!node.textContent.trim() || !visible(node.parentElement)) continue;
        const range = document.createRange();
        range.selectNodeContents(node);
        text.push({...range.getBoundingClientRect().toJSON(), kind: 'text', text: node.textContent});
      }
      return [id, {controls, text, value: root.querySelector('input')?.value}];
    }));
    const panels = [...document.querySelectorAll('[data-slot=tooltip-content]')].filter(visible)
      .map(el => ({...el.getBoundingClientRect().toJSON(), text: el.textContent,
        caps: [...el.querySelectorAll('[data-slot=kbd]')].map(cap => cap.textContent)}));
    const active = document.activeElement;
    const focus = active?.localName === 'button' ? 'Button: ' + active.textContent.trim()
      : active?.localName === 'input' ? 'TextField: ' + active.placeholder : '';
    return {rows, panels, openLayers: panels.length, focus};
  })()`);

  async function until(matches, message) {
    let latest;
    for (let attempt = 0; attempt < 48; attempt++) {
      latest = await state();
      if (matches(latest)) return latest;
      await delay(50);
    }
    assert.fail(`${host} ${message}: ${JSON.stringify(latest)}`);
  }

  const button = (sample, label) => sample.controls.find(r => r.kind === 'button' && normalize(r.label).split(' ')[0] === label);
  const cap = sample => sample.controls.filter(r => r.kind === 'kbd' || r.slot === 'kbd');
  const text = (sample, label) => sample.text.find(r => r.kind === 'text' && normalize(r.text) === label);
  const editor = sample => sample.controls.find(r => r.kind === 'input' && r.placeholder === 'Search...');
  const move = point => cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
  async function click(rect, expectButton = false) {
    assert.ok(rect, `${host} has a click target`);
    await move(center(rect));
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, ...center(rect), button: 'left', clickCount: 1});
      if (gpu && expectButton) {
        const armed = await read("import('./pkg-canvas/shadcn_parity.js').then(m=>m.debug_is_armed())");
        assert.equal(armed, type === 'mousePressed', 'the keycap shares its button press and release');
      }
    }
  }
  async function key(key, windowsVirtualKeyCode) {
    const printable = key.length === 1;
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, windowsVirtualKeyCode, code: printable ? 'Key' + key.toUpperCase() : key,
        text: type === 'keyDown' && printable ? key : undefined,
      });
    }
  }

  for (const width of [840, 320]) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: height + 24, deviceScaleFactor: 1, mobile: false});
    await read('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))');
    const {rows: page} = await until(s => {
      const accept = button(s.rows.button, 'Accept');
      return accept && Math.abs(center(accept).x - width / 2) < 6;
    }, `centers Accept at ${width}px`);

    for (const [id, count] of [['demo', 6], ['group', 2], ['button', 1], ['input-group', 2], ['rtl', 6]]) {
      const caps = cap(page[id]);
      assert.equal(caps.length, count, `${host} ${id} shows ${count} keycaps`);
      for (const rect of caps) {
        assert.ok(rect.x >= -1 && rect.x + rect.width <= width + 1 && rect.height > 0,
          `${host} ${id} keycap fits ${width}px: ${JSON.stringify(rect)}`);
      }
    }
    for (const [id, rtl] of [['demo', false], ['rtl', true]]) {
      const symbols = ['⌘', '⇧', '⌥', '⌃'].map(label => text(page[id], label));
      assert.ok(symbols.every(Boolean), `${host} ${id} paints the keyboard glyphs`);
      assert.ok(symbols.slice(1).every((symbol, i) => rtl ? symbol.x < symbols[i].x : symbol.x > symbols[i].x),
        `${host} ${id} follows the writing direction`);
    }
    const sentence = ['Use', 'Ctrl + B', 'Ctrl + K', 'to open the command palette'].map(label => text(page.group, label));
    assert.ok(sentence.every(Boolean), `${host} shows the complete keyboard sentence`);
    assert.ok(sentence.every(rect => rect.x >= -1 && rect.x + rect.width <= width + 1), `${host} sentence fits ${width}px`);
    if (width === 840) {
      assert.ok(sentence.slice(1).every((part, i) => part.x >= sentence[i].x + sentence[i].width - 1
        && Math.abs(center(part).y - center(sentence[0]).y) < 8), `${host} sentence and keycaps share one line`);
    }

    assert.ok(text(page.button, '⏎'), `${host} paints the return key in Accept`);
    assert.ok(covers(button(page.button, 'Accept'), cap(page.button)[0]), `${host} Accept contains its keycap`);
    const search = editor(page['input-group']);
    assert.ok(search && search.x >= -1 && search.x + search.width <= width + 1,
      `${host} search editor fits at ${width}px`);
    assert.ok(cap(page['input-group']).every(rect => rect.x >= search.x + search.width - 1),
      `${host} search keycaps stay at the inline end`);
  }

  const noTooltip = () => until(s => s.openLayers === 0 && s.panels.length === 0, 'closes the tooltip');
  const tooltip = async (label, chord, anchor) => (await until(
    // Base UI mounts the portal before its positioner and enter animation settle.
    s => s.panels.length === 1 && normalize(s.panels[0].text).includes(label)
      && (!anchor || (s.panels[0].y + s.panels[0].height <= anchor.y + 2
        && s.panels[0].x <= center(anchor).x && s.panels[0].x + s.panels[0].width >= center(anchor).x))
      && s.panels[0].caps.map(normalize).join(' ') === chord.join(' '),
    `shows ${label} and ${chord.join(' ')}`,
  )).panels[0];
  const focus = (label, kind = 'Button') => until(s => s.focus.startsWith(`${kind}: ${label}`), `focuses ${label}`);
  const page = (await state()).rows;
  const save = button(page.tooltip, 'Save');
  const print = button(page.tooltip, 'Print');
  assert.ok(save && print && save.x < print.x, `${host} shows joined Save and Print triggers`);

  for (const [anchor, label, chord] of [[save, 'Save Changes', ['S']], [print, 'Print Document', ['Ctrl', 'P']]]) {
    await move(center(anchor));
    const panel = await tooltip(label, chord, anchor);
    assert.ok(panel.y + panel.height <= anchor.y + 2, `${host} ${label} tooltip opens above its trigger`);
    assert.ok(panel.x >= -1 && panel.x + panel.width <= 321, `${host} tooltip fits the narrow pane`);
    assert.equal((await state()).focus, '', `${host} hover leaves focus unchanged`);
    await move({x: 2, y: 2});
    await noTooltip();
  }

  await move(center(save));
  await tooltip('Save Changes', ['S'], save);
  await click(save);
  await noTooltip();
  await move({x: 2, y: 2});
  await noTooltip();

  if (!gpu) {
    const {root} = await cdp.send('DOM.getDocument');
    const {nodeId} = await cdp.send('DOM.querySelector', {nodeId: root.nodeId, selector: scope('button') + ' button'});
    const {nodes} = await cdp.send('Accessibility.getPartialAXTree', {nodeId, fetchRelatives: false});
    const action = nodes.find(node => node.role?.value === 'button');
    assert.match(action?.name?.value, /Accept/);
    assert.match([action.name?.value, action.description?.value].join(' '), host === 'dom' ? /Return/ : /⏎/, 'Return is exposed to assistive technology');
  }

  await click(cap(page.button)[0], true);
  // Canvas leaves the keyboard ring off after pointer activation.
  if (gpu) await key('Tab', 9);
  await focus('Accept');
  await key('Tab', 9);
  await focus('Save');
  if (host === 'dom') {
    assert.equal(await read("getComputedStyle(document.activeElement.parentElement).zIndex"), '10',
      'focused wrapper paints above its neighbour');
  }
  await tooltip('Save Changes', ['S']);
  // A pointer click while keyboard focus is still on the same trigger may
  // produce no blur. Leaving and re-entering must start a fresh dwell.
  await click(save);
  await noTooltip();
  await move({x: 2, y: 2});
  await move(center(save));
  await tooltip('Save Changes', ['S'], save);
  await move({x: 2, y: 2});
  await noTooltip();
  await click(cap(page.button)[0], true);
  if (gpu) await key('Tab', 9);
  await focus('Accept');
  await key('Tab', 9);
  await focus('Save');
  await tooltip('Save Changes', ['S']);
  // A new hover after Tab still takes effect.
  await move(center(print));
  await tooltip('Print Document', ['Ctrl', 'P'], print);
  await click(cap(page.button)[0], true);
  if (gpu) await key('Tab', 9);
  await focus('Accept');
  await key('Tab', 9);
  await focus('Save');
  await tooltip('Save Changes', ['S']);
  await move(center(save));
  await key('Escape', 27);
  await noTooltip();
  await focus('Save');
  await key('Tab', 9);
  await focus('Print');
  await tooltip('Print Document', ['Ctrl', 'P']);
  await move({x: 2, y: 2});
  await key('Tab', 9);
  await focus('Search...', 'TextField');
  await noTooltip();

  const search = page['input-group'];
  const icon = search.controls.find(r => r.kind === 'icon' && r.x < editor(search).x);
  const accept = button(page.button, 'Accept');
  await click(accept, true);
  if (!gpu) await focus('Accept');
  await click(icon);
  await focus('Search...', 'TextField');
  await click(accept, true);
  if (!gpu) await focus('Accept');
  await click(cap(search)[0]);
  await focus('Search...', 'TextField');
  for (const ch of 'query') await key(ch, ch.toUpperCase().charCodeAt(0));
  await until(s => s.rows['input-group'].value === 'query', 'edits the Search input');

  console.log(`Verified Kbd ${host}`);
}

try {
  const requested = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (requested.length && !requested.includes(host)) continue;
    if (process.env.VIEWER_HOST && host !== process.env.VIEWER_HOST) continue;
    await withPage(`http://127.0.0.1:${port}/${path}?component=kbd&lang=ar`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
