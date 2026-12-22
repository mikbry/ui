// Exercise the live transcripts through trusted input in all three panes.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = new Map();
let height = 0;
for (const {id, height: rowHeight} of JSON.parse(readFileSync(new URL('./viewer-message-scroller-rows.json', import.meta.url)))) {
  rows.set(id, {top: height, end: height + rowHeight});
  height += rowHeight;
}
const trimLabel = label => label.length > 42 ? `${label.slice(0, 39)}...` : label;
const commandLabels = [
  "We're seeing activation dip after workspace creation. Can you help me find the likely step?",
  'What should I compare before we change the onboarding flow?',
  'Can you turn that into an experiment?',
  "What's the risk if we delay the invite prompt?",
].map(trimLabel);
const outlineLabels = [
  'Review the incident handoff and tell me what to read first.',
  'What was the customer impact?',
  'What actions are open?',
  'Give me the follow-up checklist.',
].map(trimLabel);
const titles = {
  demo: 'New Chat',
  anchoring: 'Anchoring Turns',
  'group-chat': 'Group Chat',
  'previous-context': 'Keeping Context Visible',
  streaming: 'Streaming Messages',
  'opening-position': 'Opening Position',
  'load-history': 'Load History',
  animation: 'Animation',
  commands: 'Commands',
  visibility: 'Transcript Outline',
  scrollable: 'Scroll Status',
};
const positionLabels = ['start', 'end', 'last-anchor'];
const historyIds = Array.from({length: 10}, (_, index) => `${index % 2 === 0 ? 'user' : 'assistant'}-${index + 1}`);
const anchorRoles = {user: 'Anchor user messages', assistant: 'Anchor assistant messages'};
const anchorIds = [1, 2, 3].flatMap(turn => ['user', 'assistant'].map(role => `anchor-${turn}-${role}`));
const joined = 'Rocky has joined the chat';
const chatChoices = ['Add Photos & Files', 'Create Image', 'Deep Research', 'Web Search'];
const animationPresets = ['Fade', 'Slide Up', 'Slide Side', 'Pop', 'Spring Bounce', 'Blur Fade', 'Scale Fade'];
const statuses = {
  top: 'You are at the top. You can only scroll down.',
  middle: 'You can scroll both ways.',
  bottom: 'You are at the bottom. You can only scroll up.',
};
const normalize = text => (text ?? '').replaceAll('…', '...').replace(/\s+/g, ' ').trim();
const active = value => value === true || value === 'true';
const names = items => items.map(item => normalize(item.label));

function domState(row, reference) {
  return `(() => {
    const root = document.querySelector(${JSON.stringify(`[data-example="${row}"],.sample-id-${row}`)});
    if (!root) return null;
    const rect = element => element?.getBoundingClientRect().toJSON();
    const describe = element => ({
      ...rect(element), label: element.getAttribute('aria-label') || element.textContent.trim(),
      selected: element.getAttribute('aria-selected') === 'true',
      pressed: element.getAttribute('aria-pressed') === 'true',
      disabled: element.disabled || element.getAttribute('aria-disabled') === 'true',
    });
    const shown = element => {
      const {width,height} = rect(element);
      return width > 0 && height > 0 && !element.closest('[hidden],[data-starting-style],[data-ending-style]')
        && getComputedStyle(element).visibility !== 'hidden';
    };
    const find = (selector, scope = root) => [...scope.querySelectorAll(selector)].find(shown);
    const viewportElement = root.querySelector('[data-slot=message-scroller-viewport]');
    const viewport = viewportElement && shown(viewportElement) ? viewportElement : null;
    const empty = find('[data-slot=empty]');
    const log = viewport && find('[data-slot=message-scroller-content][role=log]', viewport);
    const prompt = find('[data-slot=message-scroller-prompt],form [data-status]');
    const end = root.querySelector('[data-slot=message-scroller-button]');
    const trigger = find('[data-slot=dropdown-menu-trigger],button[aria-label="Open transcript outline"]');
    const allItems = [...(viewportElement?.querySelectorAll('[data-slot=message-scroller-item]') ?? [])];
    const items = allItems.filter(shown);
    const anchors = items.filter(item => item.dataset.scrollAnchor === 'true');
    const indicators = [...(trigger?.querySelectorAll('[data-current]') ?? [])];
    const current = items.find(item => item.dataset.current === 'true')
      ?? anchors[indicators.findIndex(item => item.dataset.current === 'true')];
    const menu = find('[role=menu]', document);
    const listbox = find('[role=listbox]', document);
    const outline = find('[data-slot=hover-card-content]', document);
    const tabs = [...root.querySelectorAll('[role=tab]')].map(describe);
    const buttons = [...root.querySelectorAll('button,[role=button]')].filter(shown).map(describe);
    const preset = find('[aria-label="Animation preset"]');
    const slider = find('[role=slider],input[type=range]');
    const track = slider && (find('[data-slot=slider-track],.mikui-slider-track') || slider);
    return {
      viewport: viewport && {...rect(viewport), offset: viewport.scrollTop, maxOffset: viewport.scrollHeight - viewport.clientHeight,
        label: viewport.getAttribute('aria-label')},
      viewportBounds: rect(viewportElement),
      log: log && {busy:log.getAttribute('aria-busy'), relevant:log.getAttribute('aria-relevant')},
      prompt: prompt?.textContent,
      slider: slider && {...describe(slider), track: rect(track), value: Number(slider.getAttribute('aria-valuenow') ?? slider.value)},
      preset: preset && {...describe(preset), value: preset.querySelector('[data-slot=select-value]')?.textContent ?? preset.textContent},
      presets: [...((listbox || menu)?.querySelectorAll('[role=option],[role=menuitemradio]') ?? [])].filter(shown)
        .map(part => ({...describe(part), selected: part.getAttribute('aria-selected') === 'true' || part.getAttribute('aria-checked') === 'true'})),
      spacer: viewportElement?.querySelector('[data-message-scroller-spacer]')?.getBoundingClientRect().height,
      laidOutIds: allItems.filter(part => {
        const {width,height} = rect(part);
        return width > 0 && height > 0;
      }).map(part => part.dataset.messageId),
      empty: rect(empty), buttons,
      end: end && {...describe(end), active: end.dataset.active},
      trigger: trigger && describe(trigger), current: current?.dataset.messageId,
      items: items.map(item => {
        const marker = item.querySelector('[data-slot=marker]');
        return {...rect(item), id: item.dataset.messageId, anchor: item.dataset.scrollAnchor,
          textLength: item.textContent.trim().length,
          marker: marker?.dataset.variant, markerText: marker?.textContent};
      }),
      tabs,
      load: buttons.find(part => ['Load History','History Loaded'].includes(part.label)),
      reset: buttons.find(part => part.label === 'Reset loaded messages'),
      announcement: [...document.querySelectorAll(${JSON.stringify(reference ? '[data-sonner-toast]' : '[data-slot=message-scroller-notice][role=status]')})].filter(shown)
        .map(part => part.textContent).join(' '),
      choices: menu ? [...menu.querySelectorAll('[role=menuitem]')].filter(shown).map(describe) : [],
      outline: outline ? [...outline.querySelectorAll('button')].filter(shown).map(describe) : [],
      status: root.querySelector(${JSON.stringify(reference ? '[data-slot=card-footer]' : '[data-slot=message-scroller-status]')})?.textContent,
      text: root.textContent,
    };
  })()`;
}

// Source of a synchronous read of the row from the canvas module `m`.
function gpuRead(row) {
  const {top, end} = rows.get(row);
  return `m => {
    const origin = document.querySelector('canvas').getBoundingClientRect();
    const hostRect = r => ({...r, x: r.x + origin.x, y: r.y + origin.y});
    const fits = (outer,r) => r.x+r.width/2 >= outer.x && r.x+r.width/2 <= outer.x+outer.width
      && r.y+r.height/2 >= outer.y && r.y+r.height/2 <= outer.y+outer.height;
    const inRow = part => part.y >= ${top} && part.y < ${end};
    const controls = JSON.parse(m.debug_example_controls());
    const rowControls = controls.filter(part => part.example === ${JSON.stringify(row)});
    const elements = JSON.parse(m.debug_example_elements()).filter(inRow);
    const viewport = rowControls.find(part => part.slot === 'message-scroller-viewport');
    const log = viewport && rowControls.find(part => part.slot === 'message-scroller-content' && part.role === 'log');
    const prompt = rowControls.find(part => part.slot === 'message-scroller-prompt');
    const end = rowControls.find(part => part.slot === 'message-scroller-button');
    const status = rowControls.find(part => part.slot === 'message-scroller-status');
    const trigger = rowControls.find(part => ['Jump to...', 'Open transcript outline'].includes(part.label));
    const items = rowControls.filter(part => part.slot === 'message-scroller-item');
    const layers = JSON.parse(m.debug_anchored_overlays());
    const choices = layers.controls.filter(part => part.layer != null && part.role === 'menuitem')
      .sort((a,b) => a.y-b.y)
      .map(part => hostRect({...part, label: part.name, x: part.x-part.width/2, y: part.y-part.height/2}));
    const outline = ${JSON.stringify(row)} === 'visibility' && !choices.length
      ? rowControls.filter(part => part.kind === 'button' && layers.layers.some(layer => fits(layer,part)))
        .sort((a,b) => a.y-b.y).map(hostRect)
      : [];
    const buttons = rowControls.filter(part => part.kind === 'button' || part.role === 'button').map(hostRect);
    const empty = rowControls.find(part => part.slot === 'empty');
    const slider = rowControls.find(part => part.kind === 'slider' || part.role === 'slider');
    const track = rowControls.find(part => part.slot === 'slider-track');
    const preset = rowControls.find(part => part.label === 'Animation preset');
    return {
      viewport: viewport && hostRect(viewport), end: end && hostRect(end), trigger: trigger && hostRect(trigger),
      viewportBounds: viewport && hostRect(viewport),
      log, prompt: prompt?.text || prompt?.label,
      slider: slider && {...hostRect(slider), track: track && hostRect(track), value: Number(slider.value)},
      preset: preset && {...hostRect(preset), value: preset.text ?? elements.find(part => part.kind === 'button' && fits(preset, part))?.text},
      presets: layers.controls.filter(part => part.layer != null && part.role === 'menuitemradio').sort((a,b) => a.y-b.y)
        .map(part => hostRect({...part, label:part.name, selected:part.checked, x:part.x-part.width/2, y:part.y-part.height/2})),
      laidOutIds: items.filter(part => part.width > 0 && part.height > 0).map(part => part.id),
      empty: empty && hostRect(empty), buttons,
      current: items.find(item => item.current === true || item.current === 'true')?.id,
      items: items.map(part => {
        const marker = rowControls.find(other => other.slot === 'marker' && fits(part,other));
        const markerText = marker && elements.find(other => other.kind === 'text' && fits(marker,other))?.text;
        return {...hostRect(part), marker: marker?.variant, markerText};
      }), choices, outline,
      tabs: rowControls.filter(part => part.role === 'tab').map(hostRect),
      load: buttons.find(part => ['Load History','History Loaded'].includes(part.label)),
      reset: buttons.find(part => part.label === 'Reset loaded messages'),
      announcement: rowControls.filter(part => part.slot === 'message-scroller-notice' && part.role === 'status')
        .map(part => part.label || part.text).join(' '),
      status: status && (status.text || status.label || elements.find(el => el.kind === 'text' && fits(status,el))?.text),
      text: elements.map(part => part.text).join(' '),
    };
  }`;
}

const gpuState = row => `import('./pkg-canvas/shadcn_parity.js').then(${gpuRead(row)})`;

// Runs in the isolated browser test page. The canvas can be blank after
// presentation on software adapters. Read the actual sRGB color attachment
// that feeds the present pass instead. Resizing replaces that texture.
function trackMessagePaint() {
  const create = GPUDevice.prototype.createTexture;
  let target;
  GPUDevice.prototype.createTexture = function(descriptor) {
    if (descriptor.label !== 'mikui-web readable sRGB attachment') return create.call(this, descriptor);
    const texture = create.call(this, {...descriptor, usage: descriptor.usage | GPUTextureUsage.COPY_SRC});
    target = {device: this, texture};
    return texture;
  };

  window.readMessagePaint = async (x, y, width, height) => {
    const api = await import('./pkg-canvas/shadcn_parity.js');
    const canvas = document.querySelector('canvas');
    if (!api.debug_uses_readable_srgb()) throw Error('Canvas is not rendering in readable sRGB mode');
    if (!target) throw Error('No sRGB attachment captured for canvas ' + [canvas.width, canvas.height]);
    const {device, texture} = target;
    if (texture.format !== 'rgba8unorm-srgb' || texture.width !== canvas.width || texture.height !== canvas.height)
      throw Error('Unexpected attachment format or size: ' + [texture.format, texture.width, texture.height]);
    const bounds = canvas.getBoundingClientRect();
    const sx = texture.width / bounds.width, sy = texture.height / bounds.height;
    const origin = {x: Math.floor((x - bounds.x) * sx), y: Math.floor((y - bounds.y) * sy)};
    const w = Math.ceil((x + width - bounds.x) * sx) - origin.x;
    const h = Math.ceil((y + height - bounds.y) * sy) - origin.y;
    if (w <= 0 || h <= 0 || origin.x < 0 || origin.y < 0 || origin.x + w > texture.width || origin.y + h > texture.height)
      throw Error('Invalid attachment crop: ' + JSON.stringify({origin, w, h, bounds}));
    // Texture copies align rows to 256 bytes. Exclude padding from the pixel counts.
    const bytesPerRow = Math.ceil(w * 4 / 256) * 256;
    const buffer = device.createBuffer({size: bytesPerRow * h, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ});
    let timer;
    try {
      const encoder = device.createCommandEncoder();
      encoder.copyTextureToBuffer({texture, origin}, {buffer, bytesPerRow}, [w, h]);
      device.queue.submit([encoder.finish()]);
      await Promise.race([
        buffer.mapAsync(GPUMapMode.READ),
        new Promise((_, reject) => {
          timer = setTimeout(() => reject(Error('Timed out reading the message texture')), 15000);
        }),
      ]);
      const mapped = new Uint8Array(buffer.getMappedRange());
      const image = new ImageData(w, h);
      for (let row = 0; row < h; row++) {
        const offset = row * bytesPerRow;
        image.data.set(mapped.subarray(offset, offset + w * 4), row * w * 4);
      }
      return image;
    } finally {
      clearTimeout(timer);
      buffer.destroy();
    }
  };
}

async function verify(cdp, host, dir) {
  // Opt in to reproduce the timing of a slow runner.
  if (process.env.CPU_THROTTLE) await cdp.send('Emulation.setCPUThrottlingRate', {rate: Number(process.env.CPU_THROTTLE)});
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const holdClock = () => read(`(() => {
    window.heldTime = performance.now();
    Object.defineProperty(performance, 'now', {configurable:true, value: () => window.heldTime});
  })()`);
  const releaseClock = () => read('delete performance.now; delete window.heldTime');
  // Install before the first viewport change allocates its size-matched texture.
  if (host === 'gpu') await read(`(${trackMessagePaint})()`);
  if (host === 'reference') await read(`document.documentElement.dir = ${JSON.stringify(dir)}`);
  const state = row => read(host === 'gpu' ? gpuState(row) : domState(row, host === 'reference'));
  async function until(row, match, label, attempts = 60) {
    let current;
    for (let attempt = 0; attempt < attempts; attempt++) {
      current = await state(row);
      if (current && match(current)) return current;
      await delay(50);
    }
    assert.fail(`${host} ${dir} ${row} ${label}: ${JSON.stringify(current)}`);
  }
  const mouse = (type, x, y, extra = {}) => cdp.send('Input.dispatchMouseEvent', {type, x, y, ...extra});
  async function input(rect, action = 'click', deltaY) {
    assert.ok(rect?.width > 0 && rect.height > 0, `${host} missing ${action} target`);
    const x = rect.x + rect.width / 2;
    const y = rect.y + rect.height / 2;
    if (action !== 'press') await mouse('mouseMoved', x, y);
    if (action === 'click' || action === 'press') {
      for (const type of ['mousePressed', 'mouseReleased']) {
        await mouse(type, x, y, {button: 'left', clickCount: 1});
      }
    } else if (action === 'wheel') {
      await mouse('mouseWheel', x, y, {deltaX: 0, deltaY});
    }
  }
  async function key(key, windowsVirtualKeyCode) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: key, windowsVirtualKeyCode,
        text: type === 'keyDown' && key === 'Enter' ? '\r' : undefined,
      });
    }
  }
  async function size(width) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: height + 32, deviceScaleFactor: 1, mobile: false});
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
    for (const [row, title] of Object.entries(titles)) {
      const {viewport, empty} = await until(row, s => (s.viewport ?? s.empty)?.height > 0 && normalize(s.text).includes(title), 'shows the pinned heading');
      const bounds = viewport ?? empty;
      assert.ok(bounds.x >= -1 && bounds.x + bounds.width <= width + 1,
        `${host} ${row} content fits ${width}px`);
      assert.ok(bounds.height < rows.get(row).end - rows.get(row).top, `${host} ${row} content is contained in the row`);
    }
  }

  const control = (state, label) => state.buttons.find(button => button.label === label);
  const item = (state, id) => state.items.find(part => part.id === id && part.height > 0);
  const atInset = (state, part, inset) => !!part && !!state.viewport && Math.abs(part.y - state.viewport.y - inset) <= 3;
  async function focusControl(label) {
    const probe = host === 'gpu'
      ? "import('./pkg-canvas/shadcn_parity.js').then(m=>m.debug_focused_control())"
      : `(() => {
        const element = document.activeElement;
        return element?.getAttribute('aria-label')
          || element?.closest('[data-slot=slider][aria-label]')?.getAttribute('aria-label')
          || element?.textContent?.trim() || '';
      })()`;
    for (let index = 0; index < 30; index++) {
      if (normalize(await read(probe)).endsWith(label)) return;
      await key('Tab', 9);
    }
    assert.fail(`${host} ${dir} cannot reach ${label} with Tab`);
  }

  const resetChat = (row, s) => control(s, row === 'streaming' ? 'Reset stream' : 'Reset conversation');
  const send = s => control(s, 'Send');
  const busy = s => active(s.log?.busy);
  const emptyChat = (row, s) => s.empty?.height > 0 && !s.viewport && !s.log && !s.laidOutIds.length
    && (!s.viewportBounds || s.viewportBounds.height === 0) && send(s)?.disabled === false
    && resetChat(row, s)?.disabled === (row === 'streaming')
    && normalize(s.text).includes(row === 'streaming' ? 'Ready to Stream' : 'Morning, shadcn!');
  const replyId = exchange => host === 'reference' ? `msg-${exchange * 2}` : `msg-${exchange * 2 - 1}-reply`;
  const reply = (s, exchange) => item(s, replyId(exchange));
  const length = (s, exchange) => reply(s, exchange)?.textLength ?? 0;

  async function observeCanvasStream(row, exchange, onWheel) {
    await read(`import('./pkg-canvas/shadcn_parity.js').then(m => {
      const parts = () => JSON.parse(m.debug_example_controls()).filter(part => part.example === ${JSON.stringify(row)});
      const sample = (event, controls) => ({
        trusted: event.isTrusted,
        busy: controls.some(part => part.role === 'log' && part.busy === 'true'),
        length: controls.find(part => part.id === ${JSON.stringify(replyId(exchange))})?.textLength ?? 0,
      });
      window.messageScrollerWheel = window.messageScrollerResume = null;
      window.addEventListener('wheel', event => {
        window.messageScrollerWheel = sample(event, parts());
        const notify = ${JSON.stringify(onWheel ?? '')};
        if (notify) window[notify]('');
      }, {capture:true, once:true});
      function resume(event) {
        const controls = parts();
        const end = controls.find(part => part.slot === 'message-scroller-button' && part.active === 'true');
        if (!end || event.target.localName !== 'canvas') return;
        const {x,y} = event.target.getBoundingClientRect();
        const localX = event.clientX - x;
        const localY = event.clientY - y;
        if (localX < end.x || localX > end.x + end.width || localY < end.y || localY > end.y + end.height) return;
        const viewport = controls.find(part => part.slot === 'message-scroller-viewport');
        window.messageScrollerResume = {...sample(event, controls), offset: viewport.offset};
        window.removeEventListener('pointerup', resume, true);
      }
      window.addEventListener('pointerup', resume, true);
    })`);
  }

  // A busy phase can begin and end between two reads on a slow canvas, so
  // record the whole state of every committed busy frame. Install before Send.
  async function recordReply(row) {
    await read(`import('./pkg-canvas/shadcn_parity.js').then(m => {
      window.replyObserver?.disconnect();
      const readRow = ${gpuRead(row)};
      const frames = window.replyFrames = [];
      const observer = window.replyObserver = new MutationObserver(() => {
        const frame = readRow(m);
        if (frame.log?.busy === 'true') {
          frames.push(frame);
        } else if (frames.length) {
          observer.disconnect();
        }
      });
      observer.observe(document.querySelector('canvas'), {attributes:true, attributeFilter:['data-content-height']});
    })`);
  }

  // One recorded frame has to meet the whole predicate.
  async function replyFrame(row, match, label, brief) {
    const frames = await read('window.replyFrames');
    const frame = frames.find(match);
    assert.ok(frame, `${host} ${dir} ${row} ${label}: ${frames.length} busy frames, ${JSON.stringify(frames.slice(0, 8).map(brief))}`);
    return {frame, frames};
  }

  async function wheelUp(viewport) {
    await mouse('mouseWheel', viewport.x + viewport.width / 2, viewport.y + viewport.height / 2,
      {deltaX: 0, deltaY: -viewport.height * 5});
  }

  async function catchUpCanvasStream(row, recent, end) {
    const binding = 'catchUpMessageStream';
    await cdp.send('Runtime.addBinding', {name: binding});
    let unsubscribe;
    try {
      // Queue trusted pointer input when Chrome delivers the wheel, before waiting for its redraw to return.
      const pressed = new Promise((resolve, reject) => {
        unsubscribe = cdp.on('Runtime.bindingCalled', event => {
          if (event.name !== binding) return;
          const x = end.x + end.width / 2;
          const y = end.y + end.height / 2;
          Promise.all(['mousePressed', 'mouseReleased'].map(type => mouse(type, x, y, {button: 'left', clickCount: 1})))
            .then(() => resolve(true), reject);
        });
      });
      await observeCanvasStream(row, 3, binding);
      await input(send(recent), 'press');
      const [, dispatched] = await Promise.all([
        wheelUp(recent.viewport), Promise.race([pressed, delay(8_000, false, {ref:false})]),
      ]);
      assert.ok(dispatched, `${host} dispatches the catch-up press`);
      const wheel = await read('window.messageScrollerWheel');
      assert.ok(wheel?.trusted && wheel.busy, `${host} opts out during the next stream: ${JSON.stringify(wheel)}`);
      const resumed = await read('window.messageScrollerResume');
      assert.ok(resumed?.trusted && resumed.busy && resumed.offset < 2,
        `${host} activates Scroll to end during the next stream from the older messages: ${JSON.stringify(resumed)}`);
      return resumed;
    } finally {
      unsubscribe?.();
      await cdp.send('Runtime.removeBinding', {name: binding});
    }
  }

  async function verifyScriptedChat(row, width) {
    const streaming = row === 'streaming';
    const empty = s => emptyChat(row, s);
    const initial = await until(row, empty, 'shows the empty chat and an enabled Send');
    assert.ok(normalize(initial.prompt || initial.text).includes("I'm building a chat for our app"),
      `${host} ${row} displays the first queued prompt`);
    const files = control(initial, 'Add files');
    await input(files);
    const menu = await until(row, s => s.choices.length === chatChoices.length, 'opens Add files');
    assert.deepEqual(names(menu.choices), chatChoices, `${host} ${row} exposes all four menu entries`);
    assert.ok(menu.choices.every(choice => choice.y + choice.height <= files.y + 2
      && choice.x >= -1 && choice.x + choice.width <= width + 1), `${host} ${row} menu fits above the composer`);
    if (width === 840) {
      await key('Home', 36);
      await key('ArrowDown', 40);
      await key('Enter', 13);
    } else {
      await input(menu.choices[1]);
    }
    const closed = await until(row, s => !s.choices.length && empty(s), 'selects a file option and closes the menu');
    if (host === 'gpu') await recordReply(row);
    if (width === 840 && !streaming) {
      await focusControl('Send');
      await key('Enter', 13);
    } else {
      await input(send(closed));
    }
    const isPending = s => busy(s) && item(s, 'msg-1') && send(s)?.disabled && resetChat(row, s)?.disabled;
    const pendingLabel = 'sets the log busy and disables Send and Reset during streaming';
    let pending;
    if (host !== 'gpu') {
      pending = await until(row, isPending, pendingLabel);
      const partial = await until(row, s => busy(s) && length(s, 1) > 0 && length(s, 1) < 400,
        'shows a partial assistant reply', 100);
      await until(row, s => length(s, 1) > length(partial, 1) + 10, 'grows the reply in place', 100);
    }
    const completed = await until(row, s => s.log?.busy === 'false' && length(s, 1) > 420
      && send(s)?.disabled === false && resetChat(row, s)?.disabled === false,
      'completes the reply and clears the busy state', 120);
    if (host === 'gpu') {
      const {frame, frames} = await replyFrame(row, isPending, pendingLabel,
        s => [length(s, 1), send(s)?.disabled, resetChat(row, s)?.disabled]);
      pending = frame;
      const lengths = frames.map(s => length(s, 1));
      const partial = lengths.find(n => n > 0 && n < 400);
      assert.ok(partial && length(completed, 1) > partial + 10,
        `${host} ${row} grows the partial reply in place: ${JSON.stringify(lengths)}`);
    }
    assert.equal(pending.log.relevant, 'additions', `${host} ${row} announces newly added log content`);
    assert.ok(normalize(completed.prompt || completed.text).includes('Okay, but when someone sends a new message'),
      `${host} ${row} advances the queued prompt`);

    if (!streaming) return;
    if (host === 'gpu') {
      // The first exchange runs in real time. During trusted input, a
      // software redraw can outlast the remaining stream. Advance the clock
      // only between observations so the browser cannot skip a busy frame.
      await holdClock();
    }
    const advanceStream = ms => read(`window.heldTime += ${ms}`);
    try {
      await verifyLiveEdge();
    } finally {
      if (host === 'gpu') await releaseClock();
    }

    async function verifyLiveEdge() {
      const liveEdge = (s, exchange) => {
        const latest = reply(s, exchange);
        return latest && s.viewport && !active(s.end?.active)
          && latest.y + latest.height <= s.viewport.y + s.viewport.height + 2;
      };
      await until(row, s => liveEdge(s, 1), 'follows the completed first reply to the live edge');
      if (host === 'gpu') {
        // A canvas redraw and its CDP response can outlive the stream.
        await observeCanvasStream(row, 2);
      } else {
        const rowSelector = '[data-example="' + row + '"],.sample-id-' + row;
        const replySelector = '[data-message-id="' + replyId(2) + '"]';
        await read(`(() => {
          const root = document.querySelector(${JSON.stringify(rowSelector)});
          const viewport = root.querySelector('[data-slot=message-scroller-viewport]');
          window.messageScrollerResume = null;
          function resume(event) {
            if (!event.target.closest('[data-slot=message-scroller-button]')) return;
            const log = viewport.querySelector('[role=log]');
            const reply = log.querySelector(${JSON.stringify(replySelector)});
            window.messageScrollerResume = {
              trusted: event.isTrusted,
              busy: log.getAttribute('aria-busy') === 'true',
              length: reply?.textContent.trim().length ?? 0,
            };
            root.removeEventListener('pointerup', resume, true);
          }
          root.addEventListener('pointerup', resume, true);
        })()`);
      }
      await input(send(await state(row)));
      const started = await until(row, s => busy(s) && item(s, 'msg-3') && s.viewport.offset > 35
        && (host === 'gpu' || (length(s, 2) > 25 && length(s, 2) < 280)),
        'starts the second response beside earlier messages', 100);
      await wheelUp(started.viewport);
      const observed = host === 'gpu' ? await read('window.messageScrollerWheel') : null;
      if (host === 'gpu') {
        assert.ok(observed?.trusted && observed.busy, `${host} receives the opt-out wheel while streaming: ${JSON.stringify(observed)}`);
      }
      const paused = await until(row, s => (host === 'gpu' || busy(s)) && s.viewport.offset < 2 && active(s.end?.active),
        'wheel up opts out of following the live edge');
      const beforeGrowth = observed?.length ?? length(paused, 2);
      // The scripted transport waits one second, then delivers a word every 20 ms.
      if (host === 'gpu') await advanceStream(1300);
      const reviewing = await until(row, s => length(s, 2) > beforeGrowth + 10
        && Math.abs(s.viewport.offset - paused.viewport.offset) < 2 && active(s.end?.active),
        'holds the reading offset while the unseen reply grows', 100);
      if (host !== 'reference') {
        const bottomGap = reviewing.viewport.y + reviewing.viewport.height - reviewing.end.y - reviewing.end.height;
        assert.ok(Math.abs(bottomGap - 16) <= 1, `${host} Scroll to end bottom gap: ${bottomGap}px`);
      }
      await input(reviewing.end, 'press');
      if (host === 'gpu') {
        await advanceStream(2000);
        const completed = await until(row, s => s.log?.busy === 'false' && length(s, 2) > 330 && liveEdge(s, 2),
          'follows the rest of the second reply to the live edge', 120);
        const following = await catchUpCanvasStream(row, completed, reviewing.end);
        await verifyFollowing(3, following);
      } else {
        await verifyFollowing(2, await read('window.messageScrollerResume'));
      }

      async function verifyFollowing(exchange, following) {
        assert.ok(following?.trusted && following.busy, `${host} activates Scroll to end while the reply is busy: ${JSON.stringify(following)}`);
        // Compare live offsets after the click. The reference can remove a
        // tail spacer on click, so its earlier scrollHeight is stale.
        if (host === 'gpu') await advanceStream(1200);
        const caught = await until(row, s => busy(s) && liveEdge(s, exchange)
          && s.viewport.offset > paused.viewport.offset + 15 && length(s, exchange) > following.length,
          'catches up while the reply is still streaming', 160);
        // A smooth click may still be approaching its original target.
        // Require a taller reply and travel beyond that entire scroll range.
        // Canvas applies the jump immediately and exposes the settled offset.
        const previousEnd = caught.viewport.maxOffset ?? caught.viewport.offset;
        const previousHeight = reply(caught, exchange).height;
        if (host === 'gpu') await advanceStream(500);
        const growing = await until(row, s => busy(s) && liveEdge(s, exchange)
          && length(s, exchange) > length(caught, exchange) + 10
          && reply(s, exchange).height > previousHeight + 8 && s.viewport.offset > previousEnd + 8,
          'follows another line of the reply before completion', 160);
        if (host === 'gpu') await advanceStream(2000);
        await until(row, s => s.log?.busy === 'false' && liveEdge(s, exchange)
          && length(s, exchange) > Math.max(exchange === 3 ? 470 : 330, length(growing, exchange))
          && s.viewport.offset >= growing.viewport.offset - 1,
          'continues to follow through completion', 180);
      }
    }
  }

  async function verifyScriptedChats(width) {
    if (host === 'gpu') {
      // Keep CSS viewport geometry while reducing WebGPU pixel fill during the streams.
      await cdp.send('Emulation.setDeviceMetricsOverride', {width, height: height + 32, deviceScaleFactor: 0.5, mobile: false});
      await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
    }
    await verifyScriptedChat('demo', width);
    const preview = await state('demo');
    await verifyScriptedChat('streaming', width);
    const stillPreview = await state('demo');
    assert.ok(stillPreview.log?.busy === 'false' && length(stillPreview, 1) === length(preview, 1)
      && !item(stillPreview, 'msg-3'), `${host} Streaming leaves the populated Preview transcript alone`);

    for (const row of ['demo', 'streaming']) {
      await input(resetChat(row, await state(row)));
      await until(row, s => emptyChat(row, s) && normalize(s.prompt || s.text).includes("I'm building a chat for our app"),
        'reset removes the log and restores the first prompt');
      if (row === 'demo') {
        const streaming = await state('streaming');
        assert.ok(streaming.log?.busy === 'false' && length(streaming, 2) > 330,
          `${host} Preview reset leaves the populated Streaming transcript alone`);
      }
    }
  }

  async function verifyPreviousContext(width) {
    const row = 'previous-context';
    const reset = s => control(s, 'Reset context example');
    const seeded = s => s.log?.busy === 'false' && item(s, 'msg-1') && length(s, 1) > 420
      && !s.laidOutIds.includes('msg-3') && s.slider?.value === 64 && s.slider.disabled === false
      && send(s)?.disabled === false && reset(s)?.disabled === false;
    const initial = await until(row, seeded, 'opens with the first exchange and a 64px peek');
    assert.ok(normalize(initial.prompt || initial.text).includes('Okay, but when someone sends a new message'),
      `${host} previous context starts with the second queued prompt`);
    if (host !== 'reference') {
      // Crossing to three digits must not shrink or move the rail under
      // the pointer. A stationary release must keep the same value.
      const rail = initial.slider.track;
      const travel = rail.width - 16;
      const offset = 8 + travel * 0.58;
      const x = dir === 'rtl' ? rail.x + rail.width - offset : rail.x + offset;
      const y = rail.y + rail.height / 2;
      await mouse('mousePressed', x, y, {button:'left', clickCount:1});
      const down = await until(row, s => s.slider?.value >= 100, 'shows a three-digit peek while pressed');
      await mouse('mouseReleased', x, y, {button:'left', clickCount:1});
      const up = await state(row);
      assert.equal(up.slider.value, down.slider.value, `${host} stationary release retains the pressed value`);
      assert.ok(Math.abs(up.slider.track.width - rail.width) < 0.1 && Math.abs(up.slider.track.x - rail.x) < 0.1,
        `${host} keeps the rail stable across digit counts`);
    }
    await input(initial.slider.track);
    const adjusted = await until(row, s => s.slider?.value > 64 && s.slider.value < 128,
      'moves the peek slider to an intermediate value by pointer');
    await focusControl('Previous context peek');
    const peek = width === 840 ? 128 : 64;
    await key(peek === 128 ? 'End' : 'Home', peek === 128 ? 35 : 36);
    await until(row, s => s.slider?.value === peek, 'keyboard selects the range endpoint');
    await key(peek === 128 ? 'ArrowDown' : 'ArrowUp', peek === 128 ? 40 : 38);
    await until(row, s => s.slider?.value === (peek === 128 ? 127 : 65), 'keyboard advances by one pixel');
    await key(peek === 128 ? 'End' : 'Home', peek === 128 ? 35 : 36);
    const selected = await until(row, s => s.slider?.value === peek, 'restores the selected peek');
    assert.ok(adjusted.slider.track.x >= 0 && adjusted.slider.track.x + adjusted.slider.track.width <= width + 1,
      `${host} slider fits ${width}px`);

    if (host === 'gpu') await recordReply(row);
    await input(send(selected), 'press');
    const anchored = s => {
      const previous = reply(s, 1);
      return atInset(s, item(s, 'msg-3'), 44 + peek) && previous?.y < s.viewport.y
        && Math.abs(previous.y + previous.height - s.viewport.y - (12 + peek)) <= 3;
    };
    const isPending = s => busy(s) && s.slider?.disabled && send(s)?.disabled && reset(s)?.disabled && anchored(s);
    const pendingLabel = `places the new turn ${44 + peek}px down with the earlier reply visible`;
    let pending = host === 'gpu' ? null : await until(row, isPending, pendingLabel);
    const ready = await until(row, s => s.log?.busy === 'false' && length(s, 2) > 330 && anchored(s)
      && !s.slider?.disabled && send(s)?.disabled === false && reset(s)?.disabled === false,
      'keeps the previous context visible after the reply finishes', 140);
    if (host === 'gpu') {
      ({frame: pending} = await replyFrame(row, isPending, pendingLabel,
        s => [s.slider?.disabled, send(s)?.disabled, reset(s)?.disabled, !!anchored(s)]));
    }
    assert.equal(pending.slider.value, peek);
    await input(reset(ready));
    await until(row, seeded, 'reset restores the seeded transcript and the 64px peek');
  }

  async function captureMessageMotion(row, id, action) {
    const rowSelector = '[data-example="' + row + '"],.sample-id-' + row;
    const itemSelector = '[data-message-id="' + id + '"]';
    const measure = host === 'gpu'
      ? `() => {
          const parts = JSON.parse(m.debug_example_controls()).filter(part => part.example === ${JSON.stringify(row)});
          const motion = parts.find(part => part.id === ${JSON.stringify(id)});
          if (!motion) return;
          return {...motion, busy:parts.some(part => part.role === 'log' && part.busy === 'true'),
            blocked:['Send Message', 'Reset animated messages'].every(label => parts.some(part => part.label === label && part.disabled))};
        }`
      : `() => {
          const root = document.querySelector(${JSON.stringify(rowSelector)});
          const item = root?.querySelector(${JSON.stringify(itemSelector)});
          const surface = ${host === 'reference' ? 'item' : 'item?.firstElementChild'};
          if (!surface || !surface.getClientRects().length) return;
          const css = getComputedStyle(surface);
          const matrix = css.transform === 'none' ? new DOMMatrixReadOnly() : new DOMMatrixReadOnly(css.transform);
          const [x = 0,y = 0] = css.translate === 'none' ? [] : css.translate.trim().split(' ').map(parseFloat);
          return {opacity:Number(css.opacity), translateX:x + matrix.e, translateY:y + matrix.f,
            blur:css.filter.startsWith('blur(') ? parseFloat(css.filter.slice(5)) : 0,
            scale:css.scale === 'none' ? Math.hypot(matrix.a,matrix.b) : parseFloat(css.scale),
            busy:root.querySelector('[role=log]')?.getAttribute('aria-busy') === 'true',
            blocked:['Send Message', 'Reset animated messages'].every(label => [...root.querySelectorAll('button')]
              .some(el => (el.getAttribute('aria-label') || el.textContent.trim()) === label && el.disabled))};
        }`;
    const start = host === 'gpu' ? "import('./pkg-canvas/shadcn_parity.js').then(m => {" : '(() => {';
    const end = host === 'gpu' ? '})' : '})()';
    await read(`${start}
      window.messageMotion?.stop();
      const measure = ${measure};
      const samples = [];
      const events = new AbortController();
      let frame;
      function stop() {
        events.abort();
        cancelAnimationFrame(frame);
        // A delayed screenshot may consume the entire frame budget while
        // the test clock is held. Always read the current paint at stop.
        sample();
        return samples;
      }
      function sample() {
        const part = measure();
        if (!part || !(part.height ?? 1)) return;
        const record = {blur:part.blur ?? 0, opacity:part.opacity ?? 1, translateX:part.translateX ?? 0, translateY:part.translateY ?? 0,
          scale:part.scale ?? 1, preset:part.preset, busy:part.busy, blocked:part.blocked};
        samples.push(record);
      }
      function tick() {
        sample();
        if (samples.length < 45) frame = requestAnimationFrame(tick);
      }
      window.addEventListener('pointerup', sample, {signal:events.signal});
      window.addEventListener('keyup', sample, {signal:events.signal});
      window.messageMotion = {stop};
      frame = requestAnimationFrame(tick);
    ${end}`);
    await action();
  }

  async function verifyAnimation(width, extraPresets = false) {
    const row = 'animation';
    const sendMessage = s => control(s, 'Send Message');
    const reset = s => control(s, 'Reset animated messages');
    const empty = name => s => s.empty?.height > 0 && !s.viewport && !s.laidOutIds.length
      && reset(s)?.disabled && sendMessage(s)?.disabled === false && normalize(s.preset?.value) === name;
    async function choose(label, current, keyboard = false) {
      const before = await state(row);
      await input(before.preset);
      const open = await until(row, s => s.presets.length === animationPresets.length, 'opens the full animation picker');
      assert.deepEqual(names(open.presets), animationPresets, `${host} animation preset order`);
      assert.deepEqual(names(open.presets.filter(part => active(part.selected))), [current], `${host} selected animation option`);
      assert.ok(open.presets.every(part => part.x >= -1 && part.x + part.width <= width + 1), `${host} picker fits ${width}px`);
      if (keyboard) {
        await key('Home', 36);
        for (let index = 0; index < animationPresets.indexOf(label); index++) await key('ArrowDown', 40);
        await key('Enter', 13);
      } else {
        await input(open.presets.find(part => normalize(part.label) === label));
      }
      return until(row, s => !s.presets.length && normalize(s.preset?.value) === label, `selects ${label}`);
    }
    async function sendAnimated(current, id, exchange, preset, moving) {
      // The tree samples below identify the curve. Verify the canvas paints
      // the fade too, holding the first frame during pixel capture.
      let firstPaint, middlePaint;
      if (host === 'gpu') await holdClock();
      try {
        await captureMessageMotion(row, id, () => input(sendMessage(current), 'press'));
        if (host === 'gpu') {
          const started = await until(row, s => busy(s) && item(s, id)?.height > 0, 'lays out the animated message');
          firstPaint = await paintedCoverage(item(started, id));
          if (preset === 'Fade') {
            // Advance into the fade and hold there. Check the actual glyph
            // contrast, so snapping straight to the final paint fails.
            await read('window.heldTime += 70');
            const fading = await until(row, s => {
              const opacity = item(s, id)?.opacity;
              return opacity > 0.15 && opacity < 0.85;
            }, 'reaches an intermediate opacity', 12);
            middlePaint = await paintedCoverage(item(fading, id));
          }
        }
      } finally {
        if (host === 'gpu') await releaseClock();
      }
      const ready = await until(row, s => s.log?.busy === 'false' && length(s, exchange) > 180
        && item(s, id) && sendMessage(s)?.disabled === false && reset(s)?.disabled === false,
        'finishes the reply and enables reset', 120);
      const samples = await read('window.messageMotion.stop()');
      assert.ok(samples.some(part => part.busy && part.blocked), `${host} disables send and reset during the reply`);
      const presetId = preset.toLowerCase().replaceAll(' ', '-');
      assert.ok(samples.some(part => part.opacity < 0.97 && moving(part) && (host !== 'gpu' || part.preset === presetId)),
        `${host} ${preset} paints the selected entrance: ${JSON.stringify(samples.slice(0, 8))}`);
      if (host === 'gpu') {
        const finalPaint = await paintedCoverage(item(ready, id));
        assert.ok(finalPaint.ink > 0.002 && firstPaint.ink < finalPaint.ink / 2,
          `${host} ${preset} painted text coverage grows from ${firstPaint.ink} to ${finalPaint.ink}`);
        if (middlePaint) {
          const levels = [firstPaint.peak, middlePaint.peak, finalPaint.peak];
          assert.ok(levels[1] > levels[0] + 15 && levels[1] < levels[2] - 15,
            `${host} paints partial text contrast between blank and settled frames: ${levels}`);
        }
      }
      const settled = samples.at(-1);
      assert.ok(settled?.opacity >= 0.99 && Math.abs(settled.translateX) < 1 && Math.abs(settled.translateY) < 1
        && Math.abs(settled.scale - 1) < 0.01, `${host} ${preset} settles to the natural row`);
      return ready;
    }

    const initial = await until(row, empty('Fade'), 'starts empty with Fade and disabled Reset');
    assert.ok(normalize(initial.text).includes('No Messages Yet'));
    if (extraPresets) {
      let previous = 'Fade';
      for (const [name, moves] of [
        ['Pop', p => p.scale < 0.995 && p.translateY > 1],
        ['Spring Bounce', p => p.scale < 0.995 && p.translateY > 1],
        // Canvas exposes the requested blur amount but does not yet
        // composite a foreground filter. Check its motion separately.
        ['Blur Fade', p => p.translateY > 1 && (host === 'gpu' || p.blur > 0)],
        ['Scale Fade', p => p.scale < 0.999],
      ]) {
        const selected = await choose(name, previous);
        const animated = await sendAnimated(selected, 'msg-1', 1, name, moves);
        await input(reset(animated));
        await until(row, empty(name), 'retains the selected preset after reset');
        previous = name;
      }
      return;
    }
    const faded = await sendAnimated(initial, 'msg-1', 1, 'Fade', part =>
      Math.abs(part.translateX) < 1 && Math.abs(part.translateY) < 1 && Math.abs(part.scale - 1) < 0.01);
    const preset = width === 840 ? 'Slide Up' : 'Slide Side';
    const selected = await choose(preset, 'Fade', width === 840);
    assert.ok(item(selected, 'msg-1') && length(selected, 1) === length(faded, 1),
      `${host} changing presets keeps the existing transcript`);
    const animated = await sendAnimated(selected, 'msg-3', 2, preset, part =>
      Math.abs(width === 840 ? part.translateY : part.translateX) > 2);
    await input(reset(animated));
    await until(row, empty(preset), 'reset clears the transcript and preserves the chosen preset');
    await choose('Fade', preset);
  }

  async function verifyAnchoring(width) {
    const row = 'anchoring';
    const send = state => control(state, 'Send Message');
    const reset = state => control(state, 'Reset anchored turns');
    const role = (state, name) => control(state, anchorRoles[name]);
    const selected = (state, name) => active(role(state, name)?.pressed)
      && !active(role(state, name === 'user' ? 'assistant' : 'user')?.pressed);
    const empty = state => state.empty?.height > 0 && !state.viewport && !state.laidOutIds.length
      && (!state.viewportBounds || (state.viewportBounds.width === 0 && state.viewportBounds.height === 0))
      && reset(state)?.disabled;
    async function append(id, anchored) {
      await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
      await input(send(await state(row)));
      const current = await until(row, s => s.viewport && item(s, id) && active(item(s, id).anchor) === anchored,
        `appends ${id} with the selected anchor role`);
      assert.ok(!anchorIds.slice(anchorIds.indexOf(id) + 1).some(later => current.laidOutIds.includes(later)),
        `${host} future turns have no layout boxes after ${id}`);
    }

    const initial = await until(row, s => empty(s) && selected(s, 'user'), 'starts empty with User pressed');
    assert.ok(normalize(initial.text).includes('No anchored messages yet')
      && normalize(initial.text).includes('Send the first message to see the selected role anchor.'));
    assert.ok(send(initial) && !send(initial).disabled && role(initial, 'assistant'), `${host} send and both role buttons are available`);
    await input(reset(initial));
    assert.ok(empty(await state(row)), `${host} disabled reset leaves the empty state visible`);

    await append('anchor-1-user', true);
    await until(row, s => atInset(s, item(s, 'anchor-1-user'), 20)
      && reset(s)?.disabled === false, 'first user turn starts at the content inset');
    await append('anchor-1-assistant', false);
    await until(row, s => atInset(s, item(s, 'anchor-1-user'), 20), 'first reply keeps the user anchor in place');
    await append('anchor-2-user', true);
    const newTurn = await until(row, s => atInset(s, item(s, 'anchor-2-user'), 84)
      && s.viewport.offset > 0, 'next user turn settles on the reading line');

    if (width === 840) {
      await input(role(newTurn, 'user'));
      await focusControl(anchorRoles.user);
      await key(dir === 'rtl' ? 'ArrowLeft' : 'ArrowRight', dir === 'rtl' ? 37 : 39);
      await key('Enter', 13);
    } else {
      await input(role(newTurn, 'assistant'));
    }
    await until(row, s => empty(s) && selected(s, 'assistant'), 'changing role clears the transcript');

    await append('anchor-1-user', false);
    await append('anchor-1-assistant', true);
    await append('anchor-2-user', false);
    await until(row, s => atInset(s, item(s, 'anchor-1-assistant'), 84)
      && s.viewport.offset > 0, 'the next user prompt keeps the selected assistant anchor');
    await append('anchor-2-assistant', true);
    await until(row, s => atInset(s, item(s, 'anchor-2-assistant'), 84),
      'the next assistant response moves the reading line');
    if (width === 840) {
      await append('anchor-3-user', false);
      await append('anchor-3-assistant', true);
      const complete = await until(row, s => send(s)?.disabled && item(s, 'anchor-3-assistant'), 'exhausts the six scripted turns');
      await input(send(complete));
      const stillComplete = await state(row);
      assert.ok(send(stillComplete)?.disabled && item(stillComplete, 'anchor-3-assistant'), `${host} disabled send cannot append again`);
      if (host !== 'gpu') assert.equal(stillComplete.items.length, 6, `${host} no extra turn was added`);
    }
    await input(reset(await state(row)));
    const cleared = await until(row, s => empty(s) && selected(s, 'assistant'), 'reset keeps the selected role');
    await input(role(cleared, 'user'));
    await until(row, s => empty(s) && selected(s, 'user'), 'pointer can return to User');
  }

  // Sample the full reply so font metrics, text wrapping and inline direction can vary.
  async function paintedCoverage({x, y, width, height}) {
    const dark = dir === 'rtl';
    let capture = `await window.readMessagePaint(${x}, ${y}, ${width}, ${height})`;
    if (host !== 'gpu') {
      const {data} = await cdp.send('Page.captureScreenshot', {
        format: 'png', clip: {x, y, width, height, scale: 1},
      });
      capture = `await (async () => {
        const image = new Image();
        image.src = 'data:image/png;base64,${data}';
        await image.decode();
        const canvas = document.createElement('canvas');
        canvas.width = image.width;
        canvas.height = image.height;
        const ctx = canvas.getContext('2d');
        ctx.drawImage(image, 0, 0);
        return ctx.getImageData(0, 0, canvas.width, canvas.height);
      })()`;
    }
    return read(`(async () => {
      const {data: pixels, width, height} = ${capture};
      let tinted = 0, ink = 0, peak = 0;
      for (let i = 0; i < pixels.length; i += 4) {
        peak = Math.max(peak, ${dark} ? pixels[i] : 255 - pixels[i]);
        if ((pixels[i] < 128) !== ${dark}) ink++;
        if (pixels[i + 2] > pixels[i] + 15 && (pixels[i] < 128) === ${dark}) tinted++;
      }
      const area = pixels.length / 4;
      const center = (Math.floor(height / 2) * width + Math.floor(width / 2)) * 4;
      return {tint:tinted / area, ink:ink / area, peak, center:Array.from(pixels.slice(center, center + 4))};
    })()`);
  }

  async function checkParticipantTint(rect) {
    const sample = await paintedCoverage(rect);
    const coverage = sample.tint;
    assert.ok(coverage > 0.2, `${host} ${dir} participant tint covers ${coverage} of the reply: ${JSON.stringify({rect, sample})}`);
  }

  async function verifyGroupChat(width) {
    const row = 'group-chat';
    const add = state => control(state, 'Add Rocky');
    const advance = state => control(state, 'Send Message as Rocky');
    const reset = state => control(state, 'Reset conversation');
    const marker = state => state.items.find(part => part.marker === 'separator' && normalize(part.markerText) === joined);
    const initial = await until(row, s => add(s)?.disabled === false && reset(s)?.disabled && item(s, 'group-3'),
      'shows the initial Grace and Mary conversation');
    assert.ok(normalize(initial.text).includes('Mary (Agent)') && normalize(initial.text).includes('ping @rocky'),
      `${host} preserves the named participant and the current user's message`);
    assert.ok(!marker(initial) && !item(initial, 'group-5'), `${host} Rocky has not joined yet`);
    assert.ok(!initial.laidOutIds.some(id => ['group-4', 'group-5'].includes(id)), `${host} hidden future turns have no layout box`);
    assert.ok(normalize(initial.text).includes('This will create a marker and make it the anchor'));
    async function join(before) {
      await input(add(before));
      const anchored = s => advance(s)?.disabled === false && reset(s)?.disabled === false
        && atInset(s, marker(s), 84) && active(marker(s).anchor) && !s.laidOutIds.includes('group-5')
        && (host !== 'reference' || s.spacer > 0);
      await until(row, anchored, 'brings the join marker to the reading line before the unlaid reply');
      // Let the reference replace estimated row heights before checking again.
      await delay(300);
      return until(row, anchored, 'keeps the join marker in place after measurement');
    }
    const first = await join(initial);
    await input(reset(first));
    const resetBeforeReply = await until(row, s => add(s)?.disabled === false && reset(s)?.disabled
      && !marker(s) && !s.laidOutIds.includes('group-5'), 'resets before the first reply');
    const added = await join(resetBeforeReply);
    assert.ok(normalize(added.text).includes("Now send Rocky's reply into the conversation"));

    if (width === 840) {
      await focusControl('Send Message as Rocky');
      await key('Enter', 13);
    } else {
      await input(advance(added));
    }
    const replied = await until(row, s => advance(s)?.disabled && item(s, 'group-5')
      && atInset(s, marker(s), marker(added).y - added.viewport.y) && active(marker(s).anchor),
      'adds the continuation while keeping the marker anchored');
    assert.ok(normalize(replied.text).includes('Rocky Amaze.') || normalize(replied.text).includes('RockyAmaze.'),
      `${host} preserves the participant heading and reply`);
    await checkParticipantTint(item(replied, 'group-5'));
    if (host === 'dom') {
      // Apps may supply only their own palette, with no color-scheme rule.
      const shades = await read(`(() => {
        const bubble = document.querySelector('[data-message-id="group-5"] [data-slot="bubble-content"]');
        const original = bubble.style.cssText;
        const ctx = document.createElement('canvas').getContext('2d');
        try {
          bubble.style.setProperty('--primary', '#888');
          return [
            ['normal', '#111', '#fafafa'],
            ['normal', '#fafafa', '#111'],
            ['light', '#fff', '#666'],
            ['dark', '#111', '#999'],
            ['light', 'rgb(0 0 0 / 5%)', '#111'],
            ['dark', 'rgb(255 255 255 / 5%)', '#fafafa'],
          ].map(([scheme, surface, ink]) => {
            bubble.style.colorScheme = scheme;
            bubble.style.setProperty('--background', surface);
            bubble.style.setProperty('--foreground', ink);
            ctx.fillStyle = getComputedStyle(bubble).backgroundColor;
            ctx.fillRect(0, 0, 1, 1);
            return ctx.getImageData(0, 0, 1, 1).data[0];
          });
        } finally {
          bubble.style.cssText = original;
        }
      })()`);
      assert.ok(shades[0] < 100 && shades[1] > 200 && shades[2] > 200 && shades[3] < 100
        && shades[4] > 200 && shades[5] < 100,
        `${host} custom palettes retain contrast with and without color-scheme: ${shades}`);
    }
    await input(advance(replied));
    assert.ok(advance(await state(row))?.disabled, `${host} completed sequence stays disabled`);
    await input(reset(replied));
    await until(row, s => add(s)?.disabled === false && reset(s)?.disabled && item(s, 'group-3')
      && !marker(s) && !item(s, 'group-5') && !s.laidOutIds.some(id => ['group-4', 'group-5'].includes(id)),
      'reset restores the original conversation and removes future turn layout boxes');
  }

  async function verifyOpening(width) {
    const row = 'opening-position';
    const tab = (state, label) => state.tabs.find(part => normalize(part.label) === label);
    const selected = (state, label) => state.tabs.filter(part => active(part.selected)).length === 1
      && active(tab(state, label)?.selected);
    const atLastAnchor = state => {
      const last = state.items.find(item => item.id === 'open-3');
      return state.viewport.offset > 0 && last && last.y + last.height > state.viewport.y
        && last.y <= state.viewport.y + 130
        && last.y + last.height <= state.viewport.y + state.viewport.height + 2;
    };
    const opened = await until(row, s => selected(s, 'last-anchor') && atLastAnchor(s), 'opens at the final user turn');
    const visualOrder = [...opened.tabs].sort((a, b) => a.x - b.x);
    assert.deepEqual(names(visualOrder), dir === 'rtl' ? [...positionLabels].reverse() : positionLabels,
      `${host} ${dir} ${width}px tab order`);
    assert.ok(opened.tabs.every(t => t.width > 0 && t.x >= 0 && t.x + t.width <= width + 1),
      `${host} ${dir} ${width}px position tabs fit`);

    await input(tab(opened, 'start'));
    await until(row, s => selected(s, 'start') && s.viewport.offset < 2, 'pointer chooses the transcript start');
    await key(dir === 'rtl' ? 'ArrowLeft' : 'ArrowRight', dir === 'rtl' ? 37 : 39);
    await key('Enter', 13);
    const ended = await until(row, s => {
      const last = s.items.find(item => item.id === 'open-4');
      return selected(s, 'end') && s.viewport.offset > 20 && last
        && last.y + last.height <= s.viewport.y + s.viewport.height + 2;
    }, 'arrow and Enter choose the transcript end');
    await input(tab(ended, 'last-anchor'));
    await until(row, s => {
      const last = s.items.find(item => item.id === 'open-3');
      return selected(s, 'last-anchor') && last && Math.abs(last.y - s.viewport.y - 84) <= 2;
    }, 'places the final user turn 84px below the viewport start');
  }

  async function verifyHistory(width) {
    const row = 'load-history';
    const hasItem = (state, id) => state.items.find(part => part.id === id && part.width > 0 && part.height > 0);
    const itemIds = state => state.items.map(part => part.id).filter(id => historyIds.includes(id));
    const intersects = (item, viewport) => item.y < viewport.y + viewport.height
      && item.y + item.height > viewport.y;
    const isInitial = state => state.load?.label === 'Load History' && !state.load.disabled && state.reset?.disabled;
    const atLatest = s => {
      const last = hasItem(s, 'assistant-10');
      const ended = host === 'gpu' ? !active(s.end?.active) : s.viewport.offset >= s.viewport.maxOffset - 2;
      return ended && s.viewport.offset > 20 && last && intersects(last, s.viewport)
        && last.y + last.height <= s.viewport.y + s.viewport.height + 2;
    };
    const controls = await until(row, isInitial, 'enables load and disables reset');
    if (width === 320 && controls.viewport.offset < 2) await input(controls.viewport, 'wheel', controls.viewport.height * 8);
    const initial = await until(row, s => isInitial(s) && atLatest(s), 'shows the latest messages');
    assert.ok(!historyIds.slice(0, -5).some(id => initial.laidOutIds.includes(id)), `${host} earlier history starts without layout boxes`);
    assert.ok(normalize(initial.text).includes('End of Conversation'), `${host} recent end has its marker`);
    if (host !== 'gpu') assert.deepEqual(itemIds(initial), historyIds.slice(-5), `${host} initial history slice`);
    await input(initial.reset);
    const afterDisabledReset = await state(row);
    assert.ok(isInitial(afterDisabledReset) && !hasItem(afterDisabledReset, 'user-1'),
      `${host} disabled reset leaves the recent slice unchanged`);
    if (host !== 'gpu') assert.deepEqual(itemIds(afterDisabledReset), itemIds(initial));

    await input(afterDisabledReset.viewport, 'wheel', -Math.min(160, afterDisabledReset.viewport.offset / 2));
    const reading = await until(row, s => s.viewport.offset > 2 && s.viewport.offset < afterDisabledReset.viewport.offset - 10,
      'moves away from the latest messages');
    const anchor = [...reading.items].sort((a, b) => a.y - b.y)
      .find(part => historyIds.includes(part.id) && intersects(part, reading.viewport));
    assert.ok(anchor, `${host} has an identifiable message at the current reading position`);
    if (host === 'dom') {
      assert.ok(await read(`(() => {
        const region = document.querySelector('[data-slot=message-scroller-notice][role=status]');
        return region && getComputedStyle(region).display !== 'none'
          && region.getAttribute('aria-live') === 'polite' && region.textContent === '';
      })()`), 'the empty live region is mounted before loading');
    }
    await input(reading.load);
    const loaded = await until(row, s => {
      const retained = hasItem(s, anchor.id);
      return s.load?.label === 'History Loaded' && s.load.disabled && s.reset?.disabled === false
        && s.viewport.offset > reading.viewport.offset + 20 && retained
        && Math.abs((retained.y - s.viewport.y) - (anchor.y - reading.viewport.y)) < 3;
    }, 'prepends history without moving the message being read');
    if (host !== 'gpu') assert.deepEqual(itemIds(loaded), historyIds, `${host} all history rows restored`);
    const announced = await until(row, s => ['History loaded', 'Scroll up to see earlier messages.']
      .every(text => normalize(s.announcement).includes(text)), 'announces that earlier messages are available');
    if (host === 'dom' && width === 320) {
      const area = await read(`(() => {
        const el = document.querySelector('[data-slot=message-scroller-notice]');
        const {x,y,width,height} = el.getBoundingClientRect();
        const text = el.firstElementChild.lastElementChild;
        const original = text.textContent;
        text.textContent = Array(12).fill(original).join(' ');
        const wrapped = el.getBoundingClientRect();
        text.textContent = original;
        const load = document.querySelector('[data-slot=message-scroller-load]');
        const hint = load.nextElementSibling;
        const copy = hint.textContent;
        const whitespace = hint.style.whiteSpace;
        hint.style.whiteSpace = 'pre';
        hint.textContent = Array(7).fill('More history').join(String.fromCharCode(10));
        const tall = el.getBoundingClientRect();
        const button = load.getBoundingClientRect();
        hint.style.whiteSpace = whitespace;
        hint.textContent = copy;
        return {x,y,width,height,wrapped:wrapped.toJSON(),tall:tall.toJSON(),button:button.toJSON()};
      })()`);
      assert.ok(area.tall.bottom < area.button.top && area.tall.top >= announced.viewport.y
        && area.tall.bottom < area.y + area.height - 60,
        'the notice tracks a seven-line footer without covering its button');
      assert.ok(area.wrapped.height >= 150 && area.wrapped.y >= announced.viewport.y
        && Math.abs(area.wrapped.bottom - area.y - area.height) < 1,
        'wrapped feedback stays inside the viewport above the scroll-to-end button');
      assert.ok(area.y >= announced.viewport.y && area.y + area.height <= announced.viewport.y + announced.viewport.height);
      await input(area,'wheel',-50);
      const above = await until(row, s => s.viewport.offset < announced.viewport.offset - 20 && s.announcement,
        'wheel passes through visible feedback to the transcript');
      await input(above.end);
      await until(row, s => atLatest(s) && s.announcement, 'scroll-to-end remains reachable during feedback');
    }
    const restored = width === 840
      ? await until(row, s => normalize(s.announcement) === '' && s.load?.disabled && s.reset?.disabled === false,
        'dismisses the history notice without further input', 120)
      : announced;
    await input(restored.load);
    const afterDisabledLoad = await state(row);
    assert.ok(afterDisabledLoad.load.disabled && afterDisabledLoad.load.label === 'History Loaded'
      && !afterDisabledLoad.reset.disabled && hasItem(afterDisabledLoad, anchor.id),
      `${host} disabled load leaves the restored history unchanged`);
    if (host !== 'gpu') assert.deepEqual(itemIds(afterDisabledLoad), itemIds(loaded));

    await input(loaded.viewport);
    await key('Home', 36);
    const earlier = await until(row, s => {
      const first = hasItem(s, 'user-1');
      return s.viewport.offset < 2 && first && intersects(first, s.viewport);
    }, 'keyboard can read the earliest loaded turn');
    await input(earlier.viewport, 'wheel', earlier.viewport.height * 8);
    const latest = await until(row, atLatest, 'returns to the latest messages before resetting');
    await input(latest.reset);
    const reset = await until(row, s => isInitial(s) && !hasItem(s, 'user-1') && s.viewport.offset < 2
      && hasItem(s, 'assistant-6'), 'resets the recent slice to its start');
    if (host !== 'gpu') {
      assert.deepEqual(itemIds(reset), historyIds.slice(-5), `${host} reset restores the exact recent slice`);
    }
  }

  assert.equal(await read('document.documentElement.dataset.component'), 'message-scroller');
  if (process.argv.includes('--motion')) {
    await size(400);
    await verifyAnimation(400, true);
    // Exercise the real application startup with the system preference set.
    await cdp.send('Emulation.setEmulatedMedia', {features: [{name:'prefers-reduced-motion',value:'reduce'}]});
    await cdp.send('Page.navigate', {url:`http://127.0.0.1:${port}/${hosts[host]}?component=message-scroller&test=reduce#reduce`});
    let ready = false;
    for (let i=0; i<200 && !ready; i++) {
      await delay(100);
      ready = await read("location.hash === '#reduce' && document.documentElement.dataset.smoke === 'pass'").catch(() => false);
    }
    assert.ok(ready, 'reduced-motion page loaded');
    await size(400);
    const initial = await state('animation');
    await captureMessageMotion('animation','msg-1',() => input(control(initial,'Send Message')));
    await until('animation',s => s.log?.busy === 'false' && length(s,1) > 180,'streams with reduced motion');
    const samples = await read('window.messageMotion.stop()');
    assert.ok(samples.length > 0 && samples.every(f => f.opacity === 1 && f.scale === 1 && !f.translateX && !f.translateY && !f.blur),
      `${host} skips entry effects under reduced motion`);
    return;
  }
  await size(840);
  // Keep the command menu outside the transform. The target row is
  // measured in visual coordinates while the native scrollTop is local.
  const scaled = host === 'dom' && dir === 'rtl';
  if (scaled) {
    await read(`Object.assign(document.querySelector('.sample-id-commands [data-slot=message-scroller-viewport]').style,
      {flex:'0 0 100.25px', transformOrigin:'top center', transform:'scale(0.5)'}); true`);
  }
  const commands = await until('commands', s => s.viewport.offset > 0 && !active(s.end?.active), 'opens at the end');
  await input(commands.trigger);
  const menu = await until('commands', s => s.choices.length === commandLabels.length, 'opens command menu');
  assert.deepEqual(names(menu.choices), commandLabels, `${host} command menu order`);
  await key('Home', 36);
  await key('ArrowDown', 40);
  await key('Enter', 13);
  const jumped = await until('commands', s => {
    const target = s.items.find(item => item.id === 'command-compare');
    return s.choices.length === 0 && active(s.end?.active) && s.viewport.offset > 0
      && s.viewport.offset < commands.viewport.offset - 20 && target
      && target.y >= s.viewport.y - 2 && target.y <= s.viewport.y + 90;
  }, 'jumps to the selected comparison turn');
  assert.equal(normalize(jumped.end.label), 'Scroll to end', `${host} return button name`);
  if (scaled) {
    const target = jumped.items.find(row => row.id === 'command-compare');
    assert.ok(Math.abs(target.y - jumped.viewport.y - 10) <= 2, 'scaled jump respects local content padding');
  }
  await input(jumped.end);
  await until('commands', s => !active(s.end?.active) && s.viewport.offset > jumped.viewport.offset + 20,
    'returns to the latest messages');

  const visibility = await until('visibility', s => s.trigger && s.viewport.offset > 0
    && s.current === 'vis-checklist', 'outline starts at the latest anchor');
  assert.equal(normalize(visibility.trigger.label), 'Open transcript outline');
  await input(visibility.trigger, 'hover');
  const outline = await until('visibility', s => s.outline.length === outlineLabels.length, 'opens transcript outline on hover');
  assert.deepEqual(names(outline.outline), outlineLabels, `${host} outline order`);
  await mouse('mouseMoved', 2, 2);
  await until('visibility', s => s.outline.length === 0, 'closes the outline after pointer exit');
  await input(visibility.trigger, 'hover');
  const reopened = await until('visibility', s => s.outline.length === outlineLabels.length, 'reopens transcript outline');
  await input(reopened.outline[1]);
  await until('visibility', s => s.viewport.offset < visibility.viewport.offset - 20
    && s.current === 'vis-impact', 'marks the selected anchor current');
  await mouse('mouseMoved', 2, 2);
  await key('Escape', 27);
  await until('visibility', s => s.outline.length === 0, 'dismisses a focused outline with Escape');

  if (host !== 'reference') {
    // Press before the pointer dwell elapses. Activation should focus the
    // first turn, so Tab reaches the second turn and leaves the popup open.
    const current = await state('visibility');
    await input(current.end);
    await until('visibility', s => s.current === 'vis-checklist', 'returns to last turn');
    await until('visibility', s => !s.outline.length, 'starts with the outline closed');
    // A slow redraw can stretch a press past the hover delay, which would open
    // the outline and let the release close it. Hold the clock so only the press acts.
    await holdClock();
    try {
      await input(current.trigger, 'press');
      await until('visibility', s => s.outline.length === outlineLabels.length, 'press opens outline');
    } finally {
      await releaseClock();
    }
    await key('Tab', 9);
    await key('Enter', 13);
    await until('visibility', s => s.current === 'vis-impact', 'Tab and Enter select the second turn');
    await key('Escape', 27);
    await delay(810);
    await until('visibility', s => !s.outline.length, 'Escape suppresses a stationary pointer');
    await mouse('mouseMoved', 2, 2);
  }

  const status = level => until('scrollable', s => normalize(s.status) === statuses[level], `reports ${level}`);
  const top = await status('top');
  assert.ok(top.viewport.offset < 2 && active(top.end?.active), `${host} status and end button agree at top`);
  await input(top.viewport, 'wheel', 240);
  const middle = await status('middle');
  assert.ok(middle.viewport.offset > top.viewport.offset + 20, `${host} wheel moves the transcript`);
  await input(middle.end);
  const bottom = await status('bottom');
  assert.ok(bottom.viewport.offset > middle.viewport.offset && !active(bottom.end?.active), `${host} bottom status and return button agree`);
  await input(bottom.viewport);
  await key('Home', 36);
  await status('top');

  await verifyOpening(840);
  await verifyHistory(840);
  await verifyAnchoring(840);
  await verifyGroupChat(840);
  await verifyScriptedChats(840);
  await verifyPreviousContext(840);
  await verifyAnimation(840);

  await size(320);
  if (host !== 'reference') {
    const {trigger} = await state('visibility');
    assert.ok(trigger.x >= 0 && trigger.x + trigger.width <= 320, host + ' narrow outline is reachable');
    await input(trigger, 'hover');
    await until('visibility', s => s.outline.length === outlineLabels.length, 'opens narrow outline');
    await mouse('mouseMoved', 2, 2);
    await until('visibility', s => !s.outline.length, 'closes narrow outline');
    await cdp.send('Emulation.setTouchEmulationEnabled', {enabled:true, maxTouchPoints:1});
    const tap = async ({x,y,width,height}) => {
      await cdp.send('Input.dispatchTouchEvent', {type:'touchStart', touchPoints:[{x:x+width/2,y:y+height/2,id:1}]});
      await cdp.send('Input.dispatchTouchEvent', {type:'touchEnd', touchPoints:[]});
    };
    await tap(trigger);
    const opened = await until('visibility', s => s.outline.length === outlineLabels.length, 'opens outline with touch');
    await delay(410);
    await tap(opened.outline[0]);
    await until('visibility', s => s.current === 'vis-brief', 'touch selects the first turn');
    await tap({x:1,y:1,width:2,height:2});
    await until('visibility', s => !s.outline.length, 'touch outside closes outline');
    await cdp.send('Emulation.setTouchEmulationEnabled', {enabled:false});
  }
  const narrow = await status('top');
  await input(narrow.viewport, 'wheel', 160);
  const midway = await status('middle');
  if (host !== 'reference') {
    // At 320 px the bottom caption wraps to two lines. Wait for reflow
    // and verify that the final message is still fully readable.
    await input(midway.end);
    await status('bottom');
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
    const settled = await status('bottom');
    const last = settled.items.find(item => item.id === 'scrollable-12');
    assert.ok(last && last.y + last.height <= settled.viewport.y + settled.viewport.height + 1,
      host + ' narrow footer keeps the final row visible');
    assert.ok(!active(settled.end?.active), host + ' narrow end stays inactive');
  }
  await verifyOpening(320);
  await verifyHistory(320);
  await verifyAnchoring(320);
  await verifyGroupChat(320);
  await verifyScriptedChats(320);
  await verifyPreviousContext(320);
  await verifyAnimation(320);
}

async function verifyTallCanvas(cdp) {
  // Start with a short viewport. A full-document viewport masks growth bugs
  // because the canvas already occupies the whole page before its first draw.
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const limit = await read('navigator.gpu.requestAdapter().then(a => a.limits.maxTextureDimension2D)');
  const deviceScaleFactor = Math.ceil(limit / height) + 0.25;
  await cdp.send('Emulation.setDeviceMetricsOverride', {width:320, height:780, deviceScaleFactor, mobile:false});
  await cdp.send('Page.navigate', {url:`http://127.0.0.1:${port}/webgpu.html?component=message-scroller&dir=rtl#density`});
  let ready = false;
  for (let i = 0; i < 200 && !ready; i++) {
    await delay(100);
    ready = await read("location.hash === '#density' && document.documentElement.dataset.smoke === 'pass'").catch(() => false);
  }
  assert.ok(ready, 'standalone high-density canvas loaded');
  const metrics = await read(`(async () => {
    const canvas = document.querySelector('canvas');
    const frame = () => new Promise(requestAnimationFrame);
    await frame();
    await frame();
    window.scrollTo(0,document.documentElement.scrollHeight);
    await frame();
    return {css:canvas.clientHeight, physical:canvas.height, density:devicePixelRatio};
  })()`);
  assert.ok(metrics.css >= height && metrics.physical <= limit && height * metrics.density > limit,
    `full document fits the physical texture limit ${limit}: ${JSON.stringify(metrics)}`);
  const current = () => read(gpuState('scrollable'));
  const {viewport} = await current();
  const x = viewport.x + viewport.width/2, y = viewport.y + viewport.height/2;
  assert.ok(x > 0 && x < 320 && y > 0 && y < 780, 'final transcript is reachable');
  await cdp.send('Input.dispatchMouseEvent', {type:'mouseMoved', x, y});
  await cdp.send('Input.dispatchMouseEvent', {type:'mouseWheel', x, y, deltaX:0, deltaY:160});
  for (let i = 0; i < 60; i++) {
    if ((await current()).viewport.offset > viewport.offset + 20) return;
    await delay(50);
  }
  assert.fail('wheel reaches the final transcript at high pixel density');
}

try {
  const requested = process.argv.slice(2).filter(arg => arg !== '--motion');
  for (const [host, path] of Object.entries(hosts)) {
    if (requested.length && !requested.includes(host)) continue;
    if (process.env.VIEWER_HOST && host !== process.env.VIEWER_HOST) continue;
    for (const dir of process.argv.includes('--motion') ? ['ltr'] : ['ltr', 'rtl']) {
      const params = new URLSearchParams({component: 'message-scroller', dir, theme: dir === 'rtl' ? 'dark' : 'light'});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, async cdp => {
        await verify(cdp, host, dir);
        if (host === 'gpu' && dir === 'rtl') await verifyTallCanvas(cdp);
      });
    }
    const rate = process.env.CPU_THROTTLE;
    console.log('Verified Message Scroller', host, ...(rate ? [`at CPU throttle rate ${rate}`] : []));
  }
} finally {
  closeServer();
}
