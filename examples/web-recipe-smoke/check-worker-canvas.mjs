// Real Chrome WebGPU worker ingress; Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, process.env.WORKER_CANVAS_OUT || 'target/issue-272/worker-canvas');
const pkg = resolve(root, process.env.WORKER_CANVAS_PKG || 'target/issue-272/worker-canvas-pkg');
await mkdir(target, { recursive: true });
await readFile(resolve(pkg, 'web_recipe_smoke_bg.wasm'));
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const fixtures = new Set(['/worker-canvas.html', '/worker-canvas.js', '/worker-ingress.js', '/worker-ingress-worker.js']);
const packages = new Set(['/pkg/web_recipe_smoke.js', '/pkg/web_recipe_smoke_bg.wasm']);
const server = createServer(async (request, response) => {
  try {
    const url = new URL(request.url, 'http://localhost');
    if (url.pathname === '/left') { response.setHeader('Content-Type','text/html');
      response.end('<!doctype html><title>Left ingress recipe</title>'); return; }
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
    assert.equal(app.tree.sceneTitle, expected, 'fresh tree must reach submitted scene');
    assert.equal(app.messages, 3);
    assert.equal(app.framesScheduled, 3);
    assert.equal(app.drains, 3);
    assert.equal(app.tree.applied, 3, '48 values coalesce into three projections');
    assert.equal(app.tree.draws, 4, 'one initial draw, then three worker-triggered draws');
    assert.equal(app.tree.pending, false);
    assert.equal(app.tree.dirty, false, 'acknowledge only after successful draw');
    assert.equal(app.tree.drawing, false);
    assert.equal(app.pendingFrame, false);
    assert.equal(app.draining, false);
    assert.equal(app.tree.highWater, 48, 'stale tail cannot roll back progress');
    assert.match(app.tree.adapter, /BrowserWebGpu/);
  }
}

async function run(mode = '') {
  const trace = message => { if (process.env.PROBE_DEBUG) console.error(`${mode || 'normal'}: ${message}`); };
  const dir = await mkdtemp(resolve(target, 'chrome-'));
  let child, ws, stderr = '', nextId = 0;
  const pending = new Map(), errors = [], navigated = [];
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
      '--enable-unsafe-webgpu', '--window-size=1100,900', '--remote-debugging-port=0', `--user-data-dir=${dir}`,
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
    await send('Page.enable');
    await send('Page.navigate', { url: `${origin}/worker-canvas.html${mode ? '?' + mode : ''}` });
    await waitFor('window.ingressProbe || document.documentElement.dataset.ingress === \'fail\'');
    assert(await evaluate('!!window.ingressProbe'), await evaluate('document.body.innerText'));
    trace('fixture mounted');
    await evaluate(`window.trustedEvents = [];
      for (const type of ['pointerdown','pointerup','click','keydown','resize'])
        window.addEventListener(type, e => window.trustedEvents.push({type, trusted:e.isTrusted,
          app:e.target.closest?.('section')?.id, id:e.target.id})); true`);
    const initial = await evaluate('window.ingressProbe.state()');
    assert.equal(initial.mounts, 2);
    for (const app of [initial.a, initial.b]) {
      assert.equal(app.messages, 0, 'capture initial idle before worker delivery');
      assert.equal(app.tree.sceneTitle, 'Worker: idle');
      assert.equal(app.tree.draws, 1);
      assert.equal(app.pendingFrame, false);
    }
    const shots = {};
    async function screenshot(name, app) {
      const clip = await evaluate(`(() => { const r = document.querySelector('#app-${app} canvas').getBoundingClientRect();
        return {x:r.x+1,y:r.y+1,width:480,height:144,scale:1}; })()`);
      const shot = await send('Page.captureScreenshot', { format: 'png', clip });
      await writeFile(resolve(target, `${mode || 'normal'}-${app}-${name}.png`), Buffer.from(shot.data, 'base64'));
      return shot.data;
    }
    for (const name of ['a','b']) shots[name] = await screenshot('idle', name);
    await waitFor("document.querySelector('#app-b').dataset.done === 'true'");
    if (!['no-drain','dispose-pending','dispose-draining','stale-node'].includes(mode))
      await waitFor("document.querySelector('#app-a').dataset.done === 'true'");
    const delivered = await evaluate('window.ingressProbe.state()');
    assert.equal(delivered.b.tree.title, expected, 'B progresses independently');
    assert.equal(delivered.b.tree.sceneTitle, expected);
    assert.equal(delivered.b.error, null);
    assert.deepEqual(await evaluate('window.trustedEvents'), [], 'automatic delivery precedes any input or resize');
    assert.deepEqual(errors, [], 'no uncaught browser errors');

    async function pixelChange(app) {
      const final = await screenshot('delivered', app);
      return evaluate(`(async () => {
        async function pixels(data) {
          const image = new Image(); image.src = 'data:image/png;base64,' + data; await image.decode();
          const canvas = document.createElement('canvas'); canvas.width=480; canvas.height=144;
          const ctx=canvas.getContext('2d'); ctx.drawImage(image,0,0);
          return ctx.getImageData(0,0,480,144).data;
        }
        const a=await pixels(${JSON.stringify(shots[app])}), b=await pixels(${JSON.stringify(final)});
        let changed=0, idleInk=0, finalInk=0;
        // Text row only; excludes the unchanged Button and host DOM.
        for (let y=20;y<50;y++) for (let x=20;x<460;x++) {
          const i=(y*480+x)*4;
          if(a[i]!==b[i] || a[i+1]!==b[i+1] || a[i+2]!==b[i+2]) changed++;
          if(Math.min(a[i],a[i+1],a[i+2])<180) idleInk++;
          if(Math.min(b[i],b[i+1],b[i+2])<180) finalInk++;
        }
        return {changed,idleInk,finalInk};
      })()`);
    }
    const pixels = { b: await pixelChange('b') };
    assert(pixels.b.idleInk > 20 && pixels.b.finalInk > 20 && pixels.b.changed > 30,
      `real WebGPU text pixels must change: ${JSON.stringify(pixels.b)}`);
    if (mode === 'no-drain') {
      assert.equal(delivered.a.messages, 1);
      assert.equal(delivered.a.tree.pending, true);
      assert.equal(delivered.a.tree.draws, 1);
      assert.equal(delivered.a.drains, 0);
      assert.throws(() => assertDelivered(delivered), /worker result must reach live Rust tree/,
        'same positive assertion must detect missing drain');
      pixels.a = await pixelChange('a');
      assert.equal(pixels.a.changed, 0, 'no drain leaves old visible scene');
    } else if (['dispose-pending','dispose-draining','stale-node'].includes(mode)) {
      assert.equal(delivered.a.closed, true);
      assert.equal(delivered.a.drains, 0);
      assert.equal(delivered.a.pendingFrame, false);
      assert.equal(await evaluate(`window.ingressProbe.lateRejected(${delivered.a.id})`), true);
      assert.equal(await evaluate("document.querySelector('#app-a canvas')"), null);
      if (mode === 'stale-node') {
        assert.match(delivered.a.error, /missing or stale title/);
        assert.equal(delivered.a.beforeFailure.title, null);
        assert.deepEqual(delivered.a.beforeFailure.texts, ['replacement']);
        assert.equal(delivered.a.beforeFailure.draws, 1);
        assert.equal(delivered.a.beforeFailure.applied, 0);
      } else {
        assert.equal(delivered.a.error, null);
        assert.equal(delivered.a.beforeDispose.pending, true);
        assert.equal(delivered.a.beforeDispose.draws, 1);
        if (mode === 'dispose-draining') {
          assert.equal(delivered.a.deliveriesDuringDrain, 1);
          assert.equal(delivered.a.beforeDispose.drawing, true);
        }
      }
    } else {
      assertDelivered(delivered);
      pixels.a = await pixelChange('a');
      assert(pixels.a.changed > 30 && pixels.a.idleInk > 20 && pixels.a.finalInk > 20);
      if (mode === 'rearm') {
        assert.equal(delivered.a.deliveriesDuringDrain, 1);
        assert.equal(delivered.a.rearmedWake, true);
        assert.equal(delivered.a.duringDrain.drawing, true);
        assert.equal(delivered.a.duringDrain.pending, true);
        assert.equal(delivered.a.duringDrain.highWater, 32);
        assert.match(delivered.a.duringDrain.title, /^Worker: 16\/48/);
        assert.equal(delivered.a.duringDrain.sceneTitle, 'Worker: idle');
        assert.equal(delivered.a.duringDrain.dirty, true);
      } else assert.equal(delivered.a.idleWakes, 3);
      assert.deepEqual(delivered.a.tree.action, delivered.b.tree.action, 'raw actions collide across trees');
    }
    await delay(300);
    assert.deepEqual(await evaluate('window.ingressProbe.state()'), delivered,
      'idle/disposed mount schedules no additional output');
    const click = async (selector, app) => {
      const point = await evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();
        const hit = ${app ? `window.ingressProbe.state().${app}.tree.hit` : 'null'};
        return {x:r.x+(hit ? 1+hit.x+hit.width/2 : r.width/2),
          y:r.y+(hit ? 1+hit.y+hit.height/2 : r.height/2)}; })()`);
      await send('Input.dispatchMouseEvent', { type:'mousePressed', ...point, button:'left', clickCount:1 });
      await send('Input.dispatchMouseEvent', { type:'mouseReleased', ...point, button:'left', clickCount:1 });
    };
    await click('#app-b canvas', 'b');
    assert.equal((await evaluate('window.ingressProbe.state()')).b.tree.clicks, 1);
    let restarted;
    if (!['no-drain','dispose-pending','dispose-draining','stale-node'].includes(mode)) {
      await click('#app-a canvas', 'a');
      assert.equal((await evaluate('window.ingressProbe.state()')).a.tree.clicks, 1);
      await click('#dispose');
      assert.equal(await evaluate(`window.ingressProbe.lateRejected(${delivered.a.id})`), true);
      await click('#app-b canvas', 'b');
      assert.equal((await evaluate('window.ingressProbe.state()')).b.tree.clicks, 2);
      await click('#restart');
      await waitFor("document.querySelector('#app-a').dataset.done === 'true'");
      restarted = await evaluate('window.ingressProbe.state()');
      assert.notEqual(restarted.a.id, delivered.a.id);
      assert.equal(await evaluate(`window.ingressProbe.lateRejected(${delivered.a.id})`), true);
      // Synthetic events only test detached-node cleanup. Real action routing
      // above and below always uses trusted CDP input.
      await evaluate(`for (const type of ['pointerdown','pointerup']) window.ingressProbe.initialCanvases[0]
        .dispatchEvent(new PointerEvent(type,{bubbles:true,isPrimary:true,button:0,clientX:50,clientY:100})); true`);
      assert.equal((await evaluate('window.ingressProbe.state()')).a.tree.clicks, 0);
      await click('#app-a canvas', 'a');
      assert.equal((await evaluate('window.ingressProbe.state()')).a.tree.clicks, 1);
    }
    const events = await evaluate('window.trustedEvents');
    assert(events.some(e => e.trusted && e.app === 'app-b' && e.type === 'pointerup'));
    assert.deepEqual(errors, []);
    const finalState = await evaluate('window.ingressProbe.state()');
    let teardown;
    if (mode !== '') {
      await evaluate('window.ingressProbe.disposeAll(); true');
      for (const app of [finalState.a,finalState.b])
        assert.equal(await evaluate(`window.ingressProbe.lateRejected(${app.id})`), true);
      assert.equal(await evaluate('document.querySelectorAll("canvas").length'), 0);
      teardown = await evaluate('window.ingressProbe.state()');
      assert.equal(teardown.mounts, 0);
    } else assert.equal(finalState.mounts, 2, 'navigate with both mounts still live');
    await evaluate(`sessionStorage.removeItem('worker-canvas-teardown');
      window.ingressTeardown = value => sessionStorage.setItem('worker-canvas-teardown', value); true`);
    await send('Page.navigate', {url:`${origin}/left`});
    await waitFor(`location.href === ${JSON.stringify(origin+'/left')}`);
    const navigationSnapshot = await evaluate("sessionStorage.getItem('worker-canvas-teardown')");
    assert(navigationSnapshot, 'real pagehide observer must persist teardown before navigation');
    navigated.push(JSON.parse(navigationSnapshot));
    assert.equal(navigated[0].mounts, 0);
    assert.equal(navigated[0].canvases, 0);
    for (const app of [navigated[0].a,navigated[0].b]) {
      assert.equal(app.closed, true); assert.equal(app.pendingFrame, false);
      assert.equal(app.draining, false); assert.equal(app.tree, null);
    }

    return {mode: mode || 'normal', browser:browser.product, expected, initial, delivered, pixels, restarted, events,
      teardown, pagehide:navigated[0]};
  } finally {
    trace('cleaning up');
    await writeFile(resolve(target, `${mode || 'normal'}-chrome.log`), stderr);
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

const report = { status:'running', configuration: { extraArgs:(process.env.CHROME_EXTRA_ARGS || '').split(' ').filter(Boolean),
  webgpuRequired:true, headless:true }, cases:[] };
try {
  for (const mode of ['no-drain','dispose-pending','dispose-draining','stale-node','rearm','']) {
    report.cases.push(await run(mode));
    await writeFile(resolve(target, 'report.json'), JSON.stringify(report,null,2));
    console.log(`PASS ${mode || 'automatic idle → Worker → Rust tree → WebGPU scene; trusted actions and remount'}`);
  }
  report.status='pass';
} catch (error) {
  report.status='fail'; report.error=String(error); throw error;
} finally {
  await writeFile(resolve(target,'report.json'), JSON.stringify(report,null,2));
  server.closeAllConnections(); server.close();
}
