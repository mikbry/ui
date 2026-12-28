// Isolated #180 representative phone-host flow. Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

const root = fileURLToPath(new URL('../..', import.meta.url));
const keyboard = process.argv.includes('--keyboard');
const target = resolve(root, keyboard ? 'target/phone-keyboard' : 'target/phone-flow');
const chromeExtraArgs = (process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean);
await mkdir(target, { recursive: true });
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
// Two separate builds prove that the default package stays DOM-only.
for (const backend of ['dom', 'webgpu']) {
  await readFile(resolve(root, `target/phone-flow-${backend}/web_recipe_smoke_bg.wasm`));
}
const html = await readFile(new URL('./phone-flow.html', import.meta.url), 'utf8');
const server = createServer(async (request, response) => {
  try {
    const url = new URL(request.url, 'http://localhost');
    const match = url.pathname.match(/^\/(dom|webgpu)\/(phone-flow.html|phone-keyboard.js|pkg\/(web_recipe_smoke.js|web_recipe_smoke_bg.wasm))$/);
    if (!match) { response.writeHead(404).end(); return; }
    if (match[2] === 'phone-flow.html') {
      response.setHeader('Content-Type', 'text/html');
      response.end(url.searchParams.has('no-viewport')
        ? html.replace('<meta name="viewport" content="width=device-width, initial-scale=1">', '') : html);
    } else if (match[2] === 'phone-keyboard.js') {
      response.setHeader('Content-Type', 'text/javascript');
      response.end(await readFile(new URL('./phone-keyboard.js', import.meta.url)));
    } else {
      response.setHeader('Content-Type', match[3].endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
      response.end(await readFile(resolve(root, `target/phone-flow-${match[1]}`, match[3])));
    }
  } catch (error) { response.writeHead(500).end(String(error)); }
});
const serving = process.argv.includes('--serve');
await new Promise(resolve => server.listen(serving ? Number(process.env.PORT || 8000) : 0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;
if (serving) {
  console.log(`DOM: ${origin}/dom/phone-flow.html`);
  console.log(`WebGPU opt-in: ${origin}/webgpu/phone-flow.html?backend=webgpu`);
  await new Promise(resolve => process.once('SIGINT', resolve));
  server.closeAllConnections(); server.close();
  process.exit(0);
}

async function run(profile, backend = 'dom', noViewport = false, packageBackend = backend) {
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
      '--enable-unsafe-webgpu', ...chromeExtraArgs, '--remote-debugging-port=0', `--user-data-dir=${dir}`, 'about:blank']);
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
    const query = new URLSearchParams();
    if (backend === 'webgpu') query.set('backend', 'webgpu');
    if (noViewport) query.set('no-viewport', '');
    if (keyboard) query.set('keyboard-probe', '');
    await send('Page.navigate', { url: `${origin}/${packageBackend}/phone-flow.html?${query}` });
    let ready;
    const mountDeadline = Date.now() + 30000;
    while (Date.now() < mountDeadline) {
      ready = await evaluate('document.documentElement?.dataset.smoke');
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
    const screens = [], targets = [];
    const caseName = `${backend}${packageBackend !== backend ? '-from-' + packageBackend : ''}-${profile.name}`;
    const screen = () => evaluate('document.querySelector("#phone-flow").dataset.screen');
    const state = () => evaluate('window.flowState()');
    const shot = async name => {
      const image = await send('Page.captureScreenshot', { format: 'png' });
      await writeFile(resolve(target, `${caseName}-${name}.png`), Buffer.from(image.data, 'base64'));
    };
    const measure = async selector => {
      const rect = await evaluate(`(() => {
        const el = document.querySelector(${JSON.stringify(selector)});
        el.scrollIntoView({block:'center', inline:'nearest', behavior:'instant'});
        const r = el.getBoundingClientRect();
        return {x:r.x, y:r.y, width:r.width, height:r.height,
          hit:document.elementFromPoint(r.x+r.width/2,r.y+r.height/2) === el};
      })()`);
      assert(rect.width >= 44 && rect.height >= 44, `${selector} >=44 CSS px`);
      assert(rect.x >= 0 && rect.x + rect.width <= profile.width + 1
        && rect.y >= 0 && rect.y + rect.height <= profile.height + 1, `${selector} visible after scrolling`);
      assert(rect.hit, `${selector} center is exposed`);
      targets.push({selector, ...rect});
      return rect;
    };
    const touch = (type, x, y) => send('Input.dispatchTouchEvent', {type,
      touchPoints: type === 'touchEnd' ? [] : [{x,y}]});
    const tap = async selector => {
      const r = await measure(selector);
      await touch('touchStart', r.x+r.width/2, r.y+r.height/2);
      await touch('touchEnd'); await delay(150);
    };
    const checkScreen = async expected => {
      assert.equal(await screen(), expected);
      assert.equal(await evaluate('document.querySelectorAll("main section:not([hidden])").length'), 1);
      assert.equal(await evaluate('document.activeElement.id'), `${expected}-title`, 'host moves focus to screen heading');
      assert((await evaluate('document.documentElement.scrollWidth')) <= profile.width, 'screen has no horizontal overflow');
      screens.push(expected);
    };
    assert.equal(await evaluate('document.querySelector("#phone-flow").dataset.backend'), backend);
    assert.equal(await evaluate('document.querySelectorAll("canvas").length'), 1);
    if (backend === 'dom') {
      assert.equal(await evaluate('document.querySelector("canvas").width'), 300, 'default leaves canvas unmounted');
      assert.equal(await evaluate('document.querySelector("#canvas-slot").hidden'), true);
    }
    if (keyboard) {
      const { checkPhoneKeyboard } = await import('./check-phone-keyboard.mjs');
      const evidence = await checkPhoneKeyboard({send, evaluate, tap, shot, checkScreen, state, profile, backend});
      return {profile, backend, packageBackend, browser:browser.product, chromeArgs:chromeExtraArgs,
        metrics, screens, targets, ...evidence};
    }
    await checkScreen('menu'); await shot('menu');
    // Host-owned back and re-entry must work before completing the flight.
    await tap('#start button'); await checkScreen('interaction');
    await tap('#back button'); await checkScreen('menu');
    await tap('#start button'); await checkScreen('interaction');
    await tap('#pilot');
    assert.equal(await evaluate('document.activeElement.id'), 'pilot', 'trusted tap focuses platform text field');
    await send('Input.insertText', {text:'Ari é 🚀'}); await delay(100);
    assert.equal((await state()).name, 'Ari é 🚀', 'browser input reaches Rust text state');
    assert.equal(await evaluate('document.querySelector("#pilot").value'), (await state()).name);
    let dragRect;
    if (backend === 'webgpu') {
      const canvas = await measure('#flight-canvas');
      const hit = await evaluate('JSON.parse(document.querySelector("canvas").dataset.hit)');
      assert(hit.width >= 44 && hit.height >= 44, 'actual canvas hit region >=44 CSS px');
      assert(hit.x >= 0 && hit.y >= 0 && hit.x+hit.width <= canvas.width && hit.y+hit.height <= canvas.height,
        'whole canvas hit region stays inside CSS canvas');
      assert.equal(await evaluate('document.querySelector("canvas").width'), Math.round(canvas.width*profile.dpr));
      dragRect = {x:canvas.x+hit.x, y:canvas.y+hit.y, width:hit.width, height:hit.height};
      targets.push({selector:'Rust slider hit region', ...dragRect});
    } else {
      dragRect = await measure('input[type=range]');

    }
    assert.equal((await state()).power, 50);
    const values = [];
    await touch('touchStart', dragRect.x+dragRect.width/2, dragRect.y+dragRect.height/2);
    for (const fraction of [0.6,0.7,0.8]) {
      await touch('touchMove', dragRect.x+dragRect.width*fraction, dragRect.y+dragRect.height/2);
      await delay(120); values.push((await state()).power);
      assert.equal(await evaluate('Number(document.querySelector("#power-value").textContent)'), values.at(-1), 'visible power agrees with Rust');
    }
    await touch('touchEnd'); await delay(120);
    assert(values.every((v,i)=>v>(i ? values[i-1] : 50)), 'trusted drag changes live Rust state');
    const power = (await state()).power;
    await send('Input.dispatchMouseEvent', {type:'mouseMoved',x:dragRect.x+5,y:dragRect.y+5});
    await delay(100); assert.equal((await state()).power, power, 'release ends drag');
    await shot('interaction');
    await tap('#finish button'); await checkScreen('result');
    assert.equal(await evaluate('document.querySelector("#summary").textContent'), `Flight saved for Ari é 🚀 at power ${power}.`);
    assert.equal(await evaluate('Number(document.querySelector("#summary").dataset.power)'), power, 'result uses Rust state');
    await shot('result');
    await tap('#again button'); await checkScreen('menu');
    await tap('#start button'); await checkScreen('interaction');
    assert.deepEqual(await state(), {name:'Ari é 🚀', power}, 'host re-entry preserves interaction state');
    await tap('#finish button'); await checkScreen('result');
    const events = await evaluate('window.probeEvents');
    for (const target of ['start','back','finish','again','pilot']) {
      assert(events.some(e => e.target===target && e.type==='pointerdown' && e.trusted && e.pointerType==='touch'), `trusted touch on ${target}`);
    }
    for (const type of ['pointerdown','pointermove','pointerup']) {
      assert(events.some(e => e.type===type && e.trusted && e.pointerType==='touch'
        && e.target===(backend === 'webgpu' ? 'flight-canvas' : 'controls')), `trusted slider ${type}`);
    }
    assert(events.some(e=>e.type==='input' && e.target==='pilot' && e.trusted), 'trusted text input');
    assert(!events.some(e=>e.type==='pointercancel'), 'no drag cancellation for panning');
    for (const selector of ['footer a:first-of-type', 'footer a:last-of-type']) await measure(selector);
    const result = await state(), modeSwitch = [];
    if (backend === 'dom' && packageBackend === 'dom' && profile.name === 'portrait-small') {
      for (const [selector, expected] of [['footer a:first-of-type','webgpu'],['footer a:last-of-type','dom']]) {
        await tap(selector);
        let loaded;
        const deadline = Date.now()+30000;
        while (Date.now()<deadline) {
          loaded = await evaluate(`({path:location.pathname, backend:document.querySelector('#phone-flow')?.dataset.backend,
            smoke:document.documentElement?.dataset.smoke})`);
          if (loaded.path === `/${expected}/phone-flow.html` && loaded.backend === expected && loaded.smoke) break;
          await delay(100);
        }
        assert.equal(loaded?.smoke, 'ready', 'footer loads its separately built package');
        assert.equal(loaded.backend, expected);
        assert.equal(await screen(), 'menu');
        modeSwitch.push(expected);
      }
    }
    return {profile, backend, packageBackend, browser:browser.product, chromeArgs:chromeExtraArgs, metrics, screens, targets, values, result, events, modeSwitch,
      limits:'Desktop Chromium device emulation; no physical OS, keyboard, Safari or Android acceptance.'};
  } catch (error) {
    let diagnostics;
    if (keyboard && ws?.readyState === WebSocket.OPEN) {
      try { diagnostics = await evaluate('({sample:window.phoneKeyboard?.sample("failure"), events:window.phoneKeyboard?.events})'); }
      catch { /* Preserve the original failure if the page is no longer available. */ }
    }
    await writeFile(resolve(target, `${backend}-${profile.name}-failure.json`), JSON.stringify({error:String(error.stack || error), stderr, diagnostics}, null, 2));
    throw error;
  } finally {
    for (const call of pending.values()) { clearTimeout(call.timer); call.reject(Error('CDP closed')); }
    if (child?.pid && child.exitCode === null && child.signalCode === null) {
      const exited = new Promise(resolve => child.once('exit', resolve));
      // Graceful browser shutdown also works where killing a child process
      // is restricted. Bound cleanup so a failure cannot leave the runner hung.
      if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify({id:++nextId, method:'Browser.close'}));
      await Promise.race([exited, delay(2000)]);
      if (child.exitCode === null && child.signalCode === null) {
        child.kill('SIGKILL');
        await Promise.race([exited, delay(2000)]);
      }
      if (child.exitCode === null && child.signalCode === null) {
        console.warn(`Chrome exit was not observed; retaining ${dir}`);
        child.unref(); child.stdout?.destroy(); child.stderr?.destroy();
      }
    }
    ws?.close();
    if (!child?.pid || child.exitCode !== null || child.signalCode !== null) await rm(dir, { recursive: true, force: true });
  }
}

const report = {status:'running', scope:'Desktop Chromium emulation only',
  ...(keyboard ? {hardwareAcceptance:'pending', platformKeyboard:'not exercised', ime:'not exercised'} : {}), cases:[]};
const saveReport = () => writeFile(resolve(target, 'report.json'), JSON.stringify(report, null, 2));
try {
  const profiles = [
    { name: 'portrait-small', width: 320, height: 568, dpr: 2 },
    { name: 'portrait', width: 390, height: 844, dpr: 3 },
    { name: 'landscape', width: 844, height: 390, dpr: 3 },
  ].filter(profile => !keyboard || profile.name !== 'landscape');
  report.cases.push(await run(profiles[0], 'dom', true)); await saveReport();
  for (const backend of ['dom','webgpu']) {
    for (const profile of profiles) {
      report.cases.push(await run(profile, backend)); await saveReport();
      console.log(`PASS ${backend} ${profile.name}: ${keyboard ? 'focus, editing, live viewport/DPR changes and Rust result' : 'trusted menu → text/drag → Rust result, back and re-entry'}`);
    }
  }
  report.cases.push(await run(profiles[0], 'dom', false, 'webgpu'));
  report.status = 'pass'; await saveReport();
  console.log('PASS feature-enabled package defaults to DOM without the URL opt-in');
  console.log(`PASS missing-viewport negative control; desktop emulation evidence: ${target}`);
} catch (error) {
  report.status = 'fail'; report.error = String(error.stack || error); await saveReport();
  throw error;
} finally { server.closeAllConnections(); server.close(); }
