import assert from 'node:assert/strict';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', gpu: 'webgpu.html', reference: 'viewer-reference/index.html'};
const width = 560;
const range = '[data-example=slider]';

async function reader(cdp) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width, height: 3000, deviceScaleFactor: 1, mobile: false,
  });
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  await read(`new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))`);
  return read;
}

// Where the parts stand at rest, from the example's own top left. The canvas
// reports no line height: there the height of the one-line text box stands for it.
async function layout(read, host) {
  const boxes = await read(host === 'gpu'
    ? `import('./pkg-canvas/shadcn_parity.js').then(m => {
        const row = JSON.parse(m.debug_example_rows()).find(e => e.id === 'slider');
        const texts = JSON.parse(m.debug_example_elements()).filter(e => e.kind === 'text'
          && e.y >= row.y && e.y < row.y + row.height);
        const parts = JSON.parse(m.debug_example_controls()).filter(e => e.example === 'slider');
        const thumbs = parts.filter(e => e.slot === 'slider-thumb').sort((a, b) => a.index - b.index);
        const box = e => e && {x: e.x - row.x, y: e.y - row.y, width: e.width, height: e.height};
        return {
          title: box(texts.find(e => e.text === 'Price Range')),
          description: box(texts.find(e => e.text.startsWith('Set your budget range'))),
          track: box(parts.find(e => e.slot === 'slider-track')),
          minimum: box(thumbs[0]), maximum: box(thumbs[1]),
        };
      })`
    : `(() => {
        const row = document.querySelector('${range}');
        const origin = row.getBoundingClientRect();
        const box = e => {
          if (!e) return null;
          const r = e.getBoundingClientRect();
          return {x: r.x - origin.x, y: r.y - origin.y, width: r.width, height: r.height};
        };
        const text = start => [...row.querySelectorAll('*')].find(e => e.textContent.trim().startsWith(start)
          && ![...e.children].some(c => c.textContent.trim().startsWith(start)));
        const title = text('Price Range'), description = text('Set your budget range');
        const lines = e => ({...box(e), lineHeight: parseFloat(getComputedStyle(e).lineHeight)});
        const thumbs = row.querySelectorAll('[data-slot=slider-thumb]');
        return {
          title: lines(title), description: lines(description),
          track: box(row.querySelector('[data-slot=slider-track]')),
          minimum: box(thumbs[0]), maximum: box(thumbs[1]),
        };
      })()`);
  for (const [part, box] of Object.entries(boxes)) assert.ok(box, `${host} has no ${part}`);
  return boxes;
}

function compareLayout(actual, expected, host) {
  const differences = [];
  for (const [part, box] of Object.entries(expected)) {
    for (const [key, value] of Object.entries(box)) {
      const own = actual[part][key] ?? (key === 'lineHeight' ? actual[part].height : undefined);
      if (!(Math.abs(own - value) <= 0.5)) differences.push(`${part}.${key}: ${own}, reference ${value}`);
    }
  }
  console.log(`${host} at rest: ${JSON.stringify(actual)}`);
  assert.deepEqual(differences, [], `${host} layout at rest`);
}

async function verify(cdp, host, expected) {
  const gpu = host === 'gpu';
  const read = await reader(cdp);
  if (host !== 'reference') compareLayout(await layout(read, host), expected, host);

  async function handles() {
    const items = await read(gpu
      ? `import('./pkg-canvas/shadcn_parity.js').then(m => {
          const canvas = document.querySelector('#mikui-canvas').getBoundingClientRect();
          return JSON.parse(m.debug_example_controls())
            .filter(e => e.slot === 'slider-thumb' && e.example === 'slider')
            .sort((a, b) => a.index - b.index).map(e => ({
            width:e.width, value: Number(e.value), x: canvas.x + e.x + e.width / 2, y: canvas.y + e.y + e.height / 2,
          }));
        })`
      : `[...document.querySelectorAll('${range} [data-slot=slider-thumb]')].map(e => {
          const {x, y, width, height} = e.getBoundingClientRect();
          return {width, value: Number(e.getAttribute('aria-valuenow') ?? e.querySelector('input').value),
            x: x + width / 2, y: y + height / 2};
        })`);
    assert.equal(items.length, 2, `${host} range handles`);
    return items;
  }

  async function focused() {
    return read(gpu
      ? `import('./pkg-canvas/shadcn_parity.js').then(m => {
          const label = m.debug_focused_control();
          return label === 'slider: Price Range minimum' ? 0 : label === 'slider: Price Range maximum' ? 1 : -1;
        })`
      : `[...document.querySelectorAll('${range} [data-slot=slider-thumb]')]
          .findIndex(e => e === document.activeElement || e.contains(document.activeElement))`);
  }

  const mouse = (type, {x, y}, down) => cdp.send('Input.dispatchMouseEvent', {
    type, x, y, button: type === 'mouseMoved' && !down ? 'none' : 'left',
    buttons: down ? 1 : 0, clickCount: type === 'mouseMoved' ? 0 : 1,
  });
  async function press(thumb) {
    await mouse('mouseMoved', thumb, false);
    await mouse('mousePressed', thumb, true);
    await mouse('mouseMoved', {x: thumb.x + 1, y: thumb.y}, true);
  }
  async function key(key, windowsVirtualKeyCode, modifiers = 0) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {type, key, code: key, windowsVirtualKeyCode, modifiers});
    }
  }
  await read(`window.addEventListener('pointerdown', event => { window.fieldPointerId = event.pointerId }, {capture: true})`);
  const captured = () => read(`Boolean(window.fieldPointerId && [...document.querySelectorAll(
    '#mikui-canvas, ${range} *')].some(element => element.hasPointerCapture(window.fieldPointerId)))`);
  const values = async () => (await handles()).map(item => item.value);

  assert.deepEqual(await values(), [200, 800], `${host} initial range`);
  const [, maximum] = await handles();
  await press(maximum);
  assert.equal(await captured(), true, `${host} pointer capture starts`);
  assert.equal(await focused(), 1, `${host} pointer focuses the maximum`);
  const outside = {x: width - 1, y: maximum.y + 60};
  await mouse('mouseMoved', outside, true);
  assert.deepEqual(await values(), [200, 1000], `${host} captured movement clamps to the upper bound`);
  await mouse('mouseReleased', outside, false);
  assert.equal(await captured(), false, `${host} releases capture`);
  await key('ArrowLeft', 37);
  assert.deepEqual(await values(), [200, 990], `${host} keyboard still controls maximum after release`);

  const [minimum, upper] = await handles();
  await press(minimum);
  assert.equal(await focused(), 0, `${host} pointer focuses the minimum`);
  // On a split flex track, the lower thumb stops before the second
  // handle. Use half its available travel, measured from the controls.
  const reserved = host === 'reference' ? 0 : upper.width;
  const middle = {x: (minimum.x + upper.x - reserved) / 2, y: minimum.y + 60};
  await mouse('mouseMoved', middle, true);
  await mouse('mouseReleased', middle, false);
  const [moved, other] = await values();
  assert.ok(moved >= 580 && moved <= 610 && other === 990, `${host} moves only the captured minimum: ${moved}, ${other}`);
  await mouse('mouseMoved', outside, false);
  assert.deepEqual(await values(), [moved, 990], `${host} idle movement leaves the range alone`);
  await key('Home', 36);
  await key('ArrowRight', 39);
  assert.deepEqual(await values(), [10, 990], `${host} Home and ArrowRight use the stepped minimum`);
  const description = await read(gpu
    ? `import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_example_elements())
        .find(e => e.text.startsWith('Set your budget range')).text)`
    : `document.querySelector('${range}').textContent`);
  assert.match(description, /Set your budget range \(\$10\s*-\s*990\)\./, `${host} updates the description`);

  // A gesture that loses its capture is over.
  {
    const [thumb] = await handles();
    await press(thumb);
    assert.equal(await captured(), true, `${host} can capture a new gesture`);
    const held = await values();
    await read(`[...document.querySelectorAll('#mikui-canvas, ${range} *')]
      .find(element => element.hasPointerCapture(window.fieldPointerId))
      .releasePointerCapture(window.fieldPointerId)`);
    await mouse('mouseMoved', middle, true);
    await mouse('mouseReleased', middle, false);
    // The reference listens on the document and follows the pointer on; ours
    // end the gesture.
    if (host === 'reference') {
      assert.deepEqual(await values(), [moved, 990], `${host} keeps dragging after losing capture`);
    } else {
      assert.deepEqual(await values(), held, `${host} ignores movement and release after losing capture`);
    }
    assert.equal(await focused(), 0, `${host} retains focus after losing capture`);
  }

  // Both thumbs on one point. They stack, and a press takes the upper one, as
  // in the reference.
  {
    // The keyboard is on the minimum, or is put there.
    if (await focused() !== 0) {
      await press((await handles())[0]);
      await mouse('mouseReleased', (await handles())[0], false);
    }
    await key('Home', 36);
    await key('Tab', 9);
    await key('Home', 36);
    assert.deepEqual(await values(), [0, 0], `${host} endpoints coincide`);
    const [lower] = await handles();
    await press(lower);
    await mouse('mouseMoved', middle, true);
    const [kept, taken] = await values();
    assert.ok(kept === 0 && taken >= 580 && taken <= 610, `${host} drags the upper thumb: ${kept}, ${taken}`);
    assert.equal(await focused(), 1, `${host} focuses the thumb it drags`);
    await key('Tab', 9, 8);
    await key('ArrowRight', 39);
    assert.deepEqual(await values(), [10, taken], `${host} keyboard can move the other handle`);
    await mouse('mouseMoved', {x: width - 1, y: middle.y}, true);
    await mouse('mouseReleased', {x: width - 1, y: middle.y}, false);
    assert.deepEqual(await values(), [10, 1000], `${host} drag retains its original handle`);
  }
  console.log(`Verified Field price range in ${host}`);
}

try {
  const requested = process.argv.slice(2);
  const url = path => `http://127.0.0.1:${port}/${path}?component=field`;
  // Every pane is compared with what the reference reads in this run.
  const expected = await withPage(url(hosts.reference), async cdp => layout(await reader(cdp), 'reference'));
  console.log(`reference at rest: ${JSON.stringify(expected)}`);
  for (const [host, path] of Object.entries(hosts)) {
    if (requested.length && !requested.includes(host)) continue;
    await withPage(url(path), cdp => verify(cdp, host, expected));
  }
} finally {
  closeServer();
}
