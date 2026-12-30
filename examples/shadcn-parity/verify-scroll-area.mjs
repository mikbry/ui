// Exercise the Scroll Area rows with Chrome's real wheel and keyboard input.
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const viewports = {
  'mikui.html': id => `.sample-id-${id} .scroll-area-viewport`,
  'viewer-reference/index.html': id => `[data-example=${id}] [data-slot=scroll-area-viewport]`,
};
const codes = {Tab: 9, PageDown: 34, End: 35, ArrowLeft: 37, ArrowRight: 39, ArrowDown: 40};

async function input(cdp) {
  return {
    async wheel(x, y, deltaX, deltaY) {
      await cdp.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x, y, deltaX, deltaY});
      await delay(300);
    },
    async key(key) {
      for (const type of ['keyDown', 'keyUp']) {
        await cdp.send('Input.dispatchKeyEvent', {type, key, code: key, windowsVirtualKeyCode: codes[key]});
      }
      await delay(300);
    },
  };
}

// Press, drag and wheel on the bars. The steps and assertions are the same for
// the three pages; then the thumbs must be in the same places.
const thumbs = {};
// The reference takes both paddings of the track off a press, not only the one
// before the thumb, so its thumb stands this much before the pointer. Ours
// stands under it. The steps after a press go on from there.
const REFERENCE_SHORT = 1;
const AFTER_PRESS = ['press', 'drag on', 'drag', 'wheel'];
let barsMs = 0;

// Runs in the canvas page: what `read` of `verifyBars` states for a DOM page.
async function readCanvasBar(example, axis) {
  const m = await import(new URL('./pkg-canvas/shadcn_parity.js', document.baseURI).href);
  const canvas = document.querySelector('canvas').getBoundingClientRect();
  const area = JSON.parse(m.debug_example_controls())
    .find(part => part.kind === 'scroll-area' && part.example === example);
  if (!area) return null;
  const horizontal = axis === 'x';
  const bar = JSON.parse(m.debug_scrollbars()).find(bar =>
    bar.box.x >= area.x - 1 && bar.box.y >= area.y - 1
    && bar.box.x + bar.box.width <= area.x + area.width + 1
    && bar.box.y + bar.box.height <= area.y + area.height + 1
    && (bar.track.width > bar.track.height) === horizontal);
  if (!bar) return null;
  const {track, thumb} = bar;
  const page = document.scrollingElement;
  return {
    offset: horizontal ? area.offsetX : area.offset,
    track: horizontal ? [canvas.x + track.x, track.width] : [canvas.y + track.y, track.height],
    thumb: horizontal ? [canvas.x + thumb.x, thumb.width] : [canvas.y + thumb.y, thumb.height],
    centre: [canvas.x + thumb.x + thumb.width / 2, canvas.y + thumb.y + thumb.height / 2],
    middle: [canvas.x + area.x + area.width / 2, canvas.y + area.y + area.height / 2],
    place: [thumb.x - area.x, thumb.y - area.y, thumb.width, thumb.height],
    pageY: scrollY, roomBelow: page.scrollHeight - innerHeight - scrollY,
    // A press on a bar leaves the focus where it was: nowhere.
    focused: document.activeElement === document.body,
  };
}

async function verifyBars(cdp, path) {
  const started = performance.now();
  const places = thumbs[path] = {};
  await cdp.send('Emulation.setDeviceMetricsOverride', {width: 840, height: 500, deviceScaleFactor: 1, mobile: false});
  const mouse = (type, [x, y], buttons) =>
    cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', buttons, clickCount: 1});
  const touch = (type, ...points) =>
    cdp.send('Input.dispatchTouchEvent', {type, touchPoints: points.map(([x, y]) => ({x, y}))});
  const scroll = (at, deltaX, deltaY) =>
    cdp.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: at[0], y: at[1], deltaX, deltaY});

  for (const [id, axis] of [['demo', 'y'], ['horizontal-demo', 'x'], ['rtl', 'y']]) {
    const context = `${path} ${id}`;
    const canvas = !(path in viewports);
    const viewport = canvas ? null : `document.querySelector(${JSON.stringify(viewports[path](id))})`;
    // The content's length less the viewport's. The canvas states neither.
    let canvasMax;
    const i = axis === 'x' ? 0 : 1;
    // The bar as it stands, along its axis.
    const read = async () => {
      if (!canvas) return readDom();
      const now = await evaluate(cdp, `(${readCanvasBar})(${JSON.stringify(id)}, ${JSON.stringify(axis)})`,
        {awaitPromise: true});
      return now && {...now, max: canvasMax};
    };
    const readDom = () => evaluate(cdp, `(() => {
      const e = ${viewport}, root = e.parentElement;
      const bar = root.querySelector('[data-slot=scroll-area-scrollbar][data-orientation=${axis === 'x' ? 'horizontal' : 'vertical'}]');
      const thumb = bar?.querySelector('[data-slot=scroll-area-thumb]');
      if (!thumb) return null;
      const r = root.getBoundingClientRect(), b = bar.getBoundingClientRect(), t = thumb.getBoundingClientRect();
      const page = document.scrollingElement;
      return {
        offset: Math.abs(e.${axis === 'x' ? 'scrollLeft' : 'scrollTop'}),
        max: e.${axis === 'x' ? 'scrollWidth - e.clientWidth' : 'scrollHeight - e.clientHeight'},
        track: ${axis === 'x' ? '[b.x, b.width]' : '[b.y, b.height]'},
        thumb: ${axis === 'x' ? '[t.x, t.width]' : '[t.y, t.height]'},
        centre: [t.x + t.width / 2, t.y + t.height / 2],
        middle: [r.x + r.width / 2, r.y + r.height / 2],
        place: [t.x - r.x, t.y - r.y, t.width, t.height],
        pageY: scrollY, roomBelow: page.scrollHeight - innerHeight - scrollY,
        focused: document.activeElement === e,
      };
    })()`);
    // Waits until the thumb stands for the offset and `done` holds.
    const until = async (step, done = () => true) => {
      let now;
      for (let tries = 0; tries < 200; tries++) {
        now = await read();
        if (now) {
          const [at, length] = now.thumb;
          const stands = now.track[0] + 1 + (now.track[1] - length - 2) * now.offset / now.max;
          if ((now.max === undefined || Math.abs(at - stands) < 1) && done(now)) return now;
        }
        await delay(10);
      }
      assert.fail(`${context} ${step} ${JSON.stringify(now)}`);
    };
    const record = (step, now) => { places[`${id} ${step}`] = now.place; };
    const moved = (point, by) => point.map((value, axis_) => axis_ === i ? value + by : value);

    // Scrolls the area to its start or its end.
    const jump = async end => {
      if (!canvas) {
        const to = axis => end ? axis : '0';
        await evaluate(cdp, `${viewport}.scrollTo(${axis === 'x' ? to('1e5') : 0}, ${axis === 'y' ? to('1e5') : 0})`);
        return;
      }
      // A wheel at the edge would move the page.
      const now = await until('jump');
      if (now.offset === (end ? canvasMax : 0)) return;
      const by = end ? 1e5 : -1e5;
      await scroll(now.middle, axis === 'x' ? by : 0, axis === 'y' ? by : 0);
      await until('jumped', next => next.offset !== now.offset);
    };

    let box;
    if (canvas) {
      canvasMax = undefined;
      box = await until('start');
      await evaluate(cdp, `scrollBy(0, ${box.middle[1]} - innerHeight / 2)`);
      await jump(true);
      canvasMax = (await until('end', now => now.offset > 0)).offset;
      await jump(false);
    } else {
      await evaluate(cdp, `(() => {const e = ${viewport}; e.scrollTo(0, 0); e.scrollIntoView({block: 'center'}); e.focus({preventScroll: true});})()`);
    }
    box = await until('start', now => now.offset === 0);
    assert.ok(box.max > 100 && box.focused, `${context} overflows and has the focus`);

    // Selected text must survive the press and the drag.
    const selection = () => evaluate(cdp, 'getSelection().toString()');
    await evaluate(cdp, `getSelection().selectAllChildren(${canvas
      ? "document.body.appendChild(Object.assign(document.createElement('span'), {textContent: 'selected'}))"
      : viewport})`);
    const selected = await selection();
    assert.notEqual(selected, '', `${context} a selection`);
    const press = moved(box.centre, box.track[0] + box.track[1] * 0.6 - box.centre[i]);
    await mouse('mousePressed', press, 1);
    box = await until('press on the track', now => Math.abs(now.centre[i] - press[i]) <= 1.5);
    // The reference lets the press take the focus; ours keeps it.
    if (path !== 'viewer-reference/index.html') assert.ok(box.focused, `${context} the press keeps the focus`);
    record('press', box);

    let from = box.thumb[0];
    await mouse('mouseMoved', moved(press, 20), 1);
    box = await until('drag on', now => Math.abs(now.thumb[0] - from - 20) <= 1);
    record('drag on', box);
    await mouse('mouseReleased', moved(press, 20), 0);
    assert.equal(await selection(), selected, `${context} the selection stays`);

    const grip = box.centre;
    const offset = box.offset;
    from = box.thumb[0];
    await mouse('mousePressed', grip, 1);
    assert.equal((await until('press on the thumb')).offset, offset, `${context} a press on the thumb`);
    await mouse('mouseMoved', moved(grip, -30), 1);
    box = await until('drag the thumb', now => Math.abs(now.thumb[0] - from + 30) <= 1);
    record('drag', box);
    await mouse('mouseReleased', moved(grip, -30), 0);

    let {offset: before, pageY} = box;
    await scroll(box.centre, axis === 'x' ? -40 : 0, axis === 'y' ? -40 : 0);
    box = await until('wheel', now => Math.abs(now.offset - before + 40) <= 1);
    assert.equal(box.pageY, pageY, `${context} the wheel leaves the page`);
    record('wheel', box);

    // At an edge, or across the bar's axis, the wheel scrolls the page.
    const forward = box.roomBelow > 0;
    await jump(forward);
    box = await until('edge', now => now.offset === (forward ? now.max : 0));
    const by = forward ? 40 : -40;
    pageY = box.pageY;
    if (axis === 'x') {
      await evaluate(cdp, "delete window.barWheel; addEventListener('wheel', e => window.barWheel = e.defaultPrevented, {once: true, passive: true})");
      await scroll(box.centre, by, 0);
      for (let tries = 0; tries < 200 && await evaluate(cdp, 'window.barWheel === undefined'); tries++) await delay(10);
      assert.equal(await evaluate(cdp, 'window.barWheel'), false, `${context} the wheel at the edge is left alone`);
    }
    await scroll(box.centre, 0, by);
    await until('wheel to the page', now => (now.pageY - pageY) * by > 0);

    async function verifyPan() {
      // A finger on the content pans it and clicks nothing. The browser keeps
      // the first pixels of a finger, so the second move is compared.
      if (!canvas) await evaluate(cdp, `${viewport}.scrollIntoView({block: 'center'})`);
      await jump(false);
      box = await until('pan start', now => now.offset === 0);
      await evaluate(cdp, "window.clicks = 0; addEventListener('click', () => window.clicks++, true)");
      const [x, y] = box.middle;
      pageY = box.pageY;
      const startY = pageY;
      await touch('touchStart', [x, y]);
      await touch('touchMove', [x, y - 30]);
      let last, same = 0;
      box = await until('pan', now => {
        same = now.offset === last ? same + 1 : 0;
        last = now.offset;
        return now.offset > 0 && same >= 5;
      });
      const first = box.offset;
      await touch('touchMove', [x, y - 60]);
      box = await until('pan on', now => Math.abs(now.offset - first - 30) <= 1);
      assert.equal(box.pageY, pageY, `${context} a pan leaves the page`);
      await touch('touchEnd');
      assert.equal(await evaluate(cdp, 'window.clicks'), 0, `${context} a pan clicks nothing`);
      if (id !== 'demo') return;

      // At an edge the finger scrolls the page. The canvas page keeps every
      // finger for itself, so its default is put back for this step.
      const touchAction = value => canvas
        && evaluate(cdp, `document.querySelector('canvas').style.touchAction = '${value}'`);
      await touchAction('auto');
      const forward = box.roomBelow > 0;
      await jump(forward);
      box = await until('pan edge', now => now.offset === (forward ? now.max : 0));
      const by = forward ? -120 : 120;
      const [edgeX, edgeY] = box.middle;
      pageY = box.pageY;
      await touch('touchStart', [edgeX, edgeY]);
      await touch('touchMove', [edgeX, edgeY + by / 2]);
      await touch('touchMove', [edgeX, edgeY + by]);
      await until('pan to the page', now => (now.pageY - pageY) * by < 0 && now.offset === box.offset);
      // A cancelled finger flings nothing.
      await touch('touchCancel');
      await touchAction('');
      // The next steps find the area where it was.
      await evaluate(cdp, `scrollTo(scrollX, ${startY})`);
    }

    if (id === 'demo') {
      await jump(false);
      box = await until('touch start', now => now.offset === 0);
      from = box.thumb[0];
      pageY = box.pageY;
      await touch('touchStart', box.centre);
      await touch('touchMove', moved(box.centre, 40));
      box = await until('touch drag', now => Math.abs(now.thumb[0] - from - 40) <= 1);
      assert.equal(box.pageY, pageY, `${context} a touch drag leaves the page`);
      record('touch', box);
      await touch('touchEnd');
    }
    // Last, as it moves the page. The reference page pans as the other DOM
    // page: the browser does it.
    if (axis === 'y' && path !== 'viewer-reference/index.html') await verifyPan();
  }

  barsMs += performance.now() - started;
  if (path !== 'webgpu.html') return;
  const reference = thumbs['viewer-reference/index.html'];
  for (const [own, places] of Object.entries(thumbs)) {
    for (const [step, place] of Object.entries(reference)) {
      const [, id, name] = step.match(/^(\S+) (.*)$/);
      const short = own !== 'viewer-reference/index.html' && AFTER_PRESS.includes(name) ? REFERENCE_SHORT : 0;
      const along = id === 'horizontal-demo' ? 0 : 1;
      const expected = place.map((value, n) => n === along ? value + short : value);
      assert.ok(expected.every((value, n) => Math.abs(value - places[step][n]) <= 1),
        `${own} ${step}: the thumb is ${places[step]} not ${expected}`);
    }
  }
  console.log(`Bar input: ${Object.keys(reference).length} thumb places agree on ${Object.keys(thumbs).length} pages, ${(barsMs / 1000).toFixed(1)} s`);
  if (process.env.SCROLL_AREA_PLACES) console.log(JSON.stringify(thumbs));
}

// Right then Left on the focused horizontal example: the content goes away
// from its start and comes back.
async function verifyArrows(cdp, path) {
  const started = performance.now();
  const canvas = !(path in viewports);
  const viewport = canvas ? null : `document.querySelector(${JSON.stringify(viewports[path]('horizontal-demo'))})`;
  const offsets = () => evaluate(cdp, canvas
    ? `import('./pkg-canvas/shadcn_parity.js').then(m => {
        const areas = JSON.parse(m.debug_example_controls()).filter(part => part.kind === 'scroll-area');
        const by = example => areas.find(part => part.example === example);
        return [by('horizontal-demo').offsetX, by('demo').offset, by('rtl').offset].map(Number);
      })`
    : `[${viewport}.scrollLeft, 0, 0]`, {awaitPromise: true});
  const press = async key => {
    // The page scrolls smoothly, and a key sent meanwhile is lost.
    if (!canvas) {
      await evaluate(cdp, `window.arrowEnded = false; ${viewport}.addEventListener('scrollend', () => window.arrowEnded = true, {once: true})`);
    }
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {type, key, code: key, windowsVirtualKeyCode: codes[key]});
    }
  };
  // The offset, once the scroll has ended and it is as `done` says.
  const until = async (step, done) => {
    let now;
    for (let tries = 0; tries < 200; tries++) {
      const ended = canvas || await evaluate(cdp, 'window.arrowEnded');
      now = await offsets();
      if (ended && done(now[0])) {
        assert.deepEqual(now.slice(1), [0, 0], `${path} ${step}: another area moved`);
        return now[0];
      }
      await delay(10);
    }
    assert.fail(`${path} ${step} ${now}`);
  };
  if (canvas) {
    // The second Tab stop.
    await press('Tab');
    await press('Tab');
  } else {
    await evaluate(cdp, `${viewport}.focus()`);
  }
  await press('ArrowRight');
  const right = await until('ArrowRight', offset => offset > 0);
  await press('ArrowLeft');
  await until('ArrowLeft', offset => offset === 0);
  console.log(`Arrows: ${path} ${right} px and back, ${((performance.now() - started) / 1000).toFixed(1)} s`);
}

// With forced colours the browser replaces fills: the thumb must still be seen.
async function verifyForcedColors(cdp) {
  const selector = JSON.stringify(viewports['mikui.html']('demo'));
  await cdp.send('Emulation.setEmulatedMedia', {features: [{name: 'forced-colors', value: 'active'}]});
  try {
    await delay(300);
    // The middle of the thumb, and the area beside the track on the same row.
    const points = await evaluate(cdp, `(() => {
      const e = document.querySelector(${selector});
      e.scrollIntoView({block: 'center'});
      const bar = e.parentElement.querySelector('[data-slot=scroll-area-scrollbar]');
      const track = bar.getBoundingClientRect(), thumb = bar.firstElementChild.getBoundingClientRect();
      const y = thumb.y + thumb.height / 2;
      return [[thumb.x + thumb.width / 2, y], [track.x - 3, y]];
    })()`);
    await delay(100);
    const {data} = await cdp.send('Page.captureScreenshot', {format: 'png'});
    const [thumb, beside] = await evaluate(cdp, `(async () => {
      const image = new Image();
      image.src = 'data:image/png;base64,${data}';
      await image.decode();
      const canvas = document.createElement('canvas');
      canvas.width = image.width;
      canvas.height = image.height;
      const context = canvas.getContext('2d');
      context.drawImage(image, 0, 0);
      return ${JSON.stringify(points)}.map(([x, y]) => [...context.getImageData(x, y, 1, 1).data.slice(0, 3)]);
    })()`, {awaitPromise: true});
    assert.ok(thumb.some((value, n) => Math.abs(value - beside[n]) > 100),
      `forced colours: the thumb is ${thumb}, beside it ${beside}`);
    console.log(`Forced colours: the thumb is ${thumb}, beside it ${beside}`);
  } finally {
    await cdp.send('Emulation.setEmulatedMedia', {features: []});
  }
}

async function verifyDom(cdp, path, width, theme) {
  const context = `${path} ${width}px ${theme}`;
  const {wheel, key} = await input(cdp);
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 1200, deviceScaleFactor: 1, mobile: false});
  await delay(250);
  assert.equal(await evaluate(cdp, "!!document.querySelector('html.dark, body.dark')"), theme === 'dark', context);
  assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth <= document.documentElement.clientWidth'), true, context);
  for (const [id, axis] of [['demo', 'y'], ['horizontal-demo', 'x'], ['rtl', 'y']]) {
    const selector = JSON.stringify(viewports[path](id));
    const measure = () => evaluate(cdp, `(() => {
      const e = document.querySelector(${selector});
      e.scrollIntoView({block: 'center'});
      const b = e.getBoundingClientRect();
      return {x: b.x + b.width / 2, y: b.y + b.height / 2, top: e.scrollTop, left: e.scrollLeft,
        overY: e.scrollHeight - e.clientHeight, overX: e.scrollWidth - e.clientWidth,
        focused: document.activeElement === e};
    })()`);
    const offset = box => Math.abs(axis === 'y' ? box.top : box.left);
    let box = await measure();
    assert.ok((axis === 'y' ? box.overY : box.overX) > 100, `${context} ${id} overflows`);
    await wheel(box.x, box.y, axis === 'x' ? 100 : 0, axis === 'y' ? 100 : 0);
    box = await measure();
    assert.ok(offset(box) > 50, `${context} ${id} wheel ${offset(box)}`);
    await evaluate(cdp, `(() => {const e = document.querySelector(${selector}); e.scrollTo(0, 0); e.focus();})()`);
    assert.equal((await measure()).focused, true, `${context} ${id} focus`);
    await key(axis === 'y' ? 'PageDown' : 'ArrowRight');
    assert.ok(offset(await measure()) > 0, `${context} ${id} keyboard`);
  }
  // Neither depends on the width or the theme.
  if (width === 320 && theme === 'light') {
    if (path === 'mikui.html') await verifyForcedColors(cdp);
    await verifyBars(cdp, path);
  }
}

async function verifyCanvas(cdp, width, theme) {
  const context = `webgpu ${width}px ${theme}`;
  const {wheel, key} = await input(cdp);
  const probe = name => evaluate(cdp, `import('./pkg-canvas/shadcn_parity.js').then(m => String(m.${name}()))`, {awaitPromise: true});
  const area = async example => JSON.parse(await probe('debug_example_controls'))
    .find(part => part.kind === 'scroll-area' && part.example === example);
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: 1200, deviceScaleFactor: 1, mobile: false});
  await delay(350);
  await wheel(width / 2, 172, 0, 100);
  assert.equal((await area('demo')).offset, 100, context + ' vertical wheel');
  await wheel(width / 2, 560, 100, 0);
  const x = (await area('horizontal-demo')).offsetX;
  assert.notEqual(x, null, context + ' horizontal wheel: the canvas states no x offset');
  assert.equal(x, 100, context + ' horizontal wheel');
  await wheel(width / 2, 1040, 0, 100);
  assert.equal((await area('rtl')).offset, 100, context + ' RTL wheel');
  await key('Tab');
  assert.equal(await probe('debug_focused_control'), 'ScrollArea', context + ' focus');
  // The focused area is the first one.
  const focused = async () => Number((await area('demo')).offset);
  const before = await focused();
  await key('PageDown');
  assert.ok(await focused() > before, context + ' PageDown scrolls the focused area');
}

try {
  for (const width of [320, 840]) {
    for (const theme of ['light', 'dark']) {
      for (const path of Object.keys(viewports)) {
        await withPage(`${origin}/${path}?component=scroll-area&theme=${theme}`, async cdp => {
          await delay(300);
          await verifyDom(cdp, path, width, theme);
        });
      }
      await withPage(`${origin}/webgpu.html?component=scroll-area&theme=${theme}`, async cdp => {
        await verifyCanvas(cdp, width, theme);
      });
      if (width === 320 && theme === 'light') {
        for (const path of [...Object.keys(viewports), 'webgpu.html']) {
          await withPage(`${origin}/${path}?component=scroll-area&theme=${theme}`, async cdp => {
            await delay(300);
            await verifyArrows(cdp, path);
          });
        }
        // A new page: nothing has the focus there.
        await withPage(`${origin}/webgpu.html?component=scroll-area&theme=${theme}`, async cdp => {
          await verifyBars(cdp, 'webgpu.html');
        });
      }
    }
  }
  for (const [lang, heading] of [['en', 'Tags'], ['he', 'תגיות'], ['ar', 'العلامات']]) {
    for (const path of Object.keys(viewports)) {
      // The reference picker keeps its own state and starts in Arabic.
      if (path !== 'mikui.html' && lang !== 'ar') continue;
      await withPage(`${origin}/${path}?component=scroll-area&lang=${lang}`, async cdp => {
        await delay(300);
        assert.ok((await evaluate(cdp, 'document.body.textContent')).includes(heading), path + ' ' + lang);
      });
    }
  }
  console.log('Verified Scroll Area');
} finally {
  closeServer();
}
