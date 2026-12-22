// Verify the pinned Message compositions in Chrome without inventing actions.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = new Map();
let height = 0;
for (const row of JSON.parse(readFileSync(new URL('./viewer-message-rows.json', import.meta.url)))) {
  rows.set(row.id, {top: height, end: height + row.height});
  height += row.height;
}

const examples = {
  demo: {
    align: ['end', 'start', 'end', 'start'],
    images: ['@me', '@rabbit', '@me', '@rabbit'],
    text: [
      'Deploying to prod real quick.', "It's 4:55 PM. On a Friday.", "It's a one-line change.",
      'Delivered', "It's always a one-line change 😭.", 'Alright, let me take a look.', 'Oliver is typing...',
    ],
  },
  avatar: {
    align: ['start', 'end', 'start'],
    images: ['@avatar', '@avatar', '@avatar'],
    text: [
      'The build failed during dependency installation.', 'Can you share the exact error?',
      "Here's the error from the logs",
      'Something went wrong with the build. The libraries are not installed correctly. Try running the build again.',
    ],
  },
  group: {
    align: ['start', 'start'],
    images: ['@avatar'],
    text: ['I checked the registry addresses.', 'The component and example JSON now live under the UI registry.'],
  },
  'header-footer': {
    align: ['start', 'end'],
    images: [],
    text: ['Olivia', 'I already checked the logs.', 'Send the report to the team. Ping @shadcn if you need help.', 'Read', 'Yesterday'],
  },
  actions: {
    align: ['start', 'end'],
    images: [],
    text: ['The install failure is coming from the workspace package.', 'Okay drop me a link. Taking a look...', 'Failed to send'],
  },
  attachment: {
    align: ['end', 'start', 'end'],
    images: ['Workspace'],
    text: [
      "Here's the image. Can you add it to the PDF? Use it for the cover page.",
      "Done. Here's the PDF with the image added as the cover page.", 'sales-dashboard.pdf', 'PDF · 2.4 MB',
      'Thanks. Looks good.',
    ],
  },
};
const actions = ['Copy', 'Like', 'Dislike', 'Retry', 'Download'];
const normalize = text => text.replace(/\s+/g, ' ').trim();
const right = part => part.x + part.width;
const bottom = part => part.y + part.height;
const includes = (outer, inner) =>
  inner.x >= outer.x - 1 && right(inner) <= right(outer) + 1
  && inner.y >= outer.y - 1 && bottom(inner) <= bottom(outer) + 1;
const byTop = (a, b) => a.y - b.y;

function domState(row) {
  const selector = JSON.stringify(`:is([data-example="${row}"],.sample-id-${row})`);
  return `(async () => {
    const root = document.querySelector(${selector});
    const images = [...root.querySelectorAll('img')];
    await Promise.all(images.map(image => image.decode()));
    return {
      text: root.textContent,
      parts: [...root.querySelectorAll('[data-slot],img,button')].map(element => ({
        ...element.getBoundingClientRect().toJSON(),
        slot: element.getAttribute('data-slot'),
        kind: element.localName === 'img' ? 'image' : element.localName,
        label: element.getAttribute('aria-label') || element.getAttribute('alt'),
        role: element.getAttribute('role'),
        align: element.getAttribute('data-align'),
        title: element.getAttribute('title'),
        text: element.textContent.trim(),
      })),
    };
  })()`;
}

async function size(cdp, width) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width, height: height + 32, deviceScaleFactor: 1, mobile: false,
  });
  await evaluate(cdp, 'new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))', {awaitPromise: true});
}

async function until(probe, condition, message) {
  let actual;
  for (let attempt = 0; attempt < 40; attempt++) {
    actual = await probe();
    if (condition(actual)) return actual;
    await delay(50);
  }
  assert.fail(`${message}: ${JSON.stringify(actual)}`);
}

async function key(cdp, value, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key: value, code: value === ' ' ? 'Space' : value, windowsVirtualKeyCode,
      text: type === 'keyDown' ? ({Enter: '\r', ' ': ' '})[value] : undefined,
    });
  }
}

async function point(cdp, rect, offset) {
  assert.ok(rect?.width > 0 && rect.height > 0, 'visible Message action');
  const x = offset.x + rect.x + rect.width / 2;
  const y = offset.y + rect.y + rect.height / 2;
  await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x, y});
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1});
  }
}

function checkLayout(state, row, expected, direction, width, host) {
  const context = `${host} ${direction} ${width}px ${row}`;
  const parts = state.parts;
  const slot = name => parts.filter(part => part.slot === name).sort(byTop);
  const messages = slot('message');
  const portraits = parts.filter(part => part.kind === 'image').sort(byTop);
  const {top, end} = rows.get(row);
  const bounds = {x: 0, y: top, width, height: end - top};
  assert.deepEqual(messages.map(message => message.align), expected.align, context + ' message order');
  assert.deepEqual(portraits.map(part => part.label), expected.images, context + ' named images');
  for (const text of expected.text) {
    assert.ok(normalize(state.text).includes(text), context + ' missing ' + text);
  }
  for (const part of [...messages, ...portraits]) {
    assert.ok(part.width > 0 && part.height > 0 && includes(bounds, part), context + ' row bounds ' + JSON.stringify(part));
  }
  const rtl = direction === 'rtl';
  for (const message of messages) {
    const child = name => slot(name).find(part => includes(message, part));
    const content = child('message-content');
    const avatar = child('message-avatar');
    const footer = child('message-footer');
    assert.ok(content?.width > 0 && content.height > 0, context + ' named content');
    const side = (message.align === 'end') !== rtl ? right : part => part.x;
    if (footer) {
      assert.ok(Math.abs(side(footer) - side(content)) <= 2, context + ' footer follows the message');
      if (avatar?.height) assert.ok(bottom(avatar) <= footer.y + 1, context + ' avatar clears footer');
    }
    if (avatar?.width) {
      const avatarOnLeft = (message.align === 'start') !== rtl;
      assert.ok(avatarOnLeft ? right(avatar) <= content.x + 1 : right(content) <= avatar.x + 1,
        context + ' avatar is on the logical message side');
    }
  }
  if (row === 'group') {
    assert.equal(slot('message-group').length, 1, context + ' named group');
    const avatars = slot('message-avatar');
    assert.equal(avatars.length, 2, context + ' both messages reserve avatar space');
    assert.ok(Math.abs(avatars[0].width - avatars[1].width) <= 1, context + ' empty and filled avatar agree');
    const [first, second] = slot('message-content');
    assert.ok(Math.abs(first.x - second.x) <= 1 && Math.abs(first.width - second.width) <= 1,
      context + ' grouped message columns align');
  }
  if (row === 'demo') {
    assert.ok(slot('marker').some(part => part.role === 'status'), context + ' typing status');
    assert.ok(slot('bubble-reactions').some(part => part.label === 'Reactions: thumbs up'),
      context + ' accessible reaction name');
  }
  if (row === 'header-footer') {
    assert.equal(slot('message-header').length, 1, context + ' named header');
    assert.equal(slot('message-footer').length, 1, context + ' named footer');
  }
  if (row === 'attachment') {
    const attachments = slot('attachment');
    assert.equal(attachments.length, 2, context + ' two attachments');
    assert.equal(attachments[0].width, 96, context + ' preview width');
    assert.equal(attachments[0].height, 96, context + ' preview height');
    assert.ok(Math.abs(attachments[1].width - 225) < 2, context + ' file width');
    assert.equal(attachments[1].height, 58, context + ' file height');
    const image = portraits[0];
    assert.ok(Math.abs(image.width - image.height) <= 1, context + ' square image preview');
    assert.ok(!slot('attachment-title').some(part => part.text === 'Workspace'), context + ' no synthetic image filename');
  }
}

async function verify(cdp, host, direction) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const api = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.${name}()))`);
  const context = `${host} ${direction}`;
  if (host === 'reference') await read(`document.documentElement.dir = ${JSON.stringify(direction)}`);
  assert.equal(await read('document.documentElement.dataset.component'), 'message', context);
  const controls = async () => {
    if (gpu) return (await api('debug_example_controls')).filter(part => part.kind === 'button');
    return read(`[...document.querySelectorAll('button[aria-label]')].map(button=>({
      ...button.getBoundingClientRect().toJSON(),
      label:button.getAttribute('aria-label'), title:button.getAttribute('title'),
      disabled:button.disabled
    }))`);
  };
  for (const width of [840, 320]) {
    await size(cdp, width);
    assert.equal(await read('document.documentElement.scrollWidth'), width, context + ' horizontal fit');
    const parts = gpu ? await api('debug_example_controls') : [];
    const elements = gpu ? await api('debug_example_elements') : [];
    for (const [row, expected] of Object.entries(examples)) {
      const {top, end} = rows.get(row);
      const inRow = part => top <= part.y && part.y < end;
      const state = gpu ? {
        parts: parts.filter(inRow),
        text: elements.filter(inRow).map(part => part.text).join(' '),
      } : await read(domState(row));
      checkLayout(state, row, expected, direction, width, host);
    }
    const buttons = await controls();
    assert.deepEqual(buttons.map(button => button.label), actions, context + ' named actions');
    for (const button of buttons) {
      assert.equal(button.title, button.label, context + ' title on ' + button.label);
      assert.equal(button.disabled, false, context + ' available ' + button.label);
      assert.ok(button.width > 0 && button.x >= -1 && right(button) <= width + 1, context + ' action fits');
    }
  }

  if (host !== 'reference') {
    await read(`window.activations = [];
      for (const label of ${JSON.stringify(actions)}) {
        window.addEventListener('viewer:press:' + label, () => window.activations.push(label));
      }`);
  }
  const focused = () => gpu
    ? read("import('./pkg-canvas/shadcn_parity.js').then(m=>m.debug_focused_control())")
    : read("document.activeElement?.getAttribute('aria-label') || ''");
  if (!gpu) {
    await read(`window.messageClicks = [];
      document.addEventListener('click', event => {
        const label = event.target.closest('button')?.getAttribute('aria-label');
        if (label) window.messageClicks.push([label, event.isTrusted]);
      });
    `);
  }
  for (const [index, label] of actions.entries()) {
    await key(cdp, 'Tab', 9);
    if (gpu && index === 0 && !(await focused()).endsWith(label)) await key(cdp, 'Tab', 9);
    await until(focused, value => value.endsWith(label), context + ' Tab focuses ' + label);
    await key(cdp, index % 2 ? ' ' : 'Enter', index % 2 ? 32 : 13);
    assert.ok((await focused()).endsWith(label), context + ' inert action keeps focus on ' + label);
  }
  const offset = gpu ? await read("document.querySelector('canvas').getBoundingClientRect().toJSON()") : {x: 0, y: 0};
  for (const label of ['Retry', 'Download']) {
    await point(cdp, (await controls()).find(button => button.label === label), offset);
    // The canvas clears keyboard focus on pointer release. Verify the dispatched action below.
    if (!gpu) await until(focused, value => value.endsWith(label), context + ' pointer focuses ' + label);
  }
  if (host !== 'reference') {
    assert.deepEqual(await read('window.activations'), [...actions, 'Retry', 'Download'],
      context + ' real keyboard and pointer callbacks');
  }
  if (!gpu) {
    assert.deepEqual(await read('window.messageClicks'), [...actions, 'Retry', 'Download'].map(label => [label, true]),
      context + ' trusted activation events');
  }
  assert.equal(await read('document.documentElement.dataset.component'), 'message', context + ' actions stay in the demo');
}

try {
  const selected = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (selected.length && !selected.includes(host)) continue;
    for (const dir of ['ltr', 'rtl']) {
      const params = new URLSearchParams({component: 'message', dir, theme: dir === 'rtl' ? 'dark' : 'light'});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, dir));
    }
    console.log('Verified Message', host);
  }
} finally {
  closeServer();
}
