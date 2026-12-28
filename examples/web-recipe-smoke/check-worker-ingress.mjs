// Real Chromium worker + DOM proof for #272. Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, process.env.WORKER_INGRESS_OUT || 'target/worker-ingress');
const pkg = resolve(root, process.env.WORKER_INGRESS_PKG || 'target/worker-ingress-pkg');
await mkdir(target, { recursive: true });
await readFile(resolve(pkg, 'web_recipe_smoke_bg.wasm'));
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const fixtures = new Set(['/worker-ingress.html', '/worker-ingress.js', '/worker-ingress-worker.js']);
const packages = new Set(['/pkg/web_recipe_smoke.js', '/pkg/web_recipe_smoke_bg.wasm']);
const server = createServer(async (request, response) => {
  try {
    const url = new URL(request.url, 'http://localhost');
    let path;
    if (fixtures.has(url.pathname)) path = resolve(root, 'examples/web-recipe-smoke', url.pathname.slice(1));
    else if (packages.has(url.pathname)) path = resolve(pkg, url.pathname.split('/').pop());
    else { response.writeHead(404).end(); return; }
    response.setHeader('Content-Type', path.endsWith('.html') ? 'text/html'
      : path.endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
    response.end(await readFile(path));
  } catch (error) { response.writeHead(500).end(String(error)); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

let checksum = 0x272737;
for (let n = 1; n <= 48; n++) checksum = (((checksum << 7) | (checksum >>> 25)) ^ n) >>> 0;
const expected = `Worker: 48/48 (${checksum.toString(16).padStart(8, '0')})`;
function assertDelivered(state) {
  for (const app of [state.a, state.b]) {
    assert.equal(app.error, null);
    assert.equal(app.tree?.title, expected, 'worker result must reach live Rust tree');
    assert.equal(app.messages, 3, 'one bounded worker message per batch');
    assert.equal(app.framesScheduled, 3, 'one scheduled frame per batch');
    assert.equal(app.drains, 3);
    assert.equal(app.tree.applied, 3, '48 values coalesce into three projections');
    assert.equal(app.tree.pending, false);
    assert.equal(app.tree.dirty, false, 'successful projection acknowledges output');
    assert.equal(app.pendingFrame, false);
    assert.equal(app.tree.highWater, 48, 'stale tail cannot roll back progress');
  }
}

async function run(mode = '') {
  const trace = message => { if (process.env.PROBE_DEBUG) console.error(`${mode || 'normal'}: ${message}`); };
  const dir = await mkdtemp(resolve(target, 'chrome-'));
  let child, ws, stderr = '', nextId = 0;
  const pending = new Map(), errors = [];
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
  const waitFor = async expression => {
    const deadline = Date.now() + 15000;
    while (Date.now() < deadline) {
      if (await evaluate(expression)) return;
      await delay(50); // Observation only: never drives ingress or projection.
    }
    throw Error(`Timed out: ${expression}; ${JSON.stringify(errors)}`);
  };
  try {
    child = spawn(chrome, ['--headless=new', '--disable-component-update', '--disable-background-networking', '--no-first-run', '--no-default-browser-check',
      '--disable-gpu', '--remote-debugging-port=0', `--user-data-dir=${dir}`,
      ...(process.env.CHROME_EXTRA_ARGS || '').split(' ').filter(Boolean), 'about:blank']);
    child.stderr.on('data', data => { stderr += data; });
    let launchError, port;
    child.on('error', error => { launchError = error; });
    const deadline = Date.now() + 15000;
    while (!port && Date.now() < deadline) {
      if (launchError) throw launchError;
      assert(child.exitCode === null && child.signalCode === null, `Chrome exited: ${stderr}`);
      try { port = Number((await readFile(resolve(dir, 'DevToolsActivePort'), 'utf8')).split('\n')[0]); }
      catch (error) { if (error.code !== 'ENOENT') throw error; }
      if (!port) await delay(50);
    }
    assert(port, `Chrome startup timed out: ${stderr}`);
    trace('Chrome started');
    const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(10000) })).json();
    ws = new WebSocket(pages.find(page => page.type === 'page').webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(Error('CDP connection timed out')), 10000);
      ws.addEventListener('open', () => { clearTimeout(timer); resolve(); }, { once: true });
      ws.addEventListener('error', () => { clearTimeout(timer); reject(Error('CDP connection failed')); }, { once: true });
    });
    ws.addEventListener('message', event => {
      const message = JSON.parse(event.data), call = pending.get(message.id);
      if (message.method === 'Runtime.exceptionThrown') errors.push(message.params.exceptionDetails);
      if (!call) return;
      pending.delete(message.id); clearTimeout(call.timer);
      if (message.error) call.reject(Error(JSON.stringify(message.error))); else call.resolve(message.result);
    });
    const browser = await send('Browser.getVersion');
    trace('CDP connected');
    await send('Runtime.enable');
    await send('Page.navigate', { url: `${origin}/worker-ingress.html${mode ? '?' + mode : ''}` });
    await waitFor('window.ingressProbe');
    trace('fixture mounted');
    // Capture identities before any result; there is no user input until all
    // worker output is verified. Polling reads state only, never drains it.
    await evaluate(`window.originalButtons = window.ingressProbe.initialButtons;
      window.trustedClicks = [];
      document.addEventListener('click', e => window.trustedClicks.push({trusted:e.isTrusted,
        app:e.target.closest('section')?.id, id:e.target.id})); true`);
    await waitFor("document.querySelector('#app-b').dataset.done === 'true'");
    trace('B completed');
    if (mode === 'no-drain') {
      const state = await evaluate('window.ingressProbe.state()');
      assert.equal(state.a.messages, 1);
      assert.equal(state.a.drains, 0);
      assert.equal(state.a.tree.pending, true);
      assert.throws(() => assertDelivered(state), /worker result must reach live Rust tree/,
        'the normal output assertion must fail when drain is removed');
      return { mode, browser: browser.product, negativeControl: 'missing drain detected', state };
    }
    if (mode === 'dispose-pending') {
      const state = await evaluate('window.ingressProbe.state()');
      assert.equal(state.a.closed, true);
      assert.equal(state.a.drains, 0);
      assert.equal(state.a.beforeDispose.pending, true);
      assert.equal(state.a.pendingFrame, false);
      assert.equal(await evaluate(`window.ingressProbe.lateRejected(${state.a.id})`), true);
      assert.equal(await evaluate("document.querySelector('#app-a .progress')"), null);
      await delay(200);
      assert.deepEqual(await evaluate('window.ingressProbe.state()'), state, 'cancelled frame stays silent');
      return { mode, browser: browser.product, state };
    }
    await waitFor("document.querySelector('#app-a').dataset.done === 'true'");
    const delivered = await evaluate('window.ingressProbe.state()');
    assertDelivered(delivered);
    assert.deepEqual(delivered.a.tree.action, delivered.b.tree.action, 'raw action IDs collide across mounts');
    for (const name of ['a', 'b']) {
      assert.equal(await evaluate(`document.querySelector('#app-${name} .progress').textContent`), expected);
    }
    assert.equal(await evaluate('document.querySelectorAll("canvas").length'), 0);
    assert.equal(await evaluate(`window.originalButtons.every((button, i) => button ===
      document.querySelector('#app-' + ['a','b'][i] + ' button'))`), true, 'projection preserves button identity');
    await delay(300);
    assert.deepEqual(await evaluate('window.ingressProbe.state()'), delivered, 'idle queue schedules no further output');
    const click = async selector => {
      const point = await evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();
        return {x:r.x+r.width/2,y:r.y+r.height/2}; })()`);
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...point, button: 'left', clickCount: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...point, button: 'left', clickCount: 1 });
    };
    const counts = () => evaluate(`['a','b'].map(n => document.querySelector('#app-' + n).dataset.clicks)`);
    await click('#app-a button');
    assert.deepEqual(await counts(), ['1', '0']);
    await click('#app-b button');
    assert.deepEqual(await counts(), ['1', '1']);
    await click('#dispose');
    assert.equal(await evaluate(`window.ingressProbe.lateRejected(${delivered.a.id})`), true);
    assert.equal((await evaluate('window.ingressProbe.state()')).a.closed, true);
    await click('#app-b button');
    assert.deepEqual(await counts(), ['1', '2'], 'other mount still dispatches after disposal');
    await click('#restart');
    await waitFor("document.querySelector('#app-a').dataset.done === 'true'");
    const restarted = await evaluate('window.ingressProbe.state()');
    assert.notEqual(restarted.a.id, delivered.a.id);
    assert.equal(await evaluate(`window.ingressProbe.lateRejected(${delivered.a.id})`), true, 'old delivery cannot target remount');
    // This synthetic click is only an inert-detached-node cleanup assertion.
    // Successful action routing above and below uses trusted browser input.
    await evaluate('window.originalButtons[0].click(); true');
    assert.deepEqual(await counts(), ['1', '2'], 'disposed action stays invalid after remount');
    await click('#app-a button');
    assert.deepEqual(await counts(), ['2', '2']);
    const events = await evaluate('window.trustedClicks');
    assert.deepEqual(events.filter(e => e.trusted && e.app).map(e => e.app), ['app-a', 'app-b', 'app-b', 'app-a']);
    assert.deepEqual(errors, [], 'no uncaught browser errors');
    const shot = await send('Page.captureScreenshot', { format: 'png' });
    await writeFile(resolve(target, 'dom.png'), Buffer.from(shot.data, 'base64'));
    return { mode: 'normal', browser: browser.product, expected, delivered, restarted, events };
  } finally {
    trace('cleaning up');
    // Navigation invokes the host's pagehide cleanup while WASM is still live.
    if (ws?.readyState === WebSocket.OPEN) await send('Page.navigate', { url: 'about:blank' }).catch(() => {});
    if (ws?.readyState === WebSocket.OPEN) await send('Browser.close').catch(() => {});
    for (const call of pending.values()) { clearTimeout(call.timer); call.reject(Error('CDP closed')); }
    ws?.close();
    if (child?.pid && child.exitCode === null && child.signalCode === null) {
      const exited = new Promise(resolve => child.once('exit', resolve));
      child.kill('SIGKILL');
      await Promise.race([exited, delay(3000).then(() => { throw Error('Chrome shutdown timed out'); })]);
    }
    await rm(dir, { recursive: true, force: true });
  }
}

try {
  const evidence = [];
  for (const mode of ['no-drain', 'dispose-pending', '']) {
    evidence.push(await run(mode));
    console.log(`PASS ${mode || 'worker → Rust tree → DOM; trusted mount routing, cleanup and remount'}`);
  }
  await writeFile(resolve(target, 'report.json'), JSON.stringify(evidence, null, 2));
} finally { server.closeAllConnections(); server.close(); }
