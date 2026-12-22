import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const files = { dom: 'mikui.html', ref: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const cases = { demo: 0, multiple: 2, clear: 3, groups: 4, custom: 5, invalid: 6, disabled: 7, 'auto-highlight': 8, popup: 9, rtl: 11 };
const canvas = "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_comboboxes()))";
const scope = id => `:is(.sample-id-${id},[data-example="${id}"])`;
const input = id => `${scope(id)} input[role=combobox]`;

async function waitFor(cdp, expression, expected, message) {
  for (let attempt = 0; attempt < 30; attempt++) {
    if (await evaluate(cdp, expression, { awaitPromise: true }) === expected) return;
    await delay(50);
  }
  assert.equal(await evaluate(cdp, expression, { awaitPromise: true }), expected, message);
}

async function key(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key, code: key, windowsVirtualKeyCode,
      text: type === 'keyDown' && key.length === 1 ? key : undefined,
    });
  }
}

async function type(cdp, text, gpu) {
  if (gpu) {
    for (const character of text) await key(cdp, character, character.toUpperCase().charCodeAt(0));
  } else {
    await cdp.send('Input.insertText', { text });
  }
}

async function click(cdp, { x, y }) {
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
  }
}

async function domPoint(cdp, selector) {
  return evaluate(cdp, `(() => {
    const el = document.querySelector(${JSON.stringify(selector)});
    if (!el) return null;
    el.scrollIntoView({block:'center'});
    const r = el.getBoundingClientRect();
    return {x:r.x+r.width/2,y:r.y+r.height/2};
  })()`);
}

async function canvasPoint(cdp, id, horizontal = .5) {
  return evaluate(cdp, `${canvas}.then(points => {
    const r = points[${cases[id]}].bounds;
    const layer = document.querySelector('canvas');
    scrollBy(0, layer.getBoundingClientRect().y + r.y + r.height/2 - innerHeight/2);
    const b = layer.getBoundingClientRect();
    return {x:b.x+r.x+r.width*${horizontal},y:b.y+r.y+r.height/2};
  })`, { awaitPromise: true });
}

async function verify(cdp, host) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 360, height: 820, deviceScaleFactor: 1, mobile: false });
  const gpu = host === 'gpu';
  const open = id => gpu
    ? `${canvas}.then(state => state[${cases[id]}].open)`
    : `document.querySelector(${JSON.stringify(host === 'ref' && id === 'popup' ? `${scope(id)} button` : input(id))})?.getAttribute('aria-expanded') === 'true'`;
  const clickInput = async id => {
    const point = gpu ? await canvasPoint(cdp, id) : await domPoint(cdp, input(id));
    assert.ok(point, `${host} ${id} has input bounds`);
    await click(cdp, point);
    await waitFor(cdp, open(id), true, `${host} ${id} opens`);
  };
  const value = id => gpu
    ? `${canvas}.then(state => state[${cases[id]}].input)`
    : `document.querySelector(${JSON.stringify(input(id))})?.value`;

  await clickInput('demo');
  await type(cdp, 'Svel', gpu);
  if (gpu) {
    await waitFor(cdp, `${canvas}.then(state => state[0].rows.map(row=>row.title).join(','))`, 'SvelteKit', 'GPU filters to SvelteKit');
  } else {
    await waitFor(cdp, `[...document.querySelectorAll('[role=option]')].filter(el=>el.getClientRects().length).map(el=>el.textContent).join(',')`, 'SvelteKit', `${host} filters to SvelteKit`);
  }
  await key(cdp, 'ArrowDown', 40);
  await key(cdp, 'Enter', 13);
  await waitFor(cdp, value('demo'), 'SvelteKit', `${host} commits selection`);
  await waitFor(cdp, open('demo'), false, `${host} closes on commit`);
  await key(cdp, 'ArrowDown', 40);
  await waitFor(cdp, open('demo'), true, `${host} reopens with ArrowDown`);
  await key(cdp, 'Escape', 27);
  await waitFor(cdp, open('demo'), false, `${host} Escape closes`);

  const clearPoint = gpu ? await canvasPoint(cdp, 'clear', .96) : await domPoint(cdp, `${scope('clear')} :is([data-action=clear],[data-slot=combobox-clear])`);
  assert.ok(clearPoint, `${host} clear control is present`);
  await click(cdp, clearPoint);
  await waitFor(cdp, value('clear'), '', `${host} clears selected framework`);

  await clickInput('multiple');
  await type(cdp, 'Ast', gpu);
  await key(cdp, 'Enter', 13);
  if (gpu) {
    await waitFor(cdp, `${canvas}.then(state => state[2].values.join(','))`, '0,4', 'GPU commits the second chip');
  } else {
    await waitFor(cdp, `document.querySelector(${JSON.stringify(scope('multiple'))}).innerText.includes('Astro')`, true, `${host} commits the second chip`);
  }

  const visibleContent = (selector, text) => `[...document.querySelectorAll(${JSON.stringify(selector)})].some(el => el.getClientRects().length && el.textContent.includes(${JSON.stringify(text)}))`;
  await clickInput('groups');
  await type(cdp, 'London', gpu);
  await waitFor(cdp, gpu
    ? `${canvas}.then(state => state[4].rows.some(row => row.group === 'Europe' && row.title.includes('London')))`
    : visibleContent('[role=group], [data-slot=combobox-group]', 'London'), true, `${host} keeps the filtered option in its group`);
  await key(cdp, 'Escape', 27);

  await clickInput('custom');
  await type(cdp, 'Japan', gpu);
  await waitFor(cdp, gpu
    ? `${canvas}.then(state => state[5].rows.some(row => row.description === 'Asia (jp)'))`
    : visibleContent('[role=option]', 'Asia (jp)'), true, `${host} renders the custom item description`);
  await key(cdp, 'Escape', 27);

  const popup = gpu ? await canvasPoint(cdp, 'popup') : await domPoint(cdp, `${scope('popup')} button`);
  await click(cdp, popup);
  await waitFor(cdp, open('popup'), true, `${host} opens the button-triggered search`);
  // The Base trigger expands before the portalled editor takes focus.
  if (host === 'ref') {
    await waitFor(cdp, `document.activeElement.matches('input[placeholder="Search"]')`, true, 'popup editor accepts text');
  }
  await type(cdp, 'Japan', gpu);
  if (host === 'ref') {
    await waitFor(cdp, `[...document.querySelectorAll('[role=option]')].filter(el=>el.getClientRects().length).map(el=>el.textContent.trim()).join(',')`, 'Japan', 'popup editor filters before navigating');
  }
  await key(cdp, 'ArrowDown', 40);
  await key(cdp, 'Enter', 13);
  await waitFor(cdp, gpu ? `${canvas}.then(state => state[9].selectedTitle === 'Japan')` : visibleContent(`${scope('popup')} button`, 'Japan'), true, `${host} commits from the popup editor`);

  await waitFor(cdp, gpu
    ? `${canvas}.then(state => state[11].rtl && state[11].values[0] === 0)`
    : visibleContent(`${scope('rtl')} [dir=rtl], [dir=rtl] ${scope('rtl')}, ${scope('rtl')}`, 'التكنولوجيا'), true, `${host} mounts the Arabic RTL default chip`);

  const disabled = gpu ? `${canvas}.then(state => state[7].disabled)` : `document.querySelector(${JSON.stringify(input('disabled'))})?.disabled`;
  await waitFor(cdp, disabled, true, `${host} carries native disabled state`);
  assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth'), 360, `${host} fits narrow pane`);
  console.log('Verified Combobox', host);
}

try {
  const hosts = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(files);
  for (const host of hosts) {
    await withPage(`http://127.0.0.1:${port}/${files[host]}?component=combobox`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
