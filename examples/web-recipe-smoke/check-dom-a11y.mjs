// Bounded #204 default-DOM keyboard/Chrome AX coverage; Node 22+, no dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

const root = fileURLToPath(new URL('../..', import.meta.url));
const output = resolve(root, 'target/dom-a11y-probe');
const pkg = resolve(root, process.env.CONTRAST_PKG_DIR || 'target/contrast-pkg');
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
await mkdir(output, { recursive: true });
// Serve the existing, unchanged Rust mount and consumer recipe, not mock controls.
const files = new Map(await Promise.all([
  ['/contrast.html', 'examples/web-recipe-smoke/contrast.html', 'text/html'],
  ['/styles.css', 'crates/web/styles.css', 'text/css'],
  ['/high-contrast.css', 'crates/web/high-contrast.css', 'text/css'],
  ['/pkg/web_recipe_smoke.js', resolve(pkg, 'web_recipe_smoke.js'), 'text/javascript'],
  ['/pkg/web_recipe_smoke_bg.wasm', resolve(pkg, 'web_recipe_smoke_bg.wasm'), 'application/wasm'],
].map(async ([url, path, type]) => [url, { body: await readFile(resolve(root, path)), type }])));
const server = createServer((request, response) => {
  const file = files.get(request.url);
  if (!file) return response.writeHead(404).end();
  response.writeHead(200, { 'Content-Type': file.type }).end(file.body);
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const url = `http://127.0.0.1:${server.address().port}/contrast.html`;
if (process.argv.includes('--serve')) {
  console.log(`Existing contrast mount: ${url}`);
  await new Promise(() => {});
}

const controls = [
  ['.contrast-switch', 'button', 'Toggle high contrast'],
  ['.save', 'button', 'Save changes'],
  ['.unavailable', 'button', 'Unavailable'],
  ['#normal-field', 'textbox', 'Editable text'],
  ['#placeholder-field', 'textbox', 'Placeholder text'],
  ['#invalid-field', 'textbox', 'Invalid value'],
  ['#disabled-field', 'textbox', 'Disabled value'],
  ['.choices button:first-child', 'radio', 'Map'],
  ['.choices button:last-child', 'radio', 'Inventory'],
  ['.disabled-choices button:first-child', 'radio', 'Map unavailable'],
  ['.disabled-choices button:last-child', 'radio', 'Inventory unavailable'],
];
const disabled = new Set([2, 6, 9, 10]);
const property = (node, name) => node.properties?.find(p => p.name === name)?.value.value;
const assertInvalid = node => assert.equal(property(node, 'invalid'), 'true', 'AX invalid field');
const ratio = (a, b) => {
  const luminance = value => {
    const rgb = value.match(/[\d.]+/g)?.map(Number);
    assert.equal(rgb?.length, 3, `opaque RGB required: ${value}`);
    return rgb.map(c => c / 255).map(c => c <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4)
      .reduce((sum, c, i) => sum + c * [.2126, .7152, .0722][i], 0);
  };
  const x = luminance(a), y = luminance(b);
  return (Math.max(x, y) + .05) / (Math.min(x, y) + .05);
};

let child, ws, stderr = '', nextId = 0;
const pending = new Map();
const profile = await mkdtemp(resolve(output, 'chrome-'));
const send = (method, params = {}) => new Promise((resolve, reject) => {
  const id = ++nextId;
  const timer = setTimeout(() => { pending.delete(id); reject(Error(`${method} timed out`)); }, 10000);
  pending.set(id, { resolve, reject, timer });
  ws.send(JSON.stringify({ id, method, params }));
});
const evaluate = async expression => {
  const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
  assert(!exceptionDetails, JSON.stringify(exceptionDetails));
  return result.value;
};
const key = async (key, code, windowsVirtualKeyCode, modifiers = 0, text) => {
  await send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode, modifiers, ...(text ? { text } : {}) });
  await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode, modifiers });
};
const tab = (back = false) => key('Tab', 'Tab', 9, back ? 8 : 0);
const space = () => key(' ', 'Space', 32, 0, ' ');
const evidence = { fixture: 'examples/web-recipe-smoke/contrast.html', backend: 'default DOM',
  scale: 'host CSS zoom (not native #179 UI scale)', cases: [], negativeControls: [] };
try {
  child = spawn(chrome, ['--headless=new', '--no-first-run', '--no-default-browser-check',
    '--window-size=1280,1050', '--disable-gpu', ...(process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean),
    '--remote-debugging-port=0', `--user-data-dir=${profile}`, 'about:blank']);
  child.stderr.on('data', data => { stderr += data; });
  let launchError, port;
  child.on('error', error => { launchError = error; });
  const deadline = Date.now() + 15000;
  while (!port && Date.now() < deadline) {
    if (launchError) throw launchError;
    assert(child.exitCode === null && child.signalCode === null, `Chrome exited: ${stderr}`);
    try { port = Number((await readFile(resolve(profile, 'DevToolsActivePort'), 'utf8')).split('\n')[0]); }
    catch (error) { if (error.code !== 'ENOENT') throw error; }
    if (!port) await delay(50);
  }
  assert(port, `Chrome startup timed out: ${stderr}`);
  const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(10000) })).json();
  ws = new WebSocket(pages.find(page => page.type === 'page').webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error('CDP connection timed out')), 10000);
    ws.addEventListener('open', () => { clearTimeout(timer); resolve(); }, { once: true });
    ws.addEventListener('error', () => { clearTimeout(timer); reject(Error('CDP connection failed')); }, { once: true });
  });
  ws.addEventListener('message', event => {
    const message = JSON.parse(event.data), call = pending.get(message.id);
    if (!call) return;
    pending.delete(message.id); clearTimeout(call.timer);
    if (message.error) call.reject(Error(JSON.stringify(message.error))); else call.resolve(message.result);
  });
  evidence.browser = await send('Browser.getVersion');
  await send('Page.enable');
  await send('Accessibility.enable'); // Stable AX ids through focus/state changes.
  for (const zoom of [1, 2]) {
    await evaluate("document.documentElement.dataset.smoke='navigating'");
    await send('Page.navigate', { url });
    const deadline = Date.now() + 30000;
    let ready;
    while (Date.now() < deadline) {
      ready = await evaluate('document.documentElement?.dataset.smoke');
      if (ready) break;
      await delay(50);
    }
    assert.equal(ready, 'ready', 'normal Rust Mikui mount completed');
    await evaluate(`document.body.style.zoom='${zoom}'; window.a11yEvents=[];
      for (const type of ['keydown','keyup','focusin','click','input'])
        document.addEventListener(type, e => window.a11yEvents.push({type:e.type,trusted:e.isTrusted,
          key:e.key,role:e.target.getAttribute('role'),name:e.target.id || e.target.textContent}));`);
    const { root: document } = await send('DOM.getDocument');
    const bindings = [];
    for (const [selector] of controls) {
      const { nodeId } = await send('DOM.querySelector', { nodeId: document.nodeId, selector });
      assert(nodeId, selector);
      bindings.push((await send('DOM.describeNode', { nodeId })).node.backendNodeId);
    }
    const test = { zoom, steps: [] };
    evidence.cases.push(test);
    let identities;
    const snapshot = async (label, focused, high, selected = 0) => {
      await delay(200); // Let the existing recipe's color transition settle.
      const tree = (await send('Accessibility.getFullAXTree')).nodes;
      const ax = bindings.map((id, i) => {
        const matches = tree.filter(n => n.backendDOMNodeId === id && !n.ignored);
        assert.equal(matches.length, 1, `${controls[i][0]} has exactly one exposed AX node`);
        return matches[0];
      });
      for (const [i, node] of ax.entries()) {
        assert.equal(node.role?.value, controls[i][1], `${label}: role ${controls[i][0]}`);
        assert.equal(node.name?.value, controls[i][2], `${label}: name ${controls[i][0]}`);
        assert.equal(property(node, 'disabled') === true, disabled.has(i), `${label}: disabled ${i}`);
        assert.equal(property(node, 'focusable') === true, !disabled.has(i), `${label}: focusable ${i}`);
        assert.equal(property(node, 'focused') === true, i === focused, `${label}: AX focus ${i}`);
      }
      assert.equal(property(ax[0], 'pressed'), String(high), 'AX setting pressed state');
      assertInvalid(ax[5]);
      for (const i of [3, 4, 6]) assert.equal(property(ax[i], 'invalid'), 'false');
      for (const [i, checked] of [[7, selected === 0], [8, selected === 1], [9, false], [10, true]])
        assert.equal(property(ax[i], 'checked'), String(checked), `AX checked ${i}`);
      const groups = [...new Set([7, 8, 9, 10].map(i => ax[i].parentId))]
        .map(id => tree.find(n => n.nodeId === id));
      assert.equal(groups.length, 2);
      for (const group of groups) {
        assert.equal(group?.role?.value, 'radiogroup'); assert.equal(group.ignored, false);
      }
      const ids = ax.map(n => [n.nodeId, n.backendDOMNodeId]);
      if (identities) assert.deepEqual(ids, identities, 'live preference/input changes preserve AX/DOM identity');
      else identities = ids;
      const dom = await evaluate(`(() => {
        const selectors=${JSON.stringify(controls.map(c => c[0]))};
        return {high:document.body.classList.contains('mikui-high-contrast'),
          focus:selectors.findIndex(s=>document.querySelector(s)===document.activeElement),
          events:document.querySelector('#events').textContent,
          styles:selectors.map(selector=>{
            const el=document.querySelector(selector),s=getComputedStyle(el),r=el.getBoundingClientRect();
            let ancestor=el,fill=s.backgroundColor;
            while ((fill==='transparent'||fill==='rgba(0, 0, 0, 0)')&&ancestor.parentElement) {
              ancestor=ancestor.parentElement;fill=getComputedStyle(ancestor).backgroundColor;
            }
            return {color:s.color,fill,opacity:s.opacity,font:s.fontFamily,
              outline:s.outlineColor,outlineStyle:s.outlineStyle,outlineWidth:s.outlineWidth,shadow:s.boxShadow,
              focusVisible:el.matches(':focus-visible'),value:el.value,
              rect:{x:r.x+scrollX,y:r.y+scrollY,width:r.width,height:r.height}};
          })};
      })()`);
      assert.equal(dom.high, high);
      assert.equal(dom.focus, focused, 'DOM and AX agree on keyboard focus');
      for (const i of [3, 4, 5, 6]) assert.equal(ax[i].value?.value ?? '', dom.styles[i].value, 'AX exposes current text value');
      if (focused >= 0) {
        const s = dom.styles[focused];
        assert(s.focusVisible, 'trusted keyboard focus is visibly indicated');
        assert(s.rect.width > 0 && s.rect.height > 0, 'focused target has layout');
        if (high) {
          assert.equal(s.outlineStyle, 'solid'); assert.equal(s.outlineWidth, '2px');
          assert(ratio(s.outline, 'rgb(0, 0, 0)') >= 3, 'focus contrast');
        } else if ([3, 4, 5].includes(focused)) {
          assert(s.shadow.includes('3px'), 'ordinary TextField keeps the shipped focus ring');
        } else {
          assert(s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0, 'ordinary native button keeps its UA outline');
        }
      }
      if (high) for (const s of dom.styles) {
        assert.equal(s.opacity, '1'); assert(ratio(s.color, s.fill) >= 7, 'high contrast text remains readable');
      }
      // Retain Chrome's actual AX nodes, with ids, properties and name sources.
      const step = { label, focused, high, selected, ax, groups, dom };
      test.steps.push(step);
      return step;
    };
    const mounted = await snapshot('mounted', -1, false);
    if (zoom === 2) mounted.dom.styles.forEach((s, i) => {
      assert(Math.abs(s.rect.height / zoom - evidence.cases[0].steps[0].dom.styles[i].rect.height) < .1,
        'CSS zoom scales control height consistently');
    });
    await tab();
    const standard = await snapshot('setting-focused-standard', 0, false);
    for (const high of [false, true]) {
      if (high) await space();
      const setting = await snapshot(`setting-${high}`, 0, high);
      assert.deepEqual(setting.dom.styles.map(s => s.rect), standard.dom.styles.map(s => s.rect), 'contrast preserves layout');
      assert.deepEqual(setting.dom.styles.map(s => s.font), standard.dom.styles.map(s => s.font), 'contrast preserves fonts');
      await tab(); await snapshot(`save-focus-${high}`, 1, high);
      await key('Enter', 'Enter', 13, 0, '\r');
      const saved = await snapshot(`save-action-${high}`, 1, high);
      assert.equal(saved.dom.events.split('save;').length - 1, high ? 2 : 1, 'one Rust Press callback per trusted Enter');
      await tab(); await snapshot(`skip-disabled-button-${high}`, 3, high);
      const typed = high ? 'B' : 'A';
      await key(typed, high ? 'KeyB' : 'KeyA', high ? 66 : 65, 0, typed);
      const edited = await snapshot(`edit-value-${high}`, 3, high);
      assert.equal(edited.ax[3].value.value, typed, 'trusted typing replaces the Tab-selected value');
      await tab(); await snapshot(`placeholder-focus-${high}`, 4, high);
      await tab(); await snapshot(`invalid-focus-${high}`, 5, high);
      await tab(); await snapshot(`skip-disabled-field-${high}`, 7, high);
      await tab(); await snapshot(`inventory-focus-${high}`, 8, high);
      await space();
      const chosen = await snapshot(`inventory-action-${high}`, 8, high, 1);
      assert.equal(chosen.dom.events.split('choice:1;').length - 1, high ? 2 : 1, 'one Rust selection callback per Space');
      // Current SegmentedSelect supports Tab/Space, not APG arrow roving.
      // Chrome may put a Tab stop on its own chrome at the document boundary.
      // Permit only that boundary or the first control, never a disabled stop.
      await tab();
      if (await evaluate('document.activeElement === document.body')) {
        await snapshot(`document-boundary-${high}`, -1, high, 1);
        await tab();
      }
      await snapshot(`skip-disabled-group-${high}`, 0, high, 1);
      await tab(true);
      if (await evaluate('document.activeElement === document.body')) {
        await snapshot(`reverse-document-boundary-${high}`, -1, high, 1);
        await tab(true);
      }
      await snapshot(`reverse-skip-disabled-group-${high}`, 8, high, 1);
      await tab(true); await space(); await snapshot(`map-action-${high}`, 7, high);
      for (const i of [5, 4, 3, 1, 0]) {
        await tab(true); await snapshot(`reverse-focus-${high}-${i}`, i, high);
      }
    }
    await space();
    const restored = await snapshot('restored-standard', 0, false);
    assert.deepEqual(restored.dom.styles, standard.dom.styles.map((s, i) => i === 3 ? { ...s, value: 'B' } : s), 'restore original visual recipe, keep edited value');

    // Break semantics on the live mounted control; do not make a mock tree.
    // Fetch fresh Chrome AX output and run the same semantic expectation.
    await evaluate(`document.querySelector('#invalid-field').removeAttribute('aria-invalid')`);
    await delay(200);
    const broken = (await send('Accessibility.getFullAXTree')).nodes.find(n => n.backendDOMNodeId === bindings[5] && !n.ignored);
    assert(broken, 'negative control remains exposed');
    assert.throws(() => assertInvalid(broken),
      { code: 'ERR_ASSERTION' }, 'missing invalid semantics must be rejected');
    evidence.negativeControls.push({ zoom, mutation: 'remove aria-invalid from live #invalid-field', ax: broken, rejected: true });
    await evaluate(`document.querySelector('#invalid-field').setAttribute('aria-invalid','true')`);
    await snapshot('negative-control-recovered', 0, false);
    test.events = await evaluate('window.a11yEvents');
    assert(test.events.length > 0 && test.events.every(e => e.trusted), 'all observed input/focus/click events are trusted');
    assert(!restored.dom.events.includes('disabled;'), 'disabled Rust callback stays silent');
    assert.equal(restored.dom.events, 'save;choice:1;choice:0;save;choice:1;choice:0;', 'exact bounded Rust action sequence');
    await evaluate('localStorage.clear()'); // Next scale gets a fresh normal mount.
  }
  evidence.status = 'pass';
  await writeFile(resolve(output, 'measurements.json'), JSON.stringify(evidence, null, 2) + '\n');
  console.log(`PASS: default DOM AX roles/names/states/identity, trusted keyboard focus/actions, 1x/2x standard/high contrast, live semantic negative controls (${evidence.browser.product})`);
} catch (error) {
  const blocked = stderr.includes('file system sandbox blocked');
  evidence.status = blocked ? 'blocked' : 'failed';
  // Keep diagnostics public and small; Chrome stderr can contain host paths.
  evidence.failure = { name: error.name, code: error.code,
    reason: blocked ? 'Chrome framework library load denied by filesystem sandbox'
      : 'Probe failed; see assertion in terminal. Partial AX observations retained.' };
  await writeFile(resolve(output, 'measurements.json'), JSON.stringify(evidence, null, 2) + '\n');
  throw error;
} finally {
  if (ws?.readyState === WebSocket.OPEN) await send('Browser.close').catch(() => {});
  ws?.close();
  for (const call of pending.values()) { clearTimeout(call.timer); call.reject(Error('browser closed')); }
  if (child && child.exitCode === null && child.signalCode === null) {
    const exited = new Promise(resolve => child.once('exit', resolve));
    child.kill(); await Promise.race([exited, delay(1500)]);
    if (child.exitCode === null && child.signalCode === null) { child.kill('SIGKILL'); await exited; }
  }
  // Chrome helper processes can still write to the profile after the browser exits.
  await rm(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  server.close();
}
