// A Button inside a Field, a Button Group and an Input Group (the `data-mix`
// specimens), at rest, hover and keyboard focus. The reference's pane is read in
// the same run; the DOM and the canvas should show the same pixels around each
// Button and each Input Group, and the same label colour. No script runs
// `verifyMix` yet: differences remain.
import { setTimeout as delay } from 'node:timers/promises';
import { CANVAS_API, CANVAS_STILL } from './canvas-paint.mjs';
import { evaluate, port, withPage } from './measure-input-text.mjs';

const origin = `http://127.0.0.1:${port}`;
// Each channel of 255: translucent paints round differently on the canvas.
const PIXEL = 2;
// Device pixels per CSS pixel. The canvas does not snap a box to whole pixels,
// so at 1 a border between two of them is neither colour.
const SCALE = 4;
const PANES = {
  reference: query => `viewer-reference/index.html?component=button-specimens${query}`,
  dom: query => `mikui.html?component=button-specimens${query}`,
  webgpu: query => `webgpu.html?component=button-specimens&specimens=data-mix${query}`,
};

// Runs in the page. A colour as sRGB bytes and alpha.
const rgba = `value => {
  const context = new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true });
  context.fillStyle = value;
  context.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = context.getImageData(0, 0, 1, 1).data;
  return [r, g, b, a / 255];
}`;
const settled = `(async () => {
  const frame = () => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
  await frame();
  for (let i = 0; i < 100; i++) {
    const running = document.getAnimations().filter(a => a instanceof CSSTransition);
    if (!running.length) return;
    for (const a of running) a.finish();
    await frame();
  }
  throw new Error('the transitions never stopped');
})()`;

const move = (cdp, x, y) => cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
async function press(cdp, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', { type, key, code: key === 'Shift' ? 'ShiftLeft' : key, windowsVirtualKeyCode });
  }
}

// A pane answers for the specimen `at`: its Buttons' boxes and label colours,
// and an Input Group's box. `focus` says whether the keyboard got there.
function domPane(cdp) {
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const specimen = at => `document.querySelectorAll('[data-mix]')[${at}]`;
  return {
    async look(at) {
      await read(`(document.activeElement?.blur(), ${specimen(at)}.scrollIntoView({ block: 'center' }))`);
      await move(cdp, 0, 0);
      await read(settled);
      return read(`(() => {
        const colour = ${rgba};
        const box = element => { const { x, y, width, height } = element.getBoundingClientRect(); return [x, y, width, height]; };
        const own = ${specimen(at)};
        const group = own.querySelector('[data-slot=input-group]');
        return { group: group && box(group), buttons: [...own.querySelectorAll('button')].map(button => {
          const style = getComputedStyle(button);
          const [r, g, b, a] = colour(style.color);
          return { box: box(button), disabled: button.disabled, label: [r, g, b, a * Number(style.opacity)] };
        }) };
      })()`);
    },
    async hover(at, j, [x, y, width, height]) {
      await move(cdp, x + width / 2, y + height / 2);
      await read(settled);
    },
    async focus(at, j) {
      await move(cdp, 0, 0);
      // After a key, a focus from the script is a visible one.
      await press(cdp, 'Shift', 16);
      const got = await read(`(() => {
        const button = ${specimen(at)}.querySelectorAll('button')[${j}];
        document.activeElement?.blur();
        button.focus({ preventScroll: true, focusVisible: true });
        return document.activeElement === button && button.matches(':focus-visible');
      })()`);
      await read(settled);
      return got;
    },
  };
}

// The canvas reports its Buttons in the specimens' order, split as `counts` says.
function canvasPane(cdp, counts) {
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const still = () => read(CANVAS_STILL);
  const state = async () => {
    await still();
    return read(`(async () => {
      const api = ${CANVAS_API};
      const at = document.querySelector('canvas').getBoundingClientRect();
      return { x: at.x, y: at.y, buttons: JSON.parse(api.debug_buttons()), texts: JSON.parse(api.debug_texts()) };
    })()`);
  };
  const first = at => counts.slice(0, at).reduce((a, b) => a + b, 0);
  return {
    async look(at) {
      await move(cdp, 0, 0);
      const { x, y, buttons, texts } = await state();
      const total = counts.reduce((a, b) => a + b, 0);
      if (buttons.length !== total) throw new Error(`the canvas shows ${buttons.length} Buttons for ${total}`);
      return { group: null, buttons: buttons.slice(first(at), first(at) + counts[at]).map(button => {
        const [left, top, width, height] = button.box;
        const [text] = texts.filter(t => t.text === 'Button' && t.x + t.width / 2 > left && t.x + t.width / 2 < left + width
          && t.y + t.height / 2 > top && t.y + t.height / 2 < top + height);
        return {
          box: [x + left, y + top, width, height],
          disabled: button.disabled,
          label: text ? [...text.color.slice(0, 3).map(v => Math.round(v * 255)), (text.layers ?? []).reduce((all, layer) => all * layer.opacity, text.color[3] * text.opacity)] : null,
        };
      }) };
    },
    async hover(at, j, [x, y, width, height]) {
      await move(cdp, x + width / 2, y + height / 2);
      await still();
    },
    async focus(at, j) {
      await move(cdp, 0, 0);
      // The states are taken in order, so the next one is ahead.
      for (let i = 0; i < 40; i++) {
        if ((await state()).buttons[first(at) + j].focused) return true;
        await press(cdp, 'Tab', 9);
      }
      return false;
    },
  };
}

// The pixel of each point, from one screenshot around them.
async function pixels(cdp, points) {
  const xs = points.map(point => point[0]), ys = points.map(point => point[1]);
  const [x, y] = [Math.floor(Math.min(...xs)), Math.floor(Math.min(...ys))];
  const clip = { x, y, width: Math.ceil(Math.max(...xs)) - x + 1, height: Math.ceil(Math.max(...ys)) - y + 1, scale: 1 };
  const scroll = await evaluate(cdp, `[scrollX, scrollY]`);
  const { data } = await cdp.send('Page.captureScreenshot', { clip: { ...clip, x: x + scroll[0], y: y + scroll[1] } });
  return evaluate(cdp, `(async () => {
    const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
    const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
    context.drawImage(bitmap, 0, 0);
    const at = (v, from) => Math.floor((v - from) * ${SCALE});
    return ${JSON.stringify(points)}.map(([px, py]) => [...context.getImageData(at(px, ${x}), at(py, ${y}), 1, 1).data.slice(0, 3)]);
  })()`, { awaitPromise: true });
}

// Points on and around a box, as offsets from it. None of them is on a label.
const around = ([, , width, height]) => {
  const [cx, cy] = [width / 2, height / 2];
  return {
    fill: [3.5, cy],
    'left border': [0.5, cy], 'right border': [width - 0.5, cy], 'top border': [cx, 0.5], 'bottom border': [cx, height - 0.5],
    'left edge': [-0.5, cy], 'right edge': [width + 0.5, cy],
    'left ring': [-1.5, cy], 'right ring': [width + 1.5, cy], 'ring above': [cx, -1.5], 'ring below': [cx, height + 1.5],
  };
};

// The points of a specimen, each from the box of its first Button: every
// Button's own, and an Input Group's, whose place only the reference gives.
function plan({ buttons, group }) {
  const points = buttons.flatMap(({ box }, j) => Object.entries(around(box))
    .map(([name, [x, y]]) => ({ name: `Button ${j} ${name}`, button: j, x, y })));
  if (group) {
    const [left, top] = [group[0] - buttons[0].box[0], group[1] - buttons[0].box[1]];
    const [, , width, height] = group;
    const spots = {
      'left border': [0.5, height / 2], 'right border': [width - 0.5, height / 2], 'top border': [40.5, 0.5], 'bottom border': [40.5, height - 0.5],
      'left ring': [-1.5, height / 2], 'right ring': [width + 1.5, height / 2], 'ring above': [40.5, -1.5], 'ring below': [40.5, height + 1.5],
    };
    for (const [name, [x, y]] of Object.entries(spots)) points.push({ name: `group ${name}`, button: 0, x: left + x, y: top + y });
  }
  return points;
}

// Every state of every specimen in one pane. `plans` comes from the reference.
async function readPane(cdp, pane, count, plans) {
  const found = [], own = [];
  for (let at = 0; at < count; at++) {
    const rest = await pane.look(at);
    own.push(plans?.[at] ?? plan(rest));
    const take = async (state, j) => {
      const now = rest;
      const points = own[at].map(({ button, x, y }) => [now.buttons[button].box[0] + x, now.buttons[button].box[1] + y]);
      return { state, j, pixels: await pixels(cdp, points) };
    };
    const states = [await take('rest')];
    for (let j = 0; j < rest.buttons.length; j++) {
      await pane.hover(at, j, rest.buttons[j].box);
      states.push(await take('hover', j));
      if (await pane.focus(at, j)) states.push(await take('focus', j));
    }
    found.push({ buttons: rest.buttons, states });
  }
  return { found, plans: own };
}

async function open(url, pane, then) {
  let result;
  await withPage(`${origin}/${url}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 720, height: 1000, deviceScaleFactor: SCALE, mobile: false });
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    // The canvas takes the pixel ratio when it loads.
    await cdp.send('Page.enable');
    await cdp.send('Page.reload');
    await delay(500);
    const ready = pane === 'webgpu' ? `document.documentElement.dataset.smoke === 'pass'` : `!!document.querySelector('[data-mix] button')`;
    for (const end = Date.now() + 90000; !(await evaluate(cdp, ready).catch(() => false)); await delay(100)) {
      if (Date.now() > end) throw new Error(`${url}: not ready`);
    }
    await evaluate(cdp, `document.fonts.ready.then(() => new Promise(done => setTimeout(done, 500)))`, { awaitPromise: true });
    result = await then(cdp);
  }, { coldStart: true });
  return result;
}

// Adds what differs to `faults`; returns the number of values compared.
function compare(at, names, reference, ours, faults) {
  let compared = 0;
  reference.found.forEach((theirs, s) => {
    const found = ours.found[s];
    const here = `${at} ${names[s]}`;
    theirs.buttons.forEach((button, j) => {
      const mine = found.buttons[j];
      if (!mine) return faults.push(`${here} Button ${j}: missing`);
      compared += 3;
      const size = box => box.slice(2).map(v => v.toFixed(1)).join('x');
      if (size(button.box) !== size(mine.box)) faults.push(`${here} Button ${j} size: ${size(button.box)} expected, ${size(mine.box)}`);
      if (button.disabled !== mine.disabled) faults.push(`${here} Button ${j} disabled: ${button.disabled} expected`);
      const same = mine.label && button.label.every((v, i) => Math.abs(v - mine.label[i]) <= (i < 3 ? 1 : 0.01));
      if (!same) faults.push(`${here} Button ${j} label colour: ${button.label} expected, ${mine.label}`);
    });
    for (const state of theirs.states) {
      const name = `${here} ${state.state}${state.j === undefined ? '' : ` ${state.j}`}`;
      const mine = found.states.find(other => other.state === state.state && other.j === state.j);
      if (!mine) {
        faults.push(`${name}: not reached`);
        continue;
      }
      state.pixels.forEach((pixel, p) => {
        compared++;
        if (pixel.some((v, i) => Math.abs(v - mine.pixels[p][i]) > PIXEL)) {
          faults.push(`${name}: ${reference.plans[s][p].name}: ${pixel} expected, ${mine.pixels[p]}`);
        }
      });
    }
    if (found.states.length !== theirs.states.length) faults.push(`${here}: ${found.states.length} states for ${theirs.states.length}`);
  });
  return compared;
}

export async function verifyMix(faults) {
  let compared = 0;
  for (const theme of ['light', 'dark']) {
    for (const lang of ['en', 'ar']) {
      const query = `&theme=${theme}&lang=${lang}`;
      const { names, counts, ...reference } = await open(PANES.reference(query), 'reference', async cdp => {
        const [names, counts] = await evaluate(cdp, `[...document.querySelectorAll('[data-mix]')].reduce((all, own) => {
          all[0].push(own.dataset.mix + ' ' + own.dataset.mixVariant);
          all[1].push(own.querySelectorAll('button').length);
          return all;
        }, [[], []])`);
        if (!names.length) throw new Error('no mix specimen on the reference');
        return { names, counts, ...await readPane(cdp, domPane(cdp), names.length) };
      });
      // Both of ours at once: three browsers at most.
      const [dom, webgpu] = await Promise.all(['dom', 'webgpu'].map(pane => open(PANES[pane](query), pane,
        cdp => readPane(cdp, pane === 'dom' ? domPane(cdp) : canvasPane(cdp, counts), names.length, reference.plans))));
      for (const [pane, ours] of [['dom', dom], ['webgpu', webgpu]]) {
        compared += compare(`${theme} ${lang} ${pane}`, names, reference, ours, faults);
      }
    }
  }
  return compared;
}
