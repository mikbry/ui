// Verify the pinned Marker examples and their native actions in each host.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = new Map();
let height = 0;
for (const row of JSON.parse(readFileSync(new URL('./viewer-marker-rows.json', import.meta.url)))) {
  rows.set(row.id, {top: height, end: height + row.height});
  height += row.height;
}

const link = 'View the pull request';
const button = 'Revert this change';
const destination = '#links-and-buttons';
const toast = 'You clicked the revert button';
const examples = {
  demo: [
    {text: 'Switched to a new branch', icon: true},
    {text: 'Thinking...', icon: true, spinner: true, shimmer: true, role: 'status'},
    {text: 'Conversation compacted', variant: 'separator'},
    {text: 'Explored 4 files', icon: true},
  ],
  variants: [
    {text: 'A default marker for inline notes.'},
    {text: 'A separator marker', variant: 'separator'},
    {text: 'A border marker for row boundaries.', variant: 'border'},
  ],
  status: [
    {text: 'Compacting conversation', icon: true, spinner: true, role: 'status'},
    {text: 'Running tests', variant: 'separator', icon: true, spinner: true, role: 'status'},
  ],
  shimmer: [
    {text: 'Thinking...', shimmer: true, role: 'status'},
    {text: 'Reading 4 files', variant: 'separator', shimmer: true, role: 'status'},
  ],
  separator: [
    {text: 'Today', variant: 'separator'},
    {text: 'Worked for 42s', variant: 'separator'},
    {text: 'Conversation compacted', variant: 'separator'},
  ],
  border: [
    {text: 'Switched to release-candidate', variant: 'border', icon: true},
    {text: 'Reviewed 8 related files', variant: 'border', icon: true},
    {text: 'Opened implementation notes', variant: 'border', icon: true},
  ],
  icon: [
    {text: 'Switched to a new branch', icon: true},
    {text: 'Explored 4 files', variant: 'separator', icon: true},
    {text: 'Syncing completed', icon: true, stacked: true},
  ],
  'link-button': [
    {text: link, role: 'link', icon: true},
    {text: button, role: 'button', icon: true},
  ],
};

function rowSelector(id) {
  return `:is(.sample-id-${id},[data-example="${id}"])`;
}

function containedBy(outer, inner) {
  return inner.x >= outer.x - 1 && inner.x + inner.width <= outer.x + outer.width + 1
    && inner.y >= outer.y - 1 && inner.y + inner.height <= outer.y + outer.height + 1;
}

function domMarkers(selector) {
  return `[...document.querySelectorAll(${JSON.stringify(selector + ' [data-slot=marker]')})].map(root => {
    const caption = root.querySelector('[data-slot=marker-content]');
    const icon = root.querySelector('[data-slot=marker-icon]');
    const before = getComputedStyle(root, '::before'), after = getComputedStyle(root, '::after');
    const style = getComputedStyle(root);
    const variant = root.getAttribute('data-variant');
    const rect = element => element?.getBoundingClientRect().toJSON();
    const lines = [...root.querySelectorAll('[data-slot=marker-line]')]
      .filter(line => rect(line).width > 0 && rect(line).height > 0);
    return {
      rect: rect(root),
      caption: rect(caption),
      text: caption?.textContent.trim(),
      role: root.getAttribute('role') || ({A:'link', BUTTON:'button'})[root.tagName] || null,
      icon: rect(icon),
      decorative: icon?.getAttribute('aria-hidden') === 'true',
      spinner: Boolean(icon?.querySelector('[data-slot=spinner], .mikui-spinner')),
      shimmer: Boolean(caption && getComputedStyle(caption).animationName !== 'none'),
      dividerCount: lines.length || Number(before.content !== 'none' && parseFloat(before.height) > 0)
        + Number(after.content !== 'none' && parseFloat(after.height) > 0),
      border: parseFloat(style.borderBlockEndWidth) > 0 ||
        (variant === 'border' && lines.length === 1 && rect(lines[0]).y > rect(caption).y),
      variant
    };
  })`;
}

function canvasMarkers(controls, elements, row) {
  const {top, end} = rows.get(row);
  return controls.filter(part => part.slot === 'marker' && top <= part.y && part.y < end)
    .sort((a, b) => a.y - b.y)
    .map(rect => {
      const parts = controls.filter(part => part !== rect && containedBy(rect, part));
      const caption = parts.find(part => part.slot === 'marker-content');
      const icon = parts.find(part => part.slot === 'marker-icon');
      const text = elements.find(part => part.kind === 'text' && containedBy(rect, part));
      const lines = parts.filter(part => part.slot === 'marker-line' && part.width > 0 && part.height > 0);
      return {
        rect, caption, icon, text: text?.text,
        role: rect.role ?? (['status', 'button', 'link'].includes(rect.kind) ? rect.kind : null),
        variant: rect.variant,
        decorative: icon?.hidden === 'true' || icon?.hidden === true,
        spinner: parts.some(part => part.kind === 'spinner' || part.slot === 'spinner'),
        shimmer: Boolean(caption?.shimmer),
        dividerCount: lines.length,
        border: rect.variant === 'border' && lines.length === 1 && lines[0].y > caption?.y,
      };
    });
}

async function until(probe, condition, message) {
  let result;
  for (let attempt = 0; attempt < 40; attempt++) {
    result = await probe();
    if (condition(result)) return result;
    await delay(50);
  }
  assert.fail(`${message}: ${JSON.stringify(result)}`);
}

async function press(cdp, key, code, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key, code, windowsVirtualKeyCode,
      text: type === 'keyDown' ? ({Enter: '\r', Space: ' '})[code] : undefined,
    });
  }
}

async function click(cdp, rect) {
  assert.ok(rect?.width > 0 && rect.height > 0, 'visible Marker target');
  const x = rect.x + rect.width / 2;
  const y = rect.y + rect.height / 2;
  for (const type of ['mousePressed', 'mouseReleased']) {
    await cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1});
  }
}

async function verify(cdp, host, theme, direction) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const canvas = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.${name}()))`);
  const context = `${host} ${theme} ${direction}`;
  if (host === 'reference') await read(`document.documentElement.dir = ${JSON.stringify(direction)}`);
  assert.equal(await read("Boolean(document.querySelector('html.dark, body.dark'))"), theme === 'dark', context);
  if (gpu) {
    const red = await read("Number(document.documentElement.dataset.canvasBackgroundColor.split(',')[0])");
    assert.equal(red < 0.5, theme === 'dark', context + ' canvas background');
  }
  let action;
  // The pinned separator refuses to wrap at 160px. Mik/ui should
  // still keep its caption inside the row when side lines collapse.
  for (const width of host === 'reference' ? [840, 320] : [840, 160, 320]) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width, height: height + 32, deviceScaleFactor: 1, mobile: false,
    });
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
    assert.equal(await read('document.documentElement.scrollWidth'), width, context + ' horizontal fit');
    if (host === 'dom' && width === 160) {
      const fits = await read(`(() => {
        const marker = document.querySelector('[data-variant=separator][data-slot=marker]');
        const caption = marker.querySelector('[data-slot=marker-content]');
        const original = caption.textContent;
        try {
          caption.textContent = 'W'.repeat(40);
          const outer = marker.getBoundingClientRect(), inner = caption.getBoundingClientRect();
          return inner.left >= outer.left && inner.right <= outer.right &&
            caption.scrollWidth <= caption.clientWidth && inner.height > 40;
        } finally { caption.textContent = original; }
      })()`);
      assert.ok(fits, context + ' long separator captions wrap inside narrow rows');
    }
    const controls = gpu ? await canvas('debug_example_controls') : [];
    const elements = gpu ? await canvas('debug_example_elements') : [];
    for (const [id, expected] of Object.entries(examples)) {
      const actual = gpu
        ? canvasMarkers(controls, elements, id)
        : await read(domMarkers(rowSelector(id)));
      const scope = `${context} ${width}px ${id}`;
      assert.deepEqual(actual.map(marker => marker.text), expected.map(marker => marker.text), scope);
      for (const [index, {text, variant = 'default', icon, spinner, shimmer, role = null, stacked}] of expected.entries()) {
        const marker = actual[index];
        const details = `${scope} ${text}`;
        const {rect, caption} = marker;
        const {top, end} = rows.get(id);
        assert.ok(rect.width > 0 && rect.height > 0 &&
          containedBy({x: 0, y: top, width, height: end - top}, rect), details + ' row bounds');
        assert.ok(caption && containedBy(rect, caption), details + ' named content');
        assert.equal(marker.variant, variant, details + ' variant');
        assert.equal(marker.role, role, details + ' role');
        assert.equal(Boolean(marker.icon), Boolean(icon), details + ' named icon');
        assert.equal(marker.spinner, Boolean(spinner), details + ' spinner');
        assert.equal(marker.shimmer, Boolean(shimmer), details + ' shimmer');
        if (variant === 'separator' && width >= 320) {
          assert.equal(marker.dividerCount, 2, details + ' both divider lines');
        }
        if (variant === 'border') {
          assert.equal(marker.border, true, details + ' bottom border');
        }
        if (icon) {
          assert.ok(marker.decorative, details + ' icon hidden from assistive technology');
          assert.ok(containedBy(rect, marker.icon), details + ' icon bounds');
          if (stacked) {
            assert.ok(marker.icon.y + marker.icon.height <= caption.y + 1, details + ' stacked order');
          } else {
            assert.equal(marker.icon.x > caption.x, direction === 'rtl', details + ' inline order');
          }
        }
        if (text === button) action = rect;
      }
    }
  }

  await cdp.send('Emulation.setEmulatedMedia', {features: [{name:'prefers-reduced-motion', value:'reduce'}]});
  await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
  if (gpu) {
    const snapshot = () => cdp.send('Page.captureScreenshot', {format:'png',clip:{x:0,y:0,width:320,height:rows.get('demo').end,scale:1}}).then(s=>s.data);
    const first = await snapshot();
    await delay(180);
    assert.ok(first === await snapshot(), context + ' reduced motion stops animation');
  } else {
    const noMotion = await read(domMarkers(rowSelector('shimmer')));
    assert.ok(noMotion.every(m=>!m.shimmer), context + ' reduced motion stops shimmer');
  }

  if (host === 'dom') {
    const decoration = await read(`(() => {
      const link = document.querySelector('a[href="#links-and-buttons"]');
      const caption = link.querySelector('[data-slot=marker-content]');
      return [getComputedStyle(link).textDecorationLine, getComputedStyle(caption).textDecorationLine,
        getComputedStyle(caption).textUnderlineOffset];
    })()`);
    assert.deepEqual(decoration, ['none', 'underline', '3px'], context + ' single caption underline');
  }
  const anchorSelector = `a[href="${destination}"]`;
  const anchor = async () => read(`(() => {
    const a = document.querySelector(${JSON.stringify(anchorSelector)});
    if (!a) return null;
    return {...a.getBoundingClientRect().toJSON(), name: a.getAttribute('aria-label') || a.textContent.trim(),
      target: a.target, focused: a === document.activeElement};
  })()`);
  const destinationTop = await read(`document.getElementById(${JSON.stringify(destination.slice(1))})?.getBoundingClientRect().top`);
  assert.equal(destinationTop, rows.get('link-button').top, context + ' destination matches the row');
  const nativeLink = await until(anchor, result => result?.width > 0, context + ' native fragment link');
  assert.equal(nativeLink.name, link, context + ' link name');
  assert.equal(nativeLink.target, '', context + ' same-page destination');
  if (theme === 'dark') {
    for (let i = 0; i < 10 && !(await anchor())?.focused; i++) await press(cdp, 'Tab', 'Tab', 9);
    assert.ok((await anchor())?.focused, context + ' Tab reaches link');
    await press(cdp, 'Enter', 'Enter', 13);
  } else {
    await click(cdp, nativeLink);
  }
  await until(() => read('location.hash'), value => value === destination, context + ' fragment navigation');

  assert.ok(await read('document.querySelector(":target")?.id === location.hash.slice(1)'), context + ' live fragment target');
  if (theme === 'dark') {
    // Following the native fragment moves the sequential focus start to
    // the row. The first Tab can land back on its first control.
    await press(cdp, 'Tab', 'Tab', 9);
    if ((await anchor())?.focused) await press(cdp, 'Tab', 'Tab', 9);
    const focused = () => gpu
      ? read("import('./pkg-canvas/shadcn_parity.js').then(m=>m.debug_focused_control())")
      : read("document.activeElement?.textContent.trim() || ''");
    await until(focused, value => value.includes(button), context + ' Tab reaches action after link');
    await press(cdp, ' ', 'Space', 32);
  } else {
    if (gpu) {
      const offset = await read("document.querySelector('canvas').getBoundingClientRect().toJSON()");
      action = {...action, x: action.x + offset.x, y: action.y + offset.y};
    }
    await click(cdp, action);
  }
  await until(
    () => read(`[...document.querySelectorAll('[data-sonner-toast], .mikui-toast-viewport li')]
      .some(el=>el.getClientRects().length && el.textContent.includes(${JSON.stringify(toast)}))`),
    Boolean,
    context + ' shows a real toast',
  );
}

try {
  const selected = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (selected.length && !selected.includes(host)) continue;
    for (const theme of ['light', 'dark']) {
      const params = new URLSearchParams({component: 'marker', theme});
      const direction = theme === 'dark' ? 'rtl' : 'ltr';
      params.set('dir', direction);
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, theme, direction));
    }
    console.log('Verified Marker', host);
  }
} finally {
  closeServer();
}
