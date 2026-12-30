// Dedicated actual Chrome fixture for #583. Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, 'target/calendar-dom-browser');
await mkdir(target, { recursive: true });
await readFile(resolve(root, 'target/calendar-dom-pkg/calendar_dom_bg.wasm'));
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const server = createServer(async (request, response) => {
  try {
    const path = new URL(request.url, 'http://localhost').pathname;
    const files = {
      '/': ['examples/calendar-dom/index.html', 'text/html'],
      '/pkg/calendar_dom.js': ['target/calendar-dom-pkg/calendar_dom.js', 'text/javascript'],
      '/pkg/calendar_dom_bg.wasm': ['target/calendar-dom-pkg/calendar_dom_bg.wasm', 'application/wasm'],
    };
    if (!files[path]) return response.writeHead(404).end();
    const [file, type] = files[path];
    response.setHeader('Content-Type', type);
    response.end(await readFile(resolve(root, file)));
  } catch (error) { response.writeHead(500).end(String(error)); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;
async function run() {
  const dir = await mkdtemp(resolve(target, 'chrome-'));
  let stderr = '', ws, child;
  const browserErrors = [];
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
      '--disable-gpu', '--remote-debugging-port=0', `--user-data-dir=${dir}`,
      ...(process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean), 'about:blank']);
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
      if (message.method === 'Runtime.exceptionThrown' || (message.method === 'Runtime.consoleAPICalled' && message.params.type === 'error')) browserErrors.push(message.params);
      if (!call) return;
      pending.delete(message.id); clearTimeout(call.timer);
      if (message.error) call.reject(Error(JSON.stringify(message.error))); else call.resolve(message.result);
    });
    const browser = await send('Browser.getVersion');
    await send('Page.enable');
    await send('Runtime.enable');
    await send('Page.navigate', { url: origin });
    const deadlineReady = Date.now() + 30000;
    while (!await evaluate('!!window.recipe') && Date.now() < deadlineReady) await delay(50);
    assert(await evaluate('!!window.recipe'), 'WASM recipe mounted');
    await evaluate(`window.inputEvents = []; document.addEventListener('keydown', e => {
      window.inputEvents.push({key:e.key, trusted:e.isTrusted, prevented:e.defaultPrevented});
    }); document.addEventListener('click', e => window.inputEvents.push({click:true, trusted:e.isTrusted}));`);
    const key = async (key, code = key, modifiers = 0) => {
      const windowsVirtualKeyCode = key === 'Tab' ? 9 : key === 'Enter' ? 13 : key === ' ' ? 32 : 0;
      const text = key === 'Enter' ? '\r' : key === ' ' ? ' ' : '';
      await send('Input.dispatchKeyEvent', {type:'keyDown', key, code, modifiers,
        windowsVirtualKeyCode, text, unmodifiedText:text});
      await send('Input.dispatchKeyEvent', {type:'keyUp', key, code, modifiers, windowsVirtualKeyCode});
    };
    const focus = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).focus()`);
    const active = selector => evaluate(`document.activeElement === document.querySelector(${JSON.stringify(selector)})`);
    const selected = index => evaluate(`recipe.selected(${index})`);
    const click = async selector => {
      const r = await evaluate(`(() => { const e=document.querySelector(${JSON.stringify(selector)}); e.scrollIntoView({block:'center'}); const r=e.getBoundingClientRect(); return {x:r.x+r.width/2,y:r.y+r.height/2}; })()`);
      await send('Input.dispatchMouseEvent', {type:'mousePressed', ...r, button:'left', clickCount:1});
      await send('Input.dispatchMouseEvent', {type:'mouseReleased', ...r, button:'left', clickCount:1});
    };
    const dateButton = date => `[data-date="${date}"]`;
    const activeDate = () => evaluate('document.activeElement?.dataset.date');
    const selectedDate = () => evaluate('recipe.selected()');
    const caption = () => evaluate('document.querySelector("caption").textContent');
    await focus('#before'); await key('Tab'); assert(await active('.calendar-previous'));
    await key('Enter'); assert.equal(await caption(),'2024-01');
    assert(await active('.calendar-previous'),'boundary retains control focus');
    await key('Tab'); assert(await active('.calendar-next'));
    await key('Tab'); assert.equal(await activeDate(),'2024-01-31');
    await key('ArrowRight'); assert.equal(await activeDate(),'2024-02-01');
    assert.equal(await caption(),'2024-02'); assert.equal(await selectedDate(),undefined);
    await key('ArrowDown'); assert.equal(await activeDate(),'2024-02-08');
    await key('Enter'); assert.equal(await selectedDate(),'2024-02-08');
    await key('ArrowUp'); await key(' ', 'Space'); assert.equal(await selectedDate(),'2024-02-01');
    await key('ArrowRight','ArrowRight',2); assert.equal(await activeDate(),'2024-02-01','modified key bypasses model');
    await key('Home'); assert.equal(await activeDate(),'2024-01-29');
    await key('End'); assert.equal(await activeDate(),'2024-02-04');
    await click(dateButton('2024-02-29')); assert.equal(await selectedDate(),'2024-02-29');
    await key('PageDown'); assert.equal(await activeDate(),'2024-03-03');
    await key('ArrowRight'); assert.equal(await activeDate(),'2024-03-03');
    await click(dateButton('2024-03-04')); assert.equal(await selectedDate(),'2024-02-29','out of range cannot select');
    await focus('.calendar-next'); await key('Enter'); assert.equal(await caption(),'2024-03');
    assert(await active('.calendar-next'),'next boundary keeps focus');
    await key('Tab'); assert.equal(await activeDate(),'2024-03-03');
    await key('Tab'); assert(await active('#after'),'Tab exits month');
    await key('Tab','Tab',8); assert.equal(await activeDate(),'2024-03-03');
    await evaluate('recipe.select(1,20)'); assert.equal(await activeDate(),'2024-01-20','host select recovers day focus');
    await evaluate('recipe.set_disabled(true)'); await key('ArrowRight'); await key('Enter');
    assert.equal(await selectedDate(),'2024-01-20');
    assert.equal(await evaluate('recipe.select(2,10)'),false);
    await evaluate('recipe.narrow_range()'); assert.equal(await selectedDate(),undefined);
    assert.equal(await activeDate(),'2024-02-20','range repair keeps focus on enabled date');
    await evaluate('recipe.set_disabled(false)'); await key('ArrowLeft'); assert.equal(await activeDate(),'2024-02-20');
    await key('ArrowDown'); assert.equal(await activeDate(),'2024-02-22');
    await key('Enter'); assert.equal(await selectedDate(),'2024-02-22');
    const ax = await send('Accessibility.getFullAXTree');
    assert(ax.nodes.some(n => !n.ignored && n.role?.value === 'button' && n.name?.value === '2024-02-22'), 'ISO button name in AX tree');
    assert.equal(await evaluate(`document.querySelectorAll('.calendar-day[tabindex="0"]').length`),1);
    const shot = await send('Page.captureScreenshot', {format:'png', captureBeyondViewport:true});
    await writeFile(resolve(target,'calendar.png'), Buffer.from(shot.data,'base64'));
    const inputs = await evaluate('window.inputEvents');
    assert(inputs.some(e => e.click && e.trusted), 'trusted click');
    assert(inputs.some(e => e.key === 'ArrowRight' && e.trusted && e.prevented), 'trusted consumed arrow');
    await evaluate(`window.oldRegion=document.querySelector('section'); recipe.unmount(); document.body.append(oldRegion);`);
    await focus('.calendar-day[tabindex="0"]'); await key('ArrowLeft');
    assert.equal(await activeDate(),'2024-02-22','retained DOM has no stale listeners');
    assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
    await writeFile(resolve(target,'report.json'), JSON.stringify({browser:browser.product, checks:'PASS', inputEvents:inputs},null,2));
    console.log('PASS: Calendar trusted Chrome input, month/week crossing, selection, boundaries, range repair, Tab, numeric AX names and teardown');
  } finally {
    for (const call of pending.values()) { clearTimeout(call.timer); call.reject(Error('CDP closed')); }
    if (child?.pid && child.exitCode === null && child.signalCode === null) {
      const exited = new Promise(resolve => child.once('exit', resolve));
      if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify({id:++nextId,method:'Browser.close'}));
      await Promise.race([exited, delay(2000)]);
      if (child.exitCode === null && child.signalCode === null) {
        child.kill('SIGKILL');
        await Promise.race([exited, delay(2000)]);
      }
    }
    ws?.close();
    if (!child?.pid || child.exitCode !== null || child.signalCode !== null) {
      await rm(dir, { recursive: true, force: true });
    } else {
      child.stdout?.destroy(); child.stderr?.destroy(); child.unref();
      console.error('Chrome did not exit; its temporary profile was retained.');
    }
  }
}

if (process.argv.includes('--serve')) {
  console.log(`Manual recipe: ${origin}`);
} else {
  try { await run(); } finally { server.closeAllConnections(); server.close(); }
}
