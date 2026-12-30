// Independent #180 WebGPU slider touch probe. Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, 'target/canvas-touch');
await mkdir(target, { recursive: true });
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
// Fail before launching if the separately built WASM package is missing.
await readFile(resolve(root, 'target/canvas-touch-pkg/fixture_bg.wasm'));
const html = await readFile(new URL('./canvas-touch.html', import.meta.url), 'utf8');
const server = createServer(async (request, response) => {
  try {
    const url = new URL(request.url, 'http://localhost');
    if (url.pathname === '/canvas-touch.html') {
      response.setHeader('Content-Type', 'text/html');
      response.end(url.searchParams.has('no-viewport')
        ? html.replace('<meta name="viewport" content="width=device-width, initial-scale=1">', '') : html);
    } else if (['/pkg/fixture.js', '/pkg/fixture_bg.wasm'].includes(url.pathname)) {
      response.setHeader('Content-Type', url.pathname.endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
      response.end(await readFile(resolve(root, 'target/canvas-touch-pkg', url.pathname.split('/').pop())));
    } else response.writeHead(404).end();
  } catch (error) { response.writeHead(500).end(String(error)); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

async function run(profile, noViewport = false) {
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
      '--enable-unsafe-webgpu', ...(process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean), '--remote-debugging-port=0', `--user-data-dir=${dir}`, 'about:blank']);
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
    const browser = await send('Browser.getVersion');
    await send('Emulation.setDeviceMetricsOverride', {
      width: profile.width, height: profile.height, deviceScaleFactor: profile.dpr, mobile: true,
    });
    await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 1 });
    await send('Page.navigate', { url: `${origin}/canvas-touch.html${noViewport ? '?no-viewport' : ''}` });
    let ready;
    const mountDeadline = Date.now() + 30000;
    while (Date.now() < mountDeadline) {
      ready = await evaluate('document.documentElement.dataset.smoke');
      if (ready) break;
      await delay(100);
    }
    assert.equal(ready, 'ready', await evaluate('document.body.innerText'));
    const metrics = await evaluate(`({ width: innerWidth, height: innerHeight, dpr: devicePixelRatio,
      visualWidth: visualViewport.width, scale: visualViewport.scale,
      touchPoints: navigator.maxTouchPoints, coarse: matchMedia('(pointer: coarse)').matches,
      scrollWidth: document.documentElement.scrollWidth })`);
    if (noViewport) {
      assert.notEqual(metrics.width, profile.width, 'negative control must expose the missing viewport meta');
      return { negativeControl: 'missing viewport meta detected', metrics };
    }
    assert.equal(metrics.width, profile.width, 'actual CSS viewport width');
    assert.equal(metrics.height, profile.height, 'actual CSS viewport height');
    assert.equal(metrics.dpr, profile.dpr, 'actual DPR');
    assert.equal(metrics.scale, 1, 'no initial page zoom');
    assert(Math.abs(metrics.visualWidth - profile.width) < 1, 'visual viewport width');
    assert(metrics.touchPoints > 0 && metrics.coarse, 'touch/coarse pointer emulation');
    assert(metrics.scrollWidth <= profile.width, 'no horizontal overflow');
    const rect = await evaluate(`JSON.parse(document.querySelector('#state').dataset.rect)`);
    const canvas = await evaluate(`(() => { const r = document.querySelector('canvas').getBoundingClientRect();
      return { x:r.x, y:r.y, width:r.width, height:r.height,
        backingWidth:document.querySelector('canvas').width }; })()`);
    assert(rect.width >= 44 && rect.height >= 44, 'actual Rust hit region >=44 CSS pixels');
    assert(rect.x >= 0 && rect.x + rect.width <= canvas.width && rect.y >= 0
      && rect.y + rect.height <= canvas.height, 'hit region within canvas');
    assert(canvas.x >= 0 && canvas.x + canvas.width <= profile.width
      && canvas.y + canvas.height <= profile.height, 'canvas fully visible');
    assert.equal(canvas.backingWidth, Math.round(canvas.width * profile.dpr), 'DPR backing width');
    const value = () => evaluate('Number(document.querySelector("#state").textContent)');
    const touch = (type, fraction) => send('Input.dispatchTouchEvent', { type,
      touchPoints: type === 'touchEnd' ? [] : [{ x: canvas.x + rect.x + rect.width * fraction,
        y: canvas.y + rect.y + rect.height / 2 }] });
    assert.equal(await value(), 50, 'initial Rust value');
    await touch('touchStart', 0.2);
    await delay(100);
    const pressed = await value();
    assert(pressed < 35, 'touch press updates Rust value');
    const values = [pressed];
    for (const fraction of [0.4, 0.6, 0.8]) {
      await touch('touchMove', fraction);
      await delay(100);
      values.push(await value());
    }
    await touch('touchEnd');
    await delay(100);
    assert(values.every((v, i) => i === 0 || v > values[i - 1]), 'held drag changes live Rust state');
    const released = await value();
    assert(released > 70, 'release retains dragged value');
    await send('Input.dispatchMouseEvent', { type:'mouseMoved', x:canvas.x + 20, y:canvas.y + 24 });
    await delay(100);
    assert.equal(await value(), released, 'release ends drag');
    await touch('touchStart', 0.2);
    await touch('touchEnd');
    await delay(100);
    assert((await value()) < 35, 'fresh touch works after release');
    const events = await evaluate('window.probeEvents');
    for (const type of ['touchstart', 'pointerdown', 'pointermove', 'pointerup']) {
      assert(events.some(event => event.type === type && event.trusted && event.target === 'canvas'
        && (type === 'touchstart' || event.pointerType === 'touch')), `trusted ${type} on canvas`);
    }
    assert(!events.some(event => event.type === 'pointercancel'), 'browser did not cancel drag for panning');
    const domRect = await evaluate(`(() => { const r = document.querySelector('#app input').getBoundingClientRect();
      return { x:r.x, y:r.y, width:r.width, height:r.height }; })()`);
    assert(domRect.width >= 44 && domRect.height >= 44, 'DOM slider target >=44px');
    assert(domRect.x >= 0 && domRect.x + domRect.width <= profile.width
      && domRect.y + domRect.height <= profile.height, 'DOM slider fully visible');
    assert.equal(await evaluate('window.domSliderValue()'), 50);
    // Start on the native thumb, then drag. Range inputs need not jump on
    // touchStart elsewhere on the track, unlike the canvas slider.
    const domValues = [];
    await send('Input.dispatchTouchEvent', { type:'touchStart', touchPoints:[{
      x:domRect.x + domRect.width / 2, y:domRect.y + domRect.height / 2 }] });
    for (const fraction of [0.6, 0.7, 0.8]) {
      await send('Input.dispatchTouchEvent', { type:'touchMove', touchPoints:[{
        x:domRect.x + domRect.width * fraction, y:domRect.y + domRect.height / 2 }] });
      await delay(100);
      domValues.push(await evaluate('window.domSliderValue()'));
      assert.equal(await evaluate('Number(document.querySelector("#app input").value)'), domValues.at(-1),
        'DOM range and live Rust tree agree after native input');
    }
    await send('Input.dispatchTouchEvent', { type:'touchEnd', touchPoints:[] });
    assert(domValues.every((v, i) => v > (i ? domValues[i - 1] : 50)), 'trusted DOM drag updates Rust state');
    const domEvents = (await evaluate('window.probeEvents')).filter(event => event.target === 'INPUT');
    for (const type of ['pointerdown', 'pointermove', 'pointerup', 'input']) {
      assert(domEvents.some(event => event.type === type && event.trusted
        && (type === 'input' || event.pointerType === 'touch')), `trusted DOM ${type}`);
    }
    const shot = await send('Page.captureScreenshot', { format: 'png' });
    await writeFile(resolve(target, `${profile.name}.png`), Buffer.from(shot.data, 'base64'));
    return { profile, browser: browser.product, adapter: await evaluate('window.adapterInfo'),
      metrics, canvas, rect, values, released, events, domRect, domValues, domEvents };
  } finally {
    for (const call of pending.values()) { clearTimeout(call.timer); call.reject(Error('CDP closed')); }
    ws?.close();
    if (child?.pid && child.exitCode === null && child.signalCode === null) {
      const exited = new Promise(resolve => child.once('exit', resolve));
      child.kill('SIGKILL'); await exited;
    }
    await rm(dir, { recursive: true, force: true });
  }
}

try {
  const profiles = [
    { name: 'portrait-small', width: 320, height: 568, dpr: 2 },
    { name: 'portrait', width: 390, height: 844, dpr: 3 },
    { name: 'landscape', width: 844, height: 390, dpr: 3 },
  ];
  const evidence = [await run(profiles[0], true)];
  for (const profile of profiles) {
    evidence.push(await run(profile));
    console.log(`PASS ${profile.name}: ${profile.width}×${profile.height} DPR ${profile.dpr}, trusted canvas and DOM slider drags → Rust state`);
  }
  await writeFile(resolve(target, 'report.json'), JSON.stringify(evidence, null, 2));
  console.log('PASS missing-viewport negative control; evidence: target/canvas-touch/');
} finally { server.closeAllConnections(); server.close(); }
