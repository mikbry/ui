import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const files = { dom: 'mikui.html', ref: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const cases = { demo: 0, 'close-button': 1, 'no-close-button': 2, 'sticky-footer': 3, 'scrollable-content': 4, rtl: 5 };
const read = "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_dialogs()))";
const scope = id => `:is(.sample-id-${id},[data-example="${id}"])`;
const panel = ':is(dialog[open], [data-slot=dialog-content][data-open])';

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

async function click(cdp, point) {
  assert.ok(point);
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
  }
}

function domPoint(cdp, selector, scroll = false) {
  return evaluate(cdp, `(() => {
    const el = document.querySelector(${JSON.stringify(selector)});
    if (!el) return null;
    if (${scroll}) el.scrollIntoView({block:'center'});
    const r = el.getBoundingClientRect();
    return {x:r.x+r.width/2,y:r.y+r.height/2};
  })()`);
}

function gpuPoint(cdp, id, rect, scroll = false) {
  return evaluate(cdp, `${read}.then(state => {
    const r = state[${cases[id]}]?.${rect};
    if (!r) return null;
    const canvas = document.querySelector('canvas');
    if (${scroll}) scrollBy(0,canvas.getBoundingClientRect().y+r.y+r.height/2-innerHeight/2);
    const bounds = canvas.getBoundingClientRect();
    return {x:bounds.x+r.x+r.width/2,y:bounds.y+r.y+r.height/2};
  })`, { awaitPromise: true });
}

async function verify(cdp, host) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 360, height: 820, deviceScaleFactor: 1, mobile: false });
  const gpu = host === 'gpu';
  const open = id => gpu ? `${read}.then(state => state[${cases[id]}].open)` : `!!document.querySelector('${panel}')`;
  const openDialog = async id => {
    if (host === 'ref') await waitFor(cdp, "document.querySelector('[data-slot=dialog-overlay][data-ending-style]') === null", true, 'previous reference overlay finished closing');
    const selector = `${scope(id)} button[data-slot=dialog-trigger]`;
    await click(cdp, gpu ? await gpuPoint(cdp, id, 'trigger', true) : await domPoint(cdp, selector, true));
    await waitFor(cdp, open(id), true, `${host} opens ${id}`);
  };
  const closeDialog = async id => {
    await key(cdp, 'Escape', 27);
    await waitFor(cdp, open(id), false, `${host} closes ${id} with Escape`);
  };

  await openDialog('demo');
  const field = `${panel} input`;
  await waitFor(cdp, gpu
    ? `${read}.then(state => state[0].fields[0]?.focused)`
    : `document.activeElement.matches('${field}')`, true, `${host} focuses first edit field`);
  if (gpu) await key(cdp, 'X', 88);
  else await cdp.send('Input.insertText', {text:'X'});
  await waitFor(cdp, gpu
    ? `${read}.then(state => state[0].fields[0]?.value.includes('X'))`
    : `document.querySelector('${field}')?.value.includes('X')`, true, `${host} accepts edits inside the modal`);
  await key(cdp, 'Tab', 9);
  await waitFor(cdp, gpu
    ? `${read}.then(state => state[0].fields[1]?.focused)`
    : `document.activeElement === document.querySelectorAll('${field}')[1]`, true, `${host} traverses to the username field`);
  await closeDialog('demo');
  await waitFor(cdp, gpu
    ? `${read}.then(state => state[0].triggerFocused)`
    : `document.activeElement.matches('${scope('demo')} button')`, true, `${host} restores trigger focus`);

  await openDialog('close-button');
  await waitFor(cdp, gpu ? `${read}.then(state => state[1].fields[0]?.value)` : `document.querySelector('${field}')?.value`, 'https://ui.shadcn.com/docs/installation', `${host} shows the share link`);
  const close = gpu ? await gpuPoint(cdp, 'close-button', 'buttons.find(button => button.label === "Close").bounds')
    : await domPoint(cdp, `${panel} :is(.dialog-dismiss, [data-slot=dialog-footer] button)`);
  await click(cdp, close);
  await waitFor(cdp, open('close-button'), false, `${host} closes through the footer control`);

  await openDialog('no-close-button');
  await waitFor(cdp, gpu ? `${read}.then(state => !state[2].closeButton && state[2].buttons.length === 0)`
    : `[...document.querySelectorAll('${panel} button')].every(button => button.getClientRects().length === 0)`, true, `${host} hides the corner close button`);
  await click(cdp, {x:4,y:4});
  await waitFor(cdp, open('no-close-button'), false, `${host} dismisses on backdrop press`);

  await openDialog('sticky-footer');
  const scroller = `${panel} :is(.dialog-scroll-region, .overflow-y-auto)`;
  const center = gpu ? await gpuPoint(cdp, 'sticky-footer', 'scroll.bounds') : await domPoint(cdp, scroller);
  assert.ok(center, `${host} has an independent scroll viewport`);
  await cdp.send('Input.dispatchMouseEvent', {type:'mouseWheel', ...center, deltaX:0, deltaY:180});
  await waitFor(cdp, gpu ? `${read}.then(state => (state[3].scroll?.offset ?? 0) > 0)`
    : `document.querySelector('${scroller}')?.scrollTop > 0`, true, `${host} scrolls the long body`);
  await closeDialog('sticky-footer');

  await openDialog('rtl');
  await waitFor(cdp, gpu ? `${read}.then(state => state[5].rtl && state[5].title.includes('تعديل'))`
    : `document.querySelector('${panel}')?.getAttribute('dir') === 'rtl' && document.querySelector('${panel}').textContent.includes('تعديل')`, true, `${host} opens translated RTL content`);
  await closeDialog('rtl');
  console.log('Verified Dialog', host);
}

try {
  const hosts = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(files);
  for (const host of hosts) {
    await withPage(`http://127.0.0.1:${port}/${files[host]}?component=dialog`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
