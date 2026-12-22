import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const readReceipt = 'Read on Jan 5, 2026 at 4:32 PM';
const errorDetails = 'Command failed with exit code 1';
const toast = 'You clicked forgot password';
const focusExpression = "import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_focused_control())";
const overlayExpression = "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_overlay()))";
const paths = {
  dom: 'mikui.html',
  ref: 'viewer-reference/index.html',
  gpu: 'webgpu.html',
};

async function press(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key, code: key, windowsVirtualKeyCode,
      text: key === 'Enter' && type === 'keyDown' ? '\r' : undefined,
    });
  }
}

async function waitFor(cdp, expression, expected, message) {
  for (let attempt = 0; attempt < 30; attempt++) {
    if (await evaluate(cdp, expression, { awaitPromise: true }) === expected) return;
    await delay(50);
  }
  assert.equal(await evaluate(cdp, expression, { awaitPromise: true }), expected, message);
}

async function focusedCanvasPoint(cdp) {
  return evaluate(cdp, `import('./pkg-canvas/shadcn_parity.js').then(m => {
    const [x, y] = m.debug_focused_control_center();
    const canvas = document.querySelector('canvas');
    scrollBy(0, y + canvas.getBoundingClientRect().y - innerHeight / 2);
    const bounds = canvas.getBoundingClientRect();
    return { x: x + bounds.x, y: y + bounds.y };
  })`, { awaitPromise: true });
}

async function locate(cdp, host, selector, name) {
  if (host === 'gpu') {
    for (let search = 0; search < 20; search++) {
      if ((await evaluate(cdp, focusExpression, { awaitPromise: true })).includes(name)) {
        return focusedCanvasPoint(cdp);
      }
      await press(cdp, 'Tab', 9);
    }
    assert.fail(`${host} missing Tab target ${name}`);
  }
  return evaluate(cdp, `(() => {
    const element = document.querySelector(${JSON.stringify(selector)});
    if (!element) return null;
    element.scrollIntoView({ block: 'center' });
    element.focus({ preventScroll: true });
    const bounds = element.getBoundingClientRect();
    return { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2 };
  })()`);
}

function row(id) {
  return `:is(.sample-id-${id},[data-example="${id}"])`;
}

function visibleText(selector, text) {
  return `[...document.querySelectorAll(${JSON.stringify(selector)})].some(el =>
    el.textContent.includes(${JSON.stringify(text)}) && el.getClientRects().length > 0 &&
    getComputedStyle(el).visibility !== 'hidden'
  )`;
}

async function verify(cdp, host) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 320, height: 820, deviceScaleFactor: 1, mobile: false,
  });
  const gpu = host === 'gpu';
  const toastVisible = visibleText('[data-sonner-toast], .mikui-toast-viewport li', toast);
  assert.ok(await locate(cdp, host, `${row('link-button')} button`, 'I forgot my password'));
  await press(cdp, 'Enter', 13);
  await waitFor(cdp, toastVisible, true, `${host} shows real notification`);

  const previewButton = `${row('collapsible')} button`;
  assert.ok(await locate(cdp, host, previewButton, 'Show more'));
  const edit = gpu
    ? `${focusExpression}.then(label => label.includes('Show less'))`
    : visibleText(previewButton, 'Show less');
  await press(cdp, 'Enter', 13);
  await waitFor(cdp, edit, true, `${host} expands text preview`);
  if (!gpu) {
    await waitFor(cdp, visibleText(row('collapsible'), 'choose their own focus treatment later'), true, `${host} shows full text`);
  }
  await press(cdp, 'Enter', 13);
  await waitFor(cdp, edit, false, `${host} collapses text preview`);

  const tooltipPoint = await locate(cdp, host, `${row('tooltip')} button`, 'Read receipt');
  assert.ok(tooltipPoint, `${host} tooltip trigger`);
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...tooltipPoint });
  const tooltipVisible = gpu
    ? `${overlayExpression}.then(state => state.tooltip === ${JSON.stringify(readReceipt)})`
    : visibleText('[role=tooltip], [data-slot=tooltip-content]', readReceipt);
  await waitFor(cdp, tooltipVisible, true, `${host} shows tooltip`);

  const popoverButton = `${row('popover')} button`;
  assert.ok(await locate(cdp, host, popoverButton, 'Show error details'));
  const popoverVisible = gpu
    ? `${overlayExpression}.then(state => state.popover?.label === ${JSON.stringify(errorDetails)} && state.popover.width > 0)`
    : visibleText('[role=dialog], [data-slot=popover-content]', errorDetails);
  await press(cdp, 'Enter', 13);
  await waitFor(cdp, popoverVisible, true, `${host} opens popover`);
  await press(cdp, 'Escape', 27);
  await waitFor(cdp, popoverVisible, false, `${host} closes popover`);
  if (gpu) {
    await waitFor(cdp, `${focusExpression}.then(label => label.includes('Show error details'))`, true, 'Canvas restores popover trigger focus');
  }
  assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth'), 320, `${host} fits narrow pane`);
  console.log('Verified Bubble', host);
}

try {
  const hosts = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(paths);
  for (const host of hosts) {
    await withPage(`http://127.0.0.1:${port}/${paths[host]}?component=bubble`, cdp => verify(cdp, host));
  }
} finally {
  closeServer();
}
