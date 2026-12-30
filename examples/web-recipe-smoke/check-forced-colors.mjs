// #204 DOM forced-colors regression. Node 22+, Chrome, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, 'target/forced-colors-probe');
await mkdir(target, { recursive: true });
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
await readFile(resolve(root, 'target/forced-colors-pkg/web_recipe_smoke_bg.wasm'));
const html = await readFile(new URL('./forced-colors.html', import.meta.url), 'utf8');
const css = await readFile(resolve(root, 'crates/web/styles.css'), 'utf8');
// Remove only the new selected-state rule, preserving the rest of the real CSS.
const selectedRule = /:where\(\.segmented-select-option\[aria-checked="true"\]\) \{\s*text-decoration-line: underline;[^}]+\}/g;
assert.equal([...css.matchAll(selectedRule)].length, 1, 'one forced-colors selection rule');
const oldCSS = css.replace(selectedRule, '');
const server = createServer(async (request, response) => {
  try {
    const url = new URL(request.url, 'http://localhost');
    if (url.pathname === '/forced-colors.html') {
      response.setHeader('Content-Type', 'text/html');
      response.end(url.searchParams.has('regressed') ? html.replace('/styles.css', '/styles.css?regressed') : html);
    } else if (url.pathname === '/styles.css') {
      response.setHeader('Content-Type', 'text/css');
      response.end(url.searchParams.has('regressed') ? oldCSS : css);
    } else if (['/pkg/web_recipe_smoke.js', '/pkg/web_recipe_smoke_bg.wasm'].includes(url.pathname)) {
      response.setHeader('Content-Type', url.pathname.endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
      response.end(await readFile(resolve(root, 'target/forced-colors-pkg', url.pathname.split('/').pop())));
    } else response.writeHead(404).end();
  } catch (error) { response.writeHead(500).end(String(error)); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

async function run(regressed = false) {
  const dir = await mkdtemp(resolve(target, 'chrome-'));
  let stderr = '', ws, child;
  const pending = new Map();
  let nextId = 0;
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++nextId;
    const timer = setTimeout(() => { pending.delete(id); reject(Error(`${method} timed out`)); }, 10000);
    pending.set(id, { resolve, reject, timer });
    ws.send(JSON.stringify({ id, method, params }));
  });
  const evaluate = async expression => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true });
    assert(!exceptionDetails, JSON.stringify(exceptionDetails));
    return result.value;
  };
  try {
    child = spawn(chrome, ['--headless=new', '--disable-component-update', '--disable-background-networking', '--no-first-run', '--no-default-browser-check',
      '--disable-gpu', '--remote-debugging-port=0', `--user-data-dir=${dir}`, 'about:blank']);
    child.stderr.on('data', data => { stderr += data; });
    let launchError;
    child.on('error', error => { launchError = error; });
    let port;
    const deadline = Date.now() + 15000;
    while (!port && Date.now() < deadline) {
      if (launchError) throw launchError;
      assert(child.exitCode === null && child.signalCode === null, `Chrome exited: ${stderr}`);
      try { port = Number((await readFile(resolve(dir, 'DevToolsActivePort'), 'utf8')).split('\n')[0]); }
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
    const browser = (await send('Browser.getVersion')).product;
    await send('Page.navigate', { url: `${origin}/forced-colors.html${regressed ? '?regressed' : ''}` });
    let ready;
    const mountDeadline = Date.now() + 30000;
    while (Date.now() < mountDeadline) {
      ready = await evaluate('document.documentElement.dataset.smoke');
      if (ready) break;
      await delay(100);
    }
    assert.equal(ready, 'ready', await evaluate('document.body.innerText'));
    const evidence = [];
    const sample = async () => evaluate(`(() => {
      const styles = [...document.querySelectorAll('.segmented-select-option')].map(button => {
        const s = getComputedStyle(button), r = button.getBoundingClientRect();
        let element = button, fill = s.backgroundColor;
        while (fill.endsWith(', 0)') && element.parentElement) {
          element = element.parentElement; fill = getComputedStyle(element).backgroundColor;
        }
        return { label: button.textContent, checked: button.getAttribute('aria-checked'), disabled: button.disabled,
          decoration: s.textDecorationLine, thickness: s.textDecorationThickness, offset: s.textUnderlineOffset,
          color: s.color, decorationColor: s.textDecorationColor, fill, font: s.fontFamily,
          adjust: s.forcedColorAdjust, opacity: s.opacity, outline: s.outlineStyle,
          outlineWidth: s.outlineWidth, outlineColor: s.outlineColor, focused: button === document.activeElement,
          focusVisible: button.matches(':focus-visible'), x: r.x, y: r.y, width: r.width, height: r.height };
      });
      return { forced: matchMedia('(forced-colors: active)').matches,
        preferred: matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light',
        author: document.body.classList.contains('dark') ? 'dark' : 'light', styles };
    })()`);
    const emulate = async (forced, preferred, author) => {
      await send('Emulation.setEmulatedMedia', { features: [
        { name: 'forced-colors', value: forced ? 'active' : 'none' },
        { name: 'prefers-color-scheme', value: preferred },
      ] });
      await evaluate(`document.body.classList.toggle('dark', ${author === 'dark'})`);
      // Allow the existing 150ms background transition to finish.
      await delay(200);
      const state = await sample();
      assert.equal(state.forced, forced);
      assert.equal(state.preferred, preferred);
      assert.equal(state.author, author);
      for (const [index, style] of state.styles.entries()) {
        assert.equal(style.font, index < 2 ? 'Georgia, serif' : 'fantasy', 'consumer/HUD fonts survive');
        assert.equal(style.adjust, 'auto', 'UA palette remains enabled');
        assert.equal(style.decoration, forced && style.checked === 'true' && !regressed ? 'underline' : 'none',
          'visible selection cue follows real ARIA state only in forced colors');
        if (style.decoration === 'underline') {
          assert.equal(style.thickness, '2px');
          assert.equal(style.decorationColor, style.color, 'underline uses UA foreground');
        }
      }
      if (!forced) {
        assert.equal(state.styles[0].fill, author === 'dark' ? 'rgb(68, 68, 68)' : 'rgb(221, 221, 221)', 'authored selected fill');
        assert.equal(state.styles[0].color, author === 'dark' ? 'rgb(255, 255, 255)' : 'rgb(17, 17, 17)', 'authored selected text');
        assert.equal(state.styles[1].fill, author === 'dark' ? 'rgb(24, 24, 27)' : 'rgb(255, 255, 255)', 'authored surface');
      } else assert.equal(state.styles[0].fill, state.styles[1].fill, 'forced palette flattens selected fill');
      evidence.push(state);
      return state;
    };
    // Opposed OS preferences prove light/dark remains author-controlled.
    for (const author of ['light', 'dark']) {
      const preferred = author === 'light' ? 'dark' : 'light';
      const before = await emulate(false, preferred, author);
      const forced = await emulate(true, preferred, author);
      for (let i = 0; i < before.styles.length; i++) {
        for (const dimension of ['x', 'y', 'width', 'height']) assert.equal(forced.styles[i][dimension], before.styles[i][dimension], 'no layout shift');
      }
      const shot = await send('Page.captureScreenshot', { format: 'png' });
      await writeFile(resolve(target, `${regressed ? 'regressed' : 'fixed'}-${author}.png`), Buffer.from(shot.data, 'base64'));
      const restored = await emulate(false, preferred, author);
      assert.deepEqual(restored.styles.map(s => [s.fill, s.color, s.font]), before.styles.map(s => [s.fill, s.color, s.font]),
        'removing forced colors restores authored appearance');
    }
    if (regressed) {
      // The exact selected-cue assertion used above must reject the old CSS.
      await emulate(true, 'light', 'light');
      assert.throws(() => assert.equal(evidence.at(-1).styles[0].decoration, 'underline'),
        { code: 'ERR_ASSERTION' }, 'negative control must fail the selected-cue assertion');
      return { browser, negativeControl: 'old CSS loses visible selected cue', evidence };
    }
    await emulate(true, 'dark', 'light');
    const key = async (key, code, windowsVirtualKeyCode) => {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode });
    };
    // Trusted Tab changes focus without changing selection; keep the two cues distinct.
    await key('Tab', 'Tab', 9);
    await key('Tab', 'Tab', 9);
    let state = await sample();
    assert(state.styles[1].focused && state.styles[1].focusVisible, 'keyboard focus on unchecked option');
    assert(state.styles[1].outline !== 'none' && parseFloat(state.styles[1].outlineWidth) > 0, 'UA focus outline retained');
    assert.notEqual(state.styles[1].outlineColor, state.styles[1].fill, 'focus outline contrasts with surface');
    assert.equal(state.styles[0].decoration, 'underline', 'checked cue separate from keyboard focus');
    const keyboardFocus = state;
    const focusShot = await send('Page.captureScreenshot', { format: 'png' });
    await writeFile(resolve(target, 'fixed-keyboard.png'), Buffer.from(focusShot.data, 'base64'));
    await key(' ', 'Space', 32);
    state = await sample();
    assert.deepEqual(state.styles.slice(0, 2).map(s => [s.checked, s.decoration]), [['false', 'none'], ['true', 'underline']]);
    assert.equal(await evaluate('document.querySelector("#events").textContent'), 'enabled:1;', 'Space dispatches Rust callback once');
    const click = async style => {
      const x = style.x + style.width / 2, y = style.y + style.height / 2;
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 });
    };
    await click(state.styles[2]);
    assert.equal(await evaluate('document.querySelector("#events").textContent'), 'enabled:1;', 'disabled click blocked');
    const disabled = (await sample()).styles.slice(2);
    assert(disabled.every(s => s.disabled && !s.focused && s.opacity === '0.5'));
    assert.deepEqual(disabled.map(s => s.checked), ['false', 'true']);
    await click(state.styles[0]);
    state = await sample();
    assert.deepEqual(state.styles.slice(0, 2).map(s => [s.checked, s.decoration]), [['true', 'underline'], ['false', 'none']]);
    assert.equal(await evaluate('document.querySelector("#events").textContent'), 'enabled:1;enabled:0;', 'pointer selection reverses cue');
    const tree = (await send('Accessibility.getFullAXTree')).nodes.filter(n => n.role?.value === 'radio');
    const accessibility = tree.map(n => ({ name: n.name.value,
      checked: n.properties.find(p => p.name === 'checked')?.value.value,
      disabled: n.properties.find(p => p.name === 'disabled')?.value.value ?? false }));
    assert.deepEqual(accessibility, [
      { name: 'Map', checked: 'true', disabled: false }, { name: 'Inventory', checked: 'false', disabled: false },
      { name: 'HUD map', checked: 'false', disabled: true }, { name: 'HUD inventory', checked: 'true', disabled: true },
    ], 'Chromium accessibility states match visible cues');
    await evaluate('document.querySelector(".enabled").classList.add("consumer-override")');
    assert((await sample()).styles.slice(0, 2).every(s => s.decoration === 'overline'), 'unlayered consumer override wins');
    return { browser, evidence, keyboardFocus, interaction: state, accessibility };
  } finally {
    // Close via CDP first: some test hosts allow browser IPC but not signals.
    if (ws?.readyState === WebSocket.OPEN) await send('Browser.close').catch(() => {});
    for (const call of pending.values()) { clearTimeout(call.timer); call.reject(Error('CDP closed')); }
    ws?.close();
    if (child?.pid && child.exitCode === null && child.signalCode === null) {
      const exited = new Promise(resolve => child.once('exit', resolve));
      await Promise.race([exited, delay(3000)]);
      if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL');
    }
    await rm(dir, { recursive: true, force: true });
  }
}

try {
  const report = [await run(true), await run()];
  await writeFile(resolve(target, 'report.json'), JSON.stringify(report, null, 2));
  console.log('PASS forced-colors selection, keyboard/pointer, disabled, AX states, themes, fonts, override and old-CSS negative control');
  console.log('Evidence: target/forced-colors-probe/');
} finally { server.closeAllConnections(); server.close(); }
