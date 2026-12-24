// What the checks of open modal panels share: waiting for drawn frames, input,
// the Arabic font, pixel reads and the list of remaining differences.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {setTimeout as delay} from 'node:timers/promises';
import {evaluate} from './measure-input-text.mjs';

// The canvas sets Arabic in its bundled Amiri, while a browser picks a system
// font that differs between machines. The DOM pages get the same file for the
// Arabic blocks only, so that the two sides wrap and place one font.
const amiri = (await readFile(new URL('../../crates/text/tests/fixtures/amiri/Amiri-Regular.ttf', import.meta.url)))
  .toString('base64');
// A later @font-face of the page's own family wins for the blocks it names,
// given the same weight as the face it takes over from.
export const useAmiri = `(async () => {
  const family = getComputedStyle(document.body).fontFamily.split(',')[0].replace(/["']/g, '').trim();
  document.head.append(Object.assign(document.createElement('style'), {textContent: [400, 500, 700].map(weight =>
    '@font-face { font-family: "' + family + '"; font-weight: ' + weight + '; src: url(data:font/ttf;base64,${amiri});'
    + ' unicode-range: U+0600-06FF, U+0750-077F, U+FB50-FDFF, U+FE70-FEFF; }').join('')}));
  await Promise.all([400, 500, 700].map(weight => document.fonts.load(weight + ' 16px "' + family + '"', '\\u0644')));
  await document.fonts.ready;
  return true;
})()`;

export async function until(read, label, timeout = 60000) {
  const deadline = Date.now() + timeout;
  let failure;
  do {
    try {
      const value = await read();
      if (value) return value;
    } catch (error) {
      failure = error;
    }
    await delay(40);
  } while (Date.now() < deadline);
  assert.fail(`timed out: ${label}${failure ? `: ${failure.message}` : ''}`);
}

// A software adapter draws slower than this script asks for frames: without a
// wait for what is submitted, the frames pile up until a read times out.
export const DRAWN = `new Promise((done, fail) => {
  const timer = setTimeout(() => fail(Error('the canvas was not drawn in 60 s')), 60000);
  Promise.resolve(window.messagePaintDone()).then(() => { clearTimeout(timer); done(true); }, fail);
})`;

// A point of the window, once the canvas has taken the window's size: until then
// the canvas reports where things were in the previous one, and two reads of
// that agree. Its pixel ratio is then 1 or 2, and the point lies on it.
export const ON_CANVAS = `((canvas, point) => {
  const bounds = canvas.getBoundingClientRect();
  const sized = [1, 2].includes(canvas.width / bounds.width);
  return sized && point.x > bounds.left && point.x < bounds.right ? point : null;
})`;

// Sets the window of a canvas page and waits until the canvas has taken it and
// drawn: until then it reports where things were in the previous window.
export async function resize(cdp, viewport) {
  await cdp.send('Emulation.setDeviceMetricsOverride', viewport);
  await until(() => evaluate(cdp, `(async () => {
    const canvas = document.querySelector('canvas');
    const width = canvas?.getBoundingClientRect().width;
    if (innerWidth !== ${viewport.width} || !width || canvas.width !== Math.round(width * devicePixelRatio)) return false;
    for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame);
    return true;
  })()`, {awaitPromise: true}), `the canvas at ${viewport.width} px`);
}

export async function mouse(cdp, point) {
  await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', {type, ...point, button: 'left', clickCount: 1});
  }
}

export async function escape(cdp) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27});
  }
}

// Pixels at points relative to the panel: from the reference's and the DOM's
// screenshot, and from the canvas's attachment, which a software adapter's
// screenshot does not show.
export async function pixels(cdp, host, read, state, points, scale) {
  const [x, y, width, height] = state.window;
  const left = Math.floor(x) - 8, top = Math.floor(y) - 8;
  const size = {width: Math.ceil(width) + 17, height: Math.ceil(height) + 17};
  const at = points.map(([px, py]) => [Math.floor((x + px) * scale) - left * scale, Math.floor((y + py) * scale) - top * scale]);
  const pick = `image => ${JSON.stringify(at)}.map(([x, y]) => [...image.data.slice((y * image.width + x) * 4, (y * image.width + x) * 4 + 3)])`;
  // A canvas keeps its pixel ratio until its size changes: sample points scaled
  // for another ratio would read other pixels.
  if (host === 'gpu') {
    assert.equal(await read('(c => c.width / c.getBoundingClientRect().width)(document.querySelector("canvas"))'),
      scale, 'the canvas is not drawn at the pixel ratio its sample points are for');
  }
  if (host === 'gpu') return read(`readMessagePaint(${left}, ${top}, ${size.width}, ${size.height}).then(${pick})`);
  const scroll = await read('[scrollX, scrollY]');
  const shot = await cdp.send('Page.captureScreenshot',
    {format: 'png', clip: {x: left + scroll[0], y: top + scroll[1], ...size, scale: 1}});
  return read(`new Promise((done, fail) => {
    const image = new Image();
    image.onerror = () => fail(Error('screenshot did not decode'));
    image.onload = () => {
      const context = Object.assign(document.createElement('canvas'), {width: image.width, height: image.height}).getContext('2d');
      context.drawImage(image, 0, 0);
      done((${pick})(context.getImageData(0, 0, image.width, image.height)));
    };
    image.src = 'data:image/png;base64,${shot.data}';
  })`);
}

// The listed differences of one run. An entry that no longer differs fails it,
// as does one that a case which ran never compared.
export function ledger(differences) {
  const failures = [];
  const seen = new Set();
  // The host and case of every comparison made.
  const ran = new Set();

  // One comparison: a failure, unless it is a listed difference.
  function judge(host, key, field, same, found) {
    ran.add(`${host} ${key}`);
    const listed = differences.find(d => d.host === host && d.key === key && d.field === field);
    if (listed) {
      seen.add(listed);
      if (same) failures.push(`${host} ${key} ${field} no longer differs: remove it from the list (${listed.cause})`);
    } else if (!same) {
      failures.push(`${host} ${key} ${field}: ${found}`);
    }
  }

  function check(host, key, field, actual, expected, tolerance = 1) {
    const same = actual !== undefined && actual !== null && typeof actual === typeof expected
      && (typeof expected === 'number' ? Math.abs(actual - expected) <= tolerance : actual === expected);
    judge(host, key, field, same, `${JSON.stringify(actual)}, reference ${JSON.stringify(expected)}`);
  }

  function finish() {
    for (const d of differences) {
      if (ran.has(`${d.host} ${d.key}`) && !seen.has(d)) {
        failures.push(`${d.host} ${d.key} ${d.field} is listed but was not compared`);
      }
    }
    assert.equal(failures.length, 0, `${failures.length} differences\n${failures.join('\n')}`);
    for (const d of seen) console.log(`DIFFERS ${d.host} ${d.key} ${d.field}: ${d.cause}`);
  }

  return {judge, check, finish};
}
