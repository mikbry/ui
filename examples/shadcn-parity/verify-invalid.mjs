// The invalid Switch and Select examples of the viewer's own pages, with their
// own themes and inside their Field, against the reference pane.
//
//   node verify-invalid.mjs [edges] [colours] [ink] [light|dark]
//
// No part runs all three. A theme limits `ink` alone to it; the other parts
// always compare both.
//
// Needs Chrome and a build (./build.sh). In light and dark, at one and two
// device pixels to a CSS pixel, on a screen of that scale:
//
// - edges: the pixels across the ring and the border in the middle of each side,
//   within one step of 255, as `measured/verify-canvas.mjs` allows a pixel;
// - colours: of every text, also after an item is chosen, within one step;
// - ink: of each line of text on the canvas, no further from the reference's
//   than the direct canvas's same line is, which blends as a browser does, plus
//   one step of 255 on each of the line's partly covered pixels.
import {setTimeout as delay} from 'node:timers/promises';
import {CANVAS_API, CANVAS_BACKDROP, trackMessagePaint} from './canvas-paint.mjs';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';
import {steps} from './measured/verify-canvas.mjs';

const origin = `http://127.0.0.1:${port}`;
const PANES = {
  reference: 'viewer-reference/index.html?', dom: 'mikui.html?',
  webgpu: 'webgpu.html?', direct: 'webgpu.html?canvasRenderMode=direct&',
};
const CONTROL = {select: '[data-slot=select-trigger]', switch: '[role=switch]'};
// The sides of a switch are arcs.
const STRAIGHT = {select: ['top', 'bottom', 'left', 'right'], switch: ['top', 'bottom']};
const PIXEL = 1;
// The ring and, inside it, the border, in CSS pixels.
const RING = 3, BORDER = 1;
const KINDS = ['edges', 'colours', 'ink'];
const THEMES = ['light', 'dark'];
const args = process.argv.slice(2);
const unknown = args.find(arg => !KINDS.includes(arg) && !THEMES.includes(arg));
if (unknown) throw new Error(`unknown argument ${unknown}: ${[...KINDS, ...THEMES].join(', ')}`);
const parts = args.filter(arg => KINDS.includes(arg));
const kinds = new Set(parts.length ? parts : KINDS);
const chosen = args.filter(arg => THEMES.includes(arg));
const inkThemes = chosen.length ? chosen : THEMES;
if (chosen.length && !kinds.has('ink')) throw new Error('a theme limits `ink` only');

// Runs in the page: the pixels of a PNG.
async function decode(data) {
  const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob());
  const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
  context.drawImage(bitmap, 0, 0);
  const {width, height, data: pixels} = context.getImageData(0, 0, bitmap.width, bitmap.height);
  return {width, height, data: [...pixels]};
}

// Runs in a DOM page.
function domState(control) {
  const root = document.querySelector('.sample-id-invalid, [data-example=invalid]');
  const box = element => {
    const {x, y, width, height} = element.getBoundingClientRect();
    return {x, y, width, height};
  };
  const context = new OffscreenCanvas(1, 1).getContext('2d', {willReadFrequently: true});
  const bytes = color => {
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
    return [...context.getImageData(0, 0, 1, 1).data];
  };
  for (const a of document.getAnimations()) if (a instanceof CSSTransition) a.finish();
  const trigger = root.querySelector(control);
  // Not the hidden list's items.
  const texts = [...root.querySelectorAll('*')].filter(element => !element.closest('[role=listbox], select')
    && !element.querySelector('*:not(br)') && element.textContent.trim() && element.getClientRects().length
    && element.textContent.trim() !== '▼')
    .map(element => ({text: element.textContent.trim(), color: bytes(getComputedStyle(element).color), ...box(element)}));
  return {box: box(trigger), texts};
}

// Runs in the canvas page.
async function canvasState(api, component) {
  const frame = document.querySelector('canvas').getBoundingClientRect();
  const control = JSON.parse(api.debug_example_controls())
    .find(c => c.example === 'invalid' && c.kind === (component === 'select' ? 'select' : 'toggle'));
  const box = {x: control.x + frame.x, y: control.y + frame.y, width: control.width, height: control.height};
  const texts = JSON.parse(api.debug_texts()).map(t => ({
    text: t.text, color: t.color.map(v => Math.round(v * 255)),
    x: t.x + frame.x, y: t.y + frame.y, width: t.width, height: t.height,
  }));
  return {box, texts};
}

async function open(pane, component, theme, scale, run) {
  const url = `${origin}/${PANES[pane]}component=${component}&theme=${theme}`;
  const canvas = pane === 'webgpu' || pane === 'direct';
  await withPage(url, async cdp => {
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    await cdp.send('Emulation.setDeviceMetricsOverride', {width: 840, height: 2600, deviceScaleFactor: scale, mobile: false});
    await cdp.send('Emulation.setFocusEmulationEnabled', {enabled: true});
    if (canvas) {
      await cdp.send('Page.enable');
      await cdp.send('Page.addScriptToEvaluateOnNewDocument',
        {source: `if (navigator.gpu) { ${CANVAS_BACKDROP}; (${trackMessagePaint})(); }`});
      const previous = await read('performance.timeOrigin');
      await cdp.send('Page.reload');
      for (const end = Date.now() + 60000; ; await delay(100)) {
        try {
          if (await read(`performance.timeOrigin !== ${previous} && document.documentElement.dataset.smoke === 'pass'`)) break;
        } catch {} // The page is being replaced.
        if (Date.now() > end) throw new Error(`${url}: the canvas is not ready`);
      }
    }
    await delay(1000);
    const state = () => read(canvas
      ? `(async () => (${canvasState})(${CANVAS_API}, ${JSON.stringify(component)}))()`
      : `(${domState})(${JSON.stringify(CONTROL[component])})`);
    const shot = async clip => {
      if (canvas) {
        return read(`window.messagePaintDone().then(async () => {
          const image = await window.readMessagePaint(${clip.x}, ${clip.y}, ${clip.width}, ${clip.height});
          return {width: image.width, height: image.height, data: [...image.data]};
        })`);
      }
      const {data} = await cdp.send('Page.captureScreenshot', {captureBeyondViewport: true, clip: {...clip, scale: 1}});
      return read(`(${decode})(${JSON.stringify(data)})`);
    };
    const mouse = (type, at, extra) => cdp.send('Input.dispatchMouseEvent', {type, ...at, ...extra});
    const click = async at => {
      await mouse('mouseMoved', at);
      await Promise.all(['mousePressed', 'mouseReleased']
        .map(type => mouse(type, at, {button: 'left', clickCount: 1})));
      await delay(400);
    };
    const key = async (name, code) => {
      for (const type of ['keyDown', 'keyUp']) {
        await cdp.send('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: code,
          ...(name === 'Enter' && type === 'keyDown' && {text: '\r'})});
      }
      await delay(150);
    };
    await run({state, shot, click, key});
  }, {coldStart: true, scale});
}

// The region around the control that holds its ring.
const around = ({x, y, width, height}) => ({
  x: Math.floor(x) - 6, y: Math.floor(y) - 6, width: Math.ceil(width) + 12, height: Math.ceil(height) + 12,
});

// The pixels across one side, outermost first. The side is where a browser
// draws it: on the nearest device pixel.
function profile(image, clip, box, side, scale) {
  const at = v => Math.round(v * scale);
  const [left, top] = [at(box.x) - clip.x * scale, at(box.y) - clip.y * scale];
  const [right, bottom] = [at(box.x + box.width) - clip.x * scale, at(box.y + box.height) - clip.y * scale];
  // The middle of a side is straight: a thumb or a text is further in.
  const along = Math.round((left + right) / 2), across = Math.round((top + bottom) / 2);
  return Array.from({length: (RING + BORDER) * scale}, (_, i) => {
    const inward = i - RING * scale;
    const [x, y] = {
      top: [along, top + inward], bottom: [along, bottom - 1 - inward],
      left: [left + inward, across], right: [right - 1 - inward, across],
    }[side];
    const o = 4 * (y * image.width + x);
    return image.data.slice(o, o + 3);
  });
}

// The ink of a line: the coverage of its pixels, from the channel in which the
// text is furthest from what is behind it. `room` is the share of that ink which
// one step on every partly covered pixel makes.
function ink(image, clip, text, scale) {
  const [x0, y0] = [Math.round((text.x - clip.x) * scale), Math.round((text.y - clip.y) * scale)];
  const [x1, y1] = [Math.min(image.width, x0 + Math.round(text.width * scale)),
    Math.min(image.height, y0 + Math.round(text.height * scale))];
  const pixels = [];
  for (let y = y0; y < y1; y++) {
    for (let x = x0; x < x1; x++) pixels.push(image.data.slice(4 * (y * image.width + x), 4 * (y * image.width + x) + 3));
  }
  const counts = new Map();
  for (const pixel of pixels) counts.set(`${pixel}`, (counts.get(`${pixel}`) ?? 0) + 1);
  const behind = [...counts].sort((a, b) => b[1] - a[1])[0][0].split(',').map(Number);
  const distance = pixel => pixel.reduce((sum, v, i) => sum + Math.abs(v - behind[i]), 0);
  const inked = pixels.reduce((a, b) => distance(b) > distance(a) ? b : a);
  const channel = [0, 1, 2].sort((a, b) => Math.abs(inked[b] - behind[b]) - Math.abs(inked[a] - behind[a]))[0];
  const full = inked[channel] - behind[channel];
  const coverage = pixels.map(pixel => (pixel[channel] - behind[channel]) / full);
  const sum = coverage.reduce((a, b) => a + b, 0);
  const partly = coverage.filter(v => v !== 0 && v !== 1).length;
  return {sum: sum / scale ** 2, room: PIXEL * partly / Math.abs(full) / sum};
}

async function read(pane, component, theme, scale) {
  const found = {};
  await open(pane, component, theme, scale, async page => {
    const {box, texts} = await page.state();
    found.box = box;
    const clip = around(box);
    const image = await page.shot(clip);
    found.edges = Object.fromEntries(STRAIGHT[component]
      .map(side => [side, profile(image, clip, box, side, scale)]));
    // The label, the control's own text and the message or description.
    const near = texts.filter(t => Math.abs(t.y + t.height / 2 - (box.y + box.height / 2)) < 60);
    found.texts = near;
    const column = {x: Math.floor(Math.min(...near.map(t => t.x))), y: Math.floor(Math.min(...near.map(t => t.y)))};
    column.width = Math.ceil(Math.max(...near.map(t => t.x + Math.min(t.width, 360)))) - column.x;
    column.height = Math.ceil(Math.max(...near.map(t => t.y + t.height))) - column.y;
    const painted = await page.shot(column);
    found.ink = near.map(text => ink(painted, column, {...text, width: Math.min(text.width, 150)}, scale));
    if (component === 'select') {
      await page.click({x: box.x + 20, y: box.y + box.height / 2});
      await page.key('ArrowDown', 40);
      await page.key('ArrowDown', 40);
      await page.key('Enter', 13);
      await delay(600);
      const after = (await page.state()).texts
        .filter(t => Math.abs(t.y + t.height / 2 - (box.y + box.height / 2)) < 60);
      found.chosen = after;
    }
  });
  return found;
}

const differences = [];
let compared = 0;
try {
  for (const component of ['select', 'switch']) {
    for (const theme of THEMES) {
      const inked = kinds.has('ink') && inkThemes.includes(theme);
      for (const scale of [1, 2]) {
        const panes = {};
        for (const pane of Object.keys(PANES)) panes[pane] = await read(pane, component, theme, scale);
        const {reference} = panes;
        const at = (pane, what) => `${component} ${theme} ${scale}x ${pane}: ${what}`;
        const share = (pane, i) => panes[pane].ink[i].sum / reference.ink[i].sum;
        for (const pane of ['dom', 'webgpu', 'direct']) {
          const ours = panes[pane];
          for (const [side, want] of kinds.has('edges') ? Object.entries(reference.edges) : []) {
            compared++;
            // One step of the linear target near black is several of 255.
            const wrong = want.flatMap((color, i) => color.every((v, c) => Math.abs(v - ours.edges[side][i][c]) <= PIXEL)
              || (pane === 'webgpu' && steps(color.map(v => v / 255), ours.edges[side][i].map(v => v / 255)) <= 0.5)
              ? [] : [i]);
            if (wrong.length) {
              differences.push(at(pane, `${side} edge: ${wrong.map(i => `pixel ${i} is ${ours.edges[side][i]}, reference ${want[i]}`).join('; ')}`));
            }
          }
          for (const [state, list] of kinds.has('colours') ? [['', 'texts'], [' after a choice', 'chosen']] : []) {
            for (const want of reference[list] ?? []) {
              const found = ours[list].find(t => t.text === want.text && Math.abs(t.y - want.y) < 8);
              compared++;
              if (!found) differences.push(at(pane, `no text "${want.text}"${state}`));
              else if (want.color.some((v, i) => Math.abs(v - found.color[i]) > PIXEL)) {
                differences.push(at(pane, `"${want.text}"${state} is ${found.color}, reference ${want.color}`));
              }
            }
          }
        }
        if (inked) reference.ink.forEach(({room}, i) => {
          compared++;
          const limit = Math.abs(share('direct', i) - 1) + room;
          if (Math.abs(share('webgpu', i) - 1) > limit) {
            differences.push(at('webgpu', `"${reference.texts[i].text}" has ${share('webgpu', i).toFixed(3)} `
              + `of the reference's ink, more than ${limit.toFixed(3)} from it`));
          }
        });
        if (inked) console.log(`${component} ${theme} ${scale}x: ink of webgpu / direct against the reference: `
          + reference.texts.map((t, i) => `"${t.text.slice(0, 14)}" ${share('webgpu', i).toFixed(3)} / ${share('direct', i).toFixed(3)}`).join(', '));
      }
    }
  }
} finally {
  closeServer();
}
if (differences.length) {
  for (const line of differences) console.error(line);
  console.error(`${differences.length} differences from the reference in ${compared} comparisons`);
  process.exitCode = 1;
} else console.log(`Verified the invalid Switch and Select (${[...kinds].join(', ')}${kinds.has('ink') ? `; ink on ${inkThemes.join(' and ')}` : ''}): `
    + `${compared} comparisons`);
